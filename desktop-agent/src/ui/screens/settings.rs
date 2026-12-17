//! Settings — System Settings–style categories, grouped rows and search.
#![forbid(unsafe_code)]

use egui::{Align, Color32, CornerRadius, Id, Layout, Pos2, Rect, Sense, Vec2};

use crate::settings::ThemeMode;
use crate::state::AppState;
use crate::ui::icons::{self, Icon};
use crate::ui::motion;
use crate::ui::theme::{font_medium, font_regular, radius, space, type_size, with_alpha, Palette};
use crate::ui::widgets as w;
use crate::ui::UiAction;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cat {
    General,
    Appearance,
    Clipboard,
    Notifications,
    Privacy,
    About,
}

const CATS: [Cat; 6] = [
    Cat::General,
    Cat::Appearance,
    Cat::Clipboard,
    Cat::Notifications,
    Cat::Privacy,
    Cat::About,
];

impl Cat {
    fn label(self) -> &'static str {
        match self {
            Cat::General => "General",
            Cat::Appearance => "Appearance",
            Cat::Clipboard => "Clipboard",
            Cat::Notifications => "Notifications & Calls",
            Cat::Privacy => "Privacy & Permissions",
            Cat::About => "About",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Cat::General => Icon::Settings,
            Cat::Appearance => Icon::Appearance,
            Cat::Clipboard => Icon::Clipboard,
            Cat::Notifications => Icon::Bell,
            Cat::Privacy => Icon::Shield,
            Cat::About => Icon::Info,
        }
    }
    fn color(self, pal: &Palette) -> Color32 {
        match self {
            Cat::General => pal.gray,
            Cat::Appearance => pal.indigo,
            Cat::Clipboard => pal.orange,
            Cat::Notifications => pal.red,
            Cat::Privacy => pal.accent,
            Cat::About => pal.gray,
        }
    }
}

/// Settings search state shared across frames (presentation only).
struct Search<'a> {
    q: &'a str,
}

impl Search<'_> {
    fn hit(&self, words: &[&str]) -> bool {
        self.q.is_empty() || words.iter().any(|w| w.to_lowercase().contains(self.q))
    }
}

pub fn render(ui: &mut egui::Ui, pal: &Palette, state: &AppState, actions: &mut Vec<UiAction>) {
    w::page_header(ui, pal, "Settings", "Changes are saved instantly.", |_| {});
    let ctx = ui.ctx().clone();
    let q_key = Id::new("settings_query");
    let cat_key = Id::new("settings_cat");
    let mut query: String = ctx.data(|d| d.get_temp(q_key)).unwrap_or_default();
    let mut cat_idx: usize = ctx.data(|d| d.get_temp(cat_key)).unwrap_or(0);

    let wide = ui.available_width() >= 700.0;
    let side_w = 200.0;

    let mut render_body = |ui: &mut egui::Ui, query: &str, cat_idx: usize| {
        let s = Search { q: query };
        if !state.settings_status.is_empty() {
            w::status_line(ui, pal, Id::new("settings_status"), &state.settings_status);
            ui.add_space(space::SM);
        }
        let mut any = false;
        for (i, c) in CATS.iter().enumerate() {
            if query.is_empty() && i != cat_idx {
                continue;
            }
            any |= category(ui, pal, state, actions, *c, &s, !query.is_empty());
        }
        if !any {
            w::card(ui, pal, |ui| {
                w::empty_state(
                    ui,
                    pal,
                    Icon::Search,
                    "No matching settings",
                    "Try another word, like “theme”, “login” or “Bluetooth”.",
                    |_| {},
                );
            });
        }
    };

    if wide {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(side_w, 10.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(side_w);
                    w::search_field(ui, pal, &mut query, "Search settings", side_w);
                    ui.add_space(space::SM);
                    cat_list(ui, pal, &mut cat_idx, &query);
                },
            );
            ui.add_space(space::XL);
            ui.vertical(|ui| {
                let t = motion::spring_from(
                    ui.ctx(),
                    Id::new(("settings_cat_t", cat_idx)),
                    0.0,
                    1.0,
                    motion::SMOOTH,
                );
                ui.multiply_opacity(t.clamp(0.0, 1.0));
                render_body(ui, query.trim().to_lowercase().as_str(), cat_idx);
            });
        });
    } else {
        let fw = ui.available_width();
        w::search_field(ui, pal, &mut query, "Search settings", fw);
        ui.add_space(space::SM);
        let labels: Vec<&str> = CATS
            .iter()
            .map(|c| match c {
                Cat::Notifications => "Alerts",
                Cat::Privacy => "Privacy",
                other => other.label(),
            })
            .collect();
        if query.trim().is_empty() {
            if let Some(i) = w::segmented(ui, pal, Id::new("settings_seg"), &labels, cat_idx) {
                cat_idx = i;
            }
            ui.add_space(space::MD);
        }
        render_body(ui, query.trim().to_lowercase().as_str(), cat_idx);
    }
    ctx.data_mut(|d| {
        d.insert_temp(q_key, query);
        d.insert_temp(cat_key, cat_idx);
    });
}

fn cat_list(ui: &mut egui::Ui, pal: &Palette, cat_idx: &mut usize, query: &str) {
    let searching = !query.trim().is_empty();
    let sel_idx = ui.painter().add(egui::Shape::Noop);
    let mut sel_rect = None;
    for (i, c) in CATS.iter().enumerate() {
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
        if resp.clicked() {
            *cat_idx = i;
        }
        if i == *cat_idx && !searching {
            sel_rect = Some(rect);
        }
        let hov = motion::spring_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), motion::SNAPPY);
        let p = ui.painter();
        if hov > 0.01 && i != *cat_idx {
            p.rect_filled(
                rect,
                CornerRadius::same(radius::SM),
                with_alpha(pal.fill, (f32::from(pal.fill.a()) * hov) as u8),
            );
        }
        let ir = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - 10.0),
            Vec2::splat(20.0),
        );
        p.rect_filled(ir, CornerRadius::same(5), c.color(pal));
        icons::paint(p, ir.shrink(3.6), c.icon(), Color32::WHITE);
        p.text(
            Pos2::new(ir.right() + 9.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            c.label(),
            if i == *cat_idx {
                font_medium(type_size::BODY)
            } else {
                font_regular(type_size::BODY)
            },
            if searching {
                pal.text_secondary
            } else {
                pal.text
            },
        );
        ui.add_space(1.0);
    }
    if let Some(r) = sel_rect {
        let y = motion::spring(ui.ctx(), Id::new("settings_sel_y"), r.top(), motion::SMOOTH);
        let rr = Rect::from_min_size(Pos2::new(r.left(), y), r.size());
        ui.painter().set(
            sel_idx,
            egui::Shape::rect_filled(
                rr,
                CornerRadius::same(radius::SM),
                if pal.is_dark {
                    with_alpha(Color32::WHITE, 26)
                } else {
                    with_alpha(Color32::BLACK, 18)
                },
            ),
        );
    }
}

/// Render one category. Returns true if anything was shown.
fn category(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    actions: &mut Vec<UiAction>,
    cat: Cat,
    s: &Search<'_>,
    with_title: bool,
) -> bool {
    let set = &state.settings;
    // Each entry: keywords, renderer.
    type RowFn<'a> = Box<dyn FnOnce(&mut egui::Ui, &mut Vec<UiAction>) + 'a>;
    let mut rows: Vec<RowFn<'_>> = Vec::new();
    let mut footnote: Option<&str> = None;

    match cat {
        Cat::General => {
            if s.hit(&["start at login", "startup", "launch", "boot"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.start_at_login;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Power, pal.gray)),
                        "Open at Login",
                        Some("Start MeshLink quietly when you sign in"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetStartAtLogin(v));
                            }
                        },
                    );
                }));
            }
            let bar_label = if cfg!(target_os = "macos") {
                "Show in Menu Bar"
            } else {
                "Show in System Tray"
            };
            if s.hit(&[bar_label, "menu bar", "tray", "icon"]) {
                rows.push(Box::new(move |ui, actions| {
                    let mut v = set.show_menubar_icon;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Ellipsis, pal.gray)),
                        bar_label,
                        Some("Quick access to devices, clipboard and calls"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetShowMenuBarIcon(v));
                            }
                        },
                    );
                }));
            }
            #[cfg(target_os = "macos")]
            if s.hit(&["dock", "show in dock"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.show_in_dock;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Laptop, pal.gray)),
                        "Show in Dock",
                        Some("Run as a regular app with a Dock icon"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetShowInDock(v));
                            }
                        },
                    );
                }));
                footnote = Some("MeshLink keeps the menu bar icon or the Dock icon on so it's always reachable. If the menu bar icon is hidden, check System Settings › Menu Bar.");
            }
            if s.hit(&["pause", "connections", "mesh", "network"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.connections_paused;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Pause, pal.orange)),
                        "Pause Connections",
                        Some("Stop discovery and disconnect devices until resumed"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetPaused(v));
                            }
                        },
                    );
                }));
            }
            #[cfg(target_os = "macos")]
            if s.hit(&["menu bar settings", "menu bar", "hidden"]) {
                rows.push(Box::new(|ui, actions| {
                    w::row(ui, pal, None, "Menu Bar Settings", None, |ui| {
                        if w::Btn::new("Open…").show(ui, pal).clicked() {
                            actions.push(UiAction::OpenOsSettings("menubar"));
                        }
                    });
                }));
            }
        }
        Cat::Appearance => {
            if s.hit(&["theme", "appearance", "dark", "light", "system", "mode"]) {
                rows.push(Box::new(|ui, actions| {
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Appearance, pal.indigo)),
                        "Appearance",
                        None,
                        |ui| {
                            let modes = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
                            let sel = modes.iter().position(|m| *m == set.theme).unwrap_or(0);
                            if let Some(i) = w::segmented(
                                ui,
                                pal,
                                Id::new("theme_seg"),
                                &["Auto", "Light", "Dark"],
                                sel,
                            ) {
                                actions.push(UiAction::SetTheme(modes[i]));
                            }
                        },
                    );
                }));
                rows.push(Box::new(|ui, _| {
                    theme_previews(ui, pal, set.theme);
                }));
                footnote = Some("Auto follows your system appearance. Animations respect the system Reduce Motion setting.");
            }
            if s.hit(&[
                "animation",
                "motion",
                "bouncy",
                "calm",
                "lively",
                "spring",
                "jiggle",
                "jelly",
            ]) {
                let current = state.board.motion;
                rows.push(Box::new(move |ui, actions| {
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Sparkle, pal.pink)),
                        "Animations",
                        Some("How springy buttons, cards, pages and widgets feel"),
                        |ui| {
                            let styles = motion::MotionStyle::ALL;
                            let sel = styles.iter().position(|m| *m == current).unwrap_or(1);
                            let names: Vec<&str> = styles.iter().map(|m| m.label()).collect();
                            if let Some(i) =
                                w::segmented(ui, pal, Id::new("motion_seg"), &names, sel)
                            {
                                actions.push(UiAction::SetMotionStyle(styles[i]));
                            }
                        },
                    );
                }));
                if footnote.is_none() {
                    footnote = Some("Animations respect the system Reduce Motion setting.");
                }
            }
        }
        Cat::Clipboard => {
            if s.hit(&["clipboard", "text", "sync"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.sync_clipboard_text;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Text, pal.orange)),
                        "Sync Text",
                        Some("Share copied text with your devices"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetSyncClipboardText(v));
                            }
                        },
                    );
                }));
            }
            if s.hit(&["clipboard", "image", "screenshot", "sync"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.sync_clipboard_images;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Image, pal.purple)),
                        "Sync Images",
                        Some("Share screenshots and copied images"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetSyncClipboardImages(v));
                            }
                        },
                    );
                }));
                footnote = Some("Copies that apps mark as private (passwords, one-time content) are never synced.");
            }
        }
        Cat::Notifications => {
            if s.hit(&["notifications", "mirror", "alerts", "phone"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.mirror_notifications;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Bell, pal.red)),
                        "Mirror Phone Notifications",
                        Some("Show your Android notifications on this computer"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetMirrorNotifications(v));
                            }
                        },
                    );
                }));
            }
            if let Some(perm) = crate::platform::notification_permission_label() {
                if s.hit(&["notifications", "banners", "permission", "desktop"]) {
                    rows.push(Box::new(move |ui, actions| {
                        let sub = format!("Desktop banners: {perm}");
                        w::row(
                            ui,
                            pal,
                            Some((Icon::Info, pal.gray)),
                            "System Notifications",
                            Some(&sub),
                            |ui| {
                                if w::Btn::new("Open…").show(ui, pal).clicked() {
                                    actions.push(UiAction::OpenOsSettings("notifications"));
                                }
                            },
                        );
                    }));
                }
            }
            if s.hit(&["ring", "sound", "calls", "find my device", "ringtone"]) {
                rows.push(Box::new(|ui, actions| {
                    let mut v = set.play_ring_sound;
                    w::row(
                        ui,
                        pal,
                        Some((Icon::Speaker, pal.green)),
                        "Ring Sound",
                        Some("Play a sound for incoming calls and Find My Device"),
                        |ui| {
                            if w::toggle(ui, pal, &mut v).changed() {
                                actions.push(UiAction::SetPlayRingSound(v));
                            }
                        },
                    );
                }));
            }
        }
        Cat::Privacy => {
            if let Some(ok) = crate::platform::screen_capture_permission_granted() {
                if s.hit(&["screen recording", "screen", "permission", "privacy"]) {
                    rows.push(Box::new(move |ui, actions| {
                        w::row(
                            ui,
                            pal,
                            Some((Icon::Screen, pal.teal)),
                            "Screen Recording",
                            Some("Needed to share this screen"),
                            |ui| {
                                if w::Btn::new("Open…").show(ui, pal).clicked() {
                                    actions.push(UiAction::OpenOsSettings("screen"));
                                }
                                if ok {
                                    w::pill(ui, pal, "Allowed", pal.green);
                                } else {
                                    w::pill(ui, pal, "Not Allowed", pal.orange);
                                }
                            },
                        );
                    }));
                }
            }
            for (title, sub, icon, color, pane, words) in [
                (
                    "Notifications",
                    "Banners for calls, messages and transfers",
                    Icon::Bell,
                    pal.red,
                    "notifications",
                    ["notifications", "banners", "alerts"],
                ),
                (
                    "Bluetooth",
                    "Hotspot wake and call audio",
                    Icon::Bluetooth,
                    pal.accent,
                    "bluetooth",
                    ["bluetooth", "ble", "audio"],
                ),
                (
                    "Login Items",
                    "Allow MeshLink to start at login",
                    Icon::Power,
                    pal.gray,
                    "login",
                    ["login", "startup", "items"],
                ),
            ] {
                if s.hit(&[
                    title,
                    sub,
                    words[0],
                    words[1],
                    words[2],
                    "permission",
                    "privacy",
                ]) {
                    rows.push(Box::new(move |ui, actions| {
                        w::row(ui, pal, Some((icon, color)), title, Some(sub), |ui| {
                            if w::Btn::new("Open…").show(ui, pal).clicked() {
                                actions.push(UiAction::OpenOsSettings(pane));
                            }
                        });
                    }));
                }
            }
            if !rows.is_empty() {
                footnote = Some("MeshLink never sends data outside your local network and keeps its keys in the system keychain.");
            }
        }
        Cat::About => {
            if s.hit(&[
                "about",
                "version",
                "device",
                "id",
                "port",
                "downloads",
                "restart",
                "quit",
            ]) {
                rows.push(Box::new(|ui, _| {
                    ui.add_space(space::MD);
                    ui.vertical_centered(|ui| {
                        w::icon_well(ui, Icon::Network, pal.accent, 56.0);
                        ui.add_space(space::SM);
                        ui.label(w::headline("MeshLink", pal));
                        ui.label(w::caption(
                            format!("Version {}", env!("CARGO_PKG_VERSION")),
                            pal,
                        ));
                    });
                    ui.add_space(space::MD);
                }));
                rows.push(Box::new(|ui, _| {
                    w::kv_row(ui, pal, "Device Name", &state.local_name, false)
                }));
                rows.push(Box::new(|ui, _| {
                    w::kv_row(ui, pal, "Device ID", &state.local_device_id.short(), true)
                }));
                rows.push(Box::new(|ui, _| {
                    w::kv_row(ui, pal, "Listen Port", &state.listen_port.to_string(), true)
                }));
                rows.push(Box::new(|ui, _| {
                    w::kv_row(
                        ui,
                        pal,
                        "Downloads",
                        &state.download_dir.display().to_string(),
                        false,
                    )
                }));
                rows.push(Box::new(|ui, actions| {
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        if w::Btn::new("Restart MeshLink")
                            .icon(Icon::Refresh)
                            .show(ui, pal)
                            .clicked()
                        {
                            actions.push(UiAction::RestartApp);
                        }
                        if w::Btn::new("Quit MeshLink")
                            .kind(w::Kind::DestructiveTinted)
                            .icon(Icon::Power)
                            .show(ui, pal)
                            .clicked()
                        {
                            actions.push(UiAction::QuitApp);
                        }
                    });
                    ui.add_space(space::SM);
                }));
            }
        }
    }

    if rows.is_empty() {
        return false;
    }
    if with_title {
        w::section(ui, pal, cat.label(), |_| {});
    }
    w::group(ui, pal, |ui| {
        let n = rows.len();
        for (i, r) in rows.into_iter().enumerate() {
            r(ui, actions);
            if i + 1 < n {
                w::row_separator(ui, pal, 34.0);
            }
        }
    });
    if let Some(f) = footnote {
        ui.add_space(space::XS);
        ui.horizontal(|ui| {
            ui.add_space(space::MD);
            w::label_wrap(ui, w::caption(f, pal));
        });
    }
    ui.add_space(space::LG);
    true
}

/// Three small window thumbnails showing Auto / Light / Dark (decorative, reflects the selection).
fn theme_previews(ui: &mut egui::Ui, pal: &Palette, current: ThemeMode) {
    ui.add_space(space::SM);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::LG;
        for (mode, label) in [
            (ThemeMode::System, "Auto"),
            (ThemeMode::Light, "Light"),
            (ThemeMode::Dark, "Dark"),
        ] {
            ui.vertical(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(96.0, 62.0), Sense::hover());
                let p = ui.painter();
                let light = Palette::light();
                let dark = Palette::dark();
                let draw = |rect: Rect, t: &Palette| {
                    p.rect_filled(rect, CornerRadius::same(0), t.canvas);
                    p.rect_filled(
                        Rect::from_min_size(
                            rect.min,
                            Vec2::new(rect.width() * 0.32, rect.height()),
                        ),
                        CornerRadius::same(0),
                        t.sidebar,
                    );
                    p.rect_filled(
                        Rect::from_min_size(
                            rect.min + Vec2::new(rect.width() * 0.4, 10.0),
                            Vec2::new(rect.width() * 0.5, 14.0),
                        ),
                        CornerRadius::same(3),
                        t.surface,
                    );
                };
                let clip = ui.painter().with_clip_rect(r);
                let _ = clip;
                match mode {
                    ThemeMode::Light => draw(r, &light),
                    ThemeMode::Dark => draw(r, &dark),
                    ThemeMode::System => {
                        draw(r, &light);
                        let half = Rect::from_min_max(Pos2::new(r.center().x, r.top()), r.max);
                        p.rect_filled(half, CornerRadius::same(0), dark.canvas);
                        p.rect_filled(
                            Rect::from_min_size(
                                half.min + Vec2::new(4.0, 10.0),
                                Vec2::new(half.width() - 10.0, 14.0),
                            ),
                            CornerRadius::same(3),
                            dark.surface,
                        );
                    }
                }
                let sel = mode == current;
                p.rect_stroke(
                    r.expand(if sel { 2.0 } else { 0.0 }),
                    CornerRadius::same(radius::SM),
                    egui::Stroke::new(
                        if sel { 2.5_f32 } else { 1.0_f32 },
                        if sel { pal.accent } else { pal.stroke },
                    ),
                    egui::StrokeKind::Outside,
                );
                ui.label(w::caption(label, pal).color(if sel {
                    pal.text
                } else {
                    pal.text_secondary
                }));
            });
        }
    });
    ui.add_space(space::SM);
}
