//! macOS application lifecycle, Dock visibility, sleep/wake observer, system theme,
//! file picker, notifications, and permissions helpers.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AllocAnyThread, DeclaredClass};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSOpenPanel, NSWorkspace,
    NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{MainThreadMarker, NSAppleEventManager, NSObject};

const K_CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const K_AE_REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");
/// `NSModalResponseOK` = 1 in AppKit (`NSApplication.h`).
const NS_MODAL_RESPONSE_OK: isize = 1;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
}

struct ReopenIvars {
    on_reopen: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: `ReopenHandler` inherits directly from `NSObject` and holds only a boxed Rust
    // callback invoked on the AppKit main thread.
    #[unsafe(super(NSObject))]
    #[name = "MeshLinkReopenHandler"]
    #[ivars = ReopenIvars]
    struct ReopenHandler;

    impl ReopenHandler {
        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: *const AnyObject, _reply: *const AnyObject) {
            (self.ivars().on_reopen)();
        }
    }
);

/// Opaque guard keeping the macOS reopen Apple Event handler registered.
pub struct ReopenGuard {
    _handler: Retained<ReopenHandler>,
}

impl Drop for ReopenGuard {
    fn drop(&mut self) {
        // SAFETY: `NSAppleEventManager` is a thread-safe singleton; removing the handler we
        // registered ensures no dangling target pointer remains after shutdown.
        unsafe {
            let mgr = NSAppleEventManager::sharedAppleEventManager();
            let _: () = msg_send![
                &mgr,
                removeEventHandlerForEventClass: K_CORE_EVENT_CLASS,
                andEventID: K_AE_REOPEN_APPLICATION
            ];
        }
    }
}

struct WakeIvars {
    on_wake: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: `WakeObserver` inherits directly from `NSObject` and holds a Rust callback invoked
    // by `NSWorkspace`'s notification center on wake from sleep.
    #[unsafe(super(NSObject))]
    #[name = "MeshLinkWakeObserver"]
    #[ivars = WakeIvars]
    struct WakeObserver;

    impl WakeObserver {
        #[unsafe(method(handleDidWake:))]
        fn handle_did_wake(&self, _notification: *const AnyObject) {
            (self.ivars().on_wake)();
        }
    }
);

/// Opaque guard keeping the `NSWorkspaceDidWakeNotification` observer registered.
pub struct WakeGuard {
    observer: Retained<WakeObserver>,
}

impl Drop for WakeGuard {
    fn drop(&mut self) {
        // SAFETY: Unregistering our observer from `NSWorkspace.sharedWorkspace.notificationCenter`
        // prevents dangling references after shutdown.
        unsafe {
            let ws = NSWorkspace::sharedWorkspace();
            let nc = ws.notificationCenter();
            let obj: &AnyObject = &self.observer;
            nc.removeObserver(obj);
        }
    }
}

/// Bring this menu-bar accessory app to the foreground so its Hub window appears on top of
/// whichever app the user was using. Must be called on the main thread.
pub fn activate_app() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    app.activate();
}

/// Bring the Hub window to the Space the user is on and make it key.
///
/// MeshLink is a menu-bar (`LSUIElement`) app, so its window has no Dock icon to pull it across
/// Spaces. `MoveToActiveSpace` makes AppKit move the window to the current Space whenever it is
/// ordered front, instead of switching the user to wherever the window was created.
pub fn bring_window_to_active_space(window: &winit::window::Window) {
    use objc2_app_kit::{NSView, NSWindowCollectionBehavior};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if MainThreadMarker::new().is_none() {
        return;
    }
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return;
    };
    // SAFETY: `ns_view` is the content NSView of the live winit window, which outlives this call;
    // we are on the main thread (checked above), as AppKit requires.
    let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    let Some(ns_window) = view.window() else {
        return;
    };
    let behavior = ns_window.collectionBehavior();
    if !behavior.contains(NSWindowCollectionBehavior::MoveToActiveSpace) {
        ns_window.setCollectionBehavior(behavior | NSWindowCollectionBehavior::MoveToActiveSpace);
    }
    ns_window.makeKeyAndOrderFront(None);
}

/// Toggle macOS Dock icon visibility (`Regular` = visible in Dock + Cmd-Tab, `Accessory` = menu bar only).
pub fn set_show_in_dock(show: bool) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if show {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    let _ = app.setActivationPolicy(policy);
    if show {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Return the current `NSApplicationActivationPolicy` raw value (0=Regular, 1=Accessory, 2=Prohibited).
pub fn activation_policy_raw() -> isize {
    let Some(mtm) = MainThreadMarker::new() else {
        return -1;
    };
    let app = NSApplication::sharedApplication(mtm);
    app.activationPolicy().0
}

/// Detect whether macOS is currently using Dark appearance (`NSApp.effectiveAppearance`).
pub fn system_prefers_dark() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    let app = NSApplication::sharedApplication(mtm);
    let appearance = app.effectiveAppearance();
    let name = appearance.name().to_string();
    name.contains("Dark")
}

/// `NSWorkspace.accessibilityDisplayShouldReduceMotion` (System Settings › Accessibility › Display).
pub fn prefers_reduced_motion() -> bool {
    let ws = NSWorkspace::sharedWorkspace();
    ws.accessibilityDisplayShouldReduceMotion()
}

/// Register for macOS `kAEReopenApplication` (`'aevt'/'rapp'`) events so double-clicking
/// `MeshLink.app` in Finder/Applications/Spotlight opens the Hub window. Must be called on the
/// main thread; keep the returned guard alive for the lifetime of the app.
pub fn install_reopen_handler(on_reopen: Box<dyn Fn()>) -> Option<ReopenGuard> {
    let _mtm = MainThreadMarker::new()?;
    let alloc = ReopenHandler::alloc().set_ivars(ReopenIvars { on_reopen });
    // SAFETY: `init` on a direct `NSObject` subclass returns a valid initialized instance.
    let handler: Retained<ReopenHandler> = unsafe { msg_send![super(alloc), init] };
    // SAFETY: `handler` implements `handleReopen:withReplyEvent:` and stays retained by the
    // returned `ReopenGuard` until unregistered in `Drop`.
    unsafe {
        let mgr = NSAppleEventManager::sharedAppleEventManager();
        let target: &AnyObject = &handler;
        let _: () = msg_send![
            &mgr,
            setEventHandler: target,
            andSelector: sel!(handleReopen:withReplyEvent:),
            forEventClass: K_CORE_EVENT_CLASS,
            andEventID: K_AE_REOPEN_APPLICATION
        ];
    }
    Some(ReopenGuard { _handler: handler })
}

/// Observe `NSWorkspaceDidWakeNotification` so the mesh engine immediately probes peers after
/// macOS wakes from sleep. Keep the returned guard alive for the lifetime of the app.
pub fn install_wake_observer(on_wake: Box<dyn Fn()>) -> Option<WakeGuard> {
    let _mtm = MainThreadMarker::new()?;
    let alloc = WakeObserver::alloc().set_ivars(WakeIvars { on_wake });
    // SAFETY: `init` on a direct `NSObject` subclass returns a valid initialized instance.
    let observer: Retained<WakeObserver> = unsafe { msg_send![super(alloc), init] };
    // SAFETY: `observer` implements `handleDidWake:` and stays retained by `WakeGuard` until
    // unregistered in `Drop`.
    unsafe {
        let ws = NSWorkspace::sharedWorkspace();
        let nc = ws.notificationCenter();
        let obj: &AnyObject = &observer;
        nc.addObserver_selector_name_object(
            obj,
            sel!(handleDidWake:),
            Some(NSWorkspaceDidWakeNotification),
            None,
        );
    }
    Some(WakeGuard { observer })
}

/// Open a native macOS file picker (`NSOpenPanel`) allowing multiple file selection.
pub fn pick_files() -> Vec<PathBuf> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setAllowsMultipleSelection(true);
    if panel.runModal() != NS_MODAL_RESPONSE_OK {
        return Vec::new();
    }
    let urls = panel.URLs();
    let mut paths = Vec::new();
    for url in urls.iter() {
        if let Some(path) = url.path() {
            let p = PathBuf::from(path.to_string());
            if p.is_file() {
                paths.push(p);
            }
        }
    }
    paths
}

/// Spawn a short-lived helper command and reap it asynchronously so macOS never accumulates
/// `<defunct>` zombie child processes over multi-day uptime.
fn spawn_and_reap(mut cmd: std::process::Command) {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Ok(mut child) = cmd.spawn() {
        let _ = std::thread::Builder::new()
            .name("meshlink-reap".into())
            .spawn(move || {
                let _ = child.wait();
            });
    }
}

/// Post a native macOS desktop notification via `osascript` using `argv` (injection-safe,
/// non-blocking child spawn with background reaping, zero idle memory).
pub fn post_os_notification(title: &str, subtitle: &str, body: &str) {
    let script = "on run argv\n\
        set bodyText to item 1 of argv\n\
        set titleText to item 2 of argv\n\
        set subtitleText to item 3 of argv\n\
        display notification bodyText with title titleText subtitle subtitleText\n\
        end run";
    let mut cmd = std::process::Command::new("osascript");
    cmd.arg("-e")
        .arg(script)
        .arg("--")
        .arg(body)
        .arg(title)
        .arg(subtitle);
    spawn_and_reap(cmd);
}

/// Check without prompting whether macOS Screen Recording permission has been granted.
pub fn screen_capture_permission_granted() -> bool {
    // SAFETY: `CGPreflightScreenCaptureAccess` is a pure read-only CoreGraphics query taking no pointers.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Open a specific macOS System Settings privacy/settings pane.
pub fn open_system_settings_pane(pane: &str) {
    let url = match pane {
        "screen" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        "notifications" => "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
        "bluetooth" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth",
        "bluetooth_pair" => "x-apple.systempreferences:com.apple.BluetoothSettings",
        "login" => "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        // "Menu Bar" pane (formerly Control Center) holds the per-app "Allow in the Menu Bar" list.
        "menubar" => "x-apple.systempreferences:com.apple.ControlCenter-Settings.extension",
        _ => "x-apple.systempreferences:com.apple.preference.security",
    };
    let mut cmd = std::process::Command::new("open");
    cmd.arg(url);
    spawn_and_reap(cmd);
}
