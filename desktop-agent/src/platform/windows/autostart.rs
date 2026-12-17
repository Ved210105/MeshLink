//! Windows run-at-login via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn set_run_at_login(exe: &Path) -> Result<(), String> {
    let mut value: Vec<u16> = std::ffi::OsStr::new("\"")
        .encode_wide()
        .chain(exe.as_os_str().encode_wide())
        .chain(std::ffi::OsStr::new("\" --background").encode_wide())
        .collect();
    value.push(0);
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("MeshLink");
    let byte_len = u32::try_from(value.len() * 2).map_err(|_| "path too long".to_string())?;
    // SAFETY: all pointers reference live, NUL-terminated UTF-16 buffers owned by this frame,
    // and `byte_len` is exactly the size in bytes of `value` (including the terminator).
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            byte_len,
        )
    };
    if status.is_ok() {
        Ok(())
    } else {
        Err(format!("RegSetKeyValueW failed: {status:?}"))
    }
}

pub fn remove_run_at_login() -> Result<(), String> {
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let name = wide("MeshLink");
    // SAFETY: `subkey` and `name` are live NUL-terminated UTF-16 buffers owned by this frame.
    let status = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(name.as_ptr()),
        )
    };
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("RegDeleteKeyValueW failed: {status:?}"))
    }
}
