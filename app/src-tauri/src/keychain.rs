//! The OS keychain as the account client's [`CredentialStore`] (`docs/sync-protocol.md` → Profiles and files,
//! DECISIONS D31): service `io.github.thuongnm.workdesk`, one entry per credential key (the normalized server URL).
//!
//! `keyring` picks the native store of each target: Keychain Services on macOS, the Credential Manager on Windows and
//! the Secret Service on Linux (pure Rust over D-Bus; nothing to install). When no keychain answers — e.g. WSL or a
//! headless Linux without a Secret Service — the app keeps the refresh token in memory only
//! ([`MemoryCredentialStore`]) and tells the user that sign-in won't be remembered. There is no file fallback.
//!
//! Values never reach logs, `Debug` output or error messages.

use std::sync::Arc;
use std::time::Duration;

use workdesk_core::account::{CredentialError, CredentialStore, MemoryCredentialStore};

/// The keychain service name (= the app identifier).
pub const SERVICE: &str = workdesk_core::APP_ID;

/// How long startup waits for the keychain to answer (a Secret Service that is being activated can hang).
const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// A key that is never written: reading it checks that the keychain answers without touching a real entry.
const PROBE_KEY: &str = "workdesk-keychain-probe";

/// Refresh tokens in the OS keychain.
pub struct KeychainStore {
    _private: (),
}

impl std::fmt::Debug for KeychainStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeychainStore { .. }")
    }
}

fn entry(key: &str) -> Result<keyring::Entry, CredentialError> {
    keyring::Entry::new(SERVICE, key).map_err(|e| describe(&e))
}

/// A keychain error as a sentence. Never quotes stored data (`BadEncoding` / `BadDataFormat` carry the bytes).
fn describe(e: &keyring::Error) -> CredentialError {
    use keyring::Error as E;
    CredentialError(match e {
        E::NoEntry => "nothing is stored".into(),
        E::NoDefaultStore => "this computer has no keychain".into(),
        E::NoStorageAccess(err) => format!("the keychain is locked or can't be reached ({err})"),
        E::PlatformFailure(err) => format!("the keychain failed ({err})"),
        E::BadEncoding(_) | E::BadDataFormat(..) => "the stored sign-in can't be read".into(),
        E::Ambiguous(_) => "the keychain holds several sign-ins for this server".into(),
        E::TooLong(..) | E::Invalid(..) => "the keychain refused the entry".into(),
        other => format!("the keychain failed ({other})"),
    })
}

impl CredentialStore for KeychainStore {
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
        match entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(describe(&e)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), CredentialError> {
        entry(key)?.set_password(value).map_err(|e| describe(&e))
    }

    fn delete(&self, key: &str) -> Result<(), CredentialError> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(describe(&e)),
        }
    }
}

/// Checks that the keychain answers: the platform store can be opened and an entry can be read. Runs on its own
/// thread so a keychain that never answers can't hold up startup for more than `timeout`.
fn probe(timeout: Duration) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("keychain-probe".into())
        .spawn(move || {
            let result = keyring::Entry::store_status()
                .as_ref()
                .map_err(|e| describe(e).0)
                .and_then(|()| {
                    KeychainStore { _private: () }
                        .get(PROBE_KEY)
                        .map_err(|e| e.0)
                })
                .map(|_| ());
            let _ = tx.send(result);
        })
        .map_err(|e| format!("can't start the keychain check ({e})"))?;
    rx.recv_timeout(timeout)
        .unwrap_or_else(|_| Err("the keychain did not answer".into()))
}

/// The credential store the app uses, and whether sign-in is remembered across restarts: the OS keychain when it
/// works, else memory only.
pub fn detect() -> (Arc<dyn CredentialStore>, bool) {
    match probe(PROBE_TIMEOUT) {
        Ok(()) => {
            tracing::info!("sign-in is kept in the system keychain");
            (Arc::new(KeychainStore { _private: () }), true)
        }
        Err(why) => {
            tracing::warn!("no usable keychain ({why}); sign-in lasts until Workdesk quits");
            (Arc::new(MemoryCredentialStore::new()), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_never_quote_stored_data() {
        let e = describe(&keyring::Error::BadEncoding(b"refresh-SECRET".to_vec()));
        assert!(!e.0.contains("SECRET"), "{e}");
        assert_eq!(describe(&keyring::Error::NoEntry).0, "nothing is stored");
        assert!(!format!("{:?}", KeychainStore { _private: () }).contains("SECRET"));
    }

    /// Whatever this machine offers, detection returns quickly and never panics (on WSL without a Secret Service it
    /// falls back to memory).
    #[test]
    fn detection_always_gives_a_store() {
        let started = std::time::Instant::now();
        let (store, remembered) = detect();
        assert!(started.elapsed() < PROBE_TIMEOUT + Duration::from_secs(1));
        if !remembered {
            store.set("k", "v").unwrap();
            assert_eq!(store.get("k").unwrap().as_deref(), Some("v"));
        }
    }
}
