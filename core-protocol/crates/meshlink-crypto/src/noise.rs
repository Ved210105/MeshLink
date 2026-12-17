//! Noise handshakes (`XXpsk3`, `XX` + 6-digit SAS, `IK`) and transport session with rekey policy.

use std::time::{Duration, Instant};

use blake2::{Blake2s256, Digest};
use meshlink_proto::limits::{MAX_NOISE_MSG, MAX_PLAINTEXT, NOISE_TAG_LEN};
use meshlink_proto::DeviceId;
use sha2::Sha256;

use crate::CryptoError;

/// Noise pattern for QR pairing (one-time 256-bit PSK).
pub const PATTERN_XXPSK3: &str = "Noise_XXpsk3_25519_AESGCM_SHA256";
/// Noise pattern for camera-less pairing (verified via 6-digit SAS).
pub const PATTERN_XX: &str = "Noise_XX_25519_AESGCM_SHA256";
/// Noise pattern for 1-RTT reconnect to an already paired peer.
pub const PATTERN_IK: &str = "Noise_IK_25519_AESGCM_SHA256";

/// Rekey after 2^20 messages sent in one direction (AGENTS.md §3.7).
pub const REKEY_MAX_MSGS: u64 = 1 << 20;
/// Rekey after 1 hour (AGENTS.md §3.7).
pub const REKEY_MAX_AGE: Duration = Duration::from_secs(3600);

/// Static X25519 identity keypair of a MeshLink node.
#[derive(Clone, PartialEq, Eq)]
pub struct IdentityKeyPair {
    private: [u8; 32],
    public: [u8; 32],
}

impl core::fmt::Debug for IdentityKeyPair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("IdentityKeyPair")
            .field("device_id", &self.device_id())
            .finish_non_exhaustive()
    }
}

impl IdentityKeyPair {
    /// Generate a fresh X25519 static keypair using the OS CSPRNG.
    pub fn generate() -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_IK.parse()?;
        let kp = snow::Builder::new(params).generate_keypair()?;
        let private: [u8; 32] = kp
            .private
            .try_into()
            .map_err(|_| CryptoError::Rng("unexpected private key len".into()))?;
        let public: [u8; 32] = kp
            .public
            .try_into()
            .map_err(|_| CryptoError::Rng("unexpected public key len".into()))?;
        Ok(Self { private, public })
    }

    /// Reconstruct from persisted raw 32-byte private and public keys.
    pub fn from_bytes(private: [u8; 32], public: [u8; 32]) -> Self {
        Self { private, public }
    }

    /// Serialize to 64 bytes (`private || public`) for encrypted storage in OS secret store.
    pub fn to_secret_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.private);
        out[32..].copy_from_slice(&self.public);
        out
    }

    /// Deserialize from 64 bytes produced by [`Self::to_secret_bytes`].
    pub fn from_secret_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        if bytes.len() != 64 {
            return Err(CryptoError::Store(format!(
                "expected 64-byte keypair, got {}",
                bytes.len()
            )));
        }
        let mut private = [0u8; 32];
        let mut public = [0u8; 32];
        private.copy_from_slice(&bytes[..32]);
        public.copy_from_slice(&bytes[32..]);
        Ok(Self { private, public })
    }

    pub fn private_key(&self) -> &[u8; 32] {
        &self.private
    }

    pub fn public_key(&self) -> &[u8; 32] {
        &self.public
    }

    pub fn device_id(&self) -> DeviceId {
        DeviceId::from_public_key(&self.public)
    }
}

/// Derive a 32-byte pairwise key from the Noise handshake hash for BLE wake authentication.
pub fn derive_pair_key(handshake_hash: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"meshlink-pair-v1");
    h.update(handshake_hash);
    h.finalize().into()
}

/// Compute the 6-digit SAS from a Noise handshake hash:
/// `u32(BLAKE2s(handshake_hash)[0..4]) mod 10^6` (ARCHITECTURE_PLAN.md §2.5).
pub fn sas_from_handshake_hash(handshake_hash: &[u8]) -> u32 {
    let digest = Blake2s256::digest(handshake_hash);
    let val = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    val % 1_000_000
}

/// Format a 6-digit SAS code with leading zeros (e.g. `"042719"`).
pub fn format_sas(sas: u32) -> String {
    format!("{:06}", sas % 1_000_000)
}

/// In-progress Noise handshake.
pub struct Handshake {
    state: snow::HandshakeState,
    expected_remote_pk: Option<[u8; 32]>,
}

impl Handshake {
    /// Start an `XXpsk3` initiator (QR scanner). Pins the responder's static key from the QR.
    pub fn initiator_xxpsk3(
        local: &IdentityKeyPair,
        psk: &[u8; 32],
        expected_remote_pk: [u8; 32],
    ) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_XXPSK3.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .psk(3, psk)?
            .build_initiator()?;
        Ok(Self {
            state,
            expected_remote_pk: Some(expected_remote_pk),
        })
    }

    /// Start an `XXpsk3` responder (QR displayer).
    pub fn responder_xxpsk3(local: &IdentityKeyPair, psk: &[u8; 32]) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_XXPSK3.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .psk(3, psk)?
            .build_responder()?;
        Ok(Self {
            state,
            expected_remote_pk: None,
        })
    }

    /// Start an `XX` initiator (camera-less SAS pairing).
    pub fn initiator_xx(local: &IdentityKeyPair) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_XX.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .build_initiator()?;
        Ok(Self {
            state,
            expected_remote_pk: None,
        })
    }

    /// Start an `XX` responder (camera-less SAS pairing).
    pub fn responder_xx(local: &IdentityKeyPair) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_XX.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .build_responder()?;
        Ok(Self {
            state,
            expected_remote_pk: None,
        })
    }

    /// Start an `IK` initiator (1-RTT reconnect to a known paired peer).
    pub fn initiator_ik(local: &IdentityKeyPair, remote_pk: [u8; 32]) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_IK.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .remote_public_key(&remote_pk)?
            .build_initiator()?;
        Ok(Self {
            state,
            expected_remote_pk: Some(remote_pk),
        })
    }

    /// Start an `IK` responder (accepts 1-RTT reconnect; caller must verify `remote_public_key`
    /// against its paired-peer table immediately after the first `read_message`).
    pub fn responder_ik(local: &IdentityKeyPair) -> Result<Self, CryptoError> {
        let params: snow::params::NoiseParams = PATTERN_IK.parse()?;
        let state = snow::Builder::new(params)
            .local_private_key(local.private_key())?
            .build_responder()?;
        Ok(Self {
            state,
            expected_remote_pk: None,
        })
    }

    pub fn is_my_turn(&self) -> bool {
        self.state.is_my_turn()
    }

    pub fn is_finished(&self) -> bool {
        self.state.is_handshake_finished()
    }

    /// Write the next handshake message (with optional payload).
    pub fn write_message(&mut self, payload: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; MAX_NOISE_MSG];
        let n = self.state.write_message(payload, &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    /// Read and authenticate the next handshake message, returning any embedded payload.
    pub fn read_message(&mut self, msg: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut buf = vec![0u8; MAX_NOISE_MSG];
        let n = self.state.read_message(msg, &mut buf)?;
        buf.truncate(n);
        Ok(buf)
    }

    /// Remote static public key once received during the handshake.
    pub fn remote_public_key(&self) -> Option<[u8; 32]> {
        self.state
            .get_remote_static()
            .and_then(|s| s.try_into().ok())
    }

    /// 6-digit SAS string for out-of-band confirmation in camera-less `XX` pairing.
    pub fn sas_code(&self) -> String {
        format_sas(sas_from_handshake_hash(self.state.get_handshake_hash()))
    }

    /// Raw handshake hash (used to derive pairwise BLE wake keys).
    pub fn handshake_hash(&self) -> Vec<u8> {
        self.state.get_handshake_hash().to_vec()
    }

    /// Transition into encrypted transport mode, verifying any pinned remote static key.
    pub fn into_transport(self) -> Result<NoiseSession, CryptoError> {
        let remote_pk = self
            .remote_public_key()
            .ok_or(CryptoError::MissingRemoteKey)?;
        if let Some(expected) = self.expected_remote_pk {
            if remote_pk != expected {
                return Err(CryptoError::PeerKeyMismatch);
            }
        }
        let handshake_hash = self.state.get_handshake_hash().to_vec();
        let transport = self.state.into_transport_mode()?;
        Ok(NoiseSession {
            transport,
            remote_pk,
            handshake_hash,
            sent_msgs: 0,
            recv_msgs: 0,
            last_rekey: Instant::now(),
        })
    }
}

/// Active Noise transport session (AES-256-GCM).
pub struct NoiseSession {
    transport: snow::TransportState,
    remote_pk: [u8; 32],
    handshake_hash: Vec<u8>,
    sent_msgs: u64,
    recv_msgs: u64,
    last_rekey: Instant,
}

impl NoiseSession {
    pub fn remote_public_key(&self) -> &[u8; 32] {
        &self.remote_pk
    }

    pub fn remote_device_id(&self) -> DeviceId {
        DeviceId::from_public_key(&self.remote_pk)
    }

    pub fn pair_key(&self) -> [u8; 32] {
        derive_pair_key(&self.handshake_hash)
    }

    pub fn sent_messages(&self) -> u64 {
        self.sent_msgs
    }

    pub fn received_messages(&self) -> u64 {
        self.recv_msgs
    }

    /// `true` when the session should send a `REKEY` control frame and call `rekey_outgoing`.
    pub fn needs_rekey(&self) -> bool {
        self.sent_msgs >= REKEY_MAX_MSGS || self.last_rekey.elapsed() >= REKEY_MAX_AGE
    }

    /// Encrypt one frame (≤ `MAX_PLAINTEXT` bytes) into a Noise transport message (≤ 65 535 bytes).
    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(CryptoError::PlaintextTooLarge(plaintext.len()));
        }
        let mut out = vec![0u8; plaintext.len() + NOISE_TAG_LEN];
        let n = self.transport.write_message(plaintext, &mut out)?;
        out.truncate(n);
        self.sent_msgs = self.sent_msgs.saturating_add(1);
        Ok(out)
    }

    /// Decrypt one Noise transport message back into a frame.
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
        if ciphertext.len() < NOISE_TAG_LEN || ciphertext.len() > MAX_NOISE_MSG {
            return Err(CryptoError::CiphertextInvalid(ciphertext.len()));
        }
        let mut out = vec![0u8; ciphertext.len() - NOISE_TAG_LEN];
        let n = self.transport.read_message(ciphertext, &mut out)?;
        out.truncate(n);
        self.recv_msgs = self.recv_msgs.saturating_add(1);
        Ok(out)
    }

    /// Advance the outgoing symmetric key (must be called immediately after sending `REKEY`).
    pub fn rekey_outgoing(&mut self) {
        self.transport.rekey_outgoing();
        self.sent_msgs = 0;
        self.last_rekey = Instant::now();
    }

    /// Advance the incoming symmetric key (must be called immediately after receiving `REKEY`).
    pub fn rekey_incoming(&mut self) {
        self.transport.rekey_incoming();
        self.recv_msgs = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random_key32;

    fn run_handshake(mut init: Handshake, mut resp: Handshake) -> (NoiseSession, NoiseSession) {
        while !init.is_finished() || !resp.is_finished() {
            if init.is_my_turn() {
                let m = init.write_message(&[]).unwrap();
                resp.read_message(&m).unwrap();
            } else {
                let m = resp.write_message(&[]).unwrap();
                init.read_message(&m).unwrap();
            }
        }
        (
            init.into_transport().unwrap(),
            resp.into_transport().unwrap(),
        )
    }

    #[test]
    fn xxpsk3_qr_pairing_and_transport_roundtrip() {
        let a = IdentityKeyPair::generate().unwrap();
        let b = IdentityKeyPair::generate().unwrap();
        let psk = random_key32().unwrap();

        let init = Handshake::initiator_xxpsk3(&a, &psk, *b.public_key()).unwrap();
        let resp = Handshake::responder_xxpsk3(&b, &psk).unwrap();
        let (mut sa, mut sb) = run_handshake(init, resp);

        assert_eq!(sa.remote_device_id(), b.device_id());
        assert_eq!(sb.remote_device_id(), a.device_id());
        assert_eq!(sa.pair_key(), sb.pair_key());

        let ct = sa.encrypt(b"hello meshlink").unwrap();
        assert_eq!(sb.decrypt(&ct).unwrap(), b"hello meshlink");
        let ct2 = sb.encrypt(b"ack").unwrap();
        assert_eq!(sa.decrypt(&ct2).unwrap(), b"ack");
    }

    #[test]
    fn xxpsk3_rejects_wrong_psk_and_wrong_pinned_key() {
        let a = IdentityKeyPair::generate().unwrap();
        let b = IdentityKeyPair::generate().unwrap();
        let c = IdentityKeyPair::generate().unwrap();
        let psk1 = random_key32().unwrap();
        let psk2 = random_key32().unwrap();

        // Wrong PSK fails during handshake message 3.
        let mut init = Handshake::initiator_xxpsk3(&a, &psk1, *b.public_key()).unwrap();
        let mut resp = Handshake::responder_xxpsk3(&b, &psk2).unwrap();
        let m1 = init.write_message(&[]).unwrap();
        resp.read_message(&m1).unwrap();
        let m2 = resp.write_message(&[]).unwrap();
        init.read_message(&m2).unwrap();
        let m3 = init.write_message(&[]).unwrap();
        assert!(resp.read_message(&m3).is_err());

        // Wrong pinned static key fails at into_transport.
        let mut init = Handshake::initiator_xxpsk3(&a, &psk1, *c.public_key()).unwrap();
        let mut resp = Handshake::responder_xxpsk3(&b, &psk1).unwrap();
        let m1 = init.write_message(&[]).unwrap();
        resp.read_message(&m1).unwrap();
        let m2 = resp.write_message(&[]).unwrap();
        init.read_message(&m2).unwrap();
        let m3 = init.write_message(&[]).unwrap();
        resp.read_message(&m3).unwrap();
        assert!(matches!(
            init.into_transport(),
            Err(CryptoError::PeerKeyMismatch)
        ));
    }

    #[test]
    fn xx_sas_matches_on_both_sides() {
        let a = IdentityKeyPair::generate().unwrap();
        let b = IdentityKeyPair::generate().unwrap();
        let mut init = Handshake::initiator_xx(&a).unwrap();
        let mut resp = Handshake::responder_xx(&b).unwrap();
        let m1 = init.write_message(&[]).unwrap();
        resp.read_message(&m1).unwrap();
        let m2 = resp.write_message(&[]).unwrap();
        init.read_message(&m2).unwrap();
        let m3 = init.write_message(&[]).unwrap();
        resp.read_message(&m3).unwrap();

        let sas_a = init.sas_code();
        let sas_b = resp.sas_code();
        assert_eq!(sas_a.len(), 6);
        assert_eq!(sas_a, sas_b);
    }

    #[test]
    fn ik_reconnect_rekey_and_replay_rejection() {
        let a = IdentityKeyPair::generate().unwrap();
        let b = IdentityKeyPair::generate().unwrap();
        let init = Handshake::initiator_ik(&a, *b.public_key()).unwrap();
        let resp = Handshake::responder_ik(&b).unwrap();
        let (mut sa, mut sb) = run_handshake(init, resp);

        let ct = sa.encrypt(b"msg1").unwrap();
        assert_eq!(sb.decrypt(&ct).unwrap(), b"msg1");
        // Replay of the exact same ciphertext must fail (Noise nonce incremented).
        assert!(sb.decrypt(&ct).is_err());

        // Rekey both sides in sync.
        sa.rekey_outgoing();
        sb.rekey_incoming();
        let ct2 = sa.encrypt(b"after rekey").unwrap();
        assert_eq!(sb.decrypt(&ct2).unwrap(), b"after rekey");

        // Tampered ciphertext must fail (session must be closed on decryption failure).
        let mut bad = sa.encrypt(b"msg2").unwrap();
        bad[0] ^= 0x01;
        assert!(sb.decrypt(&bad).is_err());
    }

    #[test]
    fn keypair_secret_bytes_roundtrip() {
        let kp = IdentityKeyPair::generate().unwrap();
        let raw = kp.to_secret_bytes();
        let kp2 = IdentityKeyPair::from_secret_bytes(&raw).unwrap();
        assert_eq!(kp, kp2);
        assert!(IdentityKeyPair::from_secret_bytes(&[0u8; 32]).is_err());
    }
}
