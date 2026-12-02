//! The SQL functions behind the stamping triggers of migration `0003_sync.sql` (`docs/sync-protocol.md` → Local
//! schema). Every connection registers them before migrations run, because the triggers call them on every write.
//!
//! - `wd_sync_hlc(prev)`: the next HLC of the process-wide clock ([`super::hlc::clock`]), after observing `prev`
//!   (the row's previous HLC) when it is valid. A row's new HLC is therefore always greater than its old one, even
//!   when another process (the MCP server) wrote it last with a clock that ran ahead of ours.
//! - `wd_sync_suppressed()`: `1` while this connection applies remote data ([`Suppression::suppress`]).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;

use super::hlc::{clock, Hlc};
use super::{SYNCED_TABLES, TOMBSTONE_TABLE};

/// The per-connection "do not stamp" switch read by `wd_sync_suppressed()`.
#[derive(Debug, Clone, Default)]
pub struct Suppression(Arc<AtomicU32>);

impl Suppression {
    pub fn is_suppressed(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }

    /// Turns stamping off on this connection until the guard is dropped. Only for code that holds the connection
    /// for the whole time (the sync engine applying remote records).
    pub fn suppress(&self) -> SuppressGuard {
        self.0.fetch_add(1, Ordering::SeqCst);
        SuppressGuard(self.0.clone())
    }
}

/// Turns stamping back on when dropped.
#[derive(Debug)]
pub struct SuppressGuard(Arc<AtomicU32>);

impl Drop for SuppressGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Registers `wd_sync_hlc` and `wd_sync_suppressed` on `conn`.
pub(crate) fn register_functions(
    conn: &Connection,
    suppression: &Suppression,
) -> rusqlite::Result<()> {
    // Not DETERMINISTIC (each call returns a new value). INNOCUOUS: allowed inside triggers even when
    // `trusted_schema` is off; neither function can do harm.
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |ctx| {
        let prev: Option<String> = ctx.get(0)?;
        if let Some(prev) = prev {
            clock().observe_str(&prev);
        }
        Ok(clock().tick().to_string())
    })?;
    let s = suppression.clone();
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, move |_| {
        Ok(i64::from(s.is_suppressed()))
    })?;
    Ok(())
}

/// Raises the process-wide clock to the newest HLC stored in the database (called once the schema is current).
pub(crate) fn observe_database(conn: &Connection) -> rusqlite::Result<()> {
    let parts: Vec<String> = SYNCED_TABLES
        .iter()
        .chain(std::iter::once(&TOMBSTONE_TABLE))
        .map(|t| format!("SELECT max(hlc) AS h FROM {t}"))
        .collect();
    let sql = format!("SELECT max(h) FROM ({})", parts.join(" UNION ALL "));
    let newest: Option<String> = conn.query_row(&sql, [], |r| r.get(0))?;
    if let Some(h) = newest.as_deref().and_then(Hlc::parse) {
        clock().observe(h);
    }
    Ok(())
}
