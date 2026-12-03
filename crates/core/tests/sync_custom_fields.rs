//! Custom fields (`board_fields`) and their values (`board_field_values`, deterministic ids), protocol 3: synced
//! between devices, merged record by record, deleted with their task or field.

mod support;

use std::collections::BTreeMap;

use serde_json::json;
use support::{assert_same_data, device, Device, FakeServer};
use workdesk_core::board::{
    self, field_value_id, FieldKind, FieldOptionInput, FieldPatch, NewTask,
};
use workdesk_core::sync::{self, Hlc, SyncRecord};
use workdesk_core::Store;

fn now_hlc() -> String {
    Hlc::new(workdesk_core::now_ms() as u64, 0).to_string()
}

fn opt(name: &str) -> FieldOptionInput {
    FieldOptionInput {
        name: name.into(),
        ..Default::default()
    }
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

fn values(d: &Device, task: &str) -> BTreeMap<String, serde_json::Value> {
    board::get_task(&d.app, None, task).unwrap().values
}

/// The keys of a row whose stamp is the row's own (changed by the last write), among `keys`.
fn changed(d: &Device, table: &str, id: &str, keys: &[&'static str]) -> Vec<&'static str> {
    let (hlc, device, map): (String, String, String) = d
        .peek()
        .query_row(
            &format!("SELECT hlc, device_id, field_hlcs FROM {table} WHERE id = ?1"),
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
    keys.iter()
        .copied()
        .filter(|k| stored.get(*k).is_none_or(|s| *s == row))
        .collect()
}

fn record(
    server: &FakeServer,
    entity: &str,
    id: &str,
    data: Option<serde_json::Value>,
) -> SyncRecord {
    SyncRecord {
        entity: entity.into(),
        id: id.into(),
        workspace_id: server.workspace_id.clone(),
        deleted: data.is_none(),
        data,
        fields: None,
        version: 1,
        hlc: now_hlc(),
        device_id: "other-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    }
}

#[tokio::test]
async fn fields_and_values_sync_and_merge_value_by_value() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    let priority = board::create_field(
        &mut a.app,
        None,
        "Priority",
        FieldKind::Select,
        vec![opt("High"), opt("Low")],
    )
    .unwrap();
    let points =
        board::create_field(&mut a.app, None, "Points", FieldKind::Number, vec![]).unwrap();
    let note = board::create_field(&mut a.app, None, "Note", FieldKind::Text, vec![]).unwrap();
    let t = task(&mut a.app, "Launch");
    a.sync().await;
    b.sync().await;
    assert_eq!(
        board::list_fields(&b.app, None, true).unwrap(),
        board::list_fields(&a.app, None, true).unwrap()
    );
    assert_eq!(server.live("board_fields").len(), 3);

    // Two fields of one task set at once on two devices: both are kept.
    board::set_field_value(&mut a.app, None, &t, "Priority", json!("High")).unwrap();
    board::set_field_value(&mut b.app, None, &t, "Points", json!(3)).unwrap();
    // The same field of the same task set on both: one record (the same id), the later value wins.
    board::set_field_value(&mut a.app, None, &t, "Note", json!("from A")).unwrap();
    board::set_field_value(&mut b.app, None, &t, "Note", json!("from B")).unwrap();
    let note_id = field_value_id(&server.workspace_id, &t, &note.id);
    for d in [&a, &b] {
        let n = d.count(&format!(
            "SELECT count(*) FROM board_field_values WHERE id = '{note_id}'"
        ));
        assert_eq!(n, 1);
    }
    a.sync().await;
    b.sync().await;
    a.sync().await;
    let expected: BTreeMap<String, serde_json::Value> = [
        (priority.id.clone(), json!(priority.options[0].id)),
        (points.id.clone(), json!(3)),
        (note.id.clone(), json!("from B")),
    ]
    .into_iter()
    .collect();
    for d in [&a, &b] {
        assert_eq!(values(d, &t), expected);
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }
    assert_eq!(server.live("board_field_values").len(), 3);
    assert_same_data(&a, &b);

    // The same value set on both devices: still one record, nothing to merge.
    board::set_field_value(&mut a.app, None, &t, "Points", json!(5)).unwrap();
    board::set_field_value(&mut b.app, None, &t, "Points", json!(5.0)).unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        assert_eq!(values(d, &t)[&points.id], json!(5));
    }
    assert_eq!(server.live("board_field_values").len(), 3);
    assert_same_data(&a, &b);

    // A field change is stamped field by field and travels; a deleted field hides its values everywhere.
    let renamed = board::update_field(
        &mut a.app,
        None,
        &points.id,
        FieldPatch {
            name: Some("Story points".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let field_keys = [
        "name",
        "kind",
        "options",
        "show_on_card",
        "sort_key",
        "created_at",
        "updated_at",
        "deleted",
    ];
    assert_eq!(
        changed(&a, "board_fields", &points.id, &field_keys),
        ["name", "updated_at"]
    );
    board::delete_field(&mut b.app, None, "Priority").unwrap();
    assert_eq!(
        changed(&b, "board_fields", &priority.id, &field_keys),
        ["updated_at", "deleted"]
    );
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        assert_eq!(
            board::resolve_field(&d.app, None, &points.id).unwrap(),
            renamed
        );
        assert!(!values(d, &t).contains_key(&priority.id));
    }
    board::restore_field(&mut a.app, None, &priority.id).unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(values(&b, &t)[&priority.id], json!(priority.options[0].id));
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn purging_a_task_purges_its_values_and_updates_everywhere() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let b = device(&server);
    a.sync().await;
    board::create_field(&mut a.app, None, "Note", FieldKind::Text, vec![]).unwrap();
    board::create_field(&mut a.app, None, "Done", FieldKind::Checkbox, vec![]).unwrap();
    let t = task(&mut a.app, "Old");
    board::set_field_value(&mut a.app, None, &t, "Note", json!("x")).unwrap();
    board::set_field_value(&mut a.app, None, &t, "Done", json!(true)).unwrap();
    board::add_task_update(
        &mut a.app,
        None,
        &t,
        board::NewTaskUpdate {
            text: "Kick-off".into(),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(values(&b, &t).len(), 2);

    board::delete_task(&mut a.app, None, &t).unwrap();
    board::purge_task(&mut a.app, None, &t).unwrap();
    let purged = |entity: &str| {
        a.count(&format!(
            "SELECT count(*) FROM sync_purged WHERE entity = '{entity}'"
        ))
    };
    assert_eq!(
        (
            purged("board_tasks"),
            purged("board_field_values"),
            purged("board_task_updates")
        ),
        (1, 2, 1)
    );
    let rep = a.sync().await;
    assert_eq!(rep.pushed, 4, "{rep:?}");
    let rep = b.sync().await;
    assert_eq!(rep.pushed, 0, "{rep:?}");
    for d in [&a, &b] {
        assert_eq!(d.count("SELECT count(*) FROM board_field_values"), 0);
        assert_eq!(
            d.count("SELECT count(*) FROM board_fields"),
            2,
            "the fields stay"
        );
    }
    assert_same_data(&a, &b);
}

#[tokio::test]
async fn a_field_purged_elsewhere_takes_its_values_without_pushing_anything() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let note = board::create_field(&mut a.app, None, "Note", FieldKind::Text, vec![]).unwrap();
    let t = task(&mut a.app, "Task");
    board::set_field_value(&mut a.app, None, &t, "Note", json!("x")).unwrap();
    a.sync().await;
    let pushed = server.state().pushed.len();
    server.inject(SyncRecord {
        version: 9,
        ..record(&server, "board_fields", &note.id, None)
    });
    let rep = a.sync().await;
    assert_eq!(rep.purged, 1, "{rep:?}");
    assert!(board::list_fields(&a.app, None, true).unwrap().is_empty());
    assert_eq!(a.count("SELECT count(*) FROM board_field_values"), 0);
    assert_eq!(a.count("SELECT count(*) FROM sync_purged"), 0);
    a.sync().await;
    assert_eq!(server.state().pushed.len(), pushed, "nothing pushed");
}

#[tokio::test]
async fn a_value_waits_for_its_field_and_one_with_another_id_is_dropped() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let t = task(&mut a.app, "Task");
    a.sync().await;
    let field_id = uuid::Uuid::now_v7().to_string();
    let value = |id: &str, v: serde_json::Value| {
        record(
            &server,
            "board_field_values",
            id,
            Some(
                json!({"task_id": t, "field_id": field_id, "value": v, "created_at": 1, "updated_at": 1}),
            ),
        )
    };
    // Not the deterministic id: never applied (a task has one value per field).
    server.inject(value(&uuid::Uuid::now_v7().to_string(), json!("forged")));
    let good = field_value_id(&server.workspace_id, &t, &field_id);
    server.inject(value(&good, json!("kept")));
    let rep = a.sync().await;
    assert_eq!((rep.parked, rep.skipped, a.inbox()), (1, 1, 1), "{rep:?}");
    // The field arrives.
    server.inject(record(
        &server,
        "board_fields",
        &field_id,
        Some(json!({
            "name": "Client", "kind": "text", "options": [], "show_on_card": 1, "sort_key": "V",
            "created_at": 1, "updated_at": 1
        })),
    ));
    let rep = a.sync().await;
    assert_eq!((rep.parked, a.inbox()), (0, 0), "{rep:?}");
    let f = board::resolve_field(&a.app, None, "client").unwrap();
    assert!(f.show_on_card);
    assert_eq!(values(&a, &t)[&field_id], json!("kept"));
    assert_eq!(a.count("SELECT count(*) FROM board_field_values"), 1);
}

#[tokio::test]
async fn the_copy_of_the_local_profile_carries_fields_and_values() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut local = Store::open(&support::local_db(a.dir.path())).unwrap();
    assert!(!sync::local_summary(&local).unwrap().has_data());
    let size = board::create_field(
        &mut local,
        None,
        "Size",
        FieldKind::Select,
        vec![opt("S"), opt("M"), opt("L")],
    )
    .unwrap();
    assert!(
        sync::local_summary(&local).unwrap().has_data(),
        "custom fields are worth copying"
    );
    board::create_field(&mut local, None, "Hidden", FieldKind::Text, vec![]).unwrap();
    board::delete_field(&mut local, None, "Hidden").unwrap();
    let t = task(&mut local, "Copied");
    board::set_field_value(&mut local, None, &t, "Size", json!("M")).unwrap();

    sync::set_pending_import(&mut a.app, true).unwrap();
    let rep = a.sync().await;
    let imported = rep.imported.expect("the import ran");
    assert_eq!(
        (
            imported.fields_copied,
            imported.fields_merged,
            imported.values_copied
        ),
        (1, 0, 1),
        "{imported:?}"
    );
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0, "pushed");
    let copy = board::resolve_field(&a.app, None, "Size").unwrap();
    assert_eq!(
        (copy.id.as_str(), copy.options.clone()),
        (size.id.as_str(), size.options.clone())
    );
    assert_eq!(values(&a, &t)[&size.id], json!(size.options[1].id));
    // The value's id is the account's own (its workspace is the namespace).
    assert!(server
        .record(
            "board_field_values",
            &field_value_id(&server.workspace_id, &t, &size.id)
        )
        .is_some());

    // Again: nothing new.
    let again = sync::copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!(
        (
            again.fields_copied,
            again.fields_merged,
            again.values_copied
        ),
        (0, 1, 0)
    );
}
