//! Regression tests of bugs a review of the protocol-3 client found (each test names its finding):
//!
//! 1. The dirty rule after a merge: a row is dirty exactly when the merge result differs from the server's record
//!    (a clean row can become dirty; a key the server's version lacks counts).
//! 2. The tie rule: on equal stamps the server's value stands, as on the server (`crates/server/src/merge.rs`, run
//!    here as the in-memory server's push rule).
//! 3. A record's references name rows of its own workspace, else they count as missing.
//! 4. A project deleted here before its registration was confirmed never comes back, and is deleted on the server.
//! 5. An update whose task is purged stays parked, with no visible effect.
//! 6. An engine given another account's session refuses to run, before anything is pushed, pulled or written.
//! 7. A key added after a release (migration 0006: a task's priority) is never erased by a copy that predates it,
//!    and the full pull after the upgrade makes nothing dirty.

mod support;

#[path = "../../server/src/merge.rs"]
#[allow(dead_code)]
mod server_merge;

/// What `server_merge` needs of the server's `sync` module.
mod sync {
    pub fn is_valid_hlc(s: &str) -> bool {
        workdesk_core::sync::Hlc::is_valid(s)
    }
}

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use support::{device, Device, FakeServer};
use workdesk_core::account::User;
use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::projects;
use workdesk_core::sync::{
    pending_changes, BoxFuture, Hlc, ProjectList, PullResponse, PushAccepted, PushMerged,
    PushResponse, ServerProject, SyncEngine, SyncRecord, SyncTransport, TransportError,
};
use workdesk_core::Store;

/// An HLC `offset_ms` after the later of the wall clock and the process's HLC clock. The clock is shared by every
/// test in this binary, and tests running in parallel push it ahead when they apply versions from the future, so
/// "now" alone could fall behind a local edit made a moment ago and lose a comparison it is meant to win.
fn hlc_at(offset_ms: i64) -> String {
    let base = workdesk_core::now_ms().max(workdesk_core::sync::hlc::clock().last().wall_ms as i64);
    Hlc::new((base + offset_ms) as u64, 0).to_string()
}

fn dirty(d: &Device, table: &str, id: &str) -> i64 {
    d.count(&format!("SELECT dirty FROM {table} WHERE id = '{id}'"))
}

fn task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..Default::default()
    }
}

/// A device of `server`'s account whose engine talks through `transport`.
fn device_via(server: &Arc<FakeServer>, transport: Arc<dyn SyncTransport>) -> Device {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    let app = Store::open_account(&path, &server.workspace_id).unwrap();
    let engine = SyncEngine::new(&path, &server.workspace_id, transport)
        .unwrap()
        .with_local_db(dir.path().join("local.db"));
    Device {
        dir,
        path,
        app,
        engine,
    }
}

// ------------------------------------------------------------------------------------------------ finding 1

/// A clean row merged with a version that beat a purge: the server's version lacks this device's newer title, so the
/// merge differs from it, the row becomes dirty and is pushed, and every device ends up with that title.
#[tokio::test]
async fn a_clean_row_whose_merge_differs_from_the_server_is_pushed() {
    let server = FakeServer::new();
    let mut c = device(&server);
    c.sync().await;
    let t = board::create_task(&mut c.app, None, task("Original")).unwrap();
    c.sync().await;
    let r0 = server.record("board_tasks", &t.id).unwrap();
    board::update_task(
        &mut c.app,
        None,
        &t.id,
        TaskPatch {
            title: Some("C title".into()),
            ..Default::default()
        },
    )
    .unwrap();
    c.sync().await;
    let r1 = server.record("board_tasks", &t.id).unwrap();
    assert_eq!(r1.data.as_ref().unwrap()["title"], "C title");
    assert_eq!(dirty(&c, "board_tasks", &t.id), 0);

    // Y purged the task; X, who still had r0, then edited the description: its version beat the purge and is stored
    // whole (without C's title).
    server.inject(SyncRecord {
        data: None,
        fields: None,
        hlc: hlc_at(10_000),
        device_id: "y".into(),
        deleted: true,
        version: r1.version + 1,
        server_seq: None,
        updated_at: None,
        ..r1.clone()
    });
    let hx = hlc_at(20_000);
    let mut v2 = SyncRecord {
        server_seq: None,
        updated_at: None,
        ..r0.clone()
    };
    v2.data.as_mut().unwrap()["description"] = json!("X desc");
    v2.fields
        .as_mut()
        .unwrap()
        .insert("description".into(), format!("{hx}/x"));
    v2.hlc = hx;
    v2.device_id = "x".into();
    v2.version = r1.version + 2;
    server.inject(v2);

    c.sync().await;
    let mine = board::get_task(&c.app, None, &t.id).unwrap();
    assert_eq!(mine.title, "C title", "the newer title stays");
    assert_eq!(mine.description, "X desc");
    assert_eq!(
        dirty(&c, "board_tasks", &t.id),
        1,
        "it differs from the server's"
    );
    c.sync().await;
    assert_eq!(dirty(&c, "board_tasks", &t.id), 0);
    let s = server.record("board_tasks", &t.id).unwrap();
    assert_eq!(s.data.as_ref().unwrap()["title"], "C title");
    assert_eq!(s.data.as_ref().unwrap()["description"], "X desc");
    let d = device(&server);
    d.sync().await;
    let theirs = board::get_task(&d.app, None, &t.id).unwrap();
    assert_eq!(
        (theirs.title, theirs.description),
        (mine.title, mine.description)
    );
    // And nothing loops.
    let pushes = server.state().push_calls;
    c.sync().await;
    d.sync().await;
    assert_eq!(server.state().push_calls, pushes);
}

/// A change made here while a pull is out, to a key the pulled version lacks (a task only a version-2 client ever
/// wrote has no `due_date`): the key reads as its default at that version's stamp, so the row stays dirty and the
/// change reaches the server and the other devices.
#[tokio::test]
async fn a_change_to_a_key_the_server_version_lacks_is_pushed() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let col = board::list_columns(&a.app, None).unwrap()[0].id.clone();
    let id = uuid::Uuid::now_v7().to_string();
    let rec = |title: &str, hlc: String, version: i64| SyncRecord {
        entity: "board_tasks".into(),
        id: id.clone(),
        workspace_id: server.workspace_id.clone(),
        data: Some(json!({
            "column_id": col, "title": title, "type_id": null, "source": "", "description": "",
            "sort_key": "V", "assignees": [], "created_at": 1, "updated_at": 1
        })),
        fields: None,
        version,
        hlc,
        deleted: false,
        device_id: "v2-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    };
    server.inject(rec("From a v2 client", hlc_at(0), 1));
    a.sync().await;
    assert!(board::get_task(&a.app, None, &id).is_ok());

    // The version-2 device edits the title later (its clock a minute ahead).
    server.inject(rec("Edited on v2", hlc_at(60_000), 2));
    // Something to push, so the cycle pushes first, then pulls slowly.
    board::create_task(&mut a.app, None, task("other")).unwrap();
    server.state().delay = Duration::from_millis(400);
    let Device { app, engine, .. } = &mut a;
    let srv = server.clone();
    let id2 = id.clone();
    let before = server.state().pull_calls;
    let (res, ()) = tokio::join!(engine.sync_once(), async move {
        // The personal pull has been asked (the push is over): set the due date now.
        while srv.state().pull_calls <= before {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        board::update_task(
            app,
            None,
            &id2,
            TaskPatch {
                due_date: Some("2026-12-24".into()),
                ..Default::default()
            },
        )
        .unwrap();
    });
    res.unwrap();
    server.state().delay = Duration::ZERO;
    let here = board::get_task(&a.app, None, &id).unwrap();
    assert_eq!(here.title, "Edited on v2");
    assert_eq!(here.due_date.as_deref(), Some("2026-12-24"));
    assert_eq!(dirty(&a, "board_tasks", &id), 1);
    a.sync().await;
    assert_eq!(dirty(&a, "board_tasks", &id), 0);
    let s = server.record("board_tasks", &id).unwrap();
    assert_eq!(s.data.as_ref().unwrap()["due_date"], "2026-12-24");
    let b = device(&server);
    b.sync().await;
    let there = board::get_task(&b.app, None, &id).unwrap();
    assert_eq!(there.due_date, here.due_date);
    assert_eq!(there.title, here.title);
}

// ------------------------------------------------------------------------------------------------ finding 2

fn to_v(r: &SyncRecord) -> server_merge::Version {
    server_merge::Version {
        data: r.data.as_ref().and_then(|d| d.as_object().cloned()),
        fields: r.fields.clone().unwrap_or_default(),
        deleted: r.deleted,
        version: r.version,
        hlc: r.hlc.clone(),
        device_id: r.device_id.clone(),
    }
    .complete()
}

fn from_v(base: &SyncRecord, v: &server_merge::Version, seq: i64) -> SyncRecord {
    SyncRecord {
        entity: base.entity.clone(),
        id: base.id.clone(),
        workspace_id: base.workspace_id.clone(),
        data: v.data.clone().map(Value::Object),
        fields: Some(v.fields.clone()),
        version: v.version,
        hlc: v.hlc.clone(),
        deleted: v.deleted,
        device_id: v.device_id.clone(),
        server_seq: Some(seq),
        updated_at: Some(seq),
        hidden: false,
    }
}

/// The in-memory server, with pushes merged by the real server's code (`server_merge::merge(stored, pushed)`).
struct RealRule(Arc<FakeServer>);

impl SyncTransport for RealRule {
    fn push<'a>(
        &'a self,
        records: &'a [SyncRecord],
    ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
        Box::pin(async move {
            let mut st = self.0.state();
            st.push_calls += 1;
            st.pushed.extend(records.iter().cloned());
            let mut resp = PushResponse::default();
            for r in records {
                let key = (r.workspace_id.clone(), r.entity.clone(), r.id.clone());
                let pushed = to_v(r);
                let stored = st.records.get(&key).cloned();
                let result = match &stored {
                    None => pushed.clone(),
                    Some(s) => server_merge::merge(&to_v(s), &pushed),
                };
                let seq = match &stored {
                    Some(s) if to_v(s) == result => s.server_seq.unwrap(),
                    _ => {
                        st.seq += 1;
                        let seq = st.seq;
                        st.records.insert(key, from_v(r, &result, seq));
                        seq
                    }
                };
                if server_merge::won_everything(&pushed, &result) {
                    resp.accepted.push(PushAccepted {
                        entity: r.entity.clone(),
                        id: r.id.clone(),
                        server_seq: seq,
                    });
                } else {
                    resp.merged.push(PushMerged {
                        entity: r.entity.clone(),
                        id: r.id.clone(),
                        server_record: from_v(r, &result, seq),
                    });
                }
            }
            Ok(resp)
        })
    }

    fn pull<'a>(
        &'a self,
        workspace: Option<&'a str>,
        since: i64,
        limit: usize,
    ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
        self.0.pull(workspace, since, limit)
    }

    fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
        self.0.projects()
    }

    fn register_project<'a>(
        &'a self,
        id: &'a str,
        name: &'a str,
    ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
        self.0.register_project(id, name)
    }

    fn user(&self) -> Option<User> {
        self.0.user()
    }
}

/// A task assigned to a person this device does not have: the device stores no assignee, so its push of another
/// change carries `[]` at the same stamp as the server's `["ghost-person"]`. The server keeps its value on the tie,
/// and the device must take it as the same: one push, then clean (it used to push again every cycle).
#[tokio::test]
async fn an_unknown_assignee_does_not_make_a_push_loop() {
    let server = FakeServer::new();
    let mut a = device_via(&server, Arc::new(RealRule(server.clone())));
    a.sync().await;
    let col = board::list_columns(&a.app, None).unwrap()[0].id.clone();
    let id = uuid::Uuid::now_v7().to_string();
    server.inject(SyncRecord {
        entity: "board_tasks".into(),
        id: id.clone(),
        workspace_id: server.workspace_id.clone(),
        data: Some(json!({
            "column_id": col, "title": "T", "type_id": null, "source": "", "description": "",
            "sort_key": "V", "assignees": ["ghost-person"], "created_at": 1, "updated_at": 1,
            "start_date": null, "due_date": null
        })),
        fields: None,
        version: 1,
        hlc: hlc_at(0),
        deleted: false,
        device_id: "b".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    a.sync().await;
    board::update_task(
        &mut a.app,
        None,
        &id,
        TaskPatch {
            title: Some("T, renamed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    for _ in 0..4 {
        a.sync().await;
    }
    let pushes = server.state().pushed.iter().filter(|r| r.id == id).count();
    assert_eq!(pushes, 1, "pushed once, not every cycle");
    assert_eq!(dirty(&a, "board_tasks", &id), 0);
    let s = server.record("board_tasks", &id).unwrap();
    assert_eq!(s.data.as_ref().unwrap()["title"], "T, renamed");
    assert_eq!(
        s.data.as_ref().unwrap()["assignees"],
        json!(["ghost-person"])
    );
}

// ------------------------------------------------------------------------------------------------ finding 3

/// Records of a project that name rows of the personal workspace (a column, a type, an assignee, a task) are applied as
/// if those rows were missing: the task and the update wait in the inbox, the assignee is dropped.
#[tokio::test]
async fn references_to_another_workspace_count_as_missing() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    a.sync().await;
    let personal_col = board::list_columns(&a.app, None).unwrap()[0].id.clone();
    let personal_type = board::list_types(&a.app, None).unwrap()[0].id.clone();
    let project_col = board::list_columns(&a.app, Some(&p.id)).unwrap()[0]
        .id
        .clone();
    let personal_person = board::resolve_or_create_people(&mut a.app, None, &["Ana".to_string()])
        .unwrap()[0]
        .id
        .clone();
    let personal_task = board::create_task(&mut a.app, None, task("Mine")).unwrap();
    a.sync().await;

    let task_rec = |id: &str, column: &str, type_id: Value, assignees: Value| SyncRecord {
        entity: "board_tasks".into(),
        id: id.to_string(),
        workspace_id: p.id.clone(),
        data: Some(json!({
            "column_id": column, "title": "Theirs", "type_id": type_id, "source": "", "description": "",
            "sort_key": "V", "assignees": assignees, "created_at": 1, "updated_at": 1,
            "start_date": null, "due_date": null
        })),
        fields: None,
        version: 1,
        hlc: hlc_at(0),
        deleted: false,
        device_id: "b".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    };
    let in_personal_column = uuid::Uuid::now_v7().to_string();
    let of_personal_type = uuid::Uuid::now_v7().to_string();
    let with_personal_assignee = uuid::Uuid::now_v7().to_string();
    server.inject(task_rec(
        &in_personal_column,
        &personal_col,
        Value::Null,
        json!([]),
    ));
    server.inject(task_rec(
        &of_personal_type,
        &project_col,
        json!(personal_type),
        json!([]),
    ));
    server.inject(task_rec(
        &with_personal_assignee,
        &project_col,
        Value::Null,
        json!([personal_person]),
    ));
    // An update in the project naming a personal task.
    server.inject(SyncRecord {
        entity: "board_task_updates".into(),
        id: uuid::Uuid::now_v7().to_string(),
        workspace_id: p.id.clone(),
        data: Some(json!({
            "task_id": personal_task.id, "at": 1, "text": "x", "author": "", "created_at": 1, "updated_at": 1
        })),
        fields: None,
        version: 1,
        hlc: hlc_at(0),
        deleted: false,
        device_id: "b".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    let rep = a.sync().await;
    assert_eq!(rep.parked, 3, "{rep:?}");
    assert_eq!(a.inbox(), 3);
    assert!(board::get_task(&a.app, Some(&p.id), &in_personal_column).is_err());
    assert!(board::get_task(&a.app, Some(&p.id), &of_personal_type).is_err());
    assert!(board::get_task(&a.app, None, &in_personal_column).is_err());
    let t = board::get_task(&a.app, Some(&p.id), &with_personal_assignee).unwrap();
    assert!(t.assignees.is_empty(), "{:?}", t.assignees);
    assert!(
        board::list_task_updates(&a.app, None, &personal_task.id)
            .unwrap()
            .is_empty(),
        "nothing was added to the personal task"
    );
    assert_eq!(a.count("SELECT count(*) FROM board_task_assignees"), 0);
    // Nothing of it is pushed back, and nothing loops.
    assert_eq!(pending_changes(&a.app).unwrap(), 0);
    let pushes = server.state().push_calls;
    a.sync().await;
    assert_eq!(server.state().push_calls, pushes);
}

// ------------------------------------------------------------------------------------------------ finding 4

/// The registration went through but its answer was lost; the project is deleted here before the next cycle. The
/// next cycle deletes it on the server instead of bringing it back.
#[tokio::test]
async fn a_project_deleted_after_a_lost_registration_answer_stays_deleted() {
    let ada = FakeServer::new();
    let mut a = device(&ada);
    a.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    board::create_task(&mut a.app, Some(&p.id), task("Landing page")).unwrap();
    ada.state().lose_register_responses = 1;
    a.sync().await;
    assert!(
        ada.state().projects.contains_key(&p.id),
        "the server has it"
    );
    assert!(!projects::resolve_project(&a.app, &p.id).unwrap().registered);

    projects::delete_unregistered_project(&mut a.app, &p.id).unwrap();
    assert!(a.state("deleted_projects").unwrap().contains(&p.id));
    let rep = a.sync().await;
    assert_eq!(rep.projects_added, 0, "{rep:?}");
    assert!(projects::resolve_project(&a.app, &p.id).is_err());
    assert_eq!(ada.state().project_deletes, vec![p.id.clone()]);
    assert!(!ada.state().projects.contains_key(&p.id));
    assert!(ada.records_of(&p.id).is_empty());
    assert_eq!(a.state("deleted_projects"), None, "done: forgotten");
    a.sync().await;
    assert!(projects::resolve_project(&a.app, &p.id).is_err());
    assert_eq!(
        a.count(&format!(
            "SELECT count(*) FROM workspaces WHERE id = '{}'",
            p.id
        )),
        0
    );
}

/// The project is deleted here while the cycle's registration request is out: the answer does not bring it back, and
/// the engine deletes it on the server at once.
#[tokio::test]
async fn a_project_deleted_while_it_is_being_registered_stays_deleted() {
    let ada = FakeServer::new();
    let mut a = device(&ada);
    a.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    ada.state().delay = Duration::from_millis(300);
    let Device { app, engine, .. } = &mut a;
    let srv = ada.clone();
    let id = p.id.clone();
    let (res, ()) = tokio::join!(engine.sync_once(), async move {
        while srv.state().register_calls == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        projects::delete_unregistered_project(app, &id).unwrap();
    });
    let rep = res.unwrap();
    ada.state().delay = Duration::ZERO;
    assert_eq!(rep.projects_registered, 0, "{rep:?}");
    assert!(projects::resolve_project(&a.app, &p.id).is_err());
    assert_eq!(a.count("SELECT count(*) FROM projects"), 0);
    assert_eq!(ada.state().project_deletes, vec![p.id.clone()]);
    assert!(!ada.state().projects.contains_key(&p.id));
    assert_eq!(a.state("deleted_projects"), None);
    a.sync().await;
    assert!(projects::resolve_project(&a.app, &p.id).is_err());
}

/// A transport that can't delete projects (the trait's default): the deletion is kept, the project stays away, and
/// the `DELETE` is tried again every cycle.
#[tokio::test]
async fn a_deletion_the_server_cannot_take_yet_is_kept() {
    struct NoDelete(Arc<FakeServer>);
    impl SyncTransport for NoDelete {
        fn push<'a>(
            &'a self,
            records: &'a [SyncRecord],
        ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
            self.0.push(records)
        }
        fn pull<'a>(
            &'a self,
            workspace: Option<&'a str>,
            since: i64,
            limit: usize,
        ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
            self.0.pull(workspace, since, limit)
        }
        fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
            self.0.projects()
        }
        fn register_project<'a>(
            &'a self,
            id: &'a str,
            name: &'a str,
        ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
            self.0.register_project(id, name)
        }
        fn user(&self) -> Option<User> {
            self.0.user()
        }
    }
    let ada = FakeServer::new();
    let mut a = device_via(&ada, Arc::new(NoDelete(ada.clone())));
    a.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    ada.state().lose_register_responses = 1;
    a.sync().await;
    projects::delete_unregistered_project(&mut a.app, &p.id).unwrap();
    for _ in 0..2 {
        a.sync().await;
        assert!(projects::resolve_project(&a.app, &p.id).is_err());
        assert!(a.state("deleted_projects").unwrap().contains(&p.id));
    }
    assert!(ada.state().projects.contains_key(&p.id));
}

// ------------------------------------------------------------------------------------------------ finding 5

/// An update added on another device after its task was purged there, arriving after the purge was applied here:
/// parked in the inbox for good (its task never comes back), with nothing to push, nothing shown and nothing written
/// by later cycles.
#[tokio::test]
async fn an_orphan_update_stays_parked_without_any_effect() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    let t = board::create_task(&mut a.app, None, task("T")).unwrap();
    a.sync().await;
    let r = server.record("board_tasks", &t.id).unwrap();
    server.inject(SyncRecord {
        data: None,
        fields: None,
        hlc: hlc_at(5_000),
        device_id: "b".into(),
        deleted: true,
        server_seq: None,
        updated_at: None,
        ..r
    });
    a.sync().await;
    assert!(board::get_task(&a.app, None, &t.id).is_err());
    server.inject(SyncRecord {
        entity: "board_task_updates".into(),
        id: uuid::Uuid::now_v7().to_string(),
        workspace_id: server.workspace_id.clone(),
        data: Some(json!({"task_id": t.id, "at": 1, "text": "late", "author": "", "created_at": 1, "updated_at": 1})),
        fields: None,
        version: 1,
        hlc: hlc_at(6_000),
        deleted: false,
        device_id: "b".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    let rep = a.sync().await;
    assert_eq!(rep.parked, 1, "{rep:?}");
    let last_sync = a.state("last_sync_at");
    for _ in 0..2 {
        let rep = a.sync().await;
        assert!(!rep.changed_anything(), "{rep:?}");
    }
    assert_eq!(a.inbox(), 1);
    assert_eq!(pending_changes(&a.app).unwrap(), 0);
    assert_eq!(
        a.state("last_sync_at"),
        last_sync,
        "idle cycles write nothing"
    );
    assert_eq!(a.count("SELECT count(*) FROM board_task_updates"), 0);
}

// ------------------------------------------------------------------------------------------------ finding 6

/// The cursors and counts that show whether a cycle touched this database.
fn footprint(d: &Device) -> (Option<String>, i64, u64) {
    (
        d.state("last_pulled_seq"),
        d.count("SELECT count(*) FROM board_tasks"),
        pending_changes(&d.app).unwrap(),
    )
}

/// X's database synced with Y's session (the engine told X's workspace id): refused before any request, nothing pushed
/// to Y, nothing pulled into X, no cursor moved; X's own session then gets every record of X's.
#[tokio::test]
async fn an_engine_given_another_accounts_session_refuses_to_run() {
    let x = FakeServer::new();
    let y = x.other_account("yen@example.com");
    let mut x1 = device(&x);
    let mut x2 = device(&x);
    let mut y1 = device(&y);
    x1.sync().await;
    x2.sync().await;
    y1.sync().await;
    let unsynced = board::create_task(&mut x1.app, None, task("X1's unsynced change")).unwrap();
    let from_x2 = board::create_task(&mut x2.app, None, task("From X2")).unwrap();
    x2.sync().await;
    let from_y = board::create_task(&mut y1.app, None, task("From Y")).unwrap();
    y1.sync().await;
    let before = footprint(&x1);
    let calls = {
        let st = x.state();
        (st.push_calls, st.pull_calls, st.project_calls)
    };
    let y_records = y.records_of(&y.workspace_id).len();

    let wrong = SyncEngine::new(&x1.path, &x.workspace_id, y.transport()).unwrap();
    let err = wrong.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "wrong_account", "{err}");
    let after = {
        let st = x.state();
        (st.push_calls, st.pull_calls, st.project_calls)
    };
    assert_eq!(after, calls, "refused before any request");
    assert_eq!(
        y.records_of(&y.workspace_id).len(),
        y_records,
        "nothing reached Y"
    );
    assert_eq!(footprint(&x1), before, "nothing changed here");

    x1.sync().await;
    x2.sync().await;
    assert!(board::get_task(&x1.app, None, &from_x2.id).is_ok());
    assert!(board::get_task(&x2.app, None, &unsynced.id).is_ok());
    assert!(board::get_task(&x1.app, None, &from_y.id).is_err());
}

/// A session that knows its account only after its first request (a refresh on demand): the check runs again once
/// the projects call has answered, before anything is written, pushed or pulled.
#[tokio::test]
async fn a_session_that_learns_it_is_another_account_is_refused_before_anything_is_written() {
    struct Lazy {
        inner: Arc<FakeServer>,
        known: std::sync::atomic::AtomicBool,
    }
    impl SyncTransport for Lazy {
        fn push<'a>(
            &'a self,
            records: &'a [SyncRecord],
        ) -> BoxFuture<'a, Result<PushResponse, TransportError>> {
            self.inner.push(records)
        }
        fn pull<'a>(
            &'a self,
            workspace: Option<&'a str>,
            since: i64,
            limit: usize,
        ) -> BoxFuture<'a, Result<PullResponse, TransportError>> {
            self.inner.pull(workspace, since, limit)
        }
        fn projects(&self) -> BoxFuture<'_, Result<ProjectList, TransportError>> {
            self.known.store(true, std::sync::atomic::Ordering::SeqCst);
            self.inner.projects()
        }
        fn register_project<'a>(
            &'a self,
            id: &'a str,
            name: &'a str,
        ) -> BoxFuture<'a, Result<ServerProject, TransportError>> {
            self.inner.register_project(id, name)
        }
        fn user(&self) -> Option<User> {
            self.known
                .load(std::sync::atomic::Ordering::SeqCst)
                .then(|| self.inner.user.clone())
        }
    }
    let x = FakeServer::new();
    let y = x.other_account("yen@example.com");
    let mut x1 = device(&x);
    x1.sync().await;
    board::create_task(&mut x1.app, None, task("Waiting")).unwrap();
    let before = footprint(&x1);
    let account_user = x1.state("account_user");
    let pushes = x.state().push_calls;
    let pulls = x.state().pull_calls;
    let lazy = Lazy {
        inner: y.clone(),
        known: Default::default(),
    };
    let wrong = SyncEngine::new(&x1.path, &x.workspace_id, Arc::new(lazy)).unwrap();
    let err = wrong.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "wrong_account", "{err}");
    assert_eq!(x.state().push_calls, pushes);
    assert_eq!(x.state().pull_calls, pulls);
    assert_eq!(footprint(&x1), before);
    assert_eq!(
        x1.state("account_user"),
        account_user,
        "Y was not remembered"
    );
}

// ------------------------------------------------------------------------------------------------ finding 7

/// The state migration 0006 leaves a row of a task in on a device that ran a version without priorities: that
/// version kept neither the value nor its stamp (its row stamp reads for it), so the migration writes the value out
/// empty at the lowest stamp, and the pull cursor starts again from 0. Written on a connection of its own that stamps
/// nothing, as the migration does.
fn as_upgraded_from_1_0(d: &Device, task: &str) {
    let conn = d.peek();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    workdesk_core::sync::stamp::register_fields_function(&conn).unwrap();
    conn.execute(
        "UPDATE board_tasks SET priority = NULL,
             field_hlcs = json_set(json_remove(CASE WHEN field_hlcs = '' THEN '{}' ELSE field_hlcs END,
                                               '$.priority'),
                                   '$.priority', '000000000000000-00000/server')
         WHERE id = ?1",
        [task],
    )
    .unwrap();
    conn.execute(
        "UPDATE sync_state SET value = '0' WHERE key = 'last_pulled_seq'",
        [],
    )
    .unwrap();
}

/// Device B ran Workdesk 1.0 while device A set a priority: B dropped the key it did not know, then edited the task
/// (a newer stamp than the priority's). After B's upgrade its empty priority must not win over A's, and the full pull
/// brings A's value without anything to push.
#[tokio::test]
async fn a_priority_set_elsewhere_survives_a_device_that_did_not_know_it() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut b = device(&server);
    a.sync().await;
    let t = board::create_task(&mut a.app, None, task("Ship it")).unwrap();
    a.sync().await;
    b.sync().await;
    board::update_task(
        &mut a.app,
        None,
        &t.id,
        TaskPatch {
            priority: Some("high".into()),
            ..Default::default()
        },
    )
    .unwrap();
    a.sync().await;
    b.sync().await;
    // B's later edit (its record stamp is now newer than the priority's).
    board::update_task(
        &mut b.app,
        None,
        &t.id,
        TaskPatch {
            title: Some("Ship it today".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    as_upgraded_from_1_0(&b, &t.id);
    assert_eq!(board::get_task(&b.app, None, &t.id).unwrap().priority, None);

    let report = b.sync().await;
    let here = board::get_task(&b.app, None, &t.id).unwrap();
    assert_eq!(here.priority.as_deref(), Some("high"), "{report:?}");
    assert_eq!(here.title, "Ship it today");
    assert_eq!(dirty(&b, "board_tasks", &t.id), 0, "nothing to push");
    assert_eq!(pending_changes(&b.app).unwrap(), 0);
    // An edit of another field on B keeps A's priority everywhere.
    board::update_task(
        &mut b.app,
        None,
        &t.id,
        TaskPatch {
            description: Some("Before noon".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    let s = server.record("board_tasks", &t.id).unwrap();
    assert_eq!(s.data.as_ref().unwrap()["priority"], "high");
    let there = board::get_task(&a.app, None, &t.id).unwrap();
    assert_eq!(there.priority.as_deref(), Some("high"));
    assert_eq!(there.description, "Before noon");
}

/// A record made by a version without priorities has no `priority` key. Pulling it again after the upgrade (the full
/// pull of migration 0006) changes nothing and marks nothing dirty: an empty priority at the lowest stamp is the same
/// as no priority.
#[tokio::test]
async fn the_full_pull_after_the_upgrade_marks_nothing_dirty() {
    let server = FakeServer::new();
    let a = device(&server);
    a.sync().await;
    let col = board::list_columns(&a.app, None).unwrap()[0].id.clone();
    let id = uuid::Uuid::now_v7().to_string();
    server.inject(SyncRecord {
        entity: "board_tasks".into(),
        id: id.clone(),
        workspace_id: server.workspace_id.clone(),
        data: Some(json!({
            "column_id": col, "title": "From 1.0", "type_id": null, "source": "", "description": "",
            "sort_key": "V", "assignees": [], "created_at": 1, "updated_at": 1,
            "start_date": null, "due_date": null
        })),
        fields: None,
        version: 1,
        hlc: hlc_at(0),
        deleted: false,
        device_id: "v1.0-device".into(),
        server_seq: None,
        updated_at: None,
        hidden: false,
    });
    a.sync().await;
    assert_eq!(dirty(&a, "board_tasks", &id), 0);
    as_upgraded_from_1_0(&a, &id);
    let calls = server.state().pull_calls;
    a.sync().await;
    assert!(server.state().pull_calls > calls);
    assert_eq!(dirty(&a, "board_tasks", &id), 0);
    assert_eq!(pending_changes(&a.app).unwrap(), 0);
    let s = server.record("board_tasks", &id).unwrap();
    assert!(
        s.data.as_ref().unwrap().get("priority").is_none(),
        "nothing was pushed for it"
    );
}
