//! Clipboard loop-prevention (echo suppression), Lamport ordering, and 25-item history ring.

use std::collections::VecDeque;

use meshlink_crypto::fill_random;
use meshlink_proto::chunk::sha256;
use meshlink_proto::msg::{ClipMeta, ImageFormat};
use meshlink_proto::{ClipId, DeviceId};

/// The shared clipboard history empties itself once it reaches this many items, so it never
/// grows without bound (user setting: "auto-clear after 50 copies").
pub const HISTORY_AUTO_CLEAR_AT: usize = 50;
/// Kept for callers that size UI lists; equals [`HISTORY_AUTO_CLEAR_AT`].
pub const HISTORY_CAPACITY: usize = HISTORY_AUTO_CLEAR_AT;
/// Image bytes kept in the in-RAM history; older images are evicted beyond this so the
/// desktop agent stays inside its idle memory budget (AGENTS.md §1).
pub const HISTORY_IMAGE_BUDGET: usize = 12 * 1024 * 1024;
/// Number of recent remote hashes remembered for echo suppression.
const ECHO_GUARD_CAPACITY: usize = 16;

/// Echo-guard & hybrid-logical-clock state for universal clipboard loop prevention.
///
/// `ClipMeta::lamport` carries a hybrid logical clock (`max(last + 1, unix_ms)`), so ordering
/// survives process restarts: a freshly restarted node never produces timestamps "older" than
/// the clips its peers already hold (which previously made peers silently drop its copies).
#[derive(Debug, Default)]
pub struct ClipDedupe {
    hlc: u64,
    /// Order key and id of the clip currently on the local clipboard (local copy or applied remote).
    current: Option<((u64, DeviceId), ClipId)>,
    /// Recent SHA-256 hashes written to the local OS clipboard from remote peers.
    /// Both transit and original hashes are recorded so transcodes (e.g. WebP→PNG) never echo.
    remote_hashes: VecDeque<[u8; 32]>,
    last_local_hash: Option<[u8; 32]>,
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl ClipDedupe {
    pub fn new() -> Self {
        Self::default()
    }

    /// Generate a fresh [`ClipMeta`] for a local copy event.
    pub fn next_local_meta(&mut self, origin: DeviceId) -> ClipMeta {
        self.hlc = self.hlc.saturating_add(1).max(unix_ms());
        let mut id_bytes = [0u8; 16];
        let _ = fill_random(&mut id_bytes);
        let meta = ClipMeta {
            clip_id: ClipId(u128::from_le_bytes(id_bytes)),
            origin,
            lamport: self.hlc,
        };
        self.current = Some((meta.order_key(), meta.clip_id));
        meta
    }

    /// Check if a local clipboard change with `hash` should be suppressed (either because we
    /// just wrote it from a remote peer, or it is identical to the last local broadcast).
    pub fn should_suppress_local(&mut self, hash: &[u8; 32]) -> bool {
        if let Some(pos) = self.remote_hashes.iter().position(|h| h == hash) {
            self.remote_hashes.remove(pos);
            self.last_local_hash = Some(*hash);
            return true;
        }
        if self.last_local_hash.as_ref() == Some(hash) {
            return true;
        }
        self.last_local_hash = Some(*hash);
        false
    }

    /// Record a remote clip before writing it to the local OS clipboard.
    /// Returns `false` for duplicates (same `ClipId`, e.g. a reconnect re-send) and for clips
    /// older than the one already on the clipboard (last-writer-wins on concurrent copies).
    pub fn accept_remote(&mut self, meta: &ClipMeta, hashes: &[[u8; 32]]) -> bool {
        self.hlc = self.hlc.max(meta.lamport);
        if let Some((key, id)) = self.current {
            if id == meta.clip_id || meta.order_key() < key {
                return false;
            }
        }
        self.current = Some((meta.order_key(), meta.clip_id));
        for &h in hashes {
            if self.remote_hashes.len() >= ECHO_GUARD_CAPACITY {
                self.remote_hashes.pop_front();
            }
            self.remote_hashes.push_back(h);
        }
        // The OS clipboard now holds the remote item, so a later local copy of what we
        // previously sent must be broadcast again.
        self.last_local_hash = hashes.first().copied();
        true
    }

    /// Explicitly record a hash that we are about to write locally (e.g. re-copy from history)
    /// or after transcoding a remote image to PNG/TIFF/DIB.
    pub fn record_echo_hash(&mut self, hash: [u8; 32]) {
        if self.remote_hashes.len() >= ECHO_GUARD_CAPACITY {
            self.remote_hashes.pop_front();
        }
        self.remote_hashes.push_back(hash);
    }

    /// Forget the "identical to last local copy" guard (used for an explicit user re-send).
    pub fn reset_local_guard(&mut self) {
        self.last_local_hash = None;
    }
}

/// Payload stored in the in-memory clipboard history ring.
#[derive(Debug, Clone)]
pub enum ClipPayload {
    Text(String),
    Image {
        format: ImageFormat,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
    },
}

/// One item in the recent shared clipboard history.
#[derive(Debug, Clone)]
pub struct ClipHistoryItem {
    pub id: ClipId,
    pub origin: DeviceId,
    pub origin_name: String,
    pub sha256: [u8; 32],
    pub preview: String,
    pub payload: ClipPayload,
}

impl ClipHistoryItem {
    pub fn from_text(id: ClipId, origin: DeviceId, origin_name: String, text: String) -> Self {
        let hash = sha256(text.as_bytes());
        let first_line = text.lines().next().unwrap_or("").trim();
        let preview = if first_line.chars().count() > 48 {
            let mut s: String = first_line.chars().take(47).collect();
            s.push('…');
            s
        } else {
            first_line.to_owned()
        };
        Self {
            id,
            origin,
            origin_name,
            sha256: hash,
            preview,
            payload: ClipPayload::Text(text),
        }
    }

    pub fn from_image(
        id: ClipId,
        origin: DeviceId,
        origin_name: String,
        format: ImageFormat,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
    ) -> Self {
        let hash = sha256(&bytes);
        let kb = bytes.len() / 1024;
        let preview = if width > 0 && height > 0 {
            format!("Image {width}×{height} ({kb} KB)")
        } else {
            format!("Image ({kb} KB)")
        };
        Self {
            id,
            origin,
            origin_name,
            sha256: hash,
            preview,
            payload: ClipPayload::Image {
                format,
                width,
                height,
                bytes,
            },
        }
    }
}

/// Most-recent-first clipboard history that auto-empties after [`HISTORY_AUTO_CLEAR_AT`] items.
#[derive(Debug, Default)]
pub struct ClipHistory {
    items: VecDeque<ClipHistoryItem>,
}

impl ClipHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, item: ClipHistoryItem) {
        // Deduplicate by content hash: move to front if already present.
        if let Some(pos) = self.items.iter().position(|x| x.sha256 == item.sha256) {
            self.items.remove(pos);
        }
        if self.items.len() >= HISTORY_AUTO_CLEAR_AT {
            // Auto-empty: start a fresh history with just the newest item.
            self.items.clear();
        }
        self.items.push_front(item);

        // Evict older images once the image byte budget is exceeded (newest always kept).
        let mut used = 0usize;
        let mut idx = 0usize;
        self.items.retain(|it| {
            let keep = match &it.payload {
                ClipPayload::Image { bytes, .. } => {
                    used = used.saturating_add(bytes.len());
                    idx == 0 || used <= HISTORY_IMAGE_BUDGET
                }
                ClipPayload::Text(_) => true,
            };
            idx += 1;
            keep
        });
    }

    pub fn items(&self) -> impl Iterator<Item = &ClipHistoryItem> {
        self.items.iter()
    }

    pub fn get(&self, index: usize) -> Option<&ClipHistoryItem> {
        self.items.get(index)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Forget every item (user pressed "Clear history").
    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_suppression_prevents_infinite_loop() {
        let mut d = ClipDedupe::new();
        let remote_dev = DeviceId([2; 16]);
        let text = b"synced from android";
        let hash = sha256(text);
        let meta = ClipMeta {
            clip_id: ClipId(1),
            origin: remote_dev,
            lamport: 5,
        };

        assert!(d.accept_remote(&meta, &[hash]));
        // When the OS listener fires after we write the remote clip, it MUST be suppressed.
        assert!(d.should_suppress_local(&hash));
        // A different local copy is NOT suppressed.
        let local_hash = sha256(b"copied on mac");
        assert!(!d.should_suppress_local(&local_hash));
        // Repeated identical local event IS suppressed.
        assert!(d.should_suppress_local(&local_hash));
    }

    #[test]
    fn restarted_peer_clips_are_not_dropped() {
        // Mac has been running for a while and holds a clip from itself.
        let mac = DeviceId([9; 16]);
        let android = DeviceId([1; 16]);
        let mut mac_dedupe = ClipDedupe::new();
        let _ = mac_dedupe.next_local_meta(mac);
        let _ = mac_dedupe.next_local_meta(mac);

        // Android's engine restarts (fresh state) and the user copies something.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut android_dedupe = ClipDedupe::new();
        let meta = android_dedupe.next_local_meta(android);
        assert!(mac_dedupe.accept_remote(&meta, &[sha256(b"from android")]));
    }

    #[test]
    fn duplicate_and_stale_remote_clips_are_rejected() {
        let a = DeviceId([1; 16]);
        let b = DeviceId([2; 16]);
        let mut da = ClipDedupe::new();
        let mut db = ClipDedupe::new();
        let old = da.next_local_meta(a);
        let newer = db.next_local_meta(b);
        let mut receiver = ClipDedupe::new();
        assert!(receiver.accept_remote(&newer, &[sha256(b"new")]));
        assert!(
            !receiver.accept_remote(&newer, &[sha256(b"new")]),
            "duplicate"
        );
        assert!(!receiver.accept_remote(&old, &[sha256(b"old")]), "stale");
    }

    #[test]
    fn recopy_after_remote_clip_is_broadcast_again() {
        let local = DeviceId([1; 16]);
        let remote = DeviceId([2; 16]);
        let mut d = ClipDedupe::new();
        let a = sha256(b"A");
        assert!(!d.should_suppress_local(&a));
        let _ = d.next_local_meta(local);

        let mut other = ClipDedupe::new();
        let meta_b = other.next_local_meta(remote);
        let b = sha256(b"B");
        assert!(d.accept_remote(&meta_b, &[b]));
        assert!(d.should_suppress_local(&b), "echo of remote write");
        assert!(!d.should_suppress_local(&a), "copying A again must sync");
    }

    #[test]
    fn history_dedupes_and_auto_empties_after_50() {
        let mut h = ClipHistory::new();
        let dev = DeviceId([1; 16]);
        let push = |h: &mut ClipHistory, i: u128| {
            h.push(ClipHistoryItem::from_text(
                ClipId(i),
                dev,
                "Mac".into(),
                format!("clip {i}"),
            ));
        };
        for i in 0..50 {
            push(&mut h, i);
        }
        assert_eq!(h.len(), 50);
        push(&mut h, 3); // duplicate content moves to the front, no growth
        assert_eq!(h.len(), 50);
        assert_eq!(h.get(0).unwrap().preview, "clip 3");
        push(&mut h, 50); // 51st distinct copy: history empties and restarts
        assert_eq!(h.len(), 1);
        assert_eq!(h.get(0).unwrap().preview, "clip 50");
    }
}
