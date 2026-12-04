//! Sync with the Workdesk server (contract: `docs/sync-protocol.md`).
//!
//! - [`hlc`]: the hybrid logical clock that orders versions of a record.
//! - [`fields`]: field stamps and the per-field merge (last writer wins, per field).
//! - [`stamp`]: the SQL functions behind the stamping triggers of migrations `0003_sync.sql` / `0005_projects.sql`.
//! - [`wire`]: the records and bodies of the sync and project endpoints.
//! - [`transport`]: push / pull / projects as the engine sees them ([`crate::account`] implements it over HTTP).
//! - [`state`]: per-database bookkeeping (`sync_state`: cursor, device id, first pull, pending import).
//! - `codec` (crate-private): a row ↔ a record's `data` and `fields`.
//! - `merge` (crate-private): the local steps of a cycle (push results, staged pulls, apply, repair, seed, the
//!   projects' refresh and removal).
//! - [`import`]: copying the local profile into an account database.
//! - [`engine`]: one sync cycle ([`SyncEngine`]).
//! - [`scheduler`]: runs the engine in the background and publishes a [`SyncStatus`].

pub(crate) mod codec;
pub mod engine;
pub mod fields;
pub mod hlc;
pub mod import;
pub(crate) mod merge;
pub mod scheduler;
pub mod stamp;
pub mod state;
pub mod transport;
pub mod wire;

pub use engine::{SyncEngine, SyncReport};
pub use fields::{covers, merge_records};
pub use hlc::{Hlc, HlcClock};
pub use import::{
    copy_local_into_account, local_summary, pending_import, set_pending_import, ImportReport,
    LocalSummary,
};
pub use merge::seed_id;
pub use scheduler::{SchedulerConfig, SyncScheduler, SyncState, SyncStatus};
pub use stamp::{SuppressGuard, Suppression};
pub use state::{last_sync_at, pending_changes};
pub use transport::{BoxFuture, SyncTransport, TransportError};
pub use wire::{
    InvitedBy, NotificationPage, ProjectList, PullResponse, PushAccepted, PushMerged, PushRefused,
    PushRejected, PushRequest, PushResponse, Role, ServerInvitation, ServerInvite, ServerMember,
    ServerNotification, ServerProject, SyncRecord,
};

/// Protocol version this client speaks (`Workdesk-Protocol` header, `docs/sync-protocol.md` → Versioning). Version 2
/// added the `notes` entity; version 3 projects (`GET /pull?workspace=`) and the per-field merge (record `fields`,
/// push outcomes `merged` and `refused`); version 4 project roles (managers and developers: `hidden` pull records, the
/// refusals `forbidden` and `not_visible`, member people); version 5 the `drawings` and `drawing_elements` entities. A
/// pull cursor built with an older version is pulled again from the start once (see [`state::PULL_PROTOCOL`]).
pub const PROTOCOL_VERSION: u32 = 5;

/// Maximum records per push request and per pull page.
pub const BATCH_SIZE: usize = 500;

/// Tables synced with the server, in dependency order (a record only references entities listed before it). The
/// wire `entity` name is the table name.
pub const SYNCED_TABLES: [&str; 11] = [
    "workspaces",
    "people",
    "board_columns",
    "board_task_types",
    "board_tasks",
    "notes",
    // Since protocol 3.
    "board_task_updates",
    "board_fields",
    "board_field_values",
    // Since protocol 5 (personal workspace only).
    "drawings",
    "drawing_elements",
];

/// Tables whose rows travel inside a synced entity: `board_task_assignees` is the `assignees` list of its task.
pub const EMBEDDED_TABLES: [(&str, &str); 1] = [("board_task_assignees", "board_tasks")];

/// Tables that never leave the device.
pub const LOCAL_ONLY_TABLES: [&str; 6] = [
    "app_settings",
    "sync_state",
    "sync_purged",
    "sync_inbox",
    "projects",
    // Fetched from the server's notification feed, not synced (read marks are per device).
    "notifications",
];

/// Rows deleted for good, waiting to be pushed as purge records.
pub const TOMBSTONE_TABLE: &str = "sync_purged";

/// The columns every synced table has besides its own.
pub const SYNC_COLUMNS: [&str; 5] = ["hlc", "dirty", "version", "device_id", "field_hlcs"];

/// The position of a synced entity in [`SYNCED_TABLES`] (its apply order), or `None` for an unknown entity.
pub fn entity_rank(entity: &str) -> Option<usize> {
    SYNCED_TABLES.iter().position(|t| *t == entity)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::Store;

    fn names(store: &Store, sql: &str) -> BTreeSet<String> {
        let mut stmt = store.conn().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Guard: a new table must be classified (synced, embedded in a synced entity, or local only) before it ships;
    /// otherwise its data would silently stay on one device, or a local-only table would leak to the server.
    #[test]
    fn every_table_is_classified_for_sync() {
        let store = Store::open_in_memory().unwrap();
        let tables = names(
            &store,
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        );
        let classified: BTreeSet<String> = SYNCED_TABLES
            .iter()
            .chain(EMBEDDED_TABLES.iter().map(|(t, _)| t))
            .chain(LOCAL_ONLY_TABLES.iter())
            .map(|t| t.to_string())
            .collect();
        let unclassified: Vec<_> = tables.difference(&classified).collect();
        assert!(
            unclassified.is_empty(),
            "classify these tables in crates/core/src/sync/mod.rs (SYNCED_TABLES, EMBEDDED_TABLES or \
             LOCAL_ONLY_TABLES) and in docs/sync-protocol.md: {unclassified:?}"
        );
        let missing: Vec<_> = classified.difference(&tables).collect();
        assert!(
            missing.is_empty(),
            "classified tables that do not exist: {missing:?}"
        );
    }

    /// Every synced table carries the sync columns and the three stamping triggers; every embedded table stamps its
    /// parent.
    #[test]
    fn synced_tables_have_sync_columns_and_triggers() {
        let store = Store::open_in_memory().unwrap();
        let triggers = names(
            &store,
            "SELECT name FROM sqlite_master WHERE type = 'trigger'",
        );
        for table in SYNCED_TABLES {
            let cols = names(
                &store,
                &format!("SELECT name FROM pragma_table_info('{table}')"),
            );
            for c in SYNC_COLUMNS {
                assert!(cols.contains(c), "{table} has no {c} column");
            }
            for suffix in ["ai", "au", "ad"] {
                let t = format!("wd_sync_{table}_{suffix}");
                assert!(triggers.contains(&t), "missing trigger {t}");
            }
        }
        for (table, _) in EMBEDDED_TABLES {
            for suffix in ["ai", "au", "ad"] {
                let t = format!("wd_sync_{table}_{suffix}");
                assert!(triggers.contains(&t), "missing trigger {t}");
            }
        }
    }
}
