//! Windows 11 event-driven Win32 clipboard listener & writer (ARCHITECTURE_PLAN.md §3.4).
//!
//! - Uses a message-only window (`HWND_MESSAGE`) + `AddClipboardFormatListener` →
//!   `WM_CLIPBOARDUPDATE` (zero polling loops!).
//! - Honors `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`,
//!   and `CanUploadToCloudClipboard`.
//! - Reads `"PNG"` (passthrough), `CF_DIBV5`, `CF_DIB` (via `crate::dib::dib_to_png`), and
//!   `CF_UNICODETEXT`.
//! - Writes `"PNG"` + `CF_DIBV5` + `"MeshLink.Origin"` + `CanUploadToCloudClipboard = 0`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;
use std::time::Duration;

use meshlink_proto::msg::ImageFormat;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE, WNDCLASSW,
};

use crate::dib::{dib_to_png, png_to_dibv5};
use crate::platform::{ClipboardBackend, ClipboardContent};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;

static CALLBACK: OnceLock<Box<dyn Fn(ClipboardContent) + Send + Sync + 'static>> = OnceLock::new();

pub struct WinClipboard;

impl WinClipboard {
    pub fn new() -> Self {
        Self
    }
}

impl ClipboardBackend for WinClipboard {
    fn write_text(&self, text: &str) -> Result<(), String> {
        let wide: Vec<u16> = OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let bytes: Vec<u8> = wide.iter().flat_map(|u| u.to_le_bytes()).collect();
        let fmt_origin = register_format("MeshLink.Origin");
        let fmt_cloud = register_format("CanUploadToCloudClipboard");

        with_open_clipboard(|| {
            // SAFETY: clipboard is open and exclusively held by this thread.
            unsafe {
                let _ = EmptyClipboard();
                set_hglobal(CF_UNICODETEXT, &bytes)?;
                set_hglobal(fmt_origin, b"1")?;
                set_hglobal(fmt_cloud, &0u32.to_le_bytes())?;
            }
            Ok(())
        })
    }

    fn write_png(&self, png_bytes: &[u8]) -> Result<(), String> {
        let dibv5 = png_to_dibv5(png_bytes)?;
        let fmt_png = register_format("PNG");
        let fmt_origin = register_format("MeshLink.Origin");
        let fmt_cloud = register_format("CanUploadToCloudClipboard");

        with_open_clipboard(|| {
            // SAFETY: clipboard is open and exclusively held by this thread.
            unsafe {
                let _ = EmptyClipboard();
                set_hglobal(fmt_png, png_bytes)?;
                set_hglobal(CF_DIBV5, &dibv5)?;
                set_hglobal(fmt_origin, b"1")?;
                set_hglobal(fmt_cloud, &0u32.to_le_bytes())?;
            }
            Ok(())
        })
    }

    fn read_current(&self) -> Option<ClipboardContent> {
        read_win_clipboard(false)
    }

    fn start_listener(
        &self,
        on_change: Box<dyn Fn(ClipboardContent) + Send + 'static>,
    ) -> Result<(), String> {
        let wrapped = std::sync::Mutex::new(on_change);
        let _ = CALLBACK.set(Box::new(move |c| {
            if let Ok(cb) = wrapped.lock() {
                cb(c);
            }
        }));

        std::thread::Builder::new()
            .name("meshlink-win-clip".into())
            .spawn(|| {
                // SAFETY: standard Win32 message-only window + AddClipboardFormatListener loop.
                unsafe {
                    let class_name = to_wide("MeshLinkClipListener");
                    let hinstance = GetModuleHandleW(None).unwrap_or_default();
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinstance.into(),
                        lpszClassName: PCWSTR(class_name.as_ptr()),
                        ..Default::default()
                    };
                    RegisterClassW(&wc);
                    let Ok(hwnd) = CreateWindowExW(
                        Default::default(),
                        PCWSTR(class_name.as_ptr()),
                        PCWSTR::null(),
                        Default::default(),
                        0,
                        0,
                        0,
                        0,
                        Some(HWND_MESSAGE),
                        None,
                        Some(hinstance.into()),
                        None,
                    ) else {
                        return;
                    };
                    if AddClipboardFormatListener(hwnd).is_err() {
                        return;
                    }
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = RemoveClipboardFormatListener(hwnd);
                }
            })
            .map_err(|e| format!("win clipboard thread: {e}"))?;
        Ok(())
    }
}

// SAFETY: Win32 window procedure called by `DispatchMessageW` on our listener thread.
unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        // 50 ms debounce: apps often set multiple formats sequentially (ARCHITECTURE_PLAN.md §3.4).
        std::thread::sleep(Duration::from_millis(50));
        if let Some(content) = read_win_clipboard(true) {
            if let Some(cb) = CALLBACK.get() {
                cb(content);
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn read_win_clipboard(ignore_meshlink_origin: bool) -> Option<ClipboardContent> {
    let fmt_png = register_format("PNG");
    let fmt_origin = register_format("MeshLink.Origin");
    let fmt_exclude = register_format("ExcludeClipboardContentFromMonitorProcessing");
    let fmt_history = register_format("CanIncludeInClipboardHistory");

    with_open_clipboard(|| {
        // SAFETY: clipboard is open on this thread.
        unsafe {
            if (ignore_meshlink_origin && IsClipboardFormatAvailable(fmt_origin).is_ok())
                || IsClipboardFormatAvailable(fmt_exclude).is_ok()
            {
                return Ok(None);
            }
            if IsClipboardFormatAvailable(fmt_history).is_ok() {
                if let Some(b) = read_hglobal(fmt_history) {
                    if b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0 {
                        return Ok(None);
                    }
                }
            }

            // 1. Registered "PNG" format (passthrough).
            if IsClipboardFormatAvailable(fmt_png).is_ok() {
                if let Some(bytes) = read_hglobal(fmt_png) {
                    if !bytes.is_empty() {
                        return Ok(Some(ClipboardContent::Image {
                            format: ImageFormat::Png,
                            bytes,
                        }));
                    }
                }
            }
            // 2. CF_DIBV5 → PNG.
            if IsClipboardFormatAvailable(CF_DIBV5).is_ok() {
                if let Some(dib) = read_hglobal(CF_DIBV5) {
                    if let Ok(bytes) = dib_to_png(&dib) {
                        return Ok(Some(ClipboardContent::Image {
                            format: ImageFormat::Png,
                            bytes,
                        }));
                    }
                }
            }
            // 3. CF_DIB → PNG.
            if IsClipboardFormatAvailable(CF_DIB).is_ok() {
                if let Some(dib) = read_hglobal(CF_DIB) {
                    if let Ok(bytes) = dib_to_png(&dib) {
                        return Ok(Some(ClipboardContent::Image {
                            format: ImageFormat::Png,
                            bytes,
                        }));
                    }
                }
            }
            // 4. CF_UNICODETEXT.
            if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
                if let Some(raw) = read_hglobal(CF_UNICODETEXT) {
                    let u16s: Vec<u16> = raw
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&c| u16::from_le_bytes(c))
                        .take_while(|&u| u != 0)
                        .collect();
                    let text = String::from_utf16_lossy(&u16s);
                    if !text.is_empty() {
                        return Ok(Some(ClipboardContent::Text(text)));
                    }
                }
            }
            Ok(None)
        }
    })
    .ok()
    .flatten()
}

fn with_open_clipboard<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    // Retry 10 × 20 ms in case another app holds the clipboard (ARCHITECTURE_PLAN.md §3.4).
    for _ in 0..10 {
        // SAFETY: passing None opens the clipboard for the current task.
        if unsafe { OpenClipboard(None) }.is_ok() {
            let res = f();
            // SAFETY: paired with successful OpenClipboard.
            let _ = unsafe { CloseClipboard() };
            return res;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("OpenClipboard timed out".into())
}

// SAFETY: caller must hold OpenClipboard.
unsafe fn set_hglobal(format: u32, data: &[u8]) -> Result<(), String> {
    let hmem = GlobalAlloc(GMEM_MOVEABLE, data.len()).map_err(|e| format!("GlobalAlloc: {e}"))?;
    let ptr = GlobalLock(hmem) as *mut u8;
    if ptr.is_null() {
        let _ = windows::Win32::Foundation::GlobalFree(Some(hmem));
        return Err("GlobalLock returned null".into());
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
    let _ = GlobalUnlock(hmem);
    if let Err(e) = SetClipboardData(format, Some(HANDLE(hmem.0))) {
        let _ = windows::Win32::Foundation::GlobalFree(Some(hmem));
        return Err(format!("SetClipboardData: {e}"));
    }
    Ok(())
}

// SAFETY: caller must hold OpenClipboard.
unsafe fn read_hglobal(format: u32) -> Option<Vec<u8>> {
    let handle = GetClipboardData(format).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size == 0 {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(hglobal);
    Some(bytes)
}

fn register_format(name: &str) -> u32 {
    let wide = to_wide(name);
    // SAFETY: `wide` is NUL-terminated UTF-16.
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
