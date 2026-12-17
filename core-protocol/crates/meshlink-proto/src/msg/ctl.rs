//! Control messages: HELLO, PING/PONG, ACK, ERROR, REKEY.

use serde::{Deserialize, Serialize};

use super::{ShortText, Text};
use crate::{BVec, DeviceId};

open_enum! {
    /// Node platform.
    pub enum Platform {
        MacOs = 1,
        Windows = 2,
        AndroidPhone = 3,
        AndroidTablet = 4,
    }
}

/// Capability bitmask advertised in `HELLO` and in the mDNS `k=` TXT record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Caps(pub u32);

impl Caps {
    pub const CLIP_TEXT: u32 = 1 << 0;
    pub const CLIP_IMAGE: u32 = 1 << 1;
    pub const TELEPHONY: u32 = 1 << 2;
    pub const SMS: u32 = 1 << 3;
    pub const HOTSPOT: u32 = 1 << 4;
    pub const BLE_WAKE: u32 = 1 << 5;
    pub const FILES: u32 = 1 << 6;
    pub const NOTIFICATIONS: u32 = 1 << 7;
    /// Can decode WebP clip payloads (all v1 nodes can).
    pub const WEBP: u32 = 1 << 8;
    /// Understands zstd-compressed payloads (all v1 nodes do).
    pub const ZSTD: u32 = 1 << 9;

    pub const fn has(self, bit: u32) -> bool {
        self.0 & bit == bit
    }
}

/// Battery state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// `HELLO` (0x01): first message on every session, both directions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceHello {
    pub proto_version: u8,
    pub device_id: DeviceId,
    /// User-visible device name ("Ved's MacBook"). Sent only inside the encrypted session.
    pub name: ShortText,
    pub platform: Platform,
    pub caps: Caps,
    pub battery: Option<Battery>,
    pub app_version: ShortText,
}

/// `PING` (0x02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ping {
    pub nonce: u64,
}

/// `PONG` (0x03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pong {
    pub nonce: u64,
}

/// `ACK` (0x04): acknowledges `seq` and grants `credit` additional bytes on `stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub stream: u32,
    pub seq: u32,
    pub credit: u32,
}

open_enum! {
    /// `ERROR` codes.
    pub enum ErrorCode {
        UnknownType = 1,
        Malformed = 2,
        TooLarge = 3,
        Unsupported = 4,
        PermissionDenied = 5,
        Busy = 6,
        NotFound = 7,
        Failed = 8,
        Cancelled = 9,
    }
}

/// `ERROR` (0x05).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorMsg {
    pub code: ErrorCode,
    /// `seq` of the offending frame, if any.
    pub ref_seq: Option<u32>,
    /// Request id of the offending command (e.g. `SmsSendCommand::request_id`), if any.
    pub ref_id: Option<u32>,
    pub message: Option<Text>,
}

/// `REKEY` (0x06): the sender switches its outgoing cipher key right after this frame;
/// the receiver must call `rekey_incoming` right after decrypting it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Rekey;

/// One trusted mesh member shared via [`PeerRoster`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRosterEntry {
    pub device_id: DeviceId,
    pub public_key: [u8; 32],
    pub name: ShortText,
    pub platform: Platform,
    /// Deterministic pairwise BLE wake key derived by the introducer for `(recipient, this peer)`.
    pub pair_key: [u8; 32],
    /// Optional `ip:port` hint so introduced peers can connect immediately without waiting on mDNS.
    pub last_addr: Option<ShortText>,
}

/// `PEER_ROSTER` (0x07, optional): transitive mesh membership gossip exchanged over encrypted
/// Noise sessions on connect and whenever a new peer pairs. Pairing with any one device
/// automatically introduces the new device to every other node in the mesh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRoster {
    /// Sender's own TCP listening port (lets receivers learn the true dial port even when the
    /// sender initiated the TCP connection from an ephemeral source port).
    pub my_listen_port: u16,
    pub peers: BVec<PeerRosterEntry, 32>,
}
