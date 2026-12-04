//! Projects end to end through the in-memory server (`docs/sync-protocol.md` → Projects, Projects on the client,
//! Sync cycle): create offline → register → push, join on another account's device (placeholder → pull), edits
//! merged per field, owner-only changes, removal without pushing purges, `refused` and `404`, moving tasks between
//! boards, and the protocol-2 → 3 re-pull.

mod support;

use std::sync::Arc;

use support::{assert_same_data, device, Device, FakeServer};
use workdesk_core::board::{self, NewTask, Position, TaskFilter, TaskPatch};
use workdesk_core::projects;
use workdesk_core::sync::{self, Role, SyncRecord};

fn task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..Default::default()
    }
}

/// Everything of `ws` this device still holds: rows of every board table, pending purges, staged records and the
/// `projects` row.
fn traces(d: &Device, ws: &str) -> i64 {
    let mut n = d.count(&format!(
        "SELECT count(*) FROM workspaces WHERE id = '{ws}'"
    ));
    for table in [
        "people",
        "board_columns",
        "board_task_types",
        "board_tasks",
        "notes",
        "sync_purged",
        "projects",
    ] {
        n += d.count(&format!(
            "SELECT count(*) FROM {table} WHERE workspace_id = '{ws}'"
        ));
    }
    n + d.count(&format!(
        "SELECT count(*) FROM sync_inbox WHERE json_extract(record, '$.workspace_id') = '{ws}'"
    ))
}

fn titles(d: &Device, project: &str) -> Vec<String> {
    board::list_tasks(&d.app, Some(project), &TaskFilter::default())
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

/// A raw connection with the stamping functions, as another process would write.
fn raw(d: &Device) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open(&d.path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(0))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| {
        Ok(sync::hlc::clock().tick().to_string())
    })
    .unwrap();
    sync::stamp::register_fields_function(&conn).unwrap();
    conn
}

/// Ada owns "Website" (registered and pushed); Bo, invited, has joined it on his device.
struct Team {
    ada: Arc<FakeServer>,
    bo: Arc<FakeServer>,
    a: Device,
    b: Device,
    project: String,
}

async fn team() -> Team {
    let ada = FakeServer::new();
    let bo = ada.other_account("bo@example.com");
    let mut a = device(&ada);
    let b = device(&bo);
    a.sync().await;
    b.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    a.sync().await;
    ada.invite(&p.id, "bo@example.com");
    b.sync().await;
    bo.join(&p.id);
    b.sync().await;
    Team {
        ada,
        bo,
        a,
        b,
        project: p.id,
    }
}

#[tokio::test]
async fn a_project_created_offline_is_registered_then_pushed() {
    let ada = FakeServer::new();
    let mut a = device(&ada);
    a.sync().await;
    ada.state().projects_offline = true;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    assert_eq!(p.role, Role::Owner);
    assert_eq!(p.owner_id, ada.user.id, "the account seen by the last sync");
    assert_eq!(p.members.len(), 1);
    assert!(!p.registered);
    board::create_task(&mut a.app, Some("website"), task("Landing page")).unwrap();

    // The server can't be asked: the cycle goes on with the personal workspace; the project's rows wait.
    let rep = a.sync().await;
    assert_eq!(rep.projects_registered, 0);
    assert!(ada.records_of(&p.id).is_empty());
    assert!(sync::pending_changes(&a.app).unwrap() > 0);

    ada.state().projects_offline = false;
    let rep = a.sync().await;
    assert_eq!(rep.projects_registered, 1, "{rep:?}");
    assert!(projects::resolve_project(&a.app, &p.id).unwrap().registered);
    assert_eq!(ada.live_in(&p.id, "board_columns").len(), 5);
    assert_eq!(ada.live_in(&p.id, "board_task_types").len(), 4);
    assert_eq!(ada.live_in(&p.id, "board_tasks").len(), 1);
    assert_eq!(
        ada.record("workspaces", &p.id).unwrap().data.unwrap()["name"],
        "Website"
    );
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0);
    assert!(
        titles(&a, "Personal").is_empty(),
        "the personal board is apart"
    );

    // Ada's second device gets the project from the refresh (placeholder) and the pull of the same cycle.
    let a2 = device(&ada);
    let rep = a2.sync().await;
    assert_eq!(rep.projects_added, 1);
    let on_a2 = projects::resolve_project(&a2.app, "Website").unwrap();
    assert_eq!((on_a2.role, on_a2.registered), (Role::Owner, true));
    assert_eq!(titles(&a2, "Website"), ["Landing page"]);
    a.sync().await;
    assert_same_data(&a, &a2);
}

#[tokio::test]
async fn a_member_joins_and_edits_merge_per_field() {
    let ada = FakeServer::new();
    let bo = ada.other_account("bo@example.com");
    let mut a = device(&ada);
    let mut b = device(&bo);
    a.sync().await;
    b.sync().await;
    let p = projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    a.sync().await;
    ada.invite(&p.id, "bo@example.com");

    let rep = b.sync().await;
    assert!(rep.projects_changed);
    let inv = projects::invitations(&b.app).unwrap();
    assert_eq!(inv.len(), 1);
    assert_eq!(
        (
            inv[0].project_name.as_str(),
            inv[0].invited_by_email.as_str()
        ),
        ("Website", "ada@example.com")
    );
    assert_eq!(projects::list_projects(&b.app).unwrap().len(), 1);

    bo.join(&p.id);
    let rep = b.sync().await;
    assert_eq!(rep.projects_added, 1);
    assert!(
        rep.shared,
        "a project with another member: synced more often"
    );
    assert!(projects::invitations(&b.app).unwrap().is_empty());
    let on_b = projects::resolve_project(&b.app, "website").unwrap();
    assert_eq!(on_b.role, Role::Manager);
    assert_eq!(on_b.name, "Website");
    assert_eq!(on_b.members.len(), 2);
    assert_eq!(board::list_columns(&b.app, Some(&p.id)).unwrap().len(), 5);

    // Bo adds a task; Ada sees it.
    let t = board::create_task(&mut b.app, Some(&p.id), task("From Bo")).unwrap();
    b.sync().await;
    let rep = a.sync().await;
    assert!(rep.shared);
    assert_eq!(titles(&a, "Website"), ["From Bo"]);
    // A task id of another board is refused with the board's name.
    let e = board::get_task(&b.app, None, &t.id).unwrap_err();
    assert!(e.to_string().contains("Website"), "{e}");

    // Both change the task at once, different fields: both changes stay.
    board::update_task(
        &mut a.app,
        Some(&p.id),
        &t.id,
        TaskPatch {
            description: Some("Ada's notes".into()),
            due_date: Some("2026-03-14".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::move_task(&mut b.app, Some(&p.id), &t.id, Some("Done"), Position::Top).unwrap();
    a.sync().await;
    b.sync().await;
    a.sync().await;
    for d in [&a, &b] {
        let got = board::get_task(&d.app, Some(&p.id), &t.id).unwrap();
        assert_eq!(got.description, "Ada's notes");
        assert_eq!(got.due_date.as_deref(), Some("2026-03-14"));
        assert_eq!(got.column_name, "Done");
        assert_eq!(sync::pending_changes(&d.app).unwrap(), 0);
    }

    // Only the owner renames the project.
    let e = projects::rename_project(&mut b.app, &p.id, "Mine").unwrap_err();
    assert_eq!(e.code(), "not_owner");
    assert!(e.to_string().contains("ada@example.com"), "{e}");
    projects::rename_project(&mut a.app, &p.id, "Site").unwrap();
    a.sync().await;
    b.sync().await;
    assert_eq!(
        projects::resolve_project(&b.app, &p.id).unwrap().name,
        "Site"
    );

    // An editor's change of the name that slipped past core (another writer) is rejected and replaced.
    raw(&b)
        .execute(
            "UPDATE workspaces SET name = 'Hacked' WHERE id = ?1",
            [&p.id],
        )
        .unwrap();
    let rep = b.sync().await;
    assert_eq!(rep.rejected, 1, "{rep:?}");
    assert_eq!(
        projects::resolve_project(&b.app, &p.id).unwrap().name,
        "Site"
    );
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);

    // A pulled record whose id is a row of another workspace here is dropped, never merged into it.
    let mine = board::create_task(&mut b.app, Some("Personal"), task("Private")).unwrap();
    b.sync().await;
    let mut forged: SyncRecord = bo.record("board_tasks", &mine.id).unwrap();
    forged.workspace_id = p.id.clone();
    forged.hlc = sync::hlc::clock().tick().to_string();
    forged.fields = None;
    forged.data.as_mut().unwrap()["title"] = "Hijacked".into();
    ada.inject(forged);
    let rep = b.sync().await;
    assert!(rep.skipped >= 1, "{rep:?}");
    assert_eq!(
        board::get_task(&b.app, Some("Personal"), &mine.id)
            .unwrap()
            .title,
        "Private"
    );
}

#[tokio::test]
async fn a_removed_member_drops_the_project_without_pushing_anything() {
    let Team {
        ada,
        bo,
        mut a,
        mut b,
        project,
    } = team().await;
    projects::set_current_project(&mut b.app, &project).unwrap();
    // Bo works offline in the project (the current one), then Ada removes him.
    board::create_task(&mut b.app, None, task("Unpushed")).unwrap();
    let col = board::list_columns(&b.app, None).unwrap()[0].id.clone();
    board::rename_column(&mut b.app, None, &col, "Backlog").unwrap();
    ada.remove_member(&project, &bo.user.id);

    let before = ada.state().pushed.len();
    let rep = b.sync().await;
    assert_eq!(rep.projects_removed, 1);
    assert_eq!(traces(&b, &project), 0, "every row of the project is gone");
    let pushed = ada.state().pushed[before..].to_vec();
    assert!(
        pushed.iter().all(|r| r.workspace_id != project),
        "nothing of the project is pushed: {pushed:?}"
    );
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
    assert!(
        projects::current_project(&b.app).unwrap().personal,
        "the current project falls back to the personal board"
    );
    // Ada's board is intact.
    a.sync().await;
    let names: Vec<String> = board::list_columns(&a.app, Some(&project))
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert!(!names.contains(&"Backlog".to_string()));
    assert_eq!(names.len(), 5);
    assert!(titles(&a, &project).is_empty());
    let _ = &mut a;
}

#[tokio::test]
async fn records_of_a_project_left_meanwhile_are_refused_then_the_project_goes() {
    let Team {
        ada,
        bo,
        mut b,
        project,
        ..
    } = team().await;
    board::create_task(&mut b.app, Some(&project), task("Late")).unwrap();
    ada.remove_member(&project, &bo.user.id);
    // Bo's device can't refresh its projects: it still believes it is a member.
    ada.state().projects_offline = true;
    let rep = b.sync().await;
    assert!(rep.refused >= 1, "{rep:?}");
    assert_eq!(
        titles(&b, &project),
        ["Late"],
        "a refused row is left as it is"
    );
    assert!(sync::pending_changes(&b.app).unwrap() > 0);
    // The project's pull answered 404 and was skipped; the cycle itself succeeded.
    assert!(ada.state().pull_workspaces.contains(&Some(project.clone())));

    ada.state().projects_offline = false;
    let rep = b.sync().await;
    assert_eq!(rep.projects_removed, 1);
    assert_eq!(traces(&b, &project), 0);
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
}

#[tokio::test]
async fn a_deleted_project_disappears_from_every_device() {
    let Team {
        ada, a, b, project, ..
    } = team().await;
    ada.delete_project(&project);
    assert_eq!(a.sync().await.projects_removed, 1);
    assert_eq!(b.sync().await.projects_removed, 1);
    assert_eq!(traces(&a, &project), 0);
    assert_eq!(traces(&b, &project), 0);
    assert!(!b.sync().await.shared);
}

#[tokio::test]
async fn moving_a_task_to_another_project_makes_a_new_one_there() {
    let ada = FakeServer::new();
    let mut a = device(&ada);
    a.sync().await;
    projects::create_project(&mut a.app, "Website", "WEBSITE", "").unwrap();
    board::create_type(&mut a.app, Some("Personal"), "Spike", Some("orange")).unwrap();
    let t = board::create_task(
        &mut a.app,
        Some("Personal"),
        NewTask {
            title: "Research".into(),
            column: Some("Done".into()),
            task_type: Some("Spike".into()),
            source: "Slack".into(),
            description: "## Links".into(),
            assignees: vec!["An".into(), "Bình".into()],
            start_date: Some("2026-03-01".into()),
            due_date: Some("2026-03-14".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let moved =
        board::move_task_to_project(&mut a.app, Some("Personal"), &t.id, "website").unwrap();
    assert_ne!(moved.id, t.id);
    assert_eq!(
        (
            moved.title.as_str(),
            moved.source.as_str(),
            moved.description.as_str()
        ),
        ("Research", "Slack", "## Links")
    );
    assert_eq!(moved.column_name, "Done", "the column of the same name");
    assert_eq!(moved.type_name.as_deref(), Some("Spike"), "created there");
    assert_eq!(moved.type_color.as_deref(), Some("orange"));
    assert!(
        moved.assignees.is_empty(),
        "a project's tasks go to its members only, and An and Bình aren't (D123)"
    );
    assert_eq!(
        (moved.number, moved.code.as_str()),
        (Some(1), "WEBSITE-00001"),
        "the project's first number (D119)"
    );
    assert_eq!(moved.start_date.as_deref(), Some("2026-03-01"));
    assert_eq!(moved.due_date.as_deref(), Some("2026-03-14"));
    assert_eq!(moved.created_at, t.created_at);
    assert!(
        board::get_task(&a.app, Some("Personal"), &t.id)
            .unwrap()
            .deleted,
        "the original is in its board's trash"
    );
    assert_eq!(titles(&a, "Website"), ["Research"]);

    let e =
        board::move_task_to_project(&mut a.app, Some("Website"), &moved.id, "Website").unwrap_err();
    assert!(e.to_string().contains("already in"), "{e}");
    let e =
        board::move_task_to_project(&mut a.app, Some("Personal"), &t.id, "Website").unwrap_err();
    assert!(e.to_string().contains("trash"), "{e}");
    let e =
        board::move_task_to_project(&mut a.app, Some("Website"), &moved.id, "Nowhere").unwrap_err();
    assert!(
        e.to_string().contains("Valid projects: Personal, Website"),
        "{e}"
    );

    a.sync().await;
    let project = projects::resolve_project(&a.app, "Website").unwrap();
    assert_eq!(ada.live_in(&project.id, "board_tasks").len(), 1);
    assert_eq!(ada.live_in(&project.id, "board_task_types").len(), 5);
}

#[tokio::test]
async fn a_cursor_from_protocol_2_is_pulled_again_without_conflicts() {
    let server = FakeServer::new();
    let mut a = device(&server);
    a.sync().await;
    board::create_task(&mut a.app, None, task("Before the upgrade")).unwrap();
    a.sync().await;
    let b = device(&server);
    b.sync().await;
    // As a protocol-2 build left it.
    let conn = rusqlite::Connection::open(&b.path).unwrap();
    conn.execute(
        "UPDATE sync_state SET value = '2' WHERE key = 'pull_protocol'",
        [],
    )
    .unwrap();
    drop(conn);
    let cursor = server.seq();
    assert_eq!(
        b.state("last_pulled_seq").as_deref(),
        Some(cursor.to_string().as_str())
    );

    let calls = server.state().pull_log.len();
    let rep = b.sync().await;
    assert_eq!(server.state().pull_log[calls], 0, "pulled from the start");
    assert_eq!(
        b.state("pull_protocol").as_deref(),
        Some(workdesk_core::sync::PROTOCOL_VERSION.to_string().as_str())
    );
    assert_eq!((rep.pushed, rep.applied, rep.merged), (0, 0, 0), "{rep:?}");
    assert!(rep.clean > 0, "known records only: {rep:?}");
    assert_eq!(sync::pending_changes(&b.app).unwrap(), 0);
    assert_same_data(&a, &b);
    // Once: the next cycle pulls from the cursor.
    let calls = server.state().pull_log.len();
    let cursor = server.seq();
    b.sync().await;
    let since = server.state().pull_log[calls];
    assert_eq!(since, cursor);
}
