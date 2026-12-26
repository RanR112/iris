//! Windows Credential Manager storage for provider API keys.
//!
//! Secrets are stored under the generic credential target `Iris` with a
//! per-provider user key (e.g. `provider:openai-compatible:api_key`). Keys are
//! never written to `config.toml`, SQLite, or logs.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use keyring::{Entry, Error as KeyringError};

pub const CREDENTIAL_SERVICE: &str = "Iris";

/// Keyring username used for a provider's API key.
pub fn provider_api_key_entry(provider_id: &str) -> String {
    format!("provider:{provider_id}:api_key")
}

/// Keyring username used for the remote relay worker token.
pub fn relay_worker_token_entry() -> String {
    "relay:worker_token".to_string()
}

/// Abstract credential storage so tests and non-Windows builds can substitute
/// an in-memory implementation.
pub trait CredentialStore: Send + Sync {
    fn set(&self, key: &str, secret: &str) -> Result<()>;
    fn get(&self, key: &str) -> Result<Option<String>>;
    fn delete(&self, key: &str) -> Result<()>;
    /// Whether the underlying platform store is expected to be available.
    fn is_platform_store(&self) -> bool {
        false
    }
}

/// Windows Credential Manager implementation backed by `keyring`'s native
/// Windows credential store.
#[derive(Debug, Clone)]
pub struct WindowsCredentialStore {
    service: String,
}

impl Default for WindowsCredentialStore {
    fn default() -> Self {
        Self {
            service: CREDENTIAL_SERVICE.to_string(),
        }
    }
}

impl WindowsCredentialStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &str) -> Result<Entry> {
        if key.trim().is_empty() {
            return Err(anyhow!("credential key must not be empty"));
        }
        Entry::new(&self.service, key).context("opening Windows Credential Manager")
    }
}

impl CredentialStore for WindowsCredentialStore {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        if secret.trim().is_empty() {
            return Err(anyhow!("secret must not be empty"));
        }
        self.entry(key)?
            .set_password(secret)
            .context("saving secret to Windows Credential Manager")
    }

    fn get(&self, key: &str) -> Result<Option<String>> {
        match self.entry(key)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(err) => Err(anyhow!("reading Windows Credential Manager: {err}")),
        }
    }

    fn delete(&self, key: &str) -> Result<()> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(err) => Err(anyhow!("deleting from Windows Credential Manager: {err}")),
        }
    }

    fn is_platform_store(&self) -> bool {
        true
    }
}

/// In-memory store for tests and headless smoke checks.
#[derive(Debug, Default)]
pub struct InMemoryCredentialStore {
    entries: Mutex<HashMap<String, String>>,
}

impl CredentialStore for InMemoryCredentialStore {
    fn set(&self, key: &str, secret: &str) -> Result<()> {
        if key.trim().is_empty() || secret.trim().is_empty() {
            return Err(anyhow!("credential key and secret must not be empty"));
        }
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(key.to_string(), secret.to_string());
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(key)
            .cloned())
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_roundtrip() {
        let store = InMemoryCredentialStore::default();
        let key = provider_api_key_entry("openai-compatible");
        assert_eq!(store.get(&key).unwrap(), None);
        store.set(&key, "sk-test").unwrap();
        assert_eq!(store.get(&key).unwrap().as_deref(), Some("sk-test"));
        store.delete(&key).unwrap();
        assert_eq!(store.get(&key).unwrap(), None);
    }

    #[test]
    fn windows_credential_manager_roundtrip() {
        if !cfg!(windows) {
            return;
        }
        let store = WindowsCredentialStore::new(format!(
            "{}::test::{}",
            CREDENTIAL_SERVICE,
            iris_test_suffix()
        ));
        let key = provider_api_key_entry("test");
        assert_eq!(store.get(&key).unwrap(), None);
        store.set(&key, "secret-value").unwrap();
        assert_eq!(store.get(&key).unwrap().as_deref(), Some("secret-value"));
        store.delete(&key).unwrap();
        assert_eq!(store.get(&key).unwrap(), None);
    }

    fn iris_test_suffix() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_string())
    }
}
