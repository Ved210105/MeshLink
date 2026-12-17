//! OS-specific adapters (only place in `desktop-agent` where `unsafe` is allowed; AGENTS.md §4).

use std::path::PathBuf;

use meshlink_crypto::SecretStore;
use meshlink_proto::chunk::sha256;
use meshlink_proto::msg::{ImageFormat, Platform};

pub mod gl;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

/// Normalized clipboard item captured from or written to the OS clipboard.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows")),
    expect(dead_code, reason = "native adapters only run on macOS and Windows")
)]
pub enum ClipboardContent {
    Text(String),
    Image { format: ImageFormat, bytes: Vec<u8> },
}

impl ClipboardContent {
    pub fn sha256(&self) -> [u8; 32] {
        match self {
            ClipboardContent::Text(s) => sha256(s.as_bytes()),
            ClipboardContent::Image { bytes, .. } => sha256(bytes),
        }
    }
}

/// Platform clipboard writer + event/change-driven listener.
pub trait ClipboardBackend: Send + Sync {
    /// Write text to the OS clipboard with our echo-suppression origin marker.
    fn write_text(&self, text: &str) -> Result<(), String>;
    /// Write PNG bytes (and platform compatibility formats like TIFF/DIBV5) with our origin marker.
    fn write_png(&self, png_bytes: &[u8]) -> Result<(), String>;
    /// Read current non-private clipboard content for explicit user "Send Clipboard Now".
    fn read_current(&self) -> Option<ClipboardContent>;
    /// Start listening for local clipboard changes and invoke `on_change` for each non-private,
    /// non-echo change.
    fn start_listener(
        &self,
        on_change: Box<dyn Fn(ClipboardContent) + Send + 'static>,
    ) -> Result<(), String>;
}

/// Construct the OS secure secret store (Keychain on macOS, DPAPI on Windows).
pub fn secret_store() -> Box<dyn SecretStore> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::keychain::KeychainStore::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::dpapi::DpapiStore::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(meshlink_crypto::MemorySecretStore::new())
    }
}

/// Construct the native clipboard backend for the current OS.
pub fn clipboard_backend() -> Box<dyn ClipboardBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::clipboard::MacClipboard::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::clipboard::WinClipboard::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Box::new(NoopClipboard)
    }
}

/// Bring the app to the foreground when opening the popup window (needed for `LSUIElement` apps
/// on macOS).
pub fn activate_app() {
    #[cfg(target_os = "macos")]
    macos::app::activate_app();
}

/// Bring the Hub window to the user's current desktop Space and focus it (macOS); other OSes
/// only need winit's focus request.
pub fn bring_window_forward(window: &winit::window::Window) {
    #[cfg(target_os = "macos")]
    macos::app::bring_window_to_active_space(window);
    window.focus_window();
}

/// Toggle macOS Dock icon visibility (`Regular` vs `Accessory`). No-op on other OSes.
pub fn set_show_in_dock(show: bool) {
    #[cfg(target_os = "macos")]
    macos::app::set_show_in_dock(show);
    #[cfg(not(target_os = "macos"))]
    let _ = show;
}

/// Detect whether the host OS currently prefers dark mode.
pub fn system_prefers_dark() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::app::system_prefers_dark()
    }
    #[cfg(target_os = "windows")]
    {
        windows::system_prefers_dark()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        true
    }
}

/// Whether the OS asks apps to reduce motion (macOS *Reduce motion*, Windows *Animation effects*).
pub fn prefers_reduced_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::app::prefers_reduced_motion()
    }
    #[cfg(target_os = "windows")]
    {
        windows::prefers_reduced_motion()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Turn on behind-window blur for a transparent Hub window. Returns `true` when glass is active.
pub fn enable_window_blur(window: &winit::window::Window) -> bool {
    #[cfg(target_os = "macos")]
    {
        window.set_blur(true);
        true
    }
    #[cfg(target_os = "windows")]
    {
        windows::enable_window_blur(window)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = window;
        false
    }
}

/// Match the native title bar to the Hub theme (Windows 11: immersive dark mode + caption color).
pub fn apply_window_appearance(window: &winit::window::Window, dark: bool, caption: egui::Color32) {
    #[cfg(target_os = "windows")]
    {
        windows::apply_window_appearance(window, dark, caption);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, dark, caption);
    }
}

/// Open a native multi-file picker dialog.
pub fn pick_files() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        macos::app::pick_files()
    }
    #[cfg(target_os = "windows")]
    {
        windows::pick_files()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}

/// Keeps the native notification delegate registered (macOS); no-op elsewhere.
#[cfg(target_os = "macos")]
pub type NotifyGuard = macos::notify::NotifyGuard;
#[cfg(not(target_os = "macos"))]
pub struct NotifyGuard;

/// Register for native notifications and ask for permission once. `on_click` runs when the user
/// clicks a MeshLink banner (any thread).
pub fn init_notifications(on_click: Box<dyn Fn() + Send + Sync>) -> Option<NotifyGuard> {
    #[cfg(target_os = "macos")]
    {
        macos::notify::init(on_click)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_click;
        None
    }
}

/// Human-readable native notification permission state for Settings (`None` = not applicable).
pub fn notification_permission_label() -> Option<&'static str> {
    #[cfg(target_os = "macos")]
    {
        use macos::notify::NotifyAuth;
        Some(match macos::notify::auth_state() {
            NotifyAuth::Granted => "Allowed",
            NotifyAuth::Denied => {
                "Not allowed — enable MeshLink in System Settings > Notifications"
            }
            NotifyAuth::Pending => "Waiting for your answer to the macOS permission prompt",
            NotifyAuth::Unbundled => "Basic banners (run MeshLink.app for app icons)",
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// A mirrored phone notification: "App · Device" title plus the source app's icon (macOS).
pub fn post_app_notification(
    title: &str,
    subtitle: &str,
    body: &str,
    id: &str,
    thread: &str,
    icon_png: Option<&[u8]>,
) {
    #[cfg(target_os = "macos")]
    {
        let banner = macos::notify::Banner {
            title,
            subtitle,
            body,
            id: Some(id),
            thread: Some(thread),
            icon_png,
        };
        if !macos::notify::post(&banner) {
            macos::app::post_os_notification(title, subtitle, body);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (id, thread, icon_png);
        post_os_notification(title, subtitle, body);
    }
}

/// Withdraw a previously posted [`post_app_notification`] banner (dismiss sync).
pub fn withdraw_app_notification(id: &str) {
    #[cfg(target_os = "macos")]
    macos::notify::remove(id);
    #[cfg(not(target_os = "macos"))]
    let _ = id;
}

/// Display a native OS desktop notification (non-blocking).
pub fn post_os_notification(title: &str, subtitle: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let banner = macos::notify::Banner {
            title,
            subtitle,
            body,
            id: None,
            thread: None,
            icon_png: None,
        };
        if !macos::notify::post(&banner) {
            macos::app::post_os_notification(title, subtitle, body);
        }
    }
    #[cfg(target_os = "windows")]
    windows::post_os_notification(title, subtitle, body);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (title, subtitle, body);
}

/// Check Screen Recording permission status on macOS (`Some(true/false)`), or `None` on other OSes.
pub fn screen_capture_permission_granted() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        Some(macos::app::screen_capture_permission_granted())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Open a relevant OS settings pane (`"screen"`, `"notifications"`, `"bluetooth"`, `"login"`).
pub fn open_system_settings_pane(pane: &str) {
    #[cfg(target_os = "macos")]
    macos::app::open_system_settings_pane(pane);
    #[cfg(target_os = "windows")]
    windows::open_system_settings_pane(pane);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = pane;
}

/// Guard keeping the OS reopen-application listener registered (macOS Finder/Spotlight relaunch).
pub struct ReopenGuard {
    #[cfg(target_os = "macos")]
    _inner: Option<macos::app::ReopenGuard>,
}

/// Register a callback invoked when the user re-opens the app bundle while it is already running.
pub fn install_reopen_handler(on_reopen: Box<dyn Fn()>) -> ReopenGuard {
    #[cfg(target_os = "macos")]
    {
        ReopenGuard {
            _inner: macos::app::install_reopen_handler(on_reopen),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_reopen;
        ReopenGuard {}
    }
}

/// Guard keeping the OS wake-from-sleep observer registered (macOS `NSWorkspaceDidWakeNotification`).
pub struct WakeGuard {
    #[cfg(target_os = "macos")]
    _inner: Option<macos::app::WakeGuard>,
}

/// Register a callback invoked when the computer wakes from sleep so the engine probes peers immediately.
pub fn install_wake_observer(on_wake: Box<dyn Fn()>) -> WakeGuard {
    #[cfg(target_os = "macos")]
    {
        WakeGuard {
            _inner: macos::app::install_wake_observer(on_wake),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_wake;
        WakeGuard {}
    }
}

/// Play one short system alert tone (used by Find My Device ring and incoming call alerts).
pub fn play_alert_sound() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("afplay")
            .arg("/System/Library/Sounds/Ping.aiff")
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        windows::play_alert_sound();
    }
}

pub fn local_platform() -> Platform {
    #[cfg(target_os = "macos")]
    {
        Platform::MacOs
    }
    #[cfg(target_os = "windows")]
    {
        Platform::Windows
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Platform::Unknown(0)
    }
}

pub fn device_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::env::var("USER").map(|u| format!("{u}'s Mac")))
        .unwrap_or_else(|_| "MeshLink Desktop".into())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
struct NoopClipboard;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
impl ClipboardBackend for NoopClipboard {
    fn write_text(&self, _text: &str) -> Result<(), String> {
        Ok(())
    }
    fn write_png(&self, _png_bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn read_current(&self) -> Option<ClipboardContent> {
        None
    }
    fn start_listener(
        &self,
        _on_change: Box<dyn Fn(ClipboardContent) + Send + 'static>,
    ) -> Result<(), String> {
        Ok(())
    }
}
