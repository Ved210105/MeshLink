//! The frozen 16-byte frame header (AGENTS.md §3.2).
//!
//! ```text
//!  0        1        2                4                8                12               16
//!  │ ver u8 │ type u8│   flags u16    │  stream  u32   │    seq  u32    │ payload_len u32│ payload…
//! ```
//! All integers little-endian. Changing this layout requires bumping [`crate::PROTOCOL_VERSION`].

use crate::limits::{HEADER_LEN, MAX_PAYLOAD};
use crate::{FrameError, PROTOCOL_VERSION};

/// Frame flag bits. Bits 6–15 are reserved and must be zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Flags(pub u16);

impl Flags {
    /// More chunks of this message / blob follow on the same stream.
    pub const MORE: Flags = Flags(1 << 0);
    /// Sender requests an `ACK` for this frame.
    pub const ACK_REQ: Flags = Flags(1 << 1);
    /// Receivers that do not know this message type must silently ignore it.
    pub const OPTIONAL: Flags = Flags(1 << 2);
    /// Payload (the reassembled message) is zstd-compressed.
    pub const ZSTD: Flags = Flags(1 << 3);
    /// Last frame of a stream.
    pub const FIN: Flags = Flags(1 << 4);
    /// Sender aborts the stream; receiver drops partial state.
    pub const CANCEL: Flags = Flags(1 << 5);
    /// Mask of reserved bits.
    pub const RESERVED: u16 = !0x003f;

    pub const fn empty() -> Self {
        Flags(0)
    }
    pub const fn contains(self, other: Flags) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn union(self, other: Flags) -> Flags {
        Flags(self.0 | other.0)
    }
    pub const fn without(self, other: Flags) -> Flags {
        Flags(self.0 & !other.0)
    }
}

impl core::ops::BitOr for Flags {
    type Output = Flags;
    fn bitor(self, rhs: Flags) -> Flags {
        self.union(rhs)
    }
}

/// Decoded frame header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u8,
    pub msg_type: u8,
    pub flags: Flags,
    /// 0 = control stream; odd = opened by dialer; even = opened by listener.
    pub stream: u32,
    /// Per-session monotonically increasing frame counter of the sender.
    pub seq: u32,
    pub len: u32,
}

impl FrameHeader {
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0] = self.version;
        b[1] = self.msg_type;
        b[2..4].copy_from_slice(&self.flags.0.to_le_bytes());
        b[4..8].copy_from_slice(&self.stream.to_le_bytes());
        b[8..12].copy_from_slice(&self.seq.to_le_bytes());
        b[12..16].copy_from_slice(&self.len.to_le_bytes());
        b
    }

    /// Decode and validate a header (version, reserved bits, length limit).
    pub fn decode(b: &[u8]) -> Result<Self, FrameError> {
        if b.len() < HEADER_LEN {
            return Err(FrameError::Truncated {
                need: HEADER_LEN,
                got: b.len(),
            });
        }
        let le32 = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let h = FrameHeader {
            version: b[0],
            msg_type: b[1],
            flags: Flags(u16::from_le_bytes([b[2], b[3]])),
            stream: le32(4),
            seq: le32(8),
            len: le32(12),
        };
        if h.version != PROTOCOL_VERSION {
            return Err(FrameError::UnsupportedVersion(h.version));
        }
        if h.flags.0 & Flags::RESERVED != 0 {
            return Err(FrameError::ReservedFlags(h.flags.0));
        }
        if h.len as usize > MAX_PAYLOAD {
            return Err(FrameError::PayloadTooLarge(h.len));
        }
        Ok(h)
    }
}

/// One frame = header + payload; exactly one Noise plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub header: FrameHeader,
    pub payload: Vec<u8>,
}

impl Frame {
    /// Build a frame, checking the payload limit.
    pub fn new(
        msg_type: u8,
        flags: Flags,
        stream: u32,
        seq: u32,
        payload: Vec<u8>,
    ) -> Result<Self, FrameError> {
        if payload.len() > MAX_PAYLOAD {
            return Err(FrameError::PayloadTooLarge(payload.len() as u32));
        }
        Ok(Frame {
            header: FrameHeader {
                version: PROTOCOL_VERSION,
                msg_type,
                flags,
                stream,
                seq,
                len: payload.len() as u32,
            },
            payload,
        })
    }

    /// Serialize header + payload.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.payload.len());
        self.encode_into(&mut out);
        out
    }

    pub fn encode_into(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.header.encode());
        out.extend_from_slice(&self.payload);
    }

    /// Decode a complete frame; the buffer must contain exactly one frame.
    pub fn decode(buf: &[u8]) -> Result<Self, FrameError> {
        let header = FrameHeader::decode(buf)?;
        let need = HEADER_LEN + header.len as usize;
        if buf.len() < need {
            return Err(FrameError::Truncated {
                need,
                got: buf.len(),
            });
        }
        if buf.len() > need {
            return Err(FrameError::TrailingBytes(buf.len() - need));
        }
        Ok(Frame {
            header,
            payload: buf[HEADER_LEN..need].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout_is_frozen() {
        let h = FrameHeader {
            version: 1,
            msg_type: 0x10,
            flags: Flags::MORE | Flags::ZSTD,
            stream: 0x0403_0201,
            seq: 0x0807_0605,
            len: 3,
        };
        assert_eq!(
            h.encode(),
            [1, 0x10, 0x09, 0x00, 1, 2, 3, 4, 5, 6, 7, 8, 3, 0, 0, 0],
            "16-byte little-endian header layout changed — this is a wire break"
        );
        assert_eq!(FrameHeader::decode(&h.encode()).unwrap(), h);
    }

    #[test]
    fn frame_roundtrip() {
        let f = Frame::new(0x02, Flags::empty(), 0, 42, vec![9, 8, 7]).unwrap();
        assert_eq!(Frame::decode(&f.encode()).unwrap(), f);
    }

    #[test]
    fn rejects_truncated_trailing_and_bad_headers() {
        let f = Frame::new(0x02, Flags::empty(), 0, 1, vec![1, 2, 3, 4])
            .unwrap()
            .encode();
        for cut in 0..f.len() {
            assert!(
                matches!(Frame::decode(&f[..cut]), Err(FrameError::Truncated { .. })),
                "cut {cut}"
            );
        }
        let mut long = f.clone();
        long.push(0);
        assert_eq!(Frame::decode(&long), Err(FrameError::TrailingBytes(1)));

        let mut bad_ver = f.clone();
        bad_ver[0] = 9;
        assert_eq!(
            Frame::decode(&bad_ver),
            Err(FrameError::UnsupportedVersion(9))
        );

        let mut reserved = f.clone();
        reserved[3] = 0x80;
        assert!(matches!(
            Frame::decode(&reserved),
            Err(FrameError::ReservedFlags(_))
        ));

        let mut huge = f;
        huge[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            Frame::decode(&huge),
            Err(FrameError::PayloadTooLarge(_))
        ));
    }

    #[test]
    fn payload_limit_enforced_on_build() {
        assert!(Frame::new(1, Flags::empty(), 0, 0, vec![0; MAX_PAYLOAD]).is_ok());
        assert!(Frame::new(1, Flags::empty(), 0, 0, vec![0; MAX_PAYLOAD + 1]).is_err());
    }
}
