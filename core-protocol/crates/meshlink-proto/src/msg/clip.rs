//! Clipboard messages.
//!
//! * Text clips are sent eagerly as one [`ClipboardText`] message (chunked with `MORE` and
//!   optionally zstd-compressed when larger than one frame).
//! * Image clips are a [`ClipboardImage`] header on a fresh stream followed by raw
//!   `CLIP_DATA` chunks on the same stream, the last one carrying `FIN`.
//! * Large / history items are announced with [`ClipOffer`] and fetched with [`ClipPull`].

use serde::{Deserialize, Serialize};

use super::ShortText;
use crate::{BBytes, BStr, BVec, ClipId, DeviceId};

/// Ordering + identity of a clip. Lamport timestamp + origin give a total order
/// (last-writer-wins on concurrent copies).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ClipMeta {
    pub clip_id: ClipId,
    pub origin: DeviceId,
    pub lamport: u64,
}

impl ClipMeta {
    /// Total order key: higher wins.
    pub fn order_key(&self) -> (u64, DeviceId) {
        (self.lamport, self.origin)
    }
}

open_enum! {
    pub enum ClipKind {
        Text = 1,
        Image = 2,
        Files = 3,
    }
}

open_enum! {
    /// Encoding of image bytes on the wire.
    pub enum ImageFormat {
        Png = 1,
        Jpeg = 2,
        WebpLossless = 3,
        WebpLossy = 4,
        Tiff = 5,
    }
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::WebpLossless | ImageFormat::WebpLossy => "image/webp",
            ImageFormat::Tiff => "image/tiff",
            ImageFormat::Unknown(_) => "application/octet-stream",
        }
    }
}

/// `CLIP_OFFER` (0x10): metadata-only announcement (lazy items, history entries).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipOffer {
    pub meta: ClipMeta,
    pub kind: ClipKind,
    pub mime: ShortText,
    pub size: u64,
    pub sha256: [u8; 32],
    /// ≤ 128 px WebP thumbnail.
    pub thumbnail: Option<BBytes<{ crate::limits::MAX_THUMBNAIL }>>,
    /// First ≤ 256 bytes of text clips for previews.
    pub preview: Option<BStr<256>>,
}

/// `CLIP_PULL` (0x12): request full data of a previously offered clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipPull {
    pub clip_id: ClipId,
}

/// `HISTORY_REQ` (0x13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryReq {
    pub max_items: u8,
}

/// `HISTORY_RESP` (0x14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryResp {
    pub items: BVec<ClipOffer, 25>,
}

/// `CLIP_TEXT` (0x15): an eager text clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipboardText {
    pub meta: ClipMeta,
    pub text: BStr<{ crate::limits::MAX_TEXT_CLIP }>,
}

/// `CLIP_IMAGE` (0x16): header of an eager image clip; `size` bytes of `format`-encoded data
/// follow as `CLIP_DATA` chunks on the same stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipboardImage {
    pub meta: ClipMeta,
    /// Encoding of the bytes that follow on the stream.
    pub format: ImageFormat,
    /// Encoding of the clip at its origin (e.g. PNG that was transcoded to WebP for transit).
    pub original_format: ImageFormat,
    pub width: u32,
    pub height: u32,
    /// Exact number of bytes that follow on the stream.
    pub size: u64,
    /// SHA-256 of the bytes that follow (transit integrity).
    pub sha256: [u8; 32],
    /// SHA-256 of the original bytes (de-duplication / echo suppression across transcodes).
    pub original_sha256: [u8; 32],
}
