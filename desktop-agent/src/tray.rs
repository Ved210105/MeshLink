//! Native menu-bar (macOS AppKit) and system-tray (Windows `tray-icon` + `muda`) controller.
#![forbid(unsafe_code)]

#[cfg(not(target_os = "windows"))]
use std::sync::Arc;

use meshlink_proto::DeviceId;

use crate::state::{AppState, CallUiPhase, TransferStatus};

/// Actions emitted from the native macOS menu bar or Windows system tray.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows")),
    expect(dead_code, reason = "native adapters only run on macOS and Windows")
)]
pub enum TrayAction {
    OpenHub,
    OpenDevices,
    OpenNotifications,
    OpenMessages,
    OpenCallSms,
    OpenScreen,
    OpenFiles,
    OpenSettings,
    ShowQrPairing,
    RingPeer(DeviceId),
    DisconnectPeer(DeviceId),
    TogglePause,
    /// Show/hide the macOS Dock icon (quick toggle in the menu-bar menu).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ToggleDockIcon,
    /// Retry reading the identity from macOS Keychain / Windows DPAPI after a denied prompt.
    RetryStartup,
    Restart,
    Quit,
}

/// Lifecycle phase shown by the menu: the status item exists before secure storage is read, so a
/// pending or denied macOS Keychain prompt can never hide MeshLink from the menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPhase {
    /// Waiting for the identity key from secure storage (Keychain prompt may be on screen).
    Starting,
    /// Secure storage refused or failed; the user can retry from the menu.
    StartupFailed,
    Ready,
}

/// Snapshot of one paired device for the Connected Devices submenu.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows")),
    expect(dead_code, reason = "native adapters only run on macOS and Windows")
)]
pub struct MenuDeviceEntry {
    pub device_id: DeviceId,
    pub name: String,
    pub platform_label: &'static str,
    pub online: bool,
    pub battery_percent: Option<u8>,
}

/// Live snapshot used identically by macOS AppKit menu bar and Windows system tray.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows")),
    expect(dead_code, reason = "native adapters only run on macOS and Windows")
)]
pub struct MenuSnapshot {
    pub status_line: String,
    pub online_count: usize,
    pub paired_count: usize,
    pub devices: Vec<MenuDeviceEntry>,
    pub notification_count: usize,
    pub call_badge: Option<String>,
    pub screen_badge: Option<String>,
    pub active_transfer_count: usize,
    pub paused: bool,
    /// macOS only: drives the "Show MeshLink in Dock" check item.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub show_in_dock: bool,
    pub phase: MenuPhase,
}

impl MenuSnapshot {
    pub fn from_state(state: &AppState) -> Self {
        let mut devices: Vec<MenuDeviceEntry> = state
            .paired_devices
            .values()
            .map(|d| MenuDeviceEntry {
                device_id: d.device_id,
                name: d.name.clone(),
                platform_label: AppState::platform_label(d.platform),
                online: d.online,
                battery_percent: d.battery_percent,
            })
            .collect();
        // Online devices first, then alphabetical.
        devices.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));

        let call_badge = state.active_call.as_ref().and_then(|c| match &c.phase {
            CallUiPhase::Ringing => Some("Incoming".to_string()),
            CallUiPhase::Answering => Some("Answering".to_string()),
            CallUiPhase::Dialing => Some("Dialing".to_string()),
            CallUiPhase::Connected => Some("Active".to_string()),
            CallUiPhase::Ended | CallUiPhase::Failed(_) => None,
        });

        let screen_badge = if state.sharing_screen {
            Some("Sharing".to_string())
        } else if state.remote_screen.is_some() {
            Some("Viewing".to_string())
        } else if state.pending_screen_request.is_some() {
            Some("Request".to_string())
        } else {
            None
        };

        let active_transfer_count = state
            .transfers
            .iter()
            .filter(|t| t.status == TransferStatus::Active)
            .count();

        Self {
            status_line: state.mesh_status_line(),
            online_count: state.connected_peers.len(),
            paired_count: state.paired_devices.len(),
            devices,
            notification_count: state.notifications.len(),
            call_badge,
            screen_badge,
            active_transfer_count,
            paused: state.settings.connections_paused,
            show_in_dock: state.settings.show_in_dock,
            phase: MenuPhase::Ready,
        }
    }

    /// Menu shown while (or after failing) reading the identity from secure storage.
    pub fn starting(status_line: String, failed: bool, show_in_dock: bool) -> Self {
        Self {
            status_line,
            online_count: 0,
            paired_count: 0,
            devices: Vec::new(),
            notification_count: 0,
            call_badge: None,
            screen_badge: None,
            active_transfer_count: 0,
            paused: false,
            show_in_dock,
            phase: if failed {
                MenuPhase::StartupFailed
            } else {
                MenuPhase::Starting
            },
        }
    }
}

#[cfg(target_os = "macos")]
pub struct TrayController {
    inner: crate::platform::macos::menubar::MacMenuBar,
}

#[cfg(target_os = "macos")]
impl TrayController {
    pub fn new(
        snapshot: MenuSnapshot,
        visible: bool,
        on_action: Arc<dyn Fn(TrayAction) + Send + Sync + 'static>,
    ) -> Result<Self, String> {
        let cb: Box<dyn Fn(TrayAction)> = Box::new(move |act| on_action(act));
        let inner = crate::platform::macos::menubar::MacMenuBar::new(snapshot, visible, cb)?;
        Ok(Self { inner })
    }

    pub fn refresh(&self, state: &AppState) {
        self.inner.refresh(MenuSnapshot::from_state(state));
    }

    pub fn refresh_snapshot(&self, snapshot: MenuSnapshot) {
        self.inner.refresh(snapshot);
    }

    pub fn set_visible(&self, visible: bool) {
        self.inner.set_visible(visible);
    }

    pub fn diagnose(&self, stage: &str) {
        self.inner.diagnose(stage);
    }
}

#[cfg(target_os = "windows")]
mod win_tray {
    use std::sync::{Arc, Mutex};

    use muda::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use super::{MenuPhase, MenuSnapshot, TrayAction};
    use crate::state::AppState;

    const ID_OPEN_HUB: &str = "open_hub";
    const ID_OPEN_DEVICES: &str = "open_devices";
    const ID_PAIR_QR: &str = "pair_qr";
    const ID_NOTIFS: &str = "open_notifs";
    const ID_MESSAGES: &str = "open_messages";
    const ID_CALLS: &str = "open_calls";
    const ID_SCREEN: &str = "open_screen";
    const ID_FILES: &str = "open_files";
    const ID_SETTINGS: &str = "open_settings";
    const ID_TOGGLE_PAUSE: &str = "toggle_pause";
    const ID_RESTART: &str = "restart";
    const ID_RETRY_STARTUP: &str = "retry_startup";
    const ID_QUIT: &str = "quit";
    const PREFIX_ACTION: &str = "act_";

    pub struct TrayController {
        tray: TrayIcon,
        dynamic_actions: Arc<Mutex<Vec<TrayAction>>>,
    }

    impl TrayController {
        pub fn new(
            snap: MenuSnapshot,
            visible: bool,
            on_action: Arc<dyn Fn(TrayAction) + Send + Sync + 'static>,
        ) -> Result<Self, String> {
            let dynamic_actions: Arc<Mutex<Vec<TrayAction>>> = Arc::new(Mutex::new(Vec::new()));
            let menu = build_win_menu(&snap, &dynamic_actions);
            let icon = build_win_icon()?;

            let click_cb = Arc::clone(&on_action);
            TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = ev
                {
                    click_cb(TrayAction::OpenHub);
                }
            }));

            let menu_cb = Arc::clone(&on_action);
            let dyn_ref = Arc::clone(&dynamic_actions);
            MenuEvent::set_event_handler(Some(move |ev: MenuEvent| {
                if let Some(act) = parse_win_menu_event(&ev, &dyn_ref) {
                    menu_cb(act);
                }
            }));

            let tray = TrayIconBuilder::new()
                .with_tooltip(format!("MeshLink — {}", snap.status_line))
                .with_icon(icon)
                .with_menu_on_left_click(false)
                .with_menu(Box::new(menu))
                .build()
                .map_err(|e| format!("tray icon build: {e}"))?;
            let _ = tray.set_visible(visible);
            eprintln!("[meshlink] windows tray ready: rect={:?}", tray.rect());
            Ok(Self {
                tray,
                dynamic_actions,
            })
        }

        pub fn refresh(&self, state: &AppState) {
            self.refresh_snapshot(MenuSnapshot::from_state(state));
        }

        pub fn refresh_snapshot(&self, snap: MenuSnapshot) {
            let menu = build_win_menu(&snap, &self.dynamic_actions);
            self.tray.set_menu(Some(Box::new(menu)));
            let _ = self
                .tray
                .set_tooltip(Some(format!("MeshLink — {}", snap.status_line)));
        }

        pub fn set_visible(&self, visible: bool) {
            let _ = self.tray.set_visible(visible);
        }

        pub fn diagnose(&self, stage: &str) {
            eprintln!(
                "[meshlink] tray::diagnose({stage}): rect={:?}",
                self.tray.rect()
            );
        }
    }

    fn parse_win_menu_event(
        ev: &MenuEvent,
        dynamic_actions: &Arc<Mutex<Vec<TrayAction>>>,
    ) -> Option<TrayAction> {
        match ev.id.0.as_str() {
            ID_OPEN_HUB => Some(TrayAction::OpenHub),
            ID_OPEN_DEVICES => Some(TrayAction::OpenDevices),
            ID_PAIR_QR => Some(TrayAction::ShowQrPairing),
            ID_NOTIFS => Some(TrayAction::OpenNotifications),
            ID_MESSAGES => Some(TrayAction::OpenMessages),
            ID_CALLS => Some(TrayAction::OpenCallSms),
            ID_SCREEN => Some(TrayAction::OpenScreen),
            ID_FILES => Some(TrayAction::OpenFiles),
            ID_SETTINGS => Some(TrayAction::OpenSettings),
            ID_TOGGLE_PAUSE => Some(TrayAction::TogglePause),
            ID_RESTART => Some(TrayAction::Restart),
            ID_RETRY_STARTUP => Some(TrayAction::RetryStartup),
            ID_QUIT => Some(TrayAction::Quit),
            other => {
                let idx = other.strip_prefix(PREFIX_ACTION)?.parse::<usize>().ok()?;
                dynamic_actions.lock().ok()?.get(idx).cloned()
            }
        }
    }

    fn register_dyn(actions: &mut Vec<TrayAction>, action: TrayAction) -> MenuId {
        let idx = actions.len();
        actions.push(action);
        MenuId::new(format!("{PREFIX_ACTION}{idx}"))
    }

    fn build_win_menu(snap: &MenuSnapshot, dynamic_actions: &Arc<Mutex<Vec<TrayAction>>>) -> Menu {
        let menu = Menu::new();
        let mut dyn_vec = Vec::new();

        if snap.phase != MenuPhase::Ready {
            let _ = menu.append(&MenuItem::new(&snap.status_line, false, None));
            let _ = menu.append(&MenuItem::with_id(
                MenuId::new(ID_RETRY_STARTUP),
                "Retry Secure Storage Access",
                snap.phase == MenuPhase::StartupFailed,
                None,
            ));
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&MenuItem::with_id(
                MenuId::new(ID_QUIT),
                "Quit MeshLink",
                true,
                None,
            ));
            if let Ok(mut guard) = dynamic_actions.lock() {
                guard.clear();
            }
            return menu;
        }

        // 1. Open MeshLink Hub
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_OPEN_HUB),
            "Open MeshLink Hub",
            true,
            None,
        ));
        // 2. Mesh Network Status
        let _ = menu.append(&MenuItem::new(&snap.status_line, false, None));
        let _ = menu.append(&PredefinedMenuItem::separator());

        // 3. Connected Devices submenu
        let dev_sub = Submenu::new(
            format!(
                "Connected Devices ({} online / {} paired)",
                snap.online_count, snap.paired_count
            ),
            true,
        );
        if snap.devices.is_empty() {
            let _ = dev_sub.append(&MenuItem::new("No paired devices yet", false, None));
            let _ = dev_sub.append(&MenuItem::with_id(
                MenuId::new(ID_PAIR_QR),
                "Pair New Device…",
                true,
                None,
            ));
        } else {
            for dev in &snap.devices {
                let dot = if dev.online { "●" } else { "○" };
                let st = if dev.online {
                    match dev.battery_percent {
                        Some(b) => format!("Online · {b}%"),
                        None => "Online".to_string(),
                    }
                } else {
                    "Offline".to_string()
                };
                let one = Submenu::new(
                    format!("{dot} {} ({} · {st})", dev.name, dev.platform_label),
                    true,
                );
                let _ = one.append(&MenuItem::with_id(
                    MenuId::new(ID_OPEN_DEVICES),
                    "Open in Hub",
                    true,
                    None,
                ));
                let ring_id = register_dyn(&mut dyn_vec, TrayAction::RingPeer(dev.device_id));
                let _ = one.append(&MenuItem::with_id(ring_id, "Ring Device", dev.online, None));
                let disc_id = register_dyn(&mut dyn_vec, TrayAction::DisconnectPeer(dev.device_id));
                let _ = one.append(&MenuItem::with_id(disc_id, "Disconnect", dev.online, None));
                let _ = dev_sub.append(&one);
            }
        }
        let _ = menu.append(&dev_sub);
        let _ = menu.append(&PredefinedMenuItem::separator());

        // 4. Notifications
        let notif_label = if snap.notification_count > 0 {
            format!("Notifications ({})", snap.notification_count)
        } else {
            "Notifications".to_string()
        };
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_NOTIFS),
            notif_label,
            true,
            None,
        ));

        // 5. Messages & Calls
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_MESSAGES),
            "Messages",
            true,
            None,
        ));
        let calls_label = match &snap.call_badge {
            Some(b) => format!("Calls ({b})"),
            None => "Calls".to_string(),
        };
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_CALLS),
            calls_label,
            true,
            None,
        ));

        // 6. Screen Sharing
        let screen_label = match &snap.screen_badge {
            Some(b) => format!("Screen Sharing ({b})"),
            None => "Screen Sharing".to_string(),
        };
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_SCREEN),
            screen_label,
            true,
            None,
        ));

        // 7. File Transfers
        let files_label = if snap.active_transfer_count > 0 {
            format!("File Transfers ({} active)", snap.active_transfer_count)
        } else {
            "File Transfers".to_string()
        };
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_FILES),
            files_label,
            true,
            None,
        ));

        // 8. Settings
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_SETTINGS),
            "Settings",
            true,
            None,
        ));
        let _ = menu.append(&PredefinedMenuItem::separator());

        // 9. Pause / Resume Connections
        let pause_label = if snap.paused {
            "Resume Connections"
        } else {
            "Pause Connections"
        };
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_TOGGLE_PAUSE),
            pause_label,
            true,
            None,
        ));

        // 10. Restart MeshLink
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_RESTART),
            "Restart MeshLink",
            true,
            None,
        ));

        // 11. Quit MeshLink
        let _ = menu.append(&MenuItem::with_id(
            MenuId::new(ID_QUIT),
            "Quit MeshLink",
            true,
            None,
        ));

        if let Ok(mut guard) = dynamic_actions.lock() {
            *guard = dyn_vec;
        }
        menu
    }

    fn build_win_icon() -> Result<Icon, String> {
        let size = 44usize;
        let mut rgba = vec![0u8; size * size * 4];
        let nodes = [(11.0f32, 11.0f32), (32.0, 11.0), (11.0, 32.0), (32.0, 32.0)];
        let edges = [
            ((11.0f32, 11.0f32), (32.0f32, 11.0f32)),
            ((11.0, 32.0), (32.0, 32.0)),
            ((11.0, 11.0), (11.0, 32.0)),
            ((32.0, 11.0), (32.0, 32.0)),
            ((11.0, 11.0), (32.0, 32.0)),
        ];
        // MeshLink Liquid Glass brand blue (#0A84FF) with smooth 1-px anti-aliasing.
        let (r, g, b) = (10u8, 132u8, 255u8);
        let seg_dist = |px: f32, py: f32, (ax, ay): (f32, f32), (bx, by): (f32, f32)| -> f32 {
            let (vx, vy) = (bx - ax, by - ay);
            let t = (((px - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
            ((px - (ax + t * vx)).powi(2) + (py - (ay + t * vy)).powi(2)).sqrt()
        };
        for y in 0..size {
            for x in 0..size {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let d_node = nodes
                    .iter()
                    .map(|&(nx, ny)| ((px - nx).powi(2) + (py - ny).powi(2)).sqrt() - 5.2)
                    .fold(f32::INFINITY, f32::min);
                let d_edge = edges
                    .iter()
                    .map(|&(a, b_pt)| seg_dist(px, py, a, b_pt) - 1.7)
                    .fold(f32::INFINITY, f32::min);
                let d = d_node.min(d_edge);
                let alpha = (0.5 - d).clamp(0.0, 1.0);
                if alpha > 0.0 {
                    let idx = (y * size + x) * 4;
                    rgba[idx] = r;
                    rgba[idx + 1] = g;
                    rgba[idx + 2] = b;
                    rgba[idx + 3] = (alpha * 255.0).round() as u8;
                }
            }
        }
        Icon::from_rgba(rgba, size as u32, size as u32).map_err(|e| format!("icon rgba: {e}"))
    }
}

#[cfg(target_os = "windows")]
pub use win_tray::TrayController;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub struct TrayController;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl TrayController {
    pub fn new(
        _snapshot: MenuSnapshot,
        _visible: bool,
        _on_action: Arc<dyn Fn(TrayAction) + Send + Sync + 'static>,
    ) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn refresh(&self, _state: &AppState) {}

    pub fn refresh_snapshot(&self, _snapshot: MenuSnapshot) {}

    pub fn set_visible(&self, _visible: bool) {}

    pub fn diagnose(&self, _stage: &str) {}
}
