//! Sharing a board between two accounts (`docs/sync-protocol.md` → Projects, Projects on the client): a project
//! created offline is registered at the next sync; its owner invites someone by their Google email address, who sees
//! the invitation after a sync, joins in the app and gets the board; two members' edits of different fields of one
//! task are both kept, on both machines and on the server; and a member's personal board and notes never reach the
//! other member, whatever board they are looking at.

use serde_json::json;
use workdesk_core::account::ApiError;
use workdesk_core::board::{self, NewTask, Position, Task, TaskPatch};
use workdesk_core::notes::{self, NewNote};
use workdesk_core::projects::{self, Invitation, Invite};
use workdesk_core::sync::{self, Role, SyncRecord};

use crate::support::{
    assert_project_converged, live_ids, pull_all, pull_all_in, record, share_project, sync_round,
    two_people, Cloud, Machine,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_project_created_offline_is_registered_shared_by_email_and_edited_by_both() {
    let Some(mut cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, _ada, bo) = two_people(&cloud).await;
    let (ada_user, bo_user) = (a.user().clone(), b.user().clone());

    // Offline, Ada creates a project and puts a task on it.
    cloud.stop().await;
    let p = projects::create_project(a.store(), "Website", "WEBSITE", "").unwrap();
    assert_eq!(
        (p.role, p.registered, p.personal, p.owner_id.as_str()),
        (Role::Owner, false, false, ada_user.id.as_str()),
        "{p:?}"
    );
    let landing = board::create_task(
        a.store(),
        Some(&p.id),
        NewTask {
            title: "Landing page".into(),
            column: Some("Inprocess".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let err = a.try_sync().await.unwrap_err();
    assert_eq!(err.code(), "offline", "{err}");
    assert!(!a.project(&p.id).unwrap().registered);
    assert_eq!(
        a.pending(),
        11,
        "the project's workspace, 5 columns, 4 types and its task wait for the registration"
    );

    // Back online, the next sync registers it and pushes its board.
    cloud.start_again(true).await;
    let report = a.sync().await;
    assert_eq!(report.projects_registered, 1, "{report:?}");
    assert_eq!(a.pending(), 0);
    assert!(a.project(&p.id).unwrap().registered);
    let listed = a.client.list_projects().await.unwrap();
    assert_eq!(listed.projects.len(), 1, "{listed:?}");
    let on_server = &listed.projects[0];
    assert_eq!(
        (
            on_server.id.as_str(),
            on_server.name.as_str(),
            on_server.role,
            on_server.owner_id.as_str()
        ),
        (p.id.as_str(), "Website", Role::Owner, ada_user.id.as_str())
    );
    let records = pull_all_in(&a.client, Some(&p.id)).await;
    assert!(
        records.iter().all(|r| r.workspace_id == p.id),
        "{records:?}"
    );
    let mut column_ids: Vec<String> = a
        .project_board(&p.id)
        .columns
        .into_iter()
        .map(|c| c.id)
        .collect();
    column_ids.sort();
    assert_eq!(live_ids(&records, "board_columns"), column_ids);
    assert_eq!(live_ids(&records, "board_task_types").len(), 4);
    assert_eq!(
        live_ids(&records, "board_tasks"),
        std::slice::from_ref(&landing.id)
    );
    assert_eq!(
        record(&records, "workspaces", &p.id)
            .and_then(|r| r.data.as_ref())
            .map(|d| d["name"].clone()),
        Some(json!("Website"))
    );
    assert!(
        pull_all(&a.client)
            .await
            .iter()
            .all(|r| r.workspace_id == ada_user.workspace_id),
        "the personal workspace holds none of the project's records"
    );

    // Ada invites Bo by his email address; Ada's app lists the invitation, and Bo's shows it after a sync.
    let sent = a
        .client
        .invite(&p.id, &bo.email, Role::Manager, Some("en"))
        .await
        .unwrap();
    assert!(!sent.emailed, "the test server sends no email");
    let invite = sent.invite;
    assert_eq!(invite.email, bo.email);
    a.sync().await;
    assert_eq!(
        a.project(&p.id).unwrap().invites,
        vec![Invite {
            email: bo.email.clone(),
            invited_at: invite.invited_at,
            role: Role::Manager,
        }]
    );
    assert!(b.invitations().is_empty());
    let report = b.sync().await;
    assert!(report.projects_changed, "{report:?}");
    assert_eq!(
        b.invitations(),
        vec![Invitation {
            project_id: p.id.clone(),
            project_name: "Website".into(),
            invited_by_name: ada_user.name.clone(),
            invited_by_email: ada_user.email.clone(),
            invited_at: invite.invited_at,
            role: Role::Manager,
        }]
    );
    assert!(b.project(&p.id).is_none(), "not a member before joining");
    assert_eq!(
        b.client
            .pull_workspace(Some(&p.id), 0, 500)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );

    // Bo joins in the app; his next sync brings the board.
    let joined = b.client.join_project(&p.id).await.unwrap();
    assert_eq!(joined.role, Role::Manager);
    let report = b.sync().await;
    assert_eq!(report.projects_added, 1, "{report:?}");
    assert!(report.shared, "{report:?}");
    assert!(b.invitations().is_empty());
    let on_b = b.project(&p.id).unwrap();
    assert_eq!(
        (
            on_b.role,
            on_b.registered,
            on_b.owner_id.as_str(),
            on_b.name.as_str()
        ),
        (Role::Manager, true, ada_user.id.as_str(), "Website")
    );
    let members = |m: &Machine| {
        m.project(&p.id)
            .unwrap()
            .members
            .into_iter()
            .map(|m| (m.user_id, m.role))
            .collect::<Vec<_>>()
    };
    let both = vec![
        (ada_user.id.clone(), Role::Owner),
        (bo_user.id.clone(), Role::Manager),
    ];
    assert_eq!(members(&b), both);
    assert!(on_b.invites.is_empty());
    assert_eq!(b.task_in(&p.id, &landing.id), a.task_in(&p.id, &landing.id));
    // Ada's next sync shows Bo as a member: both see the same board, read from the same records (a project is
    // stored once, not per member).
    assert!(a.sync().await.shared);
    assert_eq!(members(&a), both);
    assert_project_converged(&a, &b, &p.id);
    assert_eq!(
        pull_all_in(&a.client, Some(&p.id)).await,
        pull_all_in(&b.client, Some(&p.id)).await
    );

    // At the same time, offline: Ada changes the task's title and due date, Bo its description and column. Every
    // change is kept, on both machines and on the server.
    let from_a = board::update_task(
        a.store(),
        Some(&p.id),
        &landing.id,
        TaskPatch {
            title: Some("Landing page v2".into()),
            due_date: Some("2026-12-24".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::update_task(
        b.store(),
        Some(&p.id),
        &landing.id,
        TaskPatch {
            description: Some("Hero, pricing, FAQ".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let from_b = board::move_task(
        b.store(),
        Some(&p.id),
        &landing.id,
        Some("Waiting confirm"),
        Position::Top,
    )
    .unwrap();
    sync_round(&a, &b).await;
    assert_project_converged(&a, &b, &p.id);
    let expected = Task {
        title: from_a.title.clone(),
        due_date: from_a.due_date.clone(),
        ..from_b.clone()
    };
    assert_eq!(a.task_in(&p.id, &landing.id), expected);
    assert_eq!(b.task_in(&p.id, &landing.id), expected);
    assert_eq!(
        (
            expected.title.as_str(),
            expected.due_date.as_deref(),
            expected.description.as_str(),
            expected.column_name.as_str()
        ),
        (
            "Landing page v2",
            Some("2026-12-24"),
            "Hero, pricing, FAQ",
            "Waiting confirm"
        )
    );
    let records = pull_all_in(&b.client, Some(&p.id)).await;
    let on_server = record(&records, "board_tasks", &landing.id).expect("the task's record");
    let data = on_server.data.as_ref().expect("live");
    assert_eq!(data["title"], "Landing page v2");
    assert_eq!(data["due_date"], "2026-12-24");
    assert_eq!(data["description"], "Hero, pricing, FAQ");
    assert_eq!(data["column_id"], expected.column_id.as_str());
    assert_eq!(data["sort_key"], expected.sort_key.as_str());
    let stamps = on_server.fields.as_ref().expect("field stamps");
    let (a_device, b_device) = (a.device_id(), b.device_id());
    for key in ["title", "due_date"] {
        assert!(
            stamps[key].ends_with(&format!("/{a_device}")),
            "{key} is Ada's change: {stamps:?}"
        );
    }
    for key in ["description", "column_id", "updated_at"] {
        assert!(
            stamps[key].ends_with(&format!("/{b_device}")),
            "{key} is Bo's change: {stamps:?}"
        );
    }
    // The task was alone in its column and the target column was empty, so the move kept its sort key. Only the
    // columns an update really changes are stamped, so the sort key keeps the stamp it got when Ada created the task.
    assert_eq!(from_b.sort_key, landing.sort_key);
    assert_eq!(
        stamps["sort_key"], stamps["created_at"],
        "an unchanged sort key keeps its stamp: {stamps:?}"
    );
    assert_eq!(
        on_server.device_id, b_device,
        "the record's stamp is the later change's"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_members_personal_board_and_notes_never_reach_the_other_member() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (mut a, mut b, _ada, _bo) = two_people(&cloud).await;
    let (ada_user, bo_user) = (a.user().clone(), b.user().clone());
    let p = share_project(&mut a, &mut b, "Website").await;

    // Bo writes on his personal board and in his notes, also while the project is the board his app shows (notes
    // always belong to the personal workspace).
    let private_task = board::create_task(
        b.store(),
        Some(&bo_user.workspace_id),
        NewTask {
            title: "Bo's private task".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let diary = notes::create_note(
        b.store(),
        NewNote {
            title: Some("Bo's diary".into()),
            body: Some("private".into()),
            pinned: None,
        },
    )
    .unwrap();
    projects::set_current_project(b.store(), &p).unwrap();
    let on_the_project = notes::create_note(
        b.store(),
        NewNote {
            title: Some("Written while looking at the project".into()),
            body: Some("still private".into()),
            pinned: None,
        },
    )
    .unwrap();
    let shared_task = board::create_task(
        b.store(),
        None,
        NewTask {
            title: "Bo's task for the team".into(),
            ..Default::default()
        },
    )
    .unwrap();
    sync_round(&b, &a).await;
    a.sync().await;

    // Ada gets the project's task and nothing else of Bo's.
    assert_eq!(
        a.task_in(&p, &shared_task.id).title,
        "Bo's task for the team"
    );
    assert!(!a.holds_task(&private_task.id));
    assert!(a.notes().is_empty() && a.note_trash().is_empty());
    assert!(a.find_note(&diary.id).is_none());
    assert!(a.find_note(&on_the_project.id).is_none());
    assert_eq!(
        a.projects()
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        [ada_user.workspace_id.as_str(), p.as_str()]
    );
    assert_project_converged(&a, &b, &p);

    // Nor on the server: Ada's two streams hold none of it, and Bo's personal workspace is no stream of hers.
    let private_ids = [&private_task.id, &diary.id, &on_the_project.id];
    let personal = pull_all(&a.client).await;
    let project = pull_all_in(&a.client, Some(&p)).await;
    for r in personal.iter().chain(&project) {
        assert!(
            r.workspace_id == ada_user.workspace_id || r.workspace_id == p,
            "{r:?}"
        );
        assert!(!private_ids.contains(&&r.id), "Ada read Bo's {r:?}");
    }
    assert!(project.iter().all(|r| r.entity != "notes"));
    assert_eq!(
        a.client
            .pull_workspace(Some(&bo_user.workspace_id), 0, 500)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );
    // Bo's notes are on his own account.
    let bo_notes = live_ids(&pull_all(&b.client).await, "notes");
    let mut expected = vec![diary.id.clone(), on_the_project.id.clone()];
    expected.sort();
    assert_eq!(bo_notes, expected);

    // And no note can be put into a project.
    let err = b
        .client
        .push_records(&[SyncRecord {
            entity: "notes".into(),
            id: uuid::Uuid::new_v4().to_string(),
            workspace_id: p.clone(),
            data: Some(json!({
                "title": "Smuggled", "body": "into the project", "pinned": 0, "created_at": 1, "updated_at": 1
            })),
            fields: None,
            version: 1,
            hlc: sync::hlc::clock().tick().to_string(),
            deleted: false,
            device_id: b.device_id(),
            server_seq: None,
            updated_at: None,
            hidden: false,
        }])
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Validation { fields, .. } if fields.contains_key("records[0].entity")),
        "{err:?}"
    );
    assert_eq!(pull_all_in(&a.client, Some(&p)).await, project);
}
