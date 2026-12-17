//! Windows DPAPI secret store (`CryptProtectData` / `CryptUnprotectData`, AGENTS.md §3.8).

use std::path::PathBuf;

use meshlink_crypto::{CryptoError, SecretStore};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

pub struct DpapiStore {
    dir: PathBuf,
}

impl DpapiStore {
    pub fn new() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            dir: base.join("MeshLink").join("secrets"),
        }
    }

    fn path_for(&self, name: &str) -> PathBuf {
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.dir.join(format!("{safe}.dpapi"))
    }
}

impl SecretStore for DpapiStore {
    fn load_secret(&self, name: &str) -> Result<Option<Vec<u8>>, CryptoError> {
        let path = self.path_for(name);
        let encrypted = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(CryptoError::Store(format!("dpapi read: {e}"))),
        };
        let input = CRYPT_INTEGER_BLOB {
            cbData: encrypted.len() as u32,
            pbData: encrypted.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` points to valid `encrypted` bytes for the duration of the call;
        // `output.pbData` is freed with `LocalFree` immediately after copying.
        unsafe {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .map_err(|e| CryptoError::Store(format!("CryptUnprotectData: {e}")))?;
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
            Ok(Some(slice))
        }
    }

    fn save_secret(&self, name: &str, data: &[u8]) -> Result<(), CryptoError> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| CryptoError::Store(format!("dpapi mkdir: {e}")))?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` points to valid `data` bytes; `output.pbData` is freed with `LocalFree`.
        let encrypted = unsafe {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .map_err(|e| CryptoError::Store(format!("CryptProtectData: {e}")))?;
            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
            slice
        };
        std::fs::write(self.path_for(name), encrypted)
            .map_err(|e| CryptoError::Store(format!("dpapi write: {e}")))
    }

    fn delete_secret(&self, name: &str) -> Result<(), CryptoError> {
        match std::fs::remove_file(self.path_for(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CryptoError::Store(format!("dpapi delete: {e}"))),
        }
    }
}
