//! The same task changed offline on two machines: whatever order they sync in, both end with an identical board.
//! The protocol's last-writer-wins unit is the **field** (`docs/sync-protocol.md` → Fields and conflicts): edits of
//! different fields of one task are all kept, and of two edits of the same field the later one (greater HLC) wins.
//! A task's `deleted` flag is a field too, and a move sets `column_id` and `sort_key` together.

use workdesk_core::board::{self, NewTask, Position, Task, TaskPatch};

use crate::support::{assert_converged, sync_round, two_machines, Cloud, GoogleUser, Machine};

fn retitle(m: &mut Machine, id: &str, title: &str) -> Task {
    board::update_task(
        m.store(),
        None,
        id,
        TaskPatch {
            title: Some(title.into()),
            ..Default::default()
        },
    )
    .unwrap()
}

fn describe(m: &mut Machine, id: &str, description: &str) -> Task {
    board::update_task(
        m.store(),
        None,
        id,
        TaskPatch {
            description: Some(description.into()),
            ..Default::default()
        },
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_edits_of_one_task_converge_field_by_field() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    let id = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Original title".into(),
            description: "Original description".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    a.sync().await;
    b.sync().await;

    // Different fields; B's edit is later. A syncs first: both edits are kept (A's title, B's description, and
    // `updated_at` from B's later edit).
    let from_a = retitle(&mut a, &id, "Title from A");
    let later = describe(&mut b, &id, "Description from B");
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(
        a.task(&id),
        Task {
            title: from_a.title,
            ..later
        },
        "each edit keeps its field"
    );
    assert_eq!(a.task(&id).title, "Title from A");
    assert_eq!(a.task(&id).description, "Description from B");

    // Different fields; A's edit is later. B syncs first: again both are kept.
    let from_b = describe(&mut b, &id, "Description from B, again");
    let later = retitle(&mut a, &id, "Title from A, again");
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(
        b.task(&id),
        Task {
            description: from_b.description,
            ..later
        }
    );
    assert_eq!(b.task(&id).title, "Title from A, again");
    assert_eq!(b.task(&id).description, "Description from B, again");

    // The same field; A's edit is later and B syncs first (B's push is accepted, then A's wins the title).
    retitle(&mut b, &id, "B, earlier");
    let later = retitle(&mut a, &id, "A, later");
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&id).title, "A, later");
    assert_eq!(b.task(&id), later);

    // The same field; A's edit is later and A syncs first: the server merges B's older push into A's version, which
    // wins the title, and answers B with the result (`merged`).
    retitle(&mut b, &id, "B, earlier again");
    let later = retitle(&mut a, &id, "A, later again");
    a.sync().await;
    let report = b.sync().await;
    assert_eq!(
        (report.accepted, report.merged, report.rejected),
        (0, 1, 0),
        "{report:?}"
    );
    a.sync().await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&id), later);

    // A move on A, a later edit on B: both are kept (A's column and place, B's title).
    let moved = board::move_task(a.store(), None, &id, Some("Done"), Position::Top).unwrap();
    let later = retitle(&mut b, &id, "Edited on B after A's move");
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(
        a.task(&id),
        Task {
            column_id: moved.column_id,
            column_name: moved.column_name,
            sort_key: moved.sort_key,
            ..later
        }
    );
    assert_eq!(a.task(&id).column_name, "Done");
    assert_eq!(a.task(&id).title, "Edited on B after A's move");

    // An edit on B, a later delete on A: the task is in the trash on both, with B's description.
    let from_b = describe(&mut b, &id, "Edited on B before A's delete");
    let later = board::delete_task(a.store(), None, &id).unwrap();
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(
        b.trash(),
        vec![Task {
            description: from_b.description,
            ..later
        }]
    );
    assert!(b.tasks().is_empty());

    // An edit in the trash on A, a later restore on B: live again on both, with A's description.
    let from_a = describe(&mut a, &id, "Edited in A's trash");
    let later = board::restore_task(b.store(), None, &id).unwrap();
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(
        a.task(&id),
        Task {
            description: from_a.description,
            ..later
        }
    );
    assert!(!a.task(&id).deleted);
    assert_eq!(a.task(&id).description, "Edited in A's trash");
}

/// Each machine keeps at least one column, but together they delete them all. After syncing (in either order) the
/// board still has a column and every live task is on it: a task is never hidden.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn columns_deleted_on_both_machines_never_leave_the_board_without_a_column() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    for a_first in [true, false] {
        let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
        let mut ids = Vec::new();
        for column in ["Pending", "Blocking"] {
            let t = board::create_task(
                a.store(),
                None,
                NewTask {
                    title: format!("In {column}"),
                    column: Some(column.into()),
                    ..Default::default()
                },
            )
            .unwrap();
            ids.push(t.id);
        }
        a.sync().await;
        b.sync().await;

        // A keeps only "Blocking"; B deletes "Blocking" (its tasks go to "Pending") and adds a task to "Done".
        for column in ["Pending", "Inprocess", "Waiting confirm", "Done"] {
            board::delete_column(a.store(), None, column, Some("Blocking")).unwrap();
        }
        board::delete_column(b.store(), None, "Blocking", Some("Pending")).unwrap();
        let made_on_b = board::create_task(
            b.store(),
            None,
            NewTask {
                title: "Made on B meanwhile".into(),
                column: Some("Done".into()),
                ..Default::default()
            },
        )
        .unwrap();
        ids.push(made_on_b.id);
        if a_first {
            sync_round(&a, &b).await;
        } else {
            sync_round(&b, &a).await;
        }
        b.sync().await;
        assert_converged(&a, &b);
        assert!(
            !a.columns().is_empty(),
            "a_first={a_first}: the board lost every column"
        );
        let mut visible: Vec<String> = a.tasks().into_iter().map(|t| t.id).collect();
        visible.sort();
        ids.sort();
        assert_eq!(
            visible, ids,
            "a_first={a_first}: every task is on the board"
        );
    }
}
