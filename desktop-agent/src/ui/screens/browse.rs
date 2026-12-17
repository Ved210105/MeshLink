//! Browse Files — folders and photos that other devices share.
#![forbid(unsafe_code)]

use std::time::Duration;

use egui::{Align, CornerRadius, Id, Layout, Rect, Sense, Vec2};

use crate::state::{now_unix_ms, relative_time, AppState};
use crate::ui::icons::{self, Icon};
use crate::ui::screens::{human_size, UiTextures};
use crate::ui::theme::{radius, space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

const SLOW: Duration = Duration::from_secs(8);

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    tex: &UiTextures<'_>,
    actions: &mut Vec<UiAction>,
) {
    w::page_header(
        ui,
        pal,
        "Browse Files",
        "Look through files and photos on your other devices.",
        |ui| {
            if w::Btn::new("Downloads")
                .icon(Icon::Folder)
                .show(ui, pal)
                .clicked()
            {
                actions.push(UiAction::OpenDownloads);
            }
        },
    );

    w::group(ui, pal, |ui| {
        let mut on = state.settings.share_files;
        w::row(
            ui,
            pal,
            Some((Icon::Shield, pal.accent)),
            "Share My Files",
            Some("Let your paired devices view and download this computer's personal folders"),
            |ui| {
                if w::toggle(ui, pal, &mut on).changed() {
                    actions.push(UiAction::SetShareFiles(on));
                }
            },
        );
    });

    w::section(ui, pal, "Device", |_| {});
    let b = &state.file_browser;
    if state.connected_peers.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Devices,
                "No devices online",
                "Open MeshLink on a paired device on the same Wi-Fi.",
                |_| {},
            );
        });
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::SM);
        for p in state.connected_peers.values() {
            let mut btn = w::Btn::new(&p.name).icon(w::platform_icon(p.platform));
            if b.device == Some(p.device_id) {
                btn = btn.kind(w::Kind::Primary);
            }
            if btn.show(ui, pal).clicked() {
                actions.push(UiAction::BrowseDevice(p.device_id));
            }
        }
    });
    let Some(device) = b.device else {
        return;
    };
    ui.add_space(space::MD);

    // Breadcrumbs.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        if w::Btn::new("All")
            .kind(w::Kind::Plain)
            .show(ui, pal)
            .clicked()
        {
            actions.push(UiAction::BrowseUp(0));
        }
        for (i, (_, name)) in b.stack.iter().enumerate() {
            icons::show(ui, Icon::ChevronRight, 11.0, pal.text_tertiary);
            let short = crate::ui::screens::truncate_chars(name, 28);
            if w::Btn::new(&short)
                .kind(w::Kind::Plain)
                .show(ui, pal)
                .clicked()
            {
                actions.push(UiAction::BrowseUp(i + 1));
            }
        }
        if w::icon_button(ui, pal, Icon::Refresh, "Refresh").clicked() {
            actions.push(UiAction::BrowseUp(b.stack.len()));
        }
    });
    ui.add_space(space::SM);

    if let Some(e) = &b.error {
        w::banner(
            ui,
            pal,
            Id::new("browse_error"),
            w::Tone::Warning,
            Icon::Warning,
            "Can't open this",
            e,
            |_| {},
        );
    } else if let Some(since) = b.loading_since {
        let slow = since.elapsed() >= SLOW;
        if !slow {
            ui.ctx().request_repaint_after(SLOW - since.elapsed());
        }
        ui.label(w::secondary(
            if slow {
                "No answer. That device may need the latest MeshLink."
            } else {
                "Loading…"
            },
            pal,
        ));
        ui.add_space(space::SM);
    }

    let photos = !b.entries.is_empty() && b.entries.iter().all(|e| e.has_thumb);
    if photos {
        photo_grid(ui, pal, state, tex, device, actions);
    } else if !b.entries.is_empty() {
        let now = now_unix_ms();
        w::card(ui, pal, |ui| {
            for (i, e) in b.entries.iter().enumerate() {
                if i > 0 {
                    w::row_separator(ui, pal, 42.0);
                }
                let mut download = false;
                let resp = w::list_row(ui, pal, Id::new(("browse", e.path.as_str())), |ui| {
                    ui.horizontal(|ui| {
                        let (icon, color) = if e.is_dir {
                            (Icon::Folder, pal.accent)
                        } else {
                            (Icon::Text, pal.gray)
                        };
                        w::soft_well(ui, icon, color, 30.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !e.is_dir {
                                download =
                                    w::icon_button(ui, pal, Icon::ArrowDown, "Download").clicked();
                            }
                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                w::label_trunc(ui, w::body(e.name.as_str(), pal));
                                let mut info = if e.is_dir {
                                    "Folder".to_owned()
                                } else {
                                    human_size(e.size)
                                };
                                if e.modified_unix_ms > 0 {
                                    info +=
                                        &format!(" · {}", relative_time(e.modified_unix_ms, now));
                                }
                                ui.label(w::caption(info, pal));
                            });
                        });
                    });
                });
                if download {
                    actions.push(UiAction::BrowseDownload(e.path.as_str().to_owned()));
                } else if e.is_dir && resp.clicked() {
                    actions.push(UiAction::BrowseOpen(
                        e.path.as_str().to_owned(),
                        e.name.as_str().to_owned(),
                    ));
                }
            }
        });
    } else if b.loading_since.is_none() && b.error.is_none() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Folder,
                "Nothing here",
                "This folder is empty.",
                |_| {},
            );
        });
    }
    if b.more && b.loading_since.is_none() {
        ui.add_space(space::SM);
        if w::Btn::new("Show More").show(ui, pal).clicked() {
            actions.push(UiAction::BrowseMore);
        }
    }
    ui.add_space(space::SM);
    w::status_line(ui, pal, Id::new("browse_status"), &b.status);
}

fn photo_grid(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    tex: &UiTextures<'_>,
    device: meshlink_proto::DeviceId,
    actions: &mut Vec<UiAction>,
) {
    let b = &state.file_browser;
    let gap = space::SM;
    let avail = ui.available_width();
    let cols = ((avail + gap) / (128.0 + gap)).floor().max(1.0);
    let side = ((avail - gap * (cols - 1.0)) / cols).floor();
    ui.label(w::caption("Click a photo or video to download it.", pal));
    for row in b.entries.chunks(cols as usize) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for e in row {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let path = e.path.as_str();
                let rounding = CornerRadius::same(radius::SM);
                ui.painter().rect_filled(rect, rounding, pal.field);
                if let Some(t) = tex.browse_thumbs.get(path) {
                    // Fill the square, cropping the longer side.
                    let s = t.size_vec2();
                    let short = s.x.min(s.y);
                    let uv = Rect::from_center_size(
                        egui::pos2(0.5, 0.5),
                        Vec2::new(short / s.x, short / s.y),
                    );
                    egui::Image::new((t.id(), rect.size()))
                        .uv(uv)
                        .corner_radius(rounding)
                        .paint_at(ui, rect);
                } else {
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(rect.center(), Vec2::splat(24.0)),
                        Icon::Image,
                        pal.text_tertiary,
                    );
                    if !b.thumbs_asked.contains(path) {
                        actions.push(UiAction::BrowseThumb(device, path.to_owned()));
                    }
                }
                let resp = resp.on_hover_text(format!("{} · {}", e.name, human_size(e.size)));
                if resp.clicked() {
                    actions.push(UiAction::BrowseDownload(path.to_owned()));
                }
            }
        });
    }
}
