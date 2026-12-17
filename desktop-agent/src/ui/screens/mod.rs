//! Every destination of the MeshLink Hub window, built from [`crate::ui::widgets`].
#![forbid(unsafe_code)]

mod activity;
mod board;
#[cfg(test)]
pub(crate) use board::open_editor_for_tests;
mod browse;
mod calls;
mod clipboard;
mod contacts;
mod devices;
mod files;
mod home;
mod hotspot;
pub(crate) mod messages;
mod network;
mod notifications;
mod screen;
mod settings;

use std::collections::HashMap;

use egui::{Color32, CornerRadius, TextureHandle, Vec2};
use meshlink_proto::msg::CallLogKind;
use meshlink_proto::{ClipId, DeviceId};

use crate::state::{AppState, MirroredNotif, PopupTab};
use crate::ui::icons::Icon;
use crate::ui::theme::Palette;
use crate::ui::widgets as w;
use crate::ui::UiAction;

/// Texture references handed from `PopupWindow` into the pure safe view functions.
pub struct UiTextures<'a> {
    pub qr: Option<&'a TextureHandle>,
    pub browse_thumbs: &'a HashMap<String, TextureHandle>,
    pub clip_thumbs: &'a HashMap<ClipId, TextureHandle>,
    pub notif_icons_scoped: &'a HashMap<(DeviceId, String), TextureHandle>,
    pub notif_icons_pkg: &'a HashMap<String, TextureHandle>,
    pub remote_screen: Option<&'a TextureHandle>,
}

impl<'a> UiTextures<'a> {
    pub fn notif_icon(&self, from_id: DeviceId, pkg: &str) -> Option<&'a TextureHandle> {
        self.notif_icons_scoped
            .get(&(from_id, pkg.to_owned()))
            .or_else(|| self.notif_icons_pkg.get(pkg))
    }
}

pub fn render_screen_content(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    tex: &UiTextures<'_>,
    next_sms_req: &mut u32,
    actions: &mut Vec<UiAction>,
) {
    match state.active_tab {
        PopupTab::Overview => home::render(ui, pal, state, tex, actions),
        PopupTab::Widgets => board::render(ui, pal, state, tex, actions),
        PopupTab::Devices => devices::render(ui, pal, state, tex.qr, actions),
        PopupTab::Network => network::render(ui, pal, state, actions),
        PopupTab::Notifications => notifications::render(ui, pal, state, tex, actions),
        PopupTab::Messages => messages::render(ui, pal, state, next_sms_req, actions),
        PopupTab::CallsMessages => calls::render(ui, pal, state, next_sms_req, actions),
        PopupTab::Contacts => contacts::render(ui, pal, state, actions),
        PopupTab::ScreenSharing => screen::render(ui, pal, state, tex.remote_screen, actions),
        PopupTab::FileTransfers => files::render(ui, pal, state, actions),
        PopupTab::BrowseFiles => browse::render(ui, pal, state, tex, actions),
        PopupTab::Clipboard => clipboard::render(ui, pal, state, tex.clip_thumbs, actions),
        PopupTab::Hotspot => hotspot::render(ui, pal, state, actions),
        PopupTab::Activity => activity::render(ui, pal, state, actions),
        PopupTab::Settings => settings::render(ui, pal, state, actions),
    }
}

/// Global attention banners shown at the top of relevant pages (Find My Device, screen consent).
pub(crate) fn attention_banners(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    actions: &mut Vec<UiAction>,
    include_screen_request: bool,
) {
    if let Some((_, who)) = &state.ringing_from {
        w::banner(
            ui,
            pal,
            egui::Id::new("banner_ringing"),
            w::Tone::Warning,
            Icon::Speaker,
            "This computer is ringing",
            &format!("{who} is using Find My Device."),
            |ui| {
                if w::Btn::new("Stop Ringing")
                    .kind(w::Kind::Destructive)
                    .show(ui, pal)
                    .clicked()
                {
                    actions.push(UiAction::StopLocalRing);
                }
            },
        );
    }
    if include_screen_request {
        if let Some((_, requester)) = &state.pending_screen_request {
            w::banner(
                ui,
                pal,
                egui::Id::new("banner_screen_req"),
                w::Tone::Warning,
                Icon::Screen,
                &format!("{requester} wants to view your screen"),
                "Your screen is shared end-to-end encrypted over the local network only.",
                |ui| {
                    if w::Btn::new("Ignore").show(ui, pal).clicked() {
                        actions.push(UiAction::IgnoreScreenRequest);
                    }
                    if w::Btn::primary("Allow").show(ui, pal).clicked() {
                        actions.push(UiAction::StartScreenShare);
                    }
                },
            );
        }
    }
}

/// App icon from the mirrored PNG, or a deterministic monogram.
pub(crate) fn notif_icon(
    ui: &mut egui::Ui,
    pal: &Palette,
    tex: &UiTextures<'_>,
    n: &MirroredNotif,
    size: f32,
) {
    if let Some(t) = tex.notif_icon(n.from_id, &n.app_package) {
        ui.add(
            egui::Image::new((t.id(), Vec2::splat(size)))
                .corner_radius(CornerRadius::same((size * 0.24) as u8)),
        );
    } else {
        w::monogram(ui, pal, &n.app_name, size, true);
    }
}

// ============================================================================
// Formatting helpers
// ============================================================================

pub(crate) fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub(crate) fn format_duration(secs: u32) -> String {
    if secs >= 3600 {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

pub(crate) fn call_kind(pal: &Palette, kind: CallLogKind) -> (&'static str, Color32, Icon) {
    match kind {
        CallLogKind::Incoming => ("Incoming", pal.text_secondary, Icon::ArrowDown),
        CallLogKind::Outgoing => ("Outgoing", pal.text_secondary, Icon::ArrowUp),
        CallLogKind::Missed => ("Missed", pal.red, Icon::ArrowDown),
        CallLogKind::Rejected => ("Declined", pal.orange, Icon::Close),
        CallLogKind::Blocked => ("Blocked", pal.text_tertiary, Icon::Close),
        CallLogKind::Unknown(_) => ("Call", pal.text_tertiary, Icon::Phone),
    }
}

pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

/// One card panel of a [`panel_grid`].
pub(crate) type Panel<'a, T> = Box<dyn FnOnce(&mut egui::Ui, &mut T) + 'a>;

/// Columns [`panel_grid`] will use for `n` panels at the current width: 1, 2 or `n`.
pub(crate) fn panel_grid_cols(ui: &egui::Ui, min_w: f32, n: usize) -> usize {
    let n = n.max(1);
    let gap = ui.spacing().item_spacing.x.max(8.0);
    let fits = |cols: usize| ui.available_width() + gap >= cols as f32 * (min_w + gap);
    if fits(n) {
        n
    } else if n.is_multiple_of(2) && fits(2) {
        2
    } else {
        1
    }
}

/// Lay `panels` out in as many equal columns as fit (`min_w` each), keeping rows even: 1, 2 or
/// all-in-one-row. Narrow windows stack, wide ones put everything side by side.
pub(crate) fn panel_grid<T>(
    ui: &mut egui::Ui,
    shared: &mut T,
    min_w: f32,
    panels: Vec<Panel<'_, T>>,
) {
    let cols = panel_grid_cols(ui, min_w, panels.len());
    if cols == 1 {
        for (i, panel) in panels.into_iter().enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            panel(ui, shared);
        }
        return;
    }
    let mut it = panels.into_iter();
    let mut first = true;
    loop {
        let row: Vec<Panel<'_, T>> = it.by_ref().take(cols).collect();
        if row.is_empty() {
            break;
        }
        if !first {
            ui.add_space(8.0);
        }
        first = false;
        ui.columns(cols, |cs| {
            for (c, panel) in cs.iter_mut().zip(row) {
                c.spacing_mut().item_spacing.y = 8.0;
                panel(c, shared);
            }
        });
    }
}

/// A fixed-width `left` column beside a `right` column that takes the rest of the width.
pub(crate) fn split_columns<T>(
    ui: &mut egui::Ui,
    shared: &mut T,
    left_w: f32,
    left: impl FnOnce(&mut egui::Ui, &mut T),
    right: impl FnOnce(&mut egui::Ui, &mut T),
) {
    let gap = crate::ui::theme::space::LG;
    let top = ui.cursor().min;
    let total = ui.available_width();
    let h = ui.available_height().max(0.0);
    let left_w = left_w.min(total - gap - 160.0).max(0.0);
    let lr = egui::Rect::from_min_size(top, Vec2::new(left_w, h));
    let rr = egui::Rect::from_min_size(
        egui::pos2(top.x + left_w + gap, top.y),
        Vec2::new(total - left_w - gap, h),
    );
    let column = |rect| {
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min))
    };
    let mut lu = ui.new_child(column(lr));
    left(&mut lu, shared);
    let mut ru = ui.new_child(column(rr));
    right(&mut ru, shared);
    let bottom = lu.min_rect().bottom().max(ru.min_rect().bottom());
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(
        top,
        egui::pos2(top.x + total, bottom),
    ));
}
