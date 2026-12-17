//! MeshLink wire format — the single source of truth for every byte on the wire (AGENTS.md §3).
//!
//! Layering (outermost first):
//! 1. TCP stream of Noise transport messages, each prefixed by a `u16` big-endian length.
//! 2. Each Noise plaintext (≤ [`limits::MAX_PLAINTEXT`]) is exactly one [`Frame`]:
//!    a frozen 16-byte little-endian [`FrameHeader`] followed by the payload.
//! 3. Payloads are `postcard`-encoded message structs ([`Message`]), except blob streams
//!    (`CLIP_DATA`, `FILE_DATA`) which carry raw bytes. Payloads larger than one frame are
//!    chunked on a stream with [`Flags::MORE`] ([`chunk`]).
//!
//! This crate performs no I/O and contains no `unsafe`.
#![forbid(unsafe_code)]

// Must come first: `open_enum!` is textually scoped.
#[macro_use]
mod macros;
mod error;

pub mod ble;
pub mod bounded;
pub mod chunk;
pub mod frame;
pub mod ids;
pub mod msg;
pub mod pairing;

pub use bounded::{BBytes, BStr, BVec, Ext};
pub use chunk::{Assembled, BlobAssembler, BlobChunker, Reassembler};
pub use error::{ChunkError, FrameError, ProtoError};
pub use frame::{Flags, Frame, FrameHeader};
pub use ids::{ClipId, DeviceId};
pub use msg::Message;

/// Wire protocol version carried in every frame header and in `HELLO`.
pub const PROTOCOL_VERSION: u8 = 1;

/// Decode-time limits (AGENTS.md §3.6). All are enforced *before* allocating.
pub mod limits {
    /// Frame header length in bytes (frozen).
    pub const HEADER_LEN: usize = 16;
    /// Largest Noise transport message, including the AEAD tag.
    pub const MAX_NOISE_MSG: usize = 65_535;
    /// AES-256-GCM tag length.
    pub const NOISE_TAG_LEN: usize = 16;
    /// Largest Noise plaintext = header + payload.
    pub const MAX_PLAINTEXT: usize = MAX_NOISE_MSG - NOISE_TAG_LEN; // 65 519
    /// Largest frame payload so that header + payload fits one Noise message.
    pub const MAX_PAYLOAD: usize = MAX_PLAINTEXT - HEADER_LEN; // 65 503
    /// Largest blob (image / file) accepted on a stream.
    pub const MAX_BLOB: u64 = 256 * 1024 * 1024;
    /// Largest text clip (UTF-8 bytes).
    pub const MAX_TEXT_CLIP: usize = 4 * 1024 * 1024;
    /// Largest generic string field (names, titles, SMS bodies, …).
    pub const MAX_STRING: usize = 4 * 1024;
    /// Largest clipboard thumbnail (WebP bytes).
    pub const MAX_THUMBNAIL: usize = 8 * 1024;
    /// Largest reassembled (MORE-chunked) postcard message.
    pub const MAX_MESSAGE: usize = MAX_TEXT_CLIP + 64 * 1024;
    /// Maximum number of simultaneously partially-reassembled streams per session.
    pub const MAX_PARTIAL_STREAMS: usize = 8;
}
