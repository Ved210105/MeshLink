pub mod autostart;
pub mod clipboard;
pub mod dpapi;
pub mod handsfree;
pub mod screen;

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

/// Play the Windows system exclamation sound for Find My Device / incoming call alerts.
pub fn play_alert_sound() {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;
    // SAFETY: `MessageBeep` is a pure Win32 audio notification call with no pointer arguments.
    let _ = unsafe { MessageBeep(MB_ICONEXCLAMATION) };
}

/// Detect whether Windows 11 is using Dark app theme via
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`.
pub fn system_prefers_dark() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let subkey: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut data: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `subkey` and `value_name` are NUL-terminated UTF-16 buffers; `data` and `size` are
    // valid stack-owned out pointers.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        data == 0
    } else {
        true
    }
}

/// Open the native Win32 multi-file picker dialog (`GetOpenFileNameW`).
/// `SPI_GETCLIENTAREAANIMATION` — false when the user turned off *Animation effects*.
pub fn prefers_reduced_motion() -> bool {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut enabled = BOOL(1);
    // SAFETY: `enabled` is a valid, writable BOOL for the duration of the call, which is what
    // SPI_GETCLIENTAREAANIMATION expects in `pvParam`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && !enabled.as_bool()
}

/// Enable Windows 11 DWM rounded corners + behind-window Acrylic/Mica blur for the Liquid Glass
/// sidebar. Returns `true` only when both DWM backdrop and frame extension succeed (gracefully
/// falls back to opaque Liquid Glass surfaces on older Windows builds).
pub fn enable_window_blur(window: &winit::window::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_MAINWINDOW,
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND, DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::UI::Controls::MARGINS;

    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
    let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    let acrylic: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW;
    let mica: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: `hwnd` is the live window handle owned by `window`; every attribute pointer
    // references a stack value with the exact byte size passed.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let backdrop_ok = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&acrylic as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
            std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        )
        .is_ok()
            || DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&mica as *const DWM_SYSTEMBACKDROP_TYPE).cast(),
                std::mem::size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
            )
            .is_ok();
        let extend_ok = DwmExtendFrameIntoClientArea(hwnd, &margins).is_ok();
        backdrop_ok && extend_ok
    }
}

/// Dark/light title bar + rounded corners matching the Hub Liquid Glass theme (Windows 11 DWM).
pub fn apply_window_appearance(window: &winit::window::Window, dark: bool, caption: egui::Color32) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::core::BOOL;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
    };
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
    let dark_flag = BOOL::from(dark);
    let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    // When glass is active (`caption.a() < 255`), use DWMWA_COLOR_DEFAULT (0xFFFFFFFF) so the
    // system Acrylic/Mica backdrop flows into the title bar; otherwise match the opaque sidebar.
    let colorref: u32 = if caption.a() < 255 {
        0xFFFF_FFFF
    } else {
        u32::from(caption.r()) | (u32::from(caption.g()) << 8) | (u32::from(caption.b()) << 16)
    };
    // SAFETY: `hwnd` is the live window handle owned by `window`; each pointer refers to a
    // stack value of the exact size passed, as required by DwmSetWindowAttribute. Failures on
    // older Windows builds are ignored.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_flag as *const BOOL).cast(),
            std::mem::size_of::<BOOL>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            (&colorref as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

pub fn pick_files() -> Vec<PathBuf> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OPENFILENAMEW,
    };

    let mut buffer = vec![0u16; 32 * 1024];
    let filter: Vec<u16> = "All Files\0*.*\0\0".encode_utf16().collect();
    let title: Vec<u16> = "Send Files via MeshLink\0".encode_utf16().collect();

    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };

    // SAFETY: All pointers in `ofn` point to live buffers in this stack frame for the duration
    // of the modal `GetOpenFileNameW` call.
    let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
    if !ok {
        return Vec::new();
    }

    // Parse Explorer-style double-NUL-terminated buffer:
    // - Single selection: "<full_path>\0\0"
    // - Multi selection:  "<dir>\0<file1>\0<file2>\0\0"
    let mut parts: Vec<OsString> = Vec::new();
    let mut start = 0usize;
    while start < buffer.len() {
        let end = buffer[start..]
            .iter()
            .position(|&c| c == 0)
            .map(|rel| start + rel)
            .unwrap_or(buffer.len());
        if end == start {
            break;
        }
        parts.push(OsString::from_wide(&buffer[start..end]));
        start = end + 1;
    }

    match parts.len() {
        0 => Vec::new(),
        1 => {
            let p = PathBuf::from(&parts[0]);
            if p.is_file() {
                vec![p]
            } else {
                Vec::new()
            }
        }
        _ => {
            let dir = PathBuf::from(&parts[0]);
            parts[1..]
                .iter()
                .map(|name| dir.join(name))
                .filter(|p| p.is_file())
                .collect()
        }
    }
}

/// Post a non-blocking Windows toast notification (passes content via env vars to avoid escaping issues).
pub fn post_os_notification(title: &str, subtitle: &str, body: &str) {
    let header = if subtitle.is_empty() {
        title.to_string()
    } else {
        format!("{title} — {subtitle}")
    };
    let script = r#"
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$t = [System.Security.SecurityElement]::Escape($env:MESHLINK_NOTIF_TITLE)
$b = [System.Security.SecurityElement]::Escape($env:MESHLINK_NOTIF_BODY)
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$t</text><text>$b</text></binding></visual></toast>")
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('MeshLink').Show($toast)
"#;
    use std::os::windows::process::CommandExt;
    // Without this flag Windows opens a console before `-WindowStyle Hidden` can apply.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("powershell.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("MESHLINK_NOTIF_TITLE", header)
        .env("MESHLINK_NOTIF_BODY", body)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Open a relevant Windows Settings URI (notifications, bluetooth, startup apps).
pub fn open_system_settings_pane(pane: &str) {
    let uri = match pane {
        "notifications" => "ms-settings:notifications",
        "bluetooth" | "bluetooth_pair" => "ms-settings:bluetooth",
        "login" => "ms-settings:startupapps",
        _ => "ms-settings:privacy",
    };
    let _ = std::process::Command::new("explorer.exe")
        .arg(uri)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
