//! Platform-agnostic secret storage trait (Keychain on macOS, DPAPI on Windows, Keystore on Android).

use std::collections::HashMap;
use std::sync::Mutex;

use crate::{CryptoError, IdentityKeyPair};

/// Key name used to store the node's static X25519 identity keypair.
pub const IDENTITY_KEY_NAME: &str = "meshlink.identity.v1";

/// Abstraction over OS secure storage (AGENTS.md §3.8).
pub trait SecretStore: Send + Sync {
    fn load_secret(&self, name: &str) -> Result<Option<Vec<u8>>, CryptoError>;
    fn save_secret(&self, name: &str, data: &[u8]) -> Result<(), CryptoError>;
    fn delete_secret(&self, name: &str) -> Result<(), CryptoError>;
}

/// Load the node's static identity keypair from `store`, or generate and persist a new one.
pub fn load_or_create_identity(store: &dyn SecretStore) -> Result<IdentityKeyPair, CryptoError> {
    if let Some(bytes) = store.load_secret(IDENTITY_KEY_NAME)? {
        return IdentityKeyPair::from_secret_bytes(&bytes);
    }
    let kp = IdentityKeyPair::generate()?;
    store.save_secret(IDENTITY_KEY_NAME, &kp.to_secret_bytes())?;
    Ok(kp)
}

/// In-memory `SecretStore` for unit tests.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    inner: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn load_secret(&self, name: &str) -> Result<Option<Vec<u8>>, CryptoError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| CryptoError::Store("lock poisoned".into()))?;
        Ok(guard.get(name).cloned())
    }

    fn save_secret(&self, name: &str, data: &[u8]) -> Result<(), CryptoError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| CryptoError::Store("lock poisoned".into()))?;
        guard.insert(name.to_owned(), data.to_vec());
        Ok(())
    }

    fn delete_secret(&self, name: &str) -> Result<(), CryptoError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| CryptoError::Store("lock poisoned".into()))?;
        guard.remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_or_create_persists_identity() {
        let store = MemorySecretStore::new();
        let kp1 = load_or_create_identity(&store).unwrap();
        let kp2 = load_or_create_identity(&store).unwrap();
        assert_eq!(kp1, kp2);
    }
}
