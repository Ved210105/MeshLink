//! Notifications — mirrored alerts with app icons, codes, quick actions and inline reply.
#![forbid(unsafe_code)]

use egui::{Align, Id, Layout};
use meshlink_proto::msg::NotifAction;
use meshlink_proto::{BStr, DeviceId};

use crate::state::{now_unix_ms, relative_time, AppState, MirroredNotif};
use crate::ui::icons::Icon;
use crate::ui::motion;
use crate::ui::screens::{notif_icon, UiTextures};
use crate::ui::theme::{space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

const DISMISSING: &str = "notif_dismissing";

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    tex: &UiTextures<'_>,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    let count = state.notifications.len();
    let subtitle = match count {
        0 => "Mirrored from your Android devices".to_string(),
        1 => "1 notification".to_string(),
        n => format!("{n} notifications"),
    };
    w::page_header(ui, pal, "Notifications", &subtitle, |ui| {
        if count > 0 && w::Btn::new("Clear All").show(ui, pal).clicked() {
            actions.push(UiAction::ClearAllNotifs);
        }
    });

    if !state.settings.mirror_notifications {
        w::banner(
            ui,
            pal,
            Id::new("banner_mirror_off"),
            w::Tone::Warning,
            Icon::Bell,
            "Notification mirroring is off",
            "Turn it on to see your phone's notifications on this computer.",
            |ui| {
                if w::Btn::primary("Turn On").show(ui, pal).clicked() {
                    actions.push(UiAction::SetMirrorNotifications(true));
                }
            },
        );
    }
    if !state.notif_status.is_empty() {
        w::status_line(ui, pal, Id::new("notif_status"), &state.notif_status);
        ui.add_space(space::SM);
    }

    // Source filter.
    let mut sources: Vec<(DeviceId, String)> = Vec::new();
    for n in &state.notifications {
        if !sources.iter().any(|(id, _)| *id == n.from_id) {
            sources.push((n.from_id, n.from_name.clone()));
        }
    }
    if state
        .notif_device_filter
        .is_some_and(|f| !sources.iter().any(|(id, _)| *id == f))
    {
        state.notif_device_filter = None;
    }
    if sources.len() > 1 {
        let mut labels = vec!["All Devices"];
        labels.extend(sources.iter().map(|(_, n)| n.as_str()));
        let sel = state
            .notif_device_filter
            .and_then(|f| sources.iter().position(|(id, _)| *id == f).map(|i| i + 1))
            .unwrap_or(0);
        if let Some(i) = w::segmented(ui, pal, Id::new("notif_filter"), &labels, sel) {
            state.notif_device_filter = if i == 0 { None } else { Some(sources[i - 1].0) };
        }
        ui.add_space(space::MD);
    }

    let filter = state.notif_device_filter;
    if !state
        .notifications
        .iter()
        .any(|n| filter.is_none_or(|f| n.from_id == f))
    {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Bell,
                "You're all caught up",
                "Notifications from your paired Android devices appear here in real time, with one-click codes and replies.",
                |_| {},
            );
        });
        return;
    }

    let ctx = ui.ctx().clone();
    let mut dismissing: Vec<String> = ctx
        .data(|d| d.get_temp(Id::new(DISMISSING)))
        .unwrap_or_default();
    for n in &mut state.notifications {
        if filter.is_some_and(|f| n.from_id != f) {
            continue;
        }
        let dkey = format!("{}|{}", n.from_id.short(), n.key);
        let id = Id::new(("notif", &dkey));
        let leaving = dismissing.contains(&dkey);
        let t = motion::spring(
            &ctx,
            id.with("leave"),
            if leaving { 0.0 } else { 1.0 },
            motion::SNAPPY,
        );
        if leaving && t < 0.06 {
            actions.push(UiAction::DismissNotif {
                to: n.from_id,
                key: n.key.clone(),
            });
            dismissing.retain(|k| k != &dkey);
            continue;
        }
        ui.scope(|ui| {
            ui.multiply_opacity(t);
            w::appear(ui, id, |ui| {
                notif_card(ui, pal, tex, n, now, id, &mut dismissing, &dkey, actions);
            });
        });
        ui.add_space(space::SM * t);
    }
    ctx.data_mut(|d| d.insert_temp(Id::new(DISMISSING), dismissing));
}

#[allow(clippy::too_many_arguments)]
fn notif_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    tex: &UiTextures<'_>,
    n: &mut MirroredNotif,
    now: u64,
    id: Id,
    dismissing: &mut Vec<String>,
    dkey: &str,
    actions: &mut Vec<UiAction>,
) {
    let from_id = n.from_id;
    let key_str = n.key.clone();
    let expanded_key = id.with("expanded");
    let mut expanded: bool = ui.ctx().data(|d| d.get_temp(expanded_key)).unwrap_or(false);
    let long_body = n.body.chars().count() > 160;
    let resp = w::hover_card(ui, pal, id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.add_space(1.0);
                notif_icon(ui, pal, tex, n, 34.0);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(w::caption(n.app_name.to_uppercase(), pal));
                    ui.label(w::caption("·", pal));
                    ui.label(w::caption(
                        format!(
                            "{} · {}",
                            n.from_name,
                            AppState::platform_label(n.from_platform)
                        ),
                        pal,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::icon_button_sized(
                            ui,
                            pal,
                            Icon::Close,
                            "Dismiss",
                            22.0,
                            pal.text_tertiary,
                        )
                        .clicked()
                            && !dismissing.iter().any(|k| k == dkey)
                        {
                            dismissing.push(dkey.to_owned());
                        }
                        ui.label(w::caption(relative_time(n.when_unix_ms, now), pal));
                    });
                });
                if !n.title.is_empty() {
                    w::label_wrap(ui, w::strong(&n.title, pal));
                }
                if !n.body.is_empty() {
                    let body = if long_body && !expanded {
                        let mut s: String = n.body.chars().take(160).collect();
                        s.push('…');
                        s
                    } else {
                        n.body.clone()
                    };
                    w::label_wrap(ui, w::body(body, pal).color(pal.text_secondary));
                }

                let has_non_reply = n.actions.iter().any(|a| !a.is_reply);
                if n.otp.is_some() || has_non_reply {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(code) = &n.otp {
                            if w::Btn::new(&format!("Copy Code  {code}"))
                                .kind(w::Kind::Tinted)
                                .icon(Icon::Copy)
                                .show(ui, pal)
                                .clicked()
                            {
                                actions.push(UiAction::CopyOtp(code.clone()));
                            }
                        }
                        for (idx, act) in n.actions.iter().enumerate() {
                            if act.is_reply {
                                continue;
                            }
                            let Ok(action_index) = u8::try_from(idx) else {
                                continue;
                            };
                            let lbl = if act.title.as_str().is_empty() {
                                "Action"
                            } else {
                                act.title.as_str()
                            };
                            if w::Btn::new(lbl).show(ui, pal).clicked() {
                                actions.push(UiAction::SendNotifAction {
                                    to: from_id,
                                    action: NotifAction {
                                        key: BStr::truncated(&key_str),
                                        action_index,
                                        reply: None,
                                    },
                                });
                            }
                        }
                    });
                }

                for (idx, act) in n.actions.iter().enumerate() {
                    if !act.is_reply {
                        continue;
                    }
                    let Ok(action_index) = u8::try_from(idx) else {
                        continue;
                    };
                    let hint = if act.title.as_str().is_empty() {
                        "Reply…"
                    } else {
                        act.title.as_str()
                    };
                    let draft = n.reply_drafts.entry(action_index).or_default();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let w_field = (ui.available_width() - 40.0).max(160.0);
                        let resp = w::text_field(ui, pal, draft, hint, w_field);
                        let enter =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can = !draft.trim().is_empty();
                        if (w::Btn::primary("")
                            .icon(Icon::Send)
                            .enabled(can)
                            .tooltip("Send reply")
                            .show(ui, pal)
                            .clicked()
                            || enter)
                            && can
                        {
                            actions.push(UiAction::SendNotifAction {
                                to: from_id,
                                action: NotifAction {
                                    key: BStr::truncated(&key_str),
                                    action_index,
                                    reply: Some(BStr::truncated(draft.trim())),
                                },
                            });
                            draft.clear();
                        }
                    });
                }
            });
        });
    });
    if resp.clicked() && long_body {
        expanded = !expanded;
        ui.ctx().data_mut(|d| d.insert_temp(expanded_key, expanded));
    }
}
