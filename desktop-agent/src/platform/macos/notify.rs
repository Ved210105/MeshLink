//! Native macOS notifications via `UNUserNotificationCenter`.
//!
//! Banners are attributed to MeshLink (not Script Editor, which is what `osascript display
//! notification` shows), carry "App · Device" in the title so the user always knows where a
//! mirrored notification came from, and attach the mirrored Android app's real icon as the
//! banner thumbnail. Clicking a banner opens the Hub; a notification dismissed on the phone also
//! disappears from macOS Notification Center (dismiss sync).
//!
//! `UNUserNotificationCenter` aborts the process when it is not running from an `.app` bundle,
//! so a bare `cargo run` binary falls back to `osascript` banners (no icon).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread, DeclaredClass};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAttachment,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

const AUTH_UNKNOWN: u8 = 0;
const AUTH_GRANTED: u8 = 1;
const AUTH_DENIED: u8 = 2;

static AUTH: AtomicU8 = AtomicU8::new(AUTH_UNKNOWN);
static ATTACH_SEQ: AtomicU64 = AtomicU64::new(0);

/// Whether MeshLink may show native macOS notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyAuth {
    /// Not running from an `.app` bundle: plain `osascript` banners are used instead.
    Unbundled,
    /// The macOS permission prompt has not been answered yet.
    Pending,
    Granted,
    Denied,
}

pub fn auth_state() -> NotifyAuth {
    if !is_bundled() {
        return NotifyAuth::Unbundled;
    }
    match AUTH.load(Ordering::Relaxed) {
        AUTH_GRANTED => NotifyAuth::Granted,
        AUTH_DENIED => NotifyAuth::Denied,
        _ => NotifyAuth::Pending,
    }
}

fn is_bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

struct DelegateIvars {
    on_click: Box<dyn Fn() + Send + Sync>,
}

define_class!(
    // SAFETY: `NotifDelegate` inherits directly from `NSObject`; its only ivar is a `Send + Sync`
    // Rust callback, so it is sound for `UNUserNotificationCenter` to call it from any queue.
    #[unsafe(super(NSObject))]
    #[name = "MeshLinkNotificationDelegate"]
    #[ivars = DelegateIvars]
    struct NotifDelegate;

    unsafe impl NSObjectProtocol for NotifDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotifDelegate {
        /// Show banners even while the Hub window is frontmost (macOS hides them by default).
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion_handler
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }

        /// Clicking a banner opens the Hub's Notifications screen.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            _response: &UNNotificationResponse,
            completion_handler: &block2::DynBlock<dyn Fn()>,
        ) {
            (self.ivars().on_click)();
            completion_handler.call(());
        }
    }
);

/// Keeps the notification-center delegate alive (the center only holds it weakly).
pub struct NotifyGuard {
    _delegate: Retained<NotifDelegate>,
}

fn attachment_dir() -> PathBuf {
    std::env::temp_dir().join("meshlink-notif-icons")
}

/// Register the delegate and ask once for permission. Returns `None` when not bundled.
pub fn init(on_click: Box<dyn Fn() + Send + Sync>) -> Option<NotifyGuard> {
    if !is_bundled() {
        return None;
    }
    // Stale attachment copies from a previous run (the system normally moves them away).
    let _ = std::fs::remove_dir_all(attachment_dir());

    let center = UNUserNotificationCenter::currentNotificationCenter();
    let alloc = NotifDelegate::alloc().set_ivars(DelegateIvars { on_click });
    // SAFETY: `init` on a direct `NSObject` subclass returns a valid initialized instance.
    let delegate: Retained<NotifDelegate> = unsafe { msg_send![super(alloc), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    let handler = RcBlock::new(|granted: Bool, err: *mut NSError| {
        let v = if granted.as_bool() {
            AUTH_GRANTED
        } else {
            AUTH_DENIED
        };
        AUTH.store(v, Ordering::Relaxed);
        // SAFETY: `err` is either null or a valid `NSError` owned by the caller for the duration
        // of this completion handler.
        if let Some(e) = unsafe { err.as_ref() } {
            eprintln!(
                "[meshlink] notification authorization error: {} (code {})",
                e.localizedDescription(),
                e.code()
            );
        } else {
            eprintln!(
                "[meshlink] notification authorization granted={}",
                granted.as_bool()
            );
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &handler,
    );
    Some(NotifyGuard {
        _delegate: delegate,
    })
}

/// One native banner.
pub struct Banner<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub body: &'a str,
    /// Stable id so the same notification updates in place and can be withdrawn later.
    pub id: Option<&'a str>,
    /// Groups banners in Notification Center (e.g. per device + app).
    pub thread: Option<&'a str>,
    /// PNG bytes of the source app's icon, shown as the banner thumbnail.
    pub icon_png: Option<&'a [u8]>,
}

/// Post a banner. Returns `false` when not bundled so the caller can fall back to `osascript`.
pub fn post(banner: &Banner<'_>) -> bool {
    if !is_bundled() {
        return false;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(banner.title));
    if !banner.subtitle.is_empty() {
        content.setSubtitle(&NSString::from_str(banner.subtitle));
    }
    content.setBody(&NSString::from_str(banner.body));
    if let Some(thread) = banner.thread {
        content.setThreadIdentifier(&NSString::from_str(thread));
    }
    if let Some(attachment) = banner.icon_png.and_then(icon_attachment) {
        content.setAttachments(&NSArray::from_retained_slice(&[attachment]));
    }

    let id = match banner.id {
        Some(id) => id.to_owned(),
        None => format!("meshlink-{}", ATTACH_SEQ.fetch_add(1, Ordering::Relaxed)),
    };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&id),
        &content,
        None,
    );
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.addNotificationRequest_withCompletionHandler(&request, None);
    true
}

/// Withdraw a delivered banner (dismiss sync from the phone or the Hub).
pub fn remove(id: &str) {
    if !is_bundled() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
    center.removeDeliveredNotificationsWithIdentifiers(&ids);
}

/// Write the icon to a fresh temp file and wrap it; the system moves the file into its own store.
fn icon_attachment(png: &[u8]) -> Option<Retained<UNNotificationAttachment>> {
    // Only accept real PNGs (bounded to 32 KiB by `NOTIF_ICON` on the wire).
    if png.len() < 8 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let dir = attachment_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let seq = ATTACH_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("icon-{}-{seq}.png", std::process::id()));
    std::fs::write(&path, png).ok()?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    // SAFETY: `options` is `None`, so there is no generic dictionary whose types could mismatch.
    let result = unsafe {
        UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
            &NSString::from_str("app-icon"),
            &url,
            None,
        )
    };
    match result {
        Ok(att) => Some(att),
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            None
        }
    }
}
