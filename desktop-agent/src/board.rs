//! Widget board configuration (Hub → Widgets), persisted to `app_data_dir()/widgets.bin`.
//!
//! The board is a user-arranged grid of MeshLink widgets in four sizes. Everything about it is
//! customizable: which widgets, their order and size, the surface style, accent colors, corner
//! radius, spacing, edit-mode wiggle strength, fade speed and the Hub-wide motion style.
//!
//! Stored separately from `settings.bin` so the board can evolve without touching the settings
//! migration path. The file is `MAGIC` followed by a postcard body; anything unreadable falls
//! back to [`WidgetBoard::default`].
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state::PopupTab;
use crate::ui::motion::MotionStyle;

const MAGIC: &[u8; 4] = b"MLW1";
/// Hard cap so a corrupt or hand-edited file cannot make the board unbounded.
pub const MAX_WIDGETS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetKind {
    Mesh,
    Devices,
    Clipboard,
    Calls,
    Messages,
    Notifications,
    Hotspot,
    Files,
    Actions,
    Activity,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 10] = [
        WidgetKind::Mesh,
        WidgetKind::Devices,
        WidgetKind::Clipboard,
        WidgetKind::Calls,
        WidgetKind::Messages,
        WidgetKind::Notifications,
        WidgetKind::Hotspot,
        WidgetKind::Files,
        WidgetKind::Actions,
        WidgetKind::Activity,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WidgetKind::Mesh => "Mesh Status",
            WidgetKind::Devices => "Battery",
            WidgetKind::Clipboard => "Clipboard",
            WidgetKind::Calls => "Calls",
            WidgetKind::Messages => "Messages",
            WidgetKind::Notifications => "Notifications",
            WidgetKind::Hotspot => "Hotspot",
            WidgetKind::Files => "Transfers",
            WidgetKind::Actions => "Quick Actions",
            WidgetKind::Activity => "Activity",
        }
    }

    /// Hub page a click on the widget opens.
    pub fn tab(self) -> PopupTab {
        match self {
            WidgetKind::Mesh => PopupTab::Network,
            WidgetKind::Devices => PopupTab::Devices,
            WidgetKind::Clipboard => PopupTab::Clipboard,
            WidgetKind::Calls => PopupTab::CallsMessages,
            WidgetKind::Messages => PopupTab::Messages,
            WidgetKind::Notifications => PopupTab::Notifications,
            WidgetKind::Hotspot => PopupTab::Hotspot,
            WidgetKind::Files => PopupTab::FileTransfers,
            WidgetKind::Actions => PopupTab::Overview,
            WidgetKind::Activity => PopupTab::Activity,
        }
    }

    /// Color a widget uses when neither it nor the board picks one.
    pub fn default_hue(self) -> Hue {
        match self {
            WidgetKind::Mesh => Hue::Blue,
            WidgetKind::Devices => Hue::Green,
            WidgetKind::Clipboard => Hue::Orange,
            WidgetKind::Calls => Hue::Green,
            WidgetKind::Messages => Hue::Teal,
            WidgetKind::Notifications => Hue::Red,
            WidgetKind::Hotspot => Hue::Indigo,
            WidgetKind::Files => Hue::Purple,
            WidgetKind::Actions => Hue::Pink,
            WidgetKind::Activity => Hue::Purple,
        }
    }
}

/// Grid footprint, iOS/Android style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetSize {
    /// 1 × 1
    Small,
    /// 2 × 1
    Medium,
    /// 2 × 2
    Large,
    /// 4 × 2
    ExtraLarge,
}

impl WidgetSize {
    pub const ALL: [WidgetSize; 4] = [
        WidgetSize::Small,
        WidgetSize::Medium,
        WidgetSize::Large,
        WidgetSize::ExtraLarge,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WidgetSize::Small => "Small",
            WidgetSize::Medium => "Medium",
            WidgetSize::Large => "Large",
            WidgetSize::ExtraLarge => "Extra Large",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            WidgetSize::Small => "S",
            WidgetSize::Medium => "M",
            WidgetSize::Large => "L",
            WidgetSize::ExtraLarge => "XL",
        }
    }

    /// 0 (small) … 3 (extra large): how much detail the widget shows.
    pub fn level(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        match self {
            WidgetSize::Small => WidgetSize::Medium,
            WidgetSize::Medium => WidgetSize::Large,
            WidgetSize::Large => WidgetSize::ExtraLarge,
            WidgetSize::ExtraLarge => WidgetSize::Small,
        }
    }

    /// `(columns, rows)` on a grid `cols` wide.
    pub fn span(self, cols: usize) -> (usize, usize) {
        let (c, r) = match self {
            WidgetSize::Small => (1, 1),
            WidgetSize::Medium => (2, 1),
            WidgetSize::Large => (2, 2),
            WidgetSize::ExtraLarge => (4, 2),
        };
        (c.min(cols.max(1)), r)
    }
}

/// Widget surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WidgetStyle {
    /// Frosted translucent surface with a lit top edge and sheen.
    #[default]
    Glass,
    /// Opaque card.
    Solid,
    /// Card washed with the accent color.
    Tinted,
    /// Full accent gradient with white content.
    Gradient,
}

impl WidgetStyle {
    pub const ALL: [WidgetStyle; 4] = [
        WidgetStyle::Glass,
        WidgetStyle::Solid,
        WidgetStyle::Tinted,
        WidgetStyle::Gradient,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WidgetStyle::Glass => "Glass",
            WidgetStyle::Solid => "Solid",
            WidgetStyle::Tinted => "Tinted",
            WidgetStyle::Gradient => "Gradient",
        }
    }
}

/// Accent hues (resolved against the light/dark palette at draw time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hue {
    Blue,
    Indigo,
    Purple,
    Pink,
    Red,
    Orange,
    Green,
    Teal,
}

impl Hue {
    pub const ALL: [Hue; 8] = [
        Hue::Blue,
        Hue::Indigo,
        Hue::Purple,
        Hue::Pink,
        Hue::Red,
        Hue::Orange,
        Hue::Green,
        Hue::Teal,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|h| *h == self).unwrap_or(0)
    }
}

/// Edit-mode wiggle strength.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Jiggle {
    Off,
    Subtle,
    #[default]
    Normal,
    Wild,
}

impl Jiggle {
    pub const ALL: [Jiggle; 4] = [Jiggle::Off, Jiggle::Subtle, Jiggle::Normal, Jiggle::Wild];

    pub fn label(self) -> &'static str {
        match self {
            Jiggle::Off => "Off",
            Jiggle::Subtle => "Subtle",
            Jiggle::Normal => "Normal",
            Jiggle::Wild => "Wild",
        }
    }

    /// Wiggle amplitude multiplier.
    pub fn factor(self) -> f32 {
        match self {
            Jiggle::Off => 0.0,
            Jiggle::Subtle => 0.5,
            Jiggle::Normal => 1.0,
            Jiggle::Wild => 2.2,
        }
    }
}

/// How quickly widgets fade in and out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FadeSpeed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl FadeSpeed {
    pub const ALL: [FadeSpeed; 3] = [FadeSpeed::Slow, FadeSpeed::Normal, FadeSpeed::Fast];

    pub fn label(self) -> &'static str {
        match self {
            FadeSpeed::Slow => "Slow",
            FadeSpeed::Normal => "Normal",
            FadeSpeed::Fast => "Fast",
        }
    }

    /// Multiplier on the fade spring's speed.
    pub fn factor(self) -> f32 {
        match self {
            FadeSpeed::Slow => 0.45,
            FadeSpeed::Normal => 1.0,
            FadeSpeed::Fast => 1.9,
        }
    }
}

/// One widget on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetInstance {
    /// Stable id (animation state is keyed by it).
    pub id: u32,
    pub kind: WidgetKind,
    pub size: WidgetSize,
    /// `None` = follow the board accent (or the kind's own color).
    pub accent: Option<Hue>,
    /// `None` = follow the board style.
    pub style: Option<WidgetStyle>,
}

/// The whole board plus Hub-wide motion preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetBoard {
    pub widgets: Vec<WidgetInstance>,
    pub style: WidgetStyle,
    /// `None` = every widget uses its kind's color.
    pub accent: Option<Hue>,
    /// Corner radius in points (8–30).
    pub corner: f32,
    /// Gap between widgets in points (6–24).
    pub gap: f32,
    pub jiggle: Jiggle,
    pub fade: FadeSpeed,
    pub show_titles: bool,
    /// Hub-wide animation style (Settings → Animations).
    pub motion: MotionStyle,
    pub next_id: u32,
}

pub const CORNER_RANGE: std::ops::RangeInclusive<f32> = 8.0..=30.0;
pub const GAP_RANGE: std::ops::RangeInclusive<f32> = 6.0..=24.0;

impl Default for WidgetBoard {
    fn default() -> Self {
        use WidgetKind as K;
        use WidgetSize as S;
        let layout = [
            (K::Mesh, S::Medium),
            (K::Clipboard, S::Small),
            (K::Hotspot, S::Small),
            (K::Devices, S::Large),
            (K::Calls, S::Large),
            (K::Actions, S::Medium),
            (K::Messages, S::Medium),
            (K::Notifications, S::ExtraLarge),
            (K::Files, S::Medium),
            (K::Activity, S::Medium),
        ];
        let widgets = layout
            .iter()
            .enumerate()
            .map(|(i, &(kind, size))| WidgetInstance {
                id: i as u32 + 1,
                kind,
                size,
                accent: None,
                style: None,
            })
            .collect::<Vec<_>>();
        Self {
            next_id: widgets.len() as u32 + 1,
            widgets,
            style: WidgetStyle::Glass,
            accent: None,
            corner: 20.0,
            gap: 12.0,
            jiggle: Jiggle::Normal,
            fade: FadeSpeed::Normal,
            show_titles: true,
            motion: MotionStyle::Lively,
        }
    }
}

impl WidgetBoard {
    pub fn default_path() -> Option<PathBuf> {
        crate::autostart::app_data_dir().map(|d| d.join("widgets.bin"))
    }

    pub fn load() -> Self {
        Self::default_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::default_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
        self.save_to(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self::default();
        };
        let Some(body) = bytes.strip_prefix(MAGIC.as_slice()) else {
            return Self::default();
        };
        postcard::from_bytes::<Self>(body)
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create widgets dir: {e}"))?;
        }
        let mut encoded = MAGIC.to_vec();
        encoded.extend(postcard::to_allocvec(self).map_err(|e| format!("serialize widgets: {e}"))?);
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &encoded).map_err(|e| format!("write widgets tmp: {e}"))?;
        if let Err(err) = fs::rename(&tmp, path) {
            if path.exists() {
                let _ = fs::remove_file(path);
                fs::rename(&tmp, path).map_err(|e| format!("rename widgets: {e}"))?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(format!("rename widgets: {err}"));
            }
        }
        Ok(())
    }

    /// Clamp values a hand-edited or older file might have out of range.
    fn sanitized(mut self) -> Self {
        self.widgets.truncate(MAX_WIDGETS);
        self.corner = self
            .corner
            .clamp(*CORNER_RANGE.start(), *CORNER_RANGE.end());
        self.gap = self.gap.clamp(*GAP_RANGE.start(), *GAP_RANGE.end());
        if !self.corner.is_finite() {
            self.corner = 20.0;
        }
        if !self.gap.is_finite() {
            self.gap = 12.0;
        }
        let max_id = self.widgets.iter().map(|w| w.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id.saturating_add(1));
        self
    }

    /// Add a widget of `kind` at the end. Returns its id, or `None` when the board is full.
    pub fn add(&mut self, kind: WidgetKind) -> Option<u32> {
        if self.widgets.len() >= MAX_WIDGETS {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let size = match kind {
            WidgetKind::Clipboard | WidgetKind::Hotspot => WidgetSize::Small,
            _ => WidgetSize::Medium,
        };
        self.widgets.push(WidgetInstance {
            id,
            kind,
            size,
            accent: None,
            style: None,
        });
        Some(id)
    }

    pub fn remove(&mut self, id: u32) {
        self.widgets.retain(|w| w.id != id);
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut WidgetInstance> {
        self.widgets.iter_mut().find(|w| w.id == id)
    }

    /// Move widget `id` so it sits at `index` in reading order.
    pub fn move_to(&mut self, id: u32, index: usize) {
        let Some(from) = self.widgets.iter().position(|w| w.id == id) else {
            return;
        };
        let item = self.widgets.remove(from);
        let to = index.min(self.widgets.len());
        self.widgets.insert(to, item);
    }

    /// Style for one widget after board defaults are applied.
    pub fn style_of(&self, w: &WidgetInstance) -> WidgetStyle {
        w.style.unwrap_or(self.style)
    }

    /// Hue for one widget after board defaults are applied.
    pub fn hue_of(&self, w: &WidgetInstance) -> Hue {
        w.accent
            .or(self.accent)
            .unwrap_or_else(|| w.kind.default_hue())
    }
}

/// First-fit packing of `spans` (`(cols, rows)` each, in order) onto a grid `cols` wide.
/// Returns each item's `(col, row)` and the number of rows used. Later small items fill holes
/// left by earlier big ones, like a phone home screen.
pub fn pack(spans: &[(usize, usize)], cols: usize) -> (Vec<(usize, usize)>, usize) {
    let cols = cols.max(1);
    let mut grid: Vec<Vec<bool>> = Vec::new();
    let mut out = Vec::with_capacity(spans.len());
    let mut rows_used = 0;
    for &(sc, sr) in spans {
        let sc = sc.clamp(1, cols);
        let sr = sr.max(1);
        let mut row = 0;
        let placed = loop {
            while grid.len() < row + sr {
                grid.push(vec![false; cols]);
            }
            let fit = (0..=cols - sc)
                .find(|&c| (row..row + sr).all(|r| (c..c + sc).all(|cc| !grid[r][cc])));
            if let Some(c) = fit {
                break (c, row);
            }
            row += 1;
        };
        for row in grid.iter_mut().skip(placed.1).take(sr) {
            for cell in row.iter_mut().skip(placed.0).take(sc) {
                *cell = true;
            }
        }
        rows_used = rows_used.max(placed.1 + sr);
        out.push(placed);
    }
    (out, rows_used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_test_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "meshlink_widgets_{tag}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn roundtrip_and_corrupt_fallback() {
        let dir = unique_test_dir("rt");
        let path = dir.join("widgets.bin");
        let mut b = WidgetBoard {
            style: WidgetStyle::Gradient,
            accent: Some(Hue::Pink),
            jiggle: Jiggle::Wild,
            motion: MotionStyle::Bouncy,
            ..WidgetBoard::default()
        };
        let id = b.add(WidgetKind::Activity).expect("room");
        b.move_to(id, 0);
        b.save_to(&path).expect("save");
        assert_eq!(WidgetBoard::load_from(&path), b);
        fs::write(&path, b"garbage").expect("write");
        assert_eq!(WidgetBoard::load_from(&path), WidgetBoard::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn packing_fills_holes_in_reading_order() {
        // L(2×2) then S, S, S, S on 4 columns: smalls fill the 2×2 hole on the right.
        let spans = [(2, 2), (1, 1), (1, 1), (1, 1), (1, 1)];
        let (pos, rows) = pack(&spans, 4);
        assert_eq!(pos, vec![(0, 0), (2, 0), (3, 0), (2, 1), (3, 1)]);
        assert_eq!(rows, 2);
        // Spans wider than the grid are clamped.
        let (pos, rows) = pack(&[(4, 2)], 2);
        assert_eq!((pos, rows), (vec![(0, 0)], 2));
    }

    #[test]
    fn sanitize_clamps_ranges_and_ids() {
        let b = WidgetBoard {
            corner: 999.0,
            gap: -5.0,
            next_id: 0,
            ..WidgetBoard::default()
        };
        let s = b.sanitized();
        assert_eq!(s.corner, 30.0);
        assert_eq!(s.gap, 6.0);
        assert!(s.next_id > s.widgets.iter().map(|w| w.id).max().unwrap_or(0));
    }
}
