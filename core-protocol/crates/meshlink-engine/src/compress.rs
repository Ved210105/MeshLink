//! Zstd payload compression with bounded decompression (zip-bomb protection).

use std::io::Read;

use crate::EngineError;

/// Default zstd compression level (fast, good ratio for text/JSON/postcard).
pub const ZSTD_LEVEL: i32 = 3;
/// Minimum payload size before attempting zstd compression.
pub const ZSTD_MIN_BYTES: usize = 1024;

/// Compress `data` with zstd at level [`ZSTD_LEVEL`].
pub fn compress_zstd(data: &[u8]) -> Result<Vec<u8>, EngineError> {
    zstd::bulk::compress(data, ZSTD_LEVEL).map_err(|e| EngineError::Compress(e.to_string()))
}

/// Decompress zstd `data`, aborting if the decompressed stream exceeds `max_out` bytes.
pub fn decompress_zstd(data: &[u8], max_out: usize) -> Result<Vec<u8>, EngineError> {
    let decoder = zstd::stream::read::Decoder::new(data)
        .map_err(|e| EngineError::Compress(format!("zstd init: {e}")))?;
    let mut out = Vec::new();
    // Read at most max_out + 1 bytes so we can detect overflow cleanly without unbounded allocation.
    let mut limited = decoder.take((max_out as u64).saturating_add(1));
    limited
        .read_to_end(&mut out)
        .map_err(|e| EngineError::Compress(format!("zstd decode: {e}")))?;
    if out.len() > max_out {
        return Err(EngineError::Compress(format!(
            "decompressed payload exceeds {max_out} bytes"
        )));
    }
    Ok(out)
}

/// Compress `payload` if it is at least [`ZSTD_MIN_BYTES`] and compression actually shrinks it.
/// Returns `(wire_bytes, is_compressed)`.
pub fn maybe_compress_payload(payload: &[u8]) -> (Vec<u8>, bool) {
    if payload.len() < ZSTD_MIN_BYTES {
        return (payload.to_vec(), false);
    }
    match compress_zstd(payload) {
        Ok(compressed) if compressed.len() < payload.len() => (compressed, true),
        _ => (payload.to_vec(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zstd_roundtrip_and_shrinks_text() {
        let text = "MeshLink universal clipboard payload! ".repeat(200);
        let (wire, compressed) = maybe_compress_payload(text.as_bytes());
        assert!(compressed);
        assert!(wire.len() < text.len() / 5);
        let back = decompress_zstd(&wire, text.len() + 64).unwrap();
        assert_eq!(back, text.as_bytes());
    }

    #[test]
    fn zstd_enforces_max_out() {
        let big = vec![b'A'; 10_000];
        let compressed = compress_zstd(&big).unwrap();
        assert!(decompress_zstd(&compressed, 1024).is_err());
        assert_eq!(decompress_zstd(&compressed, 10_000).unwrap(), big);
    }
}
