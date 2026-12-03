//! A task's updates (`board_task_updates`, protocol 3): records of their own, stamped by the triggers of migration
//! `0005_projects.sql`, deleted with their task, carried by a move to another project and by the copy of the local
//! profile.

mod support;

use std::collections::BTreeMap;

use serde_json::json;
use support::{assert_same_data, device, local_db, Device, FakeServer};
use workdesk_core::board::{self, NewTask, NewTaskUpdate, TaskUpdatePatch};
use workdesk_core::sync::{self, set_pending_import, Hlc, SyncRecord};
use workdesk_core::Store;

const UPDATE_KEYS: [&str; 7] = [
    "task_id",
    "at",
    "text",
    "author",
    "created_at",
    "updated_at",
    "deleted",
];

fn now_hlc() -> String {
    Hlc::new(workdesk_core::now_ms() as u64, 0).to_string()
}

fn task(store: &mut Store, title: &str) -> String {
    board::create_task(
        store,
        None,
        NewTask {
            title: title.into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

fn update(text: &str, at: i64) -> NewTaskUpdate {
    NewTaskUpdate {
        at: Some(at),
        text: text.into(),
        author: "Ada".into(),
    }
}

fn texts(store: &Store, task: &str) -> Vec<String> {
    board::list_task_updates(store, None, task)
        .unwrap()
        .into_iter()
        .map(|u| u.text)
        .collect()
}

/// The keys of an update whose stamp is the row's own (changed by the last write).
fn changed(conn: &rusqlite::Connection, id: &str) -> Vec<&'static str> {
    let (hlc, device, map): (String, String, String) = conn
        .query_row(
            "SELECT hlc, device_id, field_hlcs FROM board_task_updates WHERE id = ?1",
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
    UPDATE_KEYS
        .into_iter()
        .filter(|k| stored.get(*k).is_none_or(|s| *s == row))
        .collect()
}

fn purges(d: &Device, entity: &str) -> i64 {
    d.peek()
        .query_row(
            "SELECT count(*) FROM sync_purged WHERE entity = ?1",
            [entity],
            |r| r.get(0),
        )
        .unwrap()
}

#[tokio::test]
async fn updates_are_stamped_field_by_field_and_merge_per_field() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    let t = task(&mut a.app, "Launch");
    let kickoff = board::add_task_update(&mut a.app, None, &t, update("Kick-off", 1_000)).unwrap();
    assert_eq!(
        changed(&a.peek(), &kickoff.id),
        UPDATE_KEYS,
        "a new row: every key at its stamp"
    );
    a.sync().await;
    b.sync().await;
    assert_eq!(texts(&b.app, &t), ["Kick-off"]);
    assert_eq!(changed(&b.peek(), &kickoff.id), UPDATE_KEYS);

    // A changes the text, B the time of the same update; both also add one. Everything is kept.
    board::update_task_update(
        &mut a.app,
        None,
        &kickoff.id,
        TaskUpdatePatch {
            text: Some("Kick-off, with the client".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(changed(&a.peek(), &kickoff.id), ["text", "updated_at"]);
    board::update_task_update(
        &mut b.app,
        None,
        &kickoff.id,
        TaskUpdatePatch {
            at: Some(500),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(changed(&b.peek(), &kickoff.id), ["at", "updated_at"]);
    board::add_task_update(&mut a.app, None, &t, update("From A", 2_000)).unwrap();
    board::add_task_update(&mut b.app, None, &t, update("From B", 3_000)).unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        assert_eq!(
            texts(&d.app, &t),
            ["From B", "From A", "Kick-off, with the client"]
        );
        let all = board::list_task_updates(&d.app, None, &t).unwrap();
        assert_eq!(all[2].at, 500);
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }
    assert_same_data(&a, &b);

    // A soft delete stamps `deleted` only, and travels like any field.
    board::delete_task_update(&mut a.app, None, &kickoff.id).unwrap();
    assert_eq!(changed(&a.peek(), &kickoff.id), ["updated_at", "deleted"]);
    a.sync().await;
    b.sync().await;
    assert_eq!(texts(&b.app, &t), ["From B", "From A"]);
    assert!(
        server
            .record("board_task_updates", &kickoff.id)
            .unwrap()
            .deleted
    );
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn purging_a_task_purges_its_updates_everywhere() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let b = device(&server);
    a.sync().await;
    let t = task(&mut a.app, "Old");
    let u1 = board::add_task_update(&mut a.app, None, &t, update("One", 1)).unwrap();
    let u2 = board::add_task_update(&mut a.app, None, &t, update("Two", 2)).unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(texts(&b.app, &t).len(), 2);

    board::delete_task(&mut a.app, None, &t).unwrap();
    board::purge_task(&mut a.app, None, &t).unwrap();
    // The task's deletion removed its updates (ON DELETE CASCADE), and their delete trigger recorded their purges.
    assert_eq!(a.count("SELECT count(*) FROM board_task_updates"), 0);
    assert_eq!(purges(&a, "board_task_updates"), 2);
    assert_eq!(purges(&a, "board_tasks"), 1);
    let rep = a.sync().await;
    assert_eq!(rep.pushed, 3, "{rep:?}");
    assert!(server.record("board_tasks", &t).unwrap().is_purge());
    for u in [&u1, &u2] {
        assert!(server
            .record("board_task_updates", &u.id)
            .unwrap()
            .is_purge());
    }
    let rep = b.sync().await;
    assert_eq!(rep.pushed, 0, "{rep:?}");
    assert_eq!(b.count("SELECT count(*) FROM board_task_updates"), 0);
    assert_eq!(b.count("SELECT count(*) FROM sync_purged"), 0);
    assert_same_data(&a, &b);

    // Emptying the trash does the same.
    let t = task(&mut a.app, "Older");
    board::add_task_update(&mut a.app, None, &t, update("Three", 3)).unwrap();
    board::delete_task(&mut a.app, None, &t).unwrap();
    assert_eq!(board::empty_trash(&mut a.app, None).unwrap(), 1);
    assert_eq!(purges(&a, "board_task_updates"), 1);
}

#[tokio::test]
async fn a_task_purge_from_elsewhere_removes_its_updates_without_pushing_anything() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let t = task(&mut a.app, "Old");
    board::add_task_update(&mut a.app, None, &t, update("One", 1)).unwrap();
    board::add_task_update(&mut a.app, None, &t, update("Two", 2)).unwrap();
    a.sync().await;
    let pushed = server.state().pushed.len();

    // Only the task's purge reaches A (as a client that knows no updates would leave it).
    server.inject(SyncRecord {
        entity: "board_tasks".into(),
        id: t.clone(),
        workspace_id: server.workspace_id.clone(),
        data: None,
        fields: None,
        version: 9,
        hlc: now_hlc(),
        deleted: true,
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    let rep = a.sync().await;
    assert_eq!(rep.purged, 1, "{rep:?}");
    assert!(board::get_task(&a.app, None, &t).is_err());
    assert_eq!(a.count("SELECT count(*) FROM board_task_updates"), 0);
    assert_eq!(a.count("SELECT count(*) FROM sync_purged"), 0);
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
    a.sync().await;
    assert_eq!(server.state().pushed.len(), pushed, "nothing pushed");
}

fn update_record(server: &FakeServer, id: &str, task_id: &str, text: &str) -> SyncRecord {
    SyncRecord {
        entity: "board_task_updates".into(),
        id: id.into(),
        workspace_id: server.workspace_id.clone(),
        data: Some(json!({
            "task_id": task_id, "at": 7, "text": text, "author": "Bo", "created_at": 1, "updated_at": 1
        })),
        fields: None,
        version: 1,
        hlc: now_hlc(),
        deleted: false,
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    }
}

#[tokio::test]
async fn an_update_waits_for_its_task_and_is_dropped_when_the_task_is_gone() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    let column = server.live("board_columns")[0].id.clone();
    let task_id = uuid::Uuid::now_v7().to_string();
    let update_id = uuid::Uuid::now_v7().to_string();
    server.inject(update_record(&server, &update_id, &task_id, "Early"));
    for _ in 0..2 {
        let rep = a.sync().await;
        assert_eq!(rep.parked, 1, "{rep:?}");
        assert_eq!(a.inbox(), 1);
    }
    let task_record = |data: Option<serde_json::Value>| SyncRecord {
        entity: "board_tasks".into(),
        id: task_id.clone(),
        workspace_id: server.workspace_id.clone(),
        data,
        fields: None,
        version: 1,
        hlc: now_hlc(),
        deleted: false,
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    };
    server.inject(task_record(Some(json!({
        "column_id": column, "title": "Late", "type_id": null, "source": "", "description": "",
        "sort_key": "V", "assignees": [], "created_at": 1, "updated_at": 1
    }))));
    let rep = a.sync().await;
    assert_eq!((rep.parked, a.inbox()), (0, 0), "{rep:?}");
    assert_eq!(texts(&a.app, &task_id), ["Early"]);

    // The task is purged and, in the same pull, an update of it arrives (added elsewhere before that device saw the
    // purge): it can never apply, so it does not wait.
    server.inject(task_record(None));
    let late = uuid::Uuid::now_v7().to_string();
    server.inject(update_record(&server, &late, &task_id, "Too late"));
    let rep = a.sync().await;
    assert_eq!((rep.parked, a.inbox()), (0, 0), "{rep:?}");
    assert_eq!(a.count("SELECT count(*) FROM board_task_updates"), 0);

    // An update naming a task of another workspace is never applied.
    let t = {
        let mut app = Store::open_account(&a.path, &server.workspace_id).unwrap();
        task(&mut app, "Here")
    };
    let mut forged = update_record(&server, &uuid::Uuid::now_v7().to_string(), &t, "Forged");
    forged.workspace_id = "0190a5d0-0000-7000-8000-00000000ffff".into();
    server.inject(forged);
    a.sync().await;
    assert!(texts(&a.app, &t).is_empty());
}

#[tokio::test]
async fn the_copy_of_the_local_profile_carries_dates_and_updates() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut local = Store::open(&local_db(a.dir.path())).unwrap();
    let t = board::create_task(
        &mut local,
        None,
        NewTask {
            title: "Dated".into(),
            start_date: Some("2026-03-01".into()),
            due_date: Some("2026-03-14".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let kept = board::add_task_update(&mut local, None, &t.id, update("Kept", 2)).unwrap();
    let undone = board::add_task_update(&mut local, None, &t.id, update("Undone", 1)).unwrap();
    board::delete_task_update(&mut local, None, &undone.id).unwrap();
    let trashed = task(&mut local, "Trashed");
    let gone = board::add_task_update(
        &mut local,
        None,
        &trashed,
        update("Of a task in the trash", 3),
    )
    .unwrap();
    board::delete_task(&mut local, None, &trashed).unwrap();

    set_pending_import(&mut a.app, true).unwrap();
    let rep = a.sync().await;
    let imported = rep.imported.expect("the import ran");
    assert_eq!(
        (
            imported.updates_copied,
            imported.updates_skipped,
            imported.updates_purged
        ),
        (3, 0, 0),
        "{imported:?}"
    );
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0, "pushed");
    let copy = board::get_task(&a.app, None, &t.id).unwrap();
    assert_eq!(
        (copy.start_date.as_deref(), copy.due_date.as_deref()),
        (Some("2026-03-01"), Some("2026-03-14"))
    );
    // Same ids and fields; the deleted one stays deleted.
    assert_eq!(
        board::list_task_updates(&a.app, None, &t.id).unwrap(),
        std::slice::from_ref(&kept)
    );
    assert!(
        server
            .record("board_task_updates", &undone.id)
            .unwrap()
            .deleted
    );
    assert_eq!(server.live("board_task_updates").len(), 2);

    // Again: nothing new.
    let again = sync::copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!((again.updates_copied, again.updates_skipped), (0, 3));

    // The account deletes the trashed task for good: its update is not copied back.
    board::purge_task(&mut a.app, None, &trashed).unwrap();
    let again = sync::copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!(
        (
            again.updates_copied,
            again.updates_skipped,
            again.updates_purged
        ),
        (0, 2, 1),
        "{again:?}"
    );
    a.sync().await;
    assert!(server
        .record("board_task_updates", &gone.id)
        .unwrap()
        .is_purge());

    // C copies the same local data at its first sign-in: the purges pulled in that cycle keep them out.
    let c = device(&server);
    rusqlite::Connection::open(local_db(a.dir.path()))
        .unwrap()
        .execute("VACUUM INTO ?1", [local_db(c.dir.path()).to_str().unwrap()])
        .unwrap();
    let mut c = c;
    set_pending_import(&mut c.app, true).unwrap();
    let rep = c.sync().await;
    let imported = rep.imported.expect("the import ran");
    assert_eq!(
        (
            imported.updates_copied,
            imported.updates_skipped,
            imported.updates_purged
        ),
        (0, 2, 1),
        "{imported:?}"
    );
    assert_eq!(rep.pushed, 0, "{rep:?}");
    a.sync().await;
    assert_same_data(&a, &c);
}
