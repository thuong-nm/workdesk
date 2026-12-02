//! The same task changed offline on two machines: whatever order they sync in, both end with an identical board,
//! and the later change (greater HLC) wins. The protocol's last-writer-wins unit is the **record** (a task with all
//! its fields and its assignees), so for two edits of different fields the later version wins as a whole.

use workdesk_core::board::{self, NewTask, Position, Task, TaskPatch};

use crate::support::{assert_converged, sync_round, two_machines, Cloud, GoogleUser, Machine};

fn retitle(m: &mut Machine, id: &str, title: &str) -> Task {
    board::update_task(
        m.store(),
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
        id,
        TaskPatch {
            description: Some(description.into()),
            ..Default::default()
        },
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_edits_of_one_task_converge_and_the_later_one_wins() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;
    let id = board::create_task(
        a.store(),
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

    // Different fields; B's edit is later. A syncs first.
    retitle(&mut a, &id, "Title from A");
    let later = describe(&mut b, &id, "Description from B");
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(a.task(&id), later, "B's later version wins as a whole");
    assert_eq!(a.task(&id).title, "Original title");
    assert_eq!(a.task(&id).description, "Description from B");

    // Different fields; A's edit is later. B syncs first.
    describe(&mut b, &id, "Description from B, again");
    let later = retitle(&mut a, &id, "Title from A, again");
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&id), later);

    // The same field; A's edit is later and B syncs first (B's push is accepted, then overwritten).
    retitle(&mut b, &id, "B, earlier");
    let later = retitle(&mut a, &id, "A, later");
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&id).title, "A, later");
    assert_eq!(b.task(&id), later);

    // The same field; A's edit is later and A syncs first (B's older push is rejected).
    retitle(&mut b, &id, "B, earlier again");
    let later = retitle(&mut a, &id, "A, later again");
    a.sync().await;
    let report = b.sync().await;
    assert_eq!(report.rejected, 1, "{report:?}");
    a.sync().await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&id), later);

    // A move on A, a later edit on B: B's version (still in its old column) wins.
    board::move_task(a.store(), &id, Some("Done"), Position::Top).unwrap();
    let later = retitle(&mut b, &id, "Edited on B after A's move");
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(a.task(&id), later);
    assert_eq!(a.task(&id).column_name, "Pending");

    // An edit on B, a later delete on A: the task is in the trash on both.
    describe(&mut b, &id, "Edited on B before A's delete");
    let later = board::delete_task(a.store(), &id).unwrap();
    sync_round(&b, &a).await;
    assert_converged(&a, &b);
    assert_eq!(b.trash(), vec![later.clone()]);
    assert!(b.tasks().is_empty());

    // An edit in the trash on A, a later restore on B: live again on both, with B's version.
    describe(&mut a, &id, "Edited in A's trash");
    let later = board::restore_task(b.store(), &id).unwrap();
    sync_round(&a, &b).await;
    assert_converged(&a, &b);
    assert_eq!(a.task(&id), later);
    assert!(!a.task(&id).deleted);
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
            board::delete_column(a.store(), column, Some("Blocking")).unwrap();
        }
        board::delete_column(b.store(), "Blocking", Some("Pending")).unwrap();
        let made_on_b = board::create_task(
            b.store(),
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
