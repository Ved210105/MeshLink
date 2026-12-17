//! Widgets — a user-arranged board of live MeshLink widgets.
//!
//! Ten widget kinds, each in four sizes (S 1×1, M 2×1, L 2×2, XL 4×2) on a 2/4/6-column grid
//! that follows the window width. Everything is physical:
//!
//! * widgets cascade in with a bouncy pop, fade out and shrink away when removed;
//! * drag any widget: it lifts, tilts with the pointer's speed, stretches as it flies and lands
//!   with a jelly wobble while the others glide out of its way;
//! * Edit mode makes every widget wiggle (strength is a setting) with remove and resize badges;
//! * a size change morphs the frame on a spring and cross-fades the content.
//!
//! The look (Glass / Solid / Tinted / Gradient, colors, corners, spacing, titles) and motion
//! (wiggle, fade speed, Hub-wide animation style) are set in the Customize panel and persisted
//! in `widgets.bin` via [`UiAction::SaveWidgetBoard`].
#![forbid(unsafe_code)]

use egui::epaint::{Mesh, PathShape, PathStroke, Shape, Tessellator};
use egui::{
    Align, Align2, Color32, CornerRadius, Id, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2,
};
use meshlink_engine::ClipPayload;
use meshlink_proto::msg::{CallLogKind, Platform};

use crate::board::{
    self, FadeSpeed, Hue, Jiggle, WidgetBoard, WidgetInstance, WidgetKind, WidgetSize, WidgetStyle,
};
use crate::state::{now_unix_ms, relative_time, AppState, CallUiPhase, PopupTab, TransferStatus};
use crate::ui::icons::{self, Icon};
use crate::ui::motion::{self, Deform, MotionStyle, Spring};
use crate::ui::screens::{call_kind, truncate_chars, UiTextures};
use crate::ui::theme::{font_medium, font_regular, font_semibold, mix, space, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

/// One column of the customize panel.
type SectionFn<'a> = dyn Fn(&mut Ui, &mut WidgetBoard, &mut BoardUi, &mut bool) + 'a;

/// Board state that only matters while the Hub window is open (egui temp memory).
#[derive(Clone, Default)]
struct BoardUi {
    editing: bool,
    customize: bool,
    selected: Option<u32>,
    drag: Option<Drag>,
    /// Widgets fading out; removed from the board once invisible.
    removing: Vec<u32>,
    last_reorder: f64,
    last_drawn: f64,
    /// Bumped every time the page is entered so the arrival cascade replays.
    arrival_gen: u64,
    /// Size each widget had last frame (a change cross-fades its content).
    sizes: Vec<(u32, WidgetSize)>,
}

#[derive(Clone, Copy)]
struct Drag {
    id: u32,
    /// Pointer position relative to the widget's top-left corner when it was picked up.
    grab: Vec2,
}

/// Colors and detail level a widget's content is drawn with.
#[derive(Clone, Copy)]
struct Look {
    fg: Color32,
    fg2: Color32,
    fg3: Color32,
    hue: Color32,
    /// Track behind rings and bars.
    track: Color32,
    /// Content sits on a saturated (gradient) surface: use white controls.
    on_color: bool,
    level: u8,
    titles: bool,
}

/// Tests: show the board in Edit mode with the Customize panel open and `selected` picked.
#[cfg(test)]
pub(crate) fn open_editor_for_tests(ctx: &egui::Context, selected: u32) {
    ctx.data_mut(|d| {
        d.insert_temp(
            Id::new("widget_board_ui"),
            BoardUi {
                editing: true,
                customize: true,
                selected: Some(selected),
                ..Default::default()
            },
        )
    });
}

const MIN_ROW_H: f32 = 118.0;
const MAX_ROW_H: f32 = 164.0;

pub fn render(
    ui: &mut Ui,
    pal: &Palette,
    state: &mut AppState,
    tex: &UiTextures<'_>,
    actions: &mut Vec<UiAction>,
) {
    let _ = tex;
    let ctx = ui.ctx().clone();
    let key = Id::new("widget_board_ui");
    let mut bu: BoardUi = ctx.data_mut(|d| d.get_temp(key)).unwrap_or_default();
    let now = ctx.input(|i| i.time);
    if now - bu.last_drawn > 0.3 {
        bu.arrival_gen = bu.arrival_gen.wrapping_add(1);
    }
    bu.last_drawn = now;
    let mut changed = false;

    header(ui, pal, &mut bu);

    let fade = state.board.fade.factor();
    let open = motion::spring(
        &ctx,
        Id::new("wb_customize_open"),
        f32::from(u8::from(bu.customize)),
        motion::styled(Spring {
            omega: 18.0 * fade.sqrt(),
            zeta: 0.85,
        }),
    );
    if open > 0.002 {
        reveal(ui, Id::new("wb_customize"), open, |ui| {
            customize_panel(ui, pal, &mut state.board, &mut bu, &mut changed);
        });
        ui.add_space(space::LG * open.clamp(0.0, 1.0));
    }

    grid(ui, pal, state, &mut bu, &mut changed, actions);

    if changed {
        motion::set_style(state.board.motion);
        actions.push(UiAction::SaveWidgetBoard);
    }
    ctx.data_mut(|d| d.insert_temp(key, bu));
}

// ============================================================================================
// Header and customize panel
// ============================================================================================

fn header(ui: &mut Ui, pal: &Palette, bu: &mut BoardUi) {
    w::page_header(ui, pal, "Widgets", "", |ui| {
        ui.spacing_mut().item_spacing.x = space::SM;
        let (label, kind, icon) = if bu.editing {
            ("Done", w::Kind::Primary, Icon::Check)
        } else {
            ("Edit", w::Kind::Secondary, Icon::Resize)
        };
        if w::Btn::new(label)
            .kind(kind)
            .icon(icon)
            .show(ui, pal)
            .clicked()
        {
            bu.editing = !bu.editing;
            if !bu.editing {
                bu.selected = None;
            }
        }
        let ckind = if bu.customize {
            w::Kind::Tinted
        } else {
            w::Kind::Secondary
        };
        if w::Btn::new("Customize")
            .kind(ckind)
            .icon(Icon::Palette)
            .show(ui, pal)
            .clicked()
        {
            bu.customize = !bu.customize;
        }
    });
    let hint = if bu.editing {
        "Drag to rearrange. Click a widget to give it its own size, color and style."
    } else {
        "Your mesh at a glance. Click a widget to open it, drag one to move it."
    };
    w::label_wrap(ui, w::secondary(hint, pal));
    ui.add_space(space::MD);
}

/// Draw `add` revealed to `t` (0..1) of its natural height: it unrolls downward, fades and
/// rises in, and everything below glides with it instead of jumping.
fn reveal(ui: &mut Ui, id: Id, t: f32, add: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let t = t.clamp(0.0, 1.0);
    let full_h: f32 = ctx.data(|d| d.get_temp(id.with("h"))).unwrap_or(0.0);
    let top = ui.cursor().min;
    let width = ui.available_width();
    let shown = (full_h * t).round();
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(top, Vec2::new(width, f32::INFINITY)))
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(
        Rect::from_min_size(
            top - Vec2::new(8.0, 8.0),
            Vec2::new(width + 16.0, shown + 16.0),
        )
        .intersect(ui.clip_rect()),
    );
    child.multiply_opacity(t);
    let layer = child.layer_id();
    let start = motion::shape_cursor(&ctx, layer);
    add(&mut child);
    let measured = child.min_rect().height();
    if (measured - full_h).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(id.with("h"), measured));
        ctx.request_repaint();
    }
    if t < 0.999 {
        let mut d = Deform::new(Pos2::new(top.x + width / 2.0, top.y));
        d.offset = Vec2::new(0.0, -(1.0 - t) * 14.0);
        d.scale = Vec2::splat(0.97 + 0.03 * t);
        motion::deform_shapes(&ctx, layer, start, d);
    }
    ui.allocate_exact_size(Vec2::new(width, shown), Sense::hover());
}

fn customize_panel(
    ui: &mut Ui,
    pal: &Palette,
    board: &mut WidgetBoard,
    bu: &mut BoardUi,
    changed: &mut bool,
) {
    w::card(ui, pal, |ui| {
        let wide = ui.available_width() >= 760.0;
        let hues: Vec<Color32> = Hue::ALL.iter().map(|h| hue_color(pal, *h)).collect();
        let sections: [&SectionFn<'_>; 3] = [
            &|ui, board, _bu, changed| add_section(ui, pal, board, changed),
            &|ui, board, _bu, changed| look_section(ui, pal, board, &hues, changed),
            &|ui, board, _bu, changed| motion_section(ui, pal, board, changed),
        ];
        if wide {
            ui.columns(3, |cols| {
                for (c, section) in cols.iter_mut().zip(sections.iter()) {
                    c.spacing_mut().item_spacing.y = 6.0;
                    section(c, board, bu, changed);
                }
            });
        } else {
            for (i, section) in sections.iter().enumerate() {
                if i > 0 {
                    ui.add_space(space::MD);
                    w::row_separator(ui, pal, 0.0);
                    ui.add_space(space::MD);
                }
                section(ui, board, bu, changed);
            }
        }
        ui.add_space(space::MD);
        w::row_separator(ui, pal, 0.0);
        ui.add_space(space::MD);
        selected_section(ui, pal, board, bu, &hues, changed);
    });
}

fn field_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(font_medium(10.5))
            .color(pal.text_tertiary),
    );
}

fn add_section(ui: &mut Ui, pal: &Palette, board: &mut WidgetBoard, changed: &mut bool) {
    ui.label(w::headline("Add Widgets", pal));
    w::label_wrap(ui, w::caption("New widgets pop in at the end.", pal));
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for kind in WidgetKind::ALL {
            let full = board.widgets.len() >= board::MAX_WIDGETS;
            if w::Btn::new(kind.label())
                .icon(Icon::Plus)
                .kind(w::Kind::Tinted)
                .enabled(!full)
                .show(ui, pal)
                .clicked()
                && board.add(kind).is_some()
            {
                *changed = true;
            }
        }
    });
}

fn look_section(
    ui: &mut Ui,
    pal: &Palette,
    board: &mut WidgetBoard,
    hues: &[Color32],
    changed: &mut bool,
) {
    ui.label(w::headline("Look", pal));
    field_label(ui, pal, "Surface");
    let names: Vec<&str> = WidgetStyle::ALL.iter().map(|s| s.label()).collect();
    let sel = WidgetStyle::ALL
        .iter()
        .position(|s| *s == board.style)
        .unwrap_or(0);
    if let Some(i) = w::segmented(ui, pal, Id::new("wb_style"), &names, sel) {
        board.style = WidgetStyle::ALL[i];
        *changed = true;
    }
    field_label(ui, pal, "Color");
    if let Some(choice) = w::swatches(
        ui,
        pal,
        Id::new("wb_accent"),
        hues,
        board.accent.map(Hue::index),
        true,
    ) {
        board.accent = choice.map(|i| Hue::ALL[i]);
        *changed = true;
    }
    let width = ui.available_width().min(260.0);
    field_label(ui, pal, &format!("Corners · {:.0} pt", board.corner));
    let r = w::slider(
        ui,
        pal,
        Id::new("wb_corner"),
        &mut board.corner,
        board::CORNER_RANGE,
        width,
    );
    *changed |= r.drag_stopped() || r.clicked();
    field_label(ui, pal, &format!("Spacing · {:.0} pt", board.gap));
    let r = w::slider(
        ui,
        pal,
        Id::new("wb_gap"),
        &mut board.gap,
        board::GAP_RANGE,
        width,
    );
    *changed |= r.drag_stopped() || r.clicked();
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if w::toggle(ui, pal, &mut board.show_titles).changed() {
            *changed = true;
        }
        ui.label(w::body("Show titles", pal));
    });
}

fn motion_section(ui: &mut Ui, pal: &Palette, board: &mut WidgetBoard, changed: &mut bool) {
    ui.label(w::headline("Motion", pal));
    field_label(ui, pal, "Edit-mode wiggle");
    let names: Vec<&str> = Jiggle::ALL.iter().map(|j| j.label()).collect();
    let sel = Jiggle::ALL
        .iter()
        .position(|j| *j == board.jiggle)
        .unwrap_or(2);
    if let Some(i) = w::segmented(ui, pal, Id::new("wb_jiggle"), &names, sel) {
        board.jiggle = Jiggle::ALL[i];
        *changed = true;
    }
    field_label(ui, pal, "Fade in & out");
    let names: Vec<&str> = FadeSpeed::ALL.iter().map(|f| f.label()).collect();
    let sel = FadeSpeed::ALL
        .iter()
        .position(|f| *f == board.fade)
        .unwrap_or(1);
    if let Some(i) = w::segmented(ui, pal, Id::new("wb_fade"), &names, sel) {
        board.fade = FadeSpeed::ALL[i];
        *changed = true;
    }
    field_label(ui, pal, "Animation style (whole app)");
    let names: Vec<&str> = MotionStyle::ALL.iter().map(|m| m.label()).collect();
    let sel = MotionStyle::ALL
        .iter()
        .position(|m| *m == board.motion)
        .unwrap_or(1);
    if let Some(i) = w::segmented(ui, pal, Id::new("wb_motion"), &names, sel) {
        board.motion = MotionStyle::ALL[i];
        motion::set_style(board.motion);
        *changed = true;
    }
    ui.add_space(8.0);
    if w::Btn::new("Reset Board")
        .icon(Icon::Refresh)
        .kind(w::Kind::Plain)
        .show(ui, pal)
        .clicked()
    {
        *board = WidgetBoard::default();
        *changed = true;
    }
}

fn selected_section(
    ui: &mut Ui,
    pal: &Palette,
    board: &mut WidgetBoard,
    bu: &mut BoardUi,
    hues: &[Color32],
    changed: &mut bool,
) {
    let Some(id) = bu
        .selected
        .filter(|id| board.widgets.iter().any(|w| w.id == *id))
    else {
        ui.horizontal(|ui| {
            icons::show(ui, Icon::Info, 16.0, pal.text_tertiary);
            w::label_wrap(
                ui,
                w::secondary(
                    "Tip: press Edit, then click any widget to give it its own size, color and surface.",
                    pal,
                ),
            );
        });
        return;
    };
    let board_style = board.style;
    let Some(inst) = board.get_mut(id) else {
        return;
    };
    ui.horizontal(|ui| {
        ui.label(w::headline(inst.kind.label(), pal));
        ui.label(w::caption("selected", pal));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::Btn::new("Remove")
                .icon(Icon::Trash)
                .kind(w::Kind::DestructiveTinted)
                .show(ui, pal)
                .clicked()
            {
                if !bu.removing.contains(&id) {
                    bu.removing.push(id);
                }
                bu.selected = None;
            }
        });
    });
    field_label(ui, pal, "Size");
    let names: Vec<&str> = WidgetSize::ALL.iter().map(|s| s.label()).collect();
    let sel = WidgetSize::ALL
        .iter()
        .position(|s| *s == inst.size)
        .unwrap_or(1);
    if let Some(i) = w::segmented(ui, pal, Id::new(("wb_sel_size", id)), &names, sel) {
        inst.size = WidgetSize::ALL[i];
        *changed = true;
    }
    field_label(ui, pal, "Surface");
    let mut names = vec!["Board"];
    names.extend(WidgetStyle::ALL.iter().map(|s| s.label()));
    let sel = inst
        .style
        .and_then(|s| WidgetStyle::ALL.iter().position(|x| *x == s))
        .map_or(0, |i| i + 1);
    if let Some(i) = w::segmented(ui, pal, Id::new(("wb_sel_style", id)), &names, sel) {
        inst.style = (i > 0).then(|| WidgetStyle::ALL[i - 1]);
        *changed = true;
    }
    let _ = board_style;
    field_label(ui, pal, "Color");
    if let Some(choice) = w::swatches(
        ui,
        pal,
        Id::new(("wb_sel_accent", id)),
        hues,
        inst.accent.map(Hue::index),
        true,
    ) {
        inst.accent = choice.map(|i| Hue::ALL[i]);
        *changed = true;
    }
}

// ============================================================================================
// Grid
// ============================================================================================

fn grid(
    ui: &mut Ui,
    pal: &Palette,
    state: &mut AppState,
    bu: &mut BoardUi,
    changed: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let cfg = state.board.clone();
    let widgets = cfg.widgets.clone();

    if widgets.is_empty() {
        w::card(ui, pal, |ui| {
            w::empty_state(
                ui,
                pal,
                Icon::Widgets,
                "No widgets",
                "Add live widgets for your devices, clipboard, calls, messages and more.",
                |ui| {
                    if w::Btn::primary("Add Widgets")
                        .icon(Icon::Plus)
                        .show(ui, pal)
                        .clicked()
                    {
                        bu.customize = true;
                    }
                },
            );
        });
        return;
    }

    let avail_w = ui.available_width().max(120.0);
    let gap = cfg.gap;
    let cols: usize = if avail_w >= 980.0 {
        6
    } else if avail_w >= 480.0 {
        4
    } else {
        2
    };
    let unit = ((avail_w - gap * (cols - 1) as f32) / cols as f32)
        .floor()
        .max(40.0);
    let row_h = unit.clamp(MIN_ROW_H, MAX_ROW_H);
    let spans: Vec<(usize, usize)> = widgets.iter().map(|w| w.size.span(cols)).collect();
    let (cells, rows) = board::pack(&spans, cols);
    let slots: Vec<Rect> = cells
        .iter()
        .zip(&spans)
        .map(|(&(c, r), &(sc, sr))| {
            Rect::from_min_size(
                Pos2::new(c as f32 * (unit + gap), r as f32 * (row_h + gap)),
                Vec2::new(
                    sc as f32 * unit + (sc - 1) as f32 * gap,
                    sr as f32 * row_h + (sr - 1) as f32 * gap,
                ),
            )
        })
        .collect();
    let board_h = rows as f32 * row_h + rows.saturating_sub(1) as f32 * gap;
    let (board_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, board_h), Sense::hover());
    let origin = board_rect.min.to_vec2();

    // ---- drag-to-reorder: decide where the dragged widget belongs this frame --------------
    let pointer = ctx.pointer_latest_pos();
    let mut pending_move: Option<(u32, usize)> = None;
    if let (Some(drag), Some(p)) = (bu.drag, pointer) {
        let local = p - origin;
        if now - bu.last_reorder > 0.12 {
            let from = widgets.iter().position(|w| w.id == drag.id);
            for (j, slot) in slots.iter().enumerate() {
                if widgets[j].id == drag.id || Some(j) == from {
                    continue;
                }
                let core = slot.shrink2(slot.size() * 0.2);
                if core.contains(local) {
                    pending_move = Some((drag.id, j));
                    break;
                }
            }
            if pending_move.is_none() && local.y > board_h + 8.0 {
                pending_move =
                    (from != Some(widgets.len() - 1)).then_some((drag.id, widgets.len() - 1));
            }
        }
    }

    // Draw the dragged widget last so it floats above the others.
    let mut order: Vec<usize> = (0..widgets.len()).collect();
    if let Some(drag) = bu.drag {
        if let Some(k) = widgets.iter().position(|w| w.id == drag.id) {
            order.retain(|&i| i != k);
            order.push(k);
        } else {
            bu.drag = None;
        }
    }

    let arrive_group = Id::new(("wb_arrive", bu.arrival_gen));
    let fade_speed = cfg.fade.factor();
    let a = motion::amp();
    let mut finished_removals = Vec::new();
    let mut new_sizes = Vec::with_capacity(widgets.len());

    for &i in &order {
        let inst = widgets[i];
        let id = Id::new(("wb_widget", inst.id));
        let slot = slots[i];
        let dragging = bu.drag.is_some_and(|d| d.id == inst.id);
        let removing = bu.removing.contains(&inst.id);

        // ---- placement springs (local to the board) ---------------------------------------
        let target_min = match (bu.drag, pointer) {
            (Some(d), Some(p)) if dragging => (p - origin - d.grab).to_vec2(),
            _ => slot.min.to_vec2(),
        };
        let pos_spec = if dragging {
            Spring {
                omega: 34.0,
                zeta: 0.8,
            }
        } else {
            motion::styled(Spring {
                omega: 16.0,
                zeta: 0.7,
            })
        };
        let (pos, vel) = motion::spring_vec2(&ctx, id.with("pos"), target_min, pos_spec);
        let (size, _) = motion::spring_vec2(
            &ctx,
            id.with("size"),
            slot.size(),
            motion::styled(Spring {
                omega: 17.0,
                zeta: 0.66,
            }),
        );
        let rect = Rect::from_min_size(Pos2::ZERO + origin + pos, size.max(Vec2::splat(24.0)));

        // ---- interaction ------------------------------------------------------------------
        // Normal mode: the widget's own buttons win (background interact first). Edit mode: the
        // background sits on top so every click selects and every drag moves.
        let sense = Sense::click_and_drag();
        let mut resp = (!bu.editing).then(|| ui.interact(rect, id, sense));

        // ---- per-widget animation state ---------------------------------------------------
        let arrive = motion::stagger(&ctx, arrive_group, i, motion::styled(motion::BOUNCY));
        let rm = motion::spring(
            &ctx,
            id.with("rm"),
            if removing { 0.0 } else { 1.0 },
            Spring {
                omega: motion::FADE.omega * fade_speed,
                zeta: 1.0,
            },
        );
        if removing && rm < 0.02 {
            finished_removals.push(inst.id);
        }
        let prev_size = bu
            .sizes
            .iter()
            .find(|(wid, _)| *wid == inst.id)
            .map(|(_, s)| *s);
        if prev_size.is_some_and(|s| s != inst.size) {
            motion::snap(&ctx, id.with("cfade"), 0.0);
            motion::kick(&ctx, id.with("jelly"), 9.0);
        }
        new_sizes.push((inst.id, inst.size));
        let cfade = motion::spring(
            &ctx,
            id.with("cfade"),
            1.0,
            Spring {
                omega: motion::FADE.omega * 0.8 * fade_speed,
                zeta: 1.0,
            },
        );
        let hovered = ui.rect_contains_pointer(rect) && bu.drag.is_none();
        let hover = motion::spring_bool(&ctx, id.with("hover"), hovered, motion::SMOOTH);
        let lift = motion::spring_bool(
            &ctx,
            id.with("lift"),
            dragging,
            motion::styled(motion::BOUNCY),
        );
        let edit_t = motion::spring_bool(
            &ctx,
            id.with("edit"),
            bu.editing,
            motion::styled(motion::BOUNCY),
        );
        let selected = bu.editing && bu.selected == Some(inst.id);
        let sel_t = motion::spring_bool(&ctx, id.with("sel"), selected, motion::SNAPPY);

        let style = cfg.style_of(&inst);
        let hue = hue_color(pal, cfg.hue_of(&inst));
        let cr = cfg.corner.min(rect.height() / 2.0).min(rect.width() / 2.0);
        let alpha = (arrive * 1.6).clamp(0.0, 1.0) * rm.clamp(0.0, 1.0);

        let mut wui = ui.new_child(
            UiBuilder::new()
                .id_salt(("wb_widget_ui", inst.id))
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        wui.set_clip_rect(rect.expand(40.0).intersect(ui.clip_rect()));
        wui.multiply_opacity(alpha);
        let layer = wui.layer_id();
        let start = motion::shape_cursor(&ctx, layer);

        // Drop placeholder under the widget being dragged.
        if dragging {
            let ph = slot.translate(origin);
            wui.painter().rect(
                ph,
                CornerRadius::same(cr.round() as u8),
                with_alpha(pal.text, if pal.is_dark { 10 } else { 8 }),
                Stroke::new(1.5_f32, with_alpha(hue, 110)),
                StrokeKind::Inside,
            );
        }
        let body_start = motion::shape_cursor(&ctx, layer);

        // ---- surface ----------------------------------------------------------------------
        let shadow = lerp_shadow(pal, hover * 0.6 + lift, a);
        wui.painter()
            .add(shadow.as_shape(rect, CornerRadius::same(cr.round() as u8)));
        paint_surface(&ctx, &wui, pal, rect, cr, style, hue);
        if sel_t > 0.01 {
            wui.painter().rect_stroke(
                rect.expand(3.0),
                CornerRadius::same((cr + 3.0).round() as u8),
                Stroke::new(2.5_f32, with_alpha(pal.accent, (220.0 * sel_t) as u8)),
                StrokeKind::Outside,
            );
        }

        // ---- content ----------------------------------------------------------------------
        let look = look_for(pal, style, hue, inst.size, cfg.show_titles);
        let pad = if inst.size == WidgetSize::Small {
            12.0
        } else {
            14.0
        };
        let inner = rect.shrink(pad);
        let mut cui = wui.new_child(
            UiBuilder::new()
                .id_salt(("wb_content", inst.id))
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
        );
        cui.set_clip_rect(inner.expand(2.0).intersect(ui.clip_rect()));
        cui.multiply_opacity(cfade.clamp(0.0, 1.0));
        cui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        content(&mut cui, pal, &look, state, &inst, actions);

        // ---- edit badges (remove, resize) -------------------------------------------------
        if bu.editing {
            resp = Some(ui.interact(rect, id, sense));
        }
        if edit_t > 0.01 {
            let s = edit_t.clamp(0.0, 1.2);
            let rm_c = rect.left_top() + Vec2::new(6.0, 6.0);
            let rm_rect = Rect::from_center_size(rm_c, Vec2::splat(22.0 * s));
            let rm_resp = wui.interact(rm_rect, id.with("rm_btn"), Sense::click());
            let rm_hover =
                motion::spring_bool(&ctx, id.with("rm_h"), rm_resp.hovered(), motion::SNAPPY);
            wui.painter().circle_filled(
                rm_c,
                11.0 * s * (1.0 + 0.12 * rm_hover),
                mix(
                    Color32::from_gray(if pal.is_dark { 92 } else { 120 }),
                    pal.red,
                    rm_hover,
                ),
            );
            icons::paint(
                wui.painter(),
                Rect::from_center_size(rm_c, Vec2::splat(13.0 * s)),
                Icon::Minus,
                Color32::WHITE,
            );
            if bu.editing && rm_resp.clicked() && !bu.removing.contains(&inst.id) {
                bu.removing.push(inst.id);
                if bu.selected == Some(inst.id) {
                    bu.selected = None;
                }
            }
            let chip_w = 40.0 * s;
            let chip = Rect::from_min_size(
                rect.right_bottom() - Vec2::new(chip_w + 8.0, 22.0 * s + 8.0),
                Vec2::new(chip_w, 22.0 * s),
            );
            let chip_resp = wui.interact(chip, id.with("size_btn"), Sense::click());
            let chip_h =
                motion::spring_bool(&ctx, id.with("chip_h"), chip_resp.hovered(), motion::SNAPPY);
            wui.painter().rect_filled(
                chip,
                CornerRadius::same(255),
                with_alpha(
                    if look.on_color {
                        Color32::BLACK
                    } else {
                        pal.text
                    },
                    (60.0 + 50.0 * chip_h) as u8,
                ),
            );
            icons::paint(
                wui.painter(),
                Rect::from_center_size(
                    chip.left_center() + Vec2::new(11.0 * s, 0.0),
                    Vec2::splat(11.0 * s),
                ),
                Icon::Resize,
                Color32::WHITE,
            );
            wui.painter().text(
                chip.right_center() - Vec2::new(8.0 * s, 0.0),
                Align2::RIGHT_CENTER,
                inst.size.short(),
                font_semibold(11.0 * s.max(0.5)),
                Color32::WHITE,
            );
            if bu.editing && chip_resp.clicked() {
                if let Some(m) = state.board.get_mut(inst.id) {
                    m.size = m.size.next();
                    *changed = true;
                }
            }
        }

        // ---- clicks and drags -------------------------------------------------------------
        let Some(resp) = resp else { continue };
        let pressed = resp.is_pointer_button_down_on() && !dragging;
        let press = motion::spring(
            &ctx,
            id.with("press"),
            f32::from(u8::from(pressed)),
            if pressed {
                motion::SNAPPY
            } else {
                motion::rebound()
            },
        );
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                bu.drag = Some(Drag {
                    id: inst.id,
                    grab: p - rect.min,
                });
            }
        }
        if dragging && resp.drag_stopped() {
            bu.drag = None;
            // Land with a wobble proportional to how fast it was thrown.
            motion::kick(
                &ctx,
                id.with("jelly"),
                7.0 + (vel.length() * 0.004).min(9.0),
            );
            *changed = true;
        }
        if resp.clicked() {
            motion::kick(&ctx, id.with("jelly"), 6.5);
            if bu.editing {
                bu.selected = Some(inst.id);
                bu.customize = true;
            } else if inst.kind.tab() != PopupTab::Overview {
                actions.push(UiAction::Navigate(inst.kind.tab()));
            }
        }
        if resp.hovered() && !bu.editing && bu.drag.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if dragging {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        // ---- the body: squash, stretch, tilt, wiggle --------------------------------------
        let jelly = motion::wobble(&ctx, id.with("jelly"), motion::JELLY);
        let wig = if bu.editing && !dragging {
            motion::wiggle(&ctx, inst.id, cfg.jiggle.factor())
        } else {
            0.0
        };
        let tilt = if dragging {
            (vel.x * 0.00024 * a).clamp(-0.16, 0.16)
        } else {
            0.0
        };
        let stretch = motion::stretch_from_velocity(vel, if dragging { 0.9 } else { 0.45 });
        let pop = 0.55 + 0.45 * arrive;
        let shrink_out = 0.6 + 0.4 * rm.clamp(0.0, 1.0);
        let uniform = pop
            * shrink_out
            * (1.0 + 0.05 * lift)
            * (1.0 + 0.012 * hover * a)
            * (1.0 - 0.03 * press * a.max(0.4));
        let mut d = Deform::new(rect.center());
        d.scale = Vec2::new(
            uniform * stretch.x * (1.0 + 0.028 * jelly),
            uniform * stretch.y * (1.0 - 0.028 * jelly),
        );
        d.angle = wig + tilt;
        d.offset = Vec2::new(0.0, (1.0 - arrive) * 18.0 - 3.0 * lift - 2.0 * hover * a);
        motion::deform_shapes(&ctx, layer, body_start, d);
        let _ = start;
    }

    if let Some((id, j)) = pending_move {
        state.board.move_to(id, j);
        bu.last_reorder = now;
    }
    for id in finished_removals {
        state.board.remove(id);
        bu.removing.retain(|r| *r != id);
        *changed = true;
    }
    bu.removing
        .retain(|id| state.board.widgets.iter().any(|w| w.id == *id));
    bu.sizes = new_sizes;
}

// ============================================================================================
// Surfaces
// ============================================================================================

pub(crate) fn hue_color(pal: &Palette, hue: Hue) -> Color32 {
    match hue {
        Hue::Blue => pal.accent,
        Hue::Indigo => pal.indigo,
        Hue::Purple => pal.purple,
        Hue::Pink => pal.pink,
        Hue::Red => pal.red,
        Hue::Orange => pal.orange,
        Hue::Green => pal.green,
        Hue::Teal => pal.teal,
    }
}

fn lerp_shadow(pal: &Palette, t: f32, amp: f32) -> egui::Shadow {
    let a = pal.shadow_sm();
    let b = pal.shadow_lg();
    let t = (t * amp.max(0.5)).clamp(0.0, 1.0);
    let l = |x: f32, y: f32| x + (y - x) * t;
    egui::Shadow {
        offset: [0, l(f32::from(a.offset[1]), f32::from(b.offset[1])) as i8],
        blur: l(f32::from(a.blur), f32::from(b.blur)) as u8,
        spread: 0,
        color: mix(a.color, b.color, t),
    }
}

fn paint_surface(
    ctx: &egui::Context,
    ui: &Ui,
    pal: &Palette,
    rect: Rect,
    cr: f32,
    style: WidgetStyle,
    hue: Color32,
) {
    let crr = CornerRadius::same(cr.round() as u8);
    let painter = ui.painter();
    let edge = if pal.is_dark {
        with_alpha(Color32::WHITE, 16)
    } else {
        with_alpha(Color32::BLACK, 12)
    };
    match style {
        WidgetStyle::Glass => {
            let base = if pal.is_dark {
                with_alpha(mix(pal.surface, pal.surface_raised, 0.5), 228)
            } else {
                with_alpha(Color32::WHITE, 214)
            };
            painter.rect_filled(rect, crr, base);
            // Soft sheen over the top half and a faint hue glow at the bottom.
            let top = with_alpha(Color32::WHITE, if pal.is_dark { 16 } else { 90 });
            let clear = with_alpha(Color32::WHITE, 0);
            gradient_rrect(ctx, painter, rect, cr, top, clear, with_alpha(hue, 0), 0.0);
            gradient_rrect(
                ctx,
                painter,
                rect,
                cr,
                with_alpha(hue, 0),
                with_alpha(hue, if pal.is_dark { 26 } else { 18 }),
                with_alpha(hue, 0),
                0.0,
            );
            painter.rect_stroke(
                rect.shrink(0.5),
                crr,
                Stroke::new(
                    1.0_f32,
                    with_alpha(Color32::WHITE, if pal.is_dark { 22 } else { 160 }),
                ),
                StrokeKind::Inside,
            );
            painter.rect_stroke(rect, crr, Stroke::new(1.0_f32, edge), StrokeKind::Outside);
        }
        WidgetStyle::Solid => {
            painter.rect_filled(rect, crr, pal.surface);
            painter.rect_stroke(rect, crr, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
        }
        WidgetStyle::Tinted => {
            let fill = if pal.is_dark {
                mix(pal.surface, hue, 0.2)
            } else {
                mix(Color32::WHITE, hue, 0.12)
            };
            painter.rect_filled(rect, crr, fill);
            painter.rect_stroke(
                rect,
                crr,
                Stroke::new(1.0_f32, with_alpha(hue, 60)),
                StrokeKind::Inside,
            );
        }
        WidgetStyle::Gradient => {
            let top = mix(hue, Color32::WHITE, 0.14);
            let bottom = mix(hue, Color32::BLACK, 0.28);
            gradient_rrect(ctx, painter, rect, cr, top, bottom, bottom, 0.35);
            painter.rect_stroke(
                rect.shrink(0.5),
                crr,
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 46)),
                StrokeKind::Inside,
            );
        }
    }
}

/// Rounded rectangle filled with a vertical (plus `diag` × horizontal) gradient from `top` to
/// `bottom`. Built by tessellating a plain rounded rect and recoloring its vertices, so the
/// anti-aliased edge feathering is kept.
#[allow(clippy::too_many_arguments)]
fn gradient_rrect(
    ctx: &egui::Context,
    painter: &egui::Painter,
    rect: Rect,
    cr: f32,
    top: Color32,
    bottom: Color32,
    right: Color32,
    diag: f32,
) {
    let mut tess = Tessellator::new(
        ctx.pixels_per_point(),
        ctx.tessellation_options(|o| *o),
        [1, 1],
        Vec::new(),
    );
    let mut mesh = Mesh::default();
    tess.tessellate_shape(
        Shape::rect_filled(rect, CornerRadius::same(cr.round() as u8), Color32::WHITE),
        &mut mesh,
    );
    for v in &mut mesh.vertices {
        let ty = ((v.pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
        let tx = ((v.pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let c = mix(mix(top, bottom, ty), right, tx * diag);
        let cov = f32::from(v.color.a()) / 255.0;
        v.color = c.linear_multiply(cov);
    }
    painter.add(Shape::mesh(mesh));
}

fn look_for(
    pal: &Palette,
    style: WidgetStyle,
    hue: Color32,
    size: WidgetSize,
    titles: bool,
) -> Look {
    let level = size.level();
    if style == WidgetStyle::Gradient {
        Look {
            fg: Color32::WHITE,
            fg2: with_alpha(Color32::WHITE, 215),
            fg3: with_alpha(Color32::WHITE, 165),
            hue: Color32::WHITE,
            track: with_alpha(Color32::WHITE, 60),
            on_color: true,
            level,
            titles,
        }
    } else {
        Look {
            fg: pal.text,
            fg2: pal.text_secondary,
            fg3: pal.text_tertiary,
            hue,
            track: with_alpha(hue, if pal.is_dark { 50 } else { 38 }),
            on_color: false,
            level,
            titles,
        }
    }
}

// ============================================================================================
// Content building blocks
// ============================================================================================

fn kind_icon(kind: WidgetKind) -> Icon {
    match kind {
        WidgetKind::Mesh => Icon::Network,
        WidgetKind::Devices => Icon::Devices,
        WidgetKind::Clipboard => Icon::Clipboard,
        WidgetKind::Calls => Icon::Phone,
        WidgetKind::Messages => Icon::Message,
        WidgetKind::Notifications => Icon::Bell,
        WidgetKind::Hotspot => Icon::Hotspot,
        WidgetKind::Files => Icon::Files,
        WidgetKind::Actions => Icon::Sparkle,
        WidgetKind::Activity => Icon::Activity,
    }
}

fn title_row(ui: &mut Ui, look: &Look, kind: WidgetKind, trailing: Option<String>) {
    if !look.titles {
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icons::show(ui, kind_icon(kind), 14.0, look.hue);
        let label = if look.level == 0 && kind == WidgetKind::Actions {
            "Actions"
        } else {
            kind.label()
        };
        w::label_trunc(
            ui,
            RichText::new(label).font(font_medium(11.5)).color(look.fg2),
        );
        if let Some(t) = trailing {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(t).font(font_medium(11.0)).color(look.fg3));
            });
        }
    });
    ui.add_space(2.0);
}

fn text(ui: &mut Ui, s: &str, size: f32, color: Color32, bold: bool) {
    let font = if bold {
        font_semibold(size)
    } else {
        font_regular(size)
    };
    w::label_trunc(ui, RichText::new(s).font(font).color(color));
}

/// Large figure with a small caption under it, vertically centered in what is left.
fn hero_stat(ui: &mut Ui, look: &Look, figure: &str, caption: &str) {
    let h = ui.available_height();
    let size = (h * 0.42).clamp(22.0, 44.0);
    ui.add_space(((h - size - 18.0) / 2.0 - 4.0).max(0.0));
    text(ui, figure, size, look.fg, true);
    text(ui, caption, 12.0, look.fg2, false);
}

fn ring(ui: &Ui, center: Pos2, radius: f32, frac: f32, color: Color32, track: Color32, width: f32) {
    let painter = ui.painter();
    painter.circle_stroke(center, radius, Stroke::new(width, track));
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.001 {
        return;
    }
    let n = ((frac * 64.0).ceil() as usize).max(2);
    let a0 = -std::f32::consts::FRAC_PI_2;
    let pts: Vec<Pos2> = (0..=n)
        .map(|k| {
            let a = a0 + std::f32::consts::TAU * frac * k as f32 / n as f32;
            center + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(PathShape::line(pts, PathStroke::new(width, color)));
    // Round caps.
    painter.circle_filled(center + Vec2::new(0.0, -radius), width / 2.0, color);
    let ae = a0 + std::f32::consts::TAU * frac;
    painter.circle_filled(
        center + Vec2::new(ae.cos(), ae.sin()) * radius,
        width / 2.0,
        color,
    );
}

/// Pill button styled for the widget's surface. Squashes on press and wobbles on click.
fn chip_button(ui: &mut Ui, pal: &Palette, look: &Look, id: Id, label: &str, icon: Icon) -> bool {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), font_medium(12.0), Color32::PLACEHOLDER);
    let wanted = galley.size().x + 36.0;
    let width = wanted.min(ui.available_width()).max(30.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let ctx = ui.ctx().clone();
    let hover = motion::spring_bool(&ctx, id.with("h"), resp.hovered(), motion::SNAPPY);
    let squash = motion::press_squash(&ctx, id, resp.is_pointer_button_down_on());
    if resp.clicked() {
        motion::kick(&ctx, id.with("j"), 8.0);
    }
    let j = motion::wobble(&ctx, id.with("j"), motion::JELLY);
    let r = Rect::from_center_size(
        rect.center(),
        rect.size() * squash * Vec2::new(1.0 + 0.03 * j, 1.0 - 0.04 * j),
    );
    let (fill, fg) = if look.on_color {
        (
            with_alpha(Color32::WHITE, (52.0 + 30.0 * hover) as u8),
            Color32::WHITE,
        )
    } else {
        (
            with_alpha(
                look.hue,
                (if pal.is_dark { 46.0 } else { 30.0 } + 24.0 * hover) as u8,
            ),
            if pal.is_dark {
                look.hue
            } else {
                mix(look.hue, Color32::BLACK, 0.2)
            },
        )
    };
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(255), fill);
    let content_w = (galley.size().x + 19.0).min(r.width() - 12.0);
    let x0 = r.center().x - content_w / 2.0;
    icons::paint(
        painter,
        Rect::from_center_size(Pos2::new(x0 + 7.0, r.center().y), Vec2::splat(13.0)),
        icon,
        fg,
    );
    if width >= wanted - 0.5 {
        painter.galley(
            Pos2::new(x0 + 19.0, r.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
    }
    resp.on_hover_text(label).clicked()
}

/// Two-line row: title + subtitle with an optional trailing caption.
fn mini_row(
    ui: &mut Ui,
    look: &Look,
    icon: Icon,
    icon_color: Color32,
    title: &str,
    sub: &str,
    trailing: &str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        ui.painter().rect_filled(
            r,
            CornerRadius::same(7),
            if look.on_color {
                with_alpha(Color32::WHITE, 48)
            } else {
                with_alpha(icon_color, 34)
            },
        );
        icons::paint(
            ui.painter(),
            r.shrink(6.0),
            icon,
            if look.on_color {
                Color32::WHITE
            } else {
                icon_color
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !trailing.is_empty() {
                ui.label(
                    RichText::new(trailing)
                        .font(font_regular(11.0))
                        .color(look.fg3),
                );
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                text(ui, title, 12.5, look.fg, true);
                if !sub.is_empty() {
                    text(ui, sub, 11.5, look.fg2, false);
                }
            });
        });
    });
}

/// How many rows of `row_h` fit in what is left of the widget.
fn rows_fit(ui: &Ui, row_h: f32) -> usize {
    ((ui.available_height() + 4.0) / row_h).floor().max(0.0) as usize
}

/// Run `add` for `n` items in one or two columns (two on extra-large widgets).
fn list_cols(ui: &mut Ui, look: &Look, n: usize, row_h: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let per_col = rows_fit(ui, row_h).max(1);
    // Extra-large widgets split longer lists into two balanced columns.
    let two = look.level >= 3 && n >= 4 && ui.available_width() >= 360.0;
    if two {
        let per_col = per_col.min(n.div_ceil(2));
        let shown = n.min(per_col * 2);
        ui.columns(2, |cols| {
            for (ci, c) in cols.iter_mut().enumerate() {
                c.spacing_mut().item_spacing.y = 4.0;
                for k in (ci * per_col)..((ci + 1) * per_col).min(shown) {
                    add(c, k);
                }
            }
        });
    } else {
        for k in 0..n.min(per_col) {
            add(ui, k);
        }
    }
}

fn empty_line(ui: &mut Ui, look: &Look, icon: Icon, msg: &str) {
    let h = ui.available_height();
    ui.add_space(((h - 40.0) / 2.0).max(0.0));
    ui.vertical_centered(|ui| {
        icons::show(ui, icon, 20.0, look.fg3);
        w::label_trunc(
            ui,
            RichText::new(msg).font(font_regular(11.5)).color(look.fg2),
        );
    });
}

// ============================================================================================
// Widget content
// ============================================================================================

fn content(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    inst: &WidgetInstance,
    actions: &mut Vec<UiAction>,
) {
    let id = Id::new(("wb_c", inst.id));
    match inst.kind {
        WidgetKind::Mesh => mesh_widget(ui, pal, look, state),
        WidgetKind::Devices => battery_widget(ui, pal, look, state),
        WidgetKind::Clipboard => clipboard_widget(ui, pal, look, state, id, actions),
        WidgetKind::Calls => calls_widget(ui, pal, look, state, id, actions),
        WidgetKind::Messages => messages_widget(ui, pal, look, state),
        WidgetKind::Notifications => notifications_widget(ui, pal, look, state, id, actions),
        WidgetKind::Hotspot => hotspot_widget(ui, pal, look, state, id, actions),
        WidgetKind::Files => files_widget(ui, pal, look, state, id, actions),
        WidgetKind::Actions => actions_widget(ui, pal, look, state, id, actions),
        WidgetKind::Activity => activity_widget(ui, pal, look, state),
    }
}

fn mesh_widget(ui: &mut Ui, pal: &Palette, look: &Look, state: &AppState) {
    let online = state.connected_peers.len();
    let total = state.paired_devices.len().max(online);
    let paused = state.settings.connections_paused;
    let (status, color) = if paused {
        ("Paused", pal.orange)
    } else if online > 0 {
        ("Live", pal.green)
    } else {
        ("Waiting", look.fg3)
    };
    let status_color = if look.on_color { Color32::WHITE } else { color };
    title_row(ui, look, WidgetKind::Mesh, Some(status.to_string()));
    let frac = if total == 0 {
        0.0
    } else {
        online as f32 / total as f32
    };
    let ctx = ui.ctx().clone();
    let shown = motion::spring(
        &ctx,
        Id::new("wb_mesh_frac"),
        frac,
        motion::styled(motion::GENTLE),
    );
    let avail = ui.available_rect_before_wrap();
    if look.level == 0 {
        let r = (avail.height().min(avail.width()) * 0.4).clamp(18.0, 40.0);
        let c = avail.center();
        ring(ui, c, r, shown, status_color, look.track, 6.0);
        ui.painter().text(
            c,
            Align2::CENTER_CENTER,
            format!("{online}/{total}"),
            font_semibold((r * 0.62).max(12.0)),
            look.fg,
        );
        return;
    }
    let top_h = if look.level >= 2 {
        64.0
    } else {
        avail.height()
    };
    ui.allocate_ui(Vec2::new(avail.width(), top_h), |ui| {
        ui.horizontal(|ui| {
            let r = (top_h.min(78.0) * 0.4).clamp(18.0, 30.0);
            let (rr, _) = ui.allocate_exact_size(Vec2::splat(r * 2.0 + 8.0), Sense::hover());
            ring(ui, rr.center(), r, shown, status_color, look.track, 5.5);
            ui.painter().text(
                rr.center(),
                Align2::CENTER_CENTER,
                format!("{online}"),
                font_semibold(r * 0.75),
                look.fg,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                text(
                    ui,
                    &format!("{online} of {total} online"),
                    15.0,
                    look.fg,
                    true,
                );
                text(ui, &state.local_name, 11.5, look.fg2, false);
                text(
                    ui,
                    &format!("Port {}", state.listen_port),
                    11.0,
                    look.fg3,
                    false,
                );
            });
        });
    });
    if look.level >= 2 {
        ui.add_space(4.0);
        let devices: Vec<_> = state.paired_devices.values().collect();
        list_cols(ui, look, devices.len(), 30.0, |ui, k| {
            let d = devices[k];
            mini_row(
                ui,
                look,
                w::platform_icon(d.platform),
                w::platform_color(pal, d.platform),
                &d.name,
                if d.online { "Online" } else { "Offline" },
                "",
            );
        });
    }
}

fn battery_widget(ui: &mut Ui, pal: &Palette, look: &Look, state: &AppState) {
    let mut devices: Vec<_> = state
        .paired_devices
        .values()
        .filter(|d| d.battery_percent.is_some())
        .collect();
    devices.sort_by_key(|d| (!d.online, d.name.clone()));
    title_row(ui, look, WidgetKind::Devices, None);
    if devices.is_empty() {
        empty_line(ui, look, Icon::Devices, "No battery info yet");
        return;
    }
    let ctx = ui.ctx().clone();
    let color_for = |pct: u8| {
        if look.on_color {
            Color32::WHITE
        } else if pct <= 20 {
            pal.red
        } else if pct <= 40 {
            pal.orange
        } else {
            pal.green
        }
    };
    let avail = ui.available_rect_before_wrap();
    match look.level {
        0..=2 => {
            // Rings: one (S), a row (M) or a 2-wide grid of big rings (L).
            let (n, per_row) = match look.level {
                0 => (1, 1),
                1 => {
                    let n = ((avail.width() / 72.0).floor() as usize).clamp(1, devices.len());
                    (n, n)
                }
                _ => (devices.len().min(4), devices.len().clamp(1, 2)),
            };
            let rows_n = n.div_ceil(per_row).max(1);
            let cell_w = avail.width() / per_row as f32;
            let cell_h = avail.height() / rows_n as f32;
            let r = ((cell_h - 22.0) * 0.42)
                .min(cell_w * 0.34)
                .clamp(14.0, 44.0);
            for (k, d) in devices.iter().take(n).enumerate() {
                let (col, row) = (k % per_row, k / per_row);
                let pct = d.battery_percent.unwrap_or(0);
                let f = motion::spring(
                    &ctx,
                    Id::new(("wb_bat", d.device_id.short())),
                    f32::from(pct) / 100.0,
                    motion::styled(motion::GENTLE),
                );
                let c = Pos2::new(
                    avail.left() + cell_w * (col as f32 + 0.5),
                    avail.top() + cell_h * row as f32 + (cell_h - r * 2.0 - 18.0) / 2.0 + r,
                );
                ring(ui, c, r, f, color_for(pct), look.track, 5.0);
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(c - Vec2::new(0.0, r * 0.22), Vec2::splat(r * 0.6)),
                    w::platform_icon(d.platform),
                    look.fg2,
                );
                ui.painter().text(
                    c + Vec2::new(0.0, r * 0.38),
                    Align2::CENTER_CENTER,
                    format!("{pct}%"),
                    font_semibold((r * 0.42).max(10.0)),
                    look.fg,
                );
                let name = truncate_chars(&d.name, ((cell_w / 6.5) as usize).max(4));
                ui.painter().text(
                    Pos2::new(c.x, c.y + r + 11.0),
                    Align2::CENTER_CENTER,
                    name,
                    font_regular(11.0),
                    look.fg2,
                );
            }
        }
        _ => {
            list_cols(ui, look, devices.len(), 34.0, |ui, k| {
                let d = devices[k];
                let pct = d.battery_percent.unwrap_or(0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    icons::show(ui, w::platform_icon(d.platform), 18.0, look.fg2);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.horizontal(|ui| {
                            let wv = (ui.available_width() - 40.0).max(20.0);
                            ui.allocate_ui(Vec2::new(wv, 16.0), |ui| {
                                text(ui, &d.name, 12.5, look.fg, true)
                            });
                            ui.label(
                                RichText::new(format!("{pct}%"))
                                    .font(font_semibold(12.0))
                                    .color(look.fg),
                            );
                        });
                        let wv = ui.available_width();
                        let (bar, _) = ui.allocate_exact_size(Vec2::new(wv, 5.0), Sense::hover());
                        let f = motion::spring(
                            &ctx,
                            Id::new(("wb_batbar", d.device_id.short())),
                            f32::from(pct) / 100.0,
                            motion::styled(motion::GENTLE),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(255), look.track);
                        let mut fb = bar;
                        fb.set_width((bar.width() * f.clamp(0.0, 1.0)).max(5.0));
                        ui.painter()
                            .rect_filled(fb, CornerRadius::same(255), color_for(pct));
                    });
                });
            });
        }
    }
}

fn clipboard_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    let n = state.clip_history.len();
    title_row(
        ui,
        look,
        WidgetKind::Clipboard,
        (n > 0 && look.level > 0).then(|| n.to_string()),
    );
    let describe = |item: &meshlink_engine::ClipHistoryItem| match &item.payload {
        ClipPayload::Text(_) => (Icon::Text, item.preview.clone()),
        ClipPayload::Image { width, height, .. } => {
            (Icon::Image, format!("Image {width}×{height}"))
        }
    };
    if look.level == 0 {
        hero_stat(
            ui,
            look,
            &n.to_string(),
            if n == 1 { "clip" } else { "clips" },
        );
        return;
    }
    if n == 0 {
        empty_line(ui, look, Icon::Clipboard, "Copy something to sync it");
        if look.level >= 1
            && chip_button(ui, pal, look, id.with("send"), "Send Clipboard", Icon::Send)
        {
            actions.push(UiAction::SendClipboardNow);
        }
        return;
    }
    if look.level == 1 {
        if let Some(item) = state.clip_history.get(0) {
            let (icon, preview) = describe(item);
            mini_row(
                ui,
                look,
                icon,
                look.hue,
                &preview,
                &format!("from {}", item.origin_name),
                "",
            );
        }
        ui.add_space(2.0);
        if chip_button(ui, pal, look, id.with("send"), "Send Clipboard", Icon::Send) {
            actions.push(UiAction::SendClipboardNow);
        }
        return;
    }
    let items: Vec<_> = state.clip_history.items().collect();
    list_cols(ui, look, items.len(), 32.0, |ui, k| {
        let (icon, preview) = describe(items[k]);
        let resp = ui
            .scope(|ui| {
                mini_row(
                    ui,
                    look,
                    icon,
                    look.hue,
                    &preview,
                    &items[k].origin_name,
                    "Copy",
                )
            })
            .response
            .interact(Sense::click());
        if resp.clicked() {
            actions.push(UiAction::RecopyHistory(k));
        }
    });
}

fn calls_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    let now = now_unix_ms();
    let missed = state
        .call_log
        .iter()
        .filter(|c| {
            c.kind == CallLogKind::Missed && now.saturating_sub(c.when_unix_ms) < 86_400_000
        })
        .count();
    title_row(
        ui,
        look,
        WidgetKind::Calls,
        (missed > 0).then(|| format!("{missed} missed")),
    );
    if let Some(call) = &state.active_call {
        let who = call
            .contact_name
            .clone()
            .or_else(|| call.number.clone())
            .unwrap_or_else(|| "Unknown caller".into());
        let phase = match call.phase {
            CallUiPhase::Ringing => "Incoming call",
            CallUiPhase::Dialing => "Calling…",
            CallUiPhase::Answering => "Answering…",
            _ => "On call",
        };
        let ctx = ui.ctx().clone();
        let p = motion::pulse(&ctx);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            ui.painter().circle_filled(
                r.center(),
                11.0 + 4.0 * p,
                with_alpha(pal.green, (70.0 * (1.0 - p)) as u8 + 20),
            );
            ui.painter().circle_filled(r.center(), 11.0, pal.green);
            icons::paint(ui.painter(), r.shrink(9.0), Icon::Phone, Color32::WHITE);
            ui.vertical(|ui| {
                text(ui, &who, 13.5, look.fg, true);
                text(ui, phase, 11.5, look.fg2, false);
            });
        });
        if look.level >= 1 && chip_button(ui, pal, look, id.with("open"), "Open Call", Icon::Phone)
        {
            actions.push(UiAction::Navigate(PopupTab::CallsMessages));
        }
        return;
    }
    if look.level == 0 {
        if missed > 0 {
            hero_stat(ui, look, &missed.to_string(), "missed today");
        } else {
            hero_stat(ui, look, &state.call_log.len().to_string(), "recent calls");
        }
        return;
    }
    if state.call_log.is_empty() {
        empty_line(ui, look, Icon::Phone, "Recent calls appear here");
        return;
    }
    let n = if look.level == 1 {
        1
    } else {
        state.call_log.len()
    };
    list_cols(ui, look, n, 34.0, |ui, k| {
        let c = &state.call_log[k];
        let (kind, color, icon) = call_kind(pal, c.kind);
        let name = c
            .contact_name
            .as_ref()
            .map(|n| n.to_string())
            .unwrap_or_else(|| c.number.to_string());
        ui.horizontal(|ui| {
            let right_w = 34.0;
            ui.allocate_ui(
                Vec2::new((ui.available_width() - right_w).max(40.0), 30.0),
                |ui| {
                    mini_row(
                        ui,
                        look,
                        icon,
                        color,
                        &name,
                        &format!("{kind} · {}", relative_time(c.when_unix_ms, now)),
                        "",
                    );
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if chip_button(ui, pal, look, id.with(("dial", k)), "Call", Icon::Phone) {
                    actions.push(UiAction::DialNumber(c.number.to_string()));
                }
            });
        });
    });
}

fn messages_widget(ui: &mut Ui, pal: &Palette, look: &Look, state: &AppState) {
    let unread = state.sms_inbox.unread();
    title_row(
        ui,
        look,
        WidgetKind::Messages,
        (unread > 0).then(|| format!("{unread} new")),
    );
    if look.level == 0 {
        hero_stat(ui, look, &unread.to_string(), "unread");
        return;
    }
    let threads = &state.sms_inbox.threads;
    if threads.is_empty() {
        empty_line(ui, look, Icon::Message, "Open Messages to load chats");
        return;
    }
    let now = now_unix_ms();
    let n = if look.level == 1 { 1 } else { threads.len() };
    list_cols(ui, look, n, 32.0, |ui, k| {
        let t = &threads[k];
        let name = t
            .contact_name
            .as_ref()
            .map(|n| n.to_string())
            .or_else(|| t.addresses.iter().next().map(|a| a.to_string()))
            .unwrap_or_else(|| "Conversation".into());
        let color = if t.unread > 0 { pal.accent } else { pal.teal };
        mini_row(
            ui,
            look,
            Icon::Message,
            color,
            &name,
            &t.snippet,
            &relative_time(t.last_unix_ms, now),
        );
    });
}

fn notifications_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    let n = state.notifications.len();
    title_row(
        ui,
        look,
        WidgetKind::Notifications,
        (n > 0 && look.level > 0).then(|| n.to_string()),
    );
    if look.level == 0 {
        hero_stat(
            ui,
            look,
            &n.to_string(),
            if n == 1 { "alert" } else { "alerts" },
        );
        return;
    }
    if n == 0 {
        empty_line(ui, look, Icon::Bell, "You're all caught up");
        return;
    }
    let now = now_unix_ms();
    let shown = if look.level == 1 { 1 } else { n };
    list_cols(ui, look, shown, 32.0, |ui, k| {
        let nt = &state.notifications[k];
        let line = if nt.title.is_empty() {
            &nt.body
        } else {
            &nt.title
        };
        if let Some(code) = &nt.otp {
            ui.horizontal(|ui| {
                ui.allocate_ui(
                    Vec2::new((ui.available_width() - 84.0).max(40.0), 30.0),
                    |ui| {
                        mini_row(ui, look, Icon::Shield, pal.green, &nt.app_name, line, "");
                    },
                );
                if chip_button(ui, pal, look, id.with(("otp", k)), code, Icon::Copy) {
                    actions.push(UiAction::CopyOtp(code.clone()));
                }
            });
        } else {
            mini_row(
                ui,
                look,
                Icon::Bell,
                pal.red,
                &format!("{} · {}", nt.app_name, relative_time(nt.when_unix_ms, now)),
                line,
                "",
            );
        }
    });
}

fn hotspot_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    let on = state.hotspot_creds.is_some();
    title_row(ui, look, WidgetKind::Hotspot, None);
    let ctx = ui.ctx().clone();
    let t = motion::spring_bool(&ctx, id.with("on"), on, motion::styled(motion::BOUNCY));
    let busy = !on && state.hotspot_status != "Idle" && !state.hotspot_status.is_empty();
    if look.level == 0 {
        let avail = ui.available_rect_before_wrap();
        let c = avail.center() - Vec2::new(0.0, 8.0);
        let r = (avail.height().min(avail.width()) * 0.3).clamp(14.0, 30.0);
        let glow = if busy { motion::pulse(&ctx) } else { t };
        ui.painter().circle_filled(
            c,
            r * (1.0 + 0.25 * glow),
            with_alpha(look.hue, (50.0 * glow) as u8),
        );
        ui.painter()
            .circle_filled(c, r, if on { look.hue } else { look.track });
        icons::paint(
            ui.painter(),
            Rect::from_center_size(c, Vec2::splat(r * 1.1)),
            Icon::Hotspot,
            if on && !look.on_color {
                Color32::WHITE
            } else {
                look.fg
            },
        );
        ui.painter().text(
            Pos2::new(c.x, c.y + r + 12.0),
            Align2::CENTER_CENTER,
            if on {
                "On"
            } else if busy {
                "Starting…"
            } else {
                "Off"
            },
            font_semibold(12.0),
            look.fg2,
        );
        return;
    }
    let status = if on {
        "Hotspot is on"
    } else if busy {
        state.hotspot_status.as_str()
    } else {
        "Hotspot is off"
    };
    text(ui, status, 15.0, look.fg, true);
    if let Some(c) = &state.hotspot_creds {
        text(ui, &c.ssid, 12.0, look.fg2, false);
    } else {
        text(
            ui,
            "Share your phone's internet over the mesh",
            11.5,
            look.fg2,
            false,
        );
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if on {
            if look.level >= 2 && chip_button(ui, pal, look, id.with("join"), "Join", Icon::Link) {
                actions.push(UiAction::JoinHotspot);
            }
            if look.level >= 2
                && chip_button(ui, pal, look, id.with("pass"), "Copy Password", Icon::Copy)
            {
                actions.push(UiAction::CopyHotspotPass);
            }
            if chip_button(ui, pal, look, id.with("stop"), "Turn Off", Icon::Power) {
                actions.push(UiAction::StopHotspot);
            }
        } else if chip_button(ui, pal, look, id.with("start"), "Turn On", Icon::Power) {
            actions.push(UiAction::TurnOnHotspot);
        }
    });
}

fn files_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    let active: Vec<_> = state
        .transfers
        .iter()
        .filter(|t| t.status == TransferStatus::Active)
        .collect();
    title_row(
        ui,
        look,
        WidgetKind::Files,
        (!active.is_empty()).then(|| format!("{} active", active.len())),
    );
    let ctx = ui.ctx().clone();
    if look.level == 0 {
        let (done, total) = active
            .iter()
            .fold((0u64, 0u64), |(d, t), x| (d + x.done, t + x.total.max(1)));
        if active.is_empty() {
            hero_stat(ui, look, &state.transfers.len().to_string(), "transfers");
        } else {
            let avail = ui.available_rect_before_wrap();
            let r = (avail.height().min(avail.width()) * 0.38).clamp(16.0, 36.0);
            let f = motion::spring(
                &ctx,
                id.with("all"),
                done as f32 / total as f32,
                motion::SMOOTH,
            );
            ring(ui, avail.center(), r, f, look.hue, look.track, 6.0);
            ui.painter().text(
                avail.center(),
                Align2::CENTER_CENTER,
                format!("{:.0}%", f * 100.0),
                font_semibold((r * 0.5).max(11.0)),
                look.fg,
            );
        }
        return;
    }
    let list: Vec<_> = if active.is_empty() {
        state.transfers.iter().collect()
    } else {
        active
    };
    if list.is_empty() {
        empty_line(ui, look, Icon::Files, "No transfers yet");
        if chip_button(ui, pal, look, id.with("send"), "Send Files", Icon::Send) {
            actions.push(UiAction::PickAndSendFiles);
        }
        return;
    }
    let n = if look.level == 1 { 1 } else { list.len() };
    list_cols(ui, look, n, 40.0, |ui, k| {
        let t = list[k];
        let frac = if t.total == 0 {
            1.0
        } else {
            t.done as f32 / t.total as f32
        };
        let sub = match &t.status {
            TransferStatus::Active => format!(
                "{:.0}% · {}",
                frac * 100.0,
                if t.incoming { "receiving" } else { "sending" }
            ),
            TransferStatus::Done => "Done".into(),
            TransferStatus::Failed(_) => "Failed".into(),
        };
        mini_row(
            ui,
            look,
            if t.incoming {
                Icon::ArrowDown
            } else {
                Icon::ArrowUp
            },
            pal.purple,
            &t.name,
            &sub,
            "",
        );
        let wv = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(Vec2::new(wv, 4.0), Sense::hover());
        let f = motion::spring(&ctx, id.with(("bar", t.file_id)), frac, motion::SMOOTH);
        ui.painter()
            .rect_filled(bar, CornerRadius::same(255), look.track);
        let mut fb = bar;
        fb.set_width((bar.width() * f.clamp(0.0, 1.0)).max(4.0));
        ui.painter()
            .rect_filled(fb, CornerRadius::same(255), look.hue);
    });
}

fn actions_widget(
    ui: &mut Ui,
    pal: &Palette,
    look: &Look,
    state: &AppState,
    id: Id,
    actions: &mut Vec<UiAction>,
) {
    title_row(ui, look, WidgetKind::Actions, None);
    let phone = state
        .paired_devices
        .values()
        .find(|d| d.online && d.platform == Platform::AndroidPhone)
        .map(|d| d.device_id);
    let paused = state.settings.connections_paused;
    let hotspot_on = state.hotspot_creds.is_some();
    let all: Vec<(Icon, &str, Color32, Option<Vec<UiAction>>)> = vec![
        (
            Icon::Clipboard,
            "Send Clip",
            pal.orange,
            Some(vec![UiAction::SendClipboardNow]),
        ),
        (
            Icon::Qr,
            "Pair",
            pal.accent,
            Some(vec![
                UiAction::GenerateQr,
                UiAction::Navigate(PopupTab::Devices),
            ]),
        ),
        (
            Icon::Speaker,
            "Ring Phone",
            pal.red,
            phone.map(|p| vec![UiAction::RingPeer(p)]),
        ),
        (
            if paused { Icon::Play } else { Icon::Pause },
            if paused { "Resume" } else { "Pause" },
            pal.indigo,
            Some(vec![UiAction::SetPaused(!paused)]),
        ),
        (
            Icon::Files,
            "Send Files",
            pal.purple,
            Some(vec![UiAction::PickAndSendFiles]),
        ),
        (
            Icon::Hotspot,
            if hotspot_on { "Hotspot Off" } else { "Hotspot" },
            pal.green,
            Some(vec![if hotspot_on {
                UiAction::StopHotspot
            } else {
                UiAction::TurnOnHotspot
            }]),
        ),
        (
            Icon::Screen,
            "Screen",
            pal.teal,
            Some(vec![UiAction::Navigate(PopupTab::ScreenSharing)]),
        ),
        (
            Icon::Phone,
            "Dialer",
            pal.green,
            Some(vec![UiAction::Navigate(PopupTab::CallsMessages)]),
        ),
    ];
    let (cols, rows, labels) = match look.level {
        0 => (2, 2, false),
        1 => (4, 1, true),
        2 => (3, 2, true),
        _ => (4, 2, true),
    };
    let avail = ui.available_rect_before_wrap();
    let gap = 8.0;
    let cell = Vec2::new(
        (avail.width() - gap * (cols - 1) as f32) / cols as f32,
        (avail.height() - gap * (rows - 1) as f32) / rows as f32,
    );
    let ctx = ui.ctx().clone();
    for (k, (icon, label, color, act)) in all.into_iter().take(cols * rows).enumerate() {
        let (c, r) = (k % cols, k / cols);
        let rect = Rect::from_min_size(
            avail.min + Vec2::new(c as f32 * (cell.x + gap), r as f32 * (cell.y + gap)),
            cell,
        );
        let tid = id.with(("tile", k));
        let enabled = act.is_some();
        let resp = ui.interact(
            rect,
            tid,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let hover = motion::spring_bool(
            &ctx,
            tid.with("h"),
            resp.hovered() && enabled,
            motion::SNAPPY,
        );
        let squash = motion::press_squash(&ctx, tid, resp.is_pointer_button_down_on());
        if resp.clicked() {
            motion::kick(&ctx, tid.with("j"), 10.0);
            if let Some(list) = act {
                actions.extend(list);
            }
        }
        let j = motion::wobble(&ctx, tid.with("j"), motion::JELLY);
        let rr = Rect::from_center_size(
            rect.center(),
            rect.size()
                * squash
                * Vec2::new(1.0 + 0.04 * j, 1.0 - 0.05 * j)
                * (1.0 + 0.03 * hover * motion::amp()),
        );
        let fill = if look.on_color {
            with_alpha(Color32::WHITE, (44.0 + 30.0 * hover) as u8)
        } else {
            with_alpha(
                color,
                (if pal.is_dark { 44.0 } else { 28.0 } + 26.0 * hover) as u8,
            )
        };
        let painter = ui.painter();
        let tile_cr = (rr.height().min(rr.width()) * 0.28).min(14.0);
        painter.rect_filled(rr, CornerRadius::same(tile_cr.round() as u8), fill);
        let fg = if !enabled {
            look.fg3
        } else if look.on_color {
            Color32::WHITE
        } else {
            color
        };
        let show_label = labels && rr.height() >= 46.0;
        let icon_sz =
            (rr.height().min(rr.width()) * if show_label { 0.36 } else { 0.5 }).clamp(12.0, 26.0);
        let icon_c = if show_label {
            Pos2::new(rr.center().x, rr.center().y - 7.0)
        } else {
            rr.center()
        };
        icons::paint(
            painter,
            Rect::from_center_size(icon_c, Vec2::splat(icon_sz)),
            icon,
            fg,
        );
        if show_label {
            let max_chars = ((rr.width() / 6.2) as usize).max(3);
            painter.text(
                Pos2::new(rr.center().x, rr.bottom() - 10.0),
                Align2::CENTER_CENTER,
                truncate_chars(label, max_chars),
                font_medium(10.5),
                if look.on_color {
                    Color32::WHITE
                } else {
                    look.fg2
                },
            );
        }
        let _ = resp.on_hover_text(label);
    }
}

fn activity_widget(ui: &mut Ui, pal: &Palette, look: &Look, state: &AppState) {
    let n = state.activity.len();
    title_row(ui, look, WidgetKind::Activity, None);
    if look.level == 0 {
        hero_stat(ui, look, &n.to_string(), "events");
        return;
    }
    if n == 0 {
        empty_line(ui, look, Icon::Activity, "Nothing yet");
        return;
    }
    let now = now_unix_ms();
    let items: Vec<_> = state.activity.iter().collect();
    let shown = if look.level == 1 { 2 } else { n };
    list_cols(ui, look, shown, 30.0, |ui, k| {
        let it = items[k];
        mini_row(
            ui,
            look,
            Icon::Activity,
            pal.purple,
            &it.summary,
            it.category.label(),
            &relative_time(it.timestamp_unix_ms, now),
        );
    });
}
