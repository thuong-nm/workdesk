//! The profile orchestration against a small in-process sync server (axum) and a fake browser that follows the
//! server's redirect to the app's loopback listener, like a real one after the user picked a Google account.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use workdesk_core::account::{ClientOptions, CredentialStore, MemoryCredentialStore};
use workdesk_core::board::{self, NewTask};
use workdesk_core::profile::{DataDir, Profile};
use workdesk_core::projects;
use workdesk_core::sync::{Role, SchedulerConfig, SyncRecord, SyncState};
use workdesk_core::Store;

use super::*;

const ADA: &str = "0190a2b4-5c6d-7e8f-9a0b-00000000000a";
const ADA_WS: &str = "0190a2b4-5c6d-7e8f-9a0b-0000000000a1";
const BEN: &str = "0190a2b4-5c6d-7e8f-9a0b-00000000000b";
const BEN_WS: &str = "0190a2b4-5c6d-7e8f-9a0b-0000000000b1";

fn ada() -> Value {
    json!({ "id": ADA, "email": "ada@example.com", "name": "Ada", "workspace_id": ADA_WS, "created_at": 1 })
}

fn ben() -> Value {
    json!({ "id": BEN, "email": "ben@example.com", "name": "Ben", "workspace_id": BEN_WS, "created_at": 1 })
}

// --------------------------------------------------------------------------------------------- mock server

#[derive(Default)]
struct MockState {
    /// Who the next Google sign-in turns out to be.
    google_user: Option<Value>,
    codes: HashMap<String, Value>,
    access: HashMap<String, Value>,
    refresh: HashMap<String, Value>,
    issued: u32,
    /// Latest version of every record, with its `server_seq`.
    records: Vec<SyncRecord>,
    seq: i64,
    exchanges: Vec<Value>,
    logouts: u32,
    /// Every request: "METHOD /path".
    requests: Vec<String>,
    projects: Vec<MockProject>,
}

/// A project on the mock server: users as `ada()` / `ben()` describe them.
#[derive(Clone, Debug)]
struct MockProject {
    id: String,
    name: String,
    owner: Value,
    members: Vec<Value>,
    invites: Vec<String>,
}

impl MockProject {
    fn is_member(&self, user: &Value) -> bool {
        self.members.iter().any(|m| m["id"] == user["id"])
    }

    fn is_owner(&self, user: &Value) -> bool {
        self.owner["id"] == user["id"]
    }

    /// The project as `user` sees it (`docs/sync-protocol.md` → Projects → Objects).
    fn json(&self, user: &Value) -> Value {
        let role = |u: &Value| if self.is_owner(u) { "owner" } else { "editor" };
        json!({
            "id": self.id, "name": self.name, "role": role(user), "owner_id": self.owner["id"],
            "members": self.members.iter().map(|m| json!({
                "user_id": m["id"], "name": m["name"], "email": m["email"], "role": role(m), "joined_at": 1
            })).collect::<Vec<_>>(),
            "invites": self.invites.iter().map(|e| json!({ "email": e, "invited_at": 1 })).collect::<Vec<_>>(),
            "created_at": 1,
        })
    }
}

impl MockState {
    fn project_mut(&mut self, id: &str) -> Option<&mut MockProject> {
        self.projects.iter_mut().find(|p| p.id == id)
    }

    /// Whether `user` may push and pull the records of workspace `ws`.
    fn may_sync(&self, ws: &str, user: &Value) -> bool {
        user["workspace_id"] == ws
            || self
                .projects
                .iter()
                .any(|p| p.id == ws && p.is_member(user))
    }
}

#[derive(Clone, Default)]
struct Mock(Arc<Mutex<MockState>>);

impl Mock {
    fn lock(&self) -> MutexGuard<'_, MockState> {
        self.0.lock().unwrap()
    }

    fn issue(&self, user: &Value) -> Value {
        let mut m = self.lock();
        m.issued += 1;
        let n = m.issued;
        let (access, refresh) = (format!("access-{n}"), format!("refresh-{n}"));
        m.access.insert(access.clone(), user.clone());
        m.refresh.insert(refresh.clone(), user.clone());
        json!({ "user": user, "access_token": access, "refresh_token": refresh, "expires_in": 900,
                "session_id": format!("session-{n}") })
    }

    /// A refresh token of `user`, as if signed in during an earlier run.
    fn session(&self, user: &Value) -> String {
        self.issue(user)["refresh_token"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn google_signs_in(&self, user: Value) {
        self.lock().google_user = Some(user);
    }

    fn records(&self, workspace: &str) -> Vec<SyncRecord> {
        self.lock()
            .records
            .iter()
            .filter(|r| r.workspace_id == workspace)
            .cloned()
            .collect()
    }

    fn add_project(&self, id: &str, name: &str, owner: Value, invites: &[&str]) {
        self.lock().projects.push(MockProject {
            id: id.into(),
            name: name.into(),
            members: vec![owner.clone()],
            owner,
            invites: invites.iter().map(|e| e.to_string()).collect(),
        });
    }

    fn project(&self, id: &str) -> Option<MockProject> {
        self.lock().projects.iter().find(|p| p.id == id).cloned()
    }

    /// `user` joined project `id` on another device.
    fn join(&self, id: &str, user: Value) {
        let mut s = self.lock();
        let p = s.project_mut(id).unwrap();
        p.invites.retain(|e| user["email"] != e.as_str());
        p.members.push(user);
    }

    fn requests(&self, prefix: &str) -> usize {
        self.lock()
            .requests
            .iter()
            .filter(|r| r.starts_with(prefix))
            .count()
    }
}

fn error(status: StatusCode, code: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": "A readable sentence." } })),
    )
        .into_response()
}

fn bearer(m: &Mock, headers: &HeaderMap) -> Result<(String, Value), Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string();
    match m.lock().access.get(&token) {
        Some(user) => Ok((token, user.clone())),
        None => Err(error(StatusCode::UNAUTHORIZED, "unauthorized")),
    }
}

async fn log_request(
    State(m): State<Mock>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    m.lock()
        .requests
        .push(format!("{} {}", req.method(), req.uri().path()));
    next.run(req).await
}

async fn providers() -> Json<Value> {
    Json(json!({ "providers": ["google"] }))
}

async fn google_start(State(m): State<Mock>, Query(q): Query<HashMap<String, String>>) -> Response {
    let redirect = q.get("redirect_uri").cloned().unwrap_or_default();
    let state = q.get("state").cloned().unwrap_or_default();
    let mut s = m.lock();
    let user = s.google_user.clone().expect("a user for the next sign-in");
    s.issued += 1;
    let code = format!("code-{}", s.issued);
    s.codes.insert(code.clone(), user);
    let target = format!("{redirect}?code={code}&state={state}");
    (StatusCode::FOUND, [(header::LOCATION, target)]).into_response()
}

async fn google_exchange(State(m): State<Mock>, Json(body): Json<Value>) -> Response {
    let user = {
        let mut s = m.lock();
        s.exchanges.push(body.clone());
        s.codes.remove(body["code"].as_str().unwrap_or_default())
    };
    match user {
        Some(user) => Json(m.issue(&user)).into_response(),
        None => error(StatusCode::UNAUTHORIZED, "invalid_token"),
    }
}

async fn refresh(State(m): State<Mock>, Json(body): Json<Value>) -> Response {
    let user = m
        .lock()
        .refresh
        .remove(body["refresh_token"].as_str().unwrap_or_default());
    match user {
        Some(user) => Json(m.issue(&user)).into_response(),
        None => error(StatusCode::UNAUTHORIZED, "invalid_token"),
    }
}

async fn logout(State(m): State<Mock>, headers: HeaderMap) -> Response {
    match bearer(&m, &headers) {
        Ok((token, user)) => {
            let mut s = m.lock();
            s.logouts += 1;
            s.access.remove(&token);
            s.refresh.retain(|_, u| u["id"] != user["id"]);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(r) => r,
    }
}

async fn me(State(m): State<Mock>, headers: HeaderMap) -> Response {
    match bearer(&m, &headers) {
        Ok((_, user)) => Json(json!({ "user": user })).into_response(),
        Err(r) => r,
    }
}

/// `PUT /v1/me/avatar` / `DELETE /v1/me/avatar`: the account with the uploaded picture, or with none.
async fn put_avatar(
    State(m): State<Mock>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    match bearer(&m, &headers) {
        Ok((_, mut user)) => {
            user["avatar"] = body["avatar"].clone();
            user["avatar_custom"] = json!(true);
            Json(json!({ "user": user })).into_response()
        }
        Err(r) => r,
    }
}

async fn delete_avatar(State(m): State<Mock>, headers: HeaderMap) -> Response {
    match bearer(&m, &headers) {
        Ok((_, mut user)) => {
            user["avatar"] = json!("");
            user["avatar_custom"] = json!(false);
            Json(json!({ "user": user })).into_response()
        }
        Err(r) => r,
    }
}

async fn push(State(m): State<Mock>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    let records: Vec<SyncRecord> = serde_json::from_value(body["records"].clone()).unwrap();
    let mut s = m.lock();
    let mut accepted = Vec::new();
    for r in records {
        if !s.may_sync(&r.workspace_id, &user) {
            return error(StatusCode::BAD_REQUEST, "validation");
        }
        s.seq += 1;
        let seq = s.seq;
        s.records
            .retain(|o| (&o.entity, &o.id) != (&r.entity, &r.id));
        accepted.push(json!({ "entity": r.entity, "id": r.id, "server_seq": seq }));
        s.records.push(SyncRecord {
            server_seq: Some(seq),
            updated_at: Some(seq),
            ..r
        });
    }
    Json(json!({ "accepted": accepted, "rejected": [] })).into_response()
}

async fn pull(
    State(m): State<Mock>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    let since: i64 = q.get("since").and_then(|s| s.parse().ok()).unwrap_or(0);
    let s = m.lock();
    let ws = match q.get("workspace") {
        Some(ws) if !s.may_sync(ws, &user) => return error(StatusCode::NOT_FOUND, "not_found"),
        Some(ws) => ws.clone(),
        None => user["workspace_id"].as_str().unwrap().to_string(),
    };
    let mut records: Vec<SyncRecord> = s
        .records
        .iter()
        .filter(|r| r.workspace_id == ws && r.server_seq.unwrap() > since)
        .cloned()
        .collect();
    drop(s);
    records.sort_by_key(|r| r.server_seq);
    let next_seq = records.last().map_or(since, |r| r.server_seq.unwrap());
    Json(json!({ "records": records, "next_seq": next_seq, "has_more": false })).into_response()
}

/// `GET /v1/projects`.
async fn list_projects(State(m): State<Mock>, headers: HeaderMap) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    let s = m.lock();
    let projects: Vec<Value> = s
        .projects
        .iter()
        .filter(|p| p.is_member(&user))
        .map(|p| p.json(&user))
        .collect();
    let invitations: Vec<Value> = s
        .projects
        .iter()
        .filter(|p| !p.is_member(&user) && p.invites.iter().any(|e| user["email"] == e.as_str()))
        .map(|p| {
            json!({ "project_id": p.id, "project_name": p.name,
                    "invited_by": { "name": p.owner["name"], "email": p.owner["email"] }, "invited_at": 1 })
        })
        .collect();
    Json(json!({ "projects": projects, "invitations": invitations })).into_response()
}

/// `POST /v1/projects {id, name}`.
async fn register_project(
    State(m): State<Mock>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    let id = body["id"].as_str().unwrap_or_default().to_string();
    let mut s = m.lock();
    if let Some(p) = s.project_mut(&id) {
        return if p.is_owner(&user) {
            Json(json!({ "project": p.json(&user) })).into_response()
        } else {
            error(StatusCode::CONFLICT, "conflict")
        };
    }
    let p = MockProject {
        id,
        name: body["name"].as_str().unwrap_or_default().into(),
        owner: user.clone(),
        members: vec![user.clone()],
        invites: Vec::new(),
    };
    let out = json!({ "project": p.json(&user) });
    s.projects.push(p);
    (StatusCode::CREATED, Json(out)).into_response()
}

/// The caller and the project of a project route: `404` when it is not a member, `403` when `owner_only` and it is
/// an editor.
fn project_route(
    m: &Mock,
    headers: &HeaderMap,
    id: &str,
    owner_only: bool,
) -> Result<Value, Response> {
    let (_, user) = bearer(m, headers)?;
    let s = m.lock();
    match s.projects.iter().find(|p| p.id == id) {
        Some(p) if !p.is_member(&user) => Err(error(StatusCode::NOT_FOUND, "not_found")),
        Some(p) if owner_only && !p.is_owner(&user) => {
            Err(error(StatusCode::FORBIDDEN, "forbidden"))
        }
        Some(_) => Ok(user),
        None => Err(error(StatusCode::NOT_FOUND, "not_found")),
    }
}

async fn delete_project(
    State(m): State<Mock>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    if let Err(r) = project_route(&m, &headers, &id, true) {
        return r;
    }
    m.lock().projects.retain(|p| p.id != id);
    StatusCode::NO_CONTENT.into_response()
}

async fn invite(
    State(m): State<Mock>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = project_route(&m, &headers, &id, true) {
        return r;
    }
    let email = body["email"].as_str().unwrap_or_default().to_string();
    let mut s = m.lock();
    let p = s.project_mut(&id).unwrap();
    if p.members.iter().any(|u| u["email"] == email.as_str()) {
        return error(StatusCode::CONFLICT, "conflict");
    }
    if !p.invites.contains(&email) {
        p.invites.push(email.clone());
    }
    (
        StatusCode::CREATED,
        Json(json!({ "invite": { "email": email, "invited_at": 1 } })),
    )
        .into_response()
}

async fn cancel_invite(
    State(m): State<Mock>,
    headers: HeaderMap,
    UrlPath((id, email)): UrlPath<(String, String)>,
) -> Response {
    if let Err(r) = project_route(&m, &headers, &id, true) {
        return r;
    }
    m.lock()
        .project_mut(&id)
        .unwrap()
        .invites
        .retain(|e| *e != email);
    StatusCode::NO_CONTENT.into_response()
}

async fn join(State(m): State<Mock>, headers: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    let mut s = m.lock();
    let Some(p) = s.project_mut(&id) else {
        return error(StatusCode::NOT_FOUND, "not_found");
    };
    if !p.invites.iter().any(|e| user["email"] == e.as_str()) {
        return error(StatusCode::NOT_FOUND, "not_found");
    }
    p.invites.retain(|e| user["email"] != e.as_str());
    p.members.push(user.clone());
    Json(json!({ "project": p.json(&user) })).into_response()
}

async fn decline(
    State(m): State<Mock>,
    headers: HeaderMap,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let user = match bearer(&m, &headers) {
        Ok((_, u)) => u,
        Err(r) => return r,
    };
    if let Some(p) = m.lock().project_mut(&id) {
        p.invites.retain(|e| user["email"] != e.as_str());
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn remove_member(
    State(m): State<Mock>,
    headers: HeaderMap,
    UrlPath((id, user_id)): UrlPath<(String, String)>,
) -> Response {
    let user = match project_route(&m, &headers, &id, false) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut s = m.lock();
    let p = s.project_mut(&id).unwrap();
    let leaving = user["id"] == user_id.as_str();
    if leaving && p.is_owner(&user) {
        return error(StatusCode::BAD_REQUEST, "validation");
    }
    if !leaving && !p.is_owner(&user) {
        return error(StatusCode::FORBIDDEN, "forbidden");
    }
    if !p.members.iter().any(|u| u["id"] == user_id.as_str()) {
        return error(StatusCode::NOT_FOUND, "not_found");
    }
    p.members.retain(|u| u["id"] != user_id.as_str());
    StatusCode::NO_CONTENT.into_response()
}

async fn spawn_mock(m: &Mock) -> String {
    let app = Router::new()
        .route("/v1/auth/providers", get(providers))
        .route("/v1/auth/google/start", get(google_start))
        .route("/v1/auth/google/exchange", post(google_exchange))
        .route("/v1/auth/refresh", post(refresh))
        .route("/v1/auth/logout", post(logout))
        .route("/v1/auth/me", get(me))
        .route("/v1/me/avatar", put(put_avatar).delete(delete_avatar))
        .route("/v1/sync/push", post(push))
        .route("/v1/sync/pull", get(pull))
        .route("/v1/projects", get(list_projects).post(register_project))
        .route("/v1/projects/{id}", delete(delete_project))
        .route("/v1/projects/{id}/invites", post(invite))
        .route("/v1/projects/{id}/invites/{email}", delete(cancel_invite))
        .route("/v1/projects/{id}/join", post(join))
        .route("/v1/projects/{id}/decline", post(decline))
        .route("/v1/projects/{id}/members/{user_id}", delete(remove_member))
        .layer(axum::middleware::from_fn_with_state(m.clone(), log_request))
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

// --------------------------------------------------------------------------------------------- the app side

/// The system browser: follows the server's redirects to the app's loopback listener.
fn browser() -> OpenBrowser {
    Arc::new(|url: &str| {
        let url = url.to_string();
        tokio::spawn(async move {
            let _ = rustls::crypto::ring::default_provider().install_default();
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let _ = client.get(url).send().await;
        });
        Ok(())
    })
}

/// A browser where the user never finishes: remembers that it was opened.
fn idle_browser(opened: Arc<Mutex<u32>>) -> OpenBrowser {
    Arc::new(move |_url: &str| {
        *opened.lock().unwrap() += 1;
        Ok(())
    })
}

struct Env {
    _dir: tempfile::TempDir,
    data: DataDir,
    mock: Mock,
    url: String,
    creds: Arc<MemoryCredentialStore>,
    events: Arc<Mutex<Vec<AppEvent>>>,
}

impl Env {
    /// A data folder whose `profile.json` points at a fresh mock server (local profile).
    async fn new() -> Env {
        let mock = Mock::default();
        let url = spawn_mock(&mock).await;
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path());
        data.save_profile(&Profile {
            server_url: url.clone(),
            ..Profile::default()
        })
        .unwrap();
        Env {
            _dir: dir,
            data,
            mock,
            url,
            creds: Arc::new(MemoryCredentialStore::new()),
            events: Arc::default(),
        }
    }

    fn options(&self, open_browser: OpenBrowser) -> Options {
        let events = self.events.clone();
        Options {
            creds: self.creds.clone(),
            remember_sign_in: false,
            emit: Arc::new(move |e| events.lock().unwrap().push(e)),
            open_browser,
            device_name: "Test laptop".into(),
            runtime: tokio::runtime::Handle::current(),
            client: ClientOptions {
                connect_timeout: Duration::from_secs(2),
                timeout: Duration::from_secs(5),
                probe_timeout: Duration::from_secs(2),
                logout_timeout: Duration::from_secs(2),
            },
            scheduler: SchedulerConfig {
                debounce: Duration::from_millis(50),
                interval: Duration::from_secs(60),
                shared_interval: Duration::from_secs(60),
                poll: Duration::from_millis(50),
                min_backoff: Duration::from_millis(50),
                max_backoff: Duration::from_secs(1),
                stop_grace: Duration::from_secs(2),
            },
            sign_in_timeout: Duration::from_secs(20),
        }
    }

    fn open(&self) -> Profiles {
        self.open_with(browser())
    }

    fn open_with(&self, open_browser: OpenBrowser) -> Profiles {
        Profiles::open_in(Ok(self.data.clone()), self.options(open_browser))
    }

    fn account_db(&self, user_id: &str) -> PathBuf {
        self.data.account_db_path(user_id).unwrap()
    }

    /// Profile file naming `user` (as a sign-in in an earlier run left it).
    fn activate(&self, user: &Value) {
        self.data
            .save_profile(&Profile {
                active_user_id: Some(user["id"].as_str().unwrap().into()),
                server_url: self.url.clone(),
                email: Some(user["email"].as_str().unwrap().into()),
            })
            .unwrap();
    }

    /// An account database on this device, as an earlier sign-in created it.
    fn create_account_db(&self, user: &Value) {
        Store::open_account(
            &self.account_db(user["id"].as_str().unwrap()),
            user["workspace_id"].as_str().unwrap(),
        )
        .unwrap();
    }

    fn add_local_task(&self, title: &str) {
        let mut store = Store::open(self.data.local_db_path()).unwrap();
        board::create_task(
            &mut store,
            None,
            NewTask {
                title: title.into(),
                ..NewTask::default()
            },
        )
        .unwrap();
    }

    fn stored_token(&self) -> Option<String> {
        self.creds.get(&self.url).unwrap()
    }

    fn profile_changes(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| **e == AppEvent::ProfileChanged)
            .count()
    }

    fn last_sync_event(&self) -> Option<SyncStatus> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|e| match e {
                AppEvent::SyncStatus(s) => Some(s.clone()),
                _ => None,
            })
    }
}

fn titles(p: &Profiles) -> Vec<String> {
    p.db()
        .with(|s| board::list_tasks(s, None, &board::TaskFilter::default()))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

/// Waits (up to 20 s: CI machines can be slow) until `f` is true.
async fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    while tokio::time::Instant::now() < end {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    f()
}

fn synced(p: &Profiles) -> bool {
    let s = p.sync_status();
    s.state == SyncState::Idle && s.last_sync_at.is_some() && s.pending == 0
}

fn signed_in(result: CmdResult<SignInResult>) -> AccountStatus {
    match result {
        Ok(SignInResult::SignedIn { status }) => status,
        other => panic!("expected signedIn, got {other:?}"),
    }
}

/// Plays the change watcher (`watcher.rs`) until a `workdesk://projects-changed` sent after the first `from` events
/// satisfies `f`; returns its payload.
async fn projects_changed(
    env: &Env,
    p: &Profiles,
    from: usize,
    f: impl Fn(&ProjectsState) -> bool,
) -> ProjectsState {
    let mut found = None;
    let seen = eventually(|| {
        p.notice_outside_change();
        found = env.events.lock().unwrap()[from..]
            .iter()
            .rev()
            .find_map(|e| match e {
                AppEvent::ProjectsChanged(s) if f(s) => Some(s.clone()),
                _ => None,
            });
        found.is_some()
    })
    .await;
    assert!(
        seen,
        "no matching projects-changed; now: {:?}",
        p.db().projects_changed()
    );
    found.unwrap()
}

fn event_count(env: &Env) -> usize {
    env.events.lock().unwrap().len()
}

/// Ada's account database, signed in from an earlier run, synced once.
async fn ada_synced(env: &Env) -> Profiles {
    env.create_account_db(&ada());
    env.activate(&ada());
    env.creds.set(&env.url, &env.mock.session(&ada())).unwrap();
    let p = env.open();
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    p
}

// --------------------------------------------------------------------------------------------- startup

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_first_start_uses_the_local_profile() {
    let env = Env::new().await;
    let p = env.open();
    let status = p.account_status().await;
    assert_eq!(
        status,
        AccountStatus {
            signed_in: false,
            user: None,
            server_url: env.url.clone(),
            profile: ProfileKind::Local,
            remember_sign_in: false,
        }
    );
    assert_eq!(p.sync_status(), SyncStatus::disabled());
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    assert_eq!(
        serde_json::to_value(&status).unwrap(),
        json!({ "signedIn": false, "user": null, "serverUrl": env.url, "profile": "local", "rememberSignIn": false })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_account_database_falls_back_to_the_local_profile() {
    let env = Env::new().await;
    env.activate(&ada());
    let p = env.open();
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    let profile = env.data.load_profile();
    assert_eq!(
        profile.active_user_id, None,
        "reset so the MCP server follows"
    );
    assert_eq!(profile.email, None);
    assert_eq!(profile.server_url, env.url);
    assert_eq!(p.account_status().await.profile, ProfileKind::Local);
    assert_eq!(p.sync_status().state, SyncState::Disabled);
    assert!(!env.account_db(ADA).exists(), "never created at startup");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_with_a_stored_sign_in_syncs_in_the_background() {
    let env = Env::new().await;
    env.create_account_db(&ada());
    env.activate(&ada());
    env.creds.set(&env.url, &env.mock.session(&ada())).unwrap();
    let p = env.open();
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    let status = p.account_status().await;
    assert!(status.signed_in);
    assert_eq!(status.profile, ProfileKind::Account);
    assert_eq!(status.user.unwrap().email, "ada@example.com");

    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    // The session was checked against the account before anything was sent.
    assert!(env.mock.requests("GET /v1/auth/me") >= 1);
    // A new account: its default board was created and pushed; the app's connection sees it.
    assert_eq!(
        p.db().with(|s| board::list_columns(s, None)).unwrap().len(),
        5
    );
    assert!(env.mock.records(ADA_WS).len() >= 5);
    assert_eq!(env.last_sync_event(), Some(p.sync_status()));
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_without_a_session_stays_active_and_asks_to_sign_in_again() {
    let env = Env::new().await;
    env.create_account_db(&ada());
    env.activate(&ada());
    let p = env.open();
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    let status = p.account_status().await;
    assert_eq!(
        serde_json::to_value(&status).unwrap(),
        json!({ "signedIn": true,
                "user": { "id": ADA, "email": "ada@example.com", "name": "", "avatar": "", "avatarCustom": false },
                "serverUrl": env.url, "profile": "account", "rememberSignIn": false })
    );
    let sync = p.sync_status();
    assert_eq!(sync.state, SyncState::SignedOut);
    assert_eq!(sync.last_error_code.as_deref(), Some("signed_out"));
    assert_eq!(
        env.mock.requests(""),
        0,
        "startup never waits for the server"
    );

    // Signing in again with the same account just resumes: no question, no database switch.
    env.add_local_task("Local work");
    env.mock.google_signs_in(ada());
    let status = signed_in(p.sign_in_google(&env.url).await);
    assert_eq!(status.user.unwrap().name, "Ada");
    assert_eq!(env.profile_changes(), 0);
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unanswered_import_question_is_forgotten_at_startup() {
    let env = Env::new().await;
    env.creds.set(&env.url, &env.mock.session(&ada())).unwrap();
    let p = env.open();
    assert_eq!(env.stored_token(), None);
    assert_eq!(p.account_status().await.profile, ProfileKind::Local);
    assert_eq!(p.sync_status().state, SyncState::Disabled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stored_sign_in_of_another_account_never_syncs_this_one() {
    let env = Env::new().await;
    env.create_account_db(&ada());
    env.activate(&ada());
    // Ben's session, left in the keychain by a sign-in whose question was never answered.
    env.creds.set(&env.url, &env.mock.session(&ben())).unwrap();
    let p = env.open();
    assert!(
        eventually(|| p.sync_status().state == SyncState::SignedOut).await,
        "{:?}",
        p.sync_status()
    );
    assert_eq!(env.stored_token(), None);
    assert_eq!(env.mock.requests("POST /v1/sync/push"), 0);
    assert_eq!(env.mock.requests("GET /v1/sync/pull"), 0);
    assert!(env.mock.lock().records.is_empty());
    p.shutdown().await;
}

// --------------------------------------------------------------------------------------------- sign-in

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_account_uploads_its_picture_and_goes_back_to_google() {
    const PICTURE: &str = "data:image/webp;base64,UklGRg==";
    let env = Env::new().await;
    let p = env.open();
    // Signed out: no picture to change.
    assert_eq!(
        p.set_avatar(Some(PICTURE)).await.unwrap_err().code,
        "needs_account"
    );

    env.mock.google_signs_in(ada());
    signed_in(p.sign_in_google(&format!("{}/", env.url)).await);
    let status = p.set_avatar(Some(PICTURE)).await.unwrap();
    let user = status.user.unwrap();
    assert_eq!((user.avatar.as_str(), user.avatar_custom), (PICTURE, true));
    assert_eq!(env.mock.requests("PUT /v1/me/avatar"), 1);

    let status = p.set_avatar(None).await.unwrap();
    let user = status.user.unwrap();
    assert_eq!((user.avatar.as_str(), user.avatar_custom), ("", false));
    assert_eq!(env.mock.requests("DELETE /v1/me/avatar"), 1);
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_first_sign_in_without_local_data_switches_at_once() {
    let env = Env::new().await;
    let p = env.open();
    let device_id = p
        .db()
        .with(|s| workdesk_core::sync::state::device_id(s))
        .unwrap();
    env.mock.google_signs_in(ada());
    let result = p.sign_in_google(&format!("{}/", env.url)).await;
    let status = signed_in(result);
    assert_eq!(
        status.user,
        Some(AccountUser {
            id: ADA.into(),
            email: "ada@example.com".into(),
            name: "Ada".into(),
            avatar: String::new(),
            avatar_custom: false,
        })
    );
    assert_eq!(status.profile, ProfileKind::Account);

    // The database exists, is Ada's, and profile.json names it.
    let db = env.account_db(ADA);
    assert_eq!(
        Store::open(&db).unwrap().account_workspace_id().unwrap(),
        Some(ADA_WS.into())
    );
    assert_eq!(
        env.data.load_profile(),
        Profile {
            active_user_id: Some(ADA.into()),
            server_url: env.url.clone(),
            email: Some("ada@example.com".into()),
        }
    );
    assert_eq!(p.db().path().unwrap(), db);
    assert_eq!(env.profile_changes(), 1);
    assert!(env.stored_token().is_some());
    let exchange = env.mock.lock().exchanges[0].clone();
    assert_eq!(exchange["device_id"], device_id.as_str());
    assert_eq!(exchange["device_name"], "Test laptop");

    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    assert_eq!(
        env.mock.requests("GET /v1/auth/me"),
        0,
        "a fresh session is Ada's"
    );
    assert!(titles(&p).is_empty());
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_first_sign_in_with_local_data_asks_then_copies_it() {
    let env = Env::new().await;
    env.add_local_task("Local work");
    let p = env.open();
    env.mock.google_signs_in(ada());
    let asked = p.sign_in_google(&env.url).await.unwrap();
    let SignInResult::AskImport {
        user,
        local_summary,
    } = asked.clone()
    else {
        panic!("expected askImport, got {asked:?}")
    };
    assert_eq!(user.email, "ada@example.com");
    assert_eq!(local_summary.tasks, 1);
    let wire = serde_json::to_value(&asked).unwrap();
    assert_eq!(wire["kind"], "askImport");
    assert_eq!(wire["localSummary"]["tasks"], 1);
    assert_eq!(wire["localSummary"]["columns"], 5);
    // Nothing switched yet.
    assert!(!env.account_db(ADA).exists());
    assert_eq!(env.data.load_profile().active_user_id, None);
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    assert_eq!(env.profile_changes(), 0);

    let status = p.finish_sign_in(true).await.unwrap();
    assert!(status.signed_in);
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    assert_eq!(env.data.load_profile().active_user_id.as_deref(), Some(ADA));
    assert_eq!(env.profile_changes(), 1);
    // The copy runs after the first pull and is pushed.
    assert!(
        eventually(|| titles(&p) == ["Local work"] && synced(&p)).await,
        "{:?} {:?}",
        titles(&p),
        p.sync_status()
    );
    assert!(env
        .mock
        .records(ADA_WS)
        .iter()
        .any(|r| r.entity == "board_tasks"));
    // The local profile keeps its data.
    let local = Store::open(env.data.local_db_path()).unwrap();
    assert_eq!(
        board::list_tasks(&local, None, &board::TaskFilter::default())
            .unwrap()
            .len(),
        1
    );
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starting_with_the_accounts_data_copies_nothing() {
    let env = Env::new().await;
    env.add_local_task("Local work");
    let p = env.open();
    env.mock.google_signs_in(ada());
    assert!(matches!(
        p.sign_in_google(&env.url).await,
        Ok(SignInResult::AskImport { .. })
    ));
    p.finish_sign_in(false).await.unwrap();
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    assert!(titles(&p).is_empty());
    assert!(!env
        .mock
        .records(ADA_WS)
        .iter()
        .any(|r| r.entity == "board_tasks"));
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sign_out_goes_back_to_local_and_signing_in_again_does_not_ask() {
    let env = Env::new().await;
    env.add_local_task("Local work");
    let p = env.open();
    env.mock.google_signs_in(ada());
    p.sign_in_google(&env.url).await.unwrap();
    p.finish_sign_in(false).await.unwrap();
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    let pushes = env.mock.requests("POST /v1/sync/push");

    let status = p.sign_out().await.unwrap();
    assert_eq!(status.profile, ProfileKind::Local);
    assert!(!status.signed_in);
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    assert_eq!(titles(&p), ["Local work"]);
    assert_eq!(env.data.load_profile().active_user_id, None);
    assert_eq!(env.data.load_profile().server_url, env.url);
    assert!(env.account_db(ADA).exists(), "the account's data stays");
    assert_eq!(env.stored_token(), None);
    // The server session is ended in the background.
    assert!(eventually(|| env.mock.lock().logouts == 1).await);
    assert_eq!(p.sync_status(), SyncStatus::disabled());
    assert_eq!(env.last_sync_event(), Some(SyncStatus::disabled()));
    assert_eq!(env.profile_changes(), 2);
    // The scheduler is gone: local edits are not pushed anywhere.
    env.add_local_task("Offline only");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(env.mock.requests("POST /v1/sync/push"), pushes);

    // Same account again: its database exists, so no question.
    let status = signed_in(p.sign_in_google(&env.url).await);
    assert_eq!(status.profile, ProfileKind::Account);
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    assert_eq!(env.profile_changes(), 3);
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sign_out_never_waits_for_a_server_that_does_not_answer() {
    let env = Env::new().await;
    // A server that accepts connections and never answers (a network that silently drops packets).
    let hanging = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", hanging.local_addr().unwrap());
    let connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let held = tokio::spawn({
        let connections = connections.clone();
        async move {
            let mut open = Vec::new();
            while let Ok((socket, _)) = hanging.accept().await {
                connections.fetch_add(1, Ordering::SeqCst);
                open.push(socket);
            }
        }
    });
    // Ada is signed in to that server from an earlier run.
    env.create_account_db(&ada());
    env.data
        .save_profile(&Profile {
            active_user_id: Some(ADA.into()),
            server_url: url.clone(),
            email: Some("ada@example.com".into()),
        })
        .unwrap();
    env.creds.set(&url, "refresh-on-a-hanging-server").unwrap();
    let mut options = env.options(browser());
    options.client.timeout = Duration::from_secs(60);
    options.client.logout_timeout = Duration::from_secs(60);
    options.scheduler.stop_grace = Duration::from_millis(200);
    let p = Profiles::open_in(Ok(env.data.clone()), options);
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    // The first sync cycle is stuck waiting for the server.
    assert!(eventually(|| connections.load(Ordering::SeqCst) >= 1).await);

    let started = std::time::Instant::now();
    let status = p.sign_out().await.unwrap();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(3), "sign-out took {took:?}");
    assert_eq!(status.profile, ProfileKind::Local);
    assert!(!status.signed_in);
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    assert_eq!(env.data.load_profile().active_user_id, None);
    assert_eq!(env.creds.get(&url).unwrap(), None, "forgotten at once");
    assert_eq!(p.sync_status(), SyncStatus::disabled());
    assert_eq!(env.profile_changes(), 1);
    // Ending the session on the server is still being tried, in the background.
    assert!(eventually(|| connections.load(Ordering::SeqCst) >= 2).await);
    held.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_account_gets_its_own_database() {
    let env = Env::new().await;
    let p = env.open();
    env.mock.google_signs_in(ada());
    signed_in(p.sign_in_google(&env.url).await);
    // A new account's board (its columns) arrives with the first sync.
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    p.db()
        .with(|s| {
            board::create_task(
                s,
                None,
                NewTask {
                    title: "Ada's task".into(),
                    ..NewTask::default()
                },
            )
        })
        .unwrap();
    assert!(
        eventually(|| synced(&p)
            && env
                .mock
                .records(ADA_WS)
                .iter()
                .any(|r| r.entity == "board_tasks"))
        .await
    );
    p.sign_out().await.unwrap();

    env.mock.google_signs_in(ben());
    signed_in(p.sign_in_google(&env.url).await);
    assert_eq!(p.db().path().unwrap(), env.account_db(BEN));
    assert!(eventually(|| synced(&p)).await, "{:?}", p.sync_status());
    assert!(titles(&p).is_empty(), "Ben never sees Ada's rows");
    assert!(env
        .mock
        .records(BEN_WS)
        .iter()
        .all(|r| r.entity != "board_tasks"));
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_json_names_an_account_only_once_its_database_exists() {
    let env = Env::new().await;
    // The account folder can't be created (a file is in the way), so the database can't be.
    std::fs::write(env.data.path().join("accounts"), b"not a folder").unwrap();
    let p = env.open();
    env.mock.google_signs_in(ada());
    let err = p.sign_in_google(&env.url).await.unwrap_err();
    assert_eq!(err.code, "storage");
    assert_eq!(env.data.load_profile().active_user_id, None);
    assert_eq!(p.db().path().unwrap(), env.data.local_db_path());
    assert_eq!(env.profile_changes(), 0);
    // The unused session was ended.
    assert_eq!(env.stored_token(), None);
    assert!(eventually(|| env.mock.lock().logouts == 1).await);
    assert_eq!(p.sync_status().state, SyncState::Disabled);

    std::fs::remove_file(env.data.path().join("accounts")).unwrap();
    signed_in(p.sign_in_google(&env.url).await);
    assert!(env.account_db(ADA).exists());
    assert_eq!(env.data.load_profile().active_user_id.as_deref(), Some(ADA));
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_stops_a_sign_in_waiting_for_the_browser() {
    let env = Env::new().await;
    let opened = Arc::new(Mutex::new(0));
    let p = Arc::new(env.open_with(idle_browser(opened.clone())));
    let waiting = tokio::spawn({
        let p = p.clone();
        let url = env.url.clone();
        async move { p.sign_in_google(&url).await }
    });
    assert!(eventually(|| *opened.lock().unwrap() == 1).await);
    let again = p.sign_in_google(&env.url).await.unwrap_err();
    assert_eq!(again.code, "invalid", "one sign-in at a time");
    p.cancel_sign_in().await;
    let err = waiting.await.unwrap().unwrap_err();
    assert_eq!(err.code, "cancelled");
    assert_eq!(p.account_status().await.profile, ProfileKind::Local);
    assert_eq!(env.stored_token(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_drops_a_sign_in_waiting_for_the_import_answer() {
    let env = Env::new().await;
    env.add_local_task("Local work");
    let p = env.open();
    env.mock.google_signs_in(ada());
    assert!(matches!(
        p.sign_in_google(&env.url).await,
        Ok(SignInResult::AskImport { .. })
    ));
    assert!(env.stored_token().is_some());
    p.cancel_sign_in().await;
    assert_eq!(env.stored_token(), None);
    assert!(eventually(|| env.mock.lock().logouts == 1).await);
    assert_eq!(p.finish_sign_in(true).await.unwrap_err().code, "invalid");
    assert!(!env.account_db(ADA).exists());
    assert_eq!(env.data.load_profile().active_user_id, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_sign_in_while_syncing_is_refused() {
    let env = Env::new().await;
    let p = env.open();
    env.mock.google_signs_in(ada());
    signed_in(p.sign_in_google(&env.url).await);
    env.mock.google_signs_in(ben());
    let err = p.sign_in_google(&env.url).await.unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(p.db().path().unwrap(), env.account_db(ADA));
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn providers_and_bad_addresses() {
    let env = Env::new().await;
    let p = env.open();
    assert_eq!(p.providers(&env.url).await.unwrap(), ["google"]);
    assert_eq!(p.providers("not a url").await.unwrap_err().code, "invalid");
    assert_eq!(
        p.sign_in_google("ftp://example.com")
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    assert_eq!(p.providers(&dead).await.unwrap_err().code, "offline");
}

// --------------------------------------------------------------------------------------------- projects

const SITE: &str = "0190a2b4-5c6d-7e8f-9a0b-0000000000c1";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_local_profile_has_only_its_board_and_no_project_actions() {
    let env = Env::new().await;
    let p = env.open();
    let all = p.db().with(|s| projects::list_projects(s)).unwrap();
    assert_eq!(all.len(), 1);
    assert!(all[0].personal && all[0].current && !all[0].registered);
    let errors = [
        p.db()
            .with_account(|s| projects::create_project(s, "Website", "WEBSITE", ""))
            .unwrap_err(),
        p.db()
            .with_account(|s| projects::invitations(s))
            .unwrap_err(),
        p.invite("Personal", "bo@example.com", None, None)
            .await
            .unwrap_err(),
        p.cancel_invite("Personal", "bo@example.com")
            .await
            .unwrap_err(),
        p.remove_member("Personal", "bo").await.unwrap_err(),
        p.leave_project("Personal").await.unwrap_err(),
        p.delete_project("Personal").await.unwrap_err(),
        p.join_project(SITE).await.unwrap_err(),
        p.decline_project(SITE).await.unwrap_err(),
    ];
    for e in errors {
        assert_eq!(e.code, "needs_account", "{e:?}");
        assert!(e.message.contains("Sign in"), "{e:?}");
    }
    assert_eq!(p.author_name().await, "");
    assert_eq!(env.mock.requests(""), 0, "nothing reached the server");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_session_projects_are_local_and_the_ui_hears_of_outside_writes() {
    let env = Env::new().await;
    env.create_account_db(&ada());
    env.activate(&ada());
    let p = env.open();
    assert_eq!(p.sync_status().state, SyncState::SignedOut);

    // The MCP server (another connection) creates a project: the watcher's notice tells the UI, once.
    let mut other = Store::open(&env.account_db(ADA)).unwrap();
    let draft = projects::create_project(&mut other, "Draft", "DRAFT", "").unwrap();
    drop(other);
    let from = event_count(&env);
    let state = projects_changed(&env, &p, from, |s| s.projects.len() == 2).await;
    assert_eq!(state.projects[1].name, "Draft");
    assert!(!state.projects[1].registered);
    p.notice_outside_change();
    assert_eq!(event_count(&env), from + 1, "nothing new, no event");

    // Membership needs the server; the server doesn't know this project yet, and there is no session.
    let e = p
        .invite("draft", "ben@example.com", None, None)
        .await
        .unwrap_err();
    assert_eq!(e.code, "invalid");
    assert!(e.message.contains("isn't on the sync server yet"), "{e:?}");
    assert_eq!(p.join_project(SITE).await.unwrap_err().code, "auth");
    let e = p.leave_project("Draft").await.unwrap_err();
    assert!(e.message.contains("You own \"Draft\""), "{e:?}");

    // Never registered: deleted here at once, without the network.
    p.delete_project(&draft.id).await.unwrap();
    assert_eq!(
        p.db().with(|s| projects::list_projects(s)).unwrap().len(),
        1
    );
    assert_eq!(env.mock.requests(""), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_invitation_shows_up_and_joining_brings_the_project() {
    let env = Env::new().await;
    let p = ada_synced(&env).await;
    assert_eq!(p.author_name().await, "Ada");

    // Ben invites Ada; the next sync tells the UI.
    env.mock
        .add_project(SITE, "Website", ben(), &["ada@example.com"]);
    let from = event_count(&env);
    p.sync_now().await;
    let state = projects_changed(&env, &p, from, |s| !s.invitations.is_empty()).await;
    let invitation = &state.invitations[0];
    assert_eq!(
        (
            invitation.project_id.as_str(),
            invitation.project_name.as_str(),
            invitation.invited_by_name.as_str()
        ),
        (SITE, "Website", "Ben")
    );
    assert_eq!(
        p.db().with_account(|s| projects::invitations(s)).unwrap(),
        state.invitations
    );

    // Joining by the invitation's project name: the sync that follows brings the project.
    let from = event_count(&env);
    p.join_project("website").await.unwrap();
    let state = projects_changed(&env, &p, from, |s| s.projects.len() == 2).await;
    assert!(state.invitations.is_empty());
    let site = &state.projects[1];
    assert_eq!((site.id.as_str(), site.role), (SITE, Role::Manager));
    assert!(site.registered && !site.current);
    assert_eq!(site.members.len(), 2);

    // An editor can't manage members: the owner is named.
    let e = p
        .invite(SITE, "chi@example.com", None, None)
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_owner");
    assert!(e.message.contains("Ben (ben@example.com)"), "{e:?}");
    let e = p.delete_project(SITE).await.unwrap_err();
    assert_eq!(e.code, "not_owner");

    // Leaving: gone on the server, then here.
    p.db()
        .with(|s| projects::set_current_project(s, "Website"))
        .unwrap();
    let from = event_count(&env);
    p.leave_project("Website").await.unwrap();
    assert_eq!(env.mock.project(SITE).unwrap().members.len(), 1);
    let state = projects_changed(&env, &p, from, |s| s.projects.len() == 1).await;
    assert!(state.projects[0].personal && state.projects[0].current);

    // An invitation that is gone is said so by the server's answer.
    let e = p.join_project(SITE).await.unwrap_err();
    assert_eq!(e.code, "not_found");
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owner_shares_a_project_and_deletes_it() {
    let env = Env::new().await;
    let p = ada_synced(&env).await;

    let created = p
        .db()
        .with_account(|s| projects::create_project(s, "Launch", "LAUNCH", ""))
        .unwrap();
    let id = created.id.clone();
    let from = event_count(&env);
    p.sync_now().await;
    projects_changed(&env, &p, from, |s| {
        s.projects.iter().any(|x| x.id == id && x.registered)
    })
    .await;
    assert!(env.mock.project(&id).is_some());
    assert!(
        eventually(|| env
            .mock
            .records(&id)
            .iter()
            .any(|r| r.entity == "board_columns"))
        .await,
        "its board was pushed"
    );

    // Invite, then cancel.
    let invite = p
        .invite("launch", " ben@example.com ", None, None)
        .await
        .unwrap();
    assert_eq!(invite.invite.email, "ben@example.com");
    assert!(!invite.emailed, "the mock server sends no email");
    assert_eq!(env.mock.project(&id).unwrap().invites, ["ben@example.com"]);
    let from = event_count(&env);
    projects_changed(&env, &p, from, |s| {
        s.projects
            .iter()
            .any(|x| x.id == id && x.invites.len() == 1)
    })
    .await;
    p.cancel_invite(&id, "ben@example.com").await.unwrap();
    assert!(env.mock.project(&id).unwrap().invites.is_empty());

    // Ben joins (on his device); Ada removes him by name. The owner can't be removed, nor leave.
    env.mock.join(&id, ben());
    let from = event_count(&env);
    p.sync_now().await;
    projects_changed(&env, &p, from, |s| {
        s.projects
            .iter()
            .any(|x| x.id == id && x.members.len() == 2)
    })
    .await;
    let e = p.remove_member(&id, "ada@example.com").await.unwrap_err();
    assert_eq!(e.code, "invalid");
    assert!(e.message.contains("delete the project"), "{e:?}");
    assert_eq!(p.leave_project(&id).await.unwrap_err().code, "invalid");
    p.remove_member("Launch", "ben").await.unwrap();
    assert_eq!(env.mock.project(&id).unwrap().members.len(), 1);

    // Deleting a registered project: on the server for everyone, then here.
    let from = event_count(&env);
    p.delete_project("Launch").await.unwrap();
    assert!(env.mock.project(&id).is_none());
    projects_changed(&env, &p, from, |s| s.projects.len() == 1).await;
    p.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_author_is_known_offline_after_a_restart() {
    let env = Env::new().await;
    let p = ada_synced(&env).await;
    // The engine stores the account as the server describes it (from the first cycle that knows it).
    p.sync_now().await;
    assert!(
        eventually(|| p
            .db()
            .with(|s| projects::signed_in_user(s))
            .unwrap()
            .is_some())
        .await
    );
    p.shutdown().await;
    drop(p);
    // Restart without the keychain: no session, no server call, the name is still known.
    let env = Env {
        creds: Arc::new(MemoryCredentialStore::new()),
        ..env
    };
    let p = env.open();
    assert_eq!(p.sync_status().state, SyncState::SignedOut);
    assert_eq!(p.author_name().await, "Ada");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn project_actions_offline_fail_with_offline() {
    let env = Env::new().await;
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    env.create_account_db(&ada());
    env.data
        .save_profile(&Profile {
            active_user_id: Some(ADA.into()),
            server_url: dead.clone(),
            email: Some("ada@example.com".into()),
        })
        .unwrap();
    env.creds.set(&dead, "refresh-from-an-earlier-run").unwrap();
    let p = env.open();
    let e = p.join_project(SITE).await.unwrap_err();
    assert_eq!(e.code, "offline", "{e:?}");
    let e = p.decline_project(SITE).await.unwrap_err();
    assert_eq!(e.code, "offline", "{e:?}");
    p.shutdown().await;
}
