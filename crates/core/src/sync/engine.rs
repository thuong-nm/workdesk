//! One sync cycle for one account database (`docs/sync-protocol.md` → Sync cycle):
//!
//! 1. **projects**: refresh the account's projects (`GET /v1/projects`: new ones get a placeholder, gone ones are
//!    removed without pushing anything) and register the ones created here (`POST /v1/projects`);
//! 2. **push** dirty rows and pending purges of the personal workspace and of every registered project, in HLC order
//!    (batches of ≤ 500 records whose request body is ≤ 4 MiB of JSON); accepted rows are marked clean only if
//!    unchanged since, merged ones stage the server's result in the inbox, rejected ones are replaced by the server's
//!    version, refused ones (a project this account left) trigger another refresh;
//! 3. **pull** the personal workspace, then each registered project (its own cursor), page by page, each page staged
//!    in `sync_inbox` together with its cursor (crash-safe resume). A personal cursor built with an older protocol
//!    version (`pull_protocol`) is first reset to 0, so records that version never received arrive too;
//! 4. **apply** the whole inbox in one transaction, in dependency order, merging per field;
//! 5. **repair** every board (a column restored when none is left, live tasks moved out of deleted columns);
//! 6. on the first successful pull: **seed** a new account (with the lowest HLC, so any real edit outranks a
//!    default), then run a pending **import** of the local profile (leaving out the tasks and notes whose purge
//!    step 4 saw); anything written by steps 5–6 is pushed before the cycle ends.
//!
//! The engine owns its own connection ([`Store`]) to the account database, so its writes reach the app (and the
//! app's and the MCP server's writes reach it) through `PRAGMA data_version`. Cycles are serialized.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

use super::import::{self, ImportReport};
use super::merge::{self, ApplyStats, PurgedIds};
use super::state;
use super::transport::SyncTransport;
use super::wire::SyncRecord;
use super::{BATCH_SIZE, PROTOCOL_VERSION};
use crate::account::User;
use crate::{notifications, projects};
use crate::{Error, Result, Store};

/// Push requests are also limited in size: their JSON body (`{"records":[…]}`) is at most this many bytes (the
/// server refuses bodies over 5 MiB).
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;

/// The bytes of a push body around its records: `{"records":[` and `]}`.
const PUSH_ENVELOPE_BYTES: usize = r#"{"records":[]}"#.len();

/// What one [`SyncEngine::sync_once`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Records sent to the server.
    pub pushed: usize,
    /// Pushed records the server stored as they were.
    pub accepted: usize,
    /// Pushed records the server merged with a version it held (its result is merged here).
    pub merged: usize,
    /// Pushed changes the server does not allow (an editor renaming a project…): the row now holds the server's
    /// version.
    pub rejected: usize,
    /// Pushed records of a project this account is no longer a member of (nothing changed; the project is removed
    /// once the server no longer lists it).
    pub refused: usize,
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
    /// Projects that appeared here (joined, or created on another device).
    pub projects_added: usize,
    /// Projects removed here (deleted by their owner, left, or this account was removed).
    pub projects_removed: usize,
    /// Projects created here and registered on the server during this cycle.
    pub projects_registered: usize,
    /// Anything about the projects (members, invitations…) changed here.
    pub projects_changed: bool,
    /// The database holds a project with another member (the scheduler then syncs more often).
    pub shared: bool,
    /// Events of the server's notification feed stored here (the bell's General tab).
    pub notifications_added: usize,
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
            || self.projects_changed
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

/// Splits records into push batches: ≤ [`BATCH_SIZE`] records each, and a request body (`{"records":[r1,r2,…]}`,
/// exactly as the client serializes it) of ≤ [`MAX_BATCH_BYTES`]. A record that alone doesn't fit is left out (it
/// stays dirty) and counted in `skipped`; the limits on notes (`crate::notes::MAX_BODY_BYTES`) keep every note
/// within it.
fn split_batches(records: Vec<SyncRecord>, skipped: &mut usize) -> Vec<Vec<SyncRecord>> {
    let mut out = Vec::new();
    let mut cur: Vec<SyncRecord> = Vec::new();
    let mut cur_bytes = PUSH_ENVELOPE_BYTES;
    for r in records {
        let size = serde_json::to_vec(&r).map_or(usize::MAX, |v| v.len());
        if size.saturating_add(PUSH_ENVELOPE_BYTES) > MAX_BATCH_BYTES {
            tracing::warn!(entity = %r.entity, id = %r.id, size, "record too large to sync, skipped");
            *skipped += 1;
            continue;
        }
        // Every record after the first adds a comma.
        if !cur.is_empty() && (cur.len() >= BATCH_SIZE || cur_bytes + 1 + size > MAX_BATCH_BYTES) {
            out.push(std::mem::take(&mut cur));
            cur_bytes = PUSH_ENVELOPE_BYTES;
        }
        cur_bytes += size + usize::from(!cur.is_empty());
        cur.push(r);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Refuses to sync a database that is not bound to the signed-in account's workspace: the workspace id the engine was
/// given and, when the transport knows it, the account of its session (its workspace, and the user this database last
/// synced as) must both be the database's. Reads and writes nothing else, so a refusal leaves the cursors alone.
fn check_account(store: &mut Store, expected: &str, session: Option<&User>) -> Result<()> {
    let found = store.account_workspace_id()?;
    if expected.is_empty() || found.as_deref() != Some(expected) {
        return Err(Error::WrongAccount {
            expected: expected.to_string(),
            found: found.unwrap_or_default(),
        });
    }
    if let Some(user) = session {
        let last = projects::account_user(store.conn())?;
        if user.workspace_id.trim() != expected || last.is_some_and(|l| l.id != user.id) {
            return Err(Error::WrongAccount {
                expected: user.workspace_id.trim().to_string(),
                found: expected.to_string(),
            });
        }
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

    /// The session's half of [`check_account`] once more: a transport may learn its account only from its first
    /// request (a session refreshed on demand), so this runs again before anything is pushed and before anything the
    /// server answered is written here.
    fn check_session(&self) -> Result<()> {
        match self.transport.user() {
            Some(user) if user.workspace_id.trim() != self.workspace_id => {
                Err(Error::WrongAccount {
                    expected: user.workspace_id.trim().to_string(),
                    found: self.workspace_id.clone(),
                })
            }
            _ => Ok(()),
        }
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

    /// Whether the database holds a project with another member.
    pub fn has_shared_project(&self) -> Result<bool> {
        let store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        projects::has_shared_project(&store)
    }

    /// One full cycle (see the module docs). Transport failures come back as [`Error::Sync`]; a database bound to
    /// another account as [`Error::WrongAccount`]. Everything done before a failure is kept (each step commits
    /// atomically), and the next cycle carries on from there.
    pub async fn sync_once(&self) -> Result<SyncReport> {
        let _cycle = self.running.lock().await;
        let mut report = SyncReport::default();
        let ws = self.workspace_id.clone();
        let session = self.transport.user();
        self.blocking(move |s| check_account(s, &ws, session.as_ref()))
            .await?;
        self.refresh_projects(&mut report).await?;
        self.register_projects(&mut report).await?;
        let refused = report.refused;
        self.push(&mut report).await?;
        if report.refused > refused {
            // A project this account left (or lost) on another device: drop it now rather than next cycle.
            self.refresh_projects(&mut report).await?;
        }
        self.pull(&mut report).await?;
        // Tasks and notes purged in the account, as this apply saw them: a pending import must not copy them back.
        let purged = self.apply(&mut report).await?;
        let local_db = self.local_db.clone();
        let (seeded, imported) = self
            .blocking(move |s| {
                let seeded = merge::finish_first_pull(s)?;
                let imported = if import::pending_import(s)? && state::first_pull_done(s)? {
                    let path = match local_db {
                        Some(p) => p,
                        None => crate::default_db_path()?,
                    };
                    import::run_pending_import(s, &path, &purged)?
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
            let staged = report.merged;
            self.push(&mut report).await?;
            if report.merged > staged {
                self.apply(&mut report).await?;
            }
        }
        // After the pull, so a task someone assigned this account is usually here when its notification is.
        self.fetch_notifications(&mut report).await?;
        let now = crate::now_ms();
        self.last_sync_at.store(now, Ordering::SeqCst);
        let changed = report.changed_anything();
        report.shared = self
            .blocking(move |s| {
                if changed {
                    // Not written after an idle cycle: every commit makes the app reload what it shows.
                    s.write(|tx| state::set(tx, state::LAST_SYNC_AT, &now.to_string()))?;
                }
                projects::has_shared_project(s)
            })
            .await?;
        tracing::debug!(?report, "sync cycle done");
        Ok(report)
    }

    /// `GET /v1/projects` → the `projects` rows (placeholders for new projects, removal of gone ones, the
    /// invitations), and the signed-in account for projects created offline. A failure other than a lost session or
    /// an outdated app changes nothing: the cycle goes on with the projects already known.
    async fn refresh_projects(&self, report: &mut SyncReport) -> Result<()> {
        let list = match self.transport.projects().await {
            Ok(list) => Some(list),
            Err(e) if e.is_fatal() => return Err(e.into()),
            Err(e) => {
                tracing::warn!(code = e.code(), "can't refresh the projects: {e}");
                None
            }
        };
        self.check_session()?;
        let user = self.transport.user();
        let personal = self.workspace_id.clone();
        let refresh = self
            .blocking(move |s| {
                let _quiet = s.sync_suppression().suppress();
                s.write(|tx| {
                    let mut changed = match &user {
                        Some(u) if u.workspace_id.trim() == personal => {
                            projects::remember_user(tx, u)?
                        }
                        _ => false,
                    };
                    let mut refresh = match &list {
                        Some(list) => projects::apply_project_list(tx, &personal, list)?,
                        None => projects::Refresh::default(),
                    };
                    changed |= refresh.changed;
                    refresh.changed = changed;
                    Ok(refresh)
                })
            })
            .await?;
        report.projects_added += refresh.added;
        report.projects_removed += refresh.removed;
        report.projects_changed |= refresh.changed;
        for id in refresh.delete_on_server {
            self.delete_on_server(id).await?;
        }
        Ok(())
    }

    /// `GET /v1/notifications` after the stored cursor, a few pages at most per cycle, into the bell's General tab
    /// ([`notifications::store_page`]). Nothing is written when nothing came (every commit makes the app reload). A
    /// failure other than a lost session or an outdated app is only logged: the events wait for the next cycle.
    async fn fetch_notifications(&self, report: &mut SyncReport) -> Result<()> {
        for _ in 0..notifications::FETCH_PAGES_PER_CYCLE {
            self.check_session()?;
            let after = self.blocking(|s| notifications::cursor(s.conn())).await?;
            let page = match self.transport.notifications(after.unwrap_or(0)).await {
                Ok(page) => page,
                Err(e) if e.is_fatal() => return Err(e.into()),
                Err(e) => {
                    tracing::warn!(code = e.code(), "can't fetch the notifications: {e}");
                    return Ok(());
                }
            };
            // The first fetch records its cursor even when empty: what comes later is news, not history.
            if page.notifications.is_empty() && after.is_some() {
                return Ok(());
            }
            let more = page.has_more && !page.notifications.is_empty();
            let first = after.is_none();
            let events = page.notifications;
            report.notifications_added += self
                .blocking(move |s| {
                    s.write(|tx| notifications::store_page(tx, &events, first, crate::now_ms()))
                })
                .await?;
            if !more {
                break;
            }
        }
        Ok(())
    }

    /// `DELETE /v1/projects/{id}` for a project deleted here before its registration was confirmed, which the server
    /// has after all. Its deletion is forgotten once the server answers (`404` included); another failure keeps it
    /// for the next cycle (the project stays away from this database meanwhile).
    async fn delete_on_server(&self, id: String) -> Result<()> {
        self.check_session()?;
        match self.transport.delete_project(&id).await {
            Ok(()) => tracing::info!(project = %id, "deleted on the server a project deleted here"),
            Err(e) if e.is_not_found() => {}
            Err(e) if e.is_fatal() => return Err(e.into()),
            Err(e) => {
                tracing::warn!(project = %id, code = e.code(), "can't delete a project deleted here: {e}");
                return Ok(());
            }
        }
        self.blocking(move |s| s.write(|tx| projects::forget_deletion(tx, &id)))
            .await
    }

    /// Registers the projects created here (`POST /v1/projects`). One that fails stays unregistered (its rows wait)
    /// and is tried again next cycle.
    async fn register_projects(&self, report: &mut SyncReport) -> Result<()> {
        let todo = self
            .blocking(|s| projects::unregistered_projects(s.conn()))
            .await?;
        for (id, name) in todo {
            self.check_session()?;
            match self.transport.register_project(&id, &name).await {
                Ok(project) => {
                    let marked = self
                        .blocking(move |s| s.write(|tx| projects::mark_registered(tx, &project)))
                        .await?;
                    if marked.is_none() {
                        // Deleted here while the registration was out.
                        self.delete_on_server(id).await?;
                        continue;
                    }
                    tracing::info!(project = %id, "registered a project");
                    report.projects_registered += 1;
                    report.projects_changed = true;
                }
                Err(e) if e.is_fatal() => return Err(e.into()),
                Err(e) => {
                    tracing::warn!(project = %id, code = e.code(), "can't register a project: {e}");
                }
            }
        }
        Ok(())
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
                let workspaces = projects::pushable_workspaces(s.conn(), s.workspace_id())?;
                let keys = merge::dirty_keys(s.conn(), &workspaces)?;
                merge::encode_keys(s.conn(), &keys, &device)
            })
            .await?;
        for batch in split_batches(records, &mut report.skipped) {
            self.check_session()?;
            let resp = self.transport.push(&batch).await?;
            self.check_session()?;
            report.pushed += batch.len();
            report.push_batches += 1;
            let stats = self
                .blocking(move |s| {
                    let _quiet = s.sync_suppression().suppress();
                    s.write(|tx| merge::apply_push_result(tx, &batch, &resp))
                })
                .await?;
            report.accepted += stats.accepted;
            report.merged += stats.merged;
            report.rejected += stats.rejected;
            report.refused += stats.refused;
        }
        Ok(())
    }

    /// Pulls the personal workspace, then every registered project. A project answered with `404` (this account is
    /// no longer a member) is skipped: the next refresh removes it.
    async fn pull(&self, report: &mut SyncReport) -> Result<()> {
        let since = self
            .blocking(|s| {
                if state::pull_protocol(s)? < PROTOCOL_VERSION {
                    restart_pull(s)?;
                }
                state::last_pulled_seq(s)
            })
            .await?;
        self.pull_workspace(None, since, report).await?;
        let registered = self
            .blocking(|s| projects::registered_projects(s.conn()))
            .await?;
        for (id, since) in registered {
            match self.pull_workspace(Some(id.clone()), since, report).await {
                Err(Error::Sync(e)) if e.is_not_found() => {
                    tracing::info!(project = %id, "the project can't be pulled any more; skipped");
                }
                other => other?,
            }
        }
        Ok(())
    }

    /// Pulls one workspace (`None` = the personal one) from `since` until the server has nothing more.
    async fn pull_workspace(
        &self,
        workspace: Option<String>,
        mut since: i64,
        report: &mut SyncReport,
    ) -> Result<()> {
        loop {
            let page = self
                .transport
                .pull(workspace.as_deref(), since, self.page_size)
                .await
                .map_err(Error::from)?;
            self.check_session()?;
            let (count, next, has_more) = (page.records.len(), page.next_seq, page.has_more);
            report.pulled += count;
            report.pull_pages += 1;
            if count > 0 || next > since {
                let ws = workspace.clone();
                self.blocking(move |s| {
                    s.write(|tx| merge::stage_page(tx, ws.as_deref(), since, &page))
                })
                .await?;
            }
            if !has_more {
                break;
            }
            if next <= since {
                tracing::warn!(
                    since,
                    next,
                    workspace = workspace.as_deref().unwrap_or("personal"),
                    "the pull cursor did not move; stopping this pull"
                );
                break;
            }
            since = next;
        }
        Ok(())
    }

    /// Applies the inbox and repairs the board. Returns the ids of the tasks and notes whose purge record it applied
    /// or ignored ([`ApplyStats::purged_ids`]).
    async fn apply(&self, report: &mut SyncReport) -> Result<PurgedIds> {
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
        let purged = std::mem::take(&mut stats.purged_ids);
        report.add(stats);
        report.repaired += repaired;
        Ok(purged)
    }
}

/// Starts the personal pull cursor again from seq 0 and records that it is now built with [`PROTOCOL_VERSION`], in one
/// transaction (`docs/sync-protocol.md` → Versioning). A server only sends a client the entities its version knows,
/// so a cursor built with an older version may have moved past records of newer entities (notes, for version 1).
/// Pulling everything again is safe: a record whose version is already here only marks the row clean (it is ours or
/// was applied before) and an older one is ignored, so nothing becomes dirty or conflicts. From here on the cursor
/// moves with the pages staged by this version, so an interrupted re-pull resumes like any other pull.
fn restart_pull(store: &mut Store) -> Result<()> {
    store.write(|tx| {
        let cursor = state::get_i64(tx, state::LAST_PULLED_SEQ)?.unwrap_or(0);
        if cursor != 0 {
            tracing::info!(
                cursor,
                protocol = PROTOCOL_VERSION,
                "the pull cursor was built with an older protocol version; pulling everything again"
            );
            state::set(tx, state::LAST_PULLED_SEQ, "0")?;
        }
        state::set(tx, state::PULL_PROTOCOL, &PROTOCOL_VERSION.to_string())
    })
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
            fields: None,
            version: 1,
            hlc: "000000000000001-00000".into(),
            deleted: false,
            device_id: "d".into(),
            server_seq: None,
            updated_at: None,
            hidden: false,
        }
    }

    /// The push body exactly as the client sends it.
    fn body_len(batch: &[SyncRecord]) -> usize {
        serde_json::to_vec(&crate::sync::PushRequest {
            records: batch.to_vec(),
        })
        .unwrap()
        .len()
    }

    fn json_len(r: &SyncRecord) -> usize {
        serde_json::to_vec(r).unwrap().len()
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

    #[test]
    fn every_push_body_stays_within_four_mib() {
        // Notes of up to 1 MiB, some of them all quotes and newlines (each byte becomes two in JSON).
        let mut records = Vec::new();
        for i in 0..12 {
            let mut r = rec(i, 0);
            r.entity = "notes".into();
            let body = match i % 3 {
                0 => "x".repeat(1024 * 1024),
                1 => "\"\n".repeat(512 * 1024),
                _ => "y".repeat(300 * 1024),
            };
            r.data = Some(serde_json::json!({ "title": format!("Note {i}"), "body": body }));
            records.push(r);
        }
        let mut skipped = 0;
        let batches = split_batches(records.clone(), &mut skipped);
        assert_eq!(skipped, 0);
        assert!(batches.len() > 3, "{}", batches.len());
        let flat: Vec<SyncRecord> = batches.iter().flatten().cloned().collect();
        assert_eq!(flat, records, "nothing lost, order kept");
        for b in &batches {
            assert!(body_len(b) <= MAX_BATCH_BYTES, "{} bytes", body_len(b));
        }
        // A batch is only cut when the next record would not fit.
        for pair in batches.windows(2) {
            let mut joined = pair[0].clone();
            joined.push(pair[1][0].clone());
            assert!(body_len(&joined) > MAX_BATCH_BYTES);
        }
    }

    #[test]
    fn a_record_that_fills_a_request_exactly_is_sent_alone() {
        let base = json_len(&rec(0, 0));
        let fits = MAX_BATCH_BYTES - PUSH_ENVELOPE_BYTES - base;
        let mut skipped = 0;
        let b = split_batches(vec![rec(0, fits), rec(1, 0)], &mut skipped);
        assert_eq!(skipped, 0);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), vec![1, 1]);
        assert_eq!(body_len(&b[0]), MAX_BATCH_BYTES);
        let b = split_batches(vec![rec(0, fits + 1)], &mut skipped);
        assert!(b.is_empty());
        assert_eq!(skipped, 1, "one byte too many for a request of its own");
    }
}
