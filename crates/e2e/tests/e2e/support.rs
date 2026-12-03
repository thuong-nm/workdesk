//! The pieces every scenario uses:
//!
//! - [`Cloud`]: the real sync server (in-process, real port, its own PostgreSQL database) with the fake Google, which
//!   can be stopped and started again at the same URL;
//! - [`Machine`]: one computer running Workdesk: its own data folder (local `workdesk.db`, `accounts/<user id>/…`,
//!   `profile.json`), its own credential store and [`ApiClient`], and the steps the desktop app takes per the
//!   contract (`docs/sync-protocol.md` → Client rules): sign in (Google through the fake, the account database
//!   created before `profile.json` names it, the import question), sync, sign out; and what it shows of one
//!   project ([`ProjectBoard`]);
//! - [`two_people`] and [`share_project`]: two accounts on two machines, and a board one of them shares with the
//!   other (create, register, invite by email, join);
//! - [`Mcp`]: the real MCP server as a child process on a machine's data folder;
//! - [`Gate`]: holds a machine's pushes so a test can interleave two machines' sync cycles exactly.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::watch;
use workdesk_core::account::{
    ApiClient, CancellationToken, CredentialStore, MemoryCredentialStore, User,
};
use workdesk_core::board::{self, Column, Field, Person, Task, TaskFilter, TaskType, TaskUpdate};
use workdesk_core::notes::{self, Note, NoteFilter};
use workdesk_core::profile::{DataDir, Profile};
use workdesk_core::projects::{self, Invitation, Invite, Member, Project};
use workdesk_core::sync::{
    self, BoxFuture, LocalSummary, PullResponse, PushResponse, Role, SyncEngine, SyncRecord,
    SyncReport, SyncTransport, TransportError,
};
use workdesk_core::Store;
use workdesk_server::test_support::{spawn_at, spawn_with, test_database, FakeGoogle, TestServer};

/// How long the fake browser may take to come back to the app.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------------------------------------------
// The server side
// ---------------------------------------------------------------------------------------------------------------

/// A Google account that can sign in through the fake Google.
#[derive(Debug, Clone)]
pub struct GoogleUser {
    pub subject: String,
    pub email: String,
    pub name: String,
}

impl GoogleUser {
    /// A new, unique Google account (`label` only makes failures readable).
    pub fn new(label: &str) -> GoogleUser {
        let n = uuid::Uuid::new_v4().simple().to_string();
        GoogleUser {
            subject: format!("sub-{label}-{n}"),
            email: format!("{label}-{n}@example.com"),
            name: format!("{label} Tester"),
        }
    }
}

/// The sync server with Google sign-in (the fake), on its own throwaway PostgreSQL database.
pub struct Cloud {
    pub google: FakeGoogle,
    database_url: String,
    server: Option<TestServer>,
    addr: SocketAddr,
    /// `http://127.0.0.1:<port>`: stays the same across [`Cloud::stop`] / [`Cloud::start_again`].
    pub url: String,
    jwt_secret: Vec<u8>,
}

impl Cloud {
    /// `None` when no PostgreSQL is available (the caller returns: the test is skipped, see `test_database`).
    pub async fn start() -> Option<Cloud> {
        let database_url = test_database().await?;
        let google = FakeGoogle::start().await;
        let google_config = google.config();
        let server = spawn_with(&database_url, move |c| c.google = Some(google_config)).await;
        Some(Cloud {
            addr: server.addr,
            url: server.base_url.clone(),
            jwt_secret: server.state.config.jwt_secret.clone(),
            database_url,
            google,
            server: Some(server),
        })
    }

    /// Stops the server (the port refuses connections until [`Cloud::start_again`]).
    pub async fn stop(&mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
    }

    /// A new server process on the same database and address (a restart). `same_secret`: keep the JWT secret, so
    /// access tokens issued before stay valid; otherwise they are rejected and the clients must refresh.
    pub async fn start_again(&mut self, same_secret: bool) {
        assert!(self.server.is_none(), "stop the server first");
        let google_config = self.google.config();
        let secret = same_secret.then(|| self.jwt_secret.clone());
        let server = spawn_at(self.addr, &self.database_url, move |c| {
            c.google = Some(google_config);
            if let Some(secret) = secret {
                c.jwt_secret = secret;
            }
        })
        .await;
        assert_eq!(server.base_url, self.url);
        self.jwt_secret = server.state.config.jwt_secret.clone();
        self.server = Some(server);
    }
}

/// Every record the server holds for the client's account (`GET /v1/sync/pull` from 0, all pages).
pub async fn pull_all(client: &ApiClient) -> Vec<SyncRecord> {
    pull_all_in(client, None).await
}

/// Every record the server holds for one workspace the client's account can read (`GET /v1/sync/pull?workspace=`
/// from 0, all pages): `None` = its personal workspace, else a project it is a member of.
pub async fn pull_all_in(client: &ApiClient, workspace: Option<&str>) -> Vec<SyncRecord> {
    let mut since = 0;
    let mut out = Vec::new();
    loop {
        let page = client
            .pull_workspace(workspace, since, 500)
            .await
            .unwrap_or_else(|e| panic!("pull {workspace:?}: {e}"));
        out.extend(page.records);
        if !page.has_more {
            break;
        }
        assert!(page.next_seq > since, "the pull cursor must move");
        since = page.next_seq;
    }
    out
}

/// The server's record of `entity` with this id, if any.
pub fn record<'a>(records: &'a [SyncRecord], entity: &str, id: &str) -> Option<&'a SyncRecord> {
    records.iter().find(|r| r.entity == entity && r.id == id)
}

/// Ids of the server's live (not purged, not trashed) records of `entity`, sorted.
pub fn live_ids(records: &[SyncRecord], entity: &str) -> Vec<String> {
    let mut ids: Vec<String> = records
        .iter()
        .filter(|r| r.entity == entity && r.data.is_some() && !r.deleted)
        .map(|r| r.id.clone())
        .collect();
    ids.sort();
    ids
}

// ---------------------------------------------------------------------------------------------------------------
// The client side
// ---------------------------------------------------------------------------------------------------------------

/// What the user answers when the app asks whether to copy the local data into the account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Import {
    Yes,
    No,
}

/// What a sign-in did.
#[derive(Debug, Clone)]
pub struct SignIn {
    pub user: User,
    /// The app asked whether to copy the local data (first sign-in of this account here, local data present).
    pub asked_to_import: bool,
    pub local: LocalSummary,
}

/// The signed-in part of a machine.
struct Account {
    user: User,
    db: PathBuf,
    engine: Arc<SyncEngine>,
}

/// Everything the app shows (the UI's and Claude's view: the board and the notes), for comparing two machines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    pub columns: Vec<Column>,
    pub types: Vec<TaskType>,
    pub people: Vec<Person>,
    pub tasks: Vec<Task>,
    pub trash: Vec<Task>,
    pub notes: Vec<Note>,
    pub note_trash: Vec<Note>,
}

/// One project's board as a member's app shows it (the board API with that project named), for comparing two
/// machines: its name, members and pending invitations, columns, types, people, tasks, trash, custom fields (deleted
/// ones included) and every task's updates (trash included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectBoard {
    pub name: String,
    pub members: Vec<Member>,
    pub invites: Vec<Invite>,
    pub columns: Vec<Column>,
    pub types: Vec<TaskType>,
    pub people: Vec<Person>,
    pub tasks: Vec<Task>,
    pub trash: Vec<Task>,
    pub fields: Vec<Field>,
    /// `(task id, its live updates, newest first)` for every task of `tasks`, then of `trash`.
    pub updates: Vec<(String, Vec<TaskUpdate>)>,
}

/// One computer running Workdesk.
pub struct Machine {
    pub name: String,
    pub data: DataDir,
    creds: Arc<MemoryCredentialStore>,
    pub client: Arc<ApiClient>,
    /// The app's own connection to the active database.
    store: Store,
    account: Option<Account>,
    /// Last: removed after every connection above is closed.
    _dir: tempfile::TempDir,
}

fn browser_client() -> reqwest::Client {
    // reqwest is built without a default TLS provider in this workspace (see crates/core/Cargo.toml).
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("browser client")
}

/// `open_browser` for the sign-in: a browser that follows the redirects start → fake Google → callback → the app's
/// loopback listener, like the system browser would.
fn fake_browser() -> impl FnOnce(&str) -> Result<(), String> + Send {
    |url: &str| {
        let url = url.to_string();
        tokio::spawn(async move {
            match browser_client().get(url).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let _ = resp.text().await;
                    assert!(status.is_success(), "the browser ended on HTTP {status}");
                }
                Err(e) => panic!("the browser failed: {e}"),
            }
        });
        Ok(())
    }
}

impl Machine {
    /// A fresh computer: Workdesk started once (the local profile seeded), nobody signed in.
    pub fn new(name: &str, cloud: &Cloud) -> Machine {
        Machine::with_data(name, cloud, |_| {})
    }

    /// Like [`Machine::new`], with `prepare` filling the data folder before Workdesk first starts (e.g. a copy of
    /// another machine's local database).
    pub fn with_data(name: &str, cloud: &Cloud, prepare: impl FnOnce(&Path)) -> Machine {
        let dir = tempfile::tempdir().expect("temp dir");
        prepare(dir.path());
        let data = DataDir::new(dir.path());
        let creds = Arc::new(MemoryCredentialStore::new());
        let client = Arc::new(ApiClient::new(&cloud.url, creds.clone()).expect("api client"));
        let store = Store::open(&data.active_db_path()).expect("open the local database");
        Machine {
            name: name.to_string(),
            data,
            creds,
            client,
            store,
            account: None,
            _dir: dir,
        }
    }

    /// The app's connection to the active database (the board API takes it).
    pub fn store(&mut self) -> &mut Store {
        &mut self.store
    }

    /// Whether this machine's credential store (the keychain stand-in) holds a refresh token for the server.
    pub fn has_refresh_token(&self) -> bool {
        self.creds
            .get(self.client.credential_key())
            .expect("credential store")
            .is_some()
    }

    /// The signed-in account.
    pub fn user(&self) -> &User {
        &self.account.as_ref().expect("signed in").user
    }

    /// The device id of the active database (the `device_id` of the rows this machine writes there).
    pub fn device_id(&self) -> String {
        sync::state::device_id(&self.store).expect("device id")
    }

    /// The signed-in account's database file.
    pub fn account_db(&self) -> PathBuf {
        self.account.as_ref().expect("signed in").db.clone()
    }

    /// The local profile's database file.
    pub fn local_db(&self) -> PathBuf {
        self.data.local_db_path().to_path_buf()
    }

    /// Signs in with Google as `who`, the way the app does (`docs/sync-protocol.md` → Profiles and files, Account
    /// databases, Copying local data into an account): completes the Google flow, asks about the local data only
    /// when this account's database does not exist yet here and the local profile has data, creates the account
    /// database (placeholder workspace) **before** `profile.json` names it, stores the answer as a pending import,
    /// switches the app's connection and sets up the sync engine. Does not sync.
    pub async fn sign_in(&mut self, cloud: &Cloud, who: &GoogleUser, answer: Import) -> SignIn {
        assert!(self.account.is_none(), "{}: sign out first", self.name);
        cloud.google.set_user(&who.subject, &who.email, &who.name);
        let device_id = format!("{}-{}", self.name, uuid::Uuid::new_v4().simple());
        let session = self
            .client
            .sign_in_with_google(
                fake_browser(),
                &device_id,
                &format!("{}'s computer", self.name),
                SIGN_IN_TIMEOUT,
                &CancellationToken::new(),
            )
            .await
            .unwrap_or_else(|e| panic!("{}: sign-in failed: {e}", self.name));
        let user = session.user;
        assert_eq!(user.email, who.email);

        let db = self.data.account_db_path(&user.id).expect("account path");
        let first_time = !db.exists();
        let local = {
            let local = Store::open(self.data.local_db_path()).expect("open the local database");
            sync::local_summary(&local).expect("local summary")
        };
        let asked_to_import = first_time && local.has_data();

        let mut account =
            Store::open_account(&db, &user.workspace_id).expect("create the account database");
        if asked_to_import && answer == Import::Yes {
            sync::set_pending_import(&mut account, true).expect("pending import");
        }
        drop(account);
        self.data
            .save_profile(&Profile {
                active_user_id: Some(user.id.clone()),
                server_url: cloud.url.clone(),
                email: Some(user.email.clone()),
            })
            .expect("write profile.json");
        self.store = Store::open(&self.data.active_db_path()).expect("open the account database");
        assert_eq!(self.store.workspace_id(), user.workspace_id);

        let engine = SyncEngine::new(&db, &user.workspace_id, self.client.clone())
            .expect("sync engine")
            .with_local_db(self.data.local_db_path());
        self.account = Some(Account {
            user: user.clone(),
            db,
            engine: Arc::new(engine),
        });
        SignIn {
            user,
            asked_to_import,
            local,
        }
    }

    /// Signs out (`docs/sync-protocol.md` → Sign out): stops syncing, forgets the refresh token, ends the session on
    /// the server (best effort; awaited here so tests are deterministic, the app does it in the background),
    /// `active_user_id = null`, back to the local profile. The account database stays.
    pub async fn sign_out(&mut self) {
        let account = self.account.take().expect("signed in");
        drop(account.engine);
        self.client
            .logout()
            .await
            .unwrap_or_else(|e| panic!("{}: sign-out failed: {e}", self.name));
        let mut profile = self.data.load_profile();
        profile.active_user_id = None;
        profile.email = None;
        self.data
            .save_profile(&profile)
            .expect("write profile.json");
        self.store = Store::open(&self.data.active_db_path()).expect("open the local database");
        assert!(self.store.account_workspace_id().unwrap().is_none());
    }

    /// The sync engine of the signed-in account (shared, so a test can run a cycle on another task).
    pub fn engine(&self) -> Arc<SyncEngine> {
        self.account.as_ref().expect("signed in").engine.clone()
    }

    /// Replaces the engine's transport (e.g. a [`Gated`] one); the engine is rebuilt on the same database.
    pub fn use_transport(&mut self, transport: Arc<dyn SyncTransport>) {
        let local_db = self.data.local_db_path().to_path_buf();
        let account = self.account.as_mut().expect("signed in");
        let engine = SyncEngine::new(&account.db, &account.user.workspace_id, transport)
            .expect("sync engine")
            .with_local_db(local_db);
        account.engine = Arc::new(engine);
    }

    /// One sync cycle.
    pub async fn try_sync(&self) -> workdesk_core::Result<SyncReport> {
        self.engine().sync_once().await
    }

    /// One sync cycle that must succeed.
    pub async fn sync(&self) -> SyncReport {
        self.try_sync()
            .await
            .unwrap_or_else(|e| panic!("{}: sync failed ({}): {e}", self.name, e.code()))
    }

    /// Local changes not pushed yet.
    pub fn pending(&self) -> u64 {
        sync::pending_changes(&self.store).expect("pending changes")
    }

    // ------------------------------------------------------------------------------------------- board views

    pub fn tasks(&self) -> Vec<Task> {
        board::list_tasks(&self.store, None, &TaskFilter::default()).expect("list tasks")
    }

    pub fn trash(&self) -> Vec<Task> {
        board::list_trash(&self.store, None).expect("list trash")
    }

    pub fn columns(&self) -> Vec<Column> {
        board::list_columns(&self.store, None).expect("list columns")
    }

    pub fn column_names(&self) -> Vec<String> {
        self.columns().into_iter().map(|c| c.name).collect()
    }

    pub fn types(&self) -> Vec<TaskType> {
        board::list_types(&self.store, None).expect("list types")
    }

    pub fn people(&self) -> Vec<Person> {
        board::list_people(&self.store, None).expect("list people")
    }

    pub fn task(&self, id: &str) -> Task {
        board::get_task(&self.store, None, id)
            .unwrap_or_else(|e| panic!("{}: task {id}: {e}", self.name))
    }

    /// The task with this id, live or in the trash; `None` when it does not exist (purged).
    pub fn find_task(&self, id: &str) -> Option<Task> {
        match board::get_task(&self.store, None, id) {
            Ok(t) => Some(t),
            Err(workdesk_core::Error::NotFound { .. }) => None,
            Err(e) => panic!("{}: task {id}: {e}", self.name),
        }
    }

    pub fn board(&self) -> Board {
        Board {
            columns: self.columns(),
            types: self.types(),
            people: self.people(),
            tasks: self.tasks(),
            trash: self.trash(),
            notes: self.notes(),
            note_trash: self.note_trash(),
        }
    }

    // ------------------------------------------------------------------------------------------- notes views

    pub fn notes(&self) -> Vec<Note> {
        notes::list_notes(&self.store, &NoteFilter::default()).expect("list notes")
    }

    pub fn note_trash(&self) -> Vec<Note> {
        notes::list_note_trash(&self.store).expect("list note trash")
    }

    pub fn note(&self, id: &str) -> Note {
        notes::get_note(&self.store, id).unwrap_or_else(|e| panic!("{}: note {id}: {e}", self.name))
    }

    /// The note with this id, live or in the trash; `None` when it does not exist (purged).
    pub fn find_note(&self, id: &str) -> Option<Note> {
        match notes::get_note(&self.store, id) {
            Ok(n) => Some(n),
            Err(workdesk_core::Error::NotFound { .. }) => None,
            Err(e) => panic!("{}: note {id}: {e}", self.name),
        }
    }

    // ------------------------------------------------------------------------------------------- projects

    /// The boards of this database: the personal one first, then the projects (`projects::list_projects`).
    pub fn projects(&self) -> Vec<Project> {
        projects::list_projects(&self.store).expect("list projects")
    }

    /// The project with this id, `None` when this database does not hold it.
    pub fn project(&self, id: &str) -> Option<Project> {
        self.projects().into_iter().find(|p| p.id == id)
    }

    /// The invitations to this account as of the last sync.
    pub fn invitations(&self) -> Vec<Invitation> {
        projects::invitations(&self.store).expect("invitations")
    }

    /// The live tasks of one board (`project`: its id or name).
    pub fn tasks_in(&self, project: &str) -> Vec<Task> {
        board::list_tasks(&self.store, Some(project), &TaskFilter::default())
            .unwrap_or_else(|e| panic!("{}: tasks of {project}: {e}", self.name))
    }

    /// The trash of one board.
    pub fn trash_in(&self, project: &str) -> Vec<Task> {
        board::list_trash(&self.store, Some(project))
            .unwrap_or_else(|e| panic!("{}: trash of {project}: {e}", self.name))
    }

    /// A task of one board by id (live or in the trash).
    pub fn task_in(&self, project: &str, id: &str) -> Task {
        board::get_task(&self.store, Some(project), id)
            .unwrap_or_else(|e| panic!("{}: task {id} of {project}: {e}", self.name))
    }

    /// The custom fields of one board, deleted ones included (last).
    pub fn fields_in(&self, project: &str) -> Vec<Field> {
        board::list_fields(&self.store, Some(project), true)
            .unwrap_or_else(|e| panic!("{}: fields of {project}: {e}", self.name))
    }

    /// The live updates of a task of one board, newest first.
    pub fn updates_of(&self, project: &str, task: &str) -> Vec<TaskUpdate> {
        board::list_task_updates(&self.store, Some(project), task)
            .unwrap_or_else(|e| panic!("{}: updates of {task} in {project}: {e}", self.name))
    }

    /// Whether any board of this database holds a task with this id (live or in the trash). A task id is unique
    /// across the database, and naming it on another board is an error that names that board.
    pub fn holds_task(&self, id: &str) -> bool {
        match board::get_task(&self.store, None, id) {
            Ok(_) => true,
            Err(workdesk_core::Error::NotFound { .. }) => false,
            Err(workdesk_core::Error::Invalid(m)) if m.contains("is in the project") => true,
            Err(e) => panic!("{}: task {id}: {e}", self.name),
        }
    }

    /// One project's board, everything a member sees of it (see [`ProjectBoard`]).
    pub fn project_board(&self, project: &str) -> ProjectBoard {
        let p = projects::resolve_project(&self.store, project)
            .unwrap_or_else(|e| panic!("{}: project {project}: {e}", self.name));
        let tasks = self.tasks_in(&p.id);
        let trash = self.trash_in(&p.id);
        let updates = tasks
            .iter()
            .chain(&trash)
            .map(|t| (t.id.clone(), self.updates_of(&p.id, &t.id)))
            .collect();
        ProjectBoard {
            name: p.name,
            members: p.members,
            invites: p.invites,
            columns: board::list_columns(&self.store, Some(&p.id)).expect("list columns"),
            types: board::list_types(&self.store, Some(&p.id)).expect("list types"),
            people: board::list_people(&self.store, Some(&p.id)).expect("list people"),
            tasks,
            trash,
            fields: self.fields_in(&p.id),
            updates,
        }
    }

    /// Ids of every task here, trash included, sorted.
    pub fn all_task_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .tasks()
            .into_iter()
            .chain(self.trash())
            .map(|t| t.id)
            .collect();
        ids.sort();
        ids
    }
}

/// The default column names, in order.
pub fn default_column_names() -> Vec<String> {
    board::DEFAULT_COLUMNS
        .iter()
        .map(|(n, _)| n.to_string())
        .collect()
}

/// Machines A and B signed in to the same new account `who`, both synced (A seeded the default board).
pub async fn two_machines(cloud: &Cloud, who: &GoogleUser) -> (Machine, Machine) {
    let mut a = Machine::new("A", cloud);
    let mut b = Machine::new("B", cloud);
    let sa = a.sign_in(cloud, who, Import::No).await;
    assert!(
        !sa.asked_to_import,
        "a fresh install has only the default board: nothing to copy"
    );
    assert!(
        a.sync().await.seeded,
        "a new account gets the default board"
    );
    let sb = b.sign_in(cloud, who, Import::No).await;
    assert_eq!(sb.user.id, sa.user.id);
    assert_eq!(sb.user.workspace_id, sa.user.workspace_id);
    assert!(!b.sync().await.seeded, "B finds the board A created");
    assert_converged(&a, &b);
    assert_eq!(b.column_names(), default_column_names());
    (a, b)
}

/// Two people on a computer each: Ada on `A` and Bo on `B`, two accounts, both signed in and synced (each account
/// has its personal default board). Returns the machines and the Google accounts.
pub async fn two_people(cloud: &Cloud) -> (Machine, Machine, GoogleUser, GoogleUser) {
    let (ada, bo) = (GoogleUser::new("ada"), GoogleUser::new("bo"));
    let mut a = Machine::new("A", cloud);
    let mut b = Machine::new("B", cloud);
    a.sign_in(cloud, &ada, Import::No).await;
    b.sign_in(cloud, &bo, Import::No).await;
    assert!(a.sync().await.seeded);
    assert!(b.sync().await.seeded);
    assert_ne!(a.user().workspace_id, b.user().workspace_id);
    (a, b, ada, bo)
}

/// The steps the app takes to share a board (`docs/sync-protocol.md` → Projects, Projects on the client): `owner`
/// creates the project `name` and syncs (registered, its board pushed), invites `member`'s email address; `member`
/// syncs (sees the invitation), joins and syncs (gets the board); `owner` syncs (sees the member). Returns the
/// project's id.
pub async fn share_project(owner: &mut Machine, member: &mut Machine, name: &str) -> String {
    // The code: the name's letters and digits, upper case (e.g. "Website" → WEBSITE).
    let code: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(10)
        .collect::<String>()
        .to_uppercase();
    let p = projects::create_project(owner.store(), name, &code, "").expect("create a project");
    let report = owner.sync().await;
    assert_eq!(report.projects_registered, 1, "{report:?}");
    let email = member.user().email.clone();
    owner
        .client
        .invite(&p.id, &email, Role::Manager, None)
        .await
        .unwrap_or_else(|e| panic!("invite {email}: {e}"));
    member.sync().await;
    assert!(
        member.invitations().iter().any(|i| i.project_id == p.id),
        "{}: {:?}",
        member.name,
        member.invitations()
    );
    member
        .client
        .join_project(&p.id)
        .await
        .unwrap_or_else(|e| panic!("join {}: {e}", p.id));
    let report = member.sync().await;
    assert_eq!(report.projects_added, 1, "{report:?}");
    owner.sync().await;
    assert_project_converged(owner, member, &p.id);
    p.id
}

/// `first` syncs, then `second`, then `first` again: enough for each to see the other's changes.
pub async fn sync_round(first: &Machine, second: &Machine) {
    first.sync().await;
    second.sync().await;
    first.sync().await;
}

/// Asserts that two machines show exactly the same board (columns, types, people, tasks in order with every field,
/// trash) and the same notes (in order, every field, and their trash), and have nothing left to push.
pub fn assert_converged(a: &Machine, b: &Machine) {
    let (ba, bb) = (a.board(), b.board());
    if ba != bb {
        panic!(
            "{} and {} differ:\n{}: {ba:#?}\n{}: {bb:#?}",
            a.name, b.name, a.name, b.name
        );
    }
    assert_eq!(a.pending(), 0, "{} has unpushed changes", a.name);
    assert_eq!(b.pending(), 0, "{} has unpushed changes", b.name);
}

/// Asserts that two machines (of the same or of different accounts) show exactly the same board of `project` (see
/// [`ProjectBoard`]) and have nothing left to push.
pub fn assert_project_converged(a: &Machine, b: &Machine, project: &str) {
    let (pa, pb) = (a.project_board(project), b.project_board(project));
    if pa != pb {
        panic!(
            "{} and {} show the project {project} differently:\n{}: {pa:#?}\n{}: {pb:#?}",
            a.name, b.name, a.name, b.name
        );
    }
    assert_eq!(a.pending(), 0, "{} has unpushed changes", a.name);
    assert_eq!(b.pending(), 0, "{} has unpushed changes", b.name);
}

// ---------------------------------------------------------------------------------------------------------------
// Interleaving sync cycles
// ---------------------------------------------------------------------------------------------------------------

/// Holds pushes until opened, and tells how many arrived and finished.
#[derive(Clone)]
pub struct Gate {
    open: Arc<watch::Sender<bool>>,
    arrived: Arc<watch::Sender<usize>>,
    finished: Arc<watch::Sender<usize>>,
}

impl Default for Gate {
    fn default() -> Self {
        Gate {
            open: Arc::new(watch::channel(false).0),
            arrived: Arc::new(watch::channel(0).0),
            finished: Arc::new(watch::channel(0).0),
        }
    }
}

impl Gate {
    pub fn open(&self) {
        self.open.send_replace(true);
    }

    /// Waits until `n` pushes are waiting at (or went through) the gate.
    pub async fn arrived(&self, n: usize) {
        let mut rx = self.arrived.subscribe();
        tokio::time::timeout(Duration::from_secs(30), rx.wait_for(|v| *v >= n))
            .await
            .expect("nothing arrived at the gate")
            .expect("gate dropped");
    }

    /// Waits until `n` pushes went through the gate and got their answer.
    pub async fn finished(&self, n: usize) {
        let mut rx = self.finished.subscribe();
        tokio::time::timeout(Duration::from_secs(30), rx.wait_for(|v| *v >= n))
            .await
            .expect("no push finished")
            .expect("gate dropped");
    }
}

/// The real [`ApiClient`] as the sync transport, with every push held at a [`Gate`] first. Pulls pass straight
/// through.
pub struct Gated {
    pub inner: Arc<ApiClient>,
    pub gate: Gate,
}

impl SyncTransport for Gated {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async move {
            self.gate.arrived.send_modify(|n| *n += 1);
            let mut open = self.gate.open.subscribe();
            let _ = open.wait_for(|o| *o).await;
            let out = self.inner.push(records).await;
            self.gate.finished.send_modify(|n| *n += 1);
            out
        })
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        self.inner.pull(workspace, since, limit)
    }

    fn projects(&self) -> BoxFuture<'_, Result<workdesk_core::sync::ProjectList, TransportError>> {
        self.inner.projects()
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<workdesk_core::sync::ServerProject, TransportError>> {
        self.inner.register_project(id, name)
    }

    fn user(&self) -> Option<workdesk_core::account::User> {
        self.inner.user()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The MCP server
// ---------------------------------------------------------------------------------------------------------------

/// How long one MCP answer may take.
const MCP_TIMEOUT: Duration = Duration::from_secs(20);
/// A protocol version with the `initialize` handshake.
const MCP_PROTOCOL_VERSION: &str = "2025-11-25";

/// The real MCP server (`workdesk_mcp::run_stdio(None)`) as a child process on a machine's data folder, spoken to
/// over stdin/stdout like Claude does. Its environment is set on the child only.
pub struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    stderr: Option<thread::JoinHandle<String>>,
    next_id: u64,
}

impl Mcp {
    /// Starts the server with `WORKDESK_DB` = the machine's local database, so its data folder (and so
    /// `profile.json`) is the machine's, and runs the handshake.
    pub fn start(machine: &Machine) -> Mcp {
        let mut child = Command::new(env!("CARGO_BIN_EXE_workdesk-e2e-mcp"))
            .env("WORKDESK_DB", machine.data.local_db_path())
            .env("RUST_LOG", "info")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the MCP server");
        let stdout = child.stdout.take().expect("stdout");
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut stderr = child.stderr.take().expect("stderr");
        let stderr = thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        let mut mcp = Mcp {
            stdin: child.stdin.take(),
            child,
            lines,
            stderr: Some(stderr),
            next_id: 1,
        };
        let init = mcp.request(
            "initialize",
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "workdesk-e2e", "version": "0" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], "workdesk", "{init}");
        mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").expect("write to the MCP server");
        stdin.flush().expect("flush");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .lines
                .recv_timeout(MCP_TIMEOUT)
                .unwrap_or_else(|e| panic!("no answer from the MCP server to {method}: {e}"));
            let message: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("MCP stdout line is not JSON ({e}): {line}"));
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{method} failed: {message}");
                return message["result"].clone();
            }
        }
    }

    /// Calls a tool that must succeed and returns its JSON result.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool}: no text content: {result}"))
            .to_string();
        assert_ne!(result["isError"], json!(true), "{tool} failed: {text}");
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{tool}: not JSON ({e}): {text}"))
    }

    /// Closes stdin, waits for a clean exit and returns the server's log.
    pub fn finish(mut self) -> String {
        drop(self.stdin.take());
        let deadline = std::time::Instant::now() + MCP_TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("wait") {
                break status;
            }
            if std::time::Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("the MCP server did not exit after stdin closed");
            }
            thread::sleep(Duration::from_millis(20));
        };
        let log = self
            .stderr
            .take()
            .map(|h| h.join().unwrap_or_default())
            .unwrap_or_default();
        assert!(status.success(), "MCP server exit status {status}:\n{log}");
        log
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        if self.stdin.is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
