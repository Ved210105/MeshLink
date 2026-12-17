//! Devices — this computer, every paired device, and the pairing sheet.
#![forbid(unsafe_code)]

use egui::collapsing_header::CollapsingState;
use egui::{Align, Color32, CornerRadius, Frame, Id, Layout, Margin, TextureHandle, Vec2};
use meshlink_proto::msg::Platform;

use crate::state::{now_unix_ms, relative_time, AppState, PairedDeviceUi, PopupTab};
use crate::ui::icons::Icon;
use crate::ui::motion;
use crate::ui::screens::attention_banners;
use crate::ui::theme::{radius, space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

const SHEET_OPEN: &str = "pair_sheet_open";
const SHEET_DISMISSED_QR: &str = "pair_sheet_dismissed_qr";

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    qr_tex: Option<&TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let online = state.connected_peers.len();
    let paired = state.paired_devices.len();
    let subtitle = if paired == 0 {
        "Pair a device to start sharing.".to_string()
    } else {
        format!("{online} of {paired} online")
    };
    w::page_header(ui, pal, "Devices", &subtitle, |ui| {
        if w::Btn::primary("Pair Device")
            .icon(Icon::Plus)
            .show(ui, pal)
            .clicked()
        {
            actions.push(UiAction::GenerateQr);
            ctx.data_mut(|d| d.insert_temp(Id::new(SHEET_OPEN), true));
        }
    });
    attention_banners(ui, pal, state, actions, false);

    // ---- This computer ------------------------------------------------------------------
    w::section(ui, pal, "This Computer", |_| {});
    w::card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let platform = crate::platform::local_platform();
            w::device_avatar(
                ui,
                pal,
                Id::new("local_avatar"),
                platform,
                !state.settings.connections_paused,
                46.0,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(w::headline(&state.local_name, pal));
                ui.label(w::secondary(
                    format!(
                        "{} · ID {} · Port {}",
                        AppState::platform_full_label(platform),
                        state.local_device_id.short(),
                        state.listen_port
                    ),
                    pal,
                ));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.settings.connections_paused {
                    w::pill(ui, pal, "Paused", pal.orange);
                } else {
                    w::pill(ui, pal, "Discoverable", pal.green);
                }
            });
        });
    });

    // ---- Paired devices -----------------------------------------------------------------
    w::section(ui, pal, "My Devices", |_| {});
    let mut devs: Vec<PairedDeviceUi> = state.paired_devices.values().cloned().collect();
    devs.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
    if devs.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Qr,
                "No paired devices",
                "Open MeshLink on your phone or tablet and scan the pairing code, or paste a pairing link from another computer.",
                |ui| {
                    if w::Btn::primary("Show Pairing Code").icon(Icon::Qr).show(ui, pal).clicked() {
                        actions.push(UiAction::GenerateQr);
                        ctx.data_mut(|d| d.insert_temp(Id::new(SHEET_OPEN), true));
                    }
                },
            );
        });
    }
    let now = now_unix_ms();
    for dev in &devs {
        device_card(ui, pal, state, dev, now, actions);
        ui.add_space(space::SM);
    }

    pairing_sheet(&ctx, pal, state, qr_tex, actions);
    remove_confirm_dialog(&ctx, pal, state, actions);
}

fn device_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    dev: &PairedDeviceUi,
    now: u64,
    actions: &mut Vec<UiAction>,
) {
    let id = Id::new(("device_card", dev.device_id.short()));
    let mut expand = CollapsingState::load_with_default_open(ui.ctx(), id.with("expand"), false);
    let resp = w::appear(ui, id, |ui| {
        w::hover_card(ui, pal, id, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                w::device_avatar(ui, pal, id, dev.platform, dev.online, 40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        w::label_trunc(ui, w::headline(&dev.name, pal));
                        if let Some(b) = dev.battery_percent.filter(|_| dev.online) {
                            ui.label(w::caption(format!("{b}%"), pal));
                        }
                    });
                    let seen = if dev.online {
                        "Connected".to_string()
                    } else if let Some(ts) = dev.last_seen_unix_ms {
                        format!("Last seen {}", relative_time(ts, now))
                    } else {
                        "Offline".to_string()
                    };
                    ui.label(w::secondary(
                        format!("{} · {seen}", AppState::platform_full_label(dev.platform)),
                        pal,
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let chev = if expand.is_open() {
                        Icon::ChevronDown
                    } else {
                        Icon::ChevronRight
                    };
                    if w::icon_button(ui, pal, chev, "Details").clicked() {
                        expand.toggle(ui);
                    }
                    if dev.online {
                        if dev.platform == Platform::AndroidPhone {
                            if w::icon_button(ui, pal, Icon::Message, "Message").clicked() {
                                actions.push(UiAction::SelectPhone(dev.device_id));
                                actions.push(UiAction::Navigate(PopupTab::CallsMessages));
                            }
                            if w::icon_button(ui, pal, Icon::Phone, "Call").clicked() {
                                actions.push(UiAction::SelectPhone(dev.device_id));
                                actions.push(UiAction::Navigate(PopupTab::CallsMessages));
                            }
                        }
                        if w::icon_button(ui, pal, Icon::Screen, "View screen").clicked() {
                            actions.push(UiAction::RequestPeerScreen(dev.device_id));
                            actions.push(UiAction::Navigate(PopupTab::ScreenSharing));
                        }
                        if w::icon_button(ui, pal, Icon::Folder, "Browse files").clicked() {
                            actions.push(UiAction::BrowseDevice(dev.device_id));
                            actions.push(UiAction::Navigate(PopupTab::BrowseFiles));
                        }
                        if w::icon_button(ui, pal, Icon::Speaker, "Ring").clicked() {
                            actions.push(UiAction::RingPeer(dev.device_id));
                        }
                    }
                    if w::icon_button(
                        ui,
                        pal,
                        Icon::Send,
                        if dev.online {
                            "Send files"
                        } else {
                            "Send files (queued until online)"
                        },
                    )
                    .clicked()
                    {
                        actions.push(UiAction::SetFileTarget(Some(dev.device_id)));
                        actions.push(UiAction::Navigate(PopupTab::FileTransfers));
                    }
                });
            });
            expand.show_body_unindented(ui, |ui| {
                ui.add_space(space::MD);
                w::row_separator(ui, pal, 0.0);
                ui.add_space(space::SM);
                let addr = dev
                    .addr
                    .map(|a| a.to_string())
                    .unwrap_or_else(|| "—".into());
                w::kv_row(ui, pal, "Address", &addr, true);
                w::kv_row(ui, pal, "Device ID", &dev.device_id.short(), true);
                if let Some(b) = dev.battery_percent {
                    w::kv_row(ui, pal, "Battery", &format!("{b}%"), false);
                }
                ui.add_space(space::SM);
                ui.horizontal_wrapped(|ui| {
                    if dev.online {
                        if w::Btn::new("Ring")
                            .icon(Icon::Speaker)
                            .show(ui, pal)
                            .clicked()
                        {
                            actions.push(UiAction::RingPeer(dev.device_id));
                        }
                        if w::Btn::new("Stop Ringing").show(ui, pal).clicked() {
                            actions.push(UiAction::StopRingPeer(dev.device_id));
                        }
                        if w::Btn::new("Disconnect").show(ui, pal).clicked() {
                            actions.push(UiAction::DisconnectPeer(dev.device_id));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::Btn::new("Remove…")
                            .kind(w::Kind::DestructiveTinted)
                            .show(ui, pal)
                            .clicked()
                        {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(Id::new("confirm_remove"), dev.device_id)
                            });
                        }
                    });
                });
            });
        })
    });
    if resp.clicked() {
        expand.toggle(ui);
    }
    expand.store(ui.ctx());
    let _ = state;
}

fn sheet_frame(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.surface_raised)
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::same(24))
        .stroke(egui::Stroke::new(1.0_f32, pal.stroke))
        .shadow(pal.shadow_lg())
}

fn pairing_sheet(
    ctx: &egui::Context,
    pal: &Palette,
    state: &mut AppState,
    qr_tex: Option<&TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    let open_flag: bool = ctx
        .data(|d| d.get_temp(Id::new(SHEET_OPEN)))
        .unwrap_or(false);
    let dismissed: u64 = ctx
        .data(|d| d.get_temp(Id::new(SHEET_DISMISSED_QR)))
        .unwrap_or(0);
    let qr_exp = state.active_qr.as_ref().map(|q| q.uri.expires_unix);
    let open = open_flag || qr_exp.is_some_and(|e| e != dismissed);
    let t = motion::spring_bool(ctx, Id::new("pair_sheet_anim"), open, motion::SMOOTH);
    if t < 0.01 {
        return;
    }
    let mut close = false;
    let modal = egui::Modal::new(Id::new("pair_sheet"))
        .backdrop_color(Color32::from_black_alpha((90.0 * t) as u8))
        .frame(sheet_frame(pal))
        .show(ctx, |ui| {
            ui.multiply_opacity(t);
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.label(w::title("Pair a Device", pal));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::icon_button(ui, pal, Icon::Close, "Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.label(w::secondary(
                "Scan this code with MeshLink on your Android phone or tablet. The code is single-use and never leaves your network.",
                pal,
            ));
            ui.add_space(space::LG);
            match (&state.active_qr, qr_tex) {
                (Some(qr), Some(tex)) => {
                    ui.vertical_centered(|ui| {
                        Frame::new()
                            .fill(Color32::WHITE)
                            .corner_radius(CornerRadius::same(radius::MD))
                            .inner_margin(Margin::same(14))
                            .shadow(pal.shadow_sm())
                            .show(ui, |ui| {
                                ui.image((tex.id(), Vec2::splat(208.0)));
                            });
                        ui.add_space(space::SM);
                        let now_s = now_unix_ms() / 1000;
                        let left = qr.uri.expires_unix.saturating_sub(now_s);
                        let line = if left == 0 {
                            "Expired — generate a new code".to_string()
                        } else {
                            format!("Expires in {}:{:02}", left / 60, left % 60)
                        };
                        ui.label(w::secondary(line, pal).color(if left < 20 { pal.orange } else { pal.text_secondary }));
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    });
                    ui.add_space(space::MD);
                    w::group(ui, pal, |ui| {
                        w::kv_row(ui, pal, "Device ID", &qr.uri.device_id.short(), true);
                        w::row_separator(ui, pal, 0.0);
                        let addrs = qr.uri.addrs.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ");
                        w::kv_row(ui, pal, "Listening on", &addrs, true);
                    });
                    ui.add_space(space::MD);
                    ui.horizontal(|ui| {
                        if w::Btn::new("Copy Pairing Link").icon(Icon::Link).show(ui, pal).clicked() {
                            actions.push(UiAction::CopyText(qr.uri.to_uri()));
                        }
                        if w::Btn::new("New Code").icon(Icon::Refresh).show(ui, pal).clicked() {
                            actions.push(UiAction::GenerateQr);
                        }
                    });
                }
                _ => {
                    ui.vertical_centered(|ui| {
                        ui.add_space(space::LG);
                        ui.add(egui::Spinner::new().size(22.0).color(pal.text_secondary));
                        ui.label(w::secondary("Generating a pairing code…", pal));
                        ui.add_space(space::LG);
                    });
                }
            }
            ui.add_space(space::LG);
            w::row_separator(ui, pal, 0.0);
            ui.add_space(space::MD);
            ui.label(w::strong("Pair with another computer", pal));
            ui.label(w::secondary("Paste the pairing link shown on the other Mac or PC.", pal));
            ui.add_space(space::SM);
            ui.horizontal(|ui| {
                let resp = w::text_field(ui, pal, &mut state.pair_uri_input, "meshlink://pair?…", 300.0);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let can = !state.pair_uri_input.trim().is_empty();
                if (w::Btn::primary("Pair").enabled(can).show(ui, pal).clicked() || enter) && can {
                    actions.push(UiAction::PairWithUri(state.pair_uri_input.trim().to_owned()));
                }
            });
            if !state.pair_status.is_empty() {
                ui.add_space(space::SM);
                w::status_line(ui, pal, Id::new("pair_status"), &state.pair_status);
            }
        });
    if modal.should_close() || close {
        ctx.data_mut(|d| {
            d.insert_temp(Id::new(SHEET_OPEN), false);
            d.insert_temp(Id::new(SHEET_DISMISSED_QR), qr_exp.unwrap_or(0));
        });
    }
}

fn remove_confirm_dialog(
    ctx: &egui::Context,
    pal: &Palette,
    state: &mut AppState,
    actions: &mut Vec<UiAction>,
) {
    let key = Id::new("confirm_remove");
    let target: Option<meshlink_proto::DeviceId> = ctx.data(|d| d.get_temp(key));
    // Keep the shared two-step state in sync for any other surface that reads it.
    state.confirm_remove_peer = target;
    let Some(dev_id) = target else { return };
    let name = state
        .paired_devices
        .get(&dev_id)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| "this device".into());
    let mut done = false;
    let modal =
        egui::Modal::new(Id::new("remove_modal"))
            .backdrop_color(Color32::from_black_alpha(90))
            .frame(sheet_frame(pal))
            .show(ctx, |ui| {
                ui.set_width(340.0);
                ui.vertical_centered(|ui| {
                    w::soft_well(ui, Icon::Trash, pal.red, 44.0);
                    ui.add_space(space::SM);
                    ui.label(w::headline(format!("Remove {name}?"), pal));
                    ui.add(egui::Label::new(w::secondary(
                    "It will be disconnected and forgotten. You can pair it again at any time.",
                    pal,
                )).wrap());
                    ui.add_space(space::LG);
                    ui.horizontal(|ui| {
                        let wd = (ui.available_width() - space::SM) / 2.0;
                        if w::Btn::new("Cancel")
                            .large()
                            .min_width(wd)
                            .show(ui, pal)
                            .clicked()
                        {
                            done = true;
                        }
                        if w::Btn::new("Remove")
                            .kind(w::Kind::Destructive)
                            .large()
                            .min_width(wd)
                            .show(ui, pal)
                            .clicked()
                        {
                            actions.push(UiAction::RemovePeer(dev_id));
                            done = true;
                        }
                    });
                });
            });
    if done || modal.should_close() {
        ctx.data_mut(|d| d.remove::<meshlink_proto::DeviceId>(key));
        state.confirm_remove_peer = None;
    }
}
