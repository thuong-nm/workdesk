use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use rusqlite_migration::{Migrations, M};

use crate::sync::Suppression;
use crate::{Error, Result};

/// The app identifier: names the data folder (the same one Tauri's `app_data_dir` uses).
pub const APP_ID: &str = "io.github.thuongnm.workdesk";
/// File name of the database inside the data folder.
pub const DB_FILE_NAME: &str = "workdesk.db";
/// Overrides the database path (tests, development, a second profile).
pub const DB_ENV: &str = "WORKDESK_DB";

/// Schema migrations, oldest first. APPEND ONLY: a released migration must never change, because installed
/// apps update themselves and must still open databases written by any older version
/// (`tests/migrations.rs` pins the released ones).
pub(crate) static MIGRATIONS: LazyLock<Migrations<'static>> =
    LazyLock::new(|| Migrations::new(MIGRATION_SOURCES.iter().map(|sql| M::up(sql)).collect()));

/// The schema version a fully migrated database has.
pub fn latest_schema_version() -> usize {
    MIGRATION_SOURCES.len()
}

/// The SQL of every migration, in order. APPEND ONLY (see [`MIGRATIONS`]).
pub const MIGRATION_SOURCES: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_app_settings.sql"),
    include_str!("../migrations/0003_sync.sql"),
];

/// The database the app and the MCP server open: the **active** one ([`crate::profile::active_db_path`]).
/// That is `accounts/<user id>/workdesk.db` in the data folder when `profile.json` names a signed-in account, else
/// the local database: `$WORKDESK_DB` if set, else `<OS data dir>/io.github.thuongnm.workdesk/workdesk.db`
/// (Linux `~/.local/share/…`, macOS `~/Library/Application Support/…`, Windows `%APPDATA%\…`). The data folder is
/// the parent of `$WORKDESK_DB` when that is set.
pub fn default_db_path() -> Result<PathBuf> {
    crate::profile::active_db_path()
}

/// `<OS data dir>/io.github.thuongnm.workdesk`: the data folder when `$WORKDESK_DB` is not set.
pub(crate) fn os_data_dir() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| {
        Error::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "this system has no user data folder",
        ))
    })?;
    Ok(base.join(APP_ID))
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// One connection to the Workdesk database. The app and the MCP server each hold their own; SQLite's WAL
/// mode lets both read and write the same file.
pub struct Store {
    conn: Connection,
    workspace_id: String,
    /// Read by `wd_sync_suppressed()` on this connection (see [`crate::sync::stamp`]).
    suppression: Suppression,
}

impl Store {
    /// Opens (creating if needed) the database at `path`, upgrades its schema and seeds a new workspace.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        // WAL: readers don't block the writer, and the app + MCP server can share the file.
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            tracing::warn!(mode, "SQLite refused WAL mode");
        }
        Self::init(conn)
    }

    /// A private in-memory database (tests).
    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Opens the database at [`default_db_path`].
    pub fn open_default() -> Result<Store> {
        Self::open(&default_db_path()?)
    }

    fn init(mut conn: Connection) -> Result<Store> {
        // Another process may hold the write lock for a moment.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // The sync triggers call these, so they must exist before migrations run.
        let suppression = Suppression::default();
        register_functions(&conn, &suppression)?;
        MIGRATIONS.to_latest(&mut conn)?;
        crate::sync::stamp::observe_database(&conn)?;
        let workspace_id = ensure_workspace(&mut conn)?;
        Ok(Store {
            conn,
            workspace_id,
            suppression,
        })
    }

    /// This connection's switch for the sync stamping triggers. Only the sync engine, applying remote records on
    /// its own connection, turns it on.
    pub fn sync_suppression(&self) -> &Suppression {
        &self.suppression
    }

    /// The current (only) workspace. The column exists so several workspaces or sync can come later.
    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Runs `f` in an immediate (write-locking) transaction; commits on `Ok`.
    pub(crate) fn write<T>(&mut self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// SQLite's `data_version`: changes when *another* connection commits to the database. The app polls it
    /// to notice writes made by the MCP server.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    /// The schema version of the open database.
    pub fn schema_version(&self) -> Result<usize> {
        let v: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        Ok(v as usize)
    }
}

fn register_functions(conn: &Connection, suppression: &Suppression) -> Result<()> {
    crate::sync::stamp::register_functions(conn, suppression)?;
    // wd_fold(text): accent- and case-insensitive search key (see `text::fold`).
    conn.create_scalar_function(
        "wd_fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let s: Option<String> = ctx.get(0)?;
            Ok(s.map(|s| crate::text::fold(&s)))
        },
    )?;
    Ok(())
}

/// Returns the workspace id, creating (and seeding) the default workspace on first run.
fn ensure_workspace(conn: &mut Connection) -> Result<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE deleted = 0 ORDER BY created_at, id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another process may have created it while we waited for the lock.
    let raced: Option<String> = tx
        .query_row(
            "SELECT id FROM workspaces WHERE deleted = 0 ORDER BY created_at, id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = raced {
        tx.commit()?;
        return Ok(id);
    }
    let id = crate::new_id();
    let now = now_ms();
    tx.execute(
        "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES (?1, 'Personal', ?2, ?2)",
        rusqlite::params![id, now],
    )?;
    crate::board::seed(&tx, &id)?;
    tx.commit()?;
    tracing::info!(workspace = %id, "created the default workspace");
    Ok(id)
}

#[cfg(test)]
pub(crate) fn migrations() -> &'static Migrations<'static> {
    &MIGRATIONS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        migrations().validate().unwrap();
        assert_eq!(MIGRATION_SOURCES.len(), 3);
    }

    #[test]
    fn file_database_uses_wal_and_the_latest_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("w.db");
        let store = Store::open(&path).unwrap();
        let mode: String = store
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        assert_eq!(store.schema_version().unwrap(), latest_schema_version());
        // Reopening keeps the same workspace (no second seed).
        let ws = store.workspace_id().to_string();
        drop(store);
        let again = Store::open(&path).unwrap();
        assert_eq!(again.workspace_id(), ws);
    }

    #[test]
    fn data_version_changes_on_writes_from_another_connection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.db");
        let mut a = Store::open(&path).unwrap();
        let mut b = Store::open(&path).unwrap();
        let v0 = a.data_version().unwrap();
        crate::settings::set(&mut a, "k", "own write").unwrap();
        assert_eq!(a.data_version().unwrap(), v0, "own writes don't count");
        crate::settings::set(&mut b, "k", "other").unwrap();
        assert_ne!(a.data_version().unwrap(), v0);
    }
}
