//! One sync cycle for one account database (`docs/sync-protocol.md` → Sync cycle):
//!
//! 1. **push** dirty rows and pending purges in HLC order (batches of ≤ 500 records, ≤ 4 MiB); accepted rows are
//!    marked clean only if unchanged since, rejected ones stage the server's version in the inbox;
//! 2. **pull** page by page, each page staged in `sync_inbox` together with the new cursor (crash-safe resume);
//! 3. **apply** the whole inbox in one transaction, in dependency order;
//! 4. **repair** live tasks left in a deleted column;
//! 5. on the first successful pull: **seed** a new account (with the lowest HLC, so any real edit outranks a
//!    default), then run a pending **import** of the local profile (leaving out the tasks whose purge step 3
//!    saw); anything written by steps 4–5 is pushed before the cycle ends.
//!
//! The engine owns its own connection ([`Store`]) to the account database, so its writes reach the app (and the
//! app's and the MCP server's writes reach it) through `PRAGMA data_version`. Cycles are serialized.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use super::import::{self, ImportReport};
use super::merge::{self, ApplyStats};
use super::state;
use super::transport::SyncTransport;
use super::wire::SyncRecord;
use super::BATCH_SIZE;
use crate::{Error, Result, Store};

/// Push batches are also limited in size (the server refuses bodies over 5 MiB).
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;

/// What one [`SyncEngine::sync_once`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Records sent to the server.
    pub pushed: usize,
    pub accepted: usize,
    /// Pushed records the server refused because it holds a newer version (that version is applied here).
    pub rejected: usize,
    pub push_batches: usize,
    /// Records received from the server.
    pub pulled: usize,
    pub pull_pages: usize,
    /// Remote versions written here (inserts, updates, soft deletes).
    pub applied: usize,
    /// Rows deleted for good because of a remote purge.
    pub purged: usize,
    /// Our own versions that came back (marked clean).
    pub clean: usize,
    /// Remote versions older than ours.
    pub ignored: usize,
    /// Records waiting in the inbox for a column or type that has not arrived yet.
    pub parked: usize,
    /// Records dropped: unknown entity, malformed, too large to push.
    pub skipped: usize,
    /// Live tasks moved out of a deleted column, plus a column restored because none was left.
    pub repaired: usize,
    /// The account was new: its default board was created.
    pub seeded: bool,
    /// The local profile was copied in during this cycle.
    pub imported: Option<ImportReport>,
}

impl SyncReport {
    fn add(&mut self, s: ApplyStats) {
        self.applied += s.applied;
        self.purged += s.purged;
        self.clean += s.clean;
        self.ignored += s.ignored;
        self.parked = s.parked;
        self.skipped += s.skipped;
    }

    /// Whether this cycle changed anything here or on the server.
    pub fn changed_anything(&self) -> bool {
        self.pushed > 0
            || self.pulled > 0
            || self.applied > 0
            || self.purged > 0
            || self.repaired > 0
            || self.seeded
            || self.imported.is_some()
    }
}

/// Runs sync cycles for one account database against one server session.
pub struct SyncEngine {
    store: Arc<Mutex<Store>>,
    transport: Arc<dyn SyncTransport>,
    workspace_id: String,
    local_db: Option<PathBuf>,
    page_size: usize,
    running: tokio::sync::Mutex<()>,
    /// ms epoch of the last successful cycle of this engine (0 = none yet).
    last_sync_at: AtomicI64,
}

impl std::fmt::Debug for SyncEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncEngine")
            .field("workspace_id", &self.workspace_id)
            .field("page_size", &self.page_size)
            .finish_non_exhaustive()
    }
}

/// Splits records into push batches (≤ [`BATCH_SIZE`] records, ≤ [`MAX_BATCH_BYTES`]). A record that alone is
/// over the size limit is left out (it stays dirty) and counted in `skipped`.
fn split_batches(records: Vec<SyncRecord>, skipped: &mut usize) -> Vec<Vec<SyncRecord>> {
    let mut out = Vec::new();
    let mut cur: Vec<SyncRecord> = Vec::new();
    let mut cur_bytes = 0usize;
    for r in records {
        let size = serde_json::to_vec(&r).map_or(usize::MAX, |v| v.len());
        if size > MAX_BATCH_BYTES {
            tracing::warn!(entity = %r.entity, id = %r.id, size, "record too large to sync, skipped");
            *skipped += 1;
            continue;
        }
        if !cur.is_empty() && (cur.len() >= BATCH_SIZE || cur_bytes + size > MAX_BATCH_BYTES) {
            out.push(std::mem::take(&mut cur));
            cur_bytes = 0;
        }
        cur_bytes += size + 1;
        cur.push(r);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Refuses to sync a database that is not bound to the signed-in account's workspace.
fn check_account(store: &mut Store, expected: &str) -> Result<()> {
    let found = store.account_workspace_id()?;
    if expected.is_empty() || found.as_deref() != Some(expected) {
        return Err(Error::WrongAccount {
            expected: expected.to_string(),
            found: found.unwrap_or_default(),
        });
    }
    store.set_workspace_id(expected);
    Ok(())
}

impl SyncEngine {
    /// An engine for the account database at `account_db`, synced with `transport` (the signed-in session of the
    /// account whose workspace id is `workspace_id`). Opens its own connection; creates nothing in the database.
    /// Every cycle first checks that the database is bound to `workspace_id` (else [`Error::WrongAccount`]), so
    /// create the account database with [`Store::open_account`] before syncing it.
    pub fn new(
        account_db: &Path,
        workspace_id: &str,
        transport: Arc<dyn SyncTransport>,
    ) -> Result<SyncEngine> {
        let store = Store::open_for_sync(account_db)?;
        Ok(SyncEngine {
            store: Arc::new(Mutex::new(store)),
            transport,
            workspace_id: workspace_id.trim().to_string(),
            local_db: None,
            page_size: BATCH_SIZE,
            running: tokio::sync::Mutex::new(()),
            last_sync_at: AtomicI64::new(0),
        })
    }

    /// Where the local profile lives (the source of a pending import). Default: [`crate::default_db_path`].
    pub fn with_local_db(mut self, path: impl Into<PathBuf>) -> Self {
        self.local_db = Some(path.into());
        self
    }

    /// Records asked per pull page (1–500; default 500). Tests use small pages.
    pub fn with_page_size(mut self, records: usize) -> Self {
        self.page_size = records.clamp(1, BATCH_SIZE);
        self
    }

    /// The signed-in account's workspace id this engine syncs.
    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    /// Runs `f` with the engine's connection on the blocking pool.
    pub(crate) async fn blocking<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = store.lock().unwrap_or_else(PoisonError::into_inner);
            f(&mut guard)
        })
        .await
        .map_err(|e| Error::Invalid(format!("The sync task stopped unexpectedly: {e}")))?
    }

    /// Local changes not pushed yet (dirty rows + pending purges).
    pub fn pending_changes(&self) -> Result<u64> {
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        state::pending_changes(&store)
    }

    /// When (ms epoch) the last successful cycle finished: this engine's, else the one stored in the database.
    pub fn last_sync_at(&self) -> Result<Option<i64>> {
        let mine = self.last_sync_at.load(Ordering::SeqCst);
        if mine > 0 {
            return Ok(Some(mine));
        }
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        state::last_sync_at(&store)
    }

    /// `PRAGMA data_version` of the engine's connection: it moves when the app or the MCP server commits. `None`
    /// while a cycle holds the connection.
    pub fn try_data_version(&self) -> Option<i64> {
        let store = self.store.try_lock().ok()?;
        store.data_version().ok()
    }

    /// One full cycle (see the module docs). Transport failures come back as [`Error::Sync`]; a database bound to
    /// another account as [`Error::WrongAccount`]. Everything done before a failure is kept (each step commits
    /// atomically), and the next cycle carries on from there.
    pub async fn sync_once(&self) -> Result<SyncReport> {
        let _cycle = self.running.lock().await;
        let mut report = SyncReport::default();
        let ws = self.workspace_id.clone();
        self.blocking(move |s| check_account(s, &ws)).await?;
        self.push(&mut report).await?;
        self.pull(&mut report).await?;
        // Tasks purged in the account, as this apply saw them: a pending import must not copy them back.
        let purged_tasks = self.apply(&mut report).await?;
        let local_db = self.local_db.clone();
        let (seeded, imported) = self
            .blocking(move |s| {
                let seeded = merge::finish_first_pull(s)?;
                let imported = if import::pending_import(s)? && state::first_pull_done(s)? {
                    let path = match local_db {
                        Some(p) => p,
                        None => crate::default_db_path()?,
                    };
                    import::run_pending_import(s, &path, &purged_tasks)?
                } else {
                    None
                };
                Ok((seeded, imported))
            })
            .await?;
        report.seeded = seeded;
        report.imported = imported;
        if seeded || imported.is_some() || report.repaired > 0 {
            // Push what the seed, the import or the repair wrote now rather than a minute later.
            let rejected = report.rejected;
            self.push(&mut report).await?;
            if report.rejected > rejected {
                self.apply(&mut report).await?;
            }
        }
        let now = crate::now_ms();
        self.last_sync_at.store(now, Ordering::SeqCst);
        if report.changed_anything() {
            // Not written after an idle cycle: every commit makes the app reload what it shows.
            self.blocking(move |s| {
                s.write(|tx| state::set(tx, state::LAST_SYNC_AT, &now.to_string()))
            })
            .await?;
        }
        tracing::debug!(?report, "sync cycle done");
        Ok(report)
    }

    async fn push(&self, report: &mut SyncReport) -> Result<()> {
        let records = self
            .blocking(|s| {
                let device = state::device_id(s)?;
                let needs_stamp = {
                    let _quiet = s.sync_suppression().suppress();
                    s.write(|tx| merge::restamp_invalid(tx, &device))?
                };
                if needs_stamp > 0 {
                    tracing::info!(rows = needs_stamp, "stamped rows that had no valid HLC");
                }
                let keys = merge::dirty_keys(s.conn())?;
                merge::encode_keys(s.conn(), &keys, &device)
            })
            .await?;
        for batch in split_batches(records, &mut report.skipped) {
            let resp = self.transport.push(&batch).await?;
            report.pushed += batch.len();
            report.push_batches += 1;
            let stats = self
                .blocking(move |s| {
                    let _quiet = s.sync_suppression().suppress();
                    s.write(|tx| merge::apply_push_result(tx, &batch, &resp))
                })
                .await?;
            report.accepted += stats.accepted;
            report.rejected += stats.rejected;
        }
        Ok(())
    }

    async fn pull(&self, report: &mut SyncReport) -> Result<()> {
        let mut since = self.blocking(|s| state::last_pulled_seq(s)).await?;
        loop {
            let page = self.transport.pull(since, self.page_size).await?;
            let (count, next, has_more) = (page.records.len(), page.next_seq, page.has_more);
            report.pulled += count;
            report.pull_pages += 1;
            if count > 0 || next > since {
                self.blocking(move |s| s.write(|tx| merge::stage_page(tx, since, &page)))
                    .await?;
            }
            if !has_more {
                break;
            }
            if next <= since {
                tracing::warn!(
                    since,
                    next,
                    "the pull cursor did not move; stopping this pull"
                );
                break;
            }
            since = next;
        }
        Ok(())
    }

    /// Applies the inbox and repairs the board. Returns the ids of the tasks whose purge record it applied or
    /// ignored ([`ApplyStats::purged_tasks`]).
    async fn apply(&self, report: &mut SyncReport) -> Result<HashSet<String>> {
        let (mut stats, repaired) = self
            .blocking(|s| {
                let waiting: i64 =
                    s.conn()
                        .query_row("SELECT count(*) FROM sync_inbox", [], |r| r.get(0))?;
                let stats = if waiting > 0 {
                    merge::apply_inbox(s)?
                } else {
                    ApplyStats::default()
                };
                Ok((stats, merge::repair(s)?))
            })
            .await?;
        if stats.unknown_assignees > 0 {
            tracing::warn!(
                count = stats.unknown_assignees,
                "skipped assignees whose person is unknown here"
            );
        }
        let purged_tasks = std::mem::take(&mut stats.purged_tasks);
        report.add(stats);
        report.repaired += repaired;
        Ok(purged_tasks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(i: usize, size: usize) -> SyncRecord {
        SyncRecord {
            entity: "board_tasks".into(),
            id: format!("id{i}"),
            workspace_id: "ws".into(),
            data: Some(serde_json::json!({ "description": "x".repeat(size) })),
            version: 1,
            hlc: "000000000000001-00000".into(),
            deleted: false,
            device_id: "d".into(),
            server_seq: None,
            updated_at: None,
        }
    }

    #[test]
    fn batches_respect_count_and_size() {
        let mut skipped = 0;
        let b = split_batches((0..1001).map(|i| rec(i, 10)).collect(), &mut skipped);
        assert_eq!(
            b.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![500, 500, 1]
        );
        let b = split_batches((0..5).map(|i| rec(i, 1024 * 1024)).collect(), &mut skipped);
        assert!(b.len() >= 2, "the 4 MiB limit splits 5 x 1 MiB records");
        assert_eq!(b.iter().map(Vec::len).sum::<usize>(), 5);
        let b = split_batches(vec![rec(0, MAX_BATCH_BYTES + 1)], &mut skipped);
        assert!(b.is_empty());
        assert_eq!(skipped, 1);
    }
}
