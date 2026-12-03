//! A shared task's timeline and custom fields between two members (`docs/sync-protocol.md` → Entities): each update
//! is a record of its own, so two members adding one at the same time both keep theirs; a field one member creates
//! the other fills in; values of different fields of one task are separate records, so both are kept; the value of
//! one field of one task has a deterministic id, so two members setting it offline write one record and the later
//! value wins; and purging a task purges its updates and values on the other machine too.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use workdesk_core::board::{
    self, field_value_id, Field, FieldKind, FieldOptionInput, NewTask, NewTaskUpdate,
};
use workdesk_core::sync::SyncRecord;

use crate::support::{
    assert_project_converged, live_ids, pull_all_in, record, share_project, sync_round, two_people,
    Cloud, Machine,
};

fn option(name: &str) -> FieldOptionInput {
    FieldOptionInput {
        name: name.into(),
        ..Default::default()
    }
}

/// The id of the option of `field` called `name`.
fn option_id(field: &Field, name: &str) -> String {
    field
        .options
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| panic!("no option {name} in {field:?}"))
        .id
        .clone()
}

fn set(m: &mut Machine, project: &str, task: &str, field: &str, value: Value) -> board::Task {
    board::set_field_value(m.store(), Some(project), task, field, value)
        .unwrap_or_else(|e| panic!("{}: set {field} of {task}: {e}", m.name))
}

/// The server's records of `task`'s values of `field` (any id).
fn value_records<'a>(records: &'a [SyncRecord], task: &str, field: &str) -> Vec<&'a SyncRecord> {
    records
        .iter()
        .filter(|r| r.entity == "board_field_values")
        .filter(|r| {
            r.data
                .as_ref()
                .is_some_and(|d| d["task_id"] == task && d["field_id"] == field)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn updates_and_custom_fields_between_two_members() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ..) = two_people(&cloud).await;
    let p = share_project(&mut a, &mut b, "Website").await;
    let new_task = |m: &mut Machine, title: &str| {
        board::create_task(
            m.store(),
            Some(&p),
            NewTask {
                title: title.into(),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let launch = new_task(&mut a, "Launch");
    let docs = new_task(&mut a, "Docs");
    a.sync().await;
    b.sync().await;

    // Both add an update to the same task, for the same moment, offline: both are kept, in the same order everywhere.
    let at = 1_796_000_000_000;
    let from_a = board::add_task_update(
        a.store(),
        Some(&p),
        &launch.id,
        NewTaskUpdate {
            at: Some(at),
            text: "Kick-off with the client".into(),
            author: "Ada".into(),
        },
    )
    .unwrap();
    let from_b = board::add_task_update(
        b.store(),
        Some(&p),
        &launch.id,
        NewTaskUpdate {
            at: Some(at),
            text: "Drafted the copy".into(),
            author: "Bo".into(),
        },
    )
    .unwrap();
    sync_round(&a, &b).await;
    assert_project_converged(&a, &b, &p);
    // Newest first: by time, then creation, then id.
    let mut timeline = vec![from_a.clone(), from_b.clone()];
    timeline.sort_by(|x, y| (y.at, y.created_at, &y.id).cmp(&(x.at, x.created_at, &x.id)));
    assert_eq!(a.updates_of(&p, &launch.id), timeline);
    assert_eq!(b.updates_of(&p, &launch.id), timeline);
    let mut update_ids = vec![from_a.id.clone(), from_b.id.clone()];
    update_ids.sort();
    assert_eq!(
        live_ids(
            &pull_all_in(&a.client, Some(&p)).await,
            "board_task_updates"
        ),
        update_ids
    );

    // Ada creates a select field; Bo sets it on the task; Ada sees his value.
    let priority = board::create_field(
        a.store(),
        Some(&p),
        "Priority",
        FieldKind::Select,
        vec![option("High"), option("Low")],
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(b.fields_in(&p), vec![priority.clone()]);
    let (high, low) = (option_id(&priority, "High"), option_id(&priority, "Low"));
    let on_b = set(&mut b, &p, &launch.id, "Priority", json!("High"));
    assert_eq!(
        on_b.values,
        BTreeMap::from([(priority.id.clone(), json!(high))])
    );
    b.sync().await;
    a.sync().await;
    assert_eq!(a.task_in(&p, &launch.id), on_b);
    assert_project_converged(&a, &b, &p);
    let records = pull_all_in(&a.client, Some(&p)).await;
    let value = record(
        &records,
        "board_field_values",
        &field_value_id(&p, &launch.id, &priority.id),
    )
    .expect("the value's record, with its deterministic id");
    assert_eq!(
        value.data.as_ref().map(|d| d["value"].clone()),
        Some(json!(high))
    );

    // Both fill in a different field of the other task at the same time: both values are kept.
    let estimate =
        board::create_field(a.store(), Some(&p), "Estimate", FieldKind::Number, vec![]).unwrap();
    a.sync().await;
    b.sync().await;
    set(&mut a, &p, &docs.id, "Priority", json!("Low"));
    set(&mut b, &p, &docs.id, "Estimate", json!(5));
    sync_round(&b, &a).await;
    assert_project_converged(&a, &b, &p);
    let both = BTreeMap::from([
        (priority.id.clone(), json!(low)),
        (estimate.id.clone(), json!(5)),
    ]);
    assert_eq!(a.task_in(&p, &docs.id).values, both);
    assert_eq!(b.task_in(&p, &docs.id).values, both);

    // Both set the same field of the same task offline, Bo later. Bo's value reaches the server first; Ada's older one
    // is the same record (same id) and loses every field to it (`merged`). One record, Bo's value, everywhere.
    set(&mut a, &p, &launch.id, "Estimate", json!(3));
    set(&mut b, &p, &launch.id, "Estimate", json!(8));
    b.sync().await;
    let report = a.sync().await;
    assert_eq!(
        (report.pushed, report.accepted, report.merged),
        (1, 0, 1),
        "{report:?}"
    );
    b.sync().await;
    assert_project_converged(&a, &b, &p);
    let launch_values = BTreeMap::from([
        (priority.id.clone(), json!(high)),
        (estimate.id.clone(), json!(8)),
    ]);
    assert_eq!(a.task_in(&p, &launch.id).values, launch_values);
    assert_eq!(b.task_in(&p, &launch.id).values, launch_values);
    let records = pull_all_in(&b.client, Some(&p)).await;
    let estimates = value_records(&records, &launch.id, &estimate.id);
    assert_eq!(estimates.len(), 1, "{estimates:?}");
    assert_eq!(
        estimates[0].id,
        field_value_id(&p, &launch.id, &estimate.id)
    );
    assert_eq!(estimates[0].data.as_ref().unwrap()["value"], json!(8));

    // Ada purges the task: its updates and values go with it, on Bo's machine and on the server.
    let purged_values = [
        field_value_id(&p, &launch.id, &priority.id),
        field_value_id(&p, &launch.id, &estimate.id),
    ];
    board::delete_task(a.store(), Some(&p), &launch.id).unwrap();
    board::purge_task(a.store(), Some(&p), &launch.id).unwrap();
    a.sync().await;
    b.sync().await;
    assert!(!b.holds_task(&launch.id));
    assert_project_converged(&a, &b, &p);
    assert_eq!(
        b.tasks_in(&p)
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        [docs.id.as_str()]
    );
    assert!(b.trash_in(&p).is_empty());
    let check_server = |records: &[SyncRecord]| {
        for (entity, id) in [("board_tasks", &launch.id)]
            .into_iter()
            .chain([&from_a.id, &from_b.id].map(|id| ("board_task_updates", id)))
            .chain(purged_values.iter().map(|id| ("board_field_values", id)))
        {
            let r = record(records, entity, id).unwrap_or_else(|| panic!("no {entity} {id}"));
            assert!(r.data.is_none(), "{entity} {id} is purged: {r:?}");
        }
        assert!(live_ids(records, "board_task_updates").is_empty());
        let mut values = live_ids(records, "board_field_values");
        values.sort();
        let mut kept = vec![
            field_value_id(&p, &docs.id, &priority.id),
            field_value_id(&p, &docs.id, &estimate.id),
        ];
        kept.sort();
        assert_eq!(values, kept, "the other task's values stay");
    };
    check_server(&pull_all_in(&a.client, Some(&p)).await);

    // More syncs from either side bring none of it back.
    sync_round(&b, &a).await;
    sync_round(&a, &b).await;
    assert!(!a.holds_task(&launch.id) && !b.holds_task(&launch.id));
    assert_project_converged(&a, &b, &p);
    check_server(&pull_all_in(&b.client, Some(&p)).await);
    assert_eq!(b.task_in(&p, &docs.id).values, both);
}
