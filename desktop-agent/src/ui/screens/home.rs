//! Home — mesh status at a glance, devices, and what happened recently.
#![forbid(unsafe_code)]

use egui::{
    Align, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Sense, Stroke, Vec2,
};

use crate::state::{now_unix_ms, relative_time, AppState, PopupTab, TransferStatus};
use crate::ui::dialer::render_active_call_banner;
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::screens::{
    attention_banners, call_kind, notif_icon, panel_grid, panel_grid_cols, truncate_chars, Panel,
    UiTextures,
};
use crate::ui::theme::{font_semibold, mix, radius, space, type_size, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    tex: &UiTextures<'_>,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    w::page_header(ui, pal, "Home", "", |_| {});
    attention_banners(ui, pal, state, actions, true);
    render_active_call_banner(ui, pal, state, actions);

    hero(ui, pal, state, actions);
    ui.add_space(space::LG);

    quick_actions(ui, pal, state, actions);

    // ---- Devices ------------------------------------------------------------------------
    w::section(ui, pal, "Devices", |ui| {
        if w::Btn::new("Show All")
            .kind(w::Kind::Plain)
            .show(ui, pal)
            .clicked()
        {
            actions.push(UiAction::Navigate(PopupTab::Devices));
        }
    });
    if state.paired_devices.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Devices,
                "No devices yet",
                "Pair your phone, tablet or another computer on the same Wi-Fi to share clipboard, calls, notifications and files.",
                |ui| {
                    if w::Btn::primary("Pair a Device").icon(Icon::Qr).show(ui, pal).clicked() {
                        actions.push(UiAction::GenerateQr);
                        actions.push(UiAction::Navigate(PopupTab::Devices));
                    }
                },
            );
        });
    } else {
        device_strip(ui, pal, state, actions);
    }

    // ---- Notifications | Recent calls | Activity | Now ----------------------------------------
    // Stacked on narrow windows, 2×2 in the middle, all four side by side on wide ones.
    ui.add_space(space::SM);
    // Tall windows show more of each list instead of leaving the bottom of the page empty: fit
    // as many rows as the height left allows (stacked panels scroll, so they keep the minimum).
    const PANEL_MIN_W: f32 = 300.0;
    let cols = panel_grid_cols(ui, PANEL_MIN_W, 4);
    let (list_rows, activity_rows) = if cols == 1 {
        (3, 5)
    } else {
        let grid_rows = 4usize.div_ceil(cols) as f32;
        let panel_h = (ui.available_height() - 8.0 * (grid_rows - 1.0)) / grid_rows;
        (
            (((panel_h - 90.0) / 75.0).floor() as usize).clamp(3, 8),
            (((panel_h - 70.0) / 36.0).floor() as usize).clamp(5, 16),
        )
    };
    let panels: Vec<Panel<'_, Vec<UiAction>>> = vec![
        Box::new(|ui, actions| {
            w::section(ui, pal, "Notifications", |ui| {
                if !state.notifications.is_empty()
                    && w::Btn::new("Show All")
                        .kind(w::Kind::Plain)
                        .show(ui, pal)
                        .clicked()
                {
                    actions.push(UiAction::Navigate(PopupTab::Notifications));
                }
            });
            w::card(ui, pal, |ui| {
                if state.notifications.is_empty() {
                    quiet_line(
                        ui,
                        pal,
                        Icon::Bell,
                        "No notifications",
                        "Alerts from your phone appear here.",
                    );
                }
                for (i, n) in state.notifications.iter().take(list_rows).enumerate() {
                    if i > 0 {
                        w::row_separator(ui, pal, 42.0);
                    }
                    let resp = w::list_row(
                        ui,
                        pal,
                        Id::new(("home_notif", &n.key, n.from_id.short())),
                        |ui| {
                            ui.horizontal(|ui| {
                                notif_icon(ui, pal, tex, n, 28.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.horizontal(|ui| {
                                        w::label_trunc(
                                            ui,
                                            w::caption(
                                                format!(
                                                    "{} · {}",
                                                    n.app_name,
                                                    relative_time(n.when_unix_ms, now)
                                                ),
                                                pal,
                                            ),
                                        );
                                    });
                                    let line = if n.title.is_empty() {
                                        &n.body
                                    } else {
                                        &n.title
                                    };
                                    w::label_trunc(ui, w::body(truncate_chars(line, 80), pal));
                                });
                                if let Some(code) = &n.otp {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if w::Btn::new(code)
                                            .kind(w::Kind::Tinted)
                                            .icon(Icon::Copy)
                                            .tooltip("Copy code")
                                            .show(ui, pal)
                                            .clicked()
                                        {
                                            actions.push(UiAction::CopyOtp(code.clone()));
                                        }
                                    });
                                }
                            });
                        },
                    );
                    if resp.clicked() {
                        actions.push(UiAction::Navigate(PopupTab::Notifications));
                    }
                }
            });
        }),
        Box::new(|ui, actions| {
            w::section(ui, pal, "Recent Calls", |ui| {
                if w::Btn::new("Open Phone")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::Navigate(PopupTab::CallsMessages));
                }
            });
            w::card(ui, pal, |ui| {
                if state.call_log.is_empty() {
                    quiet_line(
                        ui,
                        pal,
                        Icon::Phone,
                        "No recent calls",
                        if state.preferred_phone().is_some() {
                            "Sync your phone's call log from Calls & Messages."
                        } else {
                            "Connect your Android phone to see calls here."
                        },
                    );
                }
                let can_call = state.preferred_phone().is_some();
                for (i, entry) in state.call_log.iter().take(list_rows).enumerate() {
                    if i > 0 {
                        w::row_separator(ui, pal, 42.0);
                    }
                    let who = entry
                        .contact_name
                        .as_ref()
                        .map(|s| s.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(entry.number.as_str());
                    let (kind, color, icon) = call_kind(pal, entry.kind);
                    w::list_row(ui, pal, Id::new(("home_call", i)), |ui| {
                        ui.horizontal(|ui| {
                            w::monogram(ui, pal, who, 28.0, false);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                w::label_trunc(
                                    ui,
                                    w::body(who, pal).color(if kind == "Missed" {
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
                                            "{kind} · {}",
                                            relative_time(entry.when_unix_ms, now)
                                        ),
                                        pal,
                                    ));
                                });
                            });
                            if can_call {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if w::icon_button_sized(
                                        ui,
                                        pal,
                                        Icon::Phone,
                                        "Call back",
                                        28.0,
                                        pal.green,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::DialNumber(
                                            entry.number.as_str().to_owned(),
                                        ));
                                    }
                                });
                            }
                        });
                    });
                }
            });
        }),
        Box::new(|ui, actions| {
            w::section(ui, pal, "Activity", |ui| {
                if w::Btn::new("Show All")
                    .kind(w::Kind::Plain)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::Navigate(PopupTab::Activity));
                }
            });
            w::card(ui, pal, |ui| {
                if state.activity.is_empty() {
                    quiet_line(
                        ui,
                        pal,
                        Icon::Activity,
                        "Nothing yet",
                        "Connections, syncs and transfers are logged locally.",
                    );
                }
                for item in state.activity.iter().take(activity_rows) {
                    ui.horizontal(|ui| {
                        ui.set_min_height(26.0);
                        let c = crate::ui::screens::activity::category_color(pal, item.category);
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, c);
                        w::label_trunc(ui, w::body(&item.summary, pal));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(w::caption(relative_time(item.timestamp_unix_ms, now), pal));
                        });
                    });
                }
            });
        }),
        Box::new(|ui, actions| {
            w::section(ui, pal, "Now", |_| {});
            w::card(ui, pal, |ui| {
                now_row(ui, pal, state, actions);
            });
        }),
    ];
    panel_grid(ui, actions, PANEL_MIN_W, panels);
}

/// Big status card: mesh state, counts and the primary actions.
fn hero(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    let paused = state.settings.connections_paused;
    let online = state.connected_peers.len();
    let paired = state.paired_devices.len();
    let (status, tone) = if paused {
        ("Paused", pal.orange)
    } else if online > 0 {
        ("Connected", pal.green)
    } else {
        ("Listening", pal.accent)
    };
    let detail = if paused {
        "Discovery and connections are paused. Your devices won't sync until you resume."
            .to_string()
    } else if paired == 0 {
        "Waiting for devices on your local network.".to_string()
    } else {
        format!(
            "{online} of {paired} device{} online · encrypted LAN mesh on port {}",
            if paired == 1 { "" } else { "s" },
            state.listen_port
        )
    };

    let tone_t = motion::spring(
        ui.ctx(),
        Id::new("hero_tone"),
        if paused {
            0.0
        } else if online > 0 {
            1.0
        } else {
            0.5
        },
        motion::GENTLE,
    );
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let glow_idx = ui.painter().add(egui::Shape::Noop);
    let resp = Frame::new()
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::symmetric(22, 20))
        .stroke(Stroke::new(1.0_f32, with_alpha(tone, 60)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Buttons sit beside the status when there is room, and drop below it otherwise, so
            // the text never runs underneath them.
            const BUTTONS_W: f32 = 270.0;
            let stacked = ui.available_width() < 560.0;
            let buttons = |ui: &mut egui::Ui, actions: &mut Vec<UiAction>| {
                if w::Btn::primary("Pair Device")
                    .icon(Icon::Plus)
                    .large()
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::GenerateQr);
                    actions.push(UiAction::Navigate(PopupTab::Devices));
                }
                let (label, icon) = if paused {
                    ("Resume", Icon::Play)
                } else {
                    ("Pause", Icon::Pause)
                };
                if w::Btn::new(label)
                    .icon(icon)
                    .large()
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::SetPaused(!paused));
                }
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                status_orb(ui, pal, tone, !paused && online == 0);
                let text_w = if stacked {
                    ui.available_width()
                } else {
                    (ui.available_width() - BUTTONS_W - 16.0).max(120.0)
                };
                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(
                        egui::RichText::new(status)
                            .font(font_semibold(type_size::DISPLAY))
                            .color(pal.text),
                    );
                    w::label_wrap(ui, w::secondary(detail, pal));
                });
                if !stacked {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        buttons(ui, actions);
                    });
                }
            });
            if stacked {
                ui.add_space(space::MD);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::SM;
                    buttons(ui, actions);
                });
            }
        });
    // Soft glow wash in the corner, tinted by state — painted beneath the content.
    let r = resp.response.rect;
    let glow = mix(
        pal.orange,
        mix(pal.accent, pal.green, (tone_t - 0.5).max(0.0) * 2.0),
        (tone_t * 2.0).min(1.0),
    );
    let cr = CornerRadius::same(radius::LG);
    ui.painter().set(
        bg_idx,
        egui::Shape::Vec(vec![
            egui::Shape::from(pal.shadow_md().as_shape(r, cr)),
            egui::Shape::rect_filled(r, cr, pal.surface),
        ]),
    );
    let center = Pos2::new(r.right() - 70.0, r.top() + 30.0);
    let steps = 14;
    let glow_shapes: Vec<egui::Shape> = (0..steps)
        .map(|i| {
            let k = 1.0 - i as f32 / steps as f32;
            let a = if pal.is_dark { 4 } else { 3 };
            egui::Shape::circle_filled(center, 30.0 + 240.0 * k, with_alpha(glow, a))
        })
        .collect();
    ui.painter()
        .with_clip_rect(r.shrink(5.0))
        .set(glow_idx, egui::Shape::Vec(glow_shapes));
}

fn status_orb(ui: &mut egui::Ui, pal: &Palette, color: Color32, pulsing: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
    let p = ui.painter();
    let k = if pulsing {
        motion::pulse(ui.ctx())
    } else {
        1.0
    };
    p.circle_filled(
        rect.center(),
        26.0,
        with_alpha(
            color,
            (if pal.is_dark { 34.0 } else { 26.0 } * (0.6 + 0.4 * k)) as u8,
        ),
    );
    p.circle_filled(
        rect.center(),
        17.0,
        with_alpha(color, if pal.is_dark { 70 } else { 52 }),
    );
    icons::paint(
        p,
        Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
        Icon::Network,
        color,
    );
}

fn quick_actions(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    let items: [(Icon, Color32, &str, &str, UiAction); 4] = [
        (
            Icon::Clipboard,
            pal.orange,
            "Send Clipboard",
            "Push what you copied",
            UiAction::SendClipboardNow,
        ),
        (
            Icon::Files,
            pal.accent,
            "Send Files",
            "To your devices",
            UiAction::PickAndSendFiles,
        ),
        (
            Icon::Hotspot,
            pal.green,
            "Phone Hotspot",
            if state.hotspot_creds.is_some() {
                "Active — tap to manage"
            } else {
                "Turn on and join"
            },
            UiAction::TurnOnHotspot,
        ),
        (
            Icon::Screen,
            pal.teal,
            "Screen Sharing",
            if state.sharing_screen {
                "Sharing now"
            } else {
                "Share or view"
            },
            UiAction::Navigate(PopupTab::ScreenSharing),
        ),
    ];
    let cols = if ui.available_width() > 720.0 { 4 } else { 2 };
    let gap = space::MD;
    let tile_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let mut iter = items.into_iter().enumerate().peekable();
    while iter.peek().is_some() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _ in 0..cols {
                let Some((i, (icon, color, title, sub, action))) = iter.next() else {
                    break;
                };
                ui.allocate_ui_with_layout(
                    Vec2::new(tile_w, 64.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        let resp = w::hover_card(ui, pal, Id::new(("quick", i)), |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                w::icon_well(ui, icon, color, 30.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    w::label_trunc(ui, w::strong(title, pal));
                                    w::label_trunc(ui, w::caption(sub, pal));
                                });
                            });
                        });
                        if resp.clicked() {
                            let hotspot = matches!(action, UiAction::TurnOnHotspot);
                            if !(hotspot && state.hotspot_creds.is_some()) {
                                actions.push(action);
                            }
                            if hotspot {
                                actions.push(UiAction::Navigate(PopupTab::Hotspot));
                            }
                        }
                    },
                );
            }
        });
        ui.add_space(gap);
    }
}

fn device_strip(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    let mut devs: Vec<_> = state.paired_devices.values().collect();
    devs.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
    let gap = space::MD;
    let min_w = 210.0;
    // As many tiles per row as fit, but never more columns than devices: a few devices stretch
    // across the full width instead of bunching up on the left of a big window.
    let fit = ((ui.available_width() + gap) / (min_w + gap))
        .floor()
        .max(1.0) as usize;
    let cols = fit.min(devs.len().max(1));
    let tile_w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    for chunk in devs.chunks(cols).take(2) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for dev in chunk {
                ui.allocate_ui_with_layout(
                    Vec2::new(tile_w, 92.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        let id = Id::new(("home_dev", dev.device_id.short()));
                        let resp = w::hover_card(ui, pal, id, |ui| {
                            ui.set_min_height(74.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                w::device_avatar(ui, pal, id, dev.platform, dev.online, 38.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    w::label_trunc(ui, w::strong(&dev.name, pal));
                                    let mut sub =
                                        AppState::platform_full_label(dev.platform).to_string();
                                    if let Some(b) = dev.battery_percent.filter(|_| dev.online) {
                                        sub.push_str(&format!(" · {b}%"));
                                    }
                                    w::label_trunc(ui, w::caption(sub, pal));
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if dev.online {
                                    if w::icon_button(ui, pal, Icon::Speaker, "Ring").clicked() {
                                        actions.push(UiAction::RingPeer(dev.device_id));
                                    }
                                    if w::icon_button(ui, pal, Icon::Screen, "View screen")
                                        .clicked()
                                    {
                                        actions.push(UiAction::RequestPeerScreen(dev.device_id));
                                        actions.push(UiAction::Navigate(PopupTab::ScreenSharing));
                                    }
                                    if w::icon_button(ui, pal, Icon::Send, "Send files").clicked() {
                                        actions.push(UiAction::SetFileTarget(Some(dev.device_id)));
                                        actions.push(UiAction::Navigate(PopupTab::FileTransfers));
                                    }
                                } else {
                                    ui.add_space(4.0);
                                    ui.label(w::caption("Offline", pal));
                                }
                            });
                        });
                        if resp.clicked() {
                            actions.push(UiAction::Navigate(PopupTab::Devices));
                        }
                    },
                );
            }
        });
        ui.add_space(gap);
    }
}

fn now_row(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    // Screen sharing.
    let (screen_text, screen_color) = if state.sharing_screen {
        ("Sharing this screen".to_string(), pal.green)
    } else if let Some(r) = &state.remote_screen {
        (format!("Viewing {}", r.from_name), pal.teal)
    } else {
        ("Screen sharing idle".to_string(), pal.text_tertiary)
    };
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        w::soft_well(ui, Icon::Screen, screen_color, 26.0);
        w::label_trunc(ui, w::body(screen_text, pal));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::icon_button(ui, pal, Icon::ChevronRight, "Open Screen Sharing").clicked() {
                actions.push(UiAction::Navigate(PopupTab::ScreenSharing));
            }
        });
    });
    w::row_separator(ui, pal, 34.0);
    // Transfers.
    let active: Vec<_> = state
        .transfers
        .iter()
        .filter(|t| t.status == TransferStatus::Active)
        .collect();
    if active.is_empty() {
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            w::soft_well(ui, Icon::Files, pal.text_tertiary, 26.0);
            let line = state
                .transfers
                .first()
                .map(|t| format!("Last: {}", t.name))
                .unwrap_or_else(|| "No transfers in progress".to_string());
            w::label_trunc(ui, w::body(line, pal));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::icon_button(ui, pal, Icon::ChevronRight, "Open File Transfers").clicked() {
                    actions.push(UiAction::Navigate(PopupTab::FileTransfers));
                }
            });
        });
    }
    for t in active.iter().take(3) {
        let frac = if t.total == 0 {
            0.0
        } else {
            t.done as f32 / t.total as f32
        };
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            w::soft_well(
                ui,
                if t.incoming {
                    Icon::ArrowDown
                } else {
                    Icon::ArrowUp
                },
                pal.accent,
                26.0,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    w::label_trunc(ui, w::body(&t.name, pal));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(w::caption(format!("{}%", (frac * 100.0).round()), pal));
                    });
                });
                w::progress(ui, pal, Id::new(("home_xfer", t.file_id)), frac, pal.accent);
            });
        });
    }
}

fn quiet_line(ui: &mut egui::Ui, pal: &Palette, icon: Icon, title: &str, body: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        w::soft_well(ui, icon, pal.text_tertiary, 28.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(w::body(title, pal).color(pal.text_secondary));
            w::label_wrap(ui, w::caption(body, pal));
        });
    });
}
