//! MeshLink "Glass" design tokens for the desktop Hub (see `docs/design-system.md`).
//!
//! Every color, radius, spacing step and type size used by the Hub comes from here.
#![forbid(unsafe_code)]

use egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Vec2, Visuals,
};

use crate::settings::ThemeMode;

/// Spacing scale (4-pt grid).
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
}

/// Corner radii.
pub mod radius {
    pub const XS: u8 = 6;
    pub const SM: u8 = 8;
    pub const MD: u8 = 12;
    pub const LG: u8 = 18;
    pub const PILL: u8 = 255;
}

/// Type scale (points).
pub mod type_size {
    pub const DISPLAY: f32 = 26.0;
    pub const TITLE: f32 = 20.0;
    pub const HEADLINE: f32 = 15.0;
    pub const BODY: f32 = 13.0;
    pub const CALLOUT: f32 = 12.0;
    pub const CAPTION: f32 = 11.0;
}

/// Font family names registered by [`crate::ui::fonts::install`].
pub const FAMILY_MEDIUM: &str = "meshlink-medium";
pub const FAMILY_SEMIBOLD: &str = "meshlink-semibold";

pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_MEDIUM.into()))
}
pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
}

/// Semantic palette for one appearance.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    /// True when the window is transparent and blurred behind (macOS / Windows 11 glass sidebar).
    pub glass: bool,

    pub canvas: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface_raised: Color32,
    pub fill: Color32,
    pub fill_hover: Color32,
    pub fill_pressed: Color32,
    pub field: Color32,
    pub separator: Color32,
    pub stroke: Color32,
    pub selection: Color32,

    pub text: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_on_accent: Color32,

    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,

    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub red_soft: Color32,
    pub purple: Color32,
    pub teal: Color32,
    pub indigo: Color32,
    pub pink: Color32,
    pub gray: Color32,

    pub shadow: Color32,
}

/// Straight-alpha color, premultiplied in gamma space.
///
/// egui 0.31's `Color32::from_rgba_unmultiplied` premultiplies in *linear* space while the
/// renderer blends in gamma space, which makes low-alpha overlays render several times too
/// bright (a 7 % white fill shows as ~29 %). Every translucent token goes through here instead.
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let m = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), a)
}

impl Palette {
    pub fn resolve(mode: ThemeMode) -> Self {
        let dark = match mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => crate::platform::system_prefers_dark(),
        };
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            glass: false,
            canvas: Color32::from_rgb(22, 22, 24),
            sidebar: Color32::from_rgb(30, 30, 33),
            surface: Color32::from_rgb(35, 35, 37),
            surface_raised: Color32::from_rgb(44, 44, 46),
            fill: rgba(255, 255, 255, 18),
            fill_hover: rgba(255, 255, 255, 28),
            fill_pressed: rgba(255, 255, 255, 40),
            field: rgba(255, 255, 255, 22),
            separator: rgba(255, 255, 255, 20),
            stroke: rgba(255, 255, 255, 24),
            selection: rgba(10, 132, 255, 70),
            text: Color32::from_rgb(245, 245, 247),
            text_secondary: Color32::from_rgb(161, 161, 166),
            text_tertiary: Color32::from_rgb(110, 110, 115),
            text_on_accent: Color32::WHITE,
            accent: Color32::from_rgb(10, 132, 255),
            accent_hover: Color32::from_rgb(64, 156, 255),
            accent_pressed: Color32::from_rgb(8, 110, 214),
            accent_soft: rgba(10, 132, 255, 46),
            green: Color32::from_rgb(48, 209, 88),
            orange: Color32::from_rgb(255, 159, 10),
            red: Color32::from_rgb(255, 69, 58),
            red_soft: rgba(255, 69, 58, 40),
            purple: Color32::from_rgb(191, 90, 242),
            teal: Color32::from_rgb(64, 200, 224),
            indigo: Color32::from_rgb(94, 92, 230),
            pink: Color32::from_rgb(255, 55, 95),
            gray: Color32::from_rgb(142, 142, 147),
            shadow: rgba(0, 0, 0, 110),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            glass: false,
            canvas: Color32::from_rgb(245, 245, 247),
            sidebar: Color32::from_rgb(236, 236, 238),
            surface: Color32::WHITE,
            surface_raised: Color32::WHITE,
            fill: rgba(0, 0, 0, 12),
            fill_hover: rgba(0, 0, 0, 20),
            fill_pressed: rgba(0, 0, 0, 30),
            field: rgba(0, 0, 0, 10),
            separator: rgba(0, 0, 0, 20),
            stroke: rgba(0, 0, 0, 24),
            selection: rgba(0, 113, 227, 50),
            text: Color32::from_rgb(29, 29, 31),
            text_secondary: Color32::from_rgb(110, 110, 115),
            text_tertiary: Color32::from_rgb(161, 161, 166),
            text_on_accent: Color32::WHITE,
            accent: Color32::from_rgb(0, 113, 227),
            accent_hover: Color32::from_rgb(0, 125, 245),
            accent_pressed: Color32::from_rgb(0, 94, 190),
            accent_soft: rgba(0, 113, 227, 30),
            green: Color32::from_rgb(40, 167, 69),
            orange: Color32::from_rgb(230, 126, 0),
            red: Color32::from_rgb(255, 59, 48),
            red_soft: rgba(255, 59, 48, 30),
            purple: Color32::from_rgb(175, 82, 222),
            teal: Color32::from_rgb(48, 176, 199),
            indigo: Color32::from_rgb(88, 86, 214),
            pink: Color32::from_rgb(255, 45, 85),
            gray: Color32::from_rgb(142, 142, 147),
            shadow: rgba(0, 0, 0, 34),
        }
    }

    /// Switch the sidebar to a translucent glass material (window must be transparent + blurred).
    pub fn with_glass(mut self, enabled: bool) -> Self {
        self.glass = enabled;
        if enabled {
            self.sidebar = if self.is_dark {
                rgba(36, 36, 40, 168)
            } else {
                rgba(238, 238, 242, 178)
            };
        }
        self
    }

    /// Framebuffer clear color. With glass enabled the window is cleared fully transparent so the
    /// translucent sidebar shows the blurred desktop behind it.
    pub fn clear_rgba(&self) -> [f32; 4] {
        if self.glass {
            return [0.0, 0.0, 0.0, 0.0];
        }
        let c = self.canvas;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    pub fn apply(&self, ctx: &Context) {
        let mut v = if self.is_dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        v.panel_fill = self.canvas;
        v.window_fill = self.surface_raised;
        v.window_stroke = Stroke::new(1.0_f32, self.stroke);
        v.window_corner_radius = CornerRadius::same(radius::LG);
        v.window_shadow = self.shadow_lg();
        v.popup_shadow = self.shadow_md();
        v.menu_corner_radius = CornerRadius::same(radius::SM);
        v.extreme_bg_color = self.field;
        v.faint_bg_color = self.fill;
        v.code_bg_color = self.fill;
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.selection;
        v.selection.stroke = Stroke::new(1.0_f32, self.accent);
        v.widgets.noninteractive.bg_fill = self.surface;
        v.widgets.noninteractive.weak_bg_fill = self.surface;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.separator);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(radius::SM);
        for (w, fill) in [
            (&mut v.widgets.inactive, self.fill),
            (&mut v.widgets.hovered, self.fill_hover),
            (&mut v.widgets.active, self.fill_pressed),
            (&mut v.widgets.open, self.fill_hover),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0_f32, self.text);
            w.corner_radius = CornerRadius::same(radius::SM);
            w.expansion = 0.0;
        }
        v.widgets.hovered.bg_stroke = Stroke::NONE;
        v.interact_cursor = Some(egui::CursorIcon::Default);
        v.striped = false;
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        ctx.set_visuals(v);

        ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(space::SM, space::SM);
            s.spacing.button_padding = Vec2::new(12.0, 5.0);
            s.spacing.interact_size = Vec2::new(28.0, 28.0);
            s.spacing.menu_margin = Margin::same(6);
            s.spacing.window_margin = Margin::same(16);
            s.spacing.text_edit_width = 220.0;
            s.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 6.0,
                floating_width: 2.0,
                floating_allocated_width: 0.0,
                handle_min_length: 24.0,
                bar_inner_margin: 4.0,
                bar_outer_margin: 2.0,
                ..egui::style::ScrollStyle::floating()
            };
            s.text_styles
                .insert(egui::TextStyle::Body, font_regular(type_size::BODY));
            s.text_styles
                .insert(egui::TextStyle::Button, font_medium(type_size::BODY));
            s.text_styles
                .insert(egui::TextStyle::Small, font_regular(type_size::CAPTION));
            s.text_styles
                .insert(egui::TextStyle::Heading, font_semibold(type_size::TITLE));
            s.text_styles.insert(
                egui::TextStyle::Monospace,
                FontId::new(type_size::CALLOUT, FontFamily::Monospace),
            );
            s.animation_time = if crate::ui::motion::reduced() {
                0.0
            } else {
                0.16
            };
            s.interaction.tooltip_delay = 0.45;
            s.interaction.show_tooltips_only_when_still = true;
        });
    }

    // ---- elevation --------------------------------------------------------------------------

    pub fn shadow_sm(&self) -> Shadow {
        Shadow {
            offset: [0, 1],
            blur: 3,
            spread: 0,
            color: with_alpha(self.shadow, if self.is_dark { 60 } else { 14 }),
        }
    }

    pub fn shadow_md(&self) -> Shadow {
        Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: with_alpha(self.shadow, if self.is_dark { 90 } else { 26 }),
        }
    }

    pub fn shadow_lg(&self) -> Shadow {
        Shadow {
            offset: [0, 16],
            blur: 40,
            spread: 0,
            color: with_alpha(self.shadow, if self.is_dark { 130 } else { 46 }),
        }
    }

    /// Hue used for a deterministic avatar (device or app) from a seed string.
    pub fn avatar_hue(&self, seed: &str) -> Color32 {
        let swatches = [
            self.accent,
            self.indigo,
            self.purple,
            self.pink,
            self.orange,
            self.green,
            self.teal,
            self.red,
        ];
        let mut hash = 2_166_136_261_u32;
        for b in seed.bytes() {
            hash ^= u32::from(b);
            hash = hash.wrapping_mul(16_777_619);
        }
        swatches[(hash as usize) % swatches.len()]
    }
}

/// Replace a color's alpha while keeping its hue.
pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    // Un-premultiply first so already-translucent tokens keep their hue.
    let ca = c.a();
    if ca == 0 {
        return Color32::TRANSPARENT;
    }
    let un = |x: u8| ((u16::from(x) * 255 + u16::from(ca) / 2) / u16::from(ca)).min(255) as u8;
    rgba(un(c.r()), un(c.g()), un(c.b()), a)
}

/// Linear blend between two colors (`t` in 0..=1) in gamma space.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}
