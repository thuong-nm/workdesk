//! Working through a server outage: local edits keep working, a sync fails as "offline" without losing anything,
//! and everything goes through once the server is back (a new server process on the same database and URL).

use workdesk_core::board::{self, NewTask, TaskPatch};

use crate::support::{assert_converged, two_machines, Cloud, GoogleUser, Import};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edits_made_while_the_server_is_down_sync_once_it_is_back() {
    let Some(mut cloud) = Cloud::start().await else {
        return;
    };
    let ada = GoogleUser::new("ada");
    let (mut a, mut b) = two_machines(&cloud, &ada).await;
    let mut ids = Vec::new();
    for title in ["Rename me", "Trash me", "B renames me"] {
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
    let [t1, t2, t4] = <[String; 3]>::try_from(ids).unwrap();
    a.sync().await;
    b.sync().await;

    cloud.stop().await;

    // Local work goes on while the server is down.
    let t3 = board::create_task(
        a.store(),
        None,
        NewTask {
            title: "Written offline".into(),
            assignees: vec!["An".into()],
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
            title: Some("Renamed offline".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(a.store(), None, &t2).unwrap();
    board::update_task(
        b.store(),
        None,
        &t4,
        TaskPatch {
            title: Some("Renamed offline on B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (board_a, pending_a) = (a.board(), a.pending());
    let (board_b, pending_b) = (b.board(), b.pending());
    assert!(pending_a >= 4 && pending_b >= 1, "{pending_a} {pending_b}");
    for _ in 0..2 {
        let err = a.try_sync().await.unwrap_err();
        assert_eq!(err.code(), "offline", "{err}");
        let err = b.try_sync().await.unwrap_err();
        assert_eq!(err.code(), "offline", "{err}");
    }
    assert_eq!(a.board(), board_a, "a failed sync changes nothing");
    assert_eq!(a.pending(), pending_a);
    assert_eq!(b.board(), board_b);
    assert_eq!(b.pending(), pending_b);

    // The server is back.
    cloud.start_again(true).await;
    a.sync().await;
    b.sync().await;
    a.sync().await;
    assert_converged(&a, &b);
    assert_eq!(b.task(&t3).title, "Written offline");
    assert_eq!(b.task(&t1).title, "Renamed offline");
    assert!(b.task(&t2).deleted);
    assert_eq!(a.task(&t4).title, "Renamed offline on B");

    // Restarted with a new signing key: the access tokens the clients hold are refused, they refresh and go on.
    cloud.stop().await;
    cloud.start_again(false).await;
    board::update_task(
        a.store(),
        None,
        &t3,
        TaskPatch {
            description: Some("After the key change".into()),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(b.task(&t3).description, "After the key change");
    assert_converged(&a, &b);

    // Signing out while the server is down still signs out; signing in again later carries on.
    cloud.stop().await;
    board::update_task(
        b.store(),
        None,
        &t3,
        TaskPatch {
            title: Some("Edited on B just before an offline sign-out".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sign_out().await;
    assert!(!b.client.is_signed_in());
    cloud.start_again(true).await;
    assert!(!b.sign_in(&cloud, &ada, Import::Yes).await.asked_to_import);
    b.sync().await;
    a.sync().await;
    assert_eq!(
        a.task(&t3).title,
        "Edited on B just before an offline sign-out"
    );
    assert_converged(&a, &b);
}
