use std::path::PathBuf;
use std::sync::Arc;

use workdesk_core::Store;

use crate::error::CmdResult;
use crate::profiles::Profiles;

/// The app's state: the active profile and its database connection (see [`Profiles`]). Commands and the change
/// watcher share the one connection, so the app's own writes never look like outside changes (`PRAGMA
/// data_version` only moves for other connections — the MCP server and the sync engine).
pub struct AppState {
    pub profiles: Arc<Profiles>,
}

impl AppState {
    pub fn new(profiles: Profiles) -> Self {
        AppState {
            profiles: Arc::new(profiles),
        }
    }

    /// Runs `f` with the active database. Never waits for the network.
    pub fn with<T>(&self, f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>) -> CmdResult<T> {
        self.profiles.db().with(f)
    }

    /// Runs `f` with the active database when it is an account's; the local profile gets `needs_account`.
    pub fn with_account<T>(
        &self,
        f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>,
    ) -> CmdResult<T> {
        self.profiles.db().with_account(f)
    }

    /// The file of the active database.
    pub fn db_path(&self) -> Option<PathBuf> {
        self.profiles.db().path()
    }

    /// `(store generation, PRAGMA data_version)` for the change watcher.
    pub fn data_version(&self) -> Option<(u64, i64)> {
        self.profiles.db().data_version()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Options;
    use workdesk_core::account::MemoryCredentialStore;
    use workdesk_core::profile::DataDir;

    #[tokio::test]
    async fn commands_reach_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let options = Options::new(
            Arc::new(MemoryCredentialStore::new()),
            false,
            Arc::new(|_: crate::profiles::AppEvent| {}),
            Arc::new(|_: &str| Ok(())),
            tokio::runtime::Handle::current(),
        );
        let state = AppState::new(Profiles::open_in(Ok(DataDir::new(dir.path())), options));
        let cols = state
            .with(|s| workdesk_core::board::list_columns(s, None))
            .unwrap();
        assert_eq!(cols.len(), 5);
        assert_eq!(state.db_path(), Some(dir.path().join("workdesk.db")));
    }
}
