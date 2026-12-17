//! Screen Sharing — share this screen, view another device, consent prompts.
#![forbid(unsafe_code)]

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Sense, Stroke,
    TextureHandle, Vec2,
};

use crate::state::AppState;
use crate::ui::icons::Icon;
use crate::ui::motion;
use crate::ui::screens::attention_banners;
use crate::ui::theme::{font_medium, radius, space, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    screen_tex: Option<&TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    w::page_header(
        ui,
        pal,
        "Screen Sharing",
        "End-to-end encrypted on your local network, only with your permission.",
        |_| {},
    );
    attention_banners(ui, pal, state, actions, true);

    // Live viewer first when active — it is the content the user came for.
    if let Some(remote) = &state.remote_screen {
        viewer(ui, pal, remote, screen_tex, actions);
        ui.add_space(space::LG);
    }

    w::section(ui, pal, "Share This Computer", |_| {});
    w::card(ui, pal, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let color = if state.sharing_screen {
                pal.green
            } else {
                pal.teal
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            if state.sharing_screen {
                let k = motion::pulse(ui.ctx());
                ui.painter().circle_filled(
                    rect.center(),
                    22.0,
                    with_alpha(color, (30.0 + 30.0 * k) as u8),
                );
            } else {
                ui.painter()
                    .circle_filled(rect.center(), 22.0, with_alpha(color, 34));
            }
            crate::ui::icons::paint(
                ui.painter(),
                Rect::from_center_size(rect.center(), Vec2::splat(22.0)),
                Icon::Screen,
                color,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(w::headline(
                    if state.sharing_screen {
                        "Sharing your screen"
                    } else {
                        "Not sharing"
                    },
                    pal,
                ));
                w::label_wrap(ui, w::secondary(&state.screen_status, pal));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.sharing_screen {
                    if w::Btn::new("Stop Sharing")
                        .kind(w::Kind::Destructive)
                        .show(ui, pal)
                        .clicked()
                    {
                        actions.push(UiAction::StopScreenShare);
                    }
                } else if w::Btn::primary("Start Sharing").show(ui, pal).clicked() {
                    actions.push(UiAction::StartScreenShare);
                }
            });
        });
        if let Some(granted) = crate::platform::screen_capture_permission_granted() {
            if !granted {
                ui.add_space(space::MD);
                w::row_separator(ui, pal, 0.0);
                ui.add_space(space::SM);
                ui.horizontal(|ui| {
                    crate::ui::icons::show(ui, Icon::Warning, 14.0, pal.orange);
                    ui.label(w::secondary(
                        "Screen Recording permission is required to share this screen.",
                        pal,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::Btn::new("Open Settings…").show(ui, pal).clicked() {
                            actions.push(UiAction::OpenOsSettings("screen"));
                        }
                    });
                });
            }
        }
    });

    w::section(ui, pal, "View Another Device", |_| {});
    w::group(ui, pal, |ui| {
        if state.connected_peers.is_empty() {
            w::row(
                ui,
                pal,
                Some((Icon::Devices, pal.gray)),
                "No devices online",
                Some("Devices connected on your network can be viewed here."),
                |_| {},
            );
        }
        for (i, peer) in state.connected_peers.values().enumerate() {
            if i > 0 {
                w::row_separator(ui, pal, 44.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.set_min_height(46.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                w::device_avatar(
                    ui,
                    pal,
                    Id::new(("scr_peer", peer.device_id.short())),
                    peer.platform,
                    true,
                    30.0,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    w::label_trunc(ui, w::body(&peer.name, pal));
                    ui.label(w::caption(
                        AppState::platform_full_label(peer.platform),
                        pal,
                    ));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let viewing = state
                        .remote_screen
                        .as_ref()
                        .is_some_and(|r| r.from == peer.device_id);
                    if viewing {
                        w::pill(ui, pal, "Viewing", pal.green);
                    } else if w::Btn::new("Request")
                        .kind(w::Kind::Tinted)
                        .show(ui, pal)
                        .clicked()
                    {
                        actions.push(UiAction::RequestPeerScreen(peer.device_id));
                    }
                });
            });
        }
    });
}

fn viewer(
    ui: &mut egui::Ui,
    pal: &Palette,
    remote: &crate::state::RemoteScreenFrame,
    screen_tex: Option<&TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    let (dw, dh) = if remote.width > 0 && remote.height > 0 {
        (f32::from(remote.width), f32::from(remote.height))
    } else if let Some(t) = screen_tex {
        let s = t.size_vec2();
        (s.x, s.y)
    } else {
        (16.0, 10.0)
    };
    let avail_w = ui.available_width();
    // As big as the window allows: the stage runs down to the bottom of the page.
    let max_h = ui.available_height().max(280.0);
    let scale = (avail_w / dw).min(max_h / dh).min(2.0);
    let stage_h = (dh * scale).max(220.0);
    Frame::new()
        .fill(Color32::from_rgb(12, 12, 14))
        .corner_radius(CornerRadius::same(radius::LG))
        .shadow(pal.shadow_md())
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, stage_h), Sense::hover());
            if let Some(t) = screen_tex {
                let img = Rect::from_center_size(rect.center(), Vec2::new(dw * scale, dh * scale));
                ui.painter().image(
                    t.id(),
                    img,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Waiting for the first frame…",
                    font_medium(13.0),
                    Color32::from_gray(150),
                );
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
            // Floating glass control bar.
            let hover = ui.rect_contains_pointer(rect);
            let t = motion::spring_bool(
                ui.ctx(),
                Id::new("viewer_bar"),
                hover || screen_tex.is_none(),
                motion::SMOOTH,
            );
            let bar = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.bottom() - 34.0 + (1.0 - t) * 12.0),
                Vec2::new(380.0_f32.min(avail_w - 24.0), 44.0),
            );
            let mut bar_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            bar_ui.multiply_opacity(0.35 + 0.65 * t);
            Frame::new()
                .fill(crate::ui::theme::rgba(40, 40, 44, 205))
                .stroke(Stroke::new(
                    1.0_f32,
                    crate::ui::theme::rgba(255, 255, 255, 28),
                ))
                .corner_radius(CornerRadius::same(radius::PILL))
                .inner_margin(Margin::symmetric(14, 6))
                .show(&mut bar_ui, |ui| {
                    ui.set_width(bar.width() - 28.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, pal.green);
                        ui.label(
                            egui::RichText::new(&remote.from_name)
                                .font(font_medium(13.0))
                                .color(Color32::WHITE),
                        );
                        let fps = if remote.fps_est >= 0.5 {
                            format!("{:.0} fps", remote.fps_est)
                        } else {
                            "— fps".into()
                        };
                        ui.label(
                            egui::RichText::new(format!("{}×{} · {fps}", dw as u32, dh as u32))
                                .size(11.0)
                                .color(Color32::from_gray(170)),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::Btn::new("Stop")
                                .kind(w::Kind::Destructive)
                                .pill()
                                .show(ui, pal)
                                .clicked()
                            {
                                actions.push(UiAction::StopViewingScreen);
                            }
                        });
                    });
                });
        });
}
