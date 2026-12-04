//! Moving a task from the personal board into a shared project (`docs/sync-protocol.md` → Projects on the client →
//! Moving a task to another project): a new task with a new id on the project — same title, source, description,
//! creation time and dates, the column and type of the same name, the assignees by name, a copy of each update, and
//! the custom field values on the project's fields of the same name and kind (created when missing, options matched
//! by name and added when missing) — which the other member gets; the original goes to the personal trash with its
//! updates and values, and never reaches the other member.

use std::collections::BTreeMap;

use serde_json::json;
use workdesk_core::board::{
    self, Field, FieldKind, FieldOptionInput, NewTask, NewTaskUpdate, Task, TaskUpdate,
};

use crate::support::{
    assert_project_converged, pull_all, pull_all_in, record, share_project, two_people, Cloud,
};

fn options(names: &[&str]) -> Vec<FieldOptionInput> {
    names
        .iter()
        .map(|n| FieldOptionInput {
            name: (*n).into(),
            ..Default::default()
        })
        .collect()
}

fn option_names(field: &Field) -> Vec<&str> {
    field.options.iter().map(|o| o.name.as_str()).collect()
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

/// What a copy of an update keeps: its time, text, author and creation time.
fn kept(updates: &[TaskUpdate]) -> Vec<(i64, &str, &str, i64)> {
    updates
        .iter()
        .map(|u| (u.at, u.text.as_str(), u.author.as_str(), u.created_at))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_moved_from_the_personal_board_into_a_project_reaches_the_other_member() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ..) = two_people(&cloud).await;
    let personal = a.user().workspace_id.clone();
    let p = share_project(&mut a, &mut b, "Website").await;

    // The project already has a "Priority" field, made by Bo.
    let project_priority = board::create_field(
        b.store(),
        Some(&p),
        "Priority",
        FieldKind::Select,
        options(&["High", "Low"]),
    )
    .unwrap();
    b.sync().await;
    a.sync().await;

    // On her personal board Ada has a task with dates, an assignee, two updates and three custom field values.
    for (name, kind, opts) in [
        (
            "Priority",
            FieldKind::Select,
            &["Low", "High", "Urgent"][..],
        ),
        ("Estimate", FieldKind::Number, &[][..]),
        ("Tags", FieldKind::MultiSelect, &["ui", "api"][..]),
    ] {
        board::create_field(a.store(), Some(&personal), name, kind, options(opts)).unwrap();
    }
    let original = board::create_task(
        a.store(),
        Some(&personal),
        NewTask {
            title: "Fix the signup form".into(),
            column: Some("Inprocess".into()),
            task_type: Some("Bug".into()),
            source: "Support".into(),
            description: "Users can't submit it on Safari.".into(),
            // Ada herself (a member of the project, by her account's name) and someone typed on her board.
            assignees: vec!["ada Tester".into(), "Grace".into()],
            start_date: Some("2026-12-01".into()),
            due_date: Some("2026-12-10".into()),
            ..Default::default()
        },
    )
    .unwrap();
    for (at, text) in [
        (1_796_000_000_000, "Reproduced on Safari 18"),
        (1_796_100_000_000, "Fix ready for review"),
    ] {
        board::add_task_update(
            a.store(),
            Some(&personal),
            &original.id,
            NewTaskUpdate {
                at: Some(at),
                text: text.into(),
                author: "Ada".into(),
            },
        )
        .unwrap();
    }
    for (field, value) in [
        ("Priority", json!("Urgent")),
        ("Estimate", json!(3)),
        ("Tags", json!(["ui", "api"])),
    ] {
        board::set_field_value(a.store(), Some(&personal), &original.id, field, value).unwrap();
    }
    let original = a.task_in(&personal, &original.id);
    assert_eq!(original.values.len(), 3, "{original:?}");
    let original_updates = a.updates_of(&personal, &original.id);
    assert_eq!(original_updates.len(), 2);
    a.sync().await;

    // Ada moves it into the project.
    let moved = board::move_task_to_project(a.store(), Some(&personal), &original.id, &p).unwrap();
    assert_ne!(moved.id, original.id);
    assert_eq!(
        (
            moved.title.as_str(),
            moved.source.as_str(),
            moved.description.as_str(),
            moved.created_at,
            moved.start_date.as_deref(),
            moved.due_date.as_deref(),
            moved.deleted
        ),
        (
            original.title.as_str(),
            original.source.as_str(),
            original.description.as_str(),
            original.created_at,
            Some("2026-12-01"),
            Some("2026-12-10"),
            false
        )
    );
    assert_eq!(moved.column_name, "Inprocess");
    assert_eq!(
        (moved.type_name.as_deref(), moved.type_color.as_deref()),
        (Some("Bug"), original.type_color.as_deref())
    );
    // A project's tasks go to its members (D123): Ada's member person stays, Grace (typed) doesn't.
    let ada_on_p =
        workdesk_core::projects::member_person_id(&p, &a.user().id).expect("member person");
    assert_eq!(
        moved
            .assignees
            .iter()
            .map(|p| (p.id.as_str(), p.name.as_str()))
            .collect::<Vec<_>>(),
        [(ada_on_p.as_str(), "ada Tester")]
    );
    a.sync().await;
    b.sync().await;

    // Bo gets it on the project, with everything.
    assert_eq!(b.task_in(&p, &moved.id), moved);
    assert_project_converged(&a, &b, &p);
    let copied = b.updates_of(&p, &moved.id);
    assert_eq!(kept(&copied), kept(&original_updates));
    assert!(
        copied
            .iter()
            .all(|u| u.task_id == moved.id && original_updates.iter().all(|o| o.id != u.id)),
        "copies with new ids: {copied:?}"
    );
    // The values sit on the project's fields of the same name: its own "Priority" (which got the "Urgent" option),
    // and "Estimate" and "Tags", created there with Ada's options.
    let fields = b.fields_in(&p);
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["Priority", "Estimate", "Tags"]
    );
    let (priority, estimate, tags) = (&fields[0], &fields[1], &fields[2]);
    assert_eq!(priority.id, project_priority.id);
    assert_eq!(option_names(priority), ["High", "Low", "Urgent"]);
    assert_eq!(
        (estimate.kind, tags.kind),
        (FieldKind::Number, FieldKind::MultiSelect)
    );
    assert_eq!(option_names(tags), ["ui", "api"]);
    assert_eq!(
        moved.values,
        BTreeMap::from([
            (priority.id.clone(), json!(option_id(priority, "Urgent"))),
            (estimate.id.clone(), json!(3)),
            (
                tags.id.clone(),
                json!([option_id(tags, "ui"), option_id(tags, "api")])
            ),
        ])
    );

    // The original is in Ada's personal trash, its updates and values with it, and Bo never gets it.
    let trashed = a.task_in(&personal, &original.id);
    assert_eq!(
        trashed,
        Task {
            deleted: true,
            updated_at: trashed.updated_at,
            ..original.clone()
        }
    );
    assert_eq!(a.trash_in(&personal), vec![trashed.clone()]);
    assert!(a.tasks_in(&personal).is_empty());
    assert_eq!(a.updates_of(&personal, &original.id), original_updates);
    assert!(!b.holds_task(&original.id));
    let on_server = pull_all(&a.client).await;
    let r = record(&on_server, "board_tasks", &original.id).expect("the original's record");
    assert!(r.deleted && r.data.is_some(), "in the trash: {r:?}");
    let in_project = pull_all_in(&b.client, Some(&p)).await;
    assert!(record(&in_project, "board_tasks", &moved.id).is_some_and(|r| !r.deleted));
    assert!(in_project.iter().all(|r| r.id != original.id));
}
