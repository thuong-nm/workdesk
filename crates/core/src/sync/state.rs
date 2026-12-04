//! Per-database sync bookkeeping in `sync_state` (`docs/sync-protocol.md` → Local schema). Local only, never synced.

use rusqlite::{params, Connection, OptionalExtension};

use crate::{Result, Store};

/// This database's device id (created by migration `0003_sync.sql`).
pub const DEVICE_ID: &str = "device_id";
/// `server_seq` cursor of the last staged pull page.
pub const LAST_PULLED_SEQ: &str = "last_pulled_seq";
/// The protocol version the pull cursor was built with (missing = 1). A server only sends a client the entities its
/// protocol version knows, so a cursor built with an older version may have moved past records of newer entities:
/// when this is below [`super::PROTOCOL_VERSION`], the next pull starts again from seq 0.
pub const PULL_PROTOCOL: &str = "pull_protocol";
/// When (ms epoch) the last successful sync cycle finished.
pub const LAST_SYNC_AT: &str = "last_sync_at";
/// Set once the first pull of an account database succeeded (seeding / import decided).
pub const FIRST_PULL_DONE: &str = "first_pull_done";
/// `"local"`: copy the local profile into this account database after its first pull.
pub const PENDING_IMPORT: &str = "pending_import";
/// The account workspace an account database is bound to. Absent in the local profile's database.
pub const ACCOUNT_WORKSPACE_ID: &str = "account_workspace_id";

/// The `seq` of the newest server notification fetched (`GET /v1/notifications?after=`); absent = never fetched.
pub const NOTIFICATIONS_CURSOR: &str = "notifications_cursor";
/// When (ms epoch, this device's clock) the first notification fetch happened: events recorded before it are history.
pub const NOTIFICATIONS_SINCE: &str = "notifications_since";

/// Value of [`PENDING_IMPORT`] asking for the local profile to be copied.
pub const IMPORT_LOCAL: &str = "local";

pub(crate) fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM sync_state WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub(crate) fn set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO sync_state (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub(crate) fn remove(conn: &Connection, key: &str) -> Result<()> {
    conn.execute("DELETE FROM sync_state WHERE key = ?1", [key])?;
    Ok(())
}

pub(crate) fn get_i64(conn: &Connection, key: &str) -> Result<Option<i64>> {
    Ok(get(conn, key)?.and_then(|v| v.trim().parse().ok()))
}

/// This database's device id (`""` if the migration could not create one).
pub fn device_id(store: &Store) -> Result<String> {
    Ok(get(store.conn(), DEVICE_ID)?.unwrap_or_default())
}

/// The pull cursor (0 = never pulled).
pub fn last_pulled_seq(store: &Store) -> Result<i64> {
    Ok(get_i64(store.conn(), LAST_PULLED_SEQ)?.unwrap_or(0))
}

/// The protocol version the pull cursor was built with ([`PULL_PROTOCOL`]; 1 when not recorded).
pub fn pull_protocol(store: &Store) -> Result<u32> {
    Ok(get_i64(store.conn(), PULL_PROTOCOL)?
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(1))
}

/// When (ms epoch) the last successful sync finished.
pub fn last_sync_at(store: &Store) -> Result<Option<i64>> {
    get_i64(store.conn(), LAST_SYNC_AT)
}

/// Whether the first pull of this (account) database has succeeded.
pub fn first_pull_done(store: &Store) -> Result<bool> {
    Ok(get(store.conn(), FIRST_PULL_DONE)?.is_some())
}

/// Local changes not pushed yet: dirty rows of the synced tables plus pending purges.
pub fn pending_changes(store: &Store) -> Result<u64> {
    pending_on(store.conn())
}

pub(crate) fn pending_on(conn: &Connection) -> Result<u64> {
    let parts: Vec<String> = super::SYNCED_TABLES
        .iter()
        .map(|t| format!("SELECT count(*) AS n FROM {t} WHERE dirty = 1"))
        .chain(std::iter::once(format!(
            "SELECT count(*) AS n FROM {}",
            super::TOMBSTONE_TABLE
        )))
        .collect();
    let sql = format!("SELECT sum(n) FROM ({})", parts.join(" UNION ALL "));
    let n: i64 = conn.query_row(&sql, [], |r| r.get(0))?;
    Ok(n.max(0) as u64)
}
