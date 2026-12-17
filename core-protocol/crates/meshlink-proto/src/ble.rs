//! BLE wake layout (ARCHITECTURE_PLAN.md §5.2). The phone is the GATT peripheral; desktops are
//! centrals. MAC computation lives in `meshlink-crypto::ble`.
//!
//! `CMD` characteristic write (57 bytes):
//! ```text
//! nonce[16] | op u8 | device_id[16] | unix_time u64 LE | mac[16]
//! mac = HMAC-SHA256(pair_key, nonce | op | device_id | unix_time)[0..16]
//! ```
//! (The plan's draft omitted `unix_time` from the packet; it is transmitted so the phone can
//! verify freshness `|t − now| ≤ 60 s` without guessing.)
//!
//! `RESP` notification: `nonce[12] | AES-256-GCM(pair_key, postcard(HotspotInfo)) | tag[16]`.

use crate::{DeviceId, ProtoError};

/// 128-bit UUIDs: `4d455348-4c49-4e4b-…` = ASCII "MESHLINK".
pub const WAKE_SERVICE_UUID: u128 = 0x4d455348_4c49_4e4b_8000_000000000001;
pub const WAKE_CMD_CHAR_UUID: u128 = 0x4d455348_4c49_4e4b_8000_000000000002;
pub const WAKE_RESP_CHAR_UUID: u128 = 0x4d455348_4c49_4e4b_8000_000000000003;

/// Rotating advertisement tag epoch.
pub const TAG_EPOCH_SECS: u64 = 600;
/// Allowed clock skew for CMD freshness.
pub const MAX_SKEW_SECS: u64 = 60;
/// Length of the service-data rotating tag.
pub const TAG_LEN: usize = 8;

open_enum! {
    pub enum WakeOp {
        StartP2pGroup = 1,
        StopP2pGroup = 2,
        StartLocalOnly = 3,
        StartTether = 4,
    }
}

pub const WAKE_SIGNED_LEN: usize = 16 + 1 + 16 + 8;
pub const WAKE_CMD_LEN: usize = WAKE_SIGNED_LEN + 16;

/// Decoded `CMD` packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeCmd {
    pub nonce: [u8; 16],
    pub op: WakeOp,
    pub device_id: DeviceId,
    pub unix_time: u64,
    pub mac: [u8; 16],
}

impl WakeCmd {
    /// The bytes covered by the MAC.
    pub fn signed_bytes(&self) -> [u8; WAKE_SIGNED_LEN] {
        let mut b = [0u8; WAKE_SIGNED_LEN];
        b[..16].copy_from_slice(&self.nonce);
        b[16] = self.op.to_u8();
        b[17..33].copy_from_slice(&self.device_id.0);
        b[33..41].copy_from_slice(&self.unix_time.to_le_bytes());
        b
    }

    pub fn to_bytes(&self) -> [u8; WAKE_CMD_LEN] {
        let mut b = [0u8; WAKE_CMD_LEN];
        b[..WAKE_SIGNED_LEN].copy_from_slice(&self.signed_bytes());
        b[WAKE_SIGNED_LEN..].copy_from_slice(&self.mac);
        b
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, ProtoError> {
        if b.len() != WAKE_CMD_LEN {
            return Err(ProtoError::Codec(format!(
                "wake cmd must be {WAKE_CMD_LEN} bytes"
            )));
        }
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&b[..16]);
        let mut id = [0u8; 16];
        id.copy_from_slice(&b[17..33]);
        let mut t = [0u8; 8];
        t.copy_from_slice(&b[33..41]);
        let mut mac = [0u8; 16];
        mac.copy_from_slice(&b[41..57]);
        Ok(WakeCmd {
            nonce,
            op: WakeOp::from_u8(b[16]),
            device_id: DeviceId(id),
            unix_time: u64::from_le_bytes(t),
            mac,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_cmd_roundtrip() {
        let c = WakeCmd {
            nonce: [1; 16],
            op: WakeOp::StartP2pGroup,
            device_id: DeviceId([2; 16]),
            unix_time: 1_790_000_000,
            mac: [3; 16],
        };
        let b = c.to_bytes();
        assert_eq!(b.len(), 57);
        assert_eq!(WakeCmd::from_bytes(&b).unwrap(), c);
        assert!(WakeCmd::from_bytes(&b[..56]).is_err());
    }
}
