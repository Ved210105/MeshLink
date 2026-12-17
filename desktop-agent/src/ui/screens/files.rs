//! File Transfers — recipient, drop zone, live transfer list.
#![forbid(unsafe_code)]

use egui::{Align, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Sense, Stroke, Vec2};

use crate::state::{AppState, TransferStatus};
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::screens::{format_duration, human_size};
use crate::ui::theme::{mix, radius, space, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    w::page_header(
        ui,
        pal,
        "File Transfers",
        "Encrypted over your network, verified with SHA-256, resumed automatically.",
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

    // Recipient.
    w::section(ui, pal, "Send To", |_| {});
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(space::SM, space::SM);
        chip(
            ui,
            pal,
            Id::new("ft_all"),
            Icon::Devices,
            "All Connected",
            state.file_target.is_none(),
            true,
            || {
                actions.push(UiAction::SetFileTarget(None));
            },
        );
        let mut devs: Vec<_> = state.paired_devices.values().collect();
        devs.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
        for dev in devs {
            let selected = state.file_target == Some(dev.device_id);
            chip(
                ui,
                pal,
                Id::new(("ft", dev.device_id.short())),
                w::platform_icon(dev.platform),
                &dev.name,
                selected,
                dev.online,
                || {
                    actions.push(UiAction::SetFileTarget(Some(dev.device_id)));
                },
            );
        }
    });
    if let Some(t) = state.file_target {
        if state.paired_devices.get(&t).is_some_and(|d| !d.online) {
            ui.add_space(space::XS);
            ui.label(w::caption(
                "This device is offline — files will wait and send when it reconnects.",
                pal,
            ));
        }
    }
    ui.add_space(space::MD);

    // Drop zone with live drag-over feedback.
    let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
    let t = motion::spring_bool(ui.ctx(), Id::new("dropzone"), hovering, motion::SMOOTH);
    let out = Frame::new()
        .fill(mix(pal.surface, with_alpha(pal.accent, 30), t))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::symmetric(20, 26))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                let lift = -4.0 * t;
                ui.painter().circle_filled(
                    r.center() + Vec2::new(0.0, lift),
                    24.0,
                    with_alpha(pal.accent, (36.0 + 30.0 * t) as u8),
                );
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(r.center() + Vec2::new(0.0, lift), Vec2::splat(22.0)),
                    Icon::ArrowUp,
                    pal.accent,
                );
                ui.add_space(space::SM);
                ui.label(w::headline(
                    if hovering {
                        "Release to send"
                    } else {
                        "Drop files here"
                    },
                    pal,
                ));
                ui.label(w::secondary("or choose files from your computer", pal));
                ui.add_space(space::MD);
                if w::Btn::primary("Choose Files…").show(ui, pal).clicked() {
                    actions.push(UiAction::PickAndSendFiles);
                }
            });
        });
    dashed_border(ui, out.response.rect, mix(pal.stroke, pal.accent, t));

    // Transfers.
    w::section(ui, pal, "Transfers", |ui| {
        if state
            .transfers
            .iter()
            .any(|t| t.status != TransferStatus::Active)
            && w::Btn::new("Clear Finished")
                .kind(w::Kind::Plain)
                .show(ui, pal)
                .clicked()
        {
            actions.push(UiAction::ClearTransfers);
        }
    });
    if state.transfers.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Files,
                "No transfers yet",
                &format!(
                    "Files you receive are saved to {}.",
                    state.download_dir.display()
                ),
                |_| {},
            );
        });
        return;
    }
    w::group(ui, pal, |ui| {
        for (i, t) in state.transfers.iter().enumerate() {
            if i > 0 {
                w::row_separator(ui, pal, 46.0);
            }
            let (peer_name, _) = state.peer_identity(t.peer);
            w::appear(ui, Id::new(("xfer", t.file_id)), |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (icon, color) = match t.status {
                        TransferStatus::Active => (
                            if t.incoming {
                                Icon::ArrowDown
                            } else {
                                Icon::ArrowUp
                            },
                            pal.accent,
                        ),
                        TransferStatus::Done => (Icon::Check, pal.green),
                        TransferStatus::Failed(_) => (Icon::Warning, pal.red),
                    };
                    w::soft_well(ui, icon, color, 32.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            w::label_trunc(ui, w::body(&t.name, pal));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if let (TransferStatus::Done, Some(p)) = (&t.status, &t.path) {
                                    if w::icon_button(ui, pal, Icon::Search, "Show in folder")
                                        .clicked()
                                    {
                                        actions.push(UiAction::RevealFile(p.clone()));
                                    }
                                    if w::Btn::new("Open").show(ui, pal).clicked() {
                                        actions.push(UiAction::OpenFile(p.clone()));
                                    }
                                }
                            });
                        });
                        let dir = if t.incoming { "From" } else { "To" };
                        match &t.status {
                            TransferStatus::Active => {
                                let frac = if t.total == 0 {
                                    0.0
                                } else {
                                    (t.done as f32 / t.total as f32).clamp(0.0, 1.0)
                                };
                                w::progress(
                                    ui,
                                    pal,
                                    Id::new(("xfer_p", t.file_id)),
                                    frac,
                                    pal.accent,
                                );
                                let speed = if t.speed_bps >= 1024.0 * 1024.0 {
                                    format!("{:.1} MB/s", t.speed_bps / (1024.0 * 1024.0))
                                } else if t.speed_bps >= 1024.0 {
                                    format!("{:.0} KB/s", t.speed_bps / 1024.0)
                                } else {
                                    "Starting…".to_string()
                                };
                                let eta = t
                                    .eta_secs()
                                    .map(|s| format!(" · {} left", format_duration(s as u32)))
                                    .unwrap_or_default();
                                ui.label(w::caption(
                                    format!(
                                        "{dir} {peer_name} · {} of {} · {speed}{eta}",
                                        human_size(t.done),
                                        human_size(t.total)
                                    ),
                                    pal,
                                ));
                            }
                            TransferStatus::Done => {
                                ui.label(w::caption(
                                    format!("{dir} {peer_name} · {} · Done", human_size(t.total)),
                                    pal,
                                ));
                            }
                            TransferStatus::Failed(reason) => {
                                ui.label(
                                    w::caption(
                                        format!("{dir} {peer_name} · Failed: {reason}"),
                                        pal,
                                    )
                                    .color(pal.red),
                                );
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn chip(
    ui: &mut egui::Ui,
    pal: &Palette,
    id: Id,
    icon: Icon,
    label: &str,
    selected: bool,
    online: bool,
    on_click: impl FnOnce(),
) {
    let font = crate::ui::theme::font_medium(12.5);
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, egui::Color32::PLACEHOLDER);
    let size = Vec2::new(g.size().x + 44.0, 30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let sel = motion::spring_bool(ui.ctx(), id.with("sel"), selected, motion::SNAPPY);
    let hov = motion::spring_bool(ui.ctx(), id.with("hov"), resp.hovered(), motion::SNAPPY);
    let p = ui.painter();
    let fill = mix(mix(pal.fill, pal.fill_hover, hov), pal.accent, sel);
    p.rect_filled(rect, CornerRadius::same(radius::PILL), fill);
    let fg = mix(
        if online { pal.text } else { pal.text_tertiary },
        pal.text_on_accent,
        sel,
    );
    icons::paint(
        p,
        Rect::from_center_size(
            Pos2::new(rect.left() + 18.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        icon,
        fg,
    );
    p.galley(
        Pos2::new(rect.left() + 32.0, rect.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    if resp.clicked() {
        on_click();
    }
}

fn dashed_border(ui: &egui::Ui, rect: Rect, color: egui::Color32) {
    let r = rect.shrink(0.5);
    let rad = f32::from(radius::LG);
    // Approximate rounded-rect outline, then dash it.
    let mut pts = Vec::new();
    let corners = [
        (Pos2::new(r.right() - rad, r.top() + rad), -90.0_f32),
        (Pos2::new(r.right() - rad, r.bottom() - rad), 0.0),
        (Pos2::new(r.left() + rad, r.bottom() - rad), 90.0),
        (Pos2::new(r.left() + rad, r.top() + rad), 180.0),
    ];
    for (c, a0) in corners {
        for k in 0..=6 {
            let a = (a0 + 90.0 * k as f32 / 6.0).to_radians();
            pts.push(Pos2::new(c.x + rad * a.cos(), c.y + rad * a.sin()));
        }
    }
    pts.push(pts[0]);
    let shapes = egui::Shape::dashed_line(&pts, Stroke::new(1.5_f32, color), 6.0, 5.0);
    for s in shapes {
        ui.painter().add(s);
    }
}
