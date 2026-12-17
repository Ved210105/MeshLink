//! Phone keypad, call card with floating call controls, and contact/recent matching.
#![forbid(unsafe_code)]

use std::time::Duration;

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Response, Sense,
    Stroke, Vec2,
};
use meshlink_proto::msg::{CallAction, CallCommand, Platform};
use meshlink_proto::{BStr, DeviceId};

use crate::handsfree::{HandsFreeAction, HandsFreeStatus, HfpLink};
use crate::state::{ActiveCall, AppState, CallUiPhase};
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::theme::{
    font_medium, font_regular, font_semibold, mix, radius, space, with_alpha, Palette,
};
use crate::ui::widgets as w;
use crate::ui::UiAction;

const KEYPAD: [[(&str, &str); 3]; 4] = [
    [("1", ""), ("2", "ABC"), ("3", "DEF")],
    [("4", "GHI"), ("5", "JKL"), ("6", "MNO")],
    [("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ")],
    [("*", ""), ("0", "+"), ("#", "")],
];

const LONG_PRESS: f64 = 0.45;

/// Circular call-control button with a caption underneath.
fn round_action(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    bg: Color32,
    fg: Color32,
    size: f32,
) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(size.max(64.0), size + 20.0), Sense::click());
    let ctx = ui.ctx().clone();
    let hover = motion::spring_bool(&ctx, resp.id.with("h"), resp.hovered(), motion::SNAPPY);
    let scale = motion::press_scale(&ctx, resp.id, resp.is_pointer_button_down_on());
    let c = Pos2::new(rect.center().x, rect.top() + size / 2.0);
    let r = size / 2.0 * scale;
    let p = ui.painter();
    p.circle_filled(c, r, mix(bg, bg.gamma_multiply(0.86), hover));
    p.circle_stroke(
        c,
        r - 0.5,
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 24)),
    );
    icons::paint(
        p,
        Rect::from_center_size(c, Vec2::splat(size * 0.42)),
        icon,
        fg,
    );
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 7.0),
        Align2::CENTER_CENTER,
        label,
        font_regular(11.0),
        pal.text_secondary,
    );
    resp
}

/// The active-call card (Ringing / Answering / Dialing / Connected / Ended / Failed).
/// Never optimistic: phases come from the phone's confirmed call events.
pub fn render_active_call_banner(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    actions: &mut Vec<UiAction>,
) {
    let Some(call) = &state.active_call else {
        return;
    };
    let tone = match &call.phase {
        CallUiPhase::Ringing => pal.green,
        CallUiPhase::Answering | CallUiPhase::Dialing => pal.accent,
        CallUiPhase::Connected => pal.green,
        CallUiPhase::Ended => pal.gray,
        CallUiPhase::Failed(_) => pal.red,
    };
    let cmd = |action: CallAction, sms: Option<&str>| UiAction::SendCallCommand {
        to: call.from,
        cmd: CallCommand {
            call_id: call.call_id,
            action,
            sms_text: sms.map(BStr::truncated),
        },
    };
    let id = Id::new(("call_card", call.call_id));
    w::appear(ui, id, |ui| {
        Frame::new()
            .fill(if pal.is_dark {
                mix(pal.surface, tone, 0.10)
            } else {
                mix(Color32::WHITE, tone, 0.06)
            })
            .corner_radius(CornerRadius::same(radius::LG))
            .inner_margin(Margin::symmetric(20, 18))
            .stroke(Stroke::new(1.0_f32, with_alpha(tone, 80)))
            .shadow(pal.shadow_md())
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    // Avatar with a breathing ring while ringing.
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(58.0), Sense::hover());
                    if matches!(
                        call.phase,
                        CallUiPhase::Ringing | CallUiPhase::Dialing | CallUiPhase::Answering
                    ) {
                        let k = motion::pulse(ui.ctx());
                        ui.painter().circle_stroke(
                            rect.center(),
                            27.0 + 3.0 * k,
                            Stroke::new(2.0_f32, with_alpha(tone, (40.0 + 80.0 * (1.0 - k)) as u8)),
                        );
                    }
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)));
                    w::monogram(&mut child, pal, call.display_caller(), 50.0, false);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            w::caption(
                                match &call.phase {
                                    CallUiPhase::Ringing => {
                                        format!("Incoming call · {}", call.from_name)
                                    }
                                    CallUiPhase::Answering => "Answering…".to_string(),
                                    CallUiPhase::Dialing => {
                                        format!("Calling on {}…", call.from_name)
                                    }
                                    CallUiPhase::Connected => {
                                        format!("On a call · {}", call.from_name)
                                    }
                                    CallUiPhase::Ended => "Call ended".to_string(),
                                    CallUiPhase::Failed(_) => "Call failed".to_string(),
                                },
                                pal,
                            )
                            .color(tone),
                        );
                        ui.label(
                            egui::RichText::new(call.display_caller())
                                .font(font_semibold(20.0))
                                .color(pal.text),
                        );
                        if let Some(num) = &call.number {
                            if call.contact_name.is_some() && !num.is_empty() {
                                ui.label(w::secondary(format_phone_display(num), pal));
                            }
                        }
                        if call.phase == CallUiPhase::Connected {
                            let s = call.started_at.elapsed().as_secs();
                            ui.label(
                                egui::RichText::new(format!("{:02}:{:02}", s / 60, s % 60))
                                    .font(font_medium(13.0))
                                    .color(pal.green),
                            );
                            ui.ctx().request_repaint_after(Duration::from_millis(1000));
                        }
                        if let CallUiPhase::Failed(reason) = &call.phase {
                            w::label_wrap(ui, w::secondary(reason, pal).color(pal.red));
                        }
                    });
                });
                ui.add_space(space::SM);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    match &call.phase {
                        CallUiPhase::Ringing => {
                            if round_action(
                                ui,
                                pal,
                                Icon::Phone,
                                "Answer",
                                pal.green,
                                Color32::WHITE,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::AnswerCall(call.from, call.call_id));
                            }
                            if round_action(
                                ui,
                                pal,
                                Icon::CallEnd,
                                "Decline",
                                pal.red,
                                Color32::WHITE,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(cmd(CallAction::Decline, None));
                                actions.push(UiAction::DismissCall);
                            }
                            if round_action(
                                ui,
                                pal,
                                Icon::Message,
                                "Busy SMS",
                                pal.fill_hover,
                                pal.text,
                                48.0,
                            )
                            .on_hover_text(
                                "Decline and text “Can't talk right now, I'll call you back.”",
                            )
                            .clicked()
                            {
                                actions.push(cmd(
                                    CallAction::DeclineWithSms,
                                    Some("Can't talk right now, I'll call you back."),
                                ));
                                actions.push(UiAction::DismissCall);
                            }
                            if round_action(
                                ui,
                                pal,
                                Icon::Speaker,
                                "Silence",
                                pal.fill_hover,
                                pal.text,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(cmd(CallAction::Silence, None));
                            }
                        }
                        CallUiPhase::Answering => {
                            if round_action(
                                ui,
                                pal,
                                Icon::CallEnd,
                                "End",
                                pal.red,
                                Color32::WHITE,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(cmd(CallAction::HangUp, None));
                            }
                        }
                        CallUiPhase::Dialing => {
                            if round_action(
                                ui,
                                pal,
                                Icon::CallEnd,
                                "End",
                                pal.red,
                                Color32::WHITE,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(cmd(CallAction::HangUp, None));
                            }
                            handsfree_controls(ui, pal, call, &state.handsfree, actions);
                        }
                        CallUiPhase::Connected => {
                            if round_action(
                                ui,
                                pal,
                                Icon::CallEnd,
                                "End",
                                pal.red,
                                Color32::WHITE,
                                48.0,
                            )
                            .clicked()
                            {
                                actions.push(cmd(CallAction::HangUp, None));
                            }
                            handsfree_controls(ui, pal, call, &state.handsfree, actions);
                        }
                        CallUiPhase::Ended | CallUiPhase::Failed(_) => {
                            if w::Btn::new("Dismiss").show(ui, pal).clicked() {
                                actions.push(UiAction::DismissCall);
                            }
                        }
                    }
                });
                if matches!(
                    call.phase,
                    CallUiPhase::Ringing
                        | CallUiPhase::Answering
                        | CallUiPhase::Dialing
                        | CallUiPhase::Connected
                ) {
                    handsfree_status(
                        ui,
                        pal,
                        &state.handsfree,
                        call.phase == CallUiPhase::Connected,
                        actions,
                    );
                }
            });
    });
    ui.add_space(space::MD);
}

/// Mute / speaker / audio-route buttons shown in the call card.
///
/// - When Bluetooth HFP voice audio is active on this computer (`HfpLink::AudioHere`), Mute and
///   route buttons control the local HFP link.
/// - Otherwise (including Windows unpackaged or when the phone isn't paired over Bluetooth),
///   Speaker and Mute buttons control the phone's hands-free speakerphone & mic live over LAN!
fn handsfree_controls(
    ui: &mut egui::Ui,
    pal: &Palette,
    call: &ActiveCall,
    hf: &HandsFreeStatus,
    actions: &mut Vec<UiAction>,
) {
    if hf.link == HfpLink::AudioHere {
        if round_action(
            ui,
            pal,
            Icon::PhoneDevice,
            "To Phone",
            pal.fill_hover,
            pal.text,
            48.0,
        )
        .clicked()
        {
            actions.push(UiAction::HandsFree(HandsFreeAction::AudioToPhone));
        }
        let (bg, fg) = if hf.muted {
            (pal.text, pal.surface)
        } else {
            (pal.fill_hover, pal.text)
        };
        if round_action(
            ui,
            pal,
            if hf.muted { Icon::MicOff } else { Icon::Mic },
            if hf.muted { "Unmute" } else { "Mute" },
            bg,
            fg,
            48.0,
        )
        .clicked()
        {
            actions.push(UiAction::HandsFree(HandsFreeAction::ToggleMute));
        }
        return;
    }

    // Remote hands-free Speakerphone toggle over LAN.
    let (spk_bg, spk_fg) = if call.phone_speaker {
        (pal.accent, Color32::WHITE)
    } else {
        (pal.fill_hover, pal.text)
    };
    if round_action(
        ui,
        pal,
        Icon::Speaker,
        if call.phone_speaker {
            "Speaker On"
        } else {
            "Speaker"
        },
        spk_bg,
        spk_fg,
        48.0,
    )
    .on_hover_text("Toggle hands-free speakerphone on your phone")
    .clicked()
    {
        actions.push(UiAction::SendCallCommand {
            to: call.from,
            cmd: CallCommand {
                call_id: call.call_id,
                action: if call.phone_speaker {
                    CallAction::SpeakerOff
                } else {
                    CallAction::SpeakerOn
                },
                sms_text: None,
            },
        });
    }

    // Remote phone microphone Mute toggle over LAN.
    let (mute_bg, mute_fg) = if call.phone_muted {
        (pal.text, pal.surface)
    } else {
        (pal.fill_hover, pal.text)
    };
    if round_action(
        ui,
        pal,
        if call.phone_muted {
            Icon::MicOff
        } else {
            Icon::Mic
        },
        if call.phone_muted { "Unmute" } else { "Mute" },
        mute_bg,
        mute_fg,
        48.0,
    )
    .on_hover_text("Mute or unmute your phone microphone")
    .clicked()
    {
        actions.push(UiAction::SendCallCommand {
            to: call.from,
            cmd: CallCommand {
                call_id: call.call_id,
                action: if call.phone_muted {
                    CallAction::MuteOff
                } else {
                    CallAction::MuteOn
                },
                sms_text: None,
            },
        });
    }

    if hf.link == HfpLink::Connected {
        let computer_label = if cfg!(target_os = "windows") {
            "Use PC"
        } else {
            "Use Mac"
        };
        if round_action(
            ui,
            pal,
            Icon::Laptop,
            computer_label,
            pal.fill_hover,
            pal.text,
            48.0,
        )
        .on_hover_text("Move call audio to this computer over Bluetooth")
        .clicked()
        {
            actions.push(UiAction::HandsFree(HandsFreeAction::AudioToComputer));
        }
    }
}

/// Bluetooth call-audio status line, retry and gateway picker.
fn handsfree_status(
    ui: &mut egui::Ui,
    pal: &Palette,
    hf: &HandsFreeStatus,
    live: bool,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(space::MD);
    w::row_separator(ui, pal, 0.0);
    ui.add_space(space::SM);
    ui.horizontal_wrapped(|ui| {
        let color = match hf.link {
            HfpLink::AudioHere => pal.green,
            HfpLink::Failed | HfpLink::NoMatch => pal.red,
            HfpLink::Connecting | HfpLink::PhoneBluetoothOff | HfpLink::VoiceBlocked => pal.orange,
            _ => pal.text_tertiary,
        };
        icons::show(ui, Icon::Bluetooth, 14.0, color);
        ui.label(w::secondary(hf.link.label(), pal).color(color));
        if let Some(name) = &hf.gateway_name {
            ui.label(w::caption(format!("· {name}"), pal));
        }
        if hf.link == HfpLink::PhoneBluetoothOff
            && w::Btn::new("Turn On Phone Bluetooth")
                .kind(w::Kind::Tinted)
                .icon(Icon::Bluetooth)
                .show(ui, pal)
                .clicked()
        {
            actions.push(UiAction::HandsFree(HandsFreeAction::RequestPhoneBluetooth));
        }
        if hf.link == HfpLink::VoiceBlocked
            && !live
            && w::Btn::new("Try Bluetooth Again")
                .kind(w::Kind::Plain)
                .icon(Icon::Bluetooth)
                .show(ui, pal)
                .clicked()
        {
            actions.push(UiAction::HandsFree(HandsFreeAction::Retry));
        }
        if matches!(hf.link, HfpLink::Failed | HfpLink::Idle | HfpLink::NoMatch) && live {
            if w::Btn::new("Retry Bluetooth")
                .kind(w::Kind::Plain)
                .show(ui, pal)
                .clicked()
            {
                actions.push(UiAction::HandsFree(HandsFreeAction::Retry));
            }
            if w::Btn::new("Bluetooth Settings")
                .kind(w::Kind::Plain)
                .show(ui, pal)
                .clicked()
            {
                actions.push(UiAction::OpenOsSettings("bluetooth_pair"));
            }
        }
    });
    if let Some(msg) = &hf.message {
        w::label_wrap(ui, w::caption(msg, pal));
    }
    if hf.link == HfpLink::NoMatch && !hf.candidates.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(w::caption("Use for call audio:", pal));
            for g in &hf.candidates {
                if w::Btn::new(&g.name).show(ui, pal).clicked() {
                    actions.push(UiAction::HandsFree(HandsFreeAction::UseGateway(
                        g.address.clone(),
                    )));
                }
            }
        });
    }
}

/// Keypad card: phone picker, big number display, round keys, call button.
pub fn render_dialer_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    actions: &mut Vec<UiAction>,
) {
    let online_phones: Vec<(DeviceId, String)> = state
        .connected_peers
        .values()
        .filter(|p| p.platform == Platform::AndroidPhone)
        .map(|p| (p.device_id, p.name.clone()))
        .collect();
    let target_phone = state
        .preferred_phone()
        .map(|p| (p.device_id, p.name.clone()));

    // Typing on the hardware keyboard dials when no text field has focus.
    let ctx = ui.ctx().clone();
    if ctx.memory(|m| m.focused().is_none()) {
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Text(t) => {
                    for c in t
                        .chars()
                        .filter(|c| c.is_ascii_digit() || "*#+".contains(*c))
                    {
                        if state.dial_input.chars().count() < 32 {
                            state.dial_input.push(c);
                        }
                    }
                }
                egui::Event::Paste(t) => {
                    let clean: String = t
                        .chars()
                        .filter(|c| c.is_ascii_digit() || "*#+".contains(*c))
                        .collect();
                    state.dial_input.push_str(&clean);
                    state.dial_input.truncate(32);
                }
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if modifiers.command {
                        state.dial_input.clear();
                    } else {
                        state.dial_input.pop();
                    }
                }
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    ..
                } if target_phone.is_some()
                    && state.dial_input.chars().any(|c| c.is_ascii_digit()) =>
                {
                    actions.push(UiAction::DialNumber(state.dial_input.trim().to_owned()));
                }
                _ => {}
            }
        }
    }

    w::card(ui, pal, |ui| {
        // Phone picker.
        ui.horizontal(|ui| {
            match &target_phone {
                Some((sel_id, sel_name)) => {
                    icons::show(ui, Icon::PhoneDevice, 15.0, pal.green);
                    if online_phones.len() > 1 {
                        egui::ComboBox::from_id_salt("dialer_phone_select")
                            .selected_text(sel_name.as_str())
                            .show_ui(ui, |ui| {
                                for (id, name) in &online_phones {
                                    if ui.selectable_label(*id == *sel_id, name).clicked() {
                                        actions.push(UiAction::SelectPhone(*id));
                                    }
                                }
                            });
                    } else {
                        ui.label(w::secondary(format!("Calls via {sel_name}"), pal));
                    }
                }
                None => {
                    icons::show(ui, Icon::PhoneDevice, 15.0, pal.text_tertiary);
                    ui.label(w::secondary("No phone connected", pal));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if target_phone.is_some()
                    && w::icon_button(ui, pal, Icon::Refresh, "Sync contacts & recents").clicked()
                {
                    actions.push(UiAction::SyncPhoneData);
                }
                if !state.dial_input.is_empty()
                    && w::icon_button(ui, pal, Icon::Copy, "Copy number").clicked()
                {
                    actions.push(UiAction::CopyText(state.dial_input.trim().to_owned()));
                }
            });
        });

        // Number display.
        ui.add_space(space::MD);
        let shown = if state.dial_input.is_empty() {
            String::new()
        } else {
            format_phone_display(&state.dial_input)
        };
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
        let size = if shown.chars().count() > 16 {
            24.0
        } else {
            30.0
        };
        if shown.is_empty() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Enter a number",
                font_regular(17.0),
                pal.text_tertiary,
            );
        } else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                &shown,
                font_medium(size),
                pal.text,
            );
        }
        // Best match under the number.
        let top_match = if state
            .dial_input
            .chars()
            .filter(|c| c.is_ascii_digit())
            .count()
            >= 3
        {
            find_dial_matches(&state.dial_input, &state.contacts, &state.call_log)
                .into_iter()
                .next()
        } else {
            None
        };
        let (mrect, mresp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::click());
        if let Some(m) = &top_match {
            let t = motion::spring_from(
                &ctx,
                Id::new(("top_match", &m.number)),
                0.0,
                1.0,
                motion::SMOOTH,
            );
            ui.painter().text(
                mrect.center(),
                Align2::CENTER_CENTER,
                &m.display_name,
                font_medium(12.5),
                with_alpha(pal.accent, (255.0 * t) as u8),
            );
            if mresp.clicked() {
                state.dial_input = m.number.clone();
            }
        }
        ui.add_space(space::MD);

        // Keypad.
        // Size the keypad to the card so it never paints past a narrow column into its neighbour.
        let key = ((ui.available_width() - 2.0 * 16.0) / 3.0).clamp(46.0, 64.0);
        let gap_x = (key * 0.34).min(22.0);
        let gap_y = key * 0.19;
        let grid_w = key * 3.0 + gap_x * 2.0;
        let left = ui.available_rect_before_wrap().center().x - grid_w / 2.0;
        for row in KEYPAD {
            let (row_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), key), Sense::hover());
            for (i, (digit, letters)) in row.iter().enumerate() {
                let r = Rect::from_min_size(
                    Pos2::new(left + i as f32 * (key + gap_x), row_rect.top()),
                    Vec2::splat(key),
                );
                let resp = ui.interact(r, Id::new(("key", *digit)), Sense::click());
                let long = long_press(&ctx, &resp);
                if *digit == "0" && (long || resp.secondary_clicked()) {
                    state.dial_input.push('+');
                } else if resp.clicked() && !long && state.dial_input.chars().count() < 32 {
                    state.dial_input.push_str(digit);
                }
                paint_key(ui, pal, &resp, r, digit, letters);
            }
            ui.add_space(gap_y);
        }

        // Paste · Call · Delete.
        ui.add_space(space::XS);
        let (row_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), key), Sense::hover());
        let can_call =
            target_phone.is_some() && state.dial_input.chars().any(|c| c.is_ascii_digit());
        let call_r = Rect::from_min_size(
            Pos2::new(left + key + gap_x, row_rect.top()),
            Vec2::splat(key),
        );
        let call_resp = ui.interact(
            call_r,
            Id::new("dial_call"),
            if can_call {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let en = motion::spring_bool(&ctx, Id::new("dial_call_en"), can_call, motion::SNAPPY);
        let sc = motion::press_scale(&ctx, call_resp.id, call_resp.is_pointer_button_down_on());
        let c = call_r.center();
        ui.painter().circle_filled(
            c,
            key / 2.0 * sc,
            pal.green.gamma_multiply(0.45 + 0.55 * en),
        );
        icons::paint(
            ui.painter(),
            Rect::from_center_size(c, Vec2::splat(26.0)),
            Icon::Phone,
            Color32::WHITE,
        );
        if call_resp.clicked() {
            actions.push(UiAction::DialNumber(state.dial_input.trim().to_owned()));
        }
        let call_resp = call_resp.on_hover_text(if target_phone.is_some() {
            "Call"
        } else {
            "Connect your Android phone to place calls"
        });
        let _ = call_resp;

        let paste_r = Rect::from_min_size(Pos2::new(left, row_rect.top()), Vec2::splat(key));
        let paste = ui
            .interact(paste_r, Id::new("dial_paste"), Sense::click())
            .on_hover_text("Paste number");
        let ph = motion::spring_bool(&ctx, paste.id.with("h"), paste.hovered(), motion::SNAPPY);
        if ph > 0.01 {
            ui.painter().circle_filled(
                paste_r.center(),
                key / 2.0 - 8.0,
                with_alpha(pal.fill_hover, (f32::from(pal.fill_hover.a()) * ph) as u8),
            );
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(paste_r.center(), Vec2::splat(20.0)),
            Icon::Clipboard,
            pal.text_secondary,
        );
        if paste.clicked() {
            actions.push(UiAction::PasteIntoDialer);
        }

        let del_r = Rect::from_min_size(
            Pos2::new(left + 2.0 * (key + gap_x), row_rect.top()),
            Vec2::splat(key),
        );
        let del = ui
            .interact(del_r, Id::new("dial_del"), Sense::click())
            .on_hover_text("Delete (hold to clear)");
        let vis = motion::spring_bool(
            &ctx,
            Id::new("dial_del_vis"),
            !state.dial_input.is_empty(),
            motion::SNAPPY,
        );
        if vis > 0.01 {
            let long = long_press(&ctx, &del);
            if long {
                state.dial_input.clear();
            } else if del.clicked() {
                state.dial_input.pop();
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(del_r.center(), Vec2::splat(22.0)),
                Icon::Backspace,
                with_alpha(pal.text_secondary, (255.0 * vis) as u8),
            );
        }

        if !state.dial_status.is_empty() {
            ui.add_space(space::MD);
            ui.vertical_centered(|ui| {
                w::status_line(ui, pal, Id::new("dial_status"), &state.dial_status);
            });
        }
        ui.add_space(space::MD);
        w::row_separator(ui, pal, 0.0);
        ui.add_space(space::SM);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let phone_bt_off = state
                .handsfree
                .phone
                .as_ref()
                .is_some_and(|p| !p.bluetooth_on);
            let voice_blocked = state.handsfree.link == HfpLink::VoiceBlocked;
            let has_bt = state.handsfree.gateway_name.is_some() && !phone_bt_off && !voice_blocked;
            icons::show(
                ui,
                if has_bt {
                    Icon::Bluetooth
                } else {
                    Icon::Speaker
                },
                14.0,
                if has_bt { pal.accent } else { pal.green },
            );
            let route_text = match &state.handsfree.gateway_name {
                _ if phone_bt_off => {
                    "Audio: phone speakerphone — Bluetooth is off on your phone".to_string()
                }
                _ if voice_blocked => {
                    "Audio: on your phone (speaker or its headset) — this computer's Bluetooth \
                     declined call audio"
                        .to_string()
                }
                Some(_) => {
                    "Audio: this computer (Bluetooth) · falls back to phone speaker".to_string()
                }
                None => "Audio: Hands-free Phone Speakerphone".to_string(),
            };
            ui.label(w::caption(route_text, pal).color(pal.text_secondary));
            if voice_blocked
                && state.active_call.is_none()
                && w::Btn::new("Try Bluetooth Again")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
            {
                actions.push(UiAction::HandsFree(HandsFreeAction::Retry));
            }
            if phone_bt_off
                && w::Btn::new("Turn On")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
            {
                actions.push(UiAction::HandsFree(HandsFreeAction::RequestPhoneBluetooth));
            }
            if !state.handsfree.candidates.is_empty() {
                let selected_label = state
                    .handsfree
                    .gateway_name
                    .as_deref()
                    .unwrap_or("Pick Bluetooth phone");
                egui::ComboBox::from_id_salt("precall_bt_gateway")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for g in &state.handsfree.candidates {
                            let is_sel = state
                                .handsfree
                                .saved_address
                                .as_deref()
                                .is_some_and(|a| a.eq_ignore_ascii_case(&g.address))
                                || state.handsfree.gateway_name.as_deref() == Some(g.name.as_str());
                            if ui.selectable_label(is_sel, &g.name).clicked() {
                                actions.push(UiAction::HandsFree(HandsFreeAction::UseGateway(
                                    g.address.clone(),
                                )));
                            }
                        }
                    });
            } else if target_phone.is_some() {
                if w::Btn::new("Check Bluetooth")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::HandsFree(HandsFreeAction::RefreshGateways));
                }
                if w::Btn::new("Bluetooth Settings")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::OpenOsSettings("bluetooth_pair"));
                }
            }
        });
        ui.add_space(space::XS);
        ui.vertical_centered(|ui| {
            ui.label(w::caption(
                "Type digits on your keyboard · hold 0 for + · calls start hands-free automatically",
                pal,
            ));
        });
    });
}

/// Returns true once, on release, when the key was held for longer than [`LONG_PRESS`].
fn long_press(ctx: &egui::Context, resp: &Response) -> bool {
    let key = resp.id.with("press_start");
    let now = ctx.input(|i| i.time);
    if resp.is_pointer_button_down_on() {
        let start: f64 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
        if now - start < LONG_PRESS {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        false
    } else if let Some(start) = ctx.data(|d| d.get_temp::<f64>(key)) {
        ctx.data_mut(|d| d.remove::<f64>(key));
        now - start >= LONG_PRESS
    } else {
        false
    }
}

fn paint_key(ui: &egui::Ui, pal: &Palette, resp: &Response, r: Rect, digit: &str, letters: &str) {
    let ctx = ui.ctx();
    let hover = motion::spring_bool(ctx, resp.id.with("h"), resp.hovered(), motion::SNAPPY);
    let down = motion::spring_bool(
        ctx,
        resp.id.with("d"),
        resp.is_pointer_button_down_on(),
        motion::SNAPPY,
    );
    let p = ui.painter();
    let fill = mix(
        mix(pal.fill, pal.fill_hover, hover),
        pal.fill_pressed.gamma_multiply(1.6),
        down,
    );
    p.circle_filled(r.center(), r.width() / 2.0 * (1.0 - 0.04 * down), fill);
    let has_letters = !letters.is_empty();
    let dy = if has_letters { -6.0 } else { 0.0 };
    let size = if digit == "*" { 30.0 } else { 26.0 };
    p.text(
        r.center() + Vec2::new(0.0, dy + if digit == "*" { 4.0 } else { 0.0 }),
        Align2::CENTER_CENTER,
        digit,
        font_regular(size),
        pal.text,
    );
    if has_letters {
        p.text(
            r.center() + Vec2::new(0.0, 14.0),
            Align2::CENTER_CENTER,
            letters,
            font_medium(9.5),
            pal.text_secondary,
        );
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialMatch {
    pub display_name: String,
    pub number: String,
    pub source: &'static str,
}

/// Normalize phone digits for matching (`0-9` kept).
pub fn normalize_digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Convert a name into T9 digits (e.g. `"Alice"` -> `"25423"`) so numeric keypad typing matches names.
pub fn name_to_t9(name: &str) -> String {
    name.chars()
        .filter_map(|c| match c.to_ascii_lowercase() {
            'a' | 'b' | 'c' => Some('2'),
            'd' | 'e' | 'f' => Some('3'),
            'g' | 'h' | 'i' => Some('4'),
            'j' | 'k' | 'l' => Some('5'),
            'm' | 'n' | 'o' => Some('6'),
            'p' | 'q' | 'r' | 's' => Some('7'),
            't' | 'u' | 'v' => Some('8'),
            'w' | 'x' | 'y' | 'z' => Some('9'),
            d if d.is_ascii_digit() => Some(d),
            _ => None,
        })
        .collect()
}

/// Lightweight display formatting for dialed numbers (10-digit US/IN grouping or international spacing).
pub fn format_phone_display(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let digits = normalize_digits(trimmed);
    if trimmed.starts_with('+') {
        if digits.len() == 11 && digits.starts_with('1') {
            return format!("+1 ({}) {}-{}", &digits[1..4], &digits[4..7], &digits[7..]);
        }
        if digits.len() == 12 && digits.starts_with("91") {
            return format!("+91 {} {}", &digits[2..7], &digits[7..]);
        }
        return trimmed.to_string();
    }
    if digits.len() == 10 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return format!("({}) {}-{}", &digits[0..3], &digits[3..6], &digits[6..]);
    }
    trimmed.to_string()
}

/// Match typed dial query against synced contacts and recent call log (digits, name substring, or T9).
pub fn find_dial_matches(
    query: &str,
    contacts: &[meshlink_proto::msg::ContactEntry],
    call_log: &[meshlink_proto::msg::CallLogEntry],
) -> Vec<DialMatch> {
    let q_trim = query.trim();
    let q_lower = q_trim.to_lowercase();
    let q_digits = normalize_digits(q_trim);
    let mut out = Vec::new();
    let mut seen_nums = std::collections::HashSet::new();

    for c in contacts {
        let num = c.number.as_str();
        let name = c.name.as_str();
        let num_digits = normalize_digits(num);
        let matched = if q_trim.is_empty() {
            true
        } else {
            name.to_lowercase().contains(&q_lower)
                || num.to_lowercase().contains(&q_lower)
                || (!q_digits.is_empty()
                    && (num_digits.contains(&q_digits) || name_to_t9(name).contains(&q_digits)))
        };
        if matched && seen_nums.insert(num_digits) {
            out.push(DialMatch {
                display_name: name.to_string(),
                number: num.to_string(),
                source: "Contact",
            });
            if out.len() >= 12 {
                return out;
            }
        }
    }

    for entry in call_log {
        let num = entry.number.as_str();
        let name = entry
            .contact_name
            .as_ref()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(num);
        let num_digits = normalize_digits(num);
        let matched = if q_trim.is_empty() {
            true
        } else {
            name.to_lowercase().contains(&q_lower)
                || num.to_lowercase().contains(&q_lower)
                || (!q_digits.is_empty()
                    && (num_digits.contains(&q_digits) || name_to_t9(name).contains(&q_digits)))
        };
        if matched && seen_nums.insert(num_digits) {
            out.push(DialMatch {
                display_name: name.to_string(),
                number: num.to_string(),
                source: "Recent",
            });
            if out.len() >= 12 {
                return out;
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshlink_proto::msg::{CallLogEntry, CallLogKind, ContactEntry};
    use meshlink_proto::BStr;

    #[test]
    fn formats_common_phone_numbers() {
        assert_eq!(format_phone_display("5551234567"), "(555) 123-4567");
        assert_eq!(format_phone_display("+15551234567"), "+1 (555) 123-4567");
        assert_eq!(format_phone_display("+919876543210"), "+91 98765 43210");
        assert_eq!(format_phone_display("*#06#"), "*#06#");
    }

    #[test]
    fn t9_and_digit_matching_finds_contacts_and_recents() {
        let contacts = vec![ContactEntry {
            name: BStr::truncated("Alice Smith"),
            number: BStr::truncated("+15550100"),
            label: None,
        }];
        let recents = vec![CallLogEntry {
            number: BStr::truncated("+15559999"),
            contact_name: Some(BStr::truncated("Bob Jones")),
            kind: CallLogKind::Incoming,
            when_unix_ms: 0,
            duration_s: 42,
        }];
        // T9 for "Alice" = 25423
        let m1 = find_dial_matches("254", &contacts, &recents);
        assert_eq!(m1.len(), 1);
        assert_eq!(m1[0].display_name, "Alice Smith");
        // Digit match for Bob's recent call
        let m2 = find_dial_matches("9999", &contacts, &recents);
        assert_eq!(m2.len(), 1);
        assert_eq!(m2[0].display_name, "Bob Jones");
    }
}
