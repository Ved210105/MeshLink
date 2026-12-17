//! Run-at-login registration, single-instance guard, and clean process restart.
//!
//! - macOS: per-user LaunchAgent (`~/Library/LaunchAgents/dev.meshlink.agent.plist`).
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MeshLink`.
#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// Per-user application data directory (created if missing).
pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support/MeshLink"));
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MeshLink"));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".meshlink"));
    let dir = base?;
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Hold an exclusive lock for the lifetime of the process. Returns `None` if another
/// MeshLink agent is already running for this user.
pub fn acquire_single_instance() -> Option<File> {
    let Some(dir) = app_data_dir() else {
        // Without a writable data dir we cannot coordinate; run anyway.
        return File::open(std::env::current_exe().ok()?).ok();
    };
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("agent.lock"))
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(_) => None,
    }
}

/// Path of the control socket the running agent listens on for "open your window" requests.
#[cfg(unix)]
fn control_socket_path() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("ctl.sock"))
}

/// A second launch (Finder, Spotlight, Dock) calls this so the already-running agent opens its
/// Hub window instead of the launch silently doing nothing.
pub fn signal_running_instance() {
    #[cfg(unix)]
    if let Some(path) = control_socket_path() {
        let _ = std::os::unix::net::UnixStream::connect(path);
    }
}

/// Listener for [`signal_running_instance`]. Call from inside the tokio runtime, and only after
/// [`acquire_single_instance`] succeeded (so a stale socket file can be replaced safely).
#[cfg(unix)]
pub fn bind_reopen_listener() -> Option<tokio::net::UnixListener> {
    let path = control_socket_path()?;
    let _ = fs::remove_file(&path);
    tokio::net::UnixListener::bind(&path).ok()
}

/// Enable or disable Start-at-Login in the OS (LaunchAgent on macOS, Registry Run key on Windows).
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        register(&exe, true)
    } else {
        unregister()
    }
}

/// Ensure Start-at-Login matches `enabled` during startup.
/// On macOS startup, auto-registration only writes when running from an installed `/Applications/`
/// bundle so dev `cargo run` launches do not overwrite an installed LaunchAgent.
pub fn sync_on_startup(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        register(&exe, false)
    } else {
        unregister()
    }
}

/// Spawn a fresh instance of the current `.app` bundle (macOS) or executable (Windows/other).
/// Call AFTER releasing the single-instance lock file so the child acquires it cleanly.
pub fn spawn_new_instance() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    #[cfg(target_os = "macos")]
    {
        if let Some(app_bundle) = macos_app_bundle_path(&exe) {
            std::process::Command::new("open")
                .arg("-n")
                .arg("-a")
                .arg(&app_bundle)
                .spawn()
                .map_err(|e| format!("restart open -a: {e}"))?;
            return Ok(());
        }
    }
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("restart spawn: {e}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn macos_app_bundle_path(exe: &Path) -> Option<PathBuf> {
    // Expected: .../MeshLink.app/Contents/MacOS/meshlink-agent
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    if app_dir.extension()?.to_str()? != "app" {
        return None;
    }
    Some(app_dir.to_path_buf())
}

#[cfg(target_os = "macos")]
fn launch_agent_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME not set")?;
    Ok(PathBuf::from(home).join("Library/LaunchAgents/dev.meshlink.agent.plist"))
}

#[cfg(target_os = "macos")]
fn register(exe: &Path, explicit_user_toggle: bool) -> Result<(), String> {
    let exe_str = exe.to_string_lossy();
    let is_installed_bundle =
        exe_str.contains("/Applications/") && exe_str.contains(".app/Contents/MacOS/");
    if !explicit_user_toggle && !is_installed_bundle {
        return Ok(());
    }
    let path = launch_agent_path()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("LaunchAgents dir: {e}"))?;
    }
    let plist = launch_agent_plist(&exe_str);
    if fs::read_to_string(&path).ok().as_deref() == Some(plist.as_str()) {
        return Ok(());
    }
    fs::write(&path, plist).map_err(|e| format!("write LaunchAgent: {e}"))
}

#[cfg(target_os = "macos")]
fn unregister() -> Result<(), String> {
    let path = launch_agent_path()?;
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("remove LaunchAgent: {e}"))?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_agent_plist(exe: &str) -> String {
    let exe = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let env: String = crate::platform::macos::memory::MALLOC_TUNING
        .iter()
        .map(|(k, v)| format!("        <key>{k}</key>\n        <string>{v}</string>\n"))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>dev.meshlink.agent</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
        <string>--background</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>ThrottleInterval</key>
    <integer>10</integer>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>EnvironmentVariables</key>
    <dict>
{env}    </dict>
</dict>
</plist>
"#
    )
}

#[cfg(target_os = "windows")]
fn register(exe: &Path, _explicit_user_toggle: bool) -> Result<(), String> {
    crate::platform::windows::autostart::set_run_at_login(exe)
}

#[cfg(target_os = "windows")]
fn unregister() -> Result<(), String> {
    crate::platform::windows::autostart::remove_run_at_login()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn register(_exe: &Path, _explicit_user_toggle: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn unregister() -> Result<(), String> {
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn launch_agent_plist_escapes_and_keeps_alive_on_crash_only() {
        let p = launch_agent_plist("/Applications/A&B.app/Contents/MacOS/meshlink-agent");
        assert!(p.contains("A&amp;B.app"));
        assert!(p.contains("<key>SuccessfulExit</key>\n        <false/>"));
        assert!(p.contains("<key>RunAtLoad</key>\n    <true/>"));
        // Allocator tuning must come from the plist: the agent no longer re-execs itself.
        assert!(p.contains("<key>MallocSpaceEfficient</key>\n        <string>1</string>"));
        assert!(p.contains("<key>MallocMaxMagazines</key>\n        <string>1</string>"));
    }

    #[test]
    fn detects_macos_app_bundle_path() {
        let exe = Path::new("/Applications/MeshLink.app/Contents/MacOS/meshlink-agent");
        assert_eq!(
            macos_app_bundle_path(exe),
            Some(PathBuf::from("/Applications/MeshLink.app"))
        );
        let dev = Path::new("/Users/dev/target/debug/meshlink-agent");
        assert_eq!(macos_app_bundle_path(dev), None);
    }
}
