//! BLE wake authentication and response encryption (ARCHITECTURE_PLAN.md §5.2).

use std::collections::HashMap;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use meshlink_proto::ble::{WakeCmd, WakeOp, MAX_SKEW_SECS, TAG_EPOCH_SECS, TAG_LEN};
use meshlink_proto::msg::HotspotInfo;
use meshlink_proto::DeviceId;
use sha2::Sha256;

use crate::{fill_random, CryptoError};

type HmacSha256 = Hmac<Sha256>;

/// Nonce cache window: 10 minutes (ARCHITECTURE_PLAN.md §5.2).
pub const NONCE_WINDOW_SECS: u64 = 600;
const MAX_CACHED_NONCES: usize = 256;

/// Compute the 8-byte rotating BLE service-data tag for `unix_secs`:
/// `HMAC-SHA256(mesh_key, floor(t / 600))[0..8]`.
pub fn rotating_tag(mesh_key: &[u8; 32], unix_secs: u64) -> [u8; TAG_LEN] {
    let epoch = unix_secs / TAG_EPOCH_SECS;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(mesh_key).expect("HMAC accepts any key");
    mac.update(&epoch.to_le_bytes());
    let full = mac.finalize().into_bytes();
    let mut tag = [0u8; TAG_LEN];
    tag.copy_from_slice(&full[..TAG_LEN]);
    tag
}

/// Check if an advertised 8-byte tag matches the current, previous, or next 10-minute epoch
/// (tolerates clock boundary crossings).
pub fn matches_rotating_tag(mesh_key: &[u8; 32], tag: &[u8], now_unix: u64) -> bool {
    if tag.len() != TAG_LEN {
        return false;
    }
    let epochs = [
        now_unix.saturating_sub(TAG_EPOCH_SECS),
        now_unix,
        now_unix.saturating_add(TAG_EPOCH_SECS),
    ];
    epochs.iter().any(|&t| {
        let expected = rotating_tag(mesh_key, t);
        constant_time_eq(&expected, tag)
    })
}

/// Build and HMAC-sign a BLE `CMD` packet.
pub fn sign_wake_cmd(
    pair_key: &[u8; 32],
    op: WakeOp,
    device_id: DeviceId,
    unix_time: u64,
) -> Result<WakeCmd, CryptoError> {
    let mut nonce = [0u8; 16];
    fill_random(&mut nonce)?;
    let mut cmd = WakeCmd {
        nonce,
        op,
        device_id,
        unix_time,
        mac: [0u8; 16],
    };
    cmd.mac = compute_cmd_mac(pair_key, &cmd);
    Ok(cmd)
}

/// Verify freshness (`|t - now| <= 60s`), HMAC, and replay protection of a received `CMD`.
pub fn verify_wake_cmd(
    pair_key: &[u8; 32],
    cmd: &WakeCmd,
    now_unix: u64,
    nonces: &mut NonceCache,
) -> Result<(), CryptoError> {
    if cmd.unix_time.abs_diff(now_unix) > MAX_SKEW_SECS {
        return Err(CryptoError::TimestampSkew);
    }
    let expected = compute_cmd_mac(pair_key, cmd);
    if !constant_time_eq(&expected, &cmd.mac) {
        return Err(CryptoError::AuthFailed);
    }
    nonces.check_and_insert(cmd.nonce, now_unix)
}

fn compute_cmd_mac(pair_key: &[u8; 32], cmd: &WakeCmd) -> [u8; 16] {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(pair_key).expect("HMAC accepts any key");
    mac.update(&cmd.signed_bytes());
    let full = mac.finalize().into_bytes();
    let mut out = [0u8; 16];
    out.copy_from_slice(&full[..16]);
    out
}

/// Encrypt `HotspotInfo` for the BLE `RESP` notification:
/// `nonce[12] | AES-256-GCM(pair_key, postcard(info)) | tag[16]`.
pub fn encrypt_hotspot_resp(
    pair_key: &[u8; 32],
    info: &HotspotInfo,
) -> Result<Vec<u8>, CryptoError> {
    let plaintext = postcard::to_allocvec(info).map_err(meshlink_proto::ProtoError::from)?;
    let mut nonce_bytes = [0u8; 12];
    fill_random(&mut nonce_bytes)?;
    let cipher = Aes256Gcm::new_from_slice(pair_key).map_err(|_| CryptoError::Aead)?;
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
        .map_err(|_| CryptoError::Aead)?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Decrypt a BLE `RESP` notification into [`HotspotInfo`].
pub fn decrypt_hotspot_resp(pair_key: &[u8; 32], data: &[u8]) -> Result<HotspotInfo, CryptoError> {
    if data.len() < 12 + 16 {
        return Err(CryptoError::Aead);
    }
    let cipher = Aes256Gcm::new_from_slice(pair_key).map_err(|_| CryptoError::Aead)?;
    let pt = cipher
        .decrypt(Nonce::from_slice(&data[..12]), &data[12..])
        .map_err(|_| CryptoError::Aead)?;
    let (info, _) =
        postcard::take_from_bytes::<HotspotInfo>(&pt).map_err(meshlink_proto::ProtoError::from)?;
    Ok(info)
}

/// Bounded replay cache for BLE `CMD` nonces.
#[derive(Debug, Default)]
pub struct NonceCache {
    seen: HashMap<[u8; 16], u64>,
}

impl NonceCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_and_insert(&mut self, nonce: [u8; 16], now_unix: u64) -> Result<(), CryptoError> {
        self.seen
            .retain(|_, &mut ts| now_unix.saturating_sub(ts) < NONCE_WINDOW_SECS);
        if self.seen.contains_key(&nonce) {
            return Err(CryptoError::ReplayedNonce);
        }
        if self.seen.len() >= MAX_CACHED_NONCES {
            if let Some(oldest) = self.seen.iter().min_by_key(|(_, &ts)| ts).map(|(&k, _)| k) {
                self.seen.remove(&oldest);
            }
        }
        self.seen.insert(nonce, now_unix);
        Ok(())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use meshlink_proto::msg::{HotspotMode, WifiBand};
    use meshlink_proto::BStr;

    #[test]
    fn rotating_tag_matches_current_and_adjacent_epochs() {
        let key = [0x42u8; 32];
        let t = 1_790_000_000;
        let tag = rotating_tag(&key, t);
        assert!(matches_rotating_tag(&key, &tag, t));
        assert!(matches_rotating_tag(&key, &tag, t + TAG_EPOCH_SECS));
        assert!(!matches_rotating_tag(&key, &tag, t + 3 * TAG_EPOCH_SECS));
        assert!(!matches_rotating_tag(&[0x43; 32], &tag, t));
    }

    #[test]
    fn wake_cmd_sign_verify_and_replay_reject() {
        let key = [0x11u8; 32];
        let now = 1_790_000_000;
        let cmd = sign_wake_cmd(&key, WakeOp::StartP2pGroup, DeviceId([0xaa; 16]), now).unwrap();
        let mut cache = NonceCache::new();

        // Valid once.
        verify_wake_cmd(&key, &cmd, now + 5, &mut cache).unwrap();
        // Replay rejected.
        assert!(matches!(
            verify_wake_cmd(&key, &cmd, now + 6, &mut cache),
            Err(CryptoError::ReplayedNonce)
        ));
        // Wrong key rejected.
        assert!(matches!(
            verify_wake_cmd(&[0x22; 32], &cmd, now + 5, &mut NonceCache::new()),
            Err(CryptoError::AuthFailed)
        ));
        // Stale timestamp rejected.
        assert!(matches!(
            verify_wake_cmd(&key, &cmd, now + 120, &mut NonceCache::new()),
            Err(CryptoError::TimestampSkew)
        ));
    }

    #[test]
    fn hotspot_resp_encrypt_decrypt() {
        let key = [0x55u8; 32];
        let info = HotspotInfo {
            ssid: BStr::new("DIRECT-ml-1234").unwrap(),
            passphrase: BStr::new("meshlink-secret-pass").unwrap(),
            band: WifiBand::Ghz5,
            mode: HotspotMode::P2pGroup,
            go_ipv4: [192, 168, 49, 1],
            port: 47820,
            expires_unix: 1_790_000_600,
        };
        let ct = encrypt_hotspot_resp(&key, &info).unwrap();
        let back = decrypt_hotspot_resp(&key, &ct).unwrap();
        assert_eq!(back, info);
        assert!(decrypt_hotspot_resp(&[0x56; 32], &ct).is_err());
    }
}
