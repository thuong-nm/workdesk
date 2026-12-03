//! The sync columns are stamped by SQLite triggers (migration `0003_sync.sql`, `docs/sync-protocol.md` → Local
//! schema), so every writer — the app, the MCP server on its own connection — is synced without code of its own.

use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection};
use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::sync::Hlc;
use workdesk_core::Store;

#[derive(Debug, Clone, PartialEq)]
struct Stamp {
    hlc: String,
    dirty: i64,
    version: i64,
    device_id: String,
}

/// A read-only look at the database (no sync functions needed for reads).
fn peek(path: &std::path::Path) -> Connection {
    Connection::open(path).unwrap()
}

fn stamp(conn: &Connection, table: &str, id: &str) -> Stamp {
    conn.query_row(
        &format!("SELECT hlc, dirty, version, device_id FROM {table} WHERE id = ?1"),
        [id],
        |r| {
            Ok(Stamp {
                hlc: r.get(0)?,
                dirty: r.get(1)?,
                version: r.get(2)?,
                device_id: r.get(3)?,
            })
        },
    )
    .unwrap()
}

fn device_id(conn: &Connection) -> String {
    conn.query_row(
        "SELECT value FROM sync_state WHERE key = 'device_id'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn setup() -> (tempfile::TempDir, std::path::PathBuf, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    let store = Store::open(&path).unwrap();
    (dir, path, store)
}

fn new_task(store: &mut Store, title: &str, assignees: &[&str]) -> String {
    board::create_task(
        store,
        None,
        NewTask {
            title: title.into(),
            assignees: assignees.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn inserts_and_updates_are_stamped() {
    let (_dir, path, mut store) = setup();
    let db = peek(&path);
    let me = device_id(&db);

    // The seeded rows are stamped too.
    let col = board::list_columns(&store, None).unwrap()[0].id.clone();
    let c = stamp(&db, "board_columns", &col);
    assert!(Hlc::is_valid(&c.hlc));
    assert_eq!((c.dirty, c.device_id.as_str()), (1, me.as_str()));

    let id = new_task(&mut store, "Write the spec", &[]);
    let a = stamp(&db, "board_tasks", &id);
    assert!(Hlc::is_valid(&a.hlc));
    assert_eq!(
        (a.dirty, a.version, a.device_id.as_str()),
        (1, 1, me.as_str())
    );

    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            title: Some("Write the sync spec".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let b = stamp(&db, "board_tasks", &id);
    assert!(b.hlc > a.hlc, "{} > {}", b.hlc, a.hlc);
    assert_eq!(b.version, 2);

    board::move_task(&mut store, None, &id, Some("Done"), board::Position::Top).unwrap();
    let c = stamp(&db, "board_tasks", &id);
    assert!(c.hlc > b.hlc);
}

#[test]
fn changing_assignees_stamps_the_task() {
    let (_dir, path, mut store) = setup();
    let db = peek(&path);
    let id = new_task(&mut store, "Pair on it", &["An"]);
    let before = stamp(&db, "board_tasks", &id);
    // Mark it clean as if it had been pushed (the engine does this with stamping suppressed).
    let engine = Connection::open(&path).unwrap();
    register_test_functions(&engine, true);
    engine
        .execute("UPDATE board_tasks SET dirty = 0 WHERE id = ?1", [&id])
        .unwrap();
    assert_eq!(stamp(&db, "board_tasks", &id).dirty, 0);
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            assignees: Some(vec!["Bình".into(), "An".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    let after = stamp(&db, "board_tasks", &id);
    assert!(after.hlc > before.hlc);
    assert_eq!(after.dirty, 1);
}

#[test]
fn purges_are_recorded_and_cleared_by_a_new_insert() {
    let (_dir, path, mut store) = setup();
    let db = peek(&path);
    let id = new_task(&mut store, "Throw away", &["An"]);
    let ws = store.workspace_id().to_string();
    board::delete_task(&mut store, None, &id).unwrap();
    board::purge_task(&mut store, None, &id).unwrap();
    let (entity, workspace, hlc): (String, String, String) = db
        .query_row(
            "SELECT entity, workspace_id, hlc FROM sync_purged WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (entity.as_str(), workspace.as_str()),
        ("board_tasks", ws.as_str())
    );
    assert!(Hlc::is_valid(&hlc));
    let assignees: i64 = db
        .query_row(
            "SELECT count(*) FROM board_task_assignees WHERE task_id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(assignees, 0, "assignees go with the task");

    // A row coming back under the same id cancels the pending purge.
    let raw = Connection::open(&path).unwrap();
    register_test_functions(&raw, false);
    let col = board::list_columns(&store, None).unwrap()[0].id.clone();
    raw.execute(
        "INSERT INTO board_tasks (id, workspace_id, created_at, updated_at, column_id, title, sort_key)
         VALUES (?1, ?2, 1, 1, ?3, 'Back', 'V')",
        params![id, ws, col],
    )
    .unwrap();
    let left: i64 = db
        .query_row("SELECT count(*) FROM sync_purged", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn suppressed_writes_are_not_stamped() {
    let (_dir, path, mut store) = setup();
    let db = peek(&path);
    let id = new_task(&mut store, "Remote copy", &[]);
    let before = stamp(&db, "board_tasks", &id);
    {
        let _quiet = store.sync_suppression().suppress();
        board::update_task(
            &mut store,
            None,
            &id,
            TaskPatch {
                title: Some("Applied from the server".into()),
                ..Default::default()
            },
        )
        .unwrap();
        board::purge_task(&mut store, None, &id).ok(); // not in the trash: refused, nothing happens
    }
    assert_eq!(stamp(&db, "board_tasks", &id), before);
    // Back on: stamped again.
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            title: Some("Edited here".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(stamp(&db, "board_tasks", &id).hlc > before.hlc);
}

/// Registers the sync functions on a plain connection, the way another process would (with its own clock).
fn register_test_functions(conn: &Connection, suppressed: bool) {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_INNOCUOUS;
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| {
        // A process whose clock is far behind ours.
        Ok("000000000000001-00000".to_string())
    })
    .unwrap();
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, move |_| {
        Ok(i64::from(suppressed))
    })
    .unwrap();
    workdesk_core::sync::stamp::register_fields_function(conn).unwrap();
}

#[test]
fn a_rows_new_hlc_is_always_greater_than_its_old_one() {
    // Another process (another device's version applied by the engine, or an MCP server whose clock ran ahead)
    // left a row with an HLC far in the future. Our next edit must still win over it.
    let (_dir, path, mut store) = setup();
    let db = peek(&path);
    let id = new_task(&mut store, "Clock skew", &[]);
    let future = "900000000000000-00042";
    let other = Connection::open(&path).unwrap();
    register_test_functions(&other, true);
    other
        .execute(
            "UPDATE board_tasks SET hlc = ?2, dirty = 0 WHERE id = ?1",
            params![id, future],
        )
        .unwrap();
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            description: Some("edited after the skewed write".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let s = stamp(&db, "board_tasks", &id);
    assert!(s.hlc.as_str() > future, "{} > {future}", s.hlc);
    assert_eq!(s.dirty, 1);
}

#[test]
fn writes_from_a_second_connection_are_stamped_too() {
    // The MCP server opens the same file with its own Store.
    let (_dir, path, mut app) = setup();
    let mut mcp = Store::open(&path).unwrap();
    let db = peek(&path);
    let id = new_task(&mut mcp, "Created by Claude", &["An"]);
    let s = stamp(&db, "board_tasks", &id);
    assert!(Hlc::is_valid(&s.hlc));
    assert_eq!((s.dirty, s.device_id), (1, device_id(&db)));
    // The app sees it and edits it; the HLC moves on.
    board::update_task(
        &mut app,
        None,
        &id,
        TaskPatch {
            source: Some("Claude".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(stamp(&db, "board_tasks", &id).hlc > s.hlc);
}
