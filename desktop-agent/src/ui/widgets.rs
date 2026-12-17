//! MeshLink component library for the desktop Hub.
//!
//! Every screen is composed from these pieces so typography, spacing, radius, color, motion and
//! interaction states stay consistent. Components are immediate-mode functions; any animation
//! state lives in egui temp memory keyed by the widget id and settles to zero cost.
#![forbid(unsafe_code)]

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2,
};
use meshlink_proto::msg::Platform;

use crate::ui::icons::{self, Icon};
use crate::ui::motion::{self, Spring, GENTLE, SMOOTH, SNAPPY};
use crate::ui::theme::{
    font_medium, font_regular, font_semibold, mix, radius, space, type_size, with_alpha, Palette,
};

// ============================================================================================
// Text
// ============================================================================================

pub fn title(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_semibold(type_size::TITLE))
        .color(pal.text)
}
pub fn headline(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_semibold(type_size::HEADLINE))
        .color(pal.text)
}
pub fn strong(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_medium(type_size::BODY))
        .color(pal.text)
}
pub fn body(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_regular(type_size::BODY))
        .color(pal.text)
}
pub fn secondary(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_regular(type_size::CALLOUT))
        .color(pal.text_secondary)
}
pub fn caption(text: impl Into<String>, pal: &Palette) -> RichText {
    RichText::new(text)
        .font(font_regular(type_size::CAPTION))
        .color(pal.text_tertiary)
}

/// Single-line label that truncates with an ellipsis instead of wrapping.
pub fn label_trunc(ui: &mut Ui, text: RichText) -> Response {
    ui.add(egui::Label::new(text).truncate())
}

/// Wrapping label.
pub fn label_wrap(ui: &mut Ui, text: RichText) -> Response {
    ui.add(egui::Label::new(text).wrap())
}

// ============================================================================================
// Page structure
// ============================================================================================

/// Large page title with an optional subtitle and trailing actions (right aligned).
pub fn page_header(
    ui: &mut Ui,
    pal: &Palette,
    title_text: &str,
    subtitle: &str,
    trailing: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title(title_text, pal));
            if !subtitle.is_empty() {
                ui.label(secondary(subtitle, pal));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = space::SM;
            trailing(ui);
        });
    });
    ui.add_space(space::LG);
}

/// Section heading above a group or card stack, with optional trailing link-style action.
pub fn section(ui: &mut Ui, pal: &Palette, text: &str, trailing: impl FnOnce(&mut Ui)) {
    ui.add_space(space::SM);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(text)
                .font(font_semibold(type_size::BODY))
                .color(pal.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            trailing(ui);
        });
    });
    ui.add_space(space::XS + 2.0);
}

/// Fade + rise + grow arrival animation for a block keyed by `id` (first appearance only).
/// Purely visual: the block's layout never moves, so nothing below it jumps.
pub fn appear<R>(ui: &mut Ui, id: Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = motion::spring_from(
        ui.ctx(),
        id.with("appear"),
        0.0,
        1.0,
        motion::styled(SMOOTH),
    );
    appear_with(ui, t, add)
}

/// Arrival progress for the next card or row on the page: every surface drawn through this
/// library takes the next slot of one page-wide cascade, so pages build up top-to-bottom in
/// ~35 ms steps each time they are opened instead of appearing all at once.
fn auto_cascade(ui: &Ui) -> f32 {
    let ctx = ui.ctx();
    if motion::reduced() {
        return 1.0;
    }
    let pass = ctx.cumulative_pass_nr();
    let idx = ctx.data_mut(|d| {
        let e = d.get_temp_mut_or_insert_with(Id::new("auto_cascade_counter"), || (pass, 0usize));
        if e.0 != pass {
            *e = (pass, 0);
        }
        let i = e.1;
        e.1 += 1;
        i
    });
    let group = Id::new(("auto_cascade", crate::ui::page_generation(ctx)));
    motion::stagger(ctx, group, idx, motion::styled(SMOOTH))
}

fn appear_with<R>(ui: &mut Ui, t: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let start = motion::shape_cursor(&ctx, layer);
    let inner = ui.scope(|ui| {
        ui.multiply_opacity(t.clamp(0.0, 1.0));
        add(ui)
    });
    if t < 0.999 {
        let r = inner.response.rect;
        let mut d = motion::Deform::new(Pos2::new(r.center().x, r.top()));
        d.offset = Vec2::new(0.0, (1.0 - t) * 10.0);
        d.scale = Vec2::splat(0.965 + 0.035 * t);
        motion::deform_shapes(&ctx, layer, start, d);
    }
    inner.inner
}

// ============================================================================================
// Surfaces
// ============================================================================================

/// Opaque content card.
pub fn card_frame(pal: &Palette) -> Frame {
    Frame::new()
        .fill(pal.surface)
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::same(16))
        .stroke(Stroke::new(1.0_f32, card_stroke(pal)))
        .shadow(pal.shadow_sm())
}

fn card_stroke(pal: &Palette) -> Color32 {
    if pal.is_dark {
        with_alpha(Color32::WHITE, 14)
    } else {
        with_alpha(Color32::BLACK, 12)
    }
}

pub fn card<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = auto_cascade(ui);
    appear_with(ui, t, |ui| {
        card_frame(pal)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner
    })
}

/// Card that elevates on hover and is clickable on its background (children keep priority).
/// Cascades in with the page, lifts on hover, sinks when pressed and wobbles when clicked.
pub fn hover_card(ui: &mut Ui, pal: &Palette, id: Id, add: impl FnOnce(&mut Ui)) -> Response {
    let t = auto_cascade(ui);
    appear_with(ui, t, |ui| hover_card_inner(ui, pal, id, add))
}

fn hover_card_inner(ui: &mut Ui, pal: &Palette, id: Id, add: impl FnOnce(&mut Ui)) -> Response {
    let rect_key = id.with("rect");
    let last: Option<Rect> = ui.ctx().data(|d| d.get_temp(rect_key));
    let bg_resp = last.map(|r| ui.interact(r, id, Sense::click()));
    let hovered = bg_resp.as_ref().is_some_and(|r| r.hovered())
        || last.is_some_and(|r| ui.rect_contains_pointer(r));
    let t = motion::spring_bool(ui.ctx(), id.with("hover"), hovered, SMOOTH);
    let pressed = bg_resp
        .as_ref()
        .is_some_and(|r| r.is_pointer_button_down_on());
    let shadow = if t > 0.01 {
        let a = pal.shadow_sm();
        let b = pal.shadow_md();
        egui::Shadow {
            offset: [
                0,
                (f32::from(a.offset[1]) + (f32::from(b.offset[1]) - f32::from(a.offset[1])) * t)
                    as i8,
            ],
            blur: (f32::from(a.blur) + (f32::from(b.blur) - f32::from(a.blur)) * t) as u8,
            spread: 0,
            color: mix(a.color, b.color, t),
        }
    } else {
        pal.shadow_sm()
    };
    let fill = if pal.is_dark {
        mix(pal.surface, pal.surface_raised, t)
    } else {
        pal.surface
    };
    let fill = if pressed {
        mix(fill, pal.fill_pressed, 0.25)
    } else {
        fill
    };
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let start = motion::shape_cursor(&ctx, layer);
    let out = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::same(16))
        .stroke(Stroke::new(1.0_f32, card_stroke(pal)))
        .shadow(shadow)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    let rect = out.response.rect;
    // Lift towards the pointer on hover, sink a touch while pressed, bounce back on release.
    let press = motion::spring(
        &ctx,
        id.with("card_press"),
        f32::from(u8::from(pressed)),
        if pressed { SNAPPY } else { motion::rebound() },
    );
    if bg_resp.as_ref().is_some_and(|r| r.clicked()) {
        motion::kick(&ctx, id.with("card_jelly"), 5.0);
    }
    let jelly = motion::wobble(&ctx, id.with("card_jelly"), motion::JELLY);
    let a = motion::amp();
    let mut d = motion::Deform::new(rect.center());
    d.offset = Vec2::new(0.0, -2.0 * t * a + 1.0 * press);
    d.scale = Vec2::splat(1.0 + 0.006 * t * a - 0.018 * press * a.max(0.4))
        + Vec2::new(0.012, -0.012) * jelly;
    motion::deform_shapes(&ctx, layer, start, d);
    ctx.data_mut(|d| d.insert_temp(rect_key, rect));
    bg_resp.unwrap_or(out.response)
}

/// Settings-style grouped list container. Use [`row`] and [`row_separator`] inside.
pub fn group<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = auto_cascade(ui);
    appear_with(ui, t, |ui| group_inner(ui, pal, add))
}

fn group_inner<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(pal.surface)
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::symmetric(14, 2))
        .stroke(Stroke::new(1.0_f32, card_stroke(pal)))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// Hairline between grouped rows, inset from the left by `inset` points.
pub fn row_separator(ui: &mut Ui, pal: &Palette, inset: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left() + inset, rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, pal.separator),
    );
}

/// One grouped row: optional colored icon well, title, optional subtitle, trailing controls.
pub fn row(
    ui: &mut Ui,
    pal: &Palette,
    leading: Option<(Icon, Color32)>,
    title_text: &str,
    subtitle: Option<&str>,
    trailing: impl FnOnce(&mut Ui),
) {
    let min_h = if subtitle.is_some() { 50.0 } else { 40.0 };
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), min_h),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.set_min_height(min_h);
            ui.spacing_mut().item_spacing.x = space::SM;
            trailing(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if let Some((icon, color)) = leading {
                    icon_well(ui, icon, color, 24.0);
                }
                match subtitle {
                    // A lone label sits directly in the centered row so it lines up with controls.
                    None => {
                        label_wrap(ui, body(title_text, pal));
                    }
                    Some(sub) => {
                        ui.vertical(|ui| {
                            ui.add_space(7.0);
                            ui.spacing_mut().item_spacing.y = 1.0;
                            label_wrap(ui, body(title_text, pal));
                            label_wrap(ui, secondary(sub, pal));
                            ui.add_space(7.0);
                        });
                    }
                }
            });
        },
    );
}

/// Clickable list row with hover highlight (used inside cards for contacts, recents, etc.).
pub fn list_row(ui: &mut Ui, pal: &Palette, id: Id, add: impl FnOnce(&mut Ui)) -> Response {
    let t = auto_cascade(ui);
    appear_with(ui, t, |ui| list_row_inner(ui, pal, id, add))
}

fn list_row_inner(ui: &mut Ui, pal: &Palette, id: Id, add: impl FnOnce(&mut Ui)) -> Response {
    let rect_key = id.with("rect");
    let last: Option<Rect> = ui.ctx().data(|d| d.get_temp(rect_key));
    let bg_resp = last.map(|r| ui.interact(r, id, Sense::click()));
    let hovered = last.is_some_and(|r| ui.rect_contains_pointer(r));
    let t = motion::spring_bool(ui.ctx(), id.with("hover"), hovered, SNAPPY);
    let bg_idx = ui.painter().add(egui::Shape::Noop);
    let inner = ui.scope_builder(UiBuilder::new(), |ui| {
        Frame::new()
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui);
            })
            .response
    });
    let rect = inner.inner.rect;
    if t > 0.001 {
        ui.painter().set(
            bg_idx,
            egui::Shape::rect_filled(
                rect,
                CornerRadius::same(radius::SM),
                with_alpha(pal.fill_hover, (f32::from(pal.fill_hover.a()) * t) as u8),
            ),
        );
    }
    ui.ctx().data_mut(|d| d.insert_temp(rect_key, rect));
    bg_resp.unwrap_or(inner.response)
}

// ============================================================================================
// Buttons
// ============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Filled accent.
    Primary,
    /// Neutral fill.
    Secondary,
    /// Accent text on accent tint.
    Tinted,
    /// Text only (link style).
    Plain,
    /// Filled red.
    Destructive,
    /// Red text on red tint.
    DestructiveTinted,
}

/// Builder for a MeshLink button.
#[must_use]
pub struct Btn<'a> {
    label: &'a str,
    kind: Kind,
    icon: Option<Icon>,
    large: bool,
    enabled: bool,
    min_width: f32,
    pill: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Btn<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            kind: Kind::Secondary,
            icon: None,
            large: false,
            enabled: true,
            min_width: 0.0,
            pill: false,
            tooltip: None,
        }
    }
    pub fn primary(label: &'a str) -> Self {
        Self::new(label).kind(Kind::Primary)
    }
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }
    pub fn tooltip(mut self, t: &'a str) -> Self {
        self.tooltip = Some(t);
        self
    }

    pub fn show(self, ui: &mut Ui, pal: &Palette) -> Response {
        let font = font_medium(if self.large { 14.0 } else { type_size::BODY });
        let galley = ui
            .painter()
            .layout_no_wrap(self.label.to_owned(), font, Color32::PLACEHOLDER);
        let h = if self.large { 36.0 } else { 28.0 };
        let pad = if self.large { 18.0 } else { 12.0 };
        let icon_sz = if self.large { 17.0 } else { 15.0 };
        let has_text = !self.label.is_empty();
        let icon_w = match (self.icon.is_some(), has_text) {
            (true, true) => icon_sz + 6.0,
            (true, false) => icon_sz,
            _ => 0.0,
        };
        let w = if has_text {
            galley.size().x + icon_w + pad * 2.0
        } else {
            h
        }
        .max(self.min_width);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let ctx = ui.ctx().clone();
        let hover = motion::spring_bool(
            &ctx,
            resp.id.with("h"),
            resp.hovered() && self.enabled,
            SNAPPY,
        );
        let squash = motion::press_squash(&ctx, resp.id, resp.is_pointer_button_down_on());
        if resp.clicked() {
            motion::kick(&ctx, resp.id.with("jelly"), 7.0);
        }
        let jelly = motion::wobble(&ctx, resp.id.with("jelly"), motion::JELLY);
        let scale = Vec2::new(
            squash.x * (1.0 + 0.025 * jelly),
            squash.y * (1.0 - 0.035 * jelly),
        );
        let en = motion::spring_bool(&ctx, resp.id.with("en"), self.enabled, SNAPPY);

        let (bg, bg_hover, fg) = match self.kind {
            Kind::Primary => (pal.accent, pal.accent_hover, pal.text_on_accent),
            Kind::Secondary => (pal.fill, pal.fill_hover, pal.text),
            Kind::Tinted => (
                pal.accent_soft,
                with_alpha(pal.accent, pal.accent_soft.a().saturating_add(20)),
                pal.accent,
            ),
            Kind::Plain => (Color32::TRANSPARENT, pal.fill, pal.accent),
            Kind::Destructive => (pal.red, pal.red.gamma_multiply(0.9), Color32::WHITE),
            Kind::DestructiveTinted => (
                pal.red_soft,
                with_alpha(pal.red, pal.red_soft.a().saturating_add(20)),
                pal.red,
            ),
        };
        let mut fill = mix(bg, bg_hover, hover);
        if self.kind == Kind::Primary && resp.is_pointer_button_down_on() {
            fill = pal.accent_pressed;
        }
        let mut fg = fg;
        if en < 0.999 {
            let dim = 0.4 + 0.6 * en;
            fill = fill.gamma_multiply(dim);
            fg = fg.gamma_multiply(dim);
        }
        let r = Rect::from_center_size(rect.center(), rect.size() * scale);
        let cr = if self.pill {
            CornerRadius::same(radius::PILL)
        } else if self.large {
            CornerRadius::same(10)
        } else {
            CornerRadius::same(radius::SM - 1)
        };
        let painter = ui.painter();
        painter.rect_filled(r, cr, fill);
        // Lit top edge on filled buttons (Liquid Glass detail).
        if matches!(self.kind, Kind::Primary | Kind::Destructive) {
            painter.rect_stroke(
                r.shrink(0.5),
                cr,
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, (26.0 * en) as u8)),
                StrokeKind::Inside,
            );
        }
        let content_w = if has_text {
            galley.size().x + icon_w
        } else {
            icon_w
        };
        let mut x = r.center().x - content_w / 2.0;
        if let Some(icon) = self.icon {
            let ir = Rect::from_center_size(
                Pos2::new(x + icon_sz / 2.0, r.center().y),
                Vec2::splat(icon_sz),
            );
            icons::paint(painter, ir, icon, fg);
            x += icon_w;
        }
        if has_text {
            let pos = Pos2::new(x, r.center().y - galley.size().y / 2.0);
            painter.galley(pos, galley, fg);
        }
        if resp.has_focus() {
            painter.rect_stroke(
                r.expand(2.0),
                cr,
                Stroke::new(2.0_f32, with_alpha(pal.accent, 140)),
                StrokeKind::Outside,
            );
        }
        if let Some(t) = self.tooltip {
            resp = resp.on_hover_text(t);
        }
        resp
    }
}

/// Round icon-only button with hover fill.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_sized(ui, pal, icon, tooltip, 28.0, pal.text_secondary)
}

pub fn icon_button_sized(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    size: f32,
    color: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let ctx = ui.ctx().clone();
    let t = motion::spring_bool(&ctx, resp.id.with("h"), resp.hovered(), SNAPPY);
    let squash = motion::press_squash(&ctx, resp.id, resp.is_pointer_button_down_on());
    if resp.clicked() {
        motion::kick(&ctx, resp.id.with("jelly"), 8.0);
    }
    let jelly = motion::wobble(&ctx, resp.id.with("jelly"), motion::JELLY);
    let scale = squash * (1.0 + 0.05 * t * motion::amp()) + Vec2::new(0.04, -0.04) * jelly;
    let r = Rect::from_center_size(rect.center(), rect.size() * scale);
    if t > 0.001 {
        ui.painter().rect_filled(
            r,
            CornerRadius::same(radius::SM),
            with_alpha(pal.fill_hover, (f32::from(pal.fill_hover.a()) * t) as u8),
        );
    }
    let ic = Rect::from_center_size(r.center(), Vec2::splat(size * 0.58));
    icons::paint(ui.painter(), ic, icon, mix(color, pal.text, t * 0.6));
    resp.on_hover_text(tooltip)
}

// ============================================================================================
// Controls
// ============================================================================================

/// Animated switch. Returns a response whose `changed()` is true when toggled.
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let size = Vec2::new(36.0, 21.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let ctx = ui.ctx().clone();
    // The knob overshoots its end stop a little and stretches while it travels (squash & stretch).
    let (t_raw, vel) = motion::spring_vel(
        &ctx,
        resp.id.with("on"),
        f32::from(u8::from(*on)),
        motion::styled(Spring {
            omega: 24.0,
            zeta: 0.62,
        }),
    );
    let t = t_raw.clamp(0.0, 1.0);
    let held = motion::spring_bool(
        &ctx,
        resp.id.with("held"),
        resp.is_pointer_button_down_on(),
        SNAPPY,
    );
    let hover = motion::spring_bool(&ctx, resp.id.with("hover"), resp.hovered(), SNAPPY);
    let painter = ui.painter();
    let cr = CornerRadius::same(radius::PILL);
    let off_track = mix(
        pal.fill_pressed,
        pal.fill_pressed.gamma_multiply(1.4),
        hover,
    );
    let track = mix(off_track, pal.accent, t);
    painter.rect_filled(rect, cr, track);
    let pad = 2.0;
    let knob_h = rect.height() - pad * 2.0;
    let stretch = (vel.abs() * 0.9 * motion::amp()).min(7.0);
    let knob_w = knob_h + 4.0 * held + stretch;
    let squish = (stretch * 0.25).min(1.5);
    let x0 = rect.left() + pad;
    let x1 = rect.right() - pad - knob_w;
    let overshoot = (t_raw - t) * 10.0;
    let knob = Rect::from_min_size(
        Pos2::new(x0 + (x1 - x0) * t + overshoot, rect.top() + pad + squish),
        Vec2::new(knob_w, knob_h - squish * 2.0),
    );
    painter.add(
        egui::Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: with_alpha(Color32::BLACK, 50),
        }
        .as_shape(knob, cr),
    );
    painter.rect_filled(knob, cr, Color32::WHITE);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            cr,
            Stroke::new(2.0_f32, with_alpha(pal.accent, 140)),
            StrokeKind::Outside,
        );
    }
    resp
}

/// Animated segmented control. Returns the newly clicked index, if any.
pub fn segmented(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    options: &[&str],
    selected: usize,
) -> Option<usize> {
    let font = font_medium(type_size::CALLOUT);
    let galleys: Vec<_> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap((*o).to_owned(), font.clone(), Color32::PLACEHOLDER)
        })
        .collect();
    let seg_w = galleys
        .iter()
        .map(|g| g.size().x + 26.0)
        .fold(56.0_f32, f32::max);
    let h = 26.0;
    let pad = 2.0;
    // Equal segments sized to the longest label, shrunk to fit narrow windows instead of
    // spilling past the right edge (which would also widen everything below it).
    let fit = ((ui.available_width() - pad * 2.0) / options.len().max(1) as f32).max(40.0);
    let seg_w = seg_w.min(fit);
    let total = Vec2::new(seg_w * options.len() as f32 + pad * 2.0, h);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    let ctx = ui.ctx().clone();
    let target_x = selected as f32;
    let (x, vel) = motion::spring_vel(
        &ctx,
        id.with("thumb"),
        target_x,
        motion::styled(Spring {
            omega: 20.0,
            zeta: 0.7,
        }),
    );
    let painter = ui.painter().clone();
    let cr_track = CornerRadius::same(radius::SM);
    painter.rect_filled(rect, cr_track, pal.fill);
    // The thumb stretches in its direction of travel and slims a little, like a drop of liquid.
    let stretch = (vel.abs() * seg_w * 0.035 * motion::amp()).min(seg_w * 0.28);
    let slim = (stretch * 0.08).min(2.0);
    let lead = if vel > 0.0 { 0.0 } else { stretch };
    let thumb = Rect::from_min_size(
        Pos2::new(
            rect.left() + pad + x * seg_w - lead,
            rect.top() + pad + slim,
        ),
        Vec2::new(seg_w + stretch, h - pad * 2.0 - slim * 2.0),
    )
    .intersect(rect.shrink(pad * 0.5));
    let thumb_fill = if pal.is_dark {
        Color32::from_rgb(99, 99, 102)
    } else {
        Color32::WHITE
    };
    painter.add(
        pal.shadow_sm()
            .as_shape(thumb, CornerRadius::same(radius::SM - 2)),
    );
    painter.rect_filled(thumb, CornerRadius::same(radius::SM - 2), thumb_fill);
    let mut clicked = None;
    for (i, g) in galleys.into_iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(rect.left() + pad + i as f32 * seg_w, rect.top()),
            Vec2::new(seg_w, h),
        );
        let resp = ui.interact(seg, id.with(i), Sense::click());
        if resp.clicked() && i != selected {
            clicked = Some(i);
        }
        let near = 1.0 - (x - i as f32).abs().min(1.0);
        let fg = mix(
            pal.text_secondary,
            pal.text,
            near.max(if resp.hovered() { 0.6 } else { 0.0 }),
        );
        painter.galley(
            Pos2::new(
                seg.center().x - g.size().x / 2.0,
                seg.center().y - g.size().y / 2.0,
            ),
            g,
            fg,
        );
    }
    clicked
}

/// Rounded search field with leading magnifier and trailing clear button.
pub fn search_field(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let mut resp_out = None;
    Frame::new()
        .fill(pal.field)
        .corner_radius(CornerRadius::same(radius::SM))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(width - 16.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icons::show(ui, Icon::Search, 14.0, pal.text_tertiary);
                let clear_w = if text.is_empty() { 0.0 } else { 20.0 };
                let r = ui.add(
                    TextEdit::singleline(text)
                        .frame(false)
                        .hint_text(RichText::new(hint).color(pal.text_tertiary))
                        .font(font_regular(type_size::BODY))
                        .text_color(pal.text)
                        .margin(Margin::symmetric(0, 2))
                        .desired_width(ui.available_width() - clear_w),
                );
                if !text.is_empty()
                    && icon_button_sized(ui, pal, Icon::Close, "Clear", 18.0, pal.text_tertiary)
                        .clicked()
                {
                    text.clear();
                }
                resp_out = Some(r);
            });
        });
    resp_out.unwrap_or_else(|| ui.label(""))
}

/// Plain rounded text field.
pub fn text_field(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let resp = Frame::new()
        .fill(pal.field)
        .corner_radius(CornerRadius::same(radius::SM))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(text)
                    .frame(false)
                    .hint_text(RichText::new(hint).color(pal.text_tertiary))
                    .font(font_regular(type_size::BODY))
                    .text_color(pal.text)
                    .margin(Margin::symmetric(0, 2))
                    .desired_width((width - 20.0).max(40.0)),
            )
        });
    let inner = resp.inner;
    if inner.has_focus() {
        ui.painter().rect_stroke(
            resp.response.rect.expand(1.5),
            CornerRadius::same(radius::SM + 1),
            Stroke::new(2.0_f32, with_alpha(pal.accent, 130)),
            StrokeKind::Outside,
        );
    }
    inner
}

/// Animated thin progress bar.
pub fn progress(ui: &mut Ui, pal: &Palette, id: Id, frac: f32, color: Color32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    let f = motion::spring(ui.ctx(), id.with("progress"), frac.clamp(0.0, 1.0), SMOOTH);
    let cr = CornerRadius::same(radius::PILL);
    ui.painter().rect_filled(rect, cr, pal.fill);
    if f > 0.0 {
        let mut fr = rect;
        fr.set_width((rect.width() * f).max(rect.height()));
        ui.painter().rect_filled(fr, cr, color);
    }
}

// ============================================================================================
// Identity, status
// ============================================================================================

/// System Settings–style colored icon well with a white glyph.
pub fn icon_well(ui: &mut Ui, icon: Icon, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let cr = CornerRadius::same((size * 0.26).round() as u8);
    ui.painter().rect_filled(rect, cr, color);
    // Subtle top-lit gradient approximation.
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        cr,
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 30)),
        StrokeKind::Inside,
    );
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(size * 0.62)),
        icon,
        Color32::WHITE,
    );
    resp
}

/// Tinted circular well with a colored glyph (softer than [`icon_well`]).
pub fn soft_well(ui: &mut Ui, icon: Icon, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size / 2.0, with_alpha(color, 36));
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(size * 0.52)),
        icon,
        color,
    );
    resp
}

pub fn platform_icon(p: Platform) -> Icon {
    match p {
        Platform::MacOs | Platform::Windows => Icon::Laptop,
        Platform::AndroidPhone => Icon::PhoneDevice,
        Platform::AndroidTablet => Icon::Tablet,
        Platform::Unknown(_) => Icon::Devices,
    }
}

pub fn platform_color(pal: &Palette, p: Platform) -> Color32 {
    match p {
        Platform::MacOs => pal.indigo,
        Platform::Windows => pal.accent,
        Platform::AndroidPhone => pal.green,
        Platform::AndroidTablet => pal.orange,
        Platform::Unknown(_) => pal.gray,
    }
}

/// Device avatar: tinted circle with platform glyph and an animated presence dot.
pub fn device_avatar(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    platform: Platform,
    online: bool,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let hue = platform_color(pal, platform);
    let t = motion::spring_bool(ui.ctx(), id.with("online"), online, GENTLE);
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        size / 2.0,
        with_alpha(hue, if pal.is_dark { 46 } else { 32 }),
    );
    icons::paint(
        painter,
        Rect::from_center_size(rect.center(), Vec2::splat(size * 0.5)),
        platform_icon(platform),
        hue,
    );
    let dot_r = (size * 0.13).max(4.0);
    let c = Pos2::new(rect.right() - dot_r * 0.9, rect.bottom() - dot_r * 0.9);
    painter.circle_filled(c, dot_r + 2.0, pal.surface);
    painter.circle_filled(c, dot_r, mix(pal.text_tertiary, pal.green, t));
}

/// Monogram avatar (contacts, apps without icons).
pub fn monogram(ui: &mut Ui, pal: &Palette, name: &str, size: f32, rounded_square: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let hue = pal.avatar_hue(name);
    // Initials from words that start with a letter ("2107 Ved Suthar" -> "VS").
    let mut initials: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next().filter(|c| c.is_alphabetic()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if initials.is_empty() {
        initials = name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
    }
    let initials = if initials.is_empty() {
        "#".to_string()
    } else {
        initials
    };
    let painter = ui.painter();
    if rounded_square {
        painter.rect_filled(rect, CornerRadius::same((size * 0.24) as u8), hue);
    } else {
        // Contacts-style gradient feel: soft fill + strong glyph.
        painter.circle_filled(rect.center(), size / 2.0, mix(hue, Color32::WHITE, 0.08));
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initials,
        font_semibold(size * 0.4),
        Color32::WHITE,
    );
}

/// Status pill with a leading dot.
pub fn pill(ui: &mut Ui, pal: &Palette, text: &str, color: Color32) -> Response {
    let font = font_medium(type_size::CAPTION);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let h = 20.0;
    let w = g.size().x + 8.0 + 6.0 + 18.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(radius::PILL),
        with_alpha(color, if pal.is_dark { 40 } else { 30 }),
    );
    painter.circle_filled(Pos2::new(rect.left() + 10.0, rect.center().y), 3.0, color);
    let text_color = if pal.is_dark {
        color
    } else {
        mix(color, Color32::BLACK, 0.25)
    };
    painter.galley(
        Pos2::new(rect.left() + 17.0, rect.center().y - g.size().y / 2.0),
        g,
        text_color,
    );
    resp
}

/// Small rounded count badge (sidebar, tabs).
pub fn count_badge(ui: &mut Ui, pal: &Palette, text: &str, emphasized: bool) {
    let font = font_medium(type_size::CAPTION);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let w = (g.size().x + 12.0).max(18.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 17.0), Sense::hover());
    let (bg, fg) = if emphasized {
        (pal.accent, pal.text_on_accent)
    } else {
        (Color32::TRANSPARENT, pal.text_tertiary)
    };
    // Pop with a jelly wobble whenever the count changes ("3" → "4").
    let ctx = ui.ctx().clone();
    let jid = resp.id.with("badge_jelly");
    let hash = egui::util::hash(text);
    let prev: Option<u64> = ctx.data(|d| d.get_temp(jid.with("txt")));
    if prev.is_some_and(|p| p != hash) {
        motion::kick(&ctx, jid, 9.0);
    }
    ctx.data_mut(|d| d.insert_temp(jid.with("txt"), hash));
    let j = motion::wobble(&ctx, jid, motion::JELLY);
    let start = motion::shape_cursor(&ctx, ui.layer_id());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius::PILL), bg);
    paint_badge_text(ui, rect, g, fg);
    let mut d = motion::Deform::new(rect.center());
    d.scale = Vec2::new(1.0 + 0.05 * j, 1.0 - 0.05 * j) * (1.0 + 0.04 * j.abs());
    motion::deform_shapes(&ctx, ui.layer_id(), start, d);
}

fn paint_badge_text(ui: &Ui, rect: Rect, g: std::sync::Arc<egui::Galley>, fg: Color32) {
    ui.painter().galley(
        Pos2::new(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        fg,
    );
}

// ============================================================================================
// Feedback
// ============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Warning,
}

impl Tone {
    pub fn color(self, pal: &Palette) -> Color32 {
        match self {
            Tone::Warning => pal.orange,
        }
    }
}

/// Tinted attention banner with icon, title, body and an actions row. Animates in.
#[allow(clippy::too_many_arguments)]
pub fn banner(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    tone: Tone,
    icon: Icon,
    title_text: &str,
    body_text: &str,
    actions: impl FnOnce(&mut Ui),
) {
    let c = tone.color(pal);
    appear(ui, id, |ui| {
        Frame::new()
            .fill(if pal.is_dark {
                mix(pal.surface, c, 0.16)
            } else {
                mix(Color32::WHITE, c, 0.09)
            })
            .corner_radius(CornerRadius::same(radius::MD))
            .inner_margin(Margin::symmetric(14, 12))
            .stroke(Stroke::new(1.0_f32, with_alpha(c, 70)))
            .shadow(pal.shadow_sm())
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    soft_well(ui, icon, c, 34.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(strong(title_text, pal));
                        if !body_text.is_empty() {
                            label_wrap(ui, secondary(body_text, pal));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = space::SM;
                        actions(ui);
                    });
                });
            });
    });
    ui.add_space(space::MD);
}

/// Centered empty state with icon, title, message and optional action.
pub fn empty_state(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    title_text: &str,
    body_text: &str,
    action: impl FnOnce(&mut Ui),
) {
    ui.vertical_centered(|ui| {
        ui.add_space(space::XXL);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 26.0, pal.fill);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(rect.center(), Vec2::splat(24.0)),
            icon,
            pal.text_secondary,
        );
        ui.add_space(space::MD);
        ui.label(headline(title_text, pal));
        ui.add_space(2.0);
        ui.scope(|ui| {
            ui.set_max_width(360.0_f32.min(ui.available_width() - 16.0).max(120.0));
            ui.add(egui::Label::new(secondary(body_text, pal)).wrap());
        });
        ui.add_space(space::MD);
        action(ui);
        ui.add_space(space::XL);
    });
}

/// Inline status text that fades in when it changes (e.g. "Settings saved").
pub fn status_line(ui: &mut Ui, pal: &Palette, id: Id, text: &str) {
    if text.is_empty() {
        return;
    }
    // Keying the arrival animation on the text makes every new message fade in.
    appear(ui, id.with(text), |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            icons::show(ui, Icon::Info, 13.0, pal.accent);
            ui.label(
                RichText::new(text)
                    .font(font_regular(type_size::CALLOUT))
                    .color(pal.text_secondary),
            );
        });
    });
}

/// Label/value row for detail lists.
pub fn kv_row(ui: &mut Ui, pal: &Palette, key: &str, value: &str, mono: bool) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(body(key, pal).color(pal.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let t = if mono {
                RichText::new(value).monospace().color(pal.text)
            } else {
                body(value, pal)
            };
            ui.add(egui::Label::new(t).truncate().selectable(true));
        });
    });
}

// ============================================================================================
// Customization controls
// ============================================================================================

/// Horizontal slider with a jelly knob: it grows when grabbed, stretches while dragged and
/// wobbles when released. `value` is clamped to `range`; returns a response whose `changed()`
/// is true while the value moves.
pub fn slider(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let h = 22.0;
    let (rect, mut resp) =
        ui.allocate_exact_size(Vec2::new(width.max(80.0), h), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let knob_r = 9.0;
    let track = Rect::from_min_max(
        Pos2::new(rect.left() + knob_r, rect.center().y - 2.0),
        Pos2::new(rect.right() - knob_r, rect.center().y + 2.0),
    );
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.clicked() || resp.drag_started() {
            let f = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let nv = lo + (hi - lo) * f;
            if (nv - *value).abs() > f32::EPSILON {
                *value = nv;
                resp.mark_changed();
            }
        }
    }
    *value = value.clamp(lo, hi);
    let ctx = ui.ctx().clone();
    let f = if hi > lo {
        (*value - lo) / (hi - lo)
    } else {
        0.0
    };
    let (x, vel) = motion::spring_vel(&ctx, id.with("knob_x"), f, motion::styled(SNAPPY));
    let grab = motion::spring_bool(
        &ctx,
        id.with("grab"),
        resp.dragged() || resp.is_pointer_button_down_on(),
        SNAPPY,
    );
    if resp.drag_stopped() {
        motion::kick(&ctx, id.with("jelly"), 10.0);
    }
    let jelly = motion::wobble(&ctx, id.with("jelly"), motion::JELLY);
    let hover = motion::spring_bool(&ctx, id.with("hover"), resp.hovered(), SNAPPY);
    let painter = ui.painter();
    let cr = CornerRadius::same(radius::PILL);
    painter.rect_filled(track, cr, pal.fill_pressed);
    let cx = track.left() + track.width() * x.clamp(0.0, 1.0);
    let mut filled = track;
    filled.set_right(cx.max(track.left() + 4.0));
    painter.rect_filled(filled, cr, pal.accent);
    let a = motion::amp();
    let stretch = (vel.abs() * 1.2 * a).min(6.0);
    let r = knob_r * (1.0 + 0.12 * grab + 0.06 * hover);
    let knob = Rect::from_center_size(
        Pos2::new(cx, rect.center().y),
        Vec2::new(
            r * 2.0 + stretch + 2.0 * jelly,
            r * 2.0 - stretch * 0.35 - 2.0 * jelly,
        ),
    );
    painter.add(pal.shadow_sm().as_shape(knob, cr));
    painter.rect_filled(knob, cr, Color32::WHITE);
    painter.rect_stroke(
        knob,
        cr,
        Stroke::new(1.0_f32, with_alpha(Color32::BLACK, 18)),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            knob.expand(2.0),
            cr,
            Stroke::new(2.0_f32, with_alpha(pal.accent, 140)),
            StrokeKind::Outside,
        );
    }
    resp
}

/// Row of round color swatches. `selected` is the index of the chosen color (`None` = the
/// leading "automatic" swatch). Returns the new choice when one is clicked.
pub fn swatches(
    ui: &mut Ui,
    pal: &Palette,
    id: Id,
    colors: &[Color32],
    selected: Option<usize>,
    with_auto: bool,
) -> Option<Option<usize>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        let n = colors.len() + usize::from(with_auto);
        for i in 0..n {
            let choice = if with_auto {
                (i > 0).then(|| i - 1)
            } else {
                Some(i)
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            let ctx = ui.ctx().clone();
            let sid = id.with(("swatch", i));
            let on = selected == choice;
            let sel = motion::spring_bool(&ctx, sid.with("sel"), on, motion::styled(BOUNCY_SEL));
            let hover = motion::spring_bool(&ctx, sid.with("hover"), resp.hovered(), SNAPPY);
            let squash = motion::press_squash(&ctx, sid, resp.is_pointer_button_down_on());
            if resp.clicked() {
                motion::kick(&ctx, sid.with("jelly"), 12.0);
                out = Some(choice);
            }
            let jelly = motion::wobble(&ctx, sid.with("jelly"), motion::JELLY);
            let c = rect.center();
            let base_r = 8.5 * (1.0 + 0.08 * hover) * squash.x;
            let painter = ui.painter();
            if sel > 0.01 {
                painter.circle_stroke(
                    c,
                    base_r + 3.5 * sel,
                    Stroke::new(2.0_f32, with_alpha(pal.text, (200.0 * sel.min(1.0)) as u8)),
                );
            }
            let r = Rect::from_center_size(
                c,
                Vec2::new(
                    base_r * 2.0 * (1.0 + 0.05 * jelly),
                    base_r * 2.0 * (1.0 - 0.05 * jelly),
                ),
            );
            match choice {
                Some(ci) => {
                    painter.rect_filled(r, CornerRadius::same(radius::PILL), colors[ci]);
                }
                None => {
                    // "Auto": split swatch showing each widget keeps its own color.
                    painter.rect_filled(r, CornerRadius::same(radius::PILL), pal.fill_pressed);
                    icons::paint(painter, r.shrink(4.0), Icon::Sparkle, pal.text_secondary);
                }
            }
            painter.rect_stroke(
                r,
                CornerRadius::same(radius::PILL),
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 40)),
                StrokeKind::Inside,
            );
            let tip = if choice.is_none() {
                "Automatic"
            } else {
                "Color"
            };
            let _ = resp.on_hover_text(tip);
        }
    });
    out
}

/// Selection ring pop for swatches and chips.
const BOUNCY_SEL: Spring = Spring {
    omega: 20.0,
    zeta: 0.45,
};
