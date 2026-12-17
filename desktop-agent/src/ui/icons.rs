//! In-house vector stroke icon set (20-pt grid, 1.6-pt round strokes).
//!
//! Drawn with the egui painter so icons stay crisp at every DPI with zero image or font assets.
#![forbid(unsafe_code)]

use egui::epaint::{CubicBezierShape, PathShape, PathStroke};
use egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Devices,
    Network,
    Activity,
    Bell,
    Phone,
    Contacts,
    Screen,
    Files,
    Clipboard,
    Hotspot,
    Settings,
    Search,
    Plus,
    Close,
    Check,
    ChevronRight,
    ChevronDown,
    Speaker,
    Send,
    Copy,
    Trash,
    Pause,
    Play,
    Laptop,
    PhoneDevice,
    Tablet,
    ArrowDown,
    ArrowUp,
    Qr,
    Mic,
    MicOff,
    CallEnd,
    Backspace,
    Refresh,
    Eye,
    Shield,
    Message,
    Info,
    Warning,
    Power,
    Appearance,
    Bluetooth,
    Clock,
    Image,
    Text,
    Ellipsis,
    Link,
    Folder,
    /// 2×2 tiles: the Widgets page.
    Widgets,
    /// Four-point sparkle: automatic / magic choices.
    Sparkle,
    /// Diagonal arrows: change a widget's size.
    Resize,
    /// Minus: remove.
    Minus,
    /// Paint palette: customization.
    Palette,
}

/// Paint `icon` inside `rect` (square works best) with `color`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 20.0;
    let o = rect.center() - Vec2::splat(10.0 * s);
    let p = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let w = (1.6 * s).max(1.1);
    let stroke = Stroke::new(w, color);
    let line = |pts: &[(f32, f32)]| {
        painter.add(PathShape::line(
            pts.iter().map(|&(x, y)| p(x, y)).collect(),
            PathStroke::new(w, color),
        ));
    };
    let poly = |pts: &[(f32, f32)]| {
        painter.add(PathShape::closed_line(
            pts.iter().map(|&(x, y)| p(x, y)).collect(),
            PathStroke::new(w, color),
        ));
    };
    let fill_poly = |pts: &[(f32, f32)]| {
        painter.add(PathShape::convex_polygon(
            pts.iter().map(|&(x, y)| p(x, y)).collect(),
            color,
            Stroke::NONE,
        ));
    };
    let circle = |x: f32, y: f32, r: f32| painter.circle_stroke(p(x, y), r * s, stroke);
    let dot = |x: f32, y: f32, r: f32| painter.circle_filled(p(x, y), r * s, color);
    let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(
            Rect::from_min_max(p(x0, y0), p(x1, y1)),
            CornerRadius::same((r * s).round().clamp(0.0, 255.0) as u8),
            stroke,
            StrokeKind::Middle,
        );
    };
    // Arc from a0 to a1 (degrees, 0 = +x, clockwise because y grows downward).
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32| {
        let n = (((a1 - a0).abs() / 12.0).ceil() as usize).max(3);
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                p(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        painter.add(PathShape::line(pts, PathStroke::new(w, color)));
    };

    match icon {
        Icon::Home => {
            line(&[(2.8, 9.6), (10.0, 3.4), (17.2, 9.6)]);
            line(&[(5.0, 8.0), (5.0, 16.6), (15.0, 16.6), (15.0, 8.0)]);
            line(&[(8.4, 16.6), (8.4, 12.0), (11.6, 12.0), (11.6, 16.6)]);
        }
        Icon::Devices => {
            rrect(2.2, 4.0, 13.6, 12.0, 1.6);
            line(&[(1.0, 14.8), (11.6, 14.8)]);
            rrect(14.0, 7.2, 19.0, 16.8, 1.6);
        }
        Icon::Network => {
            arc(10.0, 15.6, 11.0, 222.0, 318.0);
            arc(10.0, 15.6, 7.4, 222.0, 318.0);
            arc(10.0, 15.6, 3.8, 222.0, 318.0);
            dot(10.0, 15.6, 1.2);
        }
        Icon::Activity => line(&[
            (1.8, 10.4),
            (5.6, 10.4),
            (7.8, 4.6),
            (12.2, 15.6),
            (14.4, 10.4),
            (18.2, 10.4),
        ]),
        Icon::Bell => {
            arc(10.0, 9.0, 5.0, 180.0, 360.0);
            line(&[
                (5.0, 9.0),
                (5.0, 13.4),
                (3.6, 14.8),
                (16.4, 14.8),
                (15.0, 13.4),
                (15.0, 9.0),
            ]);
            arc(10.0, 15.6, 2.0, 20.0, 160.0);
        }
        Icon::Phone => poly(&[
            (5.6, 2.8),
            (8.0, 2.8),
            (9.3, 6.5),
            (7.6, 8.2),
            (11.8, 12.4),
            (13.5, 10.7),
            (17.2, 12.0),
            (17.2, 14.4),
            (15.4, 16.6),
            (13.2, 16.8),
            (8.6, 14.4),
            (5.6, 11.4),
            (3.2, 6.8),
            (3.4, 4.6),
        ]),
        Icon::Contacts => {
            circle(10.0, 6.8, 3.2);
            arc(10.0, 18.2, 6.6, 200.0, 340.0);
        }
        Icon::Screen => {
            rrect(2.2, 3.2, 17.8, 13.4, 1.8);
            line(&[(10.0, 13.4), (10.0, 16.6)]);
            line(&[(6.4, 16.8), (13.6, 16.8)]);
        }
        Icon::Files | Icon::Folder => poly(&[
            (2.4, 5.0),
            (7.8, 5.0),
            (9.4, 6.8),
            (17.6, 6.8),
            (17.6, 15.8),
            (2.4, 15.8),
        ]),
        Icon::Clipboard => {
            rrect(4.4, 4.0, 15.6, 17.6, 2.0);
            rrect(7.4, 2.4, 12.6, 5.6, 1.2);
            line(&[(7.4, 10.0), (12.6, 10.0)]);
            line(&[(7.4, 13.2), (11.0, 13.2)]);
        }
        Icon::Hotspot => {
            dot(10.0, 10.0, 1.6);
            arc(10.0, 10.0, 4.2, 135.0, 225.0);
            arc(10.0, 10.0, 4.2, -45.0, 45.0);
            arc(10.0, 10.0, 7.6, 135.0, 225.0);
            arc(10.0, 10.0, 7.6, -45.0, 45.0);
        }
        Icon::Settings => {
            circle(10.0, 10.0, 2.6);
            circle(10.0, 10.0, 5.6);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (c, sn) = (a.cos(), a.sin());
                painter.line_segment(
                    [
                        p(10.0 + 5.6 * c, 10.0 + 5.6 * sn),
                        p(10.0 + 7.9 * c, 10.0 + 7.9 * sn),
                    ],
                    Stroke::new(w * 1.5, color),
                );
            }
        }
        Icon::Search => {
            circle(8.6, 8.6, 5.2);
            line(&[(12.4, 12.4), (16.8, 16.8)]);
        }
        Icon::Plus => {
            line(&[(10.0, 4.0), (10.0, 16.0)]);
            line(&[(4.0, 10.0), (16.0, 10.0)]);
        }
        Icon::Close => {
            line(&[(5.0, 5.0), (15.0, 15.0)]);
            line(&[(15.0, 5.0), (5.0, 15.0)]);
        }
        Icon::Check => line(&[(4.2, 10.4), (8.2, 14.4), (15.8, 5.8)]),
        Icon::ChevronRight => line(&[(7.6, 4.6), (13.0, 10.0), (7.6, 15.4)]),
        Icon::ChevronDown => line(&[(4.6, 7.6), (10.0, 13.0), (15.4, 7.6)]),
        Icon::Speaker => {
            poly(&[
                (2.8, 7.8),
                (5.8, 7.8),
                (9.6, 4.4),
                (9.6, 15.6),
                (5.8, 12.2),
                (2.8, 12.2),
            ]);
            arc(10.0, 10.0, 3.4, -42.0, 42.0);
            arc(10.0, 10.0, 6.6, -45.0, 45.0);
        }
        Icon::Send => {
            poly(&[(2.6, 9.6), (17.4, 3.0), (11.8, 17.4), (9.4, 11.0)]);
            line(&[(9.4, 11.0), (17.4, 3.0)]);
        }
        Icon::Copy => {
            rrect(7.0, 7.0, 17.0, 17.0, 2.2);
            line(&[(4.0, 13.0), (4.0, 5.4), (5.4, 4.0), (13.0, 4.0)]);
        }
        Icon::Trash => {
            line(&[(3.4, 5.4), (16.6, 5.4)]);
            line(&[(7.8, 5.4), (7.8, 3.2), (12.2, 3.2), (12.2, 5.4)]);
            line(&[(5.0, 5.4), (6.0, 17.0), (14.0, 17.0), (15.0, 5.4)]);
        }
        Icon::Pause => {
            line(&[(7.0, 4.6), (7.0, 15.4)]);
            line(&[(13.0, 4.6), (13.0, 15.4)]);
        }
        Icon::Play => poly(&[(6.4, 4.2), (15.6, 10.0), (6.4, 15.8)]),
        Icon::Laptop => {
            rrect(3.2, 4.2, 16.8, 12.8, 1.6);
            line(&[(1.4, 15.6), (18.6, 15.6)]);
        }
        Icon::PhoneDevice => {
            rrect(5.8, 2.2, 14.2, 17.8, 2.4);
            line(&[(8.8, 15.0), (11.2, 15.0)]);
        }
        Icon::Tablet => {
            rrect(3.2, 2.6, 16.8, 17.4, 2.4);
            dot(10.0, 15.0, 0.9);
        }
        Icon::ArrowDown => {
            line(&[(10.0, 3.4), (10.0, 16.2)]);
            line(&[(5.0, 11.2), (10.0, 16.2), (15.0, 11.2)]);
        }
        Icon::ArrowUp => {
            line(&[(10.0, 16.6), (10.0, 3.8)]);
            line(&[(5.0, 8.8), (10.0, 3.8), (15.0, 8.8)]);
        }
        Icon::Qr => {
            rrect(3.0, 3.0, 8.4, 8.4, 1.2);
            rrect(11.6, 3.0, 17.0, 8.4, 1.2);
            rrect(3.0, 11.6, 8.4, 17.0, 1.2);
            dot(12.4, 12.4, 1.0);
            dot(16.0, 12.4, 1.0);
            dot(12.4, 16.0, 1.0);
            dot(16.0, 16.0, 1.0);
            dot(14.2, 14.2, 1.0);
        }
        Icon::Mic | Icon::MicOff => {
            rrect(7.4, 2.4, 12.6, 12.0, 2.6);
            arc(10.0, 9.0, 5.4, 0.0, 180.0);
            line(&[(10.0, 14.4), (10.0, 17.4)]);
            if icon == Icon::MicOff {
                line(&[(3.4, 3.4), (16.6, 16.6)]);
            }
        }
        Icon::CallEnd => poly(&[
            (2.4, 12.8),
            (2.4, 10.6),
            (5.0, 8.6),
            (10.0, 7.6),
            (15.0, 8.6),
            (17.6, 10.6),
            (17.6, 12.8),
            (14.6, 13.2),
            (13.6, 10.8),
            (6.4, 10.8),
            (5.4, 13.2),
        ]),
        Icon::Backspace => {
            poly(&[
                (7.2, 4.4),
                (17.6, 4.4),
                (17.6, 15.6),
                (7.2, 15.6),
                (2.2, 10.0),
            ]);
            line(&[(10.4, 7.6), (14.6, 12.4)]);
            line(&[(14.6, 7.6), (10.4, 12.4)]);
        }
        Icon::Refresh => {
            arc(10.0, 10.0, 6.2, -60.0, 250.0);
            line(&[(13.0, 2.8), (13.4, 5.2), (11.0, 5.8)]);
        }
        Icon::Eye => {
            painter.add(CubicBezierShape::from_points_stroke(
                [p(2.0, 10.0), p(5.5, 4.0), p(14.5, 4.0), p(18.0, 10.0)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            painter.add(CubicBezierShape::from_points_stroke(
                [p(2.0, 10.0), p(5.5, 16.0), p(14.5, 16.0), p(18.0, 10.0)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            circle(10.0, 10.0, 2.6);
        }
        Icon::Shield => {
            poly(&[
                (10.0, 2.4),
                (16.2, 4.8),
                (16.0, 10.4),
                (10.0, 17.6),
                (4.0, 10.4),
                (3.8, 4.8),
            ]);
            line(&[(7.0, 10.0), (9.2, 12.2), (13.2, 7.8)]);
        }
        Icon::Message => {
            rrect(2.4, 3.2, 17.6, 13.4, 3.2);
            line(&[(6.4, 13.4), (5.4, 17.0), (10.4, 13.4)]);
        }
        Icon::Info => {
            circle(10.0, 10.0, 7.6);
            line(&[(10.0, 9.0), (10.0, 14.2)]);
            dot(10.0, 6.2, 1.1);
        }
        Icon::Warning => {
            poly(&[(10.0, 2.8), (18.0, 16.8), (2.0, 16.8)]);
            line(&[(10.0, 7.8), (10.0, 11.8)]);
            dot(10.0, 14.4, 1.0);
        }
        Icon::Power => {
            arc(10.0, 10.6, 6.4, -55.0, 235.0);
            line(&[(10.0, 2.6), (10.0, 9.6)]);
        }
        Icon::Appearance => {
            circle(10.0, 10.0, 7.2);
            let pts: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = (90.0 + 180.0 * i as f32 / 12.0).to_radians();
                    (10.0 + 7.2 * a.cos(), 10.0 + 7.2 * a.sin())
                })
                .collect();
            fill_poly(&pts);
        }
        Icon::Bluetooth => line(&[
            (5.8, 6.4),
            (14.2, 13.6),
            (10.0, 17.4),
            (10.0, 2.6),
            (14.2, 6.4),
            (5.8, 13.6),
        ]),
        Icon::Clock => {
            circle(10.0, 10.0, 7.6);
            line(&[(10.0, 5.6), (10.0, 10.0), (13.2, 12.0)]);
        }
        Icon::Image => {
            rrect(2.4, 3.6, 17.6, 16.4, 2.4);
            line(&[
                (2.8, 14.2),
                (7.4, 9.4),
                (11.0, 13.0),
                (13.2, 10.8),
                (17.2, 14.6),
            ]);
            circle(13.4, 7.4, 1.4);
        }
        Icon::Text => {
            line(&[(4.0, 5.0), (16.0, 5.0)]);
            line(&[(4.0, 8.6), (16.0, 8.6)]);
            line(&[(4.0, 12.2), (16.0, 12.2)]);
            line(&[(4.0, 15.8), (11.0, 15.8)]);
        }
        Icon::Ellipsis => {
            dot(4.6, 10.0, 1.5);
            dot(10.0, 10.0, 1.5);
            dot(15.4, 10.0, 1.5);
        }
        Icon::Link => {
            rrect(2.0, 7.0, 11.0, 13.0, 3.0);
            rrect(9.0, 7.0, 18.0, 13.0, 3.0);
        }
        Icon::Widgets => {
            rrect(2.6, 2.6, 8.8, 8.8, 2.0);
            rrect(11.2, 2.6, 17.4, 8.8, 2.0);
            rrect(2.6, 11.2, 17.4, 17.4, 2.0);
        }
        Icon::Sparkle => {
            // Two crossing convex diamonds make the (concave) star.
            fill_poly(&[(10.0, 1.8), (12.2, 10.0), (10.0, 18.2), (7.8, 10.0)]);
            fill_poly(&[(1.8, 10.0), (10.0, 7.8), (18.2, 10.0), (10.0, 12.2)]);
        }
        Icon::Resize => {
            line(&[(4.0, 16.0), (16.0, 4.0)]);
            line(&[(10.4, 4.0), (16.0, 4.0), (16.0, 9.6)]);
            line(&[(4.0, 10.4), (4.0, 16.0), (9.6, 16.0)]);
        }
        Icon::Minus => line(&[(4.6, 10.0), (15.4, 10.0)]),
        Icon::Palette => {
            arc(10.0, 10.0, 7.6, 40.0, 330.0);
            line(&[(16.4, 5.2), (13.2, 9.0), (15.4, 11.6), (17.4, 10.4)]);
            dot(6.4, 8.0, 1.3);
            dot(9.4, 5.4, 1.3);
            dot(6.6, 12.4, 1.3);
            dot(10.4, 14.4, 1.3);
        }
    }
}

/// Allocate a square icon of `size` points and paint it.
pub fn show(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), rect, icon, color);
    }
    resp
}
