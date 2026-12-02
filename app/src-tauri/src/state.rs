use std::path::PathBuf;
use std::sync::Mutex;

use workdesk_core::Store;

use crate::error::{CmdError, CmdResult};

/// The app's single database connection. Commands and the change watcher share it, so the app's own writes
/// never look like outside changes (`PRAGMA data_version` only moves for other connections).
pub struct AppState {
    pub db_path: Option<PathBuf>,
    store: Mutex<Result<Store, String>>,
}

impl AppState {
    /// Opens the database at the default location. A failure is kept and reported by every command, so the
    /// UI can show it instead of a blank window.
    pub fn open() -> Self {
        let path = workdesk_core::default_db_path();
        let store = match &path {
            Ok(p) => Store::open(p).map_err(|e| format!("{e} ({})", p.display())),
            Err(e) => Err(e.to_string()),
        };
        match &store {
            Ok(_) => tracing::info!(path = ?path.as_ref().ok(), "database open"),
            Err(e) => tracing::error!("can't open the database: {e}"),
        }
        AppState {
            db_path: path.ok(),
            store: Mutex::new(store),
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        AppState {
            db_path: None,
            store: Mutex::new(Ok(Store::open_in_memory().unwrap())),
        }
    }

    /// Runs `f` with the store.
    pub fn with<T>(&self, f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>) -> CmdResult<T> {
        let mut guard = self.store.lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_mut() {
            Ok(store) => Ok(f(store)?),
            Err(e) => Err(CmdError::new("storage", e.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_reach_the_store() {
        let state = AppState::in_memory();
        let cols = state
            .with(|s| workdesk_core::board::list_columns(s))
            .unwrap();
        assert_eq!(cols.len(), 5);
    }
}
