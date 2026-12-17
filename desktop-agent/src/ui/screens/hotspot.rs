//! Hotspot — turn on the phone's hotspot remotely and join it.
#![forbid(unsafe_code)]

use egui::{Align, Id, Layout, Rect, Sense, Vec2};

use crate::state::AppState;
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::theme::{font_semibold, space, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    w::page_header(
        ui,
        pal,
        "Hotspot",
        "Turn on your phone's hotspot from here — over Wi-Fi, or Bluetooth when you're away from Wi-Fi.",
        |_| {},
    );
    let active = state.hotspot_creds.is_some();
    let busy = !active && state.hotspot_status != "Idle" && !state.hotspot_status.is_empty();

    w::card(ui, pal, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(space::LG);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(84.0), Sense::hover());
            let color = if active { pal.green } else { pal.accent };
            let k = if busy { motion::pulse(ui.ctx()) } else { 1.0 };
            ui.painter().circle_filled(
                r.center(),
                42.0,
                with_alpha(
                    color,
                    (if active { 40.0 } else { 26.0 } * (0.6 + 0.4 * k)) as u8,
                ),
            );
            ui.painter()
                .circle_filled(r.center(), 28.0, with_alpha(color, 60));
            icons::paint(
                ui.painter(),
                Rect::from_center_size(r.center(), Vec2::splat(30.0)),
                Icon::Hotspot,
                color,
            );
            ui.add_space(space::MD);
            ui.label(
                egui::RichText::new(if active {
                    "Hotspot On"
                } else if busy {
                    "Connecting…"
                } else {
                    "Hotspot Off"
                })
                .font(font_semibold(20.0))
                .color(pal.text),
            );
            ui.add(egui::Label::new(w::secondary(&state.hotspot_status, pal)).wrap());
            ui.add_space(space::LG);
            ui.horizontal(|ui| {
                let bw = if active { 360.0 } else { 220.0 };
                ui.add_space(((ui.available_width() - bw) / 2.0).max(0.0));
                if active {
                    if w::Btn::primary("Join Wi-Fi")
                        .icon(Icon::Network)
                        .large()
                        .show(ui, pal)
                        .clicked()
                    {
                        actions.push(UiAction::JoinHotspot);
                    }
                    if w::Btn::new("Turn Off")
                        .kind(w::Kind::DestructiveTinted)
                        .large()
                        .show(ui, pal)
                        .clicked()
                    {
                        actions.push(UiAction::StopHotspot);
                    }
                } else if w::Btn::primary("Turn On Phone Hotspot")
                    .large()
                    .min_width(220.0)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::TurnOnHotspot);
                }
            });
            ui.add_space(space::LG);
        });
    });

    if let Some(creds) = &state.hotspot_creds {
        w::section(ui, pal, "Network", |_| {});
        w::group(ui, pal, |ui| {
            w::kv_row(ui, pal, "Name", &creds.ssid, true);
            w::row_separator(ui, pal, 0.0);
            let reveal_key = Id::new("hotspot_reveal");
            let reveal: bool = ui.ctx().data(|d| d.get_temp(reveal_key)).unwrap_or(false);
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                ui.label(w::body("Password", pal).color(pal.text_secondary));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::icon_button(ui, pal, Icon::Copy, "Copy password").clicked() {
                        actions.push(UiAction::CopyHotspotPass);
                    }
                    if w::icon_button(ui, pal, Icon::Eye, if reveal { "Hide" } else { "Show" })
                        .clicked()
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(reveal_key, !reveal));
                    }
                    let shown = if reveal {
                        creds.passphrase.clone()
                    } else {
                        "•".repeat(creds.passphrase.chars().count().min(16))
                    };
                    ui.label(egui::RichText::new(shown).monospace().color(pal.text));
                });
            });
            w::row_separator(ui, pal, 0.0);
            w::kv_row(
                ui,
                pal,
                "Phone address",
                &format!("{}:{}", creds.go_ip, creds.port),
                true,
            );
        });
    }
}
