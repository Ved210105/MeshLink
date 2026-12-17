//! Local diagnostic log (`<app data>/meshlink.log`, rotated at 512 KiB).
//!
//! Records state transitions that are otherwise invisible (Bluetooth hands-free link, call
//! routing) so call-audio problems can be diagnosed. Local only, never uploaded, and callers
//! must not pass phone numbers, contact names or message text (AGENTS.md §4).
#![forbid(unsafe_code)]

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 512 * 1024;

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> Option<PathBuf> {
    crate::autostart::app_data_dir().map(|d| d.join("meshlink.log"))
}

/// Append one line `[category] message` with a UTC timestamp (seconds.millis).
pub fn log(category: &str, message: &str) {
    eprintln!("[meshlink:{category}] {message}");
    // Unit tests drive the bridge with simulated events; keep them out of the user's real log.
    if cfg!(test) {
        return;
    }
    let Some(p) = path() else { return };
    let Ok(_guard) = LOCK.lock() else { return };
    if std::fs::metadata(&p)
        .map(|m| m.len() > MAX_BYTES)
        .unwrap_or(false)
    {
        let _ = std::fs::rename(&p, p.with_extension("log.1"));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{}.{:03} [{category}] {message}", now / 1000, now % 1000);
    }
}
