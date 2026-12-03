//! The background scheduler (`docs/sync-protocol.md` → Scheduler) with shortened timings.

mod support;

use std::sync::Arc;
use std::time::Duration;

use support::{device, wait_until, Device, FakeServer};
use workdesk_core::board::{self, NewTask};
use workdesk_core::sync::{
    SchedulerConfig, SyncEngine, SyncScheduler, SyncState, SyncStatus, TransportError,
};
use workdesk_core::Store;

const WAIT: Duration = Duration::from_secs(5);

fn fast() -> SchedulerConfig {
    SchedulerConfig {
        debounce: Duration::from_millis(150),
        interval: Duration::from_secs(60),
        shared_interval: Duration::from_secs(60),
        poll: Duration::from_millis(20),
        min_backoff: Duration::from_millis(50),
        max_backoff: Duration::from_millis(400),
        stop_grace: Duration::from_secs(1),
    }
}

fn engine(server: &Arc<FakeServer>, dev: &Device) -> Arc<SyncEngine> {
    Arc::new(SyncEngine::new(&dev.path, &server.workspace_id, server.transport()).unwrap())
}

async fn wait_for(sched: &SyncScheduler, what: impl Fn(&SyncStatus) -> bool) -> SyncStatus {
    let mut rx = sched.subscribe();
    let found = tokio::time::timeout(WAIT, async {
        loop {
            let s = rx.borrow_and_update().clone();
            if what(&s) {
                return s;
            }
            if rx.changed().await.is_err() {
                return rx.borrow().clone();
            }
        }
    })
    .await;
    match found {
        Ok(s) if what(&s) => s,
        _ => panic!("status never matched; last: {:?}", sched.status()),
    }
}

fn task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn syncs_at_start_and_after_a_change_made_by_another_connection() {
    let server = FakeServer::new();
    let dev = device(&server);
    let sched = SyncScheduler::start(engine(&server, &dev), fast());
    let s = wait_for(&sched, |s| {
        s.state == SyncState::Idle && s.last_sync_at.is_some()
    })
    .await;
    assert_eq!(s.pending, 0);
    assert_eq!(
        server.live("board_columns").len(),
        5,
        "the first cycle ran at start"
    );

    // The MCP server (its own connection) creates a task: noticed through data_version, synced after the debounce.
    let mut mcp = Store::open(&dev.path).unwrap();
    let t = board::create_task(&mut mcp, None, task("Created by Claude")).unwrap();
    assert!(
        wait_until(WAIT, || server.record("board_tasks", &t.id).is_some()).await,
        "the change was never pushed"
    );
    let s = wait_for(&sched, |s| s.state == SyncState::Idle && s.pending == 0).await;
    assert!(s.last_error.is_none());

    // So does a change made through the app's connection.
    let mut app = Store::open_account(&dev.path, &server.workspace_id).unwrap();
    let t2 = board::create_task(&mut app, None, task("Created in the app")).unwrap();
    assert!(wait_until(WAIT, || server.record("board_tasks", &t2.id).is_some()).await);
    sched.stop().await;
    assert!(sched.is_finished());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_backs_off_and_local_work_goes_on() {
    let server = FakeServer::new();
    let mut dev = device(&server);
    let sched = SyncScheduler::start(engine(&server, &dev), fast());
    wait_for(&sched, |s| {
        s.state == SyncState::Idle && s.last_sync_at.is_some()
    })
    .await;

    server.state().offline = true;
    let t = board::create_task(&mut dev.app, None, task("Written offline")).unwrap();
    let s = wait_for(&sched, |s| s.state == SyncState::Offline).await;
    assert_eq!(s.last_error_code.as_deref(), Some("offline"));
    assert!(s
        .last_error
        .unwrap()
        .contains("Can't reach the sync server"));
    // Local work is never blocked.
    board::create_task(&mut dev.app, None, task("Also offline")).unwrap();
    wait_for(&sched, |s| s.pending >= 2).await;

    // Retries back off: far fewer calls than one per poll or per debounce.
    let before = server.calls();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let retries = server.calls() - before;
    assert!((1..=10).contains(&retries), "{retries} retries in 1.2 s");
    assert_eq!(sched.status().state, SyncState::Offline);

    server.state().offline = false;
    sched.sync_now();
    let s = wait_for(&sched, |s| s.state == SyncState::Idle && s.pending == 0).await;
    assert!(s.last_error.is_none() && s.last_error_code.is_none());
    assert!(server.record("board_tasks", &t.id).is_some());
    sched.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_errors_are_retried() {
    let server = FakeServer::new();
    let dev = device(&server);
    server.state().fail_with = Some(TransportError::Server {
        status: 500,
        code: "internal".into(),
        message: "Something went wrong on the server.".into(),
    });
    let sched = SyncScheduler::start(engine(&server, &dev), fast());
    let s = wait_for(&sched, |s| s.state == SyncState::Error).await;
    assert_eq!(s.last_error_code.as_deref(), Some("server"));
    server.state().fail_with = None;
    wait_for(&sched, |s| {
        s.state == SyncState::Idle && s.last_sync_at.is_some()
    })
    .await;
    assert!(!sched.is_finished());
    sched.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_out_stops_the_scheduler() {
    let server = FakeServer::new();
    let dev = device(&server);
    server.state().signed_out = true;
    let sched = SyncScheduler::start(engine(&server, &dev), fast());
    let s = wait_for(&sched, |s| s.state == SyncState::SignedOut).await;
    assert_eq!(s.last_error_code.as_deref(), Some("signed_out"));
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["state"], "signedOut");
    assert!(wait_until(WAIT, || sched.is_finished()).await);
    let calls = server.calls();
    sched.sync_now();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(server.calls(), calls, "no more requests after a sign-out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_outdated_protocol_stops_the_scheduler() {
    let server = FakeServer::new();
    let dev = device(&server);
    server.state().fail_with = Some(TransportError::UnsupportedProtocol);
    let sched = SyncScheduler::start(engine(&server, &dev), fast());
    let s = wait_for(&sched, |s| s.state == SyncState::Error).await;
    assert_eq!(s.last_error_code.as_deref(), Some("unsupported_protocol"));
    assert_eq!(
        s.last_error.as_deref(),
        Some("Update Workdesk to keep syncing.")
    );
    assert!(wait_until(WAIT, || sched.is_finished()).await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_database_of_another_account_stops_the_scheduler() {
    let server = FakeServer::new();
    let dev = device(&server);
    let wrong = Arc::new(
        SyncEngine::new(
            &dev.path,
            &uuid::Uuid::now_v7().to_string(),
            server.transport(),
        )
        .unwrap(),
    );
    let sched = SyncScheduler::start(wrong, fast());
    let s = wait_for(&sched, |s| s.state == SyncState::Error).await;
    assert_eq!(s.last_error_code.as_deref(), Some("wrong_account"));
    assert!(wait_until(WAIT, || sched.is_finished()).await);
    assert_eq!(server.calls(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_waits_for_a_running_cycle_then_gives_up() {
    // A slow cycle finishes within the grace period.
    let server = FakeServer::new();
    let dev = device(&server);
    server.state().delay = Duration::from_millis(200);
    let eng = engine(&server, &dev);
    let sched = SyncScheduler::start(eng.clone(), fast());
    wait_for(&sched, |s| s.state == SyncState::Syncing).await;
    sched.stop().await;
    assert!(sched.is_finished());
    assert!(eng.last_sync_at().unwrap().is_some(), "the cycle completed");

    // One that takes too long is abandoned after the grace period.
    let server = FakeServer::new();
    let dev = device(&server);
    server.state().delay = Duration::from_secs(30);
    let config = SchedulerConfig {
        stop_grace: Duration::from_millis(100),
        ..fast()
    };
    let sched = SyncScheduler::start(engine(&server, &dev), config);
    wait_for(&sched, |s| s.state == SyncState::Syncing).await;
    let started = std::time::Instant::now();
    sched.stop().await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(sched.is_finished());
}
