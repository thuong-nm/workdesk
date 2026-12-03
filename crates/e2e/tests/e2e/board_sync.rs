//! Two machines on one account: creating, editing, moving, assigning, trashing, restoring and purging tasks on one
//! shows the same on the other.

use workdesk_core::board::{self, NewTask, Position, TaskPatch};

use crate::support::{
    assert_converged, live_ids, pull_all, two_machines, Cloud, GoogleUser, Machine,
};

fn names(people: &[board::Person]) -> Vec<&str> {
    people.iter().map(|p| p.name.as_str()).collect()
}

fn ids(tasks: &[board::Task]) -> Vec<&str> {
    tasks.iter().map(|t| t.id.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_created_edited_and_moved_on_a_shows_the_same_on_b() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;

    // Created on A.
    let t = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Write the e2e tests".into(),
            column: Some("Inprocess".into()),
            task_type: Some("Feature".into()),
            source: "Planning".into(),
            description: "## Steps\n- two machines\n- one server".into(),
            assignees: vec!["Ada".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(a.pending() > 0);
    a.sync().await;
    assert_eq!(a.pending(), 0);
    assert!(b.find_task(&t.id).is_none(), "B has not synced yet");
    let report = b.sync().await;
    assert!(report.applied >= 2, "the person and the task: {report:?}");
    let on_b = b.task(&t.id);
    assert_eq!(on_b, a.task(&t.id));
    assert_eq!(on_b.title, "Write the e2e tests");
    assert_eq!(on_b.column_name, "Inprocess");
    assert_eq!(on_b.type_name.as_deref(), Some("Feature"));
    assert_eq!(on_b.source, "Planning");
    assert_eq!(names(&on_b.assignees), ["Ada"]);
    assert_converged(&a, &b);

    // Edited on A: every field.
    board::update_task(
        a.store(),
        None,
        &t.id,
        TaskPatch {
            title: Some("Write the end-to-end tests".into()),
            task_type: Some("Task".into()),
            source: Some("Review".into()),
            description: Some("Done when **every** scenario passes.".into()),
            assignees: Some(vec!["Ada".into(), "Grace".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    let on_b = b.task(&t.id);
    assert_eq!(on_b.title, "Write the end-to-end tests");
    assert_eq!(on_b.type_name.as_deref(), Some("Task"));
    assert_eq!(on_b.source, "Review");
    assert_eq!(on_b.description, "Done when **every** scenario passes.");
    assert_eq!(names(&on_b.assignees), ["Ada", "Grace"]);
    assert_converged(&a, &b);

    // Moved on A: to another column, then reordered inside it.
    let first = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Already done".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::move_task(a.store(), None, &t.id, Some("Done"), Position::Bottom).unwrap();
    a.sync().await;
    b.sync().await;
    let done = |m: &Machine| {
        m.tasks()
            .into_iter()
            .filter(|t| t.column_name == "Done")
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&done(&b)), [first.id.as_str(), t.id.as_str()]);
    assert_converged(&a, &b);
    board::move_task(
        a.store(),
        None,
        &t.id,
        None,
        Position::Before(first.id.clone()),
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(ids(&done(&b)), [t.id.as_str(), first.id.as_str()]);
    assert_converged(&a, &b);

    // And the other way round: edited and moved on B.
    board::update_task(
        b.store(),
        None,
        &first.id,
        TaskPatch {
            title: Some("Done on B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::move_task(b.store(), None, &first.id, Some("Blocking"), Position::Top).unwrap();
    b.sync().await;
    a.sync().await;
    let on_a = a.task(&first.id);
    assert_eq!(on_a.title, "Done on B");
    assert_eq!(on_a.column_name, "Blocking");
    assert_converged(&a, &b);

    // The server holds exactly these two live tasks.
    let server = pull_all(&a.client).await;
    let mut expected = vec![t.id.clone(), first.id.clone()];
    expected.sort();
    assert_eq!(live_ids(&server, "board_tasks"), expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn assignee_order_travels_with_the_task() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    let t = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Pair on the sync engine".into(),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;

    // [B-person, A-person] on A: the order is kept on B.
    let on_a = board::update_task(
        a.store(),
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec!["Bao".into(), "An".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(names(&on_a.assignees), ["Bao", "An"]);
    a.sync().await;
    b.sync().await;
    let on_b = b.task(&t.id);
    assert_eq!(names(&on_b.assignees), ["Bao", "An"]);
    assert_eq!(on_b.assignees, on_a.assignees, "same people (ids) on both");
    assert_converged(&a, &b);

    // Reordered on B: A follows.
    board::update_task(
        b.store(),
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec!["An".into(), "Bao".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    assert_eq!(names(&a.task(&t.id).assignees), ["An", "Bao"]);
    assert_converged(&a, &b);

    // A person created on B goes first, one is removed: A follows, and knows the new person.
    board::update_task(
        b.store(),
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec!["Chi".into(), "Bao".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    assert_eq!(names(&a.task(&t.id).assignees), ["Chi", "Bao"]);
    assert_eq!(names(&a.people()), ["An", "Bao", "Chi"]);
    assert_converged(&a, &b);

    // Cleared on A.
    board::update_task(
        a.store(),
        None,
        &t.id,
        TaskPatch {
            assignees: Some(Vec::new()),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert!(b.task(&t.id).assignees.is_empty());
    assert_converged(&a, &b);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn trash_restore_and_purge_propagate_and_a_purge_stays_purged() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    let create = |m: &mut Machine, title: &str| {
        board::create_task(
            m.store(),
            None,
            NewTask {
                title: title.into(),
                description: format!("{title} description"),
                ..Default::default()
            },
        )
        .unwrap()
        .id
    };
    let t1 = create(&mut a, "Trash me");
    let t2 = create(&mut a, "Keep me");
    a.sync().await;
    b.sync().await;
    assert_eq!(b.tasks().len(), 2);

    // Deleted on A: gone from B's board, in B's trash.
    board::delete_task(a.store(), None, &t1).unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(ids(&b.tasks()), [t2.as_str()]);
    let trash = b.trash();
    assert_eq!(ids(&trash), [t1.as_str()]);
    assert!(trash[0].deleted);
    assert_converged(&a, &b);

    // Restored on A: back on B's board.
    board::restore_task(a.store(), None, &t1).unwrap();
    a.sync().await;
    b.sync().await;
    assert!(b.trash().is_empty());
    assert!(!b.task(&t1).deleted);
    assert_eq!(b.tasks().len(), 2);
    assert_converged(&a, &b);

    // B edits it offline (an older change), then A trashes and purges it (newer): the purge wins everywhere. A purge
    // is whole-record: compared by record stamp with B's version, it beats B's edit, so the server answers B's push
    // with the stored purge (`merged`) and B deletes the task.
    board::update_task(
        b.store(),
        None,
        &t1,
        TaskPatch {
            description: Some("edited on B before the purge".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(a.store(), None, &t1).unwrap();
    board::purge_task(a.store(), None, &t1).unwrap();
    assert!(a.find_task(&t1).is_none());
    a.sync().await;
    let report = b.sync().await;
    assert_eq!(
        (
            report.accepted,
            report.merged,
            report.rejected,
            report.purged
        ),
        (0, 1, 0, 1),
        "B's older edit loses to the purge: {report:?}"
    );
    assert!(b.find_task(&t1).is_none(), "purged on B too");
    assert!(b.trash().is_empty(), "not even in B's trash");
    assert_converged(&a, &b);

    // More syncs from either side never bring it back.
    for _ in 0..3 {
        b.sync().await;
        a.sync().await;
    }
    assert!(a.find_task(&t1).is_none());
    assert!(b.find_task(&t1).is_none());
    assert_eq!(a.all_task_ids(), std::slice::from_ref(&t2));
    assert_converged(&a, &b);
    let server = pull_all(&a.client).await;
    let tombstone = server
        .iter()
        .find(|r| r.id == t1)
        .expect("the server keeps the purge");
    assert!(
        tombstone.data.is_none() && tombstone.deleted,
        "{tombstone:?}"
    );

    // Emptying the trash on B purges on A.
    board::delete_task(b.store(), None, &t2).unwrap();
    assert_eq!(board::empty_trash(b.store(), None).unwrap(), 1);
    b.sync().await;
    a.sync().await;
    assert!(a.find_task(&t2).is_none());
    assert!(a.tasks().is_empty() && a.trash().is_empty());
    for _ in 0..2 {
        a.sync().await;
        b.sync().await;
    }
    assert!(b.all_task_ids().is_empty());
    assert_converged(&a, &b);
    assert!(live_ids(&pull_all(&b.client).await, "board_tasks").is_empty());
}
