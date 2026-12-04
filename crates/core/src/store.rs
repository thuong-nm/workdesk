use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use rusqlite_migration::{Migrations, M};

use crate::sync::Suppression;
use crate::{Error, Result};

/// The app identifier: names the data folder (the same one Tauri's `app_data_dir` uses), except in the Microsoft
/// Store copy (see `os_data_dir`).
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
    include_str!("../migrations/0004_notes.sql"),
    include_str!("../migrations/0005_projects.sql"),
    include_str!("../migrations/0006_project_code_icon_priority.sql"),
    include_str!("../migrations/0007_task_update_moves.sql"),
    include_str!("../migrations/0008_drawings.sql"),
    include_str!("../migrations/0009_notifications.sql"),
    include_str!("../migrations/0010_task_codes_authors_avatars.sql"),
];

/// The database the app and the MCP server open: the **active** one ([`crate::profile::active_db_path`]).
/// That is `accounts/<user id>/workdesk.db` in the data folder when `profile.json` names a signed-in account, else
/// the local database: `$WORKDESK_DB` if set, else `workdesk.db` in the data folder (`os_data_dir`). The data folder
/// is the parent of `$WORKDESK_DB` when that is set.
pub fn default_db_path() -> Result<PathBuf> {
    crate::profile::active_db_path()
}

/// The data folder when `$WORKDESK_DB` is not set: `<OS data dir>/io.github.thuongnm.workdesk` (Linux
/// `~/.local/share/…`, macOS `~/Library/Application Support/…`, Windows `%APPDATA%\…`), except in the Microsoft
/// Store copy, which uses its package's `LocalState` folder because Windows hides the files a packaged app creates
/// under `%APPDATA%` ([`crate::packaged`], DECISIONS D85).
pub(crate) fn os_data_dir() -> Result<PathBuf> {
    if let Some(dir) = crate::packaged::local_state_dir() {
        return Ok(dir);
    }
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
    /// Who acts through this connection when it is not the signed-in person (the MCP server: "Claude"): the name
    /// written as a task's creator and an update's author (D122).
    author: Option<String>,
}

/// What [`Store::init`] does about the workspace row.
enum Profile<'a> {
    /// Any database: an account database keeps the workspace it is bound to; any other database is the local
    /// profile and gets a default workspace, seeded on first run.
    Any,
    /// An account database for this workspace id: a placeholder workspace row when missing, never seeded.
    Account(&'a str),
    /// The sync engine's own connection: nothing is created (the engine checks the binding on every cycle).
    Engine,
}

fn open_file(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let conn = Connection::open(path)?;
    // WAL: readers don't block the writer, and the app + MCP server can share the file.
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        tracing::warn!(mode, "SQLite refused WAL mode");
    }
    Ok(conn)
}

impl Store {
    /// Opens (creating if needed) the database at `path` and upgrades its schema. A new database is the local
    /// profile: it gets the default workspace, seeded with the default columns and types. An existing account
    /// database (see [`Store::open_account`]) keeps the workspace it is bound to and is never seeded, so the MCP
    /// server can open whichever database is active with this function — as long as the file exists.
    pub fn open(path: &Path) -> Result<Store> {
        Self::init(open_file(path)?, Profile::Any)
    }

    /// Opens (creating if needed) the database of a signed-in account (`accounts/<user id>/workdesk.db`) whose
    /// workspace id is `workspace_id` (`docs/sync-protocol.md` → Account databases). A new one gets a
    /// **placeholder** workspace row (HLC `000000000000000-00000`, not dirty) that any server version beats, and
    /// nothing else: the default board is created after the first pull, only if the account turns out to be new.
    ///
    /// Fails with [`Error::WrongAccount`] when the file belongs to another account or is a local-profile database.
    pub fn open_account(path: &Path, workspace_id: &str) -> Result<Store> {
        Self::init(open_file(path)?, Profile::Account(workspace_id))
    }

    /// The sync engine's connection: opens the file without creating any row.
    pub(crate) fn open_for_sync(path: &Path) -> Result<Store> {
        Self::init(open_file(path)?, Profile::Engine)
    }

    /// A private in-memory database (tests).
    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?, Profile::Any)
    }

    /// Opens the database at [`default_db_path`].
    pub fn open_default() -> Result<Store> {
        Self::open(&default_db_path()?)
    }

    fn init(mut conn: Connection, profile: Profile<'_>) -> Result<Store> {
        // Another process may hold the write lock for a moment.
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        // The sync triggers call these, so they must exist before migrations run.
        let suppression = Suppression::default();
        register_functions(&conn, &suppression)?;
        MIGRATIONS.to_latest(&mut conn)?;
        crate::sync::stamp::observe_database(&conn)?;
        let workspace_id = match profile {
            Profile::Any => match account_binding(&conn)? {
                Some(ws) => ws,
                None => ensure_workspace(&mut conn)?,
            },
            Profile::Account(ws) => {
                ensure_account_workspace(&mut conn, &suppression, ws)?;
                ws.trim().to_string()
            }
            Profile::Engine => match account_binding(&conn)? {
                Some(ws) => ws,
                None => first_workspace(&conn)?.unwrap_or_default(),
            },
        };
        Ok(Store {
            conn,
            workspace_id,
            suppression,
            author: None,
        })
    }

    /// The workspace id this database is bound to when it is an account database (`None` for the local profile).
    pub fn account_workspace_id(&self) -> Result<Option<String>> {
        account_binding(&self.conn)
    }

    /// Points this connection at `workspace_id` (the sync engine, once it has checked the binding).
    pub(crate) fn set_workspace_id(&mut self, workspace_id: &str) {
        workspace_id.clone_into(&mut self.workspace_id);
    }

    /// This connection's switch for the sync stamping triggers. Only the sync engine, applying remote records on
    /// its own connection, turns it on.
    pub fn sync_suppression(&self) -> &Suppression {
        &self.suppression
    }

    /// The personal workspace (the only one of the local profile; an account database may also hold projects,
    /// see [`crate::projects`]).
    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    /// Writes made through this connection are credited to `name` (e.g. "Claude" for the MCP server) instead of the
    /// signed-in person: a task's creator, an update's author, a column change (D122).
    pub fn set_author(&mut self, name: &str) {
        let name = crate::text::collapse_spaces(name);
        self.author = (!name.is_empty()).then_some(name);
    }

    /// The name set with [`Store::set_author`], if any.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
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

/// The account workspace an account database is bound to (`sync_state.account_workspace_id`).
fn account_binding(conn: &Connection) -> Result<Option<String>> {
    crate::sync::state::get(conn, crate::sync::state::ACCOUNT_WORKSPACE_ID)
}

fn first_workspace(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT id FROM workspaces WHERE deleted = 0 ORDER BY created_at, id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// Binds a database to an account's workspace and creates the placeholder workspace row when it is missing.
fn ensure_account_workspace(
    conn: &mut Connection,
    suppression: &Suppression,
    workspace_id: &str,
) -> Result<()> {
    use crate::sync::state;
    let ws = workspace_id.trim();
    if ws.is_empty() {
        return Err(Error::Invalid(
            "An account database needs the account's workspace id.".into(),
        ));
    }
    let has_row = |c: &Connection| -> Result<bool> {
        Ok(
            c.query_row("SELECT 1 FROM workspaces WHERE id = ?1", [ws], |_| Ok(()))
                .optional()?
                .is_some(),
        )
    };
    // Already set up: nothing to write (no write lock when the app reopens it).
    if account_binding(conn)?.as_deref() == Some(ws) && has_row(conn)? {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match state::get(&tx, state::ACCOUNT_WORKSPACE_ID)? {
        Some(bound) if bound == ws => {}
        Some(bound) => {
            return Err(Error::WrongAccount {
                expected: ws.to_string(),
                found: bound,
            })
        }
        None => {
            // A database that already has another workspace is the local profile (or someone else's).
            let other: Option<String> = tx
                .query_row(
                    "SELECT id FROM workspaces WHERE id <> ?1 ORDER BY created_at, id LIMIT 1",
                    [ws],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(found) = other {
                return Err(Error::WrongAccount {
                    expected: ws.to_string(),
                    found,
                });
            }
            state::set(&tx, state::ACCOUNT_WORKSPACE_ID, ws)?;
        }
    }
    if !has_row(&tx)? {
        // Not stamped: HLC zero and not dirty, so any version from the server wins and it is never pushed as is.
        let _quiet = suppression.suppress();
        let now = now_ms();
        tx.execute(
            "INSERT INTO workspaces (id, name, created_at, updated_at, hlc, dirty, version, device_id)
             VALUES (?1, 'Personal', ?2, ?2, ?3, 0, 0, '')",
            rusqlite::params![ws, now, crate::sync::Hlc::ZERO.to_string()],
        )?;
    }
    tx.commit()?;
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
        assert_eq!(MIGRATION_SOURCES.len(), 10);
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
