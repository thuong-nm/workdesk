//! Where the refresh token is kept. The app implements [`CredentialStore`] over the OS keychain (service
//! `io.github.thuongnm.workdesk`, one entry per server URL); core ships only [`MemoryCredentialStore`] (tests, and
//! the app's fallback when no keychain exists: the sign-in then lasts until the app quits). There is deliberately
//! no file-based store (DECISIONS D31).

use std::collections::HashMap;
use std::sync::Mutex;

/// A credential store failure. The message is readable and never contains a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct CredentialError(pub String);

/// Secret key/value storage for refresh tokens. The key is the normalized server URL
/// ([`super::ApiClient::credential_key`]). Implementations must never log or `Debug`-print values.
pub trait CredentialStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError>;
    fn set(&self, key: &str, value: &str) -> Result<(), CredentialError>;
    fn delete(&self, key: &str) -> Result<(), CredentialError>;
}

/// Credentials kept in memory only (lost when the process exits).
#[derive(Default)]
pub struct MemoryCredentialStore {
    values: Mutex<HashMap<String, String>>,
}

impl MemoryCredentialStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for MemoryCredentialStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MemoryCredentialStore { .. }")
    }
}

impl CredentialStore for MemoryCredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
        Ok(self
            .values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), CredentialError> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), CredentialError> {
        self.values
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip_and_redacted_debug() {
        let s = MemoryCredentialStore::new();
        assert_eq!(s.get("k").unwrap(), None);
        s.set("k", "secret-value").unwrap();
        assert_eq!(s.get("k").unwrap().as_deref(), Some("secret-value"));
        assert!(!format!("{s:?}").contains("secret-value"));
        s.delete("k").unwrap();
        s.delete("k").unwrap();
        assert_eq!(s.get("k").unwrap(), None);
    }
}
