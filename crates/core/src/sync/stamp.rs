//! The SQL functions behind the stamping triggers of migrations `0003_sync.sql` and `0005_projects.sql`
//! (`docs/sync-protocol.md` → Local schema). Every connection registers them before migrations run, because the
//! triggers call them on every write.
//!
//! - `wd_sync_hlc(prev)`: the next HLC of the process-wide clock ([`super::hlc::clock`]), after observing `prev`
//!   (the row's previous HLC) when it is valid. A row's new HLC is therefore always greater than its old one, even
//!   when another process (the MCP server) wrote it last with a clock that ran ahead of ours.
//! - `wd_sync_suppressed()`: `1` while this connection applies remote data ([`Suppression::suppress`]).
//! - `wd_sync_fields(map, prev_stamp, key1, changed1, key2, changed2, …)`: a row's new `field_hlcs` after an update
//!   ([`update_field_stamps`]).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;

use serde_json::{Map, Value};

use super::fields::is_valid_stamp;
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

/// Registers `wd_sync_hlc`, `wd_sync_suppressed` and `wd_sync_fields` on `conn`.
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
    register_fields_function(conn)
}

/// Registers `wd_sync_fields` alone (a connection that brings its own `wd_sync_hlc` / `wd_sync_suppressed`, e.g. a
/// test that plays another process).
pub fn register_fields_function(conn: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_INNOCUOUS
        | FunctionFlags::SQLITE_DETERMINISTIC;
    conn.create_scalar_function("wd_sync_fields", -1, flags, |ctx| {
        let n = ctx.len();
        if n < 2 || n % 2 != 0 {
            return Err(rusqlite::Error::UserFunctionError(
                "wd_sync_fields(map, prev_stamp, key, changed, …) takes pairs after two arguments"
                    .into(),
            ));
        }
        let map: Option<String> = ctx.get(0)?;
        let prev: Option<String> = ctx.get(1)?;
        let mut changes = Vec::with_capacity((n - 2) / 2);
        for i in (2..n).step_by(2) {
            let key: String = ctx.get(i)?;
            let changed = ctx.get::<Option<i64>>(i + 1)?.unwrap_or(0) != 0;
            changes.push((key, changed));
        }
        Ok(update_field_stamps(
            map.as_deref().unwrap_or(""),
            prev.as_deref().unwrap_or(""),
            &changes,
        ))
    })
}

/// A row's `field_hlcs` after an update (`docs/sync-protocol.md` → Local schema): every key of `changes` that `map`
/// lacks is first written out with the row's previous stamp `prev_stamp`, then every changed key gets the row's new
/// stamp — stored by leaving the key out, since a key the map lacks reads as the row's own (new) stamp. The trigger
/// can't know the new HLC in the statement that sets it, and a second statement would stamp the task again when it
/// comes from an assignee trigger. Stamps that are not well formed are dropped (they read as the row's stamp), and
/// when `prev_stamp` is not well formed (a row that was never stamped) nothing is written out for it.
pub fn update_field_stamps(map: &str, prev_stamp: &str, changes: &[(String, bool)]) -> String {
    let mut out: Map<String, Value> = match serde_json::from_str::<Value>(map) {
        Ok(Value::Object(m)) => m
            .into_iter()
            .filter(|(_, v)| v.as_str().is_some_and(is_valid_stamp))
            .collect(),
        _ => Map::new(),
    };
    let fallback = is_valid_stamp(prev_stamp).then_some(prev_stamp);
    for (key, changed) in changes {
        if *changed {
            out.remove(key);
        } else if !out.contains_key(key) {
            if let Some(stamp) = fallback {
                out.insert(key.clone(), Value::String(stamp.to_string()));
            }
        }
    }
    if out.is_empty() {
        String::new()
    } else {
        Value::Object(out).to_string()
    }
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
