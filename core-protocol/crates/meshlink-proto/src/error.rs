use thiserror::Error;

/// Errors decoding the 16-byte frame header / frame envelope.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FrameError {
    #[error("truncated frame: need {need} bytes, got {got}")]
    Truncated { need: usize, got: usize },
    #[error("{0} trailing bytes after frame payload")]
    TrailingBytes(usize),
    #[error("unsupported protocol version {0}")]
    UnsupportedVersion(u8),
    #[error("reserved flag bits set: {0:#06x}")]
    ReservedFlags(u16),
    #[error("payload length {0} exceeds limit")]
    PayloadTooLarge(u32),
}

/// Errors reassembling chunked messages / blobs.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ChunkError {
    #[error("reassembled message exceeds {0} bytes")]
    MessageTooLarge(usize),
    #[error("blob exceeds declared size {declared} (got {got})")]
    BlobOverflow { declared: u64, got: u64 },
    #[error("blob declared size {0} exceeds limit")]
    BlobTooLarge(u64),
    #[error("blob ended early: declared {declared}, got {got}")]
    BlobTruncated { declared: u64, got: u64 },
    #[error("blob sha256 mismatch")]
    BlobHashMismatch,
    #[error("message type changed mid-stream on stream {0}")]
    TypeMismatch(u32),
    #[error("too many partially reassembled streams")]
    TooManyStreams,
}

/// Errors encoding/decoding message payloads.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProtoError {
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error(transparent)]
    Chunk(#[from] ChunkError),
    #[error("unknown message type {ty:#04x} (optional: {optional})")]
    UnknownType { ty: u8, optional: bool },
    #[error("postcard: {0}")]
    Codec(String),
    #[error("field exceeds limit: {0}")]
    Limit(String),
}

impl From<postcard::Error> for ProtoError {
    fn from(e: postcard::Error) -> Self {
        ProtoError::Codec(e.to_string())
    }
}
