//! Pure native AppKit macOS menu-bar status item (`NSStatusBar` + `NSStatusItem` + `NSMenu`).
//!
//! Replaces `tray-icon` on macOS (which failed on macOS 27 Tahoe because it set image size and
//! template flags after `button.setImage:` and inserted a zero-height layer-backed subview).
//!
//! - Uses an SF Symbol template image (`circle.grid.2x2.fill` → `network` → 36×36 RGBA PNG fallback)
//!   with `setTemplate(true)` and `setSize(18×18)` applied **before** `button.setImage(Some(&img))`.
//! - Left-click opens & focuses the MeshLink Hub window.
//! - Right-click (or Control+left-click) dynamically builds and pops up the 11-item native `NSMenu`
//!   via `status_item.popUpStatusItemMenu(&menu)`.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AnyThread, DeclaredClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSCellImagePosition, NSControlStateValueOff, NSControlStateValueOn, NSEventMask,
    NSEventModifierFlags, NSEventType, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength,
};
use objc2_foundation::{ns_string, MainThreadMarker, NSData, NSObject, NSSize, NSString};

use crate::tray::{MenuPhase, MenuSnapshot, TrayAction};

struct MenuBarShared {
    status_item: Retained<NSStatusItem>,
    snapshot: MenuSnapshot,
    actions: Vec<TrayAction>,
    on_action: Box<dyn Fn(TrayAction)>,
}

struct TargetIvars {
    shared: Rc<RefCell<MenuBarShared>>,
}

define_class!(
    // SAFETY: `MenuBarTarget` inherits directly from `NSObject`, is `MainThreadOnly` (all AppKit
    // status item and menu callbacks execute on the main thread), and only holds an `Rc<RefCell<_>>`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MeshLinkMenuBarTarget"]
    #[ivars = TargetIvars]
    struct MenuBarTarget;

    impl MenuBarTarget {
        #[unsafe(method(statusItemClicked:))]
        fn status_item_clicked(&self, _sender: *const AnyObject) {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let app = NSApplication::sharedApplication(mtm);
            // While starting up there is no Hub to open yet: every click shows the status menu,
            // which explains what MeshLink is waiting for (e.g. the Keychain prompt).
            let starting = self.ivars().shared.borrow().snapshot.phase != MenuPhase::Ready;
            let is_context_click = starting || app.currentEvent().is_some_and(|ev| {
                let ty = ev.r#type();
                let flags = ev.modifierFlags();
                ty == NSEventType::RightMouseUp
                    || ty == NSEventType::RightMouseDown
                    || flags.contains(NSEventModifierFlags::Control)
            });

            if is_context_click {
                // Build menu and release RefCell borrow BEFORE calling `popUpStatusItemMenu`,
                // because AppKit runs a nested tracking loop that invokes `menuItemClicked:`.
                let (status_item, menu) = {
                    let mut guard = self.ivars().shared.borrow_mut();
                    guard.actions.clear();
                    let snapshot = guard.snapshot.clone();
                    let menu = build_native_menu(mtm, self, &snapshot, &mut guard.actions);
                    (guard.status_item.clone(), menu)
                };
                #[allow(deprecated)]
                status_item.popUpStatusItemMenu(&menu);
            } else {
                // Invoke callback outside borrow so re-entrant refresh/set_visible never panics.
                self.dispatch_action(TrayAction::OpenHub);
            }
        }

        #[unsafe(method(menuItemClicked:))]
        fn menu_item_clicked(&self, sender: &NSMenuItem) {
            let tag = sender.tag();
            if tag < 0 {
                return;
            }
            let action = {
                let guard = self.ivars().shared.borrow();
                guard.actions.get(tag as usize).cloned()
            };
            if let Some(act) = action {
                self.dispatch_action(act);
            }
        }
    }
);

impl MenuBarTarget {
    fn dispatch_action(&self, action: TrayAction) {
        // Borrow immutably only to invoke `on_action`; `on_action` pushes to `EventLoopProxy`
        // (never mutates `MenuBarShared` synchronously).
        let guard = self.ivars().shared.borrow();
        (guard.on_action)(action);
    }
}

/// Pure AppKit macOS menu-bar controller.
pub struct MacMenuBar {
    shared: Rc<RefCell<MenuBarShared>>,
    _target: Retained<MenuBarTarget>,
}

impl MacMenuBar {
    pub fn new(
        snapshot: MenuSnapshot,
        visible: bool,
        on_action: Box<dyn Fn(TrayAction)>,
    ) -> Result<Self, String> {
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| "MacMenuBar must be created on the main thread".to_string())?;

        let status_bar = NSStatusBar::systemStatusBar();
        let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
        status_item.setAutosaveName(Some(ns_string!("dev.meshlink.statusitem")));

        let icon = match load_template_icon() {
            Ok(img) => img,
            Err(e) => {
                status_bar.removeStatusItem(&status_item);
                return Err(e);
            }
        };
        // CRITICAL for macOS 27 Tahoe: configure template + point size BEFORE calling `button.setImage`.
        icon.setTemplate(true);
        icon.setSize(NSSize::new(18.0, 18.0));

        let shared = Rc::new(RefCell::new(MenuBarShared {
            status_item: status_item.clone(),
            snapshot: snapshot.clone(),
            actions: Vec::new(),
            on_action,
        }));

        let alloc = mtm.alloc::<MenuBarTarget>().set_ivars(TargetIvars {
            shared: Rc::clone(&shared),
        });
        // SAFETY: `init` on a direct `NSObject` subclass returns a valid initialized instance.
        let target: Retained<MenuBarTarget> = unsafe { msg_send![super(alloc), init] };

        let Some(button) = status_item.button(mtm) else {
            status_bar.removeStatusItem(&status_item);
            return Err("NSStatusItem has no NSStatusBarButton".to_string());
        };
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        button.setImage(Some(&icon));
        let tooltip = NSString::from_str(&format!("MeshLink — {}", snapshot.status_line));
        button.setToolTip(Some(&tooltip));
        let _ = button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        // SAFETY: `target` implements `statusItemClicked:` and stays retained by `MacMenuBar`
        // until `Drop` removes the status item.
        unsafe {
            let target_obj: &AnyObject = &target;
            button.setTarget(Some(target_obj));
            button.setAction(Some(sel!(statusItemClicked:)));
        }

        status_item.setVisible(visible);

        let bar = Self {
            shared,
            _target: target,
        };
        bar.diagnose("startup");
        Ok(bar)
    }

    /// Update the live snapshot used for the tooltip and the next right-click menu popup.
    pub fn refresh(&self, snapshot: MenuSnapshot) {
        let status_line = snapshot.status_line.clone();
        let status_item = {
            let mut guard = self.shared.borrow_mut();
            guard.snapshot = snapshot;
            guard.status_item.clone()
        };
        if let Some(mtm) = MainThreadMarker::new() {
            if let Some(button) = status_item.button(mtm) {
                let tooltip = NSString::from_str(&format!("MeshLink — {status_line}"));
                button.setToolTip(Some(&tooltip));
            }
        }
    }

    /// Show or hide the macOS menu-bar status item (wired to Settings "Show Menu Bar Icon").
    pub fn set_visible(&self, visible: bool) {
        let status_item = self.shared.borrow().status_item.clone();
        status_item.setVisible(visible);
        self.diagnose(if visible {
            "set_visible(true)"
        } else {
            "set_visible(false)"
        });
    }

    /// Log empirical AppKit status-item geometry & visibility diagnostics to stderr.
    pub fn diagnose(&self, stage: &str) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let status_item = self.shared.borrow().status_item.clone();
        let item_visible = status_item.isVisible();
        let policy = super::app::activation_policy_raw();
        let (btn_frame, win_frame, win_visible) = match status_item.button(mtm) {
            Some(button) => {
                let bf = button.frame();
                let (wf, wv) = match button.window() {
                    Some(w) => {
                        let r = w.frame();
                        (
                            format!(
                                "({:.1},{:.1} {:.1}x{:.1})",
                                r.origin.x, r.origin.y, r.size.width, r.size.height
                            ),
                            w.isVisible(),
                        )
                    }
                    None => ("none".to_string(), false),
                };
                (
                    format!(
                        "({:.1},{:.1} {:.1}x{:.1})",
                        bf.origin.x, bf.origin.y, bf.size.width, bf.size.height
                    ),
                    wf,
                    wv,
                )
            }
            None => ("none".to_string(), "none".to_string(), false),
        };
        eprintln!(
            "[meshlink] menubar::diagnose({stage}): isVisible={item_visible} \
             button.frame={btn_frame} window.frame={win_frame} window.isVisible={win_visible} \
             activationPolicy={policy}"
        );
    }
}

impl Drop for MacMenuBar {
    fn drop(&mut self) {
        let status_item = self.shared.borrow().status_item.clone();
        let status_bar = NSStatusBar::systemStatusBar();
        status_bar.removeStatusItem(&status_item);
    }
}

fn load_template_icon() -> Result<Retained<NSImage>, String> {
    if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("circle.grid.2x2.fill"),
        Some(ns_string!("MeshLink")),
    ) {
        return Ok(img);
    }
    if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        ns_string!("network"),
        Some(ns_string!("MeshLink")),
    ) {
        return Ok(img);
    }
    build_fallback_template_image()
}

/// Crisp 36×36 (@2x 18pt) monochrome template PNG fallback if SF Symbols are unavailable.
fn build_fallback_template_image() -> Result<Retained<NSImage>, String> {
    let size = 36u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let nodes = [(9i32, 9i32), (26, 9), (9, 26), (26, 26)];
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let on_node = nodes
                .iter()
                .any(|&(nx, ny)| (x - nx).pow(2) + (y - ny).pow(2) <= 25);
            let on_edge = ((y - 9).abs() <= 1 || (y - 26).abs() <= 1) && (9..=26).contains(&x)
                || ((x - 9).abs() <= 1 || (x - 26).abs() <= 1) && (9..=26).contains(&y)
                || ((x - y).abs() <= 1 && (9..=26).contains(&x));
            if on_node || on_edge {
                let idx = (y as usize * size as usize + x as usize) * 4;
                rgba[idx] = 0;
                rgba[idx + 1] = 0;
                rgba[idx + 2] = 0;
                rgba[idx + 3] = 255;
            }
        }
    }
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc
            .write_header()
            .map_err(|e| format!("fallback icon png header: {e}"))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| format!("fallback icon png data: {e}"))?;
    }
    let ns_data = NSData::with_bytes(&png_bytes);
    NSImage::initWithData(NSImage::alloc(), &ns_data)
        .ok_or_else(|| "NSImage::initWithData failed for fallback template icon".to_string())
}

fn add_action_item(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    target: &MenuBarTarget,
    title: &str,
    enabled: bool,
    action: TrayAction,
    actions: &mut Vec<TrayAction>,
) {
    let idx = actions.len();
    actions.push(action);
    let ns_title = NSString::from_str(title);
    let empty = ns_string!("");
    // SAFETY: `target` is a live `MenuBarTarget` implementing `menuItemClicked:`.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &ns_title,
            if enabled {
                Some(sel!(menuItemClicked:))
            } else {
                None
            },
            empty,
        )
    };
    if enabled {
        // SAFETY: `target` stays alive for the lifetime of `MacMenuBar`.
        unsafe {
            let target_obj: &AnyObject = target;
            item.setTarget(Some(target_obj));
        }
    }
    item.setTag(idx as isize);
    item.setEnabled(enabled);
    menu.addItem(&item);
}

fn add_label_item(mtm: MainThreadMarker, menu: &NSMenu, title: &str) {
    let ns_title = NSString::from_str(title);
    let empty = ns_string!("");
    // SAFETY: `action = None` creates a non-clickable informational status row.
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &ns_title,
            None,
            empty,
        )
    };
    item.setEnabled(false);
    menu.addItem(&item);
}

fn add_check_item(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    target: &MenuBarTarget,
    title: &str,
    checked: bool,
    action: TrayAction,
    actions: &mut Vec<TrayAction>,
) {
    add_action_item(mtm, menu, target, title, true, action, actions);
    if let Some(item) = menu.itemAtIndex(menu.numberOfItems() - 1) {
        item.setState(if checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
    }
}

/// Menu while the identity key is still being read from Keychain (or after that failed).
fn build_startup_menu(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    target: &MenuBarTarget,
    snap: &MenuSnapshot,
    actions: &mut Vec<TrayAction>,
) {
    add_label_item(mtm, menu, &snap.status_line);
    let failed = snap.phase == MenuPhase::StartupFailed;
    if failed {
        add_label_item(mtm, menu, "Choose Retry, then click “Always Allow”");
        add_label_item(mtm, menu, "in the macOS prompt about “meshlink-agent”.");
    } else {
        add_label_item(mtm, menu, "If macOS asks about “meshlink-agent”, click");
        add_label_item(
            mtm,
            menu,
            "“Always Allow” (the prompt may be behind windows).",
        );
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action_item(
        mtm,
        menu,
        target,
        "Retry Keychain Access",
        failed,
        TrayAction::RetryStartup,
        actions,
    );
    add_check_item(
        mtm,
        menu,
        target,
        "Show MeshLink in Dock",
        snap.show_in_dock,
        TrayAction::ToggleDockIcon,
        actions,
    );
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add_action_item(
        mtm,
        menu,
        target,
        "Quit MeshLink",
        true,
        TrayAction::Quit,
        actions,
    );
}

fn build_native_menu(
    mtm: MainThreadMarker,
    target: &MenuBarTarget,
    snap: &MenuSnapshot,
    actions: &mut Vec<TrayAction>,
) -> Retained<NSMenu> {
    let menu = NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), ns_string!("MeshLink"));
    menu.setAutoenablesItems(false);

    if snap.phase != MenuPhase::Ready {
        build_startup_menu(mtm, &menu, target, snap, actions);
        return menu;
    }

    // 1. Open MeshLink Hub
    add_action_item(
        mtm,
        &menu,
        target,
        "Open MeshLink Hub",
        true,
        TrayAction::OpenHub,
        actions,
    );

    // 2. Mesh Network Status (live label)
    add_label_item(mtm, &menu, &snap.status_line);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // 3. Connected Devices submenu
    let devices_title = format!(
        "Connected Devices ({} online / {} paired)",
        snap.online_count, snap.paired_count
    );
    let devices_root_item = {
        let ns_title = NSString::from_str(&devices_title);
        // SAFETY: Submenu carrier item with no direct selector.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc::<NSMenuItem>(),
                &ns_title,
                None,
                ns_string!(""),
            )
        }
    };
    let devices_menu = NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), ns_string!("Devices"));
    devices_menu.setAutoenablesItems(false);
    if snap.devices.is_empty() {
        add_label_item(mtm, &devices_menu, "No paired devices yet");
        add_action_item(
            mtm,
            &devices_menu,
            target,
            "Pair New Device…",
            true,
            TrayAction::ShowQrPairing,
            actions,
        );
    } else {
        for dev in &snap.devices {
            let dot = if dev.online { "●" } else { "○" };
            let state_str = if dev.online {
                match dev.battery_percent {
                    Some(b) => format!("Online · {b}%"),
                    None => "Online".to_string(),
                }
            } else {
                "Offline".to_string()
            };
            let dev_title = format!("{dot} {} ({} · {state_str})", dev.name, dev.platform_label);
            let dev_item = {
                let ns_t = NSString::from_str(&dev_title);
                // SAFETY: Submenu carrier item.
                unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc::<NSMenuItem>(),
                        &ns_t,
                        None,
                        ns_string!(""),
                    )
                }
            };
            let dev_sub =
                NSMenu::initWithTitle(mtm.alloc::<NSMenu>(), &NSString::from_str(&dev.name));
            dev_sub.setAutoenablesItems(false);
            add_action_item(
                mtm,
                &dev_sub,
                target,
                "Open in Hub",
                true,
                TrayAction::OpenDevices,
                actions,
            );
            add_action_item(
                mtm,
                &dev_sub,
                target,
                "Ring Device",
                dev.online,
                TrayAction::RingPeer(dev.device_id),
                actions,
            );
            add_action_item(
                mtm,
                &dev_sub,
                target,
                "Disconnect",
                dev.online,
                TrayAction::DisconnectPeer(dev.device_id),
                actions,
            );
            dev_item.setSubmenu(Some(&dev_sub));
            devices_menu.addItem(&dev_item);
        }
    }
    devices_root_item.setSubmenu(Some(&devices_menu));
    menu.addItem(&devices_root_item);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // 4. Notifications (live count)
    let notif_label = if snap.notification_count > 0 {
        format!("Notifications ({})", snap.notification_count)
    } else {
        "Notifications".to_string()
    };
    add_action_item(
        mtm,
        &menu,
        target,
        &notif_label,
        true,
        TrayAction::OpenNotifications,
        actions,
    );

    // 5. Messages & Calls
    add_action_item(
        mtm,
        &menu,
        target,
        "Messages",
        true,
        TrayAction::OpenMessages,
        actions,
    );
    let calls_label = match &snap.call_badge {
        Some(b) => format!("Calls ({b})"),
        None => "Calls".to_string(),
    };
    add_action_item(
        mtm,
        &menu,
        target,
        &calls_label,
        true,
        TrayAction::OpenCallSms,
        actions,
    );

    // 6. Screen Sharing
    let screen_label = match &snap.screen_badge {
        Some(b) => format!("Screen Sharing ({b})"),
        None => "Screen Sharing".to_string(),
    };
    add_action_item(
        mtm,
        &menu,
        target,
        &screen_label,
        true,
        TrayAction::OpenScreen,
        actions,
    );

    // 7. File Transfers
    let files_label = if snap.active_transfer_count > 0 {
        format!("File Transfers ({} active)", snap.active_transfer_count)
    } else {
        "File Transfers".to_string()
    };
    add_action_item(
        mtm,
        &menu,
        target,
        &files_label,
        true,
        TrayAction::OpenFiles,
        actions,
    );

    // 8. Settings
    add_action_item(
        mtm,
        &menu,
        target,
        "Settings",
        true,
        TrayAction::OpenSettings,
        actions,
    );
    add_check_item(
        mtm,
        &menu,
        target,
        "Show MeshLink in Dock",
        snap.show_in_dock,
        TrayAction::ToggleDockIcon,
        actions,
    );

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // 9. Pause / Resume Connections
    let pause_label = if snap.paused {
        "Resume Connections"
    } else {
        "Pause Connections"
    };
    add_action_item(
        mtm,
        &menu,
        target,
        pause_label,
        true,
        TrayAction::TogglePause,
        actions,
    );

    // 10. Restart MeshLink
    add_action_item(
        mtm,
        &menu,
        target,
        "Restart MeshLink",
        true,
        TrayAction::Restart,
        actions,
    );

    // 11. Quit MeshLink
    add_action_item(
        mtm,
        &menu,
        target,
        "Quit MeshLink",
        true,
        TrayAction::Quit,
        actions,
    );

    menu
}
