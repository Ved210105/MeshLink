//! Resumable file transfer helpers (`FILE_OFFER` / `FILE_ACCEPT` / `FILE_DATA` / `FILE_DONE`).
//!
//! Files are streamed straight from and to disk in ≤ 64 KiB chunks; nothing is held in RAM
//! beyond one chunk per active transfer (AGENTS.md §4: large blobs are streamed).
//!
//! Resume: the receiver keeps `<download_dir>/.meshlink-partial/<sha256>.part` until the
//! transfer verifies. A re-offer of the same content (after a Wi-Fi drop or a restart) is
//! accepted with `resume_offset` = bytes already on disk.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

/// Largest file accepted from a peer (streamed to disk, never buffered).
pub const MAX_FILE_SIZE: u64 = 64 * 1024 * 1024 * 1024;
/// Partial downloads untouched for this long are deleted at startup.
const PARTIAL_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const PARTIAL_DIR: &str = ".meshlink-partial";

/// A local file queued for sending to one or more peers.
#[derive(Debug)]
pub struct OutFile {
    pub file_id: u64,
    pub name: String,
    pub size: u64,
    pub sha256: [u8; 32],
    pub mime: Option<String>,
    file: File,
}

impl OutFile {
    /// Hash `file` (blocking; call from a blocking thread) and wrap it for sending.
    pub fn prepare(file_id: u64, name: &str, mut file: File) -> std::io::Result<Self> {
        file.seek(SeekFrom::Start(0))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        let mut size = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            size += n as u64;
        }
        Ok(Self {
            file_id,
            name: sanitize_file_name(name),
            size,
            sha256: hasher.finalize().into(),
            mime: guess_mime(name).map(str::to_owned),
            file,
        })
    }

    /// Positional read: safe to share one handle between several peer sessions.
    pub fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.read_at(buf, offset)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            self.file.seek_read(buf, offset)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (buf, offset);
            Err(std::io::Error::other("positional reads unsupported"))
        }
    }
}

/// An incoming file being written to its `.part` file.
#[derive(Debug)]
pub struct InFile {
    pub file_id: u64,
    pub name: String,
    pub size: u64,
    pub sha256: [u8; 32],
    pub part_path: PathBuf,
    pub written: u64,
    file: File,
}

impl InFile {
    /// Open (or resume) the partial file for an offer. Returns the transfer and the
    /// `resume_offset` to send in `FILE_ACCEPT`.
    pub fn open(
        download_dir: &Path,
        file_id: u64,
        name: &str,
        size: u64,
        sha256: [u8; 32],
    ) -> std::io::Result<Self> {
        let dir = download_dir.join(PARTIAL_DIR);
        fs::create_dir_all(&dir)?;
        let part_path = dir.join(format!("{}.part", hex(&sha256)));
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part_path)?;
        let mut existing = file.metadata()?.len();
        if existing > size {
            file.set_len(0)?;
            existing = 0;
        }
        file.seek(SeekFrom::Start(existing))?;
        Ok(Self {
            file_id,
            name: sanitize_file_name(name),
            size,
            sha256,
            part_path,
            written: existing,
            file,
        })
    }

    /// The download folder this transfer was opened in.
    pub fn dir(&self) -> PathBuf {
        let partial = self.part_path.parent();
        partial
            .and_then(Path::parent)
            .unwrap_or(Path::new(""))
            .to_path_buf()
    }

    pub fn write_chunk(&mut self, data: &[u8]) -> std::io::Result<()> {
        if self.written + data.len() as u64 > self.size {
            return Err(std::io::Error::other("peer sent more bytes than offered"));
        }
        self.file.write_all(data)?;
        self.written += data.len() as u64;
        Ok(())
    }

    /// Flush, verify SHA-256 (blocking; run on a blocking thread) and move the file to a
    /// unique name in `download_dir`. On mismatch the partial file is deleted.
    pub fn finish(self, download_dir: &Path) -> Result<PathBuf, String> {
        let Self {
            name,
            size,
            sha256,
            part_path,
            written,
            file,
            ..
        } = self;
        file.sync_all().map_err(|e| format!("flush: {e}"))?;
        drop(file);
        if written != size {
            return Err(format!("incomplete: {written} of {size} bytes"));
        }
        let actual = hash_path(&part_path).map_err(|e| format!("verify: {e}"))?;
        if actual != sha256 {
            let _ = fs::remove_file(&part_path);
            return Err("checksum mismatch".into());
        }
        let dest = unique_destination(download_dir, &name);
        fs::rename(&part_path, &dest).map_err(|e| format!("save: {e}"))?;
        Ok(dest)
    }
}

/// Shared handle used by the engine to queue one file for several peers.
pub type SharedOutFile = Arc<OutFile>;

pub fn hash_path(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

/// Delete stale partial downloads (best effort).
pub fn cleanup_partials(download_dir: &Path) {
    let Ok(entries) = fs::read_dir(download_dir.join(PARTIAL_DIR)) else {
        return;
    };
    let now = SystemTime::now();
    for e in entries.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > PARTIAL_MAX_AGE);
        if old {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Strip any path components and characters that are unsafe in file names on
/// macOS, Windows or Android, so a peer can never write outside the download folder.
pub fn sanitize_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut out: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = out
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' ']);
    out = trimmed.chars().take(200).collect();
    if out.is_empty() {
        out = "file".into();
    }
    out
}

/// `dir/name`, or `dir/name (1).ext`, `(2)`… if it already exists.
pub fn unique_destination(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", std::process::id()))
}

fn guess_mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" => "text/plain",
        "apk" => "application/vnd.android.package-archive",
        _ => return None,
    })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_path_traversal_and_bad_chars() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_file_name("C:\\Users\\x\\a<b>.txt"), "a_b_.txt");
        assert_eq!(sanitize_file_name("..."), "file");
        assert_eq!(sanitize_file_name(".hidden"), "hidden");
    }

    #[test]
    fn partial_resume_and_verify() {
        let dir = std::env::temp_dir().join(format!("meshlink-file-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let sha: [u8; 32] = Sha256::digest(&data).into();

        let mut a = InFile::open(&dir, 1, "photo.jpg", data.len() as u64, sha).unwrap();
        assert_eq!(a.written, 0);
        a.write_chunk(&data[..100_000]).unwrap();
        drop(a); // connection dropped mid-transfer

        let mut b = InFile::open(&dir, 1, "photo.jpg", data.len() as u64, sha).unwrap();
        assert_eq!(b.written, 100_000, "resumes where it stopped");
        b.write_chunk(&data[100_000..]).unwrap();
        let dest = b.finish(&dir).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), data);
        assert_eq!(dest.file_name().unwrap(), "photo.jpg");

        // Same name again gets a unique destination.
        let mut c = InFile::open(&dir, 2, "photo.jpg", data.len() as u64, sha).unwrap();
        c.write_chunk(&data).unwrap();
        assert_eq!(
            c.finish(&dir).unwrap().file_name().unwrap(),
            "photo (1).jpg"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
