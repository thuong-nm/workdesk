//! Profiles, sign-in and sync: the orchestration behind the account commands (`docs/ipc.md` → Account & sync,
//! `docs/sync-protocol.md` → Client rules). Plain Rust — events leave through an injected callback and the browser is
//! opened through another — so all of it is unit-tested with a temporary data folder, a `MemoryCredentialStore` and a
//! mock server (`profiles/tests.rs`).
//!
//! [`Profiles`] owns the data folder, the current [`Profile`], the open [`Store`] of the active database (the board
//! commands' connection, swapped on sign-in and sign-out), the [`ApiClient`] of the profile's server, the running
//! [`SyncScheduler`], the cancel token of a Google sign-in waiting for the browser, and a sign-in waiting for the
//! "copy this computer's data?" answer.
//!
//! Switching database always goes: stop the scheduler and wait for it → create / open the target database → write
//! `profile.json` → swap the store → start the engine (accounts) → `workdesk://profile-changed`. One account's rows
//! therefore never meet another account's token, and the MCP server — which follows `profile.json` and never creates
//! an account database — never finds `active_user_id` naming a database that does not exist yet. The change watcher
//! takes a new baseline whenever the store is swapped ([`Db::data_version`]), so the switch itself is not reported
//! as an outside change.
//!
//! Projects (`docs/ipc.md` → Projects; `profiles/projects.rs`): membership actions are server calls made with the
//! session's client, then a sync. [`Db`] keeps the projects and invitations as last reported to the UI; the change
//! watcher calls [`Profiles::notice_outside_change`] on every outside write (a sync, the MCP server), which sends
//! `workdesk://projects-changed` when they differ.
//!
//! Nothing here makes local work wait for the network: the board commands only use [`Db`], startup never calls the
//! server, sync runs in the background, and ending a session (sign-out, a cancelled or abandoned sign-in) signs out
//! on this device at once and ends the session on the server in the background ([`ApiClient::sign_out_detached`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinHandle;
use workdesk_core::account::{
    normalize_server_url, ApiClient, ApiError, CancellationToken, ClientOptions, CredentialStore,
    MemoryCredentialStore, User, DEFAULT_SERVER_URL, GOOGLE_SIGN_IN_TIMEOUT,
};
use workdesk_core::profile::{DataDir, Profile};
use workdesk_core::sync::{
    self, BoxFuture, LocalSummary, ProjectList, PullResponse, PushResponse, SchedulerConfig,
    ServerProject, SyncEngine, SyncRecord, SyncScheduler, SyncState, SyncStatus, SyncTransport,
    TransportError,
};
use workdesk_core::Store;

use crate::error::{CmdError, CmdResult};

/// Event: the app switched database (no payload).
pub const PROFILE_CHANGED_EVENT: &str = "workdesk://profile-changed";
/// Event: the sync status changed (payload [`SyncStatus`]).
pub const SYNC_STATUS_EVENT: &str = "workdesk://sync-status";
/// Event: the projects or the invitations to this account changed after a sync or another process's write (payload
/// [`ProjectsState`]).
pub const PROJECTS_CHANGED_EVENT: &str = "workdesk://projects-changed";

/// How long `account_providers` waits for a server (the Settings field asks while the user types).
const PROVIDERS_TIMEOUT: Duration = Duration::from_secs(10);

/// What the app tells the UI (the Tauri layer turns these into events).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    /// `workdesk://profile-changed`.
    ProfileChanged,
    /// `workdesk://sync-status`.
    SyncStatus(SyncStatus),
    /// `workdesk://projects-changed`.
    ProjectsChanged(ProjectsState),
}

impl AppEvent {
    /// The event name the UI listens to.
    pub fn name(&self) -> &'static str {
        match self {
            AppEvent::ProfileChanged => PROFILE_CHANGED_EVENT,
            AppEvent::SyncStatus(_) => SYNC_STATUS_EVENT,
            AppEvent::ProjectsChanged(_) => PROJECTS_CHANGED_EVENT,
        }
    }
}

/// Sends an [`AppEvent`] to the UI.
pub type Emit = Arc<dyn Fn(AppEvent) + Send + Sync>;
/// Opens a URL in the system browser.
pub type OpenBrowser = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

// ------------------------------------------------------------------------------------------- IPC models

/// `AccountUser` of `docs/ipc.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUser {
    pub id: String,
    pub email: String,
    pub name: String,
    /// The account's picture (`data:` URL, "" = none; D121).
    pub avatar: String,
    /// The picture is one the account uploaded, not its Google picture.
    pub avatar_custom: bool,
}

impl From<&User> for AccountUser {
    fn from(u: &User) -> Self {
        AccountUser {
            id: u.id.clone(),
            email: u.email.clone(),
            name: u.name.clone(),
            avatar: u.avatar.clone(),
            avatar_custom: u.avatar_custom,
        }
    }
}

/// Which database the app shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileKind {
    Local,
    Account,
}

/// `AccountStatus` of `docs/ipc.md`. `signed_in` is true while an account's database is active — also when its
/// session has to be renewed (then the sync status is `signedOut` and the UI offers "Sign in again").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountStatus {
    pub signed_in: bool,
    pub user: Option<AccountUser>,
    pub server_url: String,
    pub profile: ProfileKind,
    pub remember_sign_in: bool,
}

/// `SignInResult` of `docs/ipc.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SignInResult {
    SignedIn {
        status: AccountStatus,
    },
    /// First sign-in of this account on this device and the local profile has data: ask, then
    /// [`Profiles::finish_sign_in`].
    AskImport {
        user: AccountUser,
        #[serde(rename = "localSummary")]
        local_summary: LocalSummary,
    },
}

// ------------------------------------------------------------------------------------------- options

/// What [`Profiles`] needs from its host.
pub struct Options {
    /// Where the refresh token is kept (the OS keychain, or memory when there is none).
    pub creds: Arc<dyn CredentialStore>,
    /// Whether `creds` survives a restart (`rememberSignIn`).
    pub remember_sign_in: bool,
    pub emit: Emit,
    pub open_browser: OpenBrowser,
    /// Sent to the server with a new sign-in (informational).
    pub device_name: String,
    /// The runtime the scheduler and the status forwarding run on.
    pub runtime: tokio::runtime::Handle,
    pub client: ClientOptions,
    pub scheduler: SchedulerConfig,
    /// How long a Google sign-in waits for the browser.
    pub sign_in_timeout: Duration,
}

impl Options {
    /// The usual timings.
    pub fn new(
        creds: Arc<dyn CredentialStore>,
        remember_sign_in: bool,
        emit: Emit,
        open_browser: OpenBrowser,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Options {
            creds,
            remember_sign_in,
            emit,
            open_browser,
            device_name: device_name(),
            runtime,
            client: ClientOptions::default(),
            scheduler: SchedulerConfig::default(),
            sign_in_timeout: GOOGLE_SIGN_IN_TIMEOUT,
        }
    }
}

/// This computer's name as the server shows it next to the session ("Workdesk desktop" when the system has none).
pub fn device_name() -> String {
    let name: String = hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    match name.trim() {
        "" => "Workdesk desktop".into(),
        n => n.to_string(),
    }
}

// ------------------------------------------------------------------------------------------- database slot

/// The app's connection to the active database, shared by the board commands and the change watcher. It is
/// replaced (never changed in place) when the profile changes; `generation` counts the replacements.
pub struct Db {
    slot: Mutex<DbSlot>,
}

struct DbSlot {
    /// A failure to open is kept and reported by every command, so the UI can show it instead of a blank window.
    store: Result<Store, String>,
    path: Option<PathBuf>,
    generation: u64,
    /// The projects and invitations as last read on this connection (taken when it was opened), to tell the UI when
    /// another connection changed them ([`Db::projects_changed`]).
    projects: Option<ProjectsState>,
}

impl Db {
    fn new(store: Result<Store, String>, path: Option<PathBuf>) -> Db {
        let projects = store.as_ref().ok().and_then(ProjectsState::read);
        Db {
            slot: Mutex::new(DbSlot {
                store,
                path,
                generation: 0,
                projects,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, DbSlot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f` with the store.
    pub fn with<T>(&self, f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>) -> CmdResult<T> {
        let mut slot = self.lock();
        match slot.store.as_mut() {
            Ok(store) => Ok(f(store)?),
            Err(e) => Err(CmdError::new("storage", e.clone())),
        }
    }

    /// Runs `f` with the store when it is an account database; the local profile gets `needs_account` (it has no
    /// projects).
    pub fn with_account<T>(
        &self,
        f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>,
    ) -> CmdResult<T> {
        let mut slot = self.lock();
        match slot.store.as_mut() {
            Ok(store) if store.account_workspace_id()?.is_none() => Err(needs_account()),
            Ok(store) => Ok(f(store)?),
            Err(e) => Err(CmdError::new("storage", e.clone())),
        }
    }

    /// The projects and invitations when they differ from the last reading on this connection (the first one was
    /// taken when it was opened); `None` when nothing changed.
    pub fn projects_changed(&self) -> Option<ProjectsState> {
        let mut slot = self.lock();
        let now = ProjectsState::read(slot.store.as_ref().ok()?)?;
        if slot.projects.as_ref() == Some(&now) {
            return None;
        }
        slot.projects = Some(now.clone());
        Some(now)
    }

    /// The file of the active database.
    pub fn path(&self) -> Option<PathBuf> {
        self.lock().path.clone()
    }

    /// Whether the slot holds a working connection to `path`.
    fn is_open_at(&self, path: &Path) -> bool {
        let slot = self.lock();
        slot.store.is_ok() && slot.path.as_deref() == Some(path)
    }

    /// `(generation, PRAGMA data_version)`. A new generation is another connection (another database): its
    /// `data_version` is a new baseline, not a change.
    pub fn data_version(&self) -> Option<(u64, i64)> {
        let slot = self.lock();
        let version = slot.store.as_ref().ok()?.data_version().ok()?;
        Some((slot.generation, version))
    }

    fn replace(&self, store: Result<Store, String>, path: PathBuf) {
        let mut slot = self.lock();
        slot.projects = store.as_ref().ok().and_then(ProjectsState::read);
        slot.store = store;
        slot.path = Some(path);
        slot.generation += 1;
    }
}

/// The error of a project command in the local profile.
pub fn needs_account() -> CmdError {
    CmdError::new(
        "needs_account",
        "Projects need a Workdesk account: a project lives on the sync server so it can be shared. Sign in first.",
    )
}

fn open_error(e: &workdesk_core::Error, path: &Path) -> String {
    let msg = format!("{e} ({})", path.display());
    tracing::error!("can't open the database: {msg}");
    msg
}

// ------------------------------------------------------------------------------------------- sync status

/// The current [`SyncStatus`] and who may change it. Each scheduler's forwarder publishes under its own generation;
/// starting a new generation silences the old forwarder at once (a stopped scheduler's late updates never reach the
/// UI after a switch).
#[derive(Clone)]
struct StatusHub {
    slot: Arc<Mutex<(u64, SyncStatus)>>,
    emit: Emit,
}

impl StatusHub {
    fn new(emit: Emit) -> Self {
        StatusHub {
            slot: Arc::new(Mutex::new((0, SyncStatus::disabled()))),
            emit,
        }
    }

    fn lock(&self) -> MutexGuard<'_, (u64, SyncStatus)> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn current(&self) -> SyncStatus {
        self.lock().1.clone()
    }

    fn next_generation(&self) -> u64 {
        let mut slot = self.lock();
        slot.0 += 1;
        slot.0
    }

    /// Publishes `status` when `generation` is still the current one; `false` when it was superseded.
    fn publish(&self, generation: u64, status: SyncStatus) -> bool {
        let mut slot = self.lock();
        if slot.0 != generation {
            return false;
        }
        slot.1 = status.clone();
        // Emitted under the lock so two publishers can't reorder their events.
        (self.emit)(AppEvent::SyncStatus(status));
        true
    }

    /// A status of the app's own (no scheduler): a new generation.
    fn set(&self, status: SyncStatus) {
        let mut slot = self.lock();
        slot.0 += 1;
        slot.1 = status.clone();
        (self.emit)(AppEvent::SyncStatus(status));
    }
}

fn status_with_error(state: SyncState, message: String, code: &str) -> SyncStatus {
    SyncStatus {
        state,
        last_error: Some(message),
        last_error_code: Some(code.to_string()),
        ..SyncStatus::default()
    }
}

// ------------------------------------------------------------------------------------------- transport

/// The account session as one sync engine sees it. A session started by a sign-in in this run is known to belong
/// to the engine's account; a refresh token found in the keychain at startup is checked first (`GET /v1/auth/me`,
/// on the first push or pull, in the background): one left behind by an abandoned sign-in could belong to another
/// account. A mismatch signs out on this device and stops syncing (`signedOut`) before any row is sent.
struct AccountTransport {
    client: Arc<ApiClient>,
    workspace_id: String,
    verified: AtomicBool,
}

impl AccountTransport {
    async fn verify(&self) -> Result<(), TransportError> {
        if self.verified.load(Ordering::Acquire) {
            return Ok(());
        }
        let user = self.client.me().await.map_err(TransportError::from)?;
        if user.workspace_id.trim() != self.workspace_id {
            tracing::warn!(
                "the stored sign-in belongs to another account; signed out on this device"
            );
            if let Err(e) = self.client.sign_out_local() {
                tracing::warn!("{e}");
            }
            return Err(TransportError::SignedOut);
        }
        self.verified.store(true, Ordering::Release);
        Ok(())
    }
}

impl SyncTransport for AccountTransport {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async move {
            self.verify().await?;
            SyncTransport::push(self.client.as_ref(), records).await
        })
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        Box::pin(async move {
            self.verify().await?;
            SyncTransport::pull(self.client.as_ref(), workspace, since, limit).await
        })
    }

    fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
        Box::pin(async move {
            self.verify().await?;
            SyncTransport::projects(self.client.as_ref()).await
        })
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
        Box::pin(async move {
            self.verify().await?;
            SyncTransport::register_project(self.client.as_ref(), id, name).await
        })
    }

    fn delete_project<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<(), TransportError>> {
        Box::pin(async move {
            self.verify().await?;
            SyncTransport::delete_project(self.client.as_ref(), id).await
        })
    }

    fn user(&self) -> Option<User> {
        self.client.user()
    }
}

// ------------------------------------------------------------------------------------------- profiles

struct Running {
    scheduler: SyncScheduler,
    forward: JoinHandle<()>,
}

/// Everything that changes together; operations that switch profile hold this lock from start to end.
struct Inner {
    profile: Profile,
    /// `None` only when no HTTP client could be built (then sync is unavailable; local use is not affected).
    client: Option<Arc<ApiClient>>,
    sync: Option<Running>,
    /// Signed in with Google, waiting for [`Profiles::finish_sign_in`]: the local profile has data and this account
    /// has no database on this device yet.
    pending: Option<User>,
    /// The active account as the server described it at sign-in (for its name); `None` after a restart.
    user: Option<User>,
    /// The local database's device id (sent with a sign-in).
    device_id: Option<String>,
}

/// The active profile, its database, the account session and the sync scheduler (see the module docs).
pub struct Profiles {
    data: Result<DataDir, String>,
    creds: Arc<dyn CredentialStore>,
    remember_sign_in: bool,
    emit: Emit,
    open_browser: OpenBrowser,
    device_name: String,
    runtime: tokio::runtime::Handle,
    client_options: ClientOptions,
    scheduler_config: SchedulerConfig,
    sign_in_timeout: Duration,
    db: Db,
    status: StatusHub,
    /// The Google sign-in waiting for the browser: (attempt number, its cancel token).
    waiting: Mutex<Option<(u64, CancellationToken)>>,
    attempts: AtomicU64,
    inner: tokio::sync::Mutex<Inner>,
}

/// What startup found on disk.
struct Startup {
    profile: Profile,
    store: Result<Store, String>,
    path: PathBuf,
    /// The account database's workspace when the account profile is active and its database opened.
    account_workspace: Option<String>,
}

/// Opens the database `profile.json` selects. An account whose database is missing falls back to the local profile
/// (and `active_user_id` is reset, so the MCP server follows).
fn open_startup_database(data: &DataDir) -> Startup {
    let mut profile = data.load_profile();
    if profile.active_account().is_some() {
        let path = data.db_path_for(&profile);
        if path.exists() {
            match Store::open(&path) {
                Ok(store) => match store.account_workspace_id() {
                    Ok(Some(ws)) => {
                        tracing::info!(path = %path.display(), "account database open");
                        return Startup {
                            profile,
                            store: Ok(store),
                            path,
                            account_workspace: Some(ws),
                        };
                    }
                    Ok(None) => tracing::warn!(
                        path = %path.display(),
                        "the active account's file is not an account database; using the local profile"
                    ),
                    Err(e) => {
                        return Startup {
                            profile,
                            store: Err(open_error(&e, &path)),
                            path,
                            account_workspace: None,
                        }
                    }
                },
                // The account's data exists but can't be opened now: show that, not another database.
                Err(e) => {
                    return Startup {
                        profile,
                        store: Err(open_error(&e, &path)),
                        path,
                        account_workspace: None,
                    }
                }
            }
        } else {
            tracing::warn!(
                path = %path.display(),
                "the active account's database is missing; using the local profile"
            );
        }
        profile.active_user_id = None;
        profile.email = None;
        if let Err(e) = data.save_profile(&profile) {
            tracing::warn!("can't update the profile file: {e}");
        }
    }
    let path = data.local_db_path().to_path_buf();
    let store = Store::open(&path).map_err(|e| open_error(&e, &path));
    if store.is_ok() {
        tracing::info!(path = %path.display(), "database open");
    }
    Startup {
        profile,
        store,
        path,
        account_workspace: None,
    }
}

impl Profiles {
    /// Startup in the real data folder (`$WORKDESK_DB`'s folder, else the OS data folder).
    pub fn open(options: Options) -> Profiles {
        Self::open_in(
            workdesk_core::profile::DataDir::resolve().map_err(|e| e.to_string()),
            options,
        )
    }

    /// Startup: loads `profile.json`, opens the active database and reconciles the stored sign-in with it. Never
    /// calls the server; an account with a stored sign-in starts syncing in the background.
    pub fn open_in(data: Result<DataDir, String>, options: Options) -> Profiles {
        let startup = match &data {
            Ok(d) => open_startup_database(d),
            Err(e) => {
                let msg = format!("Can't find the folder for Workdesk's data: {e}");
                tracing::error!("{msg}");
                Startup {
                    profile: Profile::default(),
                    store: Err(msg),
                    path: PathBuf::new(),
                    account_workspace: None,
                }
            }
        };
        let Options {
            creds,
            remember_sign_in,
            emit,
            open_browser,
            device_name,
            runtime,
            client: client_options,
            scheduler,
            sign_in_timeout,
        } = options;
        let client = new_client(&startup.profile.server_url, &creds, &client_options)
            .or_else(|e| {
                tracing::warn!(
                    "the profile's server address can't be used ({e}); using the default"
                );
                new_client(DEFAULT_SERVER_URL, &creds, &client_options)
            })
            .map_err(|e| tracing::error!("sync is unavailable: {e}"))
            .ok();
        let path = (!startup.path.as_os_str().is_empty()).then(|| startup.path.clone());
        let profiles = Profiles {
            data,
            creds,
            remember_sign_in,
            status: StatusHub::new(emit.clone()),
            emit,
            open_browser,
            device_name,
            runtime,
            client_options,
            scheduler_config: scheduler,
            sign_in_timeout,
            db: Db::new(startup.store, path),
            waiting: Mutex::new(None),
            attempts: AtomicU64::new(0),
            inner: tokio::sync::Mutex::new(Inner {
                profile: startup.profile,
                client,
                sync: None,
                pending: None,
                user: None,
                device_id: None,
            }),
        };
        {
            let mut inner = profiles
                .inner
                .try_lock()
                .expect("nobody else holds the new state");
            profiles.reconcile_startup(&mut inner, startup.account_workspace, &startup.path);
        }
        profiles
    }

    /// The stored sign-in against the active profile (`docs/sync-protocol.md` → Profiles and files).
    fn reconcile_startup(&self, inner: &mut Inner, workspace: Option<String>, path: &Path) {
        let signed_in = inner.client.as_ref().is_some_and(|c| c.is_signed_in());
        match (inner.profile.active_account(), workspace) {
            (Some(_), Some(ws)) if signed_in => {
                if let Err(e) = self.start_sync(inner, path, &ws, false) {
                    self.status
                        .set(status_with_error(SyncState::Error, e.message, &e.code));
                }
            }
            // No session (no keychain after a restart, or the session ended): stay on the account, ask to sign in.
            (Some(_), Some(_)) => self.status.set(self.signed_out_status()),
            (Some(_), None) => self.status.set(status_with_error(
                SyncState::Error,
                "This account's data can't be opened, so it isn't synced.".into(),
                "storage",
            )),
            (None, _) => {
                if signed_in {
                    // A sign-in whose "copy this computer's data?" question was never answered (the app quit).
                    tracing::info!("forgetting a sign-in that was never finished");
                    if let Some(Err(e)) = inner.client.as_ref().map(|c| c.sign_out_local()) {
                        tracing::warn!("{e}");
                    }
                }
                self.status.set(SyncStatus::disabled());
            }
        }
    }

    // ------------------------------------------------------------------------------------- accessors

    /// The active database's connection.
    pub fn db(&self) -> &Db {
        &self.db
    }

    fn data(&self) -> CmdResult<&DataDir> {
        self.data
            .as_ref()
            .map_err(|e| CmdError::new("storage", e.clone()))
    }

    fn waiting_lock(&self) -> MutexGuard<'_, Option<(u64, CancellationToken)>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn new_client(&self, url: &str) -> CmdResult<Arc<ApiClient>> {
        Ok(new_client(url, &self.creds, &self.client_options)?)
    }

    /// The sync status (`disabled` on the local profile).
    pub fn sync_status(&self) -> SyncStatus {
        self.status.current()
    }

    pub async fn account_status(&self) -> AccountStatus {
        let inner = self.inner.lock().await;
        self.account_status_of(&inner)
    }

    fn account_status_of(&self, inner: &Inner) -> AccountStatus {
        let client_url = inner.client.as_ref().map(|c| c.server_url().to_string());
        match inner.profile.active_account() {
            Some(id) => {
                let user = match &inner.user {
                    Some(u) if u.id.eq_ignore_ascii_case(&id) => AccountUser::from(u),
                    _ => AccountUser {
                        id,
                        email: inner.profile.email.clone().unwrap_or_default(),
                        name: String::new(),
                        avatar: String::new(),
                        avatar_custom: false,
                    },
                };
                AccountStatus {
                    signed_in: true,
                    user: Some(user),
                    server_url: inner.profile.server_url.clone(),
                    profile: ProfileKind::Account,
                    remember_sign_in: self.remember_sign_in,
                }
            }
            None => AccountStatus {
                signed_in: false,
                user: None,
                server_url: client_url.unwrap_or_else(|| inner.profile.server_url.clone()),
                profile: ProfileKind::Local,
                remember_sign_in: self.remember_sign_in,
            },
        }
    }

    /// The status of an account whose session is gone: pending changes and the last sync time still show.
    fn signed_out_status(&self) -> SyncStatus {
        let (pending, last_sync_at) = self
            .db
            .with(|s| Ok((sync::pending_changes(s)?, sync::last_sync_at(s)?)))
            .unwrap_or_default();
        SyncStatus {
            state: SyncState::SignedOut,
            last_sync_at,
            pending,
            last_error: Some("Sign in again to keep syncing.".into()),
            last_error_code: Some("signed_out".into()),
        }
    }

    /// The status while no scheduler runs.
    fn idle_status(&self, inner: &Inner) -> SyncStatus {
        if inner.profile.active_account().is_some() {
            self.signed_out_status()
        } else {
            SyncStatus::disabled()
        }
    }

    // ------------------------------------------------------------------------------------- sync

    /// Starts the engine and scheduler for the account database at `path` (bound to `workspace_id`) and forwards
    /// its status. `verified`: the session is known to be this account's (a sign-in in this run).
    fn start_sync(
        &self,
        inner: &mut Inner,
        path: &Path,
        workspace_id: &str,
        verified: bool,
    ) -> CmdResult<()> {
        let client = inner
            .client
            .clone()
            .ok_or_else(|| CmdError::new("server", "Sync is not available on this computer."))?;
        let transport = Arc::new(AccountTransport {
            client,
            workspace_id: workspace_id.trim().to_string(),
            verified: AtomicBool::new(verified),
        });
        let engine = SyncEngine::new(path, workspace_id, transport)?
            .with_local_db(self.data()?.local_db_path());
        let scheduler = SyncScheduler::start_on(
            &self.runtime,
            Arc::new(engine),
            self.scheduler_config.clone(),
        );
        let generation = self.status.next_generation();
        self.status.publish(generation, scheduler.status());
        let mut updates = scheduler.subscribe();
        let hub = self.status.clone();
        let forward = self.runtime.spawn(async move {
            loop {
                let status = updates.borrow_and_update().clone();
                if !hub.publish(generation, status) || updates.changed().await.is_err() {
                    break;
                }
            }
        });
        inner.sync = Some(Running { scheduler, forward });
        Ok(())
    }

    /// Stops the scheduler and waits for it (a running cycle gets a short grace period).
    async fn stop_sync(&self, inner: &mut Inner) {
        if let Some(running) = inner.sync.take() {
            // From now on this scheduler's updates are ignored.
            self.status.next_generation();
            running.scheduler.stop().await;
            running.forward.abort();
        }
    }

    /// Stops syncing and waits for it (tests; the app just exits — every sync step is atomic).
    #[cfg(test)]
    pub async fn shutdown(&self) {
        let mut inner = self.inner.lock().await;
        self.stop_sync(&mut inner).await;
    }

    /// `account_set_avatar` / `account_remove_avatar` (D121): uploads the account's picture (a `data:` URL, checked by
    /// the server), or with `None` goes back to its Google picture. The server writes it into the account's person on
    /// every project; the sync asked for here brings that to the boards.
    pub async fn set_avatar(&self, avatar: Option<&str>) -> CmdResult<AccountStatus> {
        let client = {
            let inner = self.inner.lock().await;
            if inner.profile.active_account().is_none() {
                return Err(CmdError::new(
                    "needs_account",
                    "Sign in to Workdesk to have a picture: it shows on your tasks in the projects you share.",
                ));
            }
            inner
                .client
                .clone()
                .filter(|c| c.is_signed_in())
                .ok_or_else(|| {
                    CmdError::new(
                        "auth",
                        "Sign in again to change your picture: the sign-in has ended.",
                    )
                })?
        };
        let user = client.set_avatar(avatar).await.map_err(|e| {
            let code = match &e {
                ApiError::Validation { .. } => "invalid",
                other => other.category(),
            };
            CmdError::new(code, e.to_string())
        })?;
        tracing::info!(custom = user.avatar_custom, "changed the account's picture");
        {
            let mut inner = self.inner.lock().await;
            inner.user = Some(user);
        }
        self.sync_now().await;
        Ok(self.account_status().await)
    }

    /// "Sync now": a cycle as soon as possible (nothing when no account syncs).
    pub async fn sync_now(&self) {
        let inner = self.inner.lock().await;
        if let Some(running) = &inner.sync {
            running.scheduler.sync_now();
        }
    }

    // ------------------------------------------------------------------------------------- local profile

    /// Runs `f` on the local database: the app's connection when the local profile is active, else a connection
    /// of its own. Callers hold the `inner` lock, so the store can't be swapped meanwhile.
    fn with_local<T>(
        &self,
        f: impl FnOnce(&mut Store) -> workdesk_core::Result<T>,
    ) -> CmdResult<T> {
        let local = self.data()?.local_db_path().to_path_buf();
        if self.db.path().as_deref() == Some(local.as_path()) {
            return self.db.with(f);
        }
        let mut store = Store::open(&local)?;
        Ok(f(&mut store)?)
    }

    /// Settings of this computer rather than of a profile (running in the background, system notifications), kept in
    /// the local database's `app_settings` whatever profile is active. Read at start-up on a connection of its own,
    /// without the profile lock: a sign-in or a stopping sync may hold that, and the window must not wait for them.
    pub fn device_settings_now(&self, keys: &[&str]) -> CmdResult<Vec<Option<String>>> {
        let local = self.data()?.local_db_path().to_path_buf();
        let store = Store::open(&local)?;
        keys.iter()
            .map(|key| Ok(workdesk_core::settings::get(&store, key)?))
            .collect()
    }

    /// Stores one of the [`Self::device_settings_now`] the same way, on a connection of its own (at start-up, and just
    /// before an update restarts Workdesk).
    pub fn set_device_setting_now(&self, key: &str, value: &str) -> CmdResult<()> {
        let local = self.data()?.local_db_path().to_path_buf();
        let mut store = Store::open(&local)?;
        Ok(workdesk_core::settings::set(&mut store, key, value)?)
    }

    /// Stores one of the [`Self::device_settings_now`].
    pub async fn set_device_setting(&self, key: &str, value: &str) -> CmdResult<()> {
        let _inner = self.inner.lock().await;
        self.with_local(|s| workdesk_core::settings::set(s, key, value))
    }

    fn device_id(&self, inner: &mut Inner) -> String {
        if let Some(id) = &inner.device_id {
            return id.clone();
        }
        match self.with_local(|s| sync::state::device_id(s)) {
            Ok(id) if !id.is_empty() => {
                inner.device_id = Some(id.clone());
                id
            }
            Ok(_) => String::new(),
            Err(e) => {
                tracing::warn!("can't read the device id: {}", e.message);
                String::new()
            }
        }
    }

    // ------------------------------------------------------------------------------------- sign-in

    /// `account_providers`: what `server_url` offers (`["google"]` or `[]`). Touches no state.
    pub async fn providers(&self, server_url: &str) -> CmdResult<Vec<String>> {
        let mut options = self.client_options.clone();
        options.timeout = options.timeout.min(PROVIDERS_TIMEOUT);
        let client =
            ApiClient::with_options(server_url, Arc::new(MemoryCredentialStore::new()), options)?;
        Ok(client.providers().await?)
    }

    /// `account_sign_in_google`: opens the browser at the server, waits for Google (cancellable), then switches to
    /// the account's database — or asks whether to copy the local data first ([`SignInResult::AskImport`]).
    pub async fn sign_in_google(&self, server_url: &str) -> CmdResult<SignInResult> {
        let url = normalize_server_url(server_url)?;
        let (client, cancel, attempt, device_id) = {
            let mut inner = self.inner.lock().await;
            if self.waiting_lock().is_some() {
                return Err(CmdError::new(
                    "invalid",
                    "A sign-in is already open in your browser. Finish it or cancel it first.",
                ));
            }
            // A sign-in still waiting for the "copy?" answer is replaced by this one.
            if inner.pending.take().is_some() {
                self.end_session(&inner);
            }
            let running = inner
                .sync
                .as_ref()
                .is_some_and(|r| !r.scheduler.is_finished());
            let signed_in = inner.client.as_ref().is_some_and(|c| c.is_signed_in());
            if signed_in && running {
                return Err(CmdError::new(
                    "invalid",
                    "You are already signed in. Sign out first to use another account.",
                ));
            }
            // Nothing may sync while a new session arrives in the client.
            if inner.sync.is_some() {
                self.stop_sync(&mut inner).await;
                self.status.set(self.idle_status(&inner));
            }
            if signed_in {
                // A session nobody uses (sync stopped on an error, or left by an unfinished sign-in).
                if let Some(Err(e)) = inner.client.as_ref().map(|c| c.sign_out_local()) {
                    tracing::warn!("{e}");
                }
            }
            let client = match inner.client.clone() {
                Some(c) if c.server_url() == url => c,
                _ => {
                    let c = self.new_client(&url)?;
                    if c.is_signed_in() {
                        // A stale session of that server from an earlier run.
                        c.sign_out_local()?;
                    }
                    inner.client = Some(c.clone());
                    c
                }
            };
            let device_id = self.device_id(&mut inner);
            let cancel = CancellationToken::new();
            let attempt = self.attempts.fetch_add(1, Ordering::Relaxed) + 1;
            *self.waiting_lock() = Some((attempt, cancel.clone()));
            (client, cancel, attempt, device_id)
        };

        let open = self.open_browser.clone();
        let result = client
            .sign_in_with_google(
                move |u: &str| open(u),
                &device_id,
                &self.device_name,
                self.sign_in_timeout,
                &cancel,
            )
            .await;
        {
            let mut waiting = self.waiting_lock();
            if waiting.as_ref().is_some_and(|(a, _)| *a == attempt) {
                *waiting = None;
            }
        }
        let session = result?;

        let mut inner = self.inner.lock().await;
        let current = inner
            .client
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &client));
        if cancel.is_cancelled() || !current || !client.is_signed_in() {
            // Cancelled (or signed out) while the browser was finishing: this session is not kept.
            if current && client.is_signed_in() {
                self.end_session(&inner);
            }
            return Err(ApiError::Cancelled.into());
        }
        tracing::info!("signed in");
        self.after_google(&mut inner, session.user).await
    }

    /// Google said yes for `user`: switch to its database when this device has one (no question), ask about the local
    /// data when there is some, else create the account database and switch.
    async fn after_google(&self, inner: &mut Inner, user: User) -> CmdResult<SignInResult> {
        let path = match self.data()?.account_db_path(&user.id) {
            Ok(p) if !user.workspace_id.trim().is_empty() => p,
            _ => {
                self.abandon_session(inner);
                return Err(CmdError::new(
                    "server",
                    "The sync server sent an account Workdesk can't use.",
                ));
            }
        };
        if !path.exists() {
            let summary = match self.with_local(|s| sync::local_summary(s)) {
                Ok(s) => s,
                Err(e) => {
                    self.abandon_session(inner);
                    return Err(e);
                }
            };
            if summary.has_data() {
                if inner.profile.active_account().is_none() {
                    // So a restart that finds this session unanswered can forget it (`reconcile_startup`).
                    if let Some(c) = &inner.client {
                        inner.profile.server_url = c.server_url().to_string();
                        if let Err(e) = self.data()?.save_profile(&inner.profile) {
                            tracing::warn!("can't update the profile file: {e}");
                        }
                    }
                }
                let asked = AccountUser::from(&user);
                inner.pending = Some(user);
                return Ok(SignInResult::AskImport {
                    user: asked,
                    local_summary: summary,
                });
            }
        }
        self.switch_to_account(inner, &user, None).await?;
        Ok(SignInResult::SignedIn {
            status: self.account_status_of(inner),
        })
    }

    /// `account_finish_sign_in`: the answer to [`SignInResult::AskImport`]. Creates the account database (marked
    /// for a copy of the local data after its first pull when `import_local`) and switches to it.
    pub async fn finish_sign_in(&self, import_local: bool) -> CmdResult<AccountStatus> {
        let mut inner = self.inner.lock().await;
        let Some(user) = inner.pending.take() else {
            return Err(CmdError::new(
                "invalid",
                "No sign-in is waiting for this answer. Sign in again.",
            ));
        };
        if !inner.client.as_ref().is_some_and(|c| c.is_signed_in()) {
            return Err(CmdError::new(
                "auth",
                "The sign-in has ended. Sign in again.",
            ));
        }
        let created = self
            .data()
            .and_then(|d| Ok(d.account_db_path(&user.id)?))
            .and_then(|path| {
                let mut store = Store::open_account(&path, &user.workspace_id)?;
                if import_local {
                    sync::set_pending_import(&mut store, true)?;
                }
                Ok(store)
            });
        let store = match created {
            Ok(s) => s,
            Err(e) => {
                self.abandon_session(&mut inner);
                return Err(e);
            }
        };
        self.switch_to_account(&mut inner, &user, Some(store))
            .await?;
        Ok(self.account_status_of(&inner))
    }

    /// `account_cancel_sign_in`: cancels a sign-in waiting for the browser, or drops one waiting for the "copy?"
    /// answer (its session is ended on the server, best effort).
    pub async fn cancel_sign_in(&self) {
        if let Some((_, cancel)) = self.waiting_lock().as_ref() {
            cancel.cancel();
            return;
        }
        let mut inner = self.inner.lock().await;
        if inner.pending.take().is_some() {
            self.end_session(&inner);
        }
    }

    /// Switches to `user`'s account database (opened as `store`, or created / opened here), in the order of the
    /// module docs. Fails without switching when the database or `profile.json` can't be written; the new session
    /// is then ended so it doesn't linger.
    async fn switch_to_account(
        &self,
        inner: &mut Inner,
        user: &User,
        store: Option<Store>,
    ) -> CmdResult<()> {
        self.stop_sync(inner).await;
        let prepared = (|| -> CmdResult<(PathBuf, Store, Profile)> {
            let data = self.data()?;
            let path = data.account_db_path(&user.id)?;
            let store = match store {
                Some(s) => s,
                None => Store::open_account(&path, &user.workspace_id)?,
            };
            let server_url = inner.client.as_ref().map_or_else(
                || inner.profile.server_url.clone(),
                |c| c.server_url().to_string(),
            );
            let profile = Profile {
                active_user_id: Some(user.id.clone()),
                server_url,
                email: Some(user.email.clone()),
            };
            // Only now that the database exists may profile.json name it.
            data.save_profile(&profile)?;
            Ok((path, store, profile))
        })();
        let (path, store, profile) = match prepared {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("can't switch to the account: {}", e.message);
                self.abandon_session(inner);
                return Err(e);
            }
        };
        inner.profile = profile;
        inner.user = Some(user.clone());
        let changed = !self.db.is_open_at(&path);
        if changed {
            self.db.replace(Ok(store), path.clone());
        } else {
            // Signing in again to the active account: keep the app's connection (and what the UI shows).
            drop(store);
        }
        if let Err(e) = self.start_sync(inner, &path, &user.workspace_id, true) {
            tracing::error!("can't start syncing: {}", e.message);
            self.status
                .set(status_with_error(SyncState::Error, e.message, &e.code));
        }
        if changed {
            (self.emit)(AppEvent::ProfileChanged);
        }
        Ok(())
    }

    /// `account_sign_out`: stops syncing, signs out on this device, goes back to the local profile and returns — it
    /// never waits for the server: the session is ended there in the background (best effort, so offline works).
    /// The account's database stays on disk; signing in again reopens it.
    pub async fn sign_out(&self) -> CmdResult<AccountStatus> {
        if let Some((_, cancel)) = self.waiting_lock().take() {
            cancel.cancel();
        }
        let mut inner = self.inner.lock().await;
        inner.pending = None;
        self.stop_sync(&mut inner).await;
        self.end_session(&inner);
        let data = self.data()?;
        let local = data.local_db_path().to_path_buf();
        let changed = !self.db.is_open_at(&local);
        let store = changed.then(|| Store::open(&local).map_err(|e| open_error(&e, &local)));
        let profile = Profile {
            active_user_id: None,
            email: None,
            server_url: inner.profile.server_url.clone(),
        };
        if let Err(e) = data.save_profile(&profile) {
            tracing::error!("signed out, but can't update the profile file: {e}");
        }
        inner.profile = profile;
        inner.user = None;
        if let Some(store) = store {
            self.db.replace(store, local);
        }
        self.status.set(SyncStatus::disabled());
        if changed {
            (self.emit)(AppEvent::ProfileChanged);
        }
        tracing::info!("signed out");
        Ok(self.account_status_of(&inner))
    }

    /// Signs the current client out on this device at once and ends its session on the server in the background
    /// (best effort, bounded by the client's `logout_timeout`; it only uses the tokens of this session, so a sign-in
    /// made meanwhile is not affected). Quitting before it finished leaves at most a server session that expires.
    fn end_session(&self, inner: &Inner) {
        if let Some(client) = &inner.client {
            self.runtime.spawn(client.sign_out_detached());
        }
    }

    /// A new session that won't be used (the switch failed): end it and show the current profile's status.
    fn abandon_session(&self, inner: &mut Inner) {
        inner.pending = None;
        self.end_session(inner);
        self.status.set(self.idle_status(inner));
    }
}

fn new_client(
    url: &str,
    creds: &Arc<dyn CredentialStore>,
    options: &ClientOptions,
) -> Result<Arc<ApiClient>, ApiError> {
    ApiClient::with_options(url, creds.clone(), options.clone()).map(Arc::new)
}

mod projects;
pub use projects::{ProjectsState, SentInvite};

#[cfg(test)]
mod tests;
