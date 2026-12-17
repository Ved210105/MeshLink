//! MeshLink async session engine (`tokio` `current_thread`), compression/imaging,
//! clipboard de-duplication, and peer management.
#![forbid(unsafe_code)]

pub mod clip;
pub mod compress;
pub mod file;
pub mod imaging;
pub mod peer;
pub mod session;
pub mod transport;

use thiserror::Error;

pub use clip::{ClipDedupe, ClipHistory, ClipHistoryItem, ClipPayload};
pub use compress::{compress_zstd, decompress_zstd, maybe_compress_payload};
pub use imaging::{
    decode_image_rgba, image_to_png, jpeg_dimensions, jpeg_to_png, png_dimensions,
    png_to_webp_lossless, prepare_image_for_wire, webp_to_png, PreparedImage, ThroughputEwma,
};
pub use peer::{should_dial, PairedPeer, PeerTable};
pub use session::{
    ConnectedPeerInfo, EngineCommand, EngineConfig, EngineEvent, EngineHandle, MeshEngine,
};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Proto(#[from] meshlink_proto::ProtoError),
    #[error("frame error: {0}")]
    Frame(#[from] meshlink_proto::FrameError),
    #[error("chunk error: {0}")]
    Chunk(#[from] meshlink_proto::ChunkError),
    #[error("crypto error: {0}")]
    Crypto(#[from] meshlink_crypto::CryptoError),
    #[error("compression error: {0}")]
    Compress(String),
    #[error("image error: {0}")]
    Image(String),
    #[error("unpaired peer rejected")]
    UnpairedPeer,
    #[error("pairing expired or not active")]
    PairingInactive,
    #[error("session closed")]
    Closed,
}
