//! Task numbers (docs/sync-protocol.md → Projects → Task numbers): the `number` of every `board_tasks` record, from
//! which clients make task codes such as `GBI-00011`. The server decides them, per stream (an account's personal
//! workspace, each project):
//!
//! - a task's number is unique among every task the stream ever held (trashed and purged ones included) and never
//!   reused: `task_numbers` / `project_task_numbers` keep the number of every task id, also after a purge;
//! - once the server has a number for a task id, that number never changes, whatever a client pushes later;
//! - a new task keeps the number its client proposed (the board's highest + 1, as that client sees it) when it is
//!   from 1 to [`MAX_PROPOSED_NUMBER`] and not taken; otherwise (an older client that does not know the key, an invalid
//!   or a taken number) it gets the stream's highest number ever + 1.
//!
//! The server's number replaces a different one with a server stamp ([`Version::server_set`]): the push is `merged`
//! and the client takes it. A version that lacks the key (from a client that does not know it) gets it at the record's
//! own stamp ([`Version::server_add`]), so such a push is still `accepted`.
//!
//! Pushes into one stream are serialized (a push locks the account's row for its personal records, and each project
//! it writes; [`crate::sync::push`]), so two pushes never draw the same number; the unique index is the safety net.

use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::merge::Version;
use crate::sync::{load_entity, store_version, Stream, BOARD_TASKS};

/// The `data` key of a task's number.
pub const NUMBER: &str = "number";
/// The greatest number a client may propose; a greater one is replaced like a taken one.
pub const MAX_PROPOSED_NUMBER: i64 = 999_999_999;

/// The statements of one stream kind's numbers table.
struct Table {
    /// The number of the task `$2`.
    number_of: &'static str,
    /// Takes the number `$3` for the task `$2` unless the number (or the task) has one already: returns it when taken.
    claim: &'static str,
    /// The stream's highest number ever + 1.
    next: &'static str,
    /// Gives the task `$2` the number `$3` (an error when either has one).
    insert: &'static str,
    /// Every `(task_id, number)` of the stream.
    all: &'static str,
}

macro_rules! table {
    ($table:literal, $key:literal) => {
        Table {
            number_of: concat!(
                "SELECT number FROM ",
                $table,
                " WHERE ",
                $key,
                " = $1 AND task_id = $2"
            ),
            claim: concat!(
                "INSERT INTO ",
                $table,
                " (",
                $key,
                ", task_id, number) VALUES ($1, $2, $3) ",
                "ON CONFLICT DO NOTHING RETURNING number"
            ),
            next: concat!(
                "SELECT coalesce(max(number), 0) + 1 FROM ",
                $table,
                " WHERE ",
                $key,
                " = $1"
            ),
            insert: concat!(
                "INSERT INTO ",
                $table,
                " (",
                $key,
                ", task_id, number) VALUES ($1, $2, $3)"
            ),
            all: concat!(
                "SELECT task_id, number FROM ",
                $table,
                " WHERE ",
                $key,
                " = $1"
            ),
        }
    };
}

const PERSONAL: Table = table!("task_numbers", "user_id");
const PROJECT: Table = table!("project_task_numbers", "project_id");

fn table(stream: Stream) -> &'static Table {
    match stream {
        Stream::Personal(_) => &PERSONAL,
        Stream::Project(_) => &PROJECT,
    }
}

/// A number a client may propose: a JSON integer from 1 to [`MAX_PROPOSED_NUMBER`].
pub fn proposed(value: Option<&Value>) -> Option<i64> {
    value
        .and_then(Value::as_i64)
        .filter(|n| (1..=MAX_PROPOSED_NUMBER).contains(n))
}

/// What becomes of the number a task's version holds, given the number the server has for the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// The version holds it already.
    Keep,
    /// The version lacks the key: add it ([`Version::server_add`]).
    Add(i64),
    /// The version holds another value: replace it ([`Version::server_set`]).
    Change(i64),
}

/// [`Decision`] for a version holding `held` (`None`: no `number` key) when the server's number is `number`.
pub fn decide(held: Option<&Value>, number: i64) -> Decision {
    match held {
        None => Decision::Add(number),
        Some(v) if v.as_i64() == Some(number) => Decision::Keep,
        Some(_) => Decision::Change(number),
    }
}

/// Applies a decision to a version.
pub fn apply(version: &mut Version, decision: Decision) {
    match decision {
        Decision::Keep => {}
        Decision::Add(n) => version.server_add(NUMBER, Value::from(n)),
        Decision::Change(n) => version.server_set(NUMBER, Value::from(n)),
    }
}

async fn number_of(
    conn: &mut PgConnection,
    stream: Stream,
    task_id: &str,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(table(stream).number_of)
        .bind(stream.key())
        .bind(task_id)
        .fetch_optional(conn)
        .await
}

/// Takes `number` for `task_id` when nobody has it: whether it did.
async fn claim(
    conn: &mut PgConnection,
    stream: Stream,
    task_id: &str,
    number: i64,
) -> Result<bool, sqlx::Error> {
    let taken: Option<i64> = sqlx::query_scalar(table(stream).claim)
        .bind(stream.key())
        .bind(task_id)
        .bind(number)
        .fetch_optional(conn)
        .await?;
    Ok(taken.is_some())
}

/// Gives `task_id` the stream's next number (highest ever + 1) and returns it. The stream must be locked.
async fn give_next(
    conn: &mut PgConnection,
    stream: Stream,
    task_id: &str,
) -> Result<i64, sqlx::Error> {
    let next: i64 = sqlx::query_scalar(table(stream).next)
        .bind(stream.key())
        .fetch_one(&mut *conn)
        .await?;
    // Nobody else draws a number of this stream meanwhile (it is locked); the unique index is the safety net.
    sqlx::query(table(stream).insert)
        .bind(stream.key())
        .bind(task_id)
        .bind(next)
        .execute(conn)
        .await?;
    Ok(next)
}

/// Settles the number of the task `task_id` whose merged version (pushed, or stored and pushed) is `result`, in a
/// push holding the stream's lock: the number the server has for it, else the proposed one when free, else the next.
pub(crate) async fn settle(
    conn: &mut PgConnection,
    stream: Stream,
    task_id: &str,
    result: &mut Version,
) -> Result<(), sqlx::Error> {
    let Some(data) = result.data.as_ref() else {
        return Ok(());
    };
    let held = data.get(NUMBER).cloned();
    let number = match number_of(conn, stream, task_id).await? {
        Some(number) => number,
        None => {
            if let Some(n) = proposed(held.as_ref()) {
                if claim(conn, stream, task_id, n).await? {
                    return Ok(());
                }
            }
            give_next(conn, stream, task_id).await?
        }
    };
    apply(result, decide(held.as_ref(), number));
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// At start
// ---------------------------------------------------------------------------------------------------------------

/// Streams with a stored task (not purged) the numbers table lacks, or whose `number` is not the table's.
const PERSONAL_PENDING: &str = "\
SELECT DISTINCT r.user_id FROM records r \
LEFT JOIN task_numbers n ON n.user_id = r.user_id AND n.task_id = r.id \
WHERE r.entity = 'board_tasks' AND r.data IS NOT NULL AND (n.number IS NULL \
OR jsonb_typeof(r.data->'number') IS DISTINCT FROM 'number' OR r.data->>'number' <> n.number::text) \
ORDER BY r.user_id";
const PROJECT_PENDING: &str = "\
SELECT DISTINCT r.project_id FROM project_records r \
LEFT JOIN project_task_numbers n ON n.project_id = r.project_id AND n.task_id = r.id \
WHERE r.entity = 'board_tasks' AND r.data IS NOT NULL AND (n.number IS NULL \
OR jsonb_typeof(r.data->'number') IS DISTINCT FROM 'number' OR r.data->>'number' <> n.number::text) \
ORDER BY r.project_id";

/// Gives every stored task its number (run at start, before serving; idempotent): tasks stored before numbers
/// existed, and tasks a previous binary stored after a rollback. Per stream, in the order of `created_at` (as a number)
/// then id: first the tasks whose valid number nobody has keep it, then every other one gets the stream's next number;
/// a task the table has keeps the table's. A changed record gets a server stamp (newer than
/// `000000000000000-00000/server`, at which clients number the tasks they hold, so the server's wins) and a new
/// `server_seq`, so every client pulls it again. Returns how many records it changed.
pub async fn backfill(pool: &PgPool) -> Result<u64, sqlx::Error> {
    let mut changed = 0;
    let personal: Vec<Uuid> = sqlx::query_scalar(PERSONAL_PENDING).fetch_all(pool).await?;
    for user_id in personal {
        changed += backfill_stream(pool, Stream::Personal(user_id)).await?;
    }
    let projects: Vec<Uuid> = sqlx::query_scalar(PROJECT_PENDING).fetch_all(pool).await?;
    for project_id in projects {
        changed += backfill_stream(pool, Stream::Project(project_id)).await?;
    }
    Ok(changed)
}

/// Locks the stream like a push does: `false` when it is gone.
async fn lock_stream(conn: &mut PgConnection, stream: Stream) -> Result<bool, sqlx::Error> {
    match stream {
        Stream::Personal(user_id) => Ok(sqlx::query(
            "SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE",
        )
        .bind(user_id)
        .fetch_optional(conn)
        .await?
        .is_some()),
        Stream::Project(project_id) => crate::projects::lock_project(conn, project_id).await,
    }
}

/// `created_at` as a number (a string holding one counts; anything else is 0).
fn created_at(version: &Version) -> i64 {
    match version.data.as_ref().and_then(|d| d.get("created_at")) {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<f64>().map_or(0, |f| f as i64),
        _ => 0,
    }
}

async fn backfill_stream(pool: &PgPool, stream: Stream) -> Result<u64, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if !lock_stream(&mut tx, stream).await? {
        return Ok(0);
    }
    let mut tasks: Vec<_> = load_entity(&mut tx, stream, BOARD_TASKS)
        .await?
        .into_iter()
        .filter(|t| t.version.data.is_some())
        .collect();
    tasks.sort_by(|a, b| (created_at(&a.version), &a.id).cmp(&(created_at(&b.version), &b.id)));
    let rows: Vec<(String, i64)> = sqlx::query_as(table(stream).all)
        .bind(stream.key())
        .fetch_all(&mut *tx)
        .await?;
    let mut numbers: HashMap<String, i64> = rows.into_iter().collect();
    let mut taken: HashSet<i64> = numbers.values().copied().collect();

    // The tasks the table lacks keep a valid number nobody has (the first one, in order, when two hold the same).
    for task in &tasks {
        if numbers.contains_key(&task.id) {
            continue;
        }
        let held = task.version.data.as_ref().and_then(|d| d.get(NUMBER));
        if let Some(n) = proposed(held).filter(|n| !taken.contains(n)) {
            if claim(&mut tx, stream, &task.id, n).await? {
                numbers.insert(task.id.clone(), n);
                taken.insert(n);
            }
        }
    }
    // Then every task holds the table's number; the others get the next ones.
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut changed = 0;
    for task in tasks {
        let number = match numbers.get(&task.id) {
            Some(n) => *n,
            None => give_next(&mut tx, stream, &task.id).await?,
        };
        let held = task.version.data.as_ref().and_then(|d| d.get(NUMBER));
        if decide(held, number) == Decision::Keep {
            continue;
        }
        let mut version = task.version.clone();
        version.server_set(NUMBER, Value::from(number));
        store_version(
            &mut tx,
            stream,
            (&task.entity, &task.id, &task.workspace_id),
            &version,
            now_ms,
        )
        .await?;
        changed += 1;
    }
    tx.commit().await?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merge::{won_everything, Fields, LOWEST_STAMP};
    use serde_json::json;

    fn task(hlc: &str, data: Value) -> Version {
        Version {
            data: data.as_object().cloned(),
            fields: Fields::new(),
            deleted: false,
            version: 1,
            hlc: hlc.into(),
            device_id: "dev-a".into(),
        }
        .complete()
    }

    #[test]
    fn proposed_numbers() {
        assert_eq!(proposed(Some(&json!(1))), Some(1));
        assert_eq!(proposed(Some(&json!(42))), Some(42));
        assert_eq!(
            proposed(Some(&json!(MAX_PROPOSED_NUMBER))),
            Some(MAX_PROPOSED_NUMBER)
        );
        for bad in [
            json!(0),
            json!(-3),
            json!(2.5),
            json!(3.0),
            json!("7"),
            json!(null),
            json!(MAX_PROPOSED_NUMBER + 1),
            json!(u64::MAX),
        ] {
            assert_eq!(proposed(Some(&bad)), None, "{bad}");
        }
        assert_eq!(proposed(None), None);
    }

    #[test]
    fn decisions() {
        assert_eq!(decide(Some(&json!(5)), 5), Decision::Keep);
        assert_eq!(decide(Some(&json!(4)), 5), Decision::Change(5));
        assert_eq!(decide(Some(&json!(5.0)), 5), Decision::Change(5));
        assert_eq!(decide(Some(&json!(null)), 5), Decision::Change(5));
        assert_eq!(decide(None, 5), Decision::Add(5));
    }

    /// A number the client did not send is added at the record's stamp (the push won what it sent); one that replaces
    /// the client's carries a newer, server stamp, which is also the record's.
    #[test]
    fn decisions_applied() {
        let hlc = "001731340800000-00007";
        let pushed = task(hlc, json!({ "title": "T" }));
        let mut added = pushed.clone();
        apply(&mut added, Decision::Add(3));
        assert_eq!(added.data.as_ref().unwrap()[NUMBER], 3);
        assert_eq!(added.fields[NUMBER], pushed.stamp());
        assert!(won_everything(&pushed, &added));

        let pushed = task(hlc, json!({ "title": "T", "number": 2 }));
        let mut kept = pushed.clone();
        apply(&mut kept, Decision::Keep);
        assert_eq!(kept, pushed);
        let mut changed = pushed.clone();
        apply(&mut changed, Decision::Change(9));
        assert_eq!(changed.data.as_ref().unwrap()[NUMBER], 9);
        assert_eq!(changed.stamp(), "001731340800000-00008/server");
        assert_eq!(changed.fields[NUMBER], changed.stamp());
        assert!(changed.fields[NUMBER] > pushed.fields[NUMBER]);
        assert!(changed.fields[NUMBER].as_str() > LOWEST_STAMP);
        assert!(!won_everything(&pushed, &changed));
    }

    #[test]
    fn creation_order() {
        let at = |data: Value| created_at(&task("000000000000001-00000", data));
        assert_eq!(
            at(json!({ "created_at": 1_731_340_800_000_i64 })),
            1_731_340_800_000
        );
        assert_eq!(at(json!({ "created_at": 12.9 })), 12);
        assert_eq!(at(json!({ "created_at": " 7 " })), 7);
        assert_eq!(at(json!({ "created_at": null })), 0);
        assert_eq!(at(json!({})), 0);
    }

    #[test]
    fn statements_name_their_table() {
        assert!(PERSONAL
            .claim
            .starts_with("INSERT INTO task_numbers (user_id, task_id"));
        assert!(PROJECT
            .claim
            .starts_with("INSERT INTO project_task_numbers (project_id, task_id"));
        assert!(PERSONAL
            .next
            .contains("FROM task_numbers WHERE user_id = $1"));
        assert!(PROJECT
            .number_of
            .contains("FROM project_task_numbers WHERE project_id = $1"));
    }
}
