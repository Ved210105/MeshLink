//! QR pairing URI (ARCHITECTURE_PLAN.md §2.5).
//!
//! `meshlink://pair?v=1&id=<base32 DeviceId>&pk=<b64url pubkey>&psk=<b64url 32 B>&a=<ip:port,…>&exp=<unix>`

use std::net::SocketAddr;

use data_encoding::BASE64URL_NOPAD;

use crate::{DeviceId, ProtoError, PROTOCOL_VERSION};

/// Pairing window: QR codes expire this many seconds after creation.
pub const PAIRING_TTL_SECS: u64 = 120;
/// Maximum number of addresses in a pairing URI.
pub const MAX_PAIR_ADDRS: usize = 8;

const PREFIX: &str = "meshlink://pair?";

/// Decoded pairing URI.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingUri {
    pub device_id: DeviceId,
    pub public_key: [u8; 32],
    /// One-time 256-bit pre-shared key for `Noise_XXpsk3`.
    pub psk: [u8; 32],
    pub addrs: Vec<SocketAddr>,
    pub expires_unix: u64,
}

impl core::fmt::Debug for PairingUri {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Never print the PSK.
        f.debug_struct("PairingUri")
            .field("device_id", &self.device_id)
            .field("addrs", &self.addrs)
            .field("expires_unix", &self.expires_unix)
            .finish_non_exhaustive()
    }
}

impl PairingUri {
    pub fn to_uri(&self) -> String {
        let addrs: Vec<String> = self.addrs.iter().map(|a| a.to_string()).collect();
        format!(
            "{PREFIX}v={PROTOCOL_VERSION}&id={}&pk={}&psk={}&a={}&exp={}",
            self.device_id.to_base32(),
            BASE64URL_NOPAD.encode(&self.public_key),
            BASE64URL_NOPAD.encode(&self.psk),
            addrs.join(","),
            self.expires_unix
        )
    }

    /// Parse and validate (version, lengths, id ↔ key binding). Expiry is checked by
    /// [`PairingUri::is_expired`] because this crate has no clock.
    pub fn parse(s: &str) -> Result<Self, ProtoError> {
        let bad = |m: &str| ProtoError::Codec(format!("pairing uri: {m}"));
        if s.len() > 1024 {
            return Err(bad("too long"));
        }
        let query = s
            .trim()
            .strip_prefix(PREFIX)
            .ok_or_else(|| bad("wrong scheme"))?;
        let (mut v, mut id, mut pk, mut psk, mut a, mut exp) = (None, None, None, None, None, None);
        for kv in query.split('&') {
            let (k, val) = kv.split_once('=').ok_or_else(|| bad("malformed pair"))?;
            match k {
                "v" => v = Some(val),
                "id" => id = Some(val),
                "pk" => pk = Some(val),
                "psk" => psk = Some(val),
                "a" => a = Some(val),
                "exp" => exp = Some(val),
                _ => {} // forward compatible: ignore unknown keys
            }
        }
        let v: u8 = v
            .ok_or_else(|| bad("missing v"))?
            .parse()
            .map_err(|_| bad("bad v"))?;
        if v != PROTOCOL_VERSION {
            return Err(bad("unsupported version"));
        }
        let key32 = |val: Option<&str>, name: &str| -> Result<[u8; 32], ProtoError> {
            let raw = BASE64URL_NOPAD
                .decode(
                    val.ok_or_else(|| bad(&format!("missing {name}")))?
                        .as_bytes(),
                )
                .map_err(|_| bad(&format!("bad {name}")))?;
            raw.try_into()
                .map_err(|_| bad(&format!("{name} must be 32 bytes")))
        };
        let public_key = key32(pk, "pk")?;
        let psk = key32(psk, "psk")?;
        let device_id = DeviceId::from_base32(id.ok_or_else(|| bad("missing id"))?)?;
        if DeviceId::from_public_key(&public_key) != device_id {
            return Err(bad("id does not match pk"));
        }
        let addrs = a
            .ok_or_else(|| bad("missing a"))?
            .split(',')
            .filter(|s| !s.is_empty())
            .take(MAX_PAIR_ADDRS + 1)
            .map(|s| s.parse::<SocketAddr>().map_err(|_| bad("bad address")))
            .collect::<Result<Vec<_>, _>>()?;
        if addrs.is_empty() || addrs.len() > MAX_PAIR_ADDRS {
            return Err(bad("address count"));
        }
        let expires_unix = exp
            .ok_or_else(|| bad("missing exp"))?
            .parse()
            .map_err(|_| bad("bad exp"))?;
        Ok(PairingUri {
            device_id,
            public_key,
            psk,
            addrs,
            expires_unix,
        })
    }

    pub fn is_expired(&self, now_unix: u64) -> bool {
        now_unix > self.expires_unix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PairingUri {
        let pk = [3u8; 32];
        PairingUri {
            device_id: DeviceId::from_public_key(&pk),
            public_key: pk,
            psk: [9u8; 32],
            addrs: vec![
                "192.168.1.20:47820".parse().unwrap(),
                "[fe80::1]:47820".parse().unwrap(),
            ],
            expires_unix: 1_800_000_000,
        }
    }

    #[test]
    fn roundtrip() {
        let p = sample();
        let s = p.to_uri();
        assert!(s.starts_with("meshlink://pair?v=1&id="));
        assert_eq!(PairingUri::parse(&s).unwrap(), p);
        assert!(
            !format!("{p:?}").contains("psk:"),
            "debug output must not leak the psk"
        );
    }

    #[test]
    fn rejects_tampering() {
        let s = sample().to_uri();
        let other_pk = BASE64URL_NOPAD.encode(&[4u8; 32]);
        let tampered = s.replace(&BASE64URL_NOPAD.encode(&[3u8; 32]), &other_pk);
        assert!(PairingUri::parse(&tampered).is_err(), "id/pk binding");
        assert!(PairingUri::parse(&s.replace("v=1", "v=2")).is_err());
        assert!(PairingUri::parse("https://example.com").is_err());
        assert!(PairingUri::parse(&s.replace("&exp=", "&x=")).is_err());
    }

    #[test]
    fn expiry() {
        let p = sample();
        assert!(!p.is_expired(p.expires_unix));
        assert!(p.is_expired(p.expires_unix + 1));
    }
}
