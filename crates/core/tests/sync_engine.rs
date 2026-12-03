//! The sync engine against an in-memory server (`docs/sync-protocol.md` → Sync cycle): convergence, last writer
//! wins, staged pulls in dependency order, parked records, repair, seeding and crash safety.

mod support;

use serde_json::json;
use support::{assert_same_data, device, device_with, FakeServer};
use workdesk_core::board::{self, NewTask, Position, TaskFilter, TaskPatch};
use workdesk_core::sync::{self, seed_id, Hlc, SyncRecord};
use workdesk_core::{Error, Store};

fn task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..Default::default()
    }
}

fn names(list: impl IntoIterator<Item = String>) -> Vec<String> {
    list.into_iter().collect()
}

fn column_names(store: &Store) -> Vec<String> {
    names(
        board::list_columns(store, None)
            .unwrap()
            .into_iter()
            .map(|c| c.name),
    )
}

fn assignee_names(store: &Store, id: &str) -> Vec<String> {
    names(
        board::get_task(store, None, id)
            .unwrap()
            .assignees
            .into_iter()
            .map(|p| p.name),
    )
}

fn now_hlc() -> String {
    Hlc::new(workdesk_core::now_ms() as u64, 0).to_string()
}

#[tokio::test]
async fn changes_on_one_device_reach_the_other_and_back() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    assert!(a.sync().await.seeded);
    assert!(!b.sync().await.seeded);
    assert_same_data(&a, &b);

    // Create on A.
    let t = board::create_task(
        &mut a.app,
        None,
        NewTask {
            title: "Write the sync engine".into(),
            task_type: Some("Feature".into()),
            source: "Slack".into(),
            description: "## Steps\n- push\n- pull".into(),
            assignees: vec!["An".into(), "Bình".into()],
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(board::get_task(&b.app, None, &t.id).unwrap(), t);

    // Edit and move on A.
    board::update_task(
        &mut a.app,
        None,
        &t.id,
        TaskPatch {
            title: Some("Write the sync engine (v2)".into()),
            task_type: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    let moved = board::move_task(&mut a.app, None, &t.id, Some("Done"), Position::Top).unwrap();
    a.sync().await;
    b.sync().await;
    let on_b = board::get_task(&b.app, None, &t.id).unwrap();
    assert_eq!(on_b, moved);
    assert_eq!(on_b.column_name, "Done");
    assert_eq!(on_b.type_id, None);
    // The column change on its timeline (D94) came along.
    let history = board::list_task_updates(&b.app, None, &t.id).unwrap();
    assert_eq!(
        history
            .iter()
            .map(|u| (u.kind.as_str(), u.to_column.as_str()))
            .collect::<Vec<_>>(),
        [("move", "Done")]
    );

    // Delete (trash) on B reaches A …
    board::delete_task(&mut b.app, None, &t.id).unwrap();
    b.sync().await;
    a.sync().await;
    assert!(board::get_task(&a.app, None, &t.id).unwrap().deleted);
    assert_eq!(board::list_trash(&a.app, None).unwrap().len(), 1);

    // … restore on A reaches B …
    board::restore_task(&mut a.app, None, &t.id).unwrap();
    a.sync().await;
    b.sync().await;
    assert!(!board::get_task(&b.app, None, &t.id).unwrap().deleted);

    // … and a purge on B reaches A.
    board::delete_task(&mut b.app, None, &t.id).unwrap();
    board::purge_task(&mut b.app, None, &t.id).unwrap();
    // The task's purge and its column change's (each update is a record of its own).
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 2);
    b.sync().await;
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
    assert_eq!(server.record("board_tasks", &t.id).unwrap().data, None);
    let rep = a.sync().await;
    // A removes the column change with its task (docs/sync-protocol.md → Entities).
    assert_eq!(rep.purged, 1);
    assert!(board::list_task_updates(&a.app, None, &t.id).is_err());
    assert!(matches!(
        board::get_task(&a.app, None, &t.id),
        Err(Error::NotFound { .. })
    ));

    // The reverse direction: a column, a type and a task in it, created on B.
    board::create_column(&mut b.app, None, "Review", Some("orange"), None).unwrap();
    board::create_type(&mut b.app, None, "Chore", Some("pink")).unwrap();
    let t2 = board::create_task(
        &mut b.app,
        None,
        NewTask {
            title: "Review the PR".into(),
            column: Some("Review".into()),
            task_type: Some("Chore".into()),
            assignees: vec!["Chi".into()],
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    assert_eq!(board::get_task(&a.app, None, &t2.id).unwrap(), t2);
    assert_eq!(
        column_names(&a.app).last().map(String::as_str),
        Some("Review")
    );
    assert_same_data(&a, &b);
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
}

#[tokio::test]
async fn two_new_devices_create_the_default_board_once() {
    let server = FakeServer::new();
    let a = device(&server);
    let b = device(&server);
    let rep = a.sync().await;
    assert!(rep.seeded);
    assert_eq!(
        sync::pending_changes(&a.app).unwrap(),
        0,
        "the seed is pushed in the same cycle"
    );
    assert!(!b.sync().await.seeded);
    for d in [&a, &b] {
        let cols = board::list_columns(&d.app, None).unwrap();
        assert_eq!(cols.len(), 5);
        for c in &cols {
            assert_eq!(
                c.id,
                seed_id(&server.workspace_id, "board_columns", &c.name)
            );
        }
        let types = board::list_types(&d.app, None).unwrap();
        assert_eq!(types.len(), 4);
        for t in &types {
            assert_eq!(
                t.id,
                seed_id(&server.workspace_id, "board_task_types", &t.name)
            );
        }
    }
    assert_eq!(server.live("board_columns").len(), 5);
    assert_eq!(server.live("board_task_types").len(), 4);
    let ws = server.record("workspaces", &server.workspace_id).unwrap();
    assert_eq!(ws.data.unwrap()["name"], json!("Personal"));
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn two_new_devices_that_both_pulled_first_still_get_five_columns() {
    let server = FakeServer::new();
    let a = device(&server);
    let b = device(&server);
    // Both first pulls find an empty account before either device could push its seed.
    server.state().push_offline = true;
    for d in [&a, &b] {
        let err = d.engine.sync_once().await.unwrap_err();
        assert_eq!(err.code(), "offline");
        assert_eq!(d.state("first_pull_done").as_deref(), Some("1"));
        assert_eq!(board::list_columns(&d.app, None).unwrap().len(), 5);
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 10);
    }
    server.state().push_offline = false;
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        assert_eq!(board::list_columns(&d.app, None).unwrap().len(), 5);
        assert_eq!(board::list_types(&d.app, None).unwrap().len(), 4);
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }
    assert_eq!(server.live("board_columns").len(), 5);
    assert_eq!(server.live("board_task_types").len(), 4);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn a_default_seeded_later_never_beats_an_edit_made_earlier() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let b = device(&server);
    // A finds the account empty and seeds it, but can't push.
    server.state().push_offline = true;
    assert_eq!(a.engine.sync_once().await.unwrap_err().code(), "offline");
    // The seeded rows carry the lowest HLC, this device's id, version 1, and wait to be pushed.
    let me = a.state("device_id").unwrap();
    let zero = Hlc::ZERO.to_string();
    for table in ["workspaces", "board_columns", "board_task_types"] {
        let stamps: Vec<(String, i64, i64, String)> = {
            let db = a.peek();
            let mut stmt = db
                .prepare(&format!(
                    "SELECT hlc, dirty, version, device_id FROM {table}"
                ))
                .unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .unwrap();
            rows.collect::<Result<_, _>>().unwrap()
        };
        assert!(!stamps.is_empty(), "{table}");
        for s in stamps {
            assert_eq!(s, (zero.clone(), 1, 1, me.clone()), "{table}");
        }
    }
    // Still offline, A renames a default column.
    board::rename_column(&mut a.app, None, "Pending", "Inbox").unwrap();

    // Later, B signs in to the still empty account and seeds it too; its defaults reach the server first.
    server.state().push_offline = false;
    assert!(b.sync().await.seeded);
    a.sync().await;
    b.sync().await;
    a.sync().await;

    let pending_id = seed_id(&server.workspace_id, "board_columns", "Pending");
    for d in [&a, &b] {
        let cols = board::list_columns(&d.app, None).unwrap();
        assert_eq!(column_names(&d.app)[0], "Inbox", "the rename wins");
        assert_eq!(cols[0].id, pending_id);
        assert_eq!(cols.len(), 5);
        assert_eq!(board::list_types(&d.app, None).unwrap().len(), 4);
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }
    assert_eq!(
        server
            .record("board_columns", &pending_id)
            .unwrap()
            .data
            .unwrap()["name"],
        json!("Inbox")
    );
    assert_eq!(server.live("board_columns").len(), 5);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn the_same_task_edited_offline_on_both_devices_converges_in_either_order() {
    for a_first in [true, false] {
        let server = FakeServer::new();
        let mut a = device(&server);
        let mut b = device(&server);
        a.sync().await;
        b.sync().await;
        let t = board::create_task(&mut a.app, None, task("Shared")).unwrap();
        a.sync().await;
        b.sync().await;

        // Both edit while offline; B's edit is the later one.
        board::update_task(
            &mut a.app,
            None,
            &t.id,
            TaskPatch {
                title: Some("From A".into()),
                description: Some("A's notes".into()),
                assignees: Some(vec!["An".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        board::move_task(&mut a.app, None, &t.id, Some("Done"), Position::Top).unwrap();
        board::update_task(
            &mut b.app,
            None,
            &t.id,
            TaskPatch {
                title: Some("From B".into()),
                assignees: Some(vec!["Bình".into()]),
                ..Default::default()
            },
        )
        .unwrap();

        let (first, second) = if a_first { (&a, &b) } else { (&b, &a) };
        first.sync().await;
        let rep = second.sync().await;
        // Each pushed a newer value of some fields than the other: the second push is merged, never refused.
        assert_eq!((rep.merged, rep.rejected), (1, 0), "{rep:?}");
        first.sync().await;
        second.sync().await;

        assert_same_data(&a, &b);
        for d in [&a, &b] {
            let got = board::get_task(&d.app, None, &t.id).unwrap();
            // Last writer wins per field: B's later title and assignees, A's move and description (B didn't touch
            // them).
            assert_eq!(got.title, "From B", "a_first = {a_first}");
            assert_eq!(got.column_name, "Done");
            assert_eq!(got.description, "A's notes");
            assert_eq!(assignee_names(&d.app, &t.id), ["Bình"]);
            assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
        }
    }
}

#[tokio::test]
async fn reordered_assignees_keep_their_order_on_the_other_device() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let b = device(&server);
    a.sync().await;
    let t = board::create_task(
        &mut a.app,
        None,
        NewTask {
            title: "Pair".into(),
            assignees: vec!["An".into(), "Bình".into(), "Chi".into()],
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(assignee_names(&b.app, &t.id), ["An", "Bình", "Chi"]);
    board::update_task(
        &mut a.app,
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec!["Chi".into(), "An".into(), "Bình".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(assignee_names(&b.app, &t.id), ["Chi", "An", "Bình"]);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn records_that_reference_later_pages_are_applied_in_dependency_order() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let col = board::create_column(&mut a.app, None, "Review", None, None).unwrap();
    board::create_type(&mut a.app, None, "Chore", None).unwrap();
    let t = board::create_task(
        &mut a.app,
        None,
        NewTask {
            title: "In review".into(),
            column: Some("Review".into()),
            task_type: Some("Chore".into()),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap();
    // Renamed later: on the server the column now comes after the task.
    board::rename_column(&mut a.app, None, "Review", "Under review").unwrap();
    board::update_type(&mut a.app, None, "Chore", Some("Chores"), None).unwrap();
    a.sync().await;
    let seq = |e: &str, id: &str| server.record(e, id).unwrap().server_seq.unwrap();
    assert!(seq("board_columns", &col.id) > seq("board_tasks", &t.id));

    // A new device pulls one record per page.
    let c = device_with(&server, 1);
    let rep = c.sync().await;
    assert!(rep.pull_pages >= 12, "{rep:?}");
    assert_eq!(rep.parked, 0);
    assert_eq!(c.inbox(), 0);
    let got = board::get_task(&c.app, None, &t.id).unwrap();
    assert_eq!(got.column_name, "Under review");
    assert_eq!(got.type_name.as_deref(), Some("Chores"));
    assert_eq!(assignee_names(&c.app, &t.id), ["An"]);
    assert_same_data(&a, &c);
}

#[tokio::test]
async fn a_task_whose_column_never_arrived_waits_in_the_inbox() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    let column_id = uuid::Uuid::now_v7().to_string();
    let task_id = uuid::Uuid::now_v7().to_string();
    let ws = server.workspace_id.clone();
    server.inject(SyncRecord {
        entity: "board_tasks".into(),
        id: task_id.clone(),
        workspace_id: ws.clone(),
        data: Some(json!({
            "column_id": column_id, "title": "Orphan", "type_id": null, "source": "", "description": "",
            "sort_key": "V", "assignees": [], "created_at": 1, "updated_at": 1, "from_a_newer_client": true
        })),
        fields: None,
        version: 1,
        hlc: now_hlc(),
        deleted: false,
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    for _ in 0..2 {
        let rep = a.sync().await;
        assert_eq!(rep.parked, 1);
        assert_eq!(a.inbox(), 1);
        assert!(board::get_task(&a.app, None, &task_id).is_err());
    }
    // The column shows up (with a field this client does not know, and without `color`).
    server.inject(SyncRecord {
        entity: "board_columns".into(),
        id: column_id.clone(),
        workspace_id: ws,
        data: Some(json!({"name": "Late", "sort_key": "x", "created_at": 1, "updated_at": 1, "icon": "🦀"})),
        fields: None,
        version: 1,
        hlc: now_hlc(),
        deleted: false,
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    let rep = a.sync().await;
    assert_eq!(rep.parked, 0);
    assert_eq!(a.inbox(), 0);
    let got = board::get_task(&a.app, None, &task_id).unwrap();
    assert_eq!(got.column_name, "Late");
    assert_eq!(
        board::resolve_column(&a.app, None, "Late").unwrap().color,
        "pencil"
    );
}

#[tokio::test]
async fn a_task_added_to_a_column_deleted_elsewhere_moves_to_the_default_column() {
    for a_syncs_delete_first in [true, false] {
        let server = FakeServer::new();
        let mut a = device(&server);
        let mut b = device(&server);
        a.sync().await;
        board::create_task(&mut a.app, None, task("Already in Pending")).unwrap();
        board::create_column(&mut a.app, None, "Review", None, None).unwrap();
        a.sync().await;
        b.sync().await;

        board::delete_column(&mut a.app, None, "Review", None).unwrap();
        let t = board::create_task(
            &mut b.app,
            None,
            NewTask {
                title: "Added offline".into(),
                column: Some("Review".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let repaired = if a_syncs_delete_first {
            a.sync().await;
            b.sync().await.repaired
        } else {
            b.sync().await;
            a.sync().await.repaired
        };
        assert_eq!(repaired, 1);
        a.sync().await;
        b.sync().await;
        a.sync().await;
        for d in [&a, &b] {
            let got = board::get_task(&d.app, None, &t.id).unwrap();
            assert_eq!(got.column_name, "Pending");
            let pending: Vec<String> = board::list_tasks(
                &d.app,
                None,
                &TaskFilter {
                    column: Some("Pending".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect();
            assert_eq!(pending, ["Already in Pending", "Added offline"]);
            assert!(!column_names(&d.app).contains(&"Review".to_string()));
        }
        assert_same_data(&a, &b);
    }
}

/// Regression (found by crates/e2e): each device keeps a column locally, but between them they delete every one.
/// The merge must not leave the board without a column, which hid every live task.
#[tokio::test]
async fn columns_deleted_on_two_devices_never_leave_the_board_without_a_column() {
    for a_syncs_first in [true, false] {
        let server = FakeServer::new();
        let mut a = device(&server);
        let mut b = device(&server);
        a.sync().await;
        let first = board::create_task(&mut a.app, None, task("In Pending")).unwrap();
        a.sync().await;
        b.sync().await;

        for column in ["Pending", "Inprocess", "Waiting confirm", "Done"] {
            board::delete_column(&mut a.app, None, column, Some("Blocking")).unwrap();
        }
        board::delete_column(&mut b.app, None, "Blocking", None).unwrap();
        let second = board::create_task(&mut b.app, None, task("Made on B meanwhile")).unwrap();
        let (x, y) = if a_syncs_first { (&a, &b) } else { (&b, &a) };
        x.sync().await;
        y.sync().await;
        x.sync().await;
        y.sync().await;
        assert_same_data(&a, &b);
        for d in [&a, &b] {
            // "Blocking" was deleted last (B's change is newer than A's), so it comes back.
            assert_eq!(column_names(&d.app), ["Blocking"]);
            let mut titles: Vec<String> = board::list_tasks(&d.app, None, &TaskFilter::default())
                .unwrap()
                .into_iter()
                .map(|t| t.title)
                .collect();
            titles.sort();
            assert_eq!(titles, ["In Pending", "Made on B meanwhile"]);
            assert_eq!(
                board::get_task(&d.app, None, &first.id)
                    .unwrap()
                    .column_name,
                "Blocking"
            );
            assert_eq!(
                board::get_task(&d.app, None, &second.id)
                    .unwrap()
                    .column_name,
                "Blocking"
            );
        }
        assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
        assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
    }
}

#[tokio::test]
async fn a_purge_and_a_newer_restore_on_another_device_keep_the_task() {
    for a_first in [true, false] {
        let server = FakeServer::new();
        let mut a = device(&server);
        let mut b = device(&server);
        a.sync().await;
        let t = board::create_task(&mut a.app, None, task("Maybe")).unwrap();
        board::delete_task(&mut a.app, None, &t.id).unwrap();
        a.sync().await;
        b.sync().await;

        board::purge_task(&mut a.app, None, &t.id).unwrap();
        board::restore_task(&mut b.app, None, &t.id).unwrap(); // later than the purge: wins
        let (first, second) = if a_first { (&a, &b) } else { (&b, &a) };
        first.sync().await;
        second.sync().await;
        first.sync().await;
        for d in [&a, &b] {
            assert!(!board::get_task(&d.app, None, &t.id).unwrap().deleted);
            assert_eq!(d.count("SELECT count(*) FROM sync_purged"), 0);
        }
        assert_same_data(&a, &b);
    }
    // The other way round: the purge is the later change, so the task is gone everywhere.
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    let t = board::create_task(&mut a.app, None, task("Gone")).unwrap();
    board::delete_task(&mut a.app, None, &t.id).unwrap();
    a.sync().await;
    b.sync().await;
    board::update_task(
        &mut b.app,
        None,
        &t.id,
        TaskPatch {
            description: Some("edited in the trash".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::purge_task(&mut a.app, None, &t.id).unwrap();
    b.sync().await;
    a.sync().await;
    b.sync().await;
    for d in [&a, &b] {
        assert!(board::get_task(&d.app, None, &t.id).is_err());
        assert_eq!(d.count("SELECT count(*) FROM sync_purged"), 0);
    }
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn writes_from_another_connection_are_pushed() {
    // The MCP server opens the active account database with its own Store.
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    let mut mcp = Store::open(&a.path).unwrap();
    assert_eq!(mcp.workspace_id(), server.workspace_id);
    assert_eq!(
        board::list_columns(&mcp, None).unwrap().len(),
        5,
        "not seeded again"
    );
    let t = board::create_task(&mut mcp, None, task("Created by Claude")).unwrap();
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 1);
    assert_eq!(
        server.record("board_tasks", &t.id).unwrap().data.unwrap()["title"],
        json!("Created by Claude")
    );
}

#[tokio::test]
async fn an_interrupted_pull_resumes_from_its_cursor() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    for i in 0..6 {
        board::create_task(&mut a.app, None, task(&format!("Task {i}"))).unwrap();
    }
    a.sync().await;
    let total = server.state().records.len();
    assert_eq!(total, 16);

    let b = device_with(&server, 3);
    // Two pages arrive, then the connection drops.
    server.state().fail_pulls_after = Some(2);
    let err = b.engine.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "offline");
    let mut seqs: Vec<i64> = server
        .state()
        .records
        .values()
        .map(|r| r.server_seq.unwrap())
        .collect();
    seqs.sort_unstable();
    let cursor = seqs[5];
    assert_eq!(
        b.state("last_pulled_seq").as_deref(),
        Some(cursor.to_string().as_str())
    );
    assert_eq!(b.inbox(), 6, "both pages are staged");
    assert_eq!(
        b.count("SELECT count(*) FROM board_columns"),
        0,
        "nothing applied yet"
    );
    assert_eq!(b.state("first_pull_done"), None);

    server.state().fail_pulls_after = None;
    let calls = server.state().pull_log.len();
    let rep = b.sync().await;
    assert_eq!(
        server.state().pull_log[calls],
        cursor,
        "resumes from the cursor"
    );
    assert_eq!(rep.pulled, total - 6);
    assert!(!rep.seeded, "records were found: not a new account");
    assert_eq!(b.inbox(), 0);
    assert_eq!(b.count("SELECT count(*) FROM board_tasks"), 6);
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn a_lost_push_answer_is_retried_without_duplicates() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let t = board::create_task(&mut a.app, None, task("Pushed twice")).unwrap();
    server.state().lose_push_responses = 1;
    let err = a.engine.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "offline");
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 1);
    let seq = server.seq();
    assert!(server.record("board_tasks", &t.id).is_some());

    let rep = a.sync().await;
    assert_eq!(rep.accepted, 1, "the retry is an idempotent equal pair");
    assert_eq!(server.seq(), seq, "no new server_seq");
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
}

#[tokio::test]
async fn an_idle_cycle_writes_nothing() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    a.sync().await;
    let before = a.app.data_version().unwrap();
    let rep = a.sync().await;
    assert!(!rep.changed_anything(), "{rep:?}");
    assert_eq!(
        a.app.data_version().unwrap(),
        before,
        "the app would reload its UI for nothing"
    );
    assert!(a.engine.last_sync_at().unwrap().is_some());
}

#[tokio::test]
async fn rows_without_a_valid_hlc_are_stamped_before_the_push() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let t = board::create_task(&mut a.app, None, task("Old row")).unwrap();
    // As a row written before the sync migration looks: never stamped. (A connection whose
    // `wd_sync_suppressed()` says 1 writes without the triggers.)
    let raw = rusqlite::Connection::open(&a.path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    raw.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    raw.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    sync::stamp::register_fields_function(&raw).unwrap();
    raw.execute(
        "UPDATE board_tasks SET hlc = '', device_id = '' WHERE id = ?1",
        [&t.id],
    )
    .unwrap();
    drop(raw);
    let rep = a.sync().await;
    assert_eq!(rep.accepted, 1);
    let rec = server.record("board_tasks", &t.id).unwrap();
    assert!(Hlc::is_valid(&rec.hlc));
    assert_eq!(
        rec.device_id,
        a.state("device_id").unwrap(),
        "stamped as this device's version"
    );
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
}
