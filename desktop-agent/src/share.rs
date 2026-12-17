//! Read-only sharing of this computer's personal folders with paired devices (`FS_*`).
//!
//! Off unless the user turns on "Share My Files". A requested path is always `Folder/sub/file`
//! below one of [`ROOTS`]: `..`, absolute paths, hidden files, and links that lead outside the
//! shared folder are refused.
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use meshlink_proto::msg::{FsEntry, FsListReq, FsListResp};
use meshlink_proto::{BStr, BVec};

/// Folders of the home directory that can be browsed.
const ROOTS: [&str; 7] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Movies",
    "Videos",
    "Music",
];
const PAGE: usize = 100;

pub const OFF: &str =
    "File sharing is off on that device. Turn on Share My Files on its Browse Files page.";

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Resolve a wire path to a real path strictly inside a shared root of `home`.
fn resolve(home: &Path, wire: &str) -> Option<PathBuf> {
    let mut parts = wire.split('/');
    let root = parts.next().filter(|r| ROOTS.contains(r))?;
    let base = home.join(root).canonicalize().ok()?;
    let mut p = base.clone();
    for c in parts {
        // `\` and `:` would be separators / drive or stream prefixes on Windows.
        if c.is_empty() || c.starts_with('.') || (cfg!(windows) && c.contains(['\\', ':'])) {
            return None;
        }
        p.push(c);
    }
    let real = p.canonicalize().ok()?;
    let inner = real.strip_prefix(&base).ok()?;
    let hidden = inner
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
    (!hidden).then_some(real)
}

/// A shared regular file for `FS_GET`.
pub fn resolve_file(wire: &str) -> Option<PathBuf> {
    resolve(&home()?, wire).filter(|p| p.is_file())
}

fn entry(path: String, name: &str, meta: &std::fs::Metadata) -> Option<FsEntry> {
    Some(FsEntry {
        path: BStr::new(path).ok()?,
        name: BStr::truncated(name),
        is_dir: meta.is_dir(),
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified_unix_ms: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .unwrap_or(0),
        has_thumb: false,
    })
}

fn read_entries(home: &Path, wire: &str) -> Result<Vec<FsEntry>, String> {
    if wire.is_empty() {
        return Ok(ROOTS
            .iter()
            .filter_map(|r| {
                let meta = std::fs::metadata(home.join(r)).ok()?;
                meta.is_dir().then(|| entry((*r).to_owned(), r, &meta))?
            })
            .collect());
    }
    let dir = resolve(home, wire).ok_or("That folder isn't available.")?;
    let mut out: Vec<FsEntry> = std::fs::read_dir(dir)
        .map_err(|_| "This device isn't allowed to read that folder.".to_owned())?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if name.starts_with('.') {
                return None;
            }
            let path = format!("{wire}/{name}");
            let real = resolve(home, &path)?;
            entry(path, &name, &std::fs::metadata(real).ok()?)
        })
        .collect();
    out.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(out)
}

pub fn error_resp(request_id: u32, text: &str) -> FsListResp {
    FsListResp {
        request_id,
        entries: BVec::default(),
        more: false,
        error: Some(BStr::truncated(text)),
    }
}

fn list_in(home: &Path, req: &FsListReq) -> FsListResp {
    let all = match read_entries(home, req.path.as_str()) {
        Ok(a) => a,
        Err(e) => return error_resp(req.request_id, &e),
    };
    let start = (req.offset as usize).min(all.len());
    let end = (start + usize::from(req.limit).clamp(1, PAGE)).min(all.len());
    let more = end < all.len();
    let page = all.get(start..end).unwrap_or_default().to_vec();
    match BVec::new(page) {
        Ok(entries) => FsListResp {
            request_id: req.request_id,
            entries,
            more,
            error: None,
        },
        Err(_) => error_resp(req.request_id, "Could not list that folder."),
    }
}

/// Answer `FS_LIST_REQ`. Blocking: call off the UI thread.
pub fn list(req: &FsListReq) -> FsListResp {
    match home() {
        Some(h) => list_in(&h, req),
        None => error_resp(req.request_id, "No home folder."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("meshlink_share_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(h.join("Documents/sub")).unwrap();
        std::fs::create_dir_all(h.join("secret")).unwrap();
        std::fs::write(h.join("secret/key"), b"x").unwrap();
        std::fs::write(h.join("Documents/a.txt"), b"hello").unwrap();
        std::fs::write(h.join("Documents/.hidden"), b"x").unwrap();
        h
    }

    fn req(path: &str, offset: u32, limit: u16) -> FsListReq {
        FsListReq {
            request_id: 1,
            path: BStr::new(path).unwrap(),
            offset,
            limit,
        }
    }

    #[test]
    fn only_paths_inside_shared_folders_resolve() {
        let h = fixture("paths");
        assert!(resolve(&h, "Documents/a.txt").is_some());
        for bad in [
            "",
            "secret/key",
            "../secret/key",
            "Documents/../secret/key",
            "Documents/./a.txt",
            "Documents/.hidden",
            "Documents//a.txt",
            "/etc/passwd",
            "Documents//etc/passwd",
        ] {
            assert!(resolve(&h, bad).is_none(), "{bad} must be refused");
        }
        let _ = std::fs::remove_dir_all(&h);
    }

    #[cfg(unix)]
    #[test]
    fn links_leading_outside_are_refused_and_not_listed() {
        let h = fixture("links");
        std::os::unix::fs::symlink(h.join("secret"), h.join("Documents/out")).unwrap();
        assert!(resolve(&h, "Documents/out/key").is_none());
        let names: Vec<_> = list_in(&h, &req("Documents", 0, 100))
            .entries
            .iter()
            .map(|e| e.name.as_str().to_owned())
            .collect();
        assert_eq!(names, ["sub", "a.txt"]);
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn listing_pages() {
        let h = fixture("pages");
        let first = list_in(&h, &req("Documents", 0, 1));
        assert!(first.more && first.entries.len() == 1);
        let second = list_in(&h, &req("Documents", 1, 1));
        assert!(!second.more && second.entries.len() == 1);
        assert!(list_in(&h, &req("Documents", 99, 1)).entries.is_empty());
        let _ = std::fs::remove_dir_all(&h);
    }
}
