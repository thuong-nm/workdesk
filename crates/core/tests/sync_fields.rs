//! Field stamps (`docs/sync-protocol.md` → Local schema, Fields and conflicts): the update triggers of migration
//! `0005_projects.sql` give the new stamp only to the columns a statement really changed, so a later merge can tell
//! which fields this device changed. `field_hlcs` omits keys at the row's own stamp.

use std::collections::BTreeMap;

use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;
use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::sync::stamp::register_fields_function;
use workdesk_core::Store;

const TASK_KEYS: [&str; 12] = [
    "column_id",
    "title",
    "type_id",
    "source",
    "description",
    "sort_key",
    "created_at",
    "updated_at",
    "start_date",
    "due_date",
    "assignees",
    "deleted",
];

fn setup() -> (tempfile::TempDir, std::path::PathBuf, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    let store = Store::open(&path).unwrap();
    (dir, path, store)
}

/// `(row stamp, the stamp of every task key)` as the row stores them.
fn stamps(path: &std::path::Path, id: &str) -> (String, BTreeMap<String, String>) {
    let conn = Connection::open(path).unwrap();
    let (hlc, device, map): (String, String, String) = conn
        .query_row(
            "SELECT hlc, device_id, field_hlcs FROM board_tasks WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let row = format!("{hlc}/{device}");
    let stored: BTreeMap<String, String> = if map.is_empty() {
        BTreeMap::new()
    } else {
        serde_json::from_str(&map).unwrap()
    };
    assert!(
        stored.values().all(|s| *s != row),
        "keys at the row's stamp are omitted: {map}"
    );
    let all = TASK_KEYS
        .iter()
        .map(|k| {
            (
                k.to_string(),
                stored.get(*k).cloned().unwrap_or(row.clone()),
            )
        })
        .collect();
    (row, all)
}

/// The keys whose stamp is the row's own (changed by the last write).
fn changed(path: &std::path::Path, id: &str) -> Vec<String> {
    let (row, all) = stamps(path, id);
    all.into_iter()
        .filter(|(_, s)| *s == row)
        .map(|(k, _)| k)
        .collect()
}

fn new_task(store: &mut Store) -> String {
    board::create_task(
        store,
        None,
        NewTask {
            title: "Plan".into(),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn only_the_changed_fields_get_the_new_stamp() {
    let (_dir, path, mut store) = setup();
    let id = new_task(&mut store);
    // A new row: every field at the insert's stamp... and its assignees, inserted right after, at theirs.
    let (row0, first) = stamps(&path, &id);
    assert_eq!(changed(&path, &id), ["assignees"].map(String::from));

    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            title: Some("Plan the trip".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (row1, after) = stamps(&path, &id);
    assert!(row1 > row0);
    assert_eq!(
        changed(&path, &id),
        ["title", "updated_at"].map(String::from),
        "{after:?}"
    );
    for k in [
        "column_id",
        "description",
        "sort_key",
        "created_at",
        "deleted",
        "assignees",
    ] {
        assert_eq!(after[k], first[k], "{k} keeps its stamp");
    }

    board::move_task(&mut store, None, &id, Some("Done"), board::Position::Top).unwrap();
    // (The sort key is only stamped when it differs: the top of an empty column may get the same key.)
    let moved_keys = changed(&path, &id);
    assert!(
        moved_keys.starts_with(&["column_id".to_string()])
            && moved_keys.ends_with(&["updated_at".to_string()])
            && moved_keys.len() <= 3,
        "{moved_keys:?}"
    );
    let (_, moved) = stamps(&path, &id);
    assert_eq!(
        moved["title"], row1,
        "the title keeps the stamp of its change"
    );

    board::delete_task(&mut store, None, &id).unwrap();
    assert_eq!(
        changed(&path, &id),
        ["deleted", "updated_at"].map(String::from)
    );
}

#[test]
fn assignee_changes_stamp_the_assignees_key() {
    let (_dir, path, mut store) = setup();
    let id = new_task(&mut store);
    let (_, before) = stamps(&path, &id);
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
    // update_task also rewrites the row (updated_at); the assignee rows stamp `assignees`.
    let now = changed(&path, &id);
    assert!(now.contains(&"assignees".to_string()), "{now:?}");
    assert!(!now.contains(&"title".to_string()));
    let (_, after) = stamps(&path, &id);
    assert_eq!(after["title"], before["title"]);
    assert_eq!(after["column_id"], before["column_id"]);
}

#[test]
fn start_and_due_dates_are_stamped_on_their_own() {
    let (_dir, path, mut store) = setup();
    let id = new_task(&mut store);
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            due_date: Some("2026-03-14".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        changed(&path, &id),
        ["due_date", "updated_at"].map(String::from)
    );
    let (_, due_set) = stamps(&path, &id);
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            start_date: Some("2026-03-01".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        changed(&path, &id),
        ["start_date", "updated_at"].map(String::from)
    );
    let (_, start_set) = stamps(&path, &id);
    assert_eq!(start_set["due_date"], due_set["due_date"]);
    // Clearing is a change too.
    board::update_task(
        &mut store,
        None,
        &id,
        TaskPatch {
            due_date: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        changed(&path, &id),
        ["due_date", "updated_at"].map(String::from)
    );
}

#[test]
fn a_no_op_update_keeps_every_field_stamp() {
    let (_dir, path, mut store) = setup();
    let id = new_task(&mut store);
    let (row0, before) = stamps(&path, &id);
    // Another process (an MCP server) rewrites the row with the same values.
    let other = Connection::open(&path).unwrap();
    let flags = FunctionFlags::SQLITE_UTF8;
    other
        .create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(0))
        .unwrap();
    other
        .create_scalar_function("wd_sync_hlc", 1, flags, |_| {
            Ok("900000000000000-00000".to_string())
        })
        .unwrap();
    register_fields_function(&other).unwrap();
    other
        .execute("UPDATE board_tasks SET title = title WHERE id = ?1", [&id])
        .unwrap();
    let (row1, after) = stamps(&path, &id);
    assert!(row1 > row0, "the row is stamped (and pushed)");
    assert_eq!(after, before, "but no field claims a change");
    assert!(changed(&path, &id).is_empty());
}
