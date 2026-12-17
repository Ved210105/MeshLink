//! macOS Keychain secret store via `security-framework` (AGENTS.md §3.8).

use meshlink_crypto::{CryptoError, SecretStore};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const SERVICE: &str = "dev.meshlink.agent";

pub struct KeychainStore;

impl KeychainStore {
    pub fn new() -> Self {
        Self
    }
}

impl SecretStore for KeychainStore {
    fn load_secret(&self, name: &str) -> Result<Option<Vec<u8>>, CryptoError> {
        match get_generic_password(SERVICE, name) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.code() == -25300 => Ok(None), // errSecItemNotFound
            Err(e) => Err(CryptoError::Store(format!("keychain read: {e}"))),
        }
    }

    fn save_secret(&self, name: &str, data: &[u8]) -> Result<(), CryptoError> {
        set_generic_password(SERVICE, name, data)
            .map_err(|e| CryptoError::Store(format!("keychain write: {e}")))
    }

    fn delete_secret(&self, name: &str) -> Result<(), CryptoError> {
        match delete_generic_password(SERVICE, name) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            Err(e) => Err(CryptoError::Store(format!("keychain delete: {e}"))),
        }
    }
}
