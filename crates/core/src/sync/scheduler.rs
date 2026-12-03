//! Runs the sync engine in the background (`docs/sync-protocol.md` → Scheduler).
//!
//! A tokio task owned by a [`SyncScheduler`] runs a cycle at start, a few seconds after the last local change,
//! every minute (every 15 seconds while the database holds a project with another member) and on
//! [`SyncScheduler::sync_now`]. Local changes — from the app's connection and from the MCP
//! server alike — are noticed by polling `PRAGMA data_version` on the engine's own connection. Network and server
//! errors back off exponentially with jitter; a lost session, an outdated protocol or a database of another
//! account stop the scheduler. The current [`SyncStatus`] is published on a `watch` channel.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::engine::SyncEngine;
use super::transport::TransportError;
use crate::Error;

/// Timings of the scheduler (the defaults are the contract's; tests shorten them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerConfig {
    /// Quiet period after the last local change before syncing.
    pub debounce: Duration,
    /// Periodic sync.
    pub interval: Duration,
    /// Periodic sync while the database holds a project with another member (a teammate's change shows up soon).
    pub shared_interval: Duration,
    /// How often `PRAGMA data_version` is checked for local changes.
    pub poll: Duration,
    /// First retry delay after a network or server error.
    pub min_backoff: Duration,
    /// Cap of the exponential backoff.
    pub max_backoff: Duration,
    /// How long [`SyncScheduler::stop`] waits for a running cycle before abandoning it.
    pub stop_grace: Duration,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            debounce: Duration::from_secs(3),
            interval: Duration::from_secs(60),
            shared_interval: Duration::from_secs(15),
            poll: Duration::from_secs(1),
            min_backoff: Duration::from_secs(2),
            max_backoff: Duration::from_secs(300),
            stop_grace: Duration::from_secs(2),
        }
    }
}

/// `SyncState` of `docs/ipc.md` → Account & sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncState {
    /// Nobody is signed in (no scheduler running).
    #[default]
    Disabled,
    Idle,
    Syncing,
    /// The server can't be reached; retrying with backoff.
    Offline,
    /// The last cycle failed (or syncing stopped: see `last_error_code`).
    Error,
    /// The session is gone: sign in again.
    SignedOut,
}

/// `SyncStatus` of `docs/ipc.md` → Account & sync (camelCase JSON). Never contains a token.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub state: SyncState,
    /// ms epoch of the last successful sync.
    pub last_sync_at: Option<i64>,
    /// Local changes not pushed yet.
    pub pending: u64,
    /// A readable sentence.
    pub last_error: Option<String>,
    /// `offline`, `server`, `signed_out`, `unsupported_protocol`, `wrong_account`, `storage`, …
    pub last_error_code: Option<String>,
}

impl SyncStatus {
    /// The status shown while nobody is signed in.
    pub fn disabled() -> Self {
        Self::default()
    }
}

enum Command {
    SyncNow,
    Stop,
}

/// Owner of the background sync task. Dropping it stops the task (without waiting).
pub struct SyncScheduler {
    cmd: mpsc::UnboundedSender<Command>,
    status: watch::Receiver<SyncStatus>,
    engine: Arc<SyncEngine>,
    task: Mutex<Option<JoinHandle<()>>>,
    stop_grace: Duration,
}

impl std::fmt::Debug for SyncScheduler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncScheduler")
            .field("status", &*self.status.borrow())
            .finish_non_exhaustive()
    }
}

impl SyncScheduler {
    /// Starts the scheduler on the current tokio runtime (panics outside one; see [`Self::start_on`]).
    pub fn start(engine: Arc<SyncEngine>, config: SchedulerConfig) -> Self {
        Self::start_on(&tokio::runtime::Handle::current(), engine, config)
    }

    /// Starts the scheduler on `runtime`. The first cycle runs at once.
    pub fn start_on(
        runtime: &tokio::runtime::Handle,
        engine: Arc<SyncEngine>,
        config: SchedulerConfig,
    ) -> Self {
        let initial = SyncStatus {
            state: SyncState::Idle,
            ..Default::default()
        };
        let (status_tx, status_rx) = watch::channel(initial.clone());
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let stop_grace = config.stop_grace;
        let worker = Worker {
            engine: engine.clone(),
            config,
            attempt: 0,
            status: initial,
            status_tx,
            cmd_rx,
        };
        let task = runtime.spawn(worker.run());
        Self {
            cmd: cmd_tx,
            status: status_rx,
            engine,
            task: Mutex::new(Some(task)),
            stop_grace,
        }
    }

    /// Runs a cycle as soon as possible (skipping any backoff wait).
    pub fn sync_now(&self) {
        let _ = self.cmd.send(Command::SyncNow);
    }

    /// Status updates (the app forwards them as `workdesk://sync-status`).
    pub fn subscribe(&self) -> watch::Receiver<SyncStatus> {
        self.status.clone()
    }

    /// The current status.
    pub fn status(&self) -> SyncStatus {
        self.status.borrow().clone()
    }

    pub fn engine(&self) -> &Arc<SyncEngine> {
        &self.engine
    }

    /// Whether the background task has ended (stopped, or gave up: signed out, unsupported protocol, wrong
    /// account).
    pub fn is_finished(&self) -> bool {
        self.task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_none_or(JoinHandle::is_finished)
    }

    /// Stops the task and waits for it. A running cycle gets `stop_grace` to finish; after that it is abandoned
    /// (safe: every local step is an atomic transaction and pushes are idempotent).
    pub async fn stop(&self) {
        let _ = self.cmd.send(Command::Stop);
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut t) = task {
            if tokio::time::timeout(self.stop_grace, &mut t).await.is_err() {
                t.abort();
                let _ = t.await;
            }
        }
    }
}

impl Drop for SyncScheduler {
    fn drop(&mut self) {
        let _ = self.cmd.send(Command::Stop);
    }
}

/// How the scheduler reacts to a failed cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reaction {
    /// Retry with backoff in this state.
    Retry(SyncState),
    /// Stop syncing in this state.
    Stop(SyncState),
}

fn react(e: &Error) -> Reaction {
    match e {
        Error::Sync(TransportError::Offline(_)) => Reaction::Retry(SyncState::Offline),
        Error::Sync(TransportError::Server { .. }) => Reaction::Retry(SyncState::Error),
        Error::Sync(TransportError::SignedOut) => Reaction::Stop(SyncState::SignedOut),
        Error::Sync(TransportError::UnsupportedProtocol) | Error::WrongAccount { .. } => {
            Reaction::Stop(SyncState::Error)
        }
        _ => Reaction::Retry(SyncState::Error),
    }
}

/// A random number in `0..=max` (jitter; no need for a crypto-grade source).
fn random_up_to(max: u64) -> u64 {
    use std::hash::{BuildHasher, Hasher};
    if max == 0 {
        return 0;
    }
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish() % (max + 1)
}

/// The delay before retry number `attempt` (0-based): `min · 2^attempt` capped at `max`, then jittered into
/// `[half, full]`.
fn backoff_delay(config: &SchedulerConfig, attempt: u32) -> Duration {
    let full = config
        .min_backoff
        .saturating_mul(1u32 << attempt.min(20))
        .min(config.max_backoff);
    let half = full / 2;
    half + Duration::from_millis(random_up_to(
        (full - half).as_millis().min(u128::from(u64::MAX)) as u64,
    ))
}

struct Worker {
    engine: Arc<SyncEngine>,
    config: SchedulerConfig,
    attempt: u32,
    status: SyncStatus,
    status_tx: watch::Sender<SyncStatus>,
    cmd_rx: mpsc::UnboundedReceiver<Command>,
}

impl Worker {
    fn publish(&self) {
        self.status_tx.send_if_modified(|s| {
            if *s == self.status {
                false
            } else {
                *s = self.status.clone();
                true
            }
        });
    }

    async fn refresh_counts(&mut self) {
        let engine = self.engine.clone();
        let res = tokio::task::spawn_blocking(move || {
            Ok::<_, Error>((engine.pending_changes()?, engine.last_sync_at()?))
        })
        .await;
        match res {
            Ok(Ok((pending, last))) => {
                self.status.pending = pending;
                self.status.last_sync_at = last;
            }
            Ok(Err(e)) => tracing::warn!("can't read the sync status: {e}"),
            Err(e) => tracing::warn!("can't read the sync status: {e}"),
        }
    }

    /// Runs one cycle; returns when the next automatic one is due, or `None` to stop.
    async fn run_cycle(&mut self) -> Option<Instant> {
        self.status.state = SyncState::Syncing;
        self.publish();
        let res = self.engine.sync_once().await;
        let next = match res {
            Ok(report) => {
                self.attempt = 0;
                self.status.state = SyncState::Idle;
                self.status.last_error = None;
                self.status.last_error_code = None;
                let interval = if report.shared {
                    self.config.shared_interval
                } else {
                    self.config.interval
                };
                Some(Instant::now() + interval)
            }
            Err(e) => {
                tracing::info!(code = e.code(), "sync failed: {e}");
                self.status.last_error = Some(e.to_string());
                self.status.last_error_code = Some(e.code().to_string());
                match react(&e) {
                    Reaction::Retry(state) => {
                        self.status.state = state;
                        let delay = backoff_delay(&self.config, self.attempt);
                        self.attempt = self.attempt.saturating_add(1);
                        Some(Instant::now() + delay)
                    }
                    Reaction::Stop(state) => {
                        self.status.state = state;
                        None
                    }
                }
            }
        };
        self.refresh_counts().await;
        self.publish();
        next
    }

    async fn run(mut self) {
        let mut data_version = self.engine.try_data_version();
        let mut next_sync: Option<Instant> = Some(Instant::now());
        let mut debounce_at: Option<Instant> = None;
        let mut poll = tokio::time::interval(self.config.poll);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        self.refresh_counts().await;
        self.publish();
        loop {
            let wake = [next_sync, debounce_at].into_iter().flatten().min();
            let sleep = async move {
                match wake {
                    Some(t) => tokio::time::sleep_until(t).await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                cmd = self.cmd_rx.recv() => match cmd {
                    None | Some(Command::Stop) => break,
                    Some(Command::SyncNow) => {
                        self.attempt = 0;
                        next_sync = Some(Instant::now());
                    }
                },
                _ = poll.tick() => {
                    let Some(v) = self.engine.try_data_version() else { continue };
                    if data_version.is_some_and(|old| old != v) {
                        debounce_at = Some(Instant::now() + self.config.debounce);
                        self.refresh_counts().await;
                        self.publish();
                    }
                    data_version = Some(v);
                },
                _ = sleep => {
                    let now = Instant::now();
                    if debounce_at.is_some_and(|t| t <= now) {
                        debounce_at = None;
                        // While offline or failing, keep the backoff schedule.
                        if self.status.state == SyncState::Idle {
                            next_sync = Some(now);
                        }
                    }
                    if next_sync.is_some_and(|t| t <= now) {
                        next_sync = self.run_cycle().await;
                        if next_sync.is_none() {
                            break;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serializes_like_the_ipc_contract() {
        let s = SyncStatus {
            state: SyncState::SignedOut,
            last_sync_at: Some(5),
            pending: 2,
            last_error: Some("You were signed out. Sign in again to keep syncing.".into()),
            last_error_code: Some("signed_out".into()),
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            serde_json::json!({
                "state": "signedOut",
                "lastSyncAt": 5,
                "pending": 2,
                "lastError": "You were signed out. Sign in again to keep syncing.",
                "lastErrorCode": "signed_out"
            })
        );
        let d = serde_json::to_value(SyncStatus::disabled()).unwrap();
        assert_eq!(
            d,
            serde_json::json!({"state": "disabled", "lastSyncAt": null, "pending": 0, "lastError": null,
                               "lastErrorCode": null})
        );
        for (state, name) in [
            (SyncState::Idle, "idle"),
            (SyncState::Syncing, "syncing"),
            (SyncState::Offline, "offline"),
            (SyncState::Error, "error"),
        ] {
            assert_eq!(serde_json::to_value(state).unwrap(), name);
        }
    }

    #[test]
    fn backoff_grows_to_the_cap_with_jitter() {
        let c = SchedulerConfig::default();
        for attempt in 0..30 {
            let full = Duration::from_secs(2)
                .saturating_mul(1 << attempt.min(20))
                .min(Duration::from_secs(300));
            let d = backoff_delay(&c, attempt);
            assert!(d >= full / 2 && d <= full, "attempt {attempt}: {d:?}");
        }
        assert!(backoff_delay(&c, 0) <= Duration::from_secs(2));
        assert!(backoff_delay(&c, 12) >= Duration::from_secs(150));
    }

    #[test]
    fn errors_map_to_states() {
        assert_eq!(
            react(&Error::Sync(TransportError::Offline("x".into()))),
            Reaction::Retry(SyncState::Offline)
        );
        assert_eq!(
            react(&Error::Sync(TransportError::Server {
                status: 500,
                code: "internal".into(),
                message: "x".into()
            })),
            Reaction::Retry(SyncState::Error)
        );
        assert_eq!(
            react(&Error::Sync(TransportError::SignedOut)),
            Reaction::Stop(SyncState::SignedOut)
        );
        assert_eq!(
            react(&Error::Sync(TransportError::UnsupportedProtocol)),
            Reaction::Stop(SyncState::Error)
        );
        assert_eq!(
            react(&Error::WrongAccount {
                expected: "a".into(),
                found: "b".into()
            }),
            Reaction::Stop(SyncState::Error)
        );
    }
}
