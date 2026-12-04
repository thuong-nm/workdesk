//! The bell's "General" notifications (DECISIONS D115): what other members did that concerns this account (assigned
//! it a task, changed its role, removed it from a project), as the sync server recorded it (`GET /v1/notifications`,
//! `docs/sync-protocol.md` → Notifications).
//!
//! The sync engine fetches them after each cycle's pull and stores them ([`store_page`]); the app lists them
//! ([`list`]), marks them read ([`mark_read`]) and announces the new ones as system notifications
//! ([`claim_unannounced`]). Local only, never synced: every device fetches the events itself and keeps its own read
//! marks, as the rest of the bell does (D80). The local profile has none.

use rusqlite::{params, Connection, Row};
use serde::Serialize;

use crate::sync::{state, ServerNotification};
use crate::{now_ms, Result, Store};

/// Events asked for per request (the server's maximum).
pub const FETCH_PAGE: usize = 200;
/// Pages fetched in one sync cycle at most; the rest comes with the next cycle.
pub(crate) const FETCH_PAGES_PER_CYCLE: usize = 5;
/// The bell lists this many at most, newest first.
pub const LIST_LIMIT: usize = 200;
/// Events older than this are deleted (the server keeps them as long).
const KEEP_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Past this many, the oldest are deleted.
const KEEP_ROWS: i64 = 300;
/// History (events from before the database's first fetch) older than this arrives read: a new device is not handed a
/// month of news.
const HISTORY_NEW_MS: i64 = 24 * 60 * 60 * 1000;

/// What happened (the wire's `kind`, camelCase in IPC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NotificationKind {
    /// Another member assigned this account a task.
    TaskAssigned,
    /// The owner changed this account's role on a project.
    RoleChanged,
    /// The owner removed this account from a project.
    RemovedFromProject,
}

impl NotificationKind {
    /// The kind of a wire name; `None` for one this version does not know (such events are skipped).
    pub fn from_wire(kind: &str) -> Option<Self> {
        match kind {
            "task_assigned" => Some(Self::TaskAssigned),
            "role_changed" => Some(Self::RoleChanged),
            "removed_from_project" => Some(Self::RemovedFromProject),
            _ => None,
        }
    }
}

/// A notification of the bell's General tab (`GeneralNotification` of `docs/ipc.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralNotification {
    /// The server's sequence number, as text.
    pub id: String,
    pub kind: NotificationKind,
    pub project_id: String,
    /// The project's name here when it still is, else its name when the event was recorded.
    pub project_name: String,
    /// `""` unless the kind is about a task.
    pub task_id: String,
    /// The task's title here when it still is, else its title when the event was recorded.
    pub task_title: String,
    /// The task is on a board here (not in the trash), so it can be opened.
    pub task_available: bool,
    /// `role_changed`: the new role (`owner`, `manager`, `developer`); `""` otherwise.
    pub role: String,
    /// Who did it (a name, or an email address when the person has no name).
    pub actor_name: String,
    /// Milliseconds since the Unix epoch.
    pub created_at: i64,
    pub read: bool,
}

/// The `seq` after which the next fetch continues; `None` before the first fetch.
pub(crate) fn cursor(conn: &Connection) -> Result<Option<i64>> {
    state::get_i64(conn, state::NOTIFICATIONS_CURSOR)
}

/// Stores a fetched page and moves the cursor past it; returns how many events are new here. Events of a kind this
/// version does not know are skipped (the cursor still moves past them).
///
/// The database's first fetch records when it happened (`notifications_since`). Events recorded before then are
/// history: they count as announced, and those older than a day before it as read. Deciding by time rather than by
/// page keeps a long history history even when it takes several pages or cycles to fetch.
pub(crate) fn store_page(
    conn: &Connection,
    events: &[ServerNotification],
    now: i64,
) -> Result<usize> {
    let since = match state::get_i64(conn, state::NOTIFICATIONS_SINCE)? {
        Some(since) => since,
        None => {
            state::set(conn, state::NOTIFICATIONS_SINCE, &now.to_string())?;
            now
        }
    };
    let mut cursor = cursor(conn)?.unwrap_or(0);
    let mut added = 0;
    let mut insert = conn.prepare_cached(
        "INSERT OR IGNORE INTO notifications (seq, kind, project_id, project_name, task_id, task_title, role,
             actor_name, created_at, read_at, notified_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for e in events {
        cursor = cursor.max(e.seq);
        if NotificationKind::from_wire(&e.kind).is_none() {
            continue;
        }
        let created_at = if e.created_at > 0 { e.created_at } else { now };
        let history = created_at <= since;
        let read_at = (history && since - created_at > HISTORY_NEW_MS).then_some(now);
        let notified_at = history.then_some(now);
        added += insert.execute(params![
            e.seq,
            e.kind,
            e.project_id,
            e.project_name,
            e.task_id,
            e.task_title,
            e.role,
            e.actor_name,
            created_at,
            read_at,
            notified_at,
        ])?;
    }
    state::set(conn, state::NOTIFICATIONS_CURSOR, &cursor.to_string())?;
    prune(conn, now)?;
    Ok(added)
}

/// Deletes what is older than [`KEEP_MS`], then all but the newest [`KEEP_ROWS`].
fn prune(conn: &Connection, now: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM notifications WHERE created_at < ?1",
        [now - KEEP_MS],
    )?;
    conn.execute(
        "DELETE FROM notifications WHERE seq NOT IN (SELECT seq FROM notifications ORDER BY seq DESC LIMIT ?1)",
        [KEEP_ROWS],
    )?;
    Ok(())
}

/// The General tab: newest first, at most [`LIST_LIMIT`] (none on the local profile).
pub fn list(store: &Store) -> Result<Vec<GeneralNotification>> {
    select(store.conn(), "1")
}

/// Marks the notifications `ids` read (`None` = all of them). Unknown ids are ignored.
pub fn mark_read(store: &mut Store, ids: Option<&[String]>) -> Result<()> {
    let now = now_ms();
    store.write(|tx| {
        match ids {
            None => {
                tx.execute(
                    "UPDATE notifications SET read_at = ?1 WHERE read_at IS NULL",
                    [now],
                )?;
            }
            Some(ids) => {
                let mut update = tx.prepare_cached(
                    "UPDATE notifications SET read_at = ?1 WHERE seq = ?2 AND read_at IS NULL",
                )?;
                for seq in ids.iter().filter_map(|id| id.trim().parse::<i64>().ok()) {
                    update.execute(params![now, seq])?;
                }
            }
        }
        Ok(())
    })
}

/// The notifications not announced yet and still unread, oldest first; all of them count as announced from now on
/// (an unread one is announced once, a read one never). Writes only when there is something to claim: the app asks
/// on every change of the database, and each write wakes the sync scheduler.
pub fn claim_unannounced(store: &mut Store) -> Result<Vec<GeneralNotification>> {
    let pending: bool = store.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM notifications WHERE notified_at IS NULL)",
        [],
        |r| r.get(0),
    )?;
    if !pending {
        return Ok(Vec::new());
    }
    let now = now_ms();
    store.write(|tx| {
        let mut fresh = select(tx, "n.notified_at IS NULL AND n.read_at IS NULL")?;
        fresh.reverse();
        tx.execute(
            "UPDATE notifications SET notified_at = ?1 WHERE notified_at IS NULL",
            [now],
        )?;
        Ok(fresh)
    })
}

/// The notifications matching `filter` (an SQL condition on `n`), newest first, with the project's and the task's
/// current names when they are here.
fn select(conn: &Connection, filter: &str) -> Result<Vec<GeneralNotification>> {
    let sql = format!(
        "SELECT n.seq, n.kind, n.project_id, n.project_name, n.task_id, n.task_title, n.role, n.actor_name,
                n.created_at, n.read_at IS NOT NULL, w.name, t.title
         FROM notifications n
         LEFT JOIN workspaces w ON n.project_id <> '' AND w.id = n.project_id AND w.deleted = 0
         LEFT JOIN board_tasks t ON n.task_id <> '' AND t.id = n.task_id AND t.workspace_id = n.project_id
              AND t.deleted = 0
         WHERE {filter}
         ORDER BY n.seq DESC
         LIMIT {LIST_LIMIT}"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    let mut out = Vec::new();
    for row in rows {
        if let Some(n) = row? {
            out.push(n);
        }
    }
    Ok(out)
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Option<GeneralNotification>> {
    let kind: String = r.get(1)?;
    let Some(kind) = NotificationKind::from_wire(&kind) else {
        return Ok(None);
    };
    let live_project: Option<String> = r.get(10)?;
    let live_task: Option<String> = r.get(11)?;
    Ok(Some(GeneralNotification {
        id: r.get::<_, i64>(0)?.to_string(),
        kind,
        project_id: r.get(2)?,
        project_name: live_project.unwrap_or(r.get(3)?),
        task_id: r.get(4)?,
        task_available: live_task.is_some(),
        task_title: live_task.unwrap_or(r.get(5)?),
        role: r.get(6)?,
        actor_name: r.get(7)?,
        created_at: r.get(8)?,
        read: r.get(9)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(seq: i64, kind: &str, created_at: i64) -> ServerNotification {
        ServerNotification {
            seq,
            kind: kind.into(),
            project_id: "p1".into(),
            project_name: "Web".into(),
            task_id: if kind == "task_assigned" {
                "t1".into()
            } else {
                String::new()
            },
            task_title: if kind == "task_assigned" {
                "Fix login".into()
            } else {
                String::new()
            },
            role: if kind == "role_changed" {
                "developer".into()
            } else {
                String::new()
            },
            actor_name: "An".into(),
            created_at,
        }
    }

    /// Stores `events` as a fetch at `now`: the database's first one (`first`), else one after an earlier first
    /// fetch, long ago.
    fn store_events(
        store: &mut Store,
        events: &[ServerNotification],
        first: bool,
        now: i64,
    ) -> usize {
        store
            .write(|tx| {
                if !first && state::get_i64(tx, state::NOTIFICATIONS_SINCE)?.is_none() {
                    state::set(tx, state::NOTIFICATIONS_SINCE, "1")?;
                }
                store_page(tx, events, now)
            })
            .unwrap()
    }

    #[test]
    fn stored_events_are_listed_newest_first_and_unknown_kinds_are_skipped() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        assert_eq!(cursor(store.conn()).unwrap(), None);
        let added = store_events(
            &mut store,
            &[
                event(3, "task_assigned", now - 2000),
                event(4, "something_new", now - 1500),
                event(5, "role_changed", now - 1000),
            ],
            false,
            now,
        );
        assert_eq!(added, 2);
        assert_eq!(
            cursor(store.conn()).unwrap(),
            Some(5),
            "past the unknown kind too"
        );
        let listed = list(&store).unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|n| (n.id.as_str(), n.kind))
                .collect::<Vec<_>>(),
            vec![
                ("5", NotificationKind::RoleChanged),
                ("3", NotificationKind::TaskAssigned)
            ]
        );
        let assigned = &listed[1];
        assert_eq!(
            assigned.task_title, "Fix login",
            "the recorded title: the task is not here"
        );
        assert!(!assigned.task_available);
        assert_eq!(assigned.project_name, "Web");
        assert!(!assigned.read);
        assert_eq!(listed[0].role, "developer");

        // The same page again (a retried fetch) adds nothing.
        assert_eq!(
            store_events(
                &mut store,
                &[event(5, "role_changed", now - 1000)],
                false,
                now
            ),
            0
        );
    }

    #[test]
    fn a_task_here_gives_its_live_title_and_can_be_opened() {
        let mut store = Store::open_in_memory().unwrap();
        let personal = store.workspace_id().to_string();
        let now = now_ms();
        let task = crate::board::create_task(
            &mut store,
            None,
            crate::board::NewTask {
                title: "Renamed since".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let mut e = event(1, "task_assigned", now);
        e.project_id = personal;
        e.task_id = task.id.clone();
        store_events(&mut store, &[e], false, now);
        let n = &list(&store).unwrap()[0];
        assert!(n.task_available);
        assert_eq!(n.task_title, "Renamed since");

        crate::board::delete_task(&mut store, None, &task.id).unwrap();
        let n = &list(&store).unwrap()[0];
        assert!(!n.task_available, "a trashed task can't be opened");
        assert_eq!(n.task_title, "Fix login");
    }

    #[test]
    fn marking_read_and_announcing() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        store_events(
            &mut store,
            &[
                event(1, "task_assigned", now - 3000),
                event(2, "role_changed", now - 2000),
                event(3, "removed_from_project", now - 1000),
            ],
            false,
            now,
        );
        mark_read(&mut store, Some(&["2".to_string(), "x".to_string()])).unwrap();
        let fresh = claim_unannounced(&mut store).unwrap();
        assert_eq!(
            fresh.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "3"],
            "unread ones, oldest first"
        );
        assert!(
            claim_unannounced(&mut store).unwrap().is_empty(),
            "announced once"
        );

        mark_read(&mut store, None).unwrap();
        assert!(list(&store).unwrap().iter().all(|n| n.read));
    }

    #[test]
    fn the_first_fetch_announces_nothing_and_old_events_arrive_read() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        store_events(
            &mut store,
            &[
                event(1, "task_assigned", now - 3 * HISTORY_NEW_MS),
                event(2, "task_assigned", now - 1000),
            ],
            true,
            now,
        );
        let listed = list(&store).unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|n| (n.id.as_str(), n.read))
                .collect::<Vec<_>>(),
            vec![("2", false), ("1", true)]
        );
        assert!(claim_unannounced(&mut store).unwrap().is_empty());
    }

    #[test]
    fn history_stays_history_over_several_fetches() {
        let mut store = Store::open_in_memory().unwrap();
        let first = now_ms();
        store_events(
            &mut store,
            &[event(1, "task_assigned", first - 5000)],
            true,
            first,
        );
        // The rest of the history comes in later pages (or cycles); an event recorded after the first fetch is news.
        let later = first + 60_000;
        store_events(
            &mut store,
            &[
                event(2, "task_assigned", first - 4000),
                event(3, "task_assigned", first + 1000),
            ],
            false,
            later,
        );
        let announced = claim_unannounced(&mut store).unwrap();
        assert_eq!(
            announced.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            vec!["3"]
        );
    }

    #[test]
    fn old_and_surplus_events_are_pruned() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let mut events = vec![event(1, "task_assigned", now - KEEP_MS - 1)];
        events.extend((2..=(KEEP_ROWS + 10)).map(|seq| event(seq, "task_assigned", now - 1000)));
        store_events(&mut store, &events, false, now);
        let count: i64 = store
            .conn()
            .query_row("SELECT count(*) FROM notifications", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, KEEP_ROWS);
        let oldest: i64 = store
            .conn()
            .query_row("SELECT min(seq) FROM notifications", [], |r| r.get(0))
            .unwrap();
        assert_eq!(oldest, 11, "the oldest and the expired went first");
    }
}
