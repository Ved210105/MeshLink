//! Network — mesh state, this node's identity, and live connections.
#![forbid(unsafe_code)]

use egui::{Align, Id, Layout};

use crate::state::{now_unix_ms, relative_time, AppState, PopupTab};
use crate::ui::icons::Icon;
use crate::ui::theme::{space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    let now = now_unix_ms();
    w::page_header(
        ui,
        pal,
        "Network",
        "Peer-to-peer over your local network. Nothing goes through the cloud.",
        |_| {},
    );

    w::group(ui, pal, |ui| {
        let mut active = !state.settings.connections_paused;
        w::row(
            ui,
            pal,
            Some((Icon::Network, if active { pal.accent } else { pal.orange })),
            "MeshLink Network",
            Some(if active {
                "Discovering and accepting connections from paired devices"
            } else {
                "Paused — paired devices can't connect until you turn this back on"
            }),
            |ui| {
                if w::toggle(ui, pal, &mut active).changed() {
                    actions.push(UiAction::SetPaused(!active));
                }
            },
        );
    });

    w::section(ui, pal, "This Computer", |_| {});
    w::group(ui, pal, |ui| {
        w::kv_row(ui, pal, "Name", &state.local_name, false);
        w::row_separator(ui, pal, 0.0);
        w::kv_row(
            ui,
            pal,
            "Platform",
            AppState::platform_full_label(crate::platform::local_platform()),
            false,
        );
        w::row_separator(ui, pal, 0.0);
        w::kv_row(ui, pal, "Device ID", &state.local_device_id.short(), true);
        w::row_separator(ui, pal, 0.0);
        w::kv_row(ui, pal, "Listen port", &state.listen_port.to_string(), true);
        w::row_separator(ui, pal, 0.0);
        w::kv_row(ui, pal, "Discovery", "mDNS on the local network", false);
        w::row_separator(ui, pal, 0.0);
        w::kv_row(ui, pal, "Encryption", "Noise · X25519 · AES-256-GCM", false);
    });

    w::section(ui, pal, "Connections", |ui| {
        if w::Btn::new("Manage Devices")
            .kind(w::Kind::Plain)
            .show(ui, pal)
            .clicked()
        {
            actions.push(UiAction::Navigate(PopupTab::Devices));
        }
    });
    w::group(ui, pal, |ui| {
        if state.paired_devices.is_empty() {
            w::row(
                ui,
                pal,
                Some((Icon::Devices, pal.gray)),
                "No paired devices",
                Some("Pair a device to see its connection here."),
                |_| {},
            );
        }
        let mut devs: Vec<_> = state.paired_devices.values().collect();
        devs.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
        for (i, dev) in devs.iter().enumerate() {
            if i > 0 {
                w::row_separator(ui, pal, 46.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.set_min_height(48.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                w::device_avatar(
                    ui,
                    pal,
                    Id::new(("net_dev", dev.device_id.short())),
                    dev.platform,
                    dev.online,
                    32.0,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    w::label_trunc(ui, w::body(&dev.name, pal));
                    let addr = dev
                        .addr
                        .map(|a| a.to_string())
                        .unwrap_or_else(|| "No address yet".into());
                    ui.label(
                        egui::RichText::new(addr)
                            .monospace()
                            .color(pal.text_tertiary),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if dev.online {
                        w::pill(ui, pal, "Connected", pal.green);
                    } else {
                        let seen = dev
                            .last_seen_unix_ms
                            .map(|t| format!("Seen {}", relative_time(t, now)))
                            .unwrap_or_else(|| "Offline".into());
                        ui.label(w::caption(seen, pal));
                    }
                });
            });
        }
    });

    w::section(ui, pal, "When You're Away From Wi-Fi", |_| {});
    w::group(ui, pal, |ui| {
        w::row(
            ui,
            pal,
            Some((Icon::Hotspot, pal.green)),
            "Phone Hotspot",
            Some(state.hotspot_status.as_str()),
            |ui| {
                if w::icon_button(ui, pal, Icon::ChevronRight, "Open Hotspot").clicked() {
                    actions.push(UiAction::Navigate(PopupTab::Hotspot));
                }
            },
        );
        w::row_separator(ui, pal, 34.0);
        w::row(
            ui,
            pal,
            Some((Icon::Bluetooth, pal.accent)),
            "Bluetooth",
            Some("Used to wake your phone's hotspot and for call audio"),
            |ui| {
                if w::Btn::new("Open Settings…").show(ui, pal).clicked() {
                    actions.push(UiAction::OpenOsSettings("bluetooth"));
                }
            },
        );
    });
    ui.add_space(space::LG);
}
