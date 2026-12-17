//! Persisted desktop agent settings (`app_data_dir()/settings.bin`, postcard-encoded).
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// UI color theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "Follow System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }
}

/// Persisted user preferences for MeshLink desktop agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: ThemeMode,
    pub show_menubar_icon: bool,
    pub show_in_dock: bool,
    pub start_at_login: bool,
    pub sync_clipboard_text: bool,
    pub sync_clipboard_images: bool,
    pub mirror_notifications: bool,
    pub play_ring_sound: bool,
    pub connections_paused: bool,
    /// Let paired devices browse and download from personal folders (read-only, off by default).
    pub share_files: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            show_menubar_icon: true,
            show_in_dock: false,
            start_at_login: true,
            sync_clipboard_text: true,
            sync_clipboard_images: true,
            mirror_notifications: true,
            play_ring_sound: true,
            connections_paused: false,
            share_files: false,
        }
    }
}

impl AppSettings {
    /// Default on-disk settings path (`app_data_dir()/settings.bin`).
    pub fn default_path() -> Option<PathBuf> {
        crate::autostart::app_data_dir().map(|d| d.join("settings.bin"))
    }

    /// Load persisted settings, falling back cleanly to [`AppSettings::default`] if missing or corrupt.
    pub fn load() -> Self {
        let Some(path) = Self::default_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    /// Atomically persist settings to `app_data_dir()/settings.bin`.
    pub fn save(&self) -> Result<(), String> {
        let path = Self::default_path().ok_or_else(|| "app_data_dir unavailable".to_string())?;
        self.save_to(&path)
    }

    /// Load settings from an explicit path, returning defaults on error.
    pub fn load_from(path: &Path) -> Self {
        let Ok(mut bytes) = fs::read(path) else {
            return Self::default();
        };
        if let Ok(s) = postcard::from_bytes(&bytes) {
            return s;
        }
        // Settings saved before `share_files` existed: append its default (off).
        bytes.push(0);
        postcard::from_bytes(&bytes).unwrap_or_default()
    }

    /// Atomically write settings to `path` via a sibling `.tmp` file + rename.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create settings dir: {e}"))?;
        }
        let encoded =
            postcard::to_allocvec(self).map_err(|e| format!("serialize settings: {e}"))?;
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &encoded).map_err(|e| format!("write settings tmp: {e}"))?;
        // On Windows `fs::rename` fails if destination exists; remove old file if rename fails.
        if let Err(err) = fs::rename(&tmp, path) {
            if path.exists() {
                let _ = fs::remove_file(path);
                fs::rename(&tmp, path).map_err(|e| format!("rename settings: {e}"))?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(format!("rename settings: {err}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_expected_values() {
        let s = AppSettings::default();
        assert_eq!(s.theme, ThemeMode::System);
        assert!(s.show_menubar_icon);
        assert!(!s.show_in_dock);
        assert!(s.start_at_login);
        assert!(s.sync_clipboard_text);
        assert!(s.sync_clipboard_images);
        assert!(s.mirror_notifications);
        assert!(s.play_ring_sound);
        assert!(!s.connections_paused);
        assert!(!s.share_files);
    }

    fn unique_test_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "meshlink_settings_{tag}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn save_and_load_roundtrip_atomic() {
        let dir = unique_test_dir("roundtrip");
        let path = dir.join("settings.bin");

        let custom = AppSettings {
            theme: ThemeMode::Dark,
            show_menubar_icon: false,
            show_in_dock: true,
            start_at_login: false,
            sync_clipboard_text: true,
            sync_clipboard_images: false,
            mirror_notifications: false,
            play_ring_sound: false,
            connections_paused: true,
            share_files: true,
        };

        custom.save_to(&path).unwrap();
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded, custom);

        // Overwrite existing file atomically.
        let mut updated = custom;
        updated.theme = ThemeMode::Light;
        updated.connections_paused = false;
        updated.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path), updated);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_saved_before_file_sharing_are_kept() {
        let dir = unique_test_dir("migrate");
        let path = dir.join("settings.bin");
        let old = AppSettings {
            theme: ThemeMode::Dark,
            ..AppSettings::default()
        };
        old.save_to(&path).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes.pop();
        fs::write(&path, bytes).unwrap();
        assert_eq!(AppSettings::load_from(&path), old);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_or_missing_file_returns_defaults() {
        let dir = unique_test_dir("corrupt");
        let path = dir.join("settings.bin");
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());

        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, b"not valid postcard bytes \xff\xff\xff").unwrap();
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());

        let _ = fs::remove_dir_all(&dir);
    }
}
