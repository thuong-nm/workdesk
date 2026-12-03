//! Signing out and in again, and copying local data more than once: nothing is lost and nothing is duplicated.

use std::path::Path;

use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::sync;

use crate::support::{
    assert_converged, live_ids, pull_all, two_machines, Cloud, GoogleUser, Import, Machine,
};

/// Ids of every task the server holds (trash included), sorted; each id once.
async fn server_task_ids(m: &Machine) -> Vec<String> {
    let records = pull_all(&m.client).await;
    let mut ids: Vec<String> = records
        .iter()
        .filter(|r| r.entity == "board_tasks" && r.data.is_some())
        .map(|r| r.id.clone())
        .collect();
    ids.sort();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "the server returned a task twice");
    ids
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn signing_out_and_in_again_loses_nothing_and_duplicates_nothing() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let (mut a, mut b) = two_machines(&cloud, &ada).await;
    let t1 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Synced one".into(),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    let t2 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Synced two".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    a.sync().await;
    b.sync().await;

    // Changes on A that are not synced yet when the user signs out.
    let t3 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Made just before signing out".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    board::update_task(
        a.store(),
        None,
        &t1,
        TaskPatch {
            title: Some("Renamed just before signing out".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(a.store(), None, &t2).unwrap();
    let pending = a.pending();
    assert!(pending >= 3, "{pending}");
    let account_board = a.board();
    let account_db = a.account_db();

    assert!(a.has_refresh_token());
    a.sign_out().await;
    assert!(
        !a.has_refresh_token(),
        "signing out deletes the refresh token"
    );
    assert!(account_db.exists(), "the account database stays on disk");
    assert!(
        a.find_task(&t1).is_none(),
        "the local profile is active again"
    );
    // Something written to the local profile while signed out: it stays local.
    let local_only = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Local, while signed out".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;

    // Signing in again: no question about copying, the account database carries on where it was.
    let again = a.sign_in(&cloud, &ada, Import::Yes).await;
    assert!(again.local.has_data(), "the local profile has data now");
    assert!(
        !again.asked_to_import,
        "a second sign-in of the same account never asks"
    );
    assert_eq!(a.account_db(), account_db);
    assert_eq!(a.board(), account_board, "nothing lost while signed out");
    assert_eq!(
        a.pending(),
        pending,
        "the unsynced changes are still waiting"
    );
    let report = a.sync().await;
    assert!(!report.seeded && report.imported.is_none(), "{report:?}");
    assert_eq!(a.pending(), 0);
    b.sync().await;
    a.sync().await;
    assert_converged(&a, &b);

    let expected = sorted(vec![t1.clone(), t2.clone(), t3.clone()]);
    assert_eq!(a.all_task_ids(), expected);
    assert_eq!(b.all_task_ids(), expected);
    assert_eq!(server_task_ids(&a).await, expected);
    assert_eq!(
        live_ids(&pull_all(&b.client).await, "board_tasks"),
        sorted(vec![t1.clone(), t3.clone()])
    );
    assert_eq!(b.task(&t1).title, "Renamed just before signing out");
    assert!(b.task(&t2).deleted);
    assert!(b.find_task(&local_only).is_none());
    assert_eq!(a.columns().len(), 5);
    assert_eq!(a.types().len(), 4);
    assert_eq!(a.people().len(), 1);

    // Signed out while B keeps working; signing in again picks up B's changes.
    a.sign_out().await;
    board::update_task(
        b.store(),
        None,
        &t3,
        TaskPatch {
            description: Some("Changed on B while A was signed out".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let t4 = board::create_task(
        b.store(),
        None,
        NewTask {
            title: "Made on B while A was signed out".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id;
    b.sync().await;
    assert!(!a.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    a.sync().await;
    assert_eq!(
        a.task(&t3).description,
        "Changed on B while A was signed out"
    );
    assert_converged(&a, &b);
    let expected = sorted(vec![t1, t2, t3, t4]);
    assert_eq!(a.all_task_ids(), expected);
    assert_eq!(server_task_ids(&b).await, expected);
}

/// Copies the local database files of one data folder into another (a backup restored on a second computer).
fn copy_local_db(from: &Path, to_dir: &Path) {
    let name = from.file_name().unwrap().to_string_lossy().to_string();
    for suffix in ["", "-wal", "-shm"] {
        let src = from.with_file_name(format!("{name}{suffix}"));
        if src.exists() {
            std::fs::copy(&src, to_dir.join(format!("workdesk.db{suffix}"))).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn copying_local_data_again_never_brings_back_a_task_purged_in_the_account() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    let mut ids = Vec::new();
    for title in ["Keep me", "Delete me for good"] {
        let t = board::create_task(
            a.store(),
            None,
            NewTask {
                title: title.into(),
                ..Default::default()
            },
        )
        .unwrap();
        ids.push(t.id);
    }
    let (kept, purged) = (ids[0].clone(), ids[1].clone());
    let local_ids = a.all_task_ids();

    assert!(a.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    assert_eq!(a.sync().await.imported.expect("copied").tasks_copied, 2);
    // In the account, the task goes to the trash and is then deleted for good.
    board::delete_task(a.store(), None, &purged).unwrap();
    board::purge_task(a.store(), None, &purged).unwrap();
    a.sync().await;
    assert!(a.find_task(&purged).is_none());

    // C has the same local data (a restored backup) and accepts the copy at its first sign-in. C never had the
    // purged task in its account database, so only the purge pulled in the same cycle keeps it out.
    let local_db = a.local_db();
    let mut c = Machine::with_data("C", &cloud, |dir| copy_local_db(&local_db, dir));
    assert_eq!(c.all_task_ids(), local_ids);
    assert!(c.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    let copied = c.sync().await.imported.expect("copied on C");
    assert_eq!(
        (
            copied.tasks_copied,
            copied.tasks_skipped,
            copied.tasks_purged
        ),
        (0, 1, 1),
        "{copied:?}"
    );
    c.sync().await;
    a.sync().await;

    for m in [&a, &c] {
        assert!(
            m.find_task(&purged).is_none(),
            "{}: the purged task came back",
            m.name
        );
        assert_eq!(m.all_task_ids(), vec![kept.clone()], "{}", m.name);
    }
    assert_eq!(server_task_ids(&c).await, vec![kept.clone()]);
    let records = pull_all(&c.client).await;
    let purge = records
        .iter()
        .find(|r| r.entity == "board_tasks" && r.id == purged)
        .expect("the purge record");
    assert!(purge.data.is_none(), "{purge:?}");
    assert_converged(&a, &c);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn copying_the_same_local_data_again_never_duplicates_anything() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let mut a = Machine::new("A", &cloud);
    board::create_column(a.store(), None, "Review", None, None).unwrap();
    for (title, column) in [("Local one", "Pending"), ("Local two", "Review")] {
        board::create_task(
            a.store(),
            None,
            NewTask {
                title: title.into(),
                column: Some(column.into()),
                assignees: vec!["An".into()],
                ..Default::default()
            },
        )
        .unwrap();
    }
    let trashed = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Local trash".into(),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(a.store(), None, &trashed.id).unwrap();
    let local_ids = a.all_task_ids();
    assert_eq!(local_ids.len(), 3);

    assert!(a.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    let copied = a.sync().await.imported.expect("copied");
    assert_eq!(copied.tasks_copied, 3);
    assert_eq!(a.all_task_ids(), local_ids, "tasks keep their ids");

    // A second computer with the same local data (e.g. a restored backup) copies it into the account too.
    let local_db = a.local_db();
    let mut b = Machine::with_data("B", &cloud, |dir| copy_local_db(&local_db, dir));
    assert_eq!(b.all_task_ids(), local_ids);
    assert!(b.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    let again = b.sync().await.imported.expect("copied on B");
    assert_eq!(
        (again.tasks_copied, again.tasks_skipped),
        (0, 3),
        "{again:?}"
    );
    assert_eq!(
        (
            again.columns_copied,
            again.types_copied,
            again.people_copied
        ),
        (0, 0, 0),
        "{again:?}"
    );
    a.sync().await;
    b.sync().await;
    assert_converged(&a, &b);

    // And once more on A, as if the user asked again.
    sync::set_pending_import(a.store(), true).unwrap();
    let third = a.sync().await.imported.expect("copied again on A");
    assert_eq!((third.tasks_copied, third.tasks_skipped), (0, 3));
    assert_eq!(
        (
            third.columns_copied,
            third.types_copied,
            third.people_copied
        ),
        (0, 0, 0)
    );
    b.sync().await;
    a.sync().await;
    assert_converged(&a, &b);

    assert_eq!(a.all_task_ids(), local_ids);
    assert_eq!(b.all_task_ids(), local_ids);
    assert_eq!(server_task_ids(&a).await, local_ids);
    let names = a.column_names();
    assert_eq!(names.len(), 6, "{names:?}");
    assert_eq!(names.iter().filter(|n| *n == "Review").count(), 1);
    assert_eq!(a.people().len(), 1);
}
