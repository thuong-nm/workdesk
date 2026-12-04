//! The server's notification feed through the sync engine (`docs/sync-protocol.md` → Notifications, DECISIONS
//! D115): events are fetched after each cycle's pull into the bell's General tab, announced once, never as history.

mod support;

use support::{device, FakeServer};
use workdesk_core::notifications::{self, NotificationKind};
use workdesk_core::sync::state::NOTIFICATIONS_CURSOR;

#[tokio::test]
async fn an_event_arrives_with_the_next_cycle_and_is_announced_once() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    assert_eq!(a.state(NOTIFICATIONS_CURSOR).as_deref(), Some("0"));

    let seq = server.notify_assigned("p1", "t1", "Fix login", "An");
    let report = a.sync().await;
    assert_eq!(report.notifications_added, 1);
    assert_eq!(a.state(NOTIFICATIONS_CURSOR), Some(seq.to_string()));

    let listed = notifications::list(&a.app).unwrap();
    assert_eq!(listed.len(), 1);
    let n = &listed[0];
    assert_eq!(n.kind, NotificationKind::TaskAssigned);
    assert_eq!(
        (n.task_title.as_str(), n.actor_name.as_str()),
        ("Fix login", "An")
    );
    assert!(!n.read);

    let announced = notifications::claim_unannounced(&mut a.app).unwrap();
    assert_eq!(announced.len(), 1);
    assert!(notifications::claim_unannounced(&mut a.app)
        .unwrap()
        .is_empty());

    // Fetched again from the cursor: nothing new.
    assert_eq!(a.sync().await.notifications_added, 0);
    assert_eq!(server.state().notification_log.last(), Some(&seq));
}

#[tokio::test]
async fn the_first_fetch_is_history_not_news() {
    let server = FakeServer::new();
    server.notify_assigned("p1", "t1", "Fix login", "An");
    let mut a = device(&server);
    assert_eq!(a.sync().await.notifications_added, 1);
    assert!(
        notifications::claim_unannounced(&mut a.app)
            .unwrap()
            .is_empty(),
        "a new device announces nothing it found waiting"
    );
    assert!(
        !notifications::list(&a.app).unwrap()[0].read,
        "a recent one is still new in the bell"
    );
}

#[tokio::test]
async fn an_idle_cycle_writes_nothing() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    a.sync().await;
    let before = a.app.data_version().unwrap();
    a.sync().await;
    assert_eq!(
        a.app.data_version().unwrap(),
        before,
        "an empty feed must not make the app reload"
    );
}

#[tokio::test]
async fn long_feeds_are_fetched_page_by_page() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    server.state().notification_page = Some(2);
    for i in 0..5 {
        server.notify_assigned("p1", &format!("t{i}"), "Task", "An");
    }
    assert_eq!(a.sync().await.notifications_added, 5);
    assert_eq!(notifications::list(&a.app).unwrap().len(), 5);
}

#[tokio::test]
async fn a_long_history_is_never_announced_even_over_several_cycles() {
    let server = FakeServer::new();
    server.state().notification_page = Some(2);
    for i in 0..13 {
        server.notify_assigned("p1", &format!("t{i}"), "Task", "An");
    }
    let mut a = device(&server);
    // Five pages per cycle: the history takes two cycles.
    assert_eq!(a.sync().await.notifications_added, 10);
    assert_eq!(a.sync().await.notifications_added, 3);
    assert!(
        notifications::claim_unannounced(&mut a.app)
            .unwrap()
            .is_empty(),
        "every page of the history is history"
    );

    // News after that is announced.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    server.notify_assigned("p1", "t-new", "New", "An");
    a.sync().await;
    assert_eq!(
        notifications::claim_unannounced(&mut a.app).unwrap().len(),
        1
    );
}
