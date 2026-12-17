//! Lazy-created native `egui` Hub window (winit + egui-winit + egui_glow + glutin).
//!
//! Created on demand when the user opens the Hub and **completely destroyed on close** so GL
//! context, textures, fonts and atlas memory return to the OS while idle (AGENTS.md §1 & §2).
//!
//! Visual language: `docs/design-system.md` ("Glass"). The shell is a System Settings–style
//! window: translucent sidebar (real behind-window blur on macOS), a toolbar whose title fades in
//! as the large page title scrolls away, and spring-animated selection and page transitions.
#![forbid(unsafe_code)]

pub mod dialer;
pub mod fonts;
pub mod icons;
#[cfg(test)]
mod layout_tests;
pub mod motion;
pub mod screens;
pub mod theme;
pub mod widgets;

use std::collections::HashMap;
use std::io::Cursor;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Color32, ColorImage, Context, CornerRadius, Id, Layout, Margin, Pos2, Rect, Sense,
    Stroke, TextureHandle, TextureOptions, Vec2,
};
use egui_glow::glow;
use glutin::context::PossiblyCurrentContext;
use glutin::prelude::*;
use glutin::surface::{Surface, SwapInterval, WindowSurface};
use meshlink_engine::{decode_image_rgba, jpeg_to_png, webp_to_png, ClipPayload};
use meshlink_proto::msg::{CallCommand, ImageFormat, NotifAction, SmsSendCommand};
use meshlink_proto::{ClipId, DeviceId};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId};

use crate::platform::gl::{clear_framebuffer, create_gl_window, GlWindowOptions};
use crate::settings::ThemeMode;
use crate::state::{AppState, CallUiPhase, HubGeometry, PopupTab, TransferStatus};
use crate::ui::icons::Icon;
use crate::ui::motion::{SMOOTH, SNAPPY};
use crate::ui::screens::{render_screen_content, UiTextures};
use crate::ui::theme::{
    font_medium, font_semibold, mix, radius, space, type_size, with_alpha, Palette,
};
use crate::ui::widgets as w;

/// Actions emitted by the `egui` Hub window back to the main event loop.
#[derive(Debug)]
pub enum UiAction {
    Navigate(PopupTab),
    RecopyHistory(usize),
    ClearHistory,
    SendClipboardNow,
    CopyText(String),
    PasteIntoDialer,
    GenerateQr,
    PairWithUri(String),
    DisconnectPeer(DeviceId),
    RemovePeer(DeviceId),
    TurnOnHotspot,
    JoinHotspot,
    CopyHotspotPass,
    StopHotspot,
    RingPeer(DeviceId),
    StopRingPeer(DeviceId),
    StopLocalRing,
    SelectPhone(DeviceId),
    SendCallCommand {
        to: DeviceId,
        cmd: CallCommand,
    },
    SendSms {
        to: DeviceId,
        cmd: SmsSendCommand,
    },
    SendNotifAction {
        to: DeviceId,
        action: NotifAction,
    },
    CopyOtp(String),
    /// Bluetooth hands-free call-audio control (mute, route, pick phone, retry).
    HandsFree(crate::handsfree::HandsFreeAction),
    /// Answer from this computer (transitions to `Answering` until phone confirms `OffHook`).
    AnswerCall(DeviceId, u32),
    /// Place an outgoing call on the selected Android phone.
    DialNumber(String),
    /// Refresh contacts and recent call log from the selected Android phone.
    SyncPhoneData,
    /// Load the phone's SMS conversations (`refresh` restarts from the newest).
    LoadSmsThreads {
        refresh: bool,
    },
    /// Open one SMS conversation and load its latest messages.
    OpenSmsThread(u64),
    /// Load older messages of the open conversation.
    LoadOlderSms,
    SetFileTarget(Option<DeviceId>),
    PickAndSendFiles,
    /// Start browsing a device's shared files.
    BrowseDevice(DeviceId),
    /// Open a folder: `(wire path, name)`.
    BrowseOpen(String, String),
    /// Go back so that this many folders stay open, and reload.
    BrowseUp(usize),
    BrowseMore,
    BrowseDownload(String),
    BrowseThumb(DeviceId, String),
    SetShareFiles(bool),
    OpenDownloads,
    OpenFile(PathBuf),
    RevealFile(PathBuf),
    ClearTransfers,
    DismissCall,
    DismissSms,
    DismissNotif {
        to: DeviceId,
        key: String,
    },
    ClearAllNotifs,
    ClearActivity,
    StartScreenShare,
    StopScreenShare,
    IgnoreScreenRequest,
    RequestPeerScreen(DeviceId),
    StopViewingScreen,
    // Settings actions (all persisted atomically + wired to real behavior)
    SetTheme(ThemeMode),
    SetShowMenuBarIcon(bool),
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    SetShowInDock(bool),
    SetStartAtLogin(bool),
    SetSyncClipboardText(bool),
    SetSyncClipboardImages(bool),
    SetMirrorNotifications(bool),
    SetPlayRingSound(bool),
    SetPaused(bool),
    OpenOsSettings(&'static str),
    RestartApp,
    QuitApp,
    CloseWindow,
    /// Persist the widget board (and apply its Hub-wide motion style).
    SaveWidgetBoard,
    /// Settings → Appearance → Animations.
    SetMotionStyle(motion::MotionStyle),
}

/// Sidebar structure (System Settings–style groups).
const NAV: [(&str, &[PopupTab]); 4] = [
    ("", &[PopupTab::Overview, PopupTab::Widgets]),
    (
        "Connectivity",
        &[PopupTab::Devices, PopupTab::Network, PopupTab::Activity],
    ),
    (
        "Communication",
        &[
            PopupTab::Notifications,
            PopupTab::Messages,
            PopupTab::CallsMessages,
            PopupTab::Contacts,
        ],
    ),
    (
        "Tools",
        &[
            PopupTab::ScreenSharing,
            PopupTab::FileTransfers,
            PopupTab::BrowseFiles,
            PopupTab::Clipboard,
            PopupTab::Hotspot,
        ],
    ),
];

pub fn tab_icon(tab: PopupTab) -> Icon {
    match tab {
        PopupTab::Overview => Icon::Home,
        PopupTab::Widgets => Icon::Widgets,
        PopupTab::Devices => Icon::Devices,
        PopupTab::Network => Icon::Network,
        PopupTab::Activity => Icon::Activity,
        PopupTab::Notifications => Icon::Bell,
        PopupTab::Messages => Icon::Message,
        PopupTab::CallsMessages => Icon::Phone,
        PopupTab::Contacts => Icon::Contacts,
        PopupTab::ScreenSharing => Icon::Screen,
        PopupTab::FileTransfers => Icon::Files,
        PopupTab::BrowseFiles => Icon::Folder,
        PopupTab::Clipboard => Icon::Clipboard,
        PopupTab::Hotspot => Icon::Hotspot,
        PopupTab::Settings => Icon::Settings,
    }
}

pub fn tab_color(pal: &Palette, tab: PopupTab) -> Color32 {
    match tab {
        PopupTab::Overview => pal.accent,
        PopupTab::Widgets => pal.pink,
        PopupTab::Devices => pal.indigo,
        PopupTab::Network => pal.accent,
        PopupTab::Activity => pal.purple,
        PopupTab::Notifications => pal.red,
        PopupTab::Messages => pal.green,
        PopupTab::CallsMessages => pal.green,
        PopupTab::Contacts => pal.gray,
        PopupTab::ScreenSharing => pal.teal,
        PopupTab::FileTransfers => pal.accent,
        PopupTab::BrowseFiles => pal.purple,
        PopupTab::Clipboard => pal.orange,
        PopupTab::Hotspot => pal.green,
        PopupTab::Settings => pal.gray,
    }
}

/// Extra words that make the sidebar search find a destination.
fn tab_keywords(tab: PopupTab) -> &'static str {
    match tab {
        PopupTab::Overview => "home overview dashboard status",
        PopupTab::Widgets => "widgets board customize glance tiles battery jiggle arrange",
        PopupTab::Devices => "devices pair qr phone tablet mac windows ring remove",
        PopupTab::Network => "network lan mesh port pause connections address",
        PopupTab::Activity => "activity log history events",
        PopupTab::Notifications => "notifications alerts otp reply mirror",
        PopupTab::Messages => "messages sms texts conversations inbox chat reply",
        PopupTab::CallsMessages => "calls dialer keypad phone answer recents",
        PopupTab::Contacts => "contacts people address book sync",
        PopupTab::ScreenSharing => "screen sharing mirror view display",
        PopupTab::FileTransfers => "files transfers send downloads",
        PopupTab::BrowseFiles => "browse files photos gallery folders file manager share videos",
        PopupTab::Clipboard => "clipboard copy paste history images text",
        PopupTab::Hotspot => "hotspot wifi tether ble wake",
        PopupTab::Settings => {
            "settings preferences theme appearance dark light login dock menu bar tray permissions bluetooth about quit restart"
        }
    }
}

const TOOLBAR_H: f32 = 52.0;
/// The user can drag the sidebar edge anywhere in this range.
const SIDEBAR_MIN_W: f32 = 200.0;
const SIDEBAR_MAX_W: f32 = 340.0;
/// Icon-only sidebar used when the window is narrower than [`COMPACT_BELOW_W`].
const SIDEBAR_COMPACT_W: f32 = 76.0;
const COMPACT_BELOW_W: f32 = 900.0;
/// Default and minimum Hub window size (logical points).
const WINDOW_DEFAULT: (f64, f64) = (1040.0, 720.0);
const WINDOW_MIN: (f64, f64) = (640.0, 480.0);
/// Empty space under the last item of every page.
const PAGE_BOTTOM_MARGIN: i8 = 28;
/// Space between the page content and the window edges: grows a little on big windows.
fn page_gutter(content_w: f32) -> f32 {
    (content_w * 0.025).clamp(20.0, 48.0).round()
}

/// Active GL + egui Hub window. Drop this struct to destroy the window and free all GPU memory.
pub struct PopupWindow {
    window: Window,
    gl_surface: Surface<WindowSurface>,
    gl_context: PossiblyCurrentContext,
    gl: Arc<glow::Context>,
    egui_ctx: Context,
    egui_winit: egui_winit::State,
    painter: egui_glow::Painter,
    qr_texture: Option<(u64, TextureHandle)>,
    clip_thumbnails: HashMap<ClipId, TextureHandle>,
    browse_thumbs: HashMap<String, TextureHandle>,
    notif_icon_textures_scoped: HashMap<(DeviceId, String), TextureHandle>,
    notif_icon_textures_pkg: HashMap<String, TextureHandle>,
    screen_texture: Option<(DeviceId, u32, TextureHandle)>,
    next_sms_req_id: u32,
    /// Behind-window blur is active (macOS): sidebar is translucent glass.
    glass: bool,
    /// macOS full-size content view: we draw under the title bar and must handle dragging.
    unified_titlebar: bool,
    /// When egui next wants a frame (animations, timers). `None` = wait for input.
    repaint_at: Option<Instant>,
    sidebar_search: String,
    last_theme_dark: Option<bool>,
}

impl PopupWindow {
    /// `geometry` is the size the user last left the Hub at (this run), restored on reopen.
    pub fn create(
        event_loop: &ActiveEventLoop,
        theme: ThemeMode,
        geometry: Option<HubGeometry>,
    ) -> Result<Self, String> {
        motion::refresh_reduced();
        let (width, height, maximized) = geometry
            .map(|g| (g.width, g.height, g.maximized))
            .unwrap_or((WINDOW_DEFAULT.0, WINDOW_DEFAULT.1, false));
        let gl_win = create_gl_window(
            event_loop,
            GlWindowOptions {
                title: "MeshLink",
                width: width.max(WINDOW_MIN.0),
                height: height.max(WINDOW_MIN.1),
                min_width: WINDOW_MIN.0,
                min_height: WINDOW_MIN.1,
                maximized,
                unified_titlebar: cfg!(target_os = "macos"),
                transparent: cfg!(any(target_os = "macos", target_os = "windows")),
            },
        )?;
        // vsync: paces animations to the display (60 Hz, or 120 Hz on ProMotion).
        let _ = gl_win
            .gl_surface
            .set_swap_interval(&gl_win.gl_context, SwapInterval::Wait(NonZeroU32::MIN));

        let glass = gl_win.transparent && crate::platform::enable_window_blur(&gl_win.window);

        let egui_ctx = Context::default();
        fonts::install(&egui_ctx);
        let pal = Palette::resolve(theme).with_glass(glass);
        pal.apply(&egui_ctx);
        egui_ctx.options_mut(|o| {
            o.theme_preference = if pal.is_dark {
                egui::ThemePreference::Dark
            } else {
                egui::ThemePreference::Light
            };
        });

        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &gl_win.window,
            Some(gl_win.window.scale_factor() as f32),
            None,
            None,
        );
        let painter = egui_glow::Painter::new(Arc::clone(&gl_win.gl), "", None, false)
            .map_err(|e| format!("egui_glow painter: {e}"))?;

        Ok(Self {
            window: gl_win.window,
            gl_surface: gl_win.gl_surface,
            gl_context: gl_win.gl_context,
            gl: gl_win.gl,
            egui_ctx,
            egui_winit,
            painter,
            qr_texture: None,
            clip_thumbnails: HashMap::new(),
            browse_thumbs: HashMap::new(),
            notif_icon_textures_scoped: HashMap::new(),
            notif_icon_textures_pkg: HashMap::new(),
            screen_texture: None,
            next_sms_req_id: 1,
            glass,
            unified_titlebar: gl_win.unified_titlebar,
            repaint_at: None,
            sidebar_search: String::new(),
            last_theme_dark: None,
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn focus(&self) {
        crate::platform::bring_window_forward(&self.window);
        self.window.request_redraw();
    }

    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Instant at which egui asked for its next frame (animation tick or timer), if any.
    pub fn repaint_deadline(&self) -> Option<Instant> {
        self.repaint_at
    }

    /// Called by the event loop when the deadline from [`Self::repaint_deadline`] has passed.
    pub fn fire_repaint(&mut self) {
        self.repaint_at = None;
        self.window.request_redraw();
    }

    pub fn handle_window_event(&mut self, event: &WindowEvent) -> bool {
        if let WindowEvent::Resized(size) = event {
            if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
            {
                self.gl_surface.resize(&self.gl_context, w, h);
            }
        }
        let resp = self.egui_winit.on_window_event(&self.window, event);
        if resp.repaint {
            self.window.request_redraw();
        }
        resp.consumed
    }

    /// Render one frame and return any actions requested by the user.
    pub fn render(&mut self, state: &mut AppState) -> Vec<UiAction> {
        let mut actions = Vec::new();
        motion::refresh_reduced();
        let pal = Palette::resolve(state.settings.theme).with_glass(self.glass);
        pal.apply(&self.egui_ctx);
        if self.last_theme_dark != Some(pal.is_dark) {
            self.last_theme_dark = Some(pal.is_dark);
            crate::platform::apply_window_appearance(&self.window, pal.is_dark, pal.sidebar);
        }

        let raw_input = self.egui_winit.take_egui_input(&self.window);
        self.sync_textures(state);

        let textures = UiTextures {
            qr: self.qr_texture.as_ref().map(|(_, t)| t),
            clip_thumbs: &self.clip_thumbnails,
            browse_thumbs: &self.browse_thumbs,
            notif_icons_scoped: &self.notif_icon_textures_scoped,
            notif_icons_pkg: &self.notif_icon_textures_pkg,
            remote_screen: self.screen_texture.as_ref().map(|(_, _, t)| t),
        };
        let fullscreen = self.window.fullscreen().is_some();
        let maximized = self.window.is_maximized();
        // Remember the size the user picked so reopening the Hub comes back the same way. Only a
        // plain window's size is kept: zoom/full screen are states on top of it.
        let logical = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        let prev = state.hub_geometry;
        state.hub_geometry = Some(if fullscreen || maximized {
            HubGeometry {
                width: prev.map(|g| g.width).unwrap_or(WINDOW_DEFAULT.0),
                height: prev.map(|g| g.height).unwrap_or(WINDOW_DEFAULT.1),
                maximized: maximized && !fullscreen,
            }
        } else {
            HubGeometry {
                width: logical.width,
                height: logical.height,
                maximized: false,
            }
        });
        let chrome = Chrome {
            unified: self.unified_titlebar,
            fullscreen,
        };
        let next_req = &mut self.next_sms_req_id;
        let search = &mut self.sidebar_search;
        let mut frame = HubFrame::default();

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            frame = draw_hub(
                ctx,
                &pal,
                state,
                &textures,
                next_req,
                chrome,
                search,
                &mut actions,
            );
        });

        self.egui_winit
            .handle_platform_output(&self.window, full_output.platform_output);

        let primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let size = self.window.inner_size();
        let [r, g, b, a] = pal.clear_rgba();
        clear_framebuffer(&self.gl, r, g, b, a);
        self.painter.paint_and_update_textures(
            [size.width, size.height],
            full_output.pixels_per_point,
            &primitives,
            &full_output.textures_delta,
        );
        let _ = self.gl_surface.swap_buffers(&self.gl_context);

        if frame.drag_window {
            let _ = self.window.drag_window();
        }
        if frame.toggle_zoom {
            self.window.set_maximized(!self.window.is_maximized());
        }

        // Schedule the next frame only when egui asked for one (animations / timers).
        let delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(Duration::MAX);
        self.repaint_at = if delay.is_zero() {
            self.window.request_redraw();
            None
        } else if delay < Duration::from_secs(3600) {
            Some(Instant::now() + delay)
        } else {
            None
        };
        actions
    }
}

/// Window-level requests produced while drawing one Hub frame.
#[derive(Default)]
struct HubFrame {
    drag_window: bool,
    toggle_zoom: bool,
}

/// How the window frame around the Hub looks this frame.
#[derive(Clone, Copy, Default)]
struct Chrome {
    /// Content runs under a transparent title bar (macOS): leave room for the traffic lights and
    /// let the empty title-bar strips drag the window.
    unified: bool,
    /// Full screen: no traffic lights and no window to drag.
    fullscreen: bool,
}

/// Draw the whole Hub (sidebar, toolbar, page) into `ctx`. Pure egui, no GL: the layout tests
/// call this directly to check every page at many window sizes.
///
/// Everything is sized from the current window: the page uses the full width, the sidebar can be
/// dragged wider or narrower and turns into an icon rail on narrow windows.
#[allow(clippy::too_many_arguments)]
fn draw_hub(
    ctx: &Context,
    pal: &Palette,
    state: &mut AppState,
    textures: &UiTextures<'_>,
    next_req: &mut u32,
    chrome: Chrome,
    search: &mut String,
    actions: &mut Vec<UiAction>,
) -> HubFrame {
    let pal = *pal;
    let mut drag_window = false;
    let mut toggle_zoom = false;
    handle_shortcuts(ctx, state, actions);

    let screen = ctx.screen_rect();
    let compact = screen.width() < COMPACT_BELOW_W;
    let titlebar = chrome.unified && !chrome.fullscreen;
    let top_inset: i8 = if titlebar { 46 } else { 14 };
    let frame = egui::Frame::new().fill(pal.sidebar).inner_margin(Margin {
        left: 10,
        right: 10,
        top: top_inset,
        bottom: 12,
    });
    // Separate ids: egui remembers each panel's width, so leaving the icon rail restores the
    // width the user dragged the full sidebar to.
    let panel = if compact {
        egui::SidePanel::left("meshlink_sidebar_compact")
            .exact_width(SIDEBAR_COMPACT_W)
            .resizable(false)
    } else {
        // Never let the sidebar take more than ~40% of the window.
        let max_w = SIDEBAR_MAX_W.min(screen.width() * 0.4).max(SIDEBAR_MIN_W);
        egui::SidePanel::left("meshlink_sidebar")
            .resizable(true)
            .default_width(state.hub_sidebar_w.clamp(SIDEBAR_MIN_W, max_w))
            .width_range(SIDEBAR_MIN_W..=max_w)
    };
    let side = panel
        .show_separator_line(false)
        .frame(frame)
        .show(ctx, |ui| {
            if titlebar {
                // Traffic-light row doubles as a drag handle (minus the resize grip at the edge).
                let full = ui.max_rect().expand2(Vec2::new(10.0, 0.0));
                let r = Rect::from_min_size(
                    Pos2::new(full.left(), full.top() - f32::from(top_inset)),
                    Vec2::new(full.width() - 6.0, 40.0),
                );
                let resp = ui.interact(r, Id::new("sidebar_drag"), Sense::click_and_drag());
                if resp.drag_started() {
                    drag_window = true;
                }
                if resp.double_clicked() {
                    toggle_zoom = true;
                }
            }
            render_sidebar(ui, &pal, state, search, compact, actions);
        });
    let side_rect = side.response.rect;
    if !compact {
        state.hub_sidebar_w = side_rect.width();
    }

    // Edge between glass sidebar and content (plus subtle inner specular rim on glass).
    let edge_x = side_rect.right();
    let edge_painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::new("sidebar_edge"),
    ));
    if pal.glass {
        edge_painter.line_segment(
            [
                Pos2::new(edge_x - 1.0, screen.top()),
                Pos2::new(edge_x - 1.0, screen.bottom()),
            ],
            Stroke::new(
                1.0_f32,
                with_alpha(Color32::WHITE, if pal.is_dark { 18 } else { 96 }),
            ),
        );
    }
    edge_painter.line_segment(
        [
            Pos2::new(edge_x, screen.top()),
            Pos2::new(edge_x, screen.bottom()),
        ],
        Stroke::new(1.0_f32, pal.separator),
    );

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(pal.canvas)
                .inner_margin(Margin::ZERO),
        )
        .show(ctx, |ui| {
            let tab = state.active_tab;
            let scroll_key = Id::new(("page_scroll_y", tab as u8));
            let scrolled: f32 = ctx.data(|d| d.get_temp(scroll_key)).unwrap_or(0.0);
            let full = ui.max_rect();
            let gutter = page_gutter(full.width());

            // ---- toolbar -------------------------------------------------------
            let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), TOOLBAR_H));
            let bar_resp = ui.interact(bar, Id::new("toolbar_drag"), Sense::click_and_drag());
            if titlebar && bar_resp.drag_started() {
                drag_window = true;
            }
            if titlebar && bar_resp.double_clicked() {
                toggle_zoom = true;
            }
            let collapse = ((scrolled - 18.0) / 26.0).clamp(0.0, 1.0);
            let painter = ui.painter();
            painter.rect_filled(bar, CornerRadius::ZERO, pal.canvas);
            painter.line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(
                    1.0_f32,
                    with_alpha(
                        pal.separator,
                        (f32::from(pal.separator.a()) * collapse) as u8,
                    ),
                ),
            );
            let mut bar_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar.shrink2(Vec2::new((gutter - 6.0).max(8.0), 0.0)))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            render_toolbar_trailing(&mut bar_ui, &pal, state, actions);
            let title_right = bar_ui.min_rect().left() - space::SM;
            let title_left = bar.left() + gutter;
            if collapse > 0.01 && title_right > title_left {
                let title_rect = Rect::from_min_max(
                    Pos2::new(title_left, bar.top()),
                    Pos2::new(title_right, bar.bottom()),
                );
                let mut title_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(title_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                w::label_trunc(
                    &mut title_ui,
                    egui::RichText::new(tab.label())
                        .font(font_semibold(type_size::HEADLINE))
                        .color(with_alpha(pal.text, (255.0 * collapse) as u8)),
                );
            }

            // ---- page content: the full width of the window, no fixed cap --------------
            let content_rect = Rect::from_min_max(Pos2::new(full.left(), bar.bottom()), full.max);
            let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));
            let (t, dir) = page_transition(ctx, tab);
            content_ui.multiply_opacity(t.clamp(0.0, 1.0));
            let layer = content_ui.layer_id();
            let page_start = motion::shape_cursor(ctx, layer);
            let out = egui::ScrollArea::vertical()
                .id_salt(("main_content_scroll", tab as u8))
                .auto_shrink([false, false])
                .show(&mut content_ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin {
                            left: gutter as i8,
                            right: gutter as i8,
                            top: 4,
                            bottom: PAGE_BOTTOM_MARGIN,
                        })
                        .show(ui, |ui| {
                            render_screen_content(ui, &pal, state, textures, next_req, actions);
                        });
                });
            // The new page rises (or drops, when moving up the sidebar) into place while it
            // grows from 97.5 % — a cheap translate+scale of the page's shapes, layout untouched.
            if (t - 1.0).abs() > 0.001 {
                let mut d = motion::Deform::new(Pos2::new(
                    content_rect.center().x,
                    content_rect.top() + 40.0,
                ));
                d.offset = Vec2::new(0.0, (1.0 - t) * 22.0 * dir);
                d.scale = Vec2::splat(0.975 + 0.025 * t);
                motion::deform_shapes(ctx, layer, page_start, d);
            }
            ctx.data_mut(|d| d.insert_temp(scroll_key, out.state.offset.y));
        });
    HubFrame {
        drag_window,
        toggle_zoom,
    }
}

impl PopupWindow {
    fn sync_textures(&mut self, state: &mut AppState) {
        // QR texture.
        if let Some(qr) = &state.active_qr {
            let need_upload = self
                .qr_texture
                .as_ref()
                .map(|(exp, _)| *exp != qr.uri.expires_unix)
                .unwrap_or(true);
            if need_upload {
                let img =
                    ColorImage::from_rgba_unmultiplied([qr.rgba_width, qr.rgba_height], &qr.rgba);
                let tex = self
                    .egui_ctx
                    .load_texture("meshlink_qr", img, TextureOptions::NEAREST);
                self.qr_texture = Some((qr.uri.expires_unix, tex));
            }
        } else {
            self.qr_texture = None;
        }

        // Previews of the folder being browsed.
        self.browse_thumbs
            .retain(|p, _| state.file_browser.thumbs_asked.contains(p));
        for (path, png) in state.file_browser.thumbs.drain(..) {
            if let Some(img) = decode_thumbnail(ImageFormat::Png, &png) {
                let name = format!("browse_{path}");
                let tex = self
                    .egui_ctx
                    .load_texture(name, img, TextureOptions::LINEAR);
                self.browse_thumbs.insert(path, tex);
            }
        }

        // Drop thumbnails for items no longer in history.
        self.clip_thumbnails
            .retain(|id, _| state.clip_history.items().any(|i| i.id == *id));
        for item in state.clip_history.items().take(12) {
            if self.clip_thumbnails.contains_key(&item.id) {
                continue;
            }
            if let ClipPayload::Image { format, bytes, .. } = &item.payload {
                if let Some(img) = decode_thumbnail(*format, bytes) {
                    let tex = self.egui_ctx.load_texture(
                        format!("clip_{:x}", item.id.0),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.clip_thumbnails.insert(item.id, tex);
                }
            }
        }

        // Notification icon textures (scoped by `(from_id, pkg)` + fallback by `pkg`).
        self.notif_icon_textures_scoped.retain(|(dev, pkg), _| {
            state
                .notifications
                .iter()
                .any(|n| n.from_id == *dev && n.app_package == *pkg)
        });
        self.notif_icon_textures_pkg
            .retain(|pkg, _| state.notifications.iter().any(|n| n.app_package == *pkg));
        for n in &state.notifications {
            let scoped_key = (n.from_id, n.app_package.clone());
            if self.notif_icon_textures_scoped.contains_key(&scoped_key) {
                continue;
            }
            if let Some(png_bytes) = state.resolve_notif_icon(n.from_id, &n.app_package) {
                if let Ok((rgba, w, h)) = decode_image_rgba(ImageFormat::Png, png_bytes) {
                    let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    let tex = self.egui_ctx.load_texture(
                        format!("notif_icon_{}_{}", n.from_id.short(), n.app_package),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.notif_icon_textures_scoped.insert(scoped_key, tex);
                }
            }
        }

        // Live remote screen texture.
        match &state.remote_screen {
            None => {
                self.screen_texture = None;
            }
            Some(remote) => {
                let need_upload = self
                    .screen_texture
                    .as_ref()
                    .map(|(from, seq, _)| *from != remote.from || *seq != remote.seq)
                    .unwrap_or(true);
                if need_upload {
                    if let Ok((rgba, w, h)) = decode_image_rgba(remote.format, &remote.bytes) {
                        let img =
                            ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                        let tex = self.egui_ctx.load_texture(
                            "meshlink_screen",
                            img,
                            TextureOptions::LINEAR,
                        );
                        self.screen_texture = Some((remote.from, remote.seq, tex));
                    }
                }
            }
        }
    }
}

impl Drop for PopupWindow {
    fn drop(&mut self) {
        self.qr_texture = None;
        self.clip_thumbnails.clear();
        self.browse_thumbs.clear();
        self.notif_icon_textures_scoped.clear();
        self.notif_icon_textures_pkg.clear();
        self.screen_texture = None;
        self.painter.destroy();
    }
}

/// Increments every time the visible page changes (used to replay arrival cascades).
pub(crate) fn page_generation(ctx: &Context) -> u64 {
    ctx.data(|d| d.get_temp::<(Option<PopupTab>, u64, f32)>(Id::new("page_transition_state")))
        .map_or(0, |(_, gen, _)| gen)
}

/// Page transition: every tab change gets a fresh spring from 0 → 1, plus the direction of
/// travel in the sidebar (+1 = moved down, −1 = moved up) so the new page rises or drops in.
fn page_transition(ctx: &Context, tab: PopupTab) -> (f32, f32) {
    let key = Id::new("page_transition_state");
    let (last, gen, dir): (Option<PopupTab>, u64, f32) =
        ctx.data(|d| d.get_temp(key)).unwrap_or((None, 0, 1.0));
    let order = |t: PopupTab| PopupTab::ALL.iter().position(|x| *x == t).unwrap_or(0);
    let (gen, dir) = if last != Some(tab) {
        let g = gen.wrapping_add(1);
        let dir = match last {
            Some(prev) if order(prev) > order(tab) => -1.0,
            _ => 1.0,
        };
        ctx.data_mut(|d| d.insert_temp(key, (Some(tab), g, dir)));
        (g, dir)
    } else {
        (gen, dir)
    };
    let initial = if last.is_none() { 1.0 } else { 0.0 };
    let t = motion::spring_from(
        ctx,
        Id::new(("page", gen)),
        initial,
        1.0,
        motion::styled(SMOOTH),
    );
    (t, dir)
}

fn handle_shortcuts(ctx: &Context, state: &mut AppState, actions: &mut Vec<UiAction>) {
    let (close, settings) = ctx.input(|i| {
        (
            i.modifiers.command && i.key_pressed(egui::Key::W),
            i.modifiers.command && i.key_pressed(egui::Key::Comma),
        )
    });
    if close {
        actions.push(UiAction::CloseWindow);
    }
    if settings {
        state.active_tab = PopupTab::Settings;
    }
}

fn render_toolbar_trailing(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    actions: &mut Vec<UiAction>,
) {
    ui.spacing_mut().item_spacing.x = space::SM;
    let paused = state.settings.connections_paused;
    let online = state.connected_peers.len();
    let (label, color) = if paused {
        ("Paused".to_string(), pal.orange)
    } else if online > 0 {
        (format!("{online} connected"), pal.green)
    } else {
        ("Listening".to_string(), pal.text_tertiary)
    };
    let tip = if paused {
        "Resume mesh connections"
    } else {
        "Pause mesh connections"
    };
    if w::icon_button(ui, pal, if paused { Icon::Play } else { Icon::Pause }, tip).clicked() {
        actions.push(UiAction::SetPaused(!paused));
    }
    w::pill(ui, pal, &label, color);
}

/// Sidebar navigation. `compact` is the icon-only rail used on narrow windows: labels move into
/// tooltips and counts become a dot, so the page keeps the room.
fn render_sidebar(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut AppState,
    search: &mut String,
    compact: bool,
    actions: &mut Vec<UiAction>,
) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing.y = 0.0;

    let query = if compact {
        String::new()
    } else {
        // Search (System Settings–style), filters destinations by name and keywords.
        let fw = ui.available_width();
        let resp = w::search_field(ui, pal, search, "Search", fw);
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            resp.request_focus();
        }
        let query = search.trim().to_lowercase();
        if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            if let Some(t) = PopupTab::ALL.into_iter().find(|t| tab_matches(*t, &query)) {
                state.active_tab = t;
            }
        }
        ui.add_space(space::MD);
        query
    };

    // Identity card: this computer + mesh status (like the account card in System Settings).
    let id_resp = if compact {
        identity_avatar(ui, pal, state)
    } else {
        identity_card(ui, pal, state)
    };
    if id_resp.clicked() {
        state.active_tab = PopupTab::Network;
    }
    ui.add_space(space::SM);

    // Selection indicator painted beneath the items, sliding between them.
    let indicator_idx = ui.painter().add(egui::Shape::Noop);
    let mut selected_rect: Option<Rect> = None;

    let settings_h = if compact { 50.0 } else { 44.0 };
    egui::ScrollArea::vertical()
        .id_salt("sidebar_nav")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - settings_h).max(0.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (section, tabs) in NAV {
                let visible: Vec<PopupTab> = tabs
                    .iter()
                    .copied()
                    .filter(|t| tab_matches(*t, &query))
                    .collect();
                if visible.is_empty() {
                    continue;
                }
                if section.is_empty() {
                    ui.add_space(2.0);
                } else if compact {
                    // Groups are separated by a short rule instead of a heading.
                    ui.add_space(space::SM);
                    let (r, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            r.left_center() + Vec2::X * 14.0,
                            r.right_center() - Vec2::X * 14.0,
                        ],
                        Stroke::new(1.0_f32, pal.separator),
                    );
                    ui.add_space(space::SM);
                } else {
                    ui.add_space(space::MD);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(section)
                                .font(font_medium(type_size::CAPTION))
                                .color(pal.text_secondary),
                        );
                    });
                    ui.add_space(3.0);
                }
                for tab in visible {
                    let (resp, rect) = nav_item(ui, pal, state, tab, compact);
                    if resp.clicked() {
                        state.active_tab = tab;
                        actions.push(UiAction::Navigate(tab));
                    }
                    if state.active_tab == tab {
                        selected_rect = Some(rect);
                    }
                }
            }
        });

    // Settings pinned at the bottom.
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if tab_matches(PopupTab::Settings, &query) {
            let (resp, rect) = nav_item(ui, pal, state, PopupTab::Settings, compact);
            if resp.clicked() {
                state.active_tab = PopupTab::Settings;
            }
            if state.active_tab == PopupTab::Settings {
                selected_rect = Some(rect);
            }
        }
    });

    if let Some(target) = selected_rect {
        // The highlight slides with a soft overshoot and stretches along its path like a drop
        // of liquid, then settles back to the row's height.
        let (y, vel) = motion::spring_vel(
            &ctx,
            Id::new("nav_sel_y"),
            target.top(),
            motion::styled(motion::Spring {
                omega: 21.0,
                zeta: 0.74,
            }),
        );
        let h = motion::spring(&ctx, Id::new("nav_sel_h"), target.height(), SMOOTH);
        let stretch = (vel.abs() * 0.022 * motion::amp()).min(h * 0.6);
        let slim = (stretch * 0.12).min(3.0);
        let r = Rect::from_min_size(
            Pos2::new(target.left() + slim, y - stretch * 0.5),
            Vec2::new(target.width() - slim * 2.0, h + stretch),
        );
        let shape = egui::Shape::rect_filled(
            r,
            CornerRadius::same(radius::SM),
            if pal.is_dark {
                with_alpha(Color32::WHITE, 26)
            } else {
                with_alpha(Color32::BLACK, 18)
            },
        );
        ui.painter().set(indicator_idx, shape);
    }
}

fn tab_matches(tab: PopupTab, query: &str) -> bool {
    query.is_empty()
        || tab.label().to_lowercase().contains(query)
        || tab_keywords(tab).contains(query)
}

fn mesh_status_line(state: &AppState) -> String {
    let n = state.connected_peers.len();
    if state.settings.connections_paused {
        "Mesh paused".to_string()
    } else if n == 0 {
        "Listening on LAN".to_string()
    } else if n == 1 {
        "1 device connected".to_string()
    } else {
        format!("{n} devices connected")
    }
}

fn identity_card(ui: &mut egui::Ui, pal: &Palette, state: &AppState) -> egui::Response {
    let id = Id::new("identity_card");
    w::list_row(ui, pal, id, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let online = !state.settings.connections_paused;
            w::device_avatar(ui, pal, id, crate::platform::local_platform(), online, 34.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                w::label_trunc(ui, w::strong(&state.local_name, pal));
                w::label_trunc(
                    ui,
                    w::caption(mesh_status_line(state), pal).color(pal.text_secondary),
                );
            });
        });
    })
}

/// Icon-rail version of [`identity_card`]: just the avatar, details in the tooltip.
fn identity_avatar(ui: &mut egui::Ui, pal: &Palette, state: &AppState) -> egui::Response {
    let id = Id::new("identity_card");
    let resp = w::list_row(ui, pal, id, |ui| {
        ui.vertical_centered(|ui| {
            let online = !state.settings.connections_paused;
            w::device_avatar(ui, pal, id, crate::platform::local_platform(), online, 34.0);
        });
    });
    resp.on_hover_text(format!("{}\n{}", state.local_name, mesh_status_line(state)))
}

fn nav_item(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &AppState,
    tab: PopupTab,
    compact: bool,
) -> (egui::Response, Rect) {
    let selected = state.active_tab == tab;
    let h = if compact { 36.0 } else { 30.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let ctx = ui.ctx().clone();
    let hover = motion::spring_bool(&ctx, resp.id.with("h"), resp.hovered() && !selected, SNAPPY);
    let painter = ui.painter().clone();
    if hover > 0.001 {
        painter.rect_filled(
            rect,
            CornerRadius::same(radius::SM),
            with_alpha(pal.fill, (f32::from(pal.fill.a()) * hover) as u8),
        );
    }
    let icon_sz = if compact { 24.0 } else { 20.0 };
    let icon_x = if compact {
        rect.center().x - icon_sz / 2.0
    } else {
        rect.left() + 8.0
    };
    let ir = Rect::from_min_size(
        Pos2::new(icon_x, rect.center().y - icon_sz / 2.0),
        Vec2::splat(icon_sz),
    );
    let c = tab_color(pal, tab);
    painter.rect_filled(ir, CornerRadius::same(radius::XS), c);
    painter.rect_stroke(
        ir.shrink(0.5),
        CornerRadius::same(radius::XS),
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 28)),
        egui::StrokeKind::Inside,
    );
    icons::paint(
        &painter,
        ir.shrink(icon_sz * 0.18),
        tab_icon(tab),
        Color32::WHITE,
    );
    let badge = sidebar_badge(state, tab);
    if compact {
        // Counts become a dot on the icon; the label and count move into the tooltip.
        if let Some((_, emphasized)) = &badge {
            let c = Pos2::new(ir.right() - 1.0, ir.top() + 1.0);
            painter.circle_filled(c, 5.0, pal.surface);
            painter.circle_filled(
                c,
                3.5,
                if *emphasized {
                    pal.accent
                } else {
                    pal.text_tertiary
                },
            );
        }
    } else {
        let text_color = if selected {
            pal.text
        } else {
            mix(pal.text, pal.text_secondary, 0.15)
        };
        let label_x = ir.right() + 9.0;
        // Keep the label clear of the count badge when the sidebar is dragged narrow.
        let badge_w = badge
            .as_ref()
            .map(|(b, _)| 14.0 + 7.0 * b.len() as f32)
            .unwrap_or(0.0);
        let label_clip = Rect::from_min_max(
            Pos2::new(label_x, rect.top()),
            Pos2::new(rect.right() - 8.0 - badge_w, rect.bottom()),
        );
        painter
            .with_clip_rect(label_clip.intersect(ui.clip_rect()))
            .text(
                Pos2::new(label_x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                tab.label(),
                if selected {
                    font_medium(type_size::BODY)
                } else {
                    theme::font_regular(type_size::BODY)
                },
                text_color,
            );
        if let Some((badge, emphasized)) = &badge {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink2(Vec2::new(8.0, 6.0)))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            w::count_badge(&mut child, pal, badge, *emphasized);
        }
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius::SM),
            Stroke::new(2.0_f32, with_alpha(pal.accent, 140)),
            egui::StrokeKind::Inside,
        );
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::Default);
    let resp = if compact {
        let tip = match &badge {
            Some((b, _)) => format!("{} · {b}", tab.label()),
            None => tab.label().to_string(),
        };
        resp.on_hover_text(tip)
    } else {
        resp
    };
    (resp, rect)
}

/// Sidebar badge text and whether it should be emphasized (filled accent).
fn sidebar_badge(state: &AppState, tab: PopupTab) -> Option<(String, bool)> {
    match tab {
        PopupTab::Devices => (!state.paired_devices.is_empty()).then(|| {
            (
                format!(
                    "{}/{}",
                    state.connected_peers.len(),
                    state.paired_devices.len()
                ),
                false,
            )
        }),
        PopupTab::Notifications => {
            (!state.notifications.is_empty()).then(|| (state.notifications.len().to_string(), true))
        }
        PopupTab::CallsMessages => state.active_call.as_ref().and_then(|c| match c.phase {
            CallUiPhase::Ringing => Some(("Ringing".to_string(), true)),
            CallUiPhase::Connected => Some(("Live".to_string(), true)),
            CallUiPhase::Dialing | CallUiPhase::Answering => Some(("…".to_string(), false)),
            _ => None,
        }),
        PopupTab::Messages => {
            let unread = state.sms_inbox.unread();
            (unread > 0).then(|| (unread.to_string(), true))
        }
        PopupTab::Contacts => {
            (!state.contacts.is_empty()).then(|| (state.contacts.len().to_string(), false))
        }
        PopupTab::ScreenSharing => (state.sharing_screen
            || state.remote_screen.is_some()
            || state.pending_screen_request.is_some())
        .then(|| ("Live".to_string(), true)),
        PopupTab::FileTransfers => {
            let active = state
                .transfers
                .iter()
                .filter(|t| t.status == TransferStatus::Active)
                .count();
            (active > 0).then(|| (active.to_string(), true))
        }
        PopupTab::Clipboard => {
            (!state.clip_history.is_empty()).then(|| (state.clip_history.len().to_string(), false))
        }
        PopupTab::Hotspot => state
            .hotspot_creds
            .is_some()
            .then(|| ("On".to_string(), true)),
        _ => None,
    }
}

/// Decode a PNG/WebP/JPEG clip into a small ≤ 96×96 RGBA thumbnail for clipboard history
/// and immediately drop the full-resolution raster (AGENTS.md §4).
fn decode_thumbnail(format: ImageFormat, bytes: &[u8]) -> Option<ColorImage> {
    let png_owned;
    let png_slice = if matches!(format, ImageFormat::WebpLossless | ImageFormat::WebpLossy) {
        png_owned = webp_to_png(bytes).ok()?.0;
        &png_owned
    } else if format == ImageFormat::Jpeg {
        png_owned = jpeg_to_png(bytes).ok()?.0;
        &png_owned
    } else if format == ImageFormat::Png {
        bytes
    } else {
        return None;
    };

    let mut decoder = png::Decoder::new(Cursor::new(png_slice));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let hdr = reader.info();
    // Enforce decode bounds before allocating raster memory (AGENTS.md §1 & §3.6).
    const MAX_DIM: u32 = 8192;
    const MAX_PIXELS: u64 = 36_000_000;
    const MAX_RASTER_BYTES: usize = 144 * 1024 * 1024;
    if hdr.width == 0
        || hdr.height == 0
        || hdr.width > MAX_DIM
        || hdr.height > MAX_DIM
        || u64::from(hdr.width).saturating_mul(u64::from(hdr.height)) > MAX_PIXELS
    {
        return None;
    }
    let buf_size = reader.output_buffer_size()?;
    if buf_size > MAX_RASTER_BYTES {
        return None;
    }
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let src = &buf[..info.buffer_size()];
    let (w, h) = (info.width as usize, info.height as usize);
    if w == 0 || h == 0 {
        return None;
    }

    // Preserve aspect ratio inside a 96×96 box (crisp at 2× for 48-pt previews).
    let scale = (96.0 / w as f32).min(96.0 / h as f32).min(1.0);
    let tw = ((w as f32 * scale).round() as usize).max(1);
    let th = ((h as f32 * scale).round() as usize).max(1);
    let mut rgba = vec![255u8; tw * th * 4];
    for ty in 0..th {
        let sy = (ty * h) / th;
        for tx in 0..tw {
            let sx = (tx * w) / tw;
            let dst = (ty * tw + tx) * 4;
            match info.color_type {
                png::ColorType::Rgba => {
                    let s = (sy * w + sx) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&src[s..s + 4]);
                }
                png::ColorType::Rgb => {
                    let s = (sy * w + sx) * 3;
                    rgba[dst..dst + 3].copy_from_slice(&src[s..s + 3]);
                }
                png::ColorType::Grayscale => {
                    let g = src[sy * w + sx];
                    rgba[dst] = g;
                    rgba[dst + 1] = g;
                    rgba[dst + 2] = g;
                }
                png::ColorType::GrayscaleAlpha => {
                    let s = (sy * w + sx) * 2;
                    let g = src[s];
                    rgba[dst] = g;
                    rgba[dst + 1] = g;
                    rgba[dst + 2] = g;
                    rgba[dst + 3] = src[s + 1];
                }
                _ => return None,
            }
        }
    }
    Some(ColorImage::from_rgba_unmultiplied([tw, th], &rgba))
}
