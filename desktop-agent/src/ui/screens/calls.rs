//! Calls — keypad on the left, recent calls and live matches on the right.
#![forbid(unsafe_code)]

use egui::{Align, Id, Layout};

use crate::state::{now_unix_ms, relative_time, AppState};
use crate::ui::dialer::{
    find_dial_matches, format_phone_display, render_active_call_banner, render_dialer_card,
};
use crate::ui::icons::{self, Icon};
use crate::ui::screens::{call_kind, format_duration, split_columns};
use crate::ui::theme::{space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    next_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    let phone = state
        .preferred_phone()
        .map(|p| (p.device_id, p.name.clone()));
    let subtitle = match &phone {
        Some((_, name)) => format!("Calls go through {name}"),
        None => {
            "Connect your Android phone on the same Wi-Fi to call and text from here".to_string()
        }
    };
    w::page_header(ui, pal, "Calls", &subtitle, |_| {});
    render_active_call_banner(ui, pal, state, actions);

    crate::ui::screens::messages::sms_alert(ui, pal, state, next_req, actions);

    let avail = ui.available_width();
    if avail >= 720.0 {
        // The keypad has a natural size; the recents list takes all the remaining width.
        let dialer_w = (avail * 0.42).clamp(360.0, 460.0);
        let mut shared = (state, actions);
        split_columns(
            ui,
            &mut shared,
            dialer_w,
            |ui, (state, actions)| render_dialer_card(ui, pal, state, actions),
            |ui, (state, actions)| side_panel(ui, pal, state, phone.as_ref(), actions),
        );
    } else {
        render_dialer_card(ui, pal, state, actions);
        ui.add_space(space::MD);
        side_panel(ui, pal, state, phone.as_ref(), actions);
    }
}

fn side_panel(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    phone: Option<&(meshlink_proto::DeviceId, String)>,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    // Live matches while dialing.
    if !state.dial_input.trim().is_empty() {
        let matches = find_dial_matches(&state.dial_input, &state.contacts, &state.call_log);
        if !matches.is_empty() {
            w::section(ui, pal, "Matches", |_| {});
            w::card(ui, pal, |ui| {
                for (i, m) in matches.iter().take(5).enumerate() {
                    if i > 0 {
                        w::row_separator(ui, pal, 42.0);
                    }
                    let resp = w::appear(ui, Id::new(("match", &m.number)), |ui| {
                        w::list_row(ui, pal, Id::new(("match_row", &m.number)), |ui| {
                            ui.horizontal(|ui| {
                                w::monogram(ui, pal, &m.display_name, 30.0, false);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    w::label_trunc(ui, w::body(&m.display_name, pal));
                                    ui.label(w::caption(
                                        format!(
                                            "{} · {}",
                                            format_phone_display(&m.number),
                                            m.source
                                        ),
                                        pal,
                                    ));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if phone.is_some()
                                        && w::icon_button_sized(
                                            ui,
                                            pal,
                                            Icon::Phone,
                                            "Call",
                                            28.0,
                                            pal.green,
                                        )
                                        .clicked()
                                    {
                                        state.dial_input = m.number.clone();
                                        actions.push(UiAction::DialNumber(m.number.clone()));
                                    }
                                });
                            });
                        })
                    });
                    if resp.clicked() {
                        state.dial_input = m.number.clone();
                    }
                }
            });
            ui.add_space(space::SM);
        }
    }

    w::card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.label(w::strong(
                format!("Recent Calls ({})", state.call_log.len()),
                pal,
            ));
            if phone.is_some() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::icon_button(ui, pal, Icon::Refresh, "Refresh from phone").clicked() {
                        actions.push(UiAction::SyncPhoneData);
                    }
                });
            }
        });
        ui.add_space(space::XS);
        if state.call_log.is_empty() {
            w::empty_state(
                ui,
                pal,
                Icon::Clock,
                "No recent calls",
                if phone.is_some() {
                    "Call history needs the Call Log permission in MeshLink on your phone."
                } else {
                    "Connect your Android phone to see its call history."
                },
                |_| {},
            );
            return;
        }
        let mut pending_dial: Option<String> = None;
        let mut pending_sms: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("recent_calls_list")
            // Use the window height that is left: tall windows show more of the history.
            .max_height((ui.available_height() - space::SM).max(320.0))
            .show(ui, |ui| {
                for (i, entry) in state.call_log.iter().enumerate() {
                    if i > 0 {
                        w::row_separator(ui, pal, 42.0);
                    }
                    let who = entry
                        .contact_name
                        .as_ref()
                        .map(|s| s.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(entry.number.as_str())
                        .to_owned();
                    let (kind, color, icon) = call_kind(pal, entry.kind);
                    w::list_row(ui, pal, Id::new(("recent", i, entry.when_unix_ms)), |ui| {
                        ui.horizontal(|ui| {
                            w::monogram(ui, pal, &who, 30.0, false);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                w::label_trunc(
                                    ui,
                                    w::body(&who, pal).color(if kind == "Missed" {
                                        pal.red
                                    } else {
                                        pal.text
                                    }),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    icons::show(ui, icon, 11.0, color);
                                    ui.label(w::caption(
                                        format!(
                                            "{kind} · {} · {}",
                                            format_duration(entry.duration_s),
                                            relative_time(entry.when_unix_ms, now)
                                        ),
                                        pal,
                                    ));
                                });
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if phone.is_some()
                                    && w::icon_button_sized(
                                        ui,
                                        pal,
                                        Icon::Phone,
                                        "Call",
                                        28.0,
                                        pal.green,
                                    )
                                    .clicked()
                                {
                                    pending_dial = Some(entry.number.as_str().to_owned());
                                }
                                if w::icon_button(ui, pal, Icon::Message, "Text").clicked() {
                                    pending_sms = Some(entry.number.as_str().to_owned());
                                }
                            });
                        });
                    });
                }
            });
        if let Some(n) = pending_dial {
            state.dial_input = n.clone();
            actions.push(UiAction::DialNumber(n));
        }
        if let Some(n) = pending_sms {
            crate::ui::screens::messages::text_number(state, &n, actions);
        }
    });
}
