//! MeshLink cryptographic layer (AGENTS.md §3.7–§3.8, ARCHITECTURE_PLAN.md §2.5 & §5.2).
//!
//! - Static X25519 identity keypair; `DeviceId = SHA-256(pubkey)[0..16]`.
//! - Noise protocol (`snow`):
//!   - `Noise_XXpsk3_25519_AESGCM_SHA256` for QR pairing.
//!   - `Noise_XX_25519_AESGCM_SHA256` + 6-digit BLAKE2s SAS for camera-less pairing.
//!   - `Noise_IK_25519_AESGCM_SHA256` for 1-RTT reconnect to paired peers.
//! - Rekey every 1 h or 2^20 messages.
//! - BLE wake rotating HMAC-SHA256 tag, signed `CMD`, replay cache, and AES-256-GCM `RESP`.
//! - `SecretStore` trait for OS secure storage (Keychain / DPAPI / Android Keystore).
#![forbid(unsafe_code)]

pub mod ble;
pub mod noise;
pub mod store;

use thiserror::Error;

pub use noise::{
    derive_pair_key, Handshake, IdentityKeyPair, NoiseSession, PATTERN_IK, PATTERN_XX,
    PATTERN_XXPSK3, REKEY_MAX_AGE, REKEY_MAX_MSGS,
};
pub use store::{MemorySecretStore, SecretStore};

/// Cryptographic and key-store errors.
#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("noise protocol error: {0}")]
    Noise(#[from] snow::Error),
    #[error("rng error: {0}")]
    Rng(String),
    #[error("plaintext length {0} exceeds MAX_PLAINTEXT")]
    PlaintextTooLarge(usize),
    #[error("ciphertext length {0} invalid")]
    CiphertextInvalid(usize),
    #[error("remote static key mismatch")]
    PeerKeyMismatch,
    #[error("remote static key not available")]
    MissingRemoteKey,
    #[error("authentication failed")]
    AuthFailed,
    #[error("timestamp outside allowed skew")]
    TimestampSkew,
    #[error("replayed nonce")]
    ReplayedNonce,
    #[error("aead error")]
    Aead,
    #[error("protocol codec error: {0}")]
    Proto(#[from] meshlink_proto::ProtoError),
    #[error("secret store error: {0}")]
    Store(String),
}

/// Fill `dest` with OS cryptographically secure random bytes.
pub fn fill_random(dest: &mut [u8]) -> Result<(), CryptoError> {
    getrandom::fill(dest).map_err(|e| CryptoError::Rng(e.to_string()))
}

/// Generate a random 32-byte secret (e.g. pairing PSK or mesh key).
pub fn random_key32() -> Result<[u8; 32], CryptoError> {
    let mut k = [0u8; 32];
    fill_random(&mut k)?;
    Ok(k)
}
