//! Membership changes of a shared board (`docs/sync-protocol.md` → Projects, Projects on the client → Refresh): a
//! member who leaves loses the project at the next sync, unpushed edits included, and nothing is purged for the owner;
//! a member the owner removes loses it at the next sync, also when that sync's push is already on its way (the push is
//! `refused`); a deleted project disappears from every member and every device; and only the owner invites, cancels
//! invitations, removes members, renames and deletes (`403` / `not_owner` for an editor).

use std::sync::Arc;

use serde_json::json;
use workdesk_core::account::ApiError;
use workdesk_core::board::{
    self, FieldKind, FieldOptionInput, NewTask, NewTaskUpdate, TaskFilter, TaskPatch,
};
use workdesk_core::projects;
use workdesk_core::sync::{self, Role, SyncRecord};

use crate::support::{
    assert_project_converged, pull_all_in, share_project, sync_round, two_people, Cloud, Gate,
    Gated, GoogleUser, Import, Machine, ProjectBoard,
};

fn task(m: &mut Machine, project: &str, title: &str) -> board::Task {
    board::create_task(
        m.store(),
        Some(project),
        NewTask {
            title: title.into(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn retitle(m: &mut Machine, project: &str, id: &str, title: &str) {
    board::update_task(
        m.store(),
        Some(project),
        id,
        TaskPatch {
            title: Some(title.into()),
            ..Default::default()
        },
    )
    .unwrap();
}

/// `(user id, role)` of the project's members as `m` shows them.
fn members(m: &Machine, project: &str) -> Vec<(String, Role)> {
    m.project(project)
        .unwrap_or_else(|| panic!("{} does not hold {project}", m.name))
        .members
        .into_iter()
        .map(|m| (m.user_id, m.role))
        .collect()
}

/// `m` holds nothing of the project any more: it is not listed, the board API does not know it, none of `tasks` is
/// left on any board, and nothing waits to be pushed.
fn assert_gone(m: &mut Machine, project: &str, tasks: &[&str]) {
    assert!(
        m.project(project).is_none(),
        "{} still lists {project}",
        m.name
    );
    let err = board::list_tasks(m.store(), Some(project), &TaskFilter::default()).unwrap_err();
    assert_eq!(err.code(), "not_found", "{}: {err}", m.name);
    for id in tasks {
        assert!(!m.holds_task(id), "{} still holds the task {id}", m.name);
    }
    assert_eq!(
        m.pending(),
        0,
        "{}: nothing of the project is pushed",
        m.name
    );
}

/// The server answers a project route with `403 forbidden`.
fn assert_forbidden<T: std::fmt::Debug>(what: &str, result: Result<T, ApiError>) {
    let err = result.expect_err(what);
    assert_eq!(
        (err.status(), err.code()),
        (Some(403), "forbidden"),
        "{what}: {err:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_who_leaves_loses_the_project_and_the_owner_keeps_everything() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ..) = two_people(&cloud).await;
    let ada_id = a.user().id.clone();
    let p = share_project(&mut a, &mut b, "Website").await;

    // Both have put things on the board: tasks, a custom field and its value, an update.
    let from_a = task(&mut a, &p, "From Ada");
    a.sync().await;
    b.sync().await;
    let from_b = task(&mut b, &p, "From Bo");
    board::create_field(
        b.store(),
        Some(&p),
        "Priority",
        FieldKind::Select,
        vec![FieldOptionInput {
            name: "High".into(),
            ..Default::default()
        }],
    )
    .unwrap();
    board::set_field_value(b.store(), Some(&p), &from_a.id, "Priority", json!("High")).unwrap();
    board::add_task_update(
        b.store(),
        Some(&p),
        &from_b.id,
        NewTaskUpdate {
            text: "Started".into(),
            author: "Bo".into(),
            ..Default::default()
        },
    )
    .unwrap();
    sync_round(&b, &a).await;
    assert_project_converged(&a, &b, &p);
    let before = a.project_board(&p);
    let on_server = pull_all_in(&a.client, Some(&p)).await;
    assert!(on_server.iter().all(|r| r.data.is_some()));

    // Bo changes a task without syncing, then leaves in the app: his next sync removes the project and its unpushed
    // change with it, and pushes nothing for it.
    retitle(&mut b, &p, &from_a.id, "Renamed by Bo just before leaving");
    b.client.leave_project(&p).await.unwrap();
    let report = b.sync().await;
    assert_eq!(
        (report.projects_removed, report.pushed),
        (1, 0),
        "{report:?}"
    );
    assert_gone(&mut b, &p, &[&from_a.id, &from_b.id]);
    assert_eq!(b.projects().len(), 1, "only Bo's personal board is left");
    assert_eq!(
        b.client
            .pull_workspace(Some(&p), 0, 500)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );

    // Nothing was purged: the server holds the board as it was, and Ada keeps all of it; only Bo left the members.
    assert_eq!(pull_all_in(&a.client, Some(&p)).await, on_server);
    let report = a.sync().await;
    assert!(!report.shared, "{report:?}");
    assert_eq!(members(&a, &p), [(ada_id, Role::Owner)]);
    // Bo's person stays on the board, no longer a member (D107).
    let owner_person = before
        .members
        .iter()
        .find(|m| m.role == Role::Owner)
        .map(|m| m.person_id.clone())
        .expect("the owner");
    let people = before
        .people
        .iter()
        .map(|person| board::Person {
            member: person.member && person.id == owner_person,
            ..person.clone()
        })
        .collect();
    assert_eq!(
        a.project_board(&p),
        ProjectBoard {
            members: before
                .members
                .iter()
                .filter(|m| m.role == Role::Owner)
                .cloned()
                .collect(),
            people,
            ..before
        }
    );
    assert_eq!(a.task_in(&p, &from_a.id).title, "From Ada");
    assert_eq!(a.pending(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_removed_member_loses_the_project_at_the_next_sync() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, _ada, bo) = two_people(&cloud).await;
    let (ada_id, bo_id) = (a.user().id.clone(), b.user().id.clone());
    let p = share_project(&mut a, &mut b, "Website").await;
    let shared = task(&mut a, &p, "Shared task");
    a.sync().await;
    b.sync().await;
    assert_project_converged(&a, &b, &p);

    // Ada removes Bo: his next sync removes the project.
    a.client.remove_member(&p, &bo_id).await.unwrap();
    let report = b.sync().await;
    assert_eq!(report.projects_removed, 1, "{report:?}");
    assert_gone(&mut b, &p, &[&shared.id]);
    a.sync().await;
    assert_eq!(members(&a, &p), [(ada_id.clone(), Role::Owner)]);

    // Invited again, Bo joins again and gets the whole board back.
    a.client
        .invite(&p, &bo.email, Role::Manager, None)
        .await
        .unwrap();
    b.sync().await;
    b.client.join_project(&p).await.unwrap();
    let report = b.sync().await;
    assert_eq!(report.projects_added, 1, "{report:?}");
    a.sync().await;
    assert_project_converged(&a, &b, &p);
    let on_server = pull_all_in(&a.client, Some(&p)).await;

    // Bo edits the task and syncs; his push is on its way (the cycle's refresh still listed the project) when Ada
    // removes him. The server refuses the record (`not_member`), and the same cycle refreshes the projects and
    // removes this one.
    let gate = Gate::default();
    b.use_transport(Arc::new(Gated {
        inner: b.client.clone(),
        gate: gate.clone(),
    }));
    retitle(&mut b, &p, &shared.id, "Bo's last edit");
    let engine = b.engine();
    let cycle = tokio::spawn(async move { engine.sync_once().await });
    gate.arrived(1).await;
    a.client.remove_member(&p, &bo_id).await.unwrap();
    gate.open();
    let report = cycle.await.unwrap().expect("Bo's sync");
    assert_eq!(
        (
            report.pushed,
            report.accepted,
            report.merged,
            report.rejected,
            report.refused,
            report.projects_removed
        ),
        (1, 0, 0, 0, 1, 1),
        "{report:?}"
    );
    assert_gone(&mut b, &p, &[&shared.id]);
    assert_eq!(
        pull_all_in(&a.client, Some(&p)).await,
        on_server,
        "nothing of Bo's refused push was stored"
    );
    a.sync().await;
    assert_eq!(a.task_in(&p, &shared.id).title, "Shared task");
    assert_eq!(members(&a, &p), [(ada_id, Role::Owner)]);

    // Membership is checked on every request: Bo's pushes to the project are refused, its pulls are `404`.
    let resp = b
        .client
        .push_records(&[SyncRecord {
            entity: "board_tasks".into(),
            id: shared.id.clone(),
            workspace_id: p.clone(),
            data: Some(json!({ "title": "Sneaked in" })),
            fields: None,
            version: 9,
            hlc: sync::hlc::clock().tick().to_string(),
            deleted: false,
            device_id: b.device_id(),
            server_seq: None,
            updated_at: None,
            hidden: false,
        }])
        .await
        .unwrap();
    assert!(
        resp.accepted.is_empty() && resp.merged.is_empty() && resp.rejected.is_empty(),
        "{resp:?}"
    );
    assert_eq!(resp.refused.len(), 1, "{resp:?}");
    assert_eq!(
        (
            resp.refused[0].workspace_id.as_str(),
            resp.refused[0].reason.as_str()
        ),
        (p.as_str(), "not_member")
    );
    assert_eq!(
        b.client
            .pull_workspace(Some(&p), 0, 500)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );
    assert_eq!(pull_all_in(&a.client, Some(&p)).await, on_server);
    // Bo's later syncs have nothing to do with it.
    let report = b.sync().await;
    assert_eq!(
        (
            report.pushed,
            report.projects_added,
            report.projects_removed
        ),
        (0, 0, 0),
        "{report:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deleted_project_disappears_for_every_member_and_device() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ada, _bo) = two_people(&cloud).await;
    let p = share_project(&mut a, &mut b, "Website").await;
    // Ada's second computer gets the project at its first sync.
    let mut a2 = Machine::new("A2", &cloud);
    a2.sign_in(&cloud, &ada, Import::No).await;
    let report = a2.sync().await;
    assert!(!report.seeded, "{report:?}");
    assert_eq!(report.projects_added, 1, "{report:?}");
    let doomed = task(&mut b, &p, "Doomed");
    board::add_task_update(
        b.store(),
        Some(&p),
        &doomed.id,
        NewTaskUpdate {
            text: "Not for long".into(),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    a2.sync().await;
    assert_project_converged(&a, &b, &p);
    assert_project_converged(&a, &a2, &p);
    let personal = [a.board(), a2.board(), b.board()];

    // Bo has an unpushed change when Ada deletes the project.
    retitle(&mut b, &p, &doomed.id, "Edited by Bo, never pushed");
    a.client.delete_project(&p).await.unwrap();
    for m in [&mut a, &mut a2, &mut b] {
        let report = m.sync().await;
        assert_eq!(
            (report.projects_removed, report.pushed),
            (1, 0),
            "{}: {report:?}",
            m.name
        );
        assert_gone(m, &p, &[&doomed.id]);
    }
    assert_eq!(
        [a.board(), a2.board(), b.board()],
        personal,
        "the personal boards are untouched"
    );

    // The server knows it no more, for anyone.
    for m in [&a, &b] {
        let listed = m.client.list_projects().await.unwrap();
        assert!(
            listed.projects.is_empty() && listed.invitations.is_empty(),
            "{}: {listed:?}",
            m.name
        );
        assert_eq!(
            m.client
                .pull_workspace(Some(&p), 0, 500)
                .await
                .unwrap_err()
                .code(),
            "not_found",
            "{}",
            m.name
        );
    }
    assert_eq!(
        b.client.join_project(&p).await.unwrap_err().code(),
        "not_found"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_the_owner_manages_the_project() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, ada, _bo) = two_people(&cloud).await;
    let ada_id = a.user().id.clone();
    let p = share_project(&mut a, &mut b, "Website").await;
    let carol = GoogleUser::new("carol");
    a.client
        .invite(&p, &carol.email, Role::Manager, None)
        .await
        .unwrap();
    a.sync().await;
    b.sync().await;
    assert_project_converged(&a, &b, &p);
    assert_eq!(
        b.project(&p)
            .unwrap()
            .invites
            .iter()
            .map(|i| i.email.as_str())
            .collect::<Vec<_>>(),
        [carol.email.as_str()],
        "members see the pending invitations"
    );
    let before = a.project_board(&p);
    let on_server = pull_all_in(&a.client, Some(&p)).await;

    // Bo, an editor, can't invite, cancel an invitation, remove a member or delete the project.
    assert_forbidden(
        "invite",
        b.client
            .invite(&p, "dan@example.com", Role::Manager, None)
            .await,
    );
    assert_forbidden(
        "cancel an invitation",
        b.client.cancel_invite(&p, &carol.email).await,
    );
    assert_forbidden(
        "remove the owner",
        b.client.remove_member(&p, &ada_id).await,
    );
    assert_forbidden("delete the project", b.client.delete_project(&p).await);
    // Bo's app refuses the owner's changes itself, and says who the owner is.
    for err in [
        projects::rename_project(b.store(), &p, "Bo's now").unwrap_err(),
        projects::delete_unregistered_project(b.store(), &p).unwrap_err(),
    ] {
        assert_eq!(err.code(), "not_owner", "{err}");
        assert!(err.to_string().contains(&ada.email), "{err}");
    }
    // And the server rejects a rename pushed by an editor, answering with the owner's name.
    let resp = b
        .client
        .push_records(&[SyncRecord {
            entity: "workspaces".into(),
            id: p.clone(),
            workspace_id: p.clone(),
            data: Some(json!({ "name": "Bo's now", "created_at": 1, "updated_at": 1 })),
            fields: None,
            version: 9,
            hlc: sync::hlc::clock().tick().to_string(),
            deleted: false,
            device_id: b.device_id(),
            server_seq: None,
            updated_at: None,
            hidden: false,
        }])
        .await
        .unwrap();
    assert!(
        resp.accepted.is_empty() && resp.merged.is_empty() && resp.refused.is_empty(),
        "{resp:?}"
    );
    assert_eq!(resp.rejected.len(), 1, "{resp:?}");
    assert_eq!(
        resp.rejected[0]
            .server_record
            .data
            .as_ref()
            .map(|d| d["name"].clone()),
        Some(json!("Website"))
    );

    // Nothing changed, for either of them.
    a.sync().await;
    b.sync().await;
    assert_eq!(a.project_board(&p), before);
    assert_project_converged(&a, &b, &p);
    assert_eq!(pull_all_in(&a.client, Some(&p)).await, on_server);
    assert_eq!(b.project(&p).unwrap().role, Role::Manager);

    // The owner can: cancel Carol's invitation, and every member's app shows it gone.
    a.client.cancel_invite(&p, &carol.email).await.unwrap();
    a.sync().await;
    b.sync().await;
    assert!(a.project(&p).unwrap().invites.is_empty());
    assert_project_converged(&a, &b, &p);
}
