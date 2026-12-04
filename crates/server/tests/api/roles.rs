//! Project roles (protocol 4, docs/sync-protocol.md → Projects → Roles): managers change everything but the project's
//! own record, developers see and change only the tasks assigned to their member person.

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;
use workdesk_server::projects::member_person_id;

use crate::common::*;

fn in_project(project: &str, entity: &str, id: &str, h: &str, dev: &str, data: Value) -> Value {
    record_in(project, entity, id, h, dev, data)
}

fn person_of(project: &str, s: &Session) -> String {
    member_person_id(Uuid::parse_str(project).expect("project id"), s.user_id()).to_string()
}

/// A pull of the project `p` in protocol `version`.
async fn pull_in_project(api: &Api, version: &str, token: &str, p: &str, since: i64) -> Resp {
    api.request(
        Method::GET,
        &format!("/v1/sync/pull?workspace={p}&since={since}"),
        Some(token),
        None,
        &[("workdesk-protocol", version)],
    )
    .await
}

/// Every record of `p` the member pulls from `since` on, all pages.
async fn pull_from(api: &Api, s: &Session, p: &str, since: i64) -> (Vec<Value>, i64) {
    let (mut all, mut cursor) = (Vec::new(), since);
    loop {
        let page = api.pull_ws(&s.access, p, cursor, None).await;
        all.extend(page["records"].as_array().expect("records").iter().cloned());
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            return (all, cursor);
        }
    }
}

fn find<'a>(records: &'a [Value], id: &str) -> Option<&'a Value> {
    records.iter().rev().find(|r| r["id"] == id)
}

fn hidden(records: &[Value], id: &str) -> bool {
    let r = find(records, id).unwrap_or_else(|| panic!("{id} not pulled"));
    r["hidden"] == true && r["data"].is_null() && r.get("fields").is_none()
}

fn visible(records: &[Value], id: &str) -> bool {
    let r = find(records, id).unwrap_or_else(|| panic!("{id} not pulled"));
    r.get("hidden").is_none() && r["data"].is_object()
}

async fn invite_as(api: &Api, owner: &Session, p: &str, email: &str, role: &str) -> Resp {
    api.post_auth(
        &format!("/v1/projects/{p}/invites"),
        &owner.access,
        Some(json!({ "email": email, "role": role })),
    )
    .await
}

async fn set_role(api: &Api, by: &Session, p: &str, member: &Session, role: &str) -> Resp {
    api.request(
        Method::PATCH,
        &format!("/v1/projects/{p}/members/{}", member.user_id()),
        Some(&by.access),
        Some(json!({ "role": role })),
        &[],
    )
    .await
}

#[tokio::test]
async fn invitations_give_a_role_and_the_owner_changes_it() {
    let Some(api) = setup().await else { return };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let bo = api.sign_in_as("sub-bo", "bo@example.com", "dev-b").await;
    let cy = api.sign_in_as("sub-cy", "cy@example.com", "dev-c").await;
    let p = api.new_project(&owner, "Website").await;

    let invited = invite_as(&api, &owner, &p, "bo@example.com", "developer").await;
    assert_eq!(invited.status, StatusCode::CREATED, "{}", invited.text);
    assert_eq!(invited.body["invite"]["role"], "developer");
    assert_field_error(
        &invite_as(&api, &owner, &p, "cy@example.com", "owner").await,
        "role",
    );
    // Inviting again with another role changes the invitation's role; without one keeps it.
    let again = invite_as(&api, &owner, &p, "bo@example.com", "manager").await;
    assert_eq!(again.body["invite"]["role"], "manager");
    let again = invite_as(&api, &owner, &p, "bo@example.com", "developer").await;
    assert_eq!(again.body["invite"]["role"], "developer");
    assert_eq!(
        api.invite(&owner.access, &p, "bo@example.com").await.body["invite"]["role"],
        "developer"
    );
    assert_eq!(
        api.projects(&bo.access).await["invitations"][0]["role"],
        "developer"
    );
    // A version-3 client sees the old name.
    let v3 = api
        .request(
            Method::GET,
            "/v1/projects",
            Some(&bo.access),
            None,
            &[("workdesk-protocol", "3")],
        )
        .await;
    assert_eq!(v3.body["invitations"][0]["role"], "editor");

    let joined = api.join(&bo.access, &p).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.text);
    assert_eq!(joined.body["project"]["role"], "developer");
    let roles: Vec<(&str, &str)> = joined.body["project"]["members"]
        .as_array()
        .expect("members")
        .iter()
        .map(|m| (m["email"].as_str().unwrap(), m["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        roles,
        [
            ("ada@example.com", "owner"),
            ("bo@example.com", "developer")
        ]
    );

    // Bo got a member person; Ada's has the same name already, so Bo's tells them apart.
    let (records, _) = pull_from(&api, &owner, &p, 0).await;
    let bo_person = find(&records, &person_of(&p, &bo)).expect("Bo's person");
    assert_eq!(bo_person["data"]["name"], "Test User (bo@example.com)");
    assert_eq!(
        find(&records, &person_of(&p, &owner)).expect("Ada's person")["data"]["name"],
        "Test User"
    );

    // The owner changes Bo's role; only the owner may, never its own, only to a known role.
    api.add_member(&owner, &p, &cy).await;
    let changed = set_role(&api, &owner, &p, &bo, "manager").await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text);
    let members = &changed.body["project"]["members"];
    assert_eq!(members[1]["role"], "manager");
    assert_eq!(members[2]["role"], "manager");
    assert_error(
        &set_role(&api, &cy, &p, &bo, "developer").await,
        403,
        "forbidden",
    );
    assert_field_error(
        &set_role(&api, &owner, &p, &owner, "manager").await,
        "user_id",
    );
    assert_field_error(&set_role(&api, &owner, &p, &bo, "admin").await, "role");
    let stranger = api.new_user().await;
    assert_error(
        &set_role(&api, &owner, &p, &stranger, "manager").await,
        404,
        "not_found",
    );
    let v3_patch = api
        .request(
            Method::PATCH,
            &format!("/v1/projects/{p}/members/{}", bo.user_id()),
            Some(&owner.access),
            Some(json!({ "role": "developer" })),
            &[("workdesk-protocol", "3")],
        )
        .await;
    assert_error(&v3_patch, 404, "not_found");
    // Setting the role it has already is fine.
    assert_eq!(
        set_role(&api, &owner, &p, &bo, "manager").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn developers_see_and_change_only_their_tasks() {
    let Some(api) = setup().await else { return };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let bo = api.sign_in_as("sub-bo", "bo@example.com", "dev-b").await;
    let p = api.new_project(&owner, "Website").await;
    assert_eq!(
        invite_as(&api, &owner, &p, "bo@example.com", "developer")
            .await
            .status,
        StatusCode::CREATED
    );
    assert_eq!(api.join(&bo.access, &p).await.status, StatusCode::OK);
    let me = person_of(&p, &bo);

    let rec = |entity: &str, id: &str, ms: u64, data: Value| {
        in_project(&p, entity, id, &hlc(ms, 0), "dev-a", data)
    };
    let update = |id: &str, ms: u64, task: &str| {
        rec(
            "board_task_updates",
            id,
            ms,
            json!({ "task_id": task, "at": 1, "text": "note", "author": "", "created_at": 1, "updated_at": 1 }),
        )
    };
    let value = |task: &str, ms: u64| {
        rec(
            "board_field_values",
            &format!("v-{task}"),
            ms,
            json!({ "task_id": task, "field_id": "f1", "value": "x", "created_at": 1, "updated_at": 1 }),
        )
    };
    api.push_ok(
        &owner.access,
        vec![
            rec("board_columns", "c1", 1_000, json!({ "name": "Todo" })),
            rec(
                "board_tasks",
                "mine",
                1_001,
                json!({ "title": "Mine", "column_id": "c1", "assignees": [me] }),
            ),
            rec(
                "board_tasks",
                "other",
                1_002,
                json!({ "title": "Secret", "column_id": "c1", "assignees": [] }),
            ),
            rec(
                "board_fields",
                "f1",
                1_003,
                json!({ "name": "Area", "kind": "text" }),
            ),
            update("u-mine", 1_004, "mine"),
            update("u-other", 1_005, "other"),
            value("mine", 1_006),
            value("other", 1_007),
        ],
    )
    .await;

    // Bo pulls the board and his task; the rest comes hidden: no data, no field stamps.
    let (records, cursor) = pull_from(&api, &bo, &p, 0).await;
    for id in [
        p.as_str(),
        "c1",
        "mine",
        "f1",
        "u-mine",
        "v-mine",
        me.as_str(),
    ] {
        assert!(visible(&records, id), "{id}: {records:?}");
    }
    for id in ["other", "u-other", "v-other"] {
        assert!(hidden(&records, id), "{id}: {records:?}");
    }
    assert!(!format!("{records:?}").contains("Secret"));

    // What Bo may push.
    let bo_rec = |entity: &str, id: &str, data: Value| {
        in_project(&p, entity, id, &hlc(2_000, 0), "dev-b", data)
    };
    let mut delete_mine = bo_rec("board_tasks", "mine", json!({ "title": "Mine" }));
    delete_mine["deleted"] = json!(true);
    let answer = api
        .push_ok(
            &bo.access,
            vec![
                bo_rec("board_tasks", "mine", json!({ "title": "Mine, done" })),
                bo_rec("board_tasks", "new", json!({ "title": "Found a bug", "column_id": "c1", "assignees": [me] })),
                bo_rec("board_tasks", "unassigned", json!({ "title": "x", "column_id": "c1", "assignees": [] })),
                bo_rec("board_tasks", "other", json!({ "title": "Peek" })),
                bo_rec("board_columns", "c1", json!({ "name": "Renamed" })),
                bo_rec("board_columns", "c2", json!({ "name": "Mine" })),
                bo_rec("board_task_updates", "u-new", json!({ "task_id": "new", "at": 2, "text": "Started", "author": "Bo", "created_at": 2, "updated_at": 2 })),
                bo_rec("board_task_updates", "u-sneak", json!({ "task_id": "other", "at": 2, "text": "x", "author": "Bo", "created_at": 2, "updated_at": 2 })),
                bo_rec("people", "someone", json!({ "name": "Someone" })),
            ],
        )
        .await;
    let accepted: Vec<&str> = outcome(&answer, "accepted")
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(accepted, ["mine", "new", "u-new"], "{answer}");
    let refused: Vec<(&str, &str)> = outcome(&answer, "refused")
        .iter()
        .map(|r| (r["id"].as_str().unwrap(), r["reason"].as_str().unwrap()))
        .collect();
    assert_eq!(
        refused,
        [
            ("unassigned", "forbidden"),
            ("other", "not_visible"),
            ("c2", "forbidden"),
            ("u-sneak", "forbidden"),
            ("someone", "forbidden"),
        ],
        "{answer}"
    );
    let rejected = outcome(&answer, "rejected");
    assert_eq!(rejected.len(), 1, "{answer}");
    assert_eq!(rejected[0]["id"], "c1");
    assert_eq!(rejected[0]["server_record"]["data"]["name"], "Todo");
    // A developer never deletes a task, its own included.
    let answer = api.push_ok(&bo.access, vec![delete_mine]).await;
    assert_eq!(answer["rejected"][0]["server_record"]["deleted"], false);
    assert_eq!(
        answer["rejected"][0]["server_record"]["data"]["title"],
        "Mine, done"
    );

    // The owner unassigns Bo's task: it and its children come to Bo hidden. And assigns him the other one: it
    // comes with its update and field value.
    api.push_ok(
        &owner.access,
        vec![
            rec("board_tasks", "mine", 3_000, json!({ "assignees": [] })),
            rec("board_tasks", "other", 3_001, json!({ "assignees": [me] })),
        ],
    )
    .await;
    let (records, cursor) = pull_from(&api, &bo, &p, cursor).await;
    for id in ["mine", "u-mine", "v-mine"] {
        assert!(hidden(&records, id), "{id}: {records:?}");
    }
    for id in ["other", "u-other", "v-other"] {
        assert!(visible(&records, id), "{id}: {records:?}");
    }
    assert_eq!(find(&records, "other").unwrap()["data"]["title"], "Secret");

    // A manager sees everything again; back to developer, the unassigned task is hidden again.
    assert_eq!(
        set_role(&api, &owner, &p, &bo, "manager").await.status,
        StatusCode::OK
    );
    let (records, cursor) = pull_from(&api, &bo, &p, cursor).await;
    for id in ["mine", "u-mine", "v-mine", "other", "unassigned"] {
        assert!(
            id == "unassigned" || visible(&records, id),
            "{id}: {records:?}"
        );
    }
    assert_eq!(
        set_role(&api, &owner, &p, &bo, "developer").await.status,
        StatusCode::OK
    );
    let (records, _) = pull_from(&api, &bo, &p, cursor).await;
    assert!(hidden(&records, "mine"), "{records:?}");
    assert!(visible(&records, "other"), "{records:?}");

    // A version-3 client can't work as a developer: 426, so it asks to be updated.
    assert_error(
        &pull_in_project(&api, "3", &bo.access, &p, 0).await,
        426,
        "unsupported_protocol",
    );
    assert_error(
        &api.push_in(
            "3",
            &bo.access,
            vec![bo_rec("board_tasks", "other", json!({ "title": "v3" }))],
        )
        .await,
        426,
        "unsupported_protocol",
    );
    let v3_projects = api
        .request(
            Method::GET,
            "/v1/projects",
            Some(&bo.access),
            None,
            &[("workdesk-protocol", "3")],
        )
        .await;
    assert_eq!(v3_projects.body["projects"][0]["role"], "editor");
}

#[tokio::test]
async fn managers_change_everything_but_the_project_itself() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let manager = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &manager).await;
    let rec = |entity: &str, id: &str, data: Value| {
        in_project(&p, entity, id, &hlc(1_000, 0), "dev-m", data)
    };
    let mut gone = rec("board_tasks", "t2", json!({ "title": "y" }));
    gone["deleted"] = json!(true);
    let answer = api
        .push_ok(
            &manager.access,
            vec![
                rec("board_columns", "c1", json!({ "name": "Todo" })),
                rec(
                    "board_tasks",
                    "t1",
                    json!({ "title": "x", "assignees": [] }),
                ),
                gone,
                rec("people", "pp", json!({ "name": "Someone" })),
            ],
        )
        .await;
    assert_eq!(outcome(&answer, "accepted").len(), 3, "{answer}");
    // A project's people are its members' people, which only the server adds (people.rs).
    assert_eq!(
        answer["refused"],
        json!([{ "entity": "people", "id": "pp", "workspace_id": p, "reason": "forbidden" }]),
        "{answer}"
    );
    let (records, _) = pull_from(&api, &manager, &p, 0).await;
    assert!(records.iter().all(|r| r.get("hidden").is_none()));
}
