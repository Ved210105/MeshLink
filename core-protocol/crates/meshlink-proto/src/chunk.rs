//! Chunking of large payloads into frames and their bounded reassembly.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use crate::limits::{MAX_BLOB, MAX_MESSAGE, MAX_PARTIAL_STREAMS, MAX_PAYLOAD};
use crate::{ChunkError, Flags, Frame, Message, ProtoError};

/// Split one encoded message payload into frames on `stream`.
///
/// All frames but the last carry `MORE`. `base_flags` (e.g. `OPTIONAL | ZSTD`) are set on every
/// frame. `seq` is advanced once per frame.
pub fn split_message(
    msg_type: u8,
    base_flags: Flags,
    stream: u32,
    seq: &mut u32,
    payload: &[u8],
) -> Result<Vec<Frame>, ProtoError> {
    if payload.len() > MAX_MESSAGE {
        return Err(ChunkError::MessageTooLarge(MAX_MESSAGE).into());
    }
    let base_flags = base_flags.without(Flags::MORE);
    if payload.is_empty() {
        let f = Frame::new(msg_type, base_flags, stream, next(seq), Vec::new())?;
        return Ok(vec![f]);
    }
    let n = payload.len().div_ceil(MAX_PAYLOAD);
    let mut out = Vec::with_capacity(n);
    for (i, chunk) in payload.chunks(MAX_PAYLOAD).enumerate() {
        let flags = if i + 1 < n {
            base_flags | Flags::MORE
        } else {
            base_flags
        };
        out.push(Frame::new(
            msg_type,
            flags,
            stream,
            next(seq),
            chunk.to_vec(),
        )?);
    }
    Ok(out)
}

fn next(seq: &mut u32) -> u32 {
    let s = *seq;
    *seq = seq.wrapping_add(1);
    s
}

/// Incrementally slices a blob into raw chunk frames (`CLIP_DATA` / `FILE_DATA`).
///
/// Used by the send scheduler so a large blob can be interleaved with higher-priority frames.
/// All chunks but the last carry `MORE`; the last carries `FIN`.
#[derive(Debug)]
pub struct BlobChunker<B: AsRef<[u8]>> {
    data: B,
    offset: usize,
    msg_type: u8,
    stream: u32,
    chunk_size: usize,
    done: bool,
}

impl<B: AsRef<[u8]>> BlobChunker<B> {
    pub fn new(msg_type: u8, stream: u32, data: B) -> Self {
        Self::with_chunk_size(msg_type, stream, data, MAX_PAYLOAD)
    }

    /// `chunk_size` is clamped to `1..=MAX_PAYLOAD`.
    pub fn with_chunk_size(msg_type: u8, stream: u32, data: B, chunk_size: usize) -> Self {
        Self {
            data,
            offset: 0,
            msg_type,
            stream,
            chunk_size: chunk_size.clamp(1, MAX_PAYLOAD),
            done: false,
        }
    }

    pub fn stream(&self) -> u32 {
        self.stream
    }

    pub fn remaining(&self) -> usize {
        self.data.as_ref().len() - self.offset
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Next frame, or `None` once the `FIN` frame has been produced.
    pub fn next_frame(&mut self, seq: &mut u32) -> Option<Frame> {
        if self.done {
            return None;
        }
        let data = self.data.as_ref();
        let end = (self.offset + self.chunk_size).min(data.len());
        let last = end == data.len();
        let flags = if last { Flags::FIN } else { Flags::MORE };
        let payload = data[self.offset..end].to_vec();
        self.offset = end;
        self.done = last;
        // Cannot fail: chunk_size ≤ MAX_PAYLOAD.
        Frame::new(self.msg_type, flags, self.stream, next(seq), payload).ok()
    }
}

/// A complete logical unit produced by the [`Reassembler`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembled {
    pub msg_type: u8,
    /// Flags of the first frame (minus `MORE`); for blob chunks the chunk's own flags.
    pub flags: Flags,
    pub stream: u32,
    /// `seq` of the last frame.
    pub seq: u32,
    pub payload: Vec<u8>,
}

impl Assembled {
    /// Decode as a message. Callers must decompress first if `flags` contains `ZSTD`.
    pub fn decode(&self) -> Result<Message, ProtoError> {
        Message::decode_payload(self.msg_type, self.flags, &self.payload)
    }
}

#[derive(Debug)]
struct Partial {
    msg_type: u8,
    flags: Flags,
    buf: Vec<u8>,
}

/// Reassembles `MORE`-chunked postcard messages per stream with hard memory bounds.
///
/// Blob chunk frames are passed through one-by-one (they are consumed by a [`BlobAssembler`]).
#[derive(Debug)]
pub struct Reassembler {
    partial: HashMap<u32, Partial>,
    max_message: usize,
}

impl Default for Reassembler {
    fn default() -> Self {
        Self::new(MAX_MESSAGE)
    }
}

impl Reassembler {
    pub fn new(max_message: usize) -> Self {
        Self {
            partial: HashMap::new(),
            max_message,
        }
    }

    /// Feed one decoded frame. Returns a complete unit when available.
    pub fn push(&mut self, frame: Frame) -> Result<Option<Assembled>, ChunkError> {
        let Frame { header, payload } = frame;
        if header.flags.contains(Flags::CANCEL) {
            self.partial.remove(&header.stream);
            if !Message::is_blob_type(header.msg_type) {
                return Ok(None);
            }
        }
        if Message::is_blob_type(header.msg_type) {
            return Ok(Some(Assembled {
                msg_type: header.msg_type,
                flags: header.flags,
                stream: header.stream,
                seq: header.seq,
                payload,
            }));
        }

        let more = header.flags.contains(Flags::MORE);
        match self.partial.get_mut(&header.stream) {
            None if !more => Ok(Some(Assembled {
                msg_type: header.msg_type,
                flags: header.flags,
                stream: header.stream,
                seq: header.seq,
                payload,
            })),
            None => {
                if self.partial.len() >= MAX_PARTIAL_STREAMS {
                    return Err(ChunkError::TooManyStreams);
                }
                if payload.len() > self.max_message {
                    return Err(ChunkError::MessageTooLarge(self.max_message));
                }
                self.partial.insert(
                    header.stream,
                    Partial {
                        msg_type: header.msg_type,
                        flags: header.flags.without(Flags::MORE),
                        buf: payload,
                    },
                );
                Ok(None)
            }
            Some(p) => {
                if p.msg_type != header.msg_type {
                    self.partial.remove(&header.stream);
                    return Err(ChunkError::TypeMismatch(header.stream));
                }
                if p.buf.len() + payload.len() > self.max_message {
                    self.partial.remove(&header.stream);
                    return Err(ChunkError::MessageTooLarge(self.max_message));
                }
                p.buf.extend_from_slice(&payload);
                if more {
                    return Ok(None);
                }
                let p = self
                    .partial
                    .remove(&header.stream)
                    .ok_or(ChunkError::TypeMismatch(header.stream))?;
                Ok(Some(Assembled {
                    msg_type: p.msg_type,
                    flags: p.flags,
                    stream: header.stream,
                    seq: header.seq,
                    payload: p.buf,
                }))
            }
        }
    }

    /// Bytes currently buffered in partial messages.
    pub fn buffered(&self) -> usize {
        self.partial.values().map(|p| p.buf.len()).sum()
    }
}

/// Collects a blob of a declared size and verifies its SHA-256.
#[derive(Debug)]
pub struct BlobAssembler {
    declared: u64,
    sha256: [u8; 32],
    hasher: Sha256,
    buf: Vec<u8>,
}

/// Never pre-allocate more than this for a declared blob size (allocation-bomb guard).
const MAX_PREALLOC: usize = 8 * 1024 * 1024;

impl BlobAssembler {
    pub fn new(declared: u64, sha256: [u8; 32]) -> Result<Self, ChunkError> {
        if declared > MAX_BLOB {
            return Err(ChunkError::BlobTooLarge(declared));
        }
        let cap = (declared as usize).min(MAX_PREALLOC);
        Ok(Self {
            declared,
            sha256,
            hasher: Sha256::new(),
            buf: Vec::with_capacity(cap),
        })
    }

    pub fn received(&self) -> u64 {
        self.buf.len() as u64
    }

    pub fn declared(&self) -> u64 {
        self.declared
    }

    /// Append a chunk. When `fin` is set, verifies size + hash and returns the blob.
    pub fn push(&mut self, chunk: &[u8], fin: bool) -> Result<Option<Vec<u8>>, ChunkError> {
        let got = self.buf.len() as u64 + chunk.len() as u64;
        if got > self.declared {
            return Err(ChunkError::BlobOverflow {
                declared: self.declared,
                got,
            });
        }
        self.hasher.update(chunk);
        self.buf.extend_from_slice(chunk);
        if !fin {
            return Ok(None);
        }
        if got != self.declared {
            return Err(ChunkError::BlobTruncated {
                declared: self.declared,
                got,
            });
        }
        let digest: [u8; 32] = core::mem::take(&mut self.hasher).finalize().into();
        if digest != self.sha256 {
            return Err(ChunkError::BlobHashMismatch);
        }
        Ok(Some(core::mem::take(&mut self.buf)))
    }
}

/// SHA-256 helper used across the stack.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::types;

    #[test]
    fn split_and_reassemble_large_message() {
        let payload: Vec<u8> = (0..(MAX_PAYLOAD * 3 + 17))
            .map(|i| (i % 251) as u8)
            .collect();
        let mut seq = 10;
        let frames = split_message(types::CLIP_TEXT, Flags::ZSTD, 5, &mut seq, &payload).unwrap();
        assert_eq!(frames.len(), 4);
        assert_eq!(seq, 14);
        assert!(frames[..3]
            .iter()
            .all(|f| f.header.flags.contains(Flags::MORE | Flags::ZSTD)));
        assert!(!frames[3].header.flags.contains(Flags::MORE));

        let mut r = Reassembler::default();
        let mut out = None;
        for f in frames {
            // Each frame also survives the wire encode/decode.
            let f = Frame::decode(&f.encode()).unwrap();
            if let Some(a) = r.push(f).unwrap() {
                out = Some(a);
            }
        }
        let a = out.unwrap();
        assert_eq!(a.payload, payload);
        assert!(a.flags.contains(Flags::ZSTD));
        assert!(!a.flags.contains(Flags::MORE));
        assert_eq!(r.buffered(), 0);
    }

    #[test]
    fn reassembler_enforces_limits() {
        let mut r = Reassembler::new(100);
        let f = |seq, more: bool, len| {
            Frame::new(
                types::CLIP_TEXT,
                if more { Flags::MORE } else { Flags::empty() },
                1,
                seq,
                vec![0; len],
            )
            .unwrap()
        };
        assert_eq!(r.push(f(0, true, 60)).unwrap(), None);
        assert_eq!(
            r.push(f(1, true, 60)),
            Err(ChunkError::MessageTooLarge(100))
        );
        assert_eq!(r.buffered(), 0, "state dropped after violation");

        let mut r = Reassembler::default();
        for s in 0..MAX_PARTIAL_STREAMS as u32 {
            let fr = Frame::new(types::CLIP_TEXT, Flags::MORE, s, s, vec![1]).unwrap();
            r.push(fr).unwrap();
        }
        let fr = Frame::new(types::CLIP_TEXT, Flags::MORE, 999, 0, vec![1]).unwrap();
        assert_eq!(r.push(fr), Err(ChunkError::TooManyStreams));
    }

    #[test]
    fn reassembler_type_mismatch_and_cancel() {
        let mut r = Reassembler::default();
        r.push(Frame::new(types::CLIP_TEXT, Flags::MORE, 3, 0, vec![1]).unwrap())
            .unwrap();
        assert_eq!(
            r.push(Frame::new(types::HELLO, Flags::empty(), 3, 1, vec![1]).unwrap()),
            Err(ChunkError::TypeMismatch(3))
        );
        r.push(Frame::new(types::CLIP_TEXT, Flags::MORE, 4, 2, vec![1]).unwrap())
            .unwrap();
        assert_eq!(
            r.push(Frame::new(types::CLIP_TEXT, Flags::CANCEL, 4, 3, vec![]).unwrap()),
            Ok(None)
        );
        assert_eq!(r.buffered(), 0);
    }

    #[test]
    fn image_payload_chunking_roundtrip() {
        // A synthetic 1 MiB + odd "image" travelling as CLIP_DATA chunks.
        let image: Vec<u8> = (0..(1024 * 1024 + 12345))
            .map(|i: u32| (i.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        let digest = sha256(&image);
        let mut chunker = BlobChunker::new(types::CLIP_DATA, 7, &image[..]);
        let mut seq = 0u32;
        let mut r = Reassembler::default();
        let mut asm = BlobAssembler::new(image.len() as u64, digest).unwrap();
        let mut frames = 0;
        let mut result = None;
        while let Some(f) = chunker.next_frame(&mut seq) {
            frames += 1;
            assert!(f.payload.len() <= MAX_PAYLOAD);
            let wire = f.encode();
            assert!(wire.len() <= crate::limits::MAX_PLAINTEXT);
            let a = r
                .push(Frame::decode(&wire).unwrap())
                .unwrap()
                .expect("blob chunks pass through");
            assert_eq!(a.stream, 7);
            if let Some(done) = asm.push(&a.payload, a.flags.contains(Flags::FIN)).unwrap() {
                result = Some(done);
            }
        }
        assert_eq!(frames, image.len().div_ceil(MAX_PAYLOAD));
        assert!(chunker.is_done());
        assert_eq!(result.unwrap(), image);
    }

    #[test]
    fn blob_chunker_small_and_empty() {
        let mut seq = 0;
        let mut c = BlobChunker::new(types::FILE_DATA, 2, Vec::<u8>::new());
        let f = c.next_frame(&mut seq).unwrap();
        assert!(f.header.flags.contains(Flags::FIN));
        assert!(f.payload.is_empty());
        assert!(c.next_frame(&mut seq).is_none());

        let mut c = BlobChunker::with_chunk_size(types::FILE_DATA, 2, vec![1u8; 10], 4);
        let sizes: Vec<_> = std::iter::from_fn(|| c.next_frame(&mut seq))
            .map(|f| f.payload.len())
            .collect();
        assert_eq!(sizes, vec![4, 4, 2]);
    }

    #[test]
    fn blob_assembler_rejects_bad_input() {
        let data = b"hello world";
        let mut a = BlobAssembler::new(5, sha256(data)).unwrap();
        assert!(matches!(
            a.push(data, true),
            Err(ChunkError::BlobOverflow { .. })
        ));

        let mut a = BlobAssembler::new(data.len() as u64, sha256(data)).unwrap();
        assert!(matches!(
            a.push(&data[..4], true),
            Err(ChunkError::BlobTruncated { .. })
        ));

        let mut a = BlobAssembler::new(data.len() as u64, [0; 32]).unwrap();
        assert_eq!(a.push(data, true), Err(ChunkError::BlobHashMismatch));

        assert!(matches!(
            BlobAssembler::new(MAX_BLOB + 1, [0; 32]),
            Err(ChunkError::BlobTooLarge(_))
        ));
    }
}
