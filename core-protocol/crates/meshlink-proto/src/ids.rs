//! Identifiers.

use core::fmt;

use data_encoding::BASE32_NOPAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ProtoError;

/// `DeviceId = SHA-256(static X25519 public key)[0..16]`.
///
/// Ordering is lexicographic over the bytes; the smaller id dials (link election, §2.1).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub struct DeviceId(pub [u8; 16]);

impl DeviceId {
    pub fn from_public_key(public_key: &[u8; 32]) -> Self {
        let digest = Sha256::digest(public_key);
        let mut id = [0u8; 16];
        id.copy_from_slice(&digest[..16]);
        DeviceId(id)
    }

    /// 26-character RFC 4648 base32 (no padding), as used in mDNS TXT and the pairing URI.
    pub fn to_base32(&self) -> String {
        BASE32_NOPAD.encode(&self.0)
    }

    pub fn from_base32(s: &str) -> Result<Self, ProtoError> {
        let v = BASE32_NOPAD
            .decode(s.to_ascii_uppercase().as_bytes())
            .map_err(|e| ProtoError::Codec(format!("device id base32: {e}")))?;
        let arr: [u8; 16] = v
            .try_into()
            .map_err(|_| ProtoError::Codec("device id must be 16 bytes".into()))?;
        Ok(DeviceId(arr))
    }

    /// Short human form for logs/UI (first 8 base32 chars). Not unique — never use as a key.
    pub fn short(&self) -> String {
        self.to_base32()[..8].to_owned()
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_base32())
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({})", self.short())
    }
}

/// Random 128-bit identifier of one clipboard item.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub struct ClipId(pub u128);

impl fmt::Debug for ClipId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ClipId({:032x})", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_base32_roundtrip() {
        let id = DeviceId::from_public_key(&[7u8; 32]);
        let s = id.to_base32();
        assert_eq!(s.len(), 26);
        assert_eq!(DeviceId::from_base32(&s).unwrap(), id);
        assert_eq!(DeviceId::from_base32(&s.to_lowercase()).unwrap(), id);
        assert!(DeviceId::from_base32("AAAA").is_err());
    }
}
