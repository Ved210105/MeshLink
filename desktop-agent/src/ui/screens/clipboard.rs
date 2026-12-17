//! Clipboard — universal clipboard controls and shared history.
#![forbid(unsafe_code)]

use std::collections::HashMap;

use egui::{Align, CornerRadius, Id, Layout, TextureHandle, Vec2};
use meshlink_engine::ClipPayload;
use meshlink_proto::ClipId;

use crate::state::AppState;
use crate::ui::icons::Icon;
use crate::ui::theme::{space, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    thumbs: &HashMap<ClipId, TextureHandle>,
    actions: &mut Vec<UiAction>,
) {
    w::page_header(
        ui,
        pal,
        "Clipboard",
        "Copy on one device, paste on another. Passwords and private copies are skipped.",
        |ui| {
            if w::Btn::primary("Send Clipboard")
                .icon(Icon::Send)
                .show(ui, pal)
                .clicked()
            {
                actions.push(UiAction::SendClipboardNow);
            }
        },
    );

    w::group(ui, pal, |ui| {
        let mut text = state.settings.sync_clipboard_text;
        w::row(
            ui,
            pal,
            Some((Icon::Text, pal.orange)),
            "Sync Text",
            Some("Share copied text automatically"),
            |ui| {
                if w::toggle(ui, pal, &mut text).changed() {
                    actions.push(UiAction::SetSyncClipboardText(text));
                }
            },
        );
        w::row_separator(ui, pal, 34.0);
        let mut img = state.settings.sync_clipboard_images;
        w::row(
            ui,
            pal,
            Some((Icon::Image, pal.purple)),
            "Sync Images",
            Some("Share screenshots and copied images"),
            |ui| {
                if w::toggle(ui, pal, &mut img).changed() {
                    actions.push(UiAction::SetSyncClipboardImages(img));
                }
            },
        );
    });
    if !state.clipboard_status.is_empty() {
        ui.add_space(space::SM);
        w::status_line(ui, pal, Id::new("clip_status"), &state.clipboard_status);
    }

    w::section(ui, pal, "History", |ui| {
        if !state.clip_history.is_empty()
            && w::Btn::new("Clear")
                .kind(w::Kind::Plain)
                .show(ui, pal)
                .clicked()
        {
            actions.push(UiAction::ClearHistory);
        }
    });
    if state.clip_history.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Clipboard,
                "Nothing copied yet",
                "Copy text or an image on any paired device and it shows up here.",
                |_| {},
            );
        });
        return;
    }
    w::group(ui, pal, |ui| {
        for (idx, item) in state.clip_history.items().enumerate() {
            if idx > 0 {
                w::row_separator(ui, pal, 58.0);
            }
            let id = Id::new(("clip", item.id.0));
            let resp = w::appear(ui, id, |ui| {
                w::list_row(ui, pal, id, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(t) = thumbs.get(&item.id) {
                            ui.add(
                                egui::Image::new((t.id(), Vec2::splat(40.0)))
                                    .corner_radius(CornerRadius::same(8))
                                    .maintain_aspect_ratio(true),
                            );
                        } else {
                            let is_img = matches!(item.payload, ClipPayload::Image { .. });
                            w::soft_well(
                                ui,
                                if is_img { Icon::Image } else { Icon::Text },
                                pal.orange,
                                40.0,
                            );
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(w::body(&item.preview, pal)).truncate());
                            ui.label(w::caption(format!("From {}", item.origin_name), pal));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if w::Btn::new("Copy").icon(Icon::Copy).show(ui, pal).clicked() {
                                actions.push(UiAction::RecopyHistory(idx));
                            }
                        });
                    });
                })
            });
            if resp.double_clicked() {
                actions.push(UiAction::RecopyHistory(idx));
            }
        }
    });
}
