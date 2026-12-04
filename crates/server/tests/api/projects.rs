//! `/v1/projects/*` and the sync of project records: registration, invitations by email, joining, leaving, removal,
//! deletion, limits, the owner-only `workspaces` record, membership checked on every push and pull, per-project
//! sequence numbers and pages, and account deletion.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use reqwest::StatusCode;
use serde_json::{json, Value};
use uuid::Uuid;

use workdesk_server::projects::member_person_id;

use crate::common::*;

const LOWEST: &str = "000000000000000-00000";

/// A task of `project`.
fn task(project: &str, id: &str, h: &str, dev: &str, data: Value) -> Value {
    record_in(project, "board_tasks", id, h, dev, data)
}

/// The project's `workspaces` record.
fn workspace_record(project: &str, h: &str, dev: &str, data: Value) -> Value {
    record_in(project, "workspaces", project, h, dev, data)
}

/// The project `id` in a `GET /v1/projects` answer.
fn listed<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list["projects"]
        .as_array()
        .expect("projects")
        .iter()
        .find(|p| p["id"] == id)
}

#[tokio::test]
async fn registration_and_listing() {
    let Some(api) = setup().await else { return };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let id = Uuid::new_v4().to_string();
    let before = chrono::Utc::now().timestamp_millis();

    let created = api
        .register_project(&owner.access, &id, "  Website  ")
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let project = &created.body["project"];
    let created_at = project["created_at"].as_i64().expect("created_at");
    assert!((before - 1_000..=chrono::Utc::now().timestamp_millis()).contains(&created_at));
    assert_eq!(
        project,
        &json!({
            "id": id, "name": "Website", "role": "owner", "owner_id": owner.user["id"],
            "members": [{ "user_id": owner.user["id"], "name": "Test User", "email": "ada@example.com",
                          "role": "owner", "joined_at": created_at }],
            "invites": [], "created_at": created_at
        })
    );
    // Registering again (another device of the owner, a retry): 200, the same project, the name left as it is.
    let again = api.register_project(&owner.access, &id, "Other name").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);
    assert_eq!(again.body, created.body);
    let list = api.projects(&owner.access).await;
    assert_eq!(list, json!({ "projects": [project], "invitations": [] }));

    // The project's pull starts with its workspaces record at the lowest stamp.
    let pulled = api.pull_ws(&owner.access, &id, 0, None).await;
    assert_eq!(pulled["has_more"], false);
    let ws = &pulled["records"][0];
    let at_lowest = fstamp(LOWEST, "server");
    assert_eq!(ws["entity"], "workspaces");
    assert_eq!(ws["id"], id.as_str());
    assert_eq!(ws["workspace_id"], id.as_str());
    assert_eq!(
        ws["data"],
        json!({ "name": "Website", "created_at": created_at, "updated_at": created_at })
    );
    assert_eq!(
        ws["fields"],
        json!({ "name": at_lowest, "created_at": at_lowest, "updated_at": at_lowest, "deleted": at_lowest })
    );
    assert_eq!(
        (ws["hlc"].as_str(), ws["device_id"].as_str()),
        (Some(LOWEST), Some("server"))
    );
    assert_eq!(ws["version"], 0);
    assert_eq!(ws["deleted"], false);
    // Then the owner's member person, written the same way, with the account's name.
    let person = &pulled["records"][1];
    assert_eq!(pulled["records"].as_array().map(Vec::len), Some(2));
    assert!(is_member_person(person), "{person}");
    assert_eq!(person["data"]["name"], "Test User");
    assert_eq!(person["workspace_id"], id.as_str());
    assert_eq!(person["fields"]["name"], at_lowest);
    assert_eq!(pulled["next_seq"], person["server_seq"]);
    // The personal workspace is another stream.
    assert_eq!(api.pull(&owner.access, 0, None).await["records"], json!([]));

    // Another account: the same id is a conflict, the project is invisible.
    let other = api.sign_in_as("sub-bo", "bo@example.com", "dev-b").await;
    let taken = api.register_project(&other.access, &id, "Mine").await;
    assert_error(&taken, 409, "conflict");
    assert_eq!(
        api.projects(&other.access).await,
        json!({ "projects": [], "invitations": [] })
    );
    assert_error(
        &api.pull_ws_resp(&other.access, &id, 0, None).await,
        404,
        "not_found",
    );
    // An account's workspace id (its own or another's) is not a project id.
    for ws_id in [owner.workspace_id(), other.workspace_id()] {
        assert_error(
            &api.register_project(&other.access, &ws_id, "Mine").await,
            409,
            "conflict",
        );
    }

    // Bad input.
    for bad_id in [
        "",
        "not-a-uuid",
        &id.to_uppercase(),
        &Uuid::new_v4().simple().to_string(),
    ] {
        assert_field_error(
            &api.register_project(&other.access, bad_id, "Name").await,
            "id",
        );
    }
    let fresh = Uuid::new_v4().to_string();
    for bad_name in ["", "   ", &"n".repeat(101), "a\u{0}b"] {
        assert_field_error(
            &api.register_project(&other.access, &fresh, bad_name).await,
            "name",
        );
    }
    for body in [
        json!({ "id": fresh }),
        json!({ "name": "x" }),
        json!({ "id": 5, "name": "x" }),
    ] {
        let resp = api
            .post_auth("/v1/projects", &other.access, Some(body))
            .await;
        assert_error(&resp, 400, "validation");
    }
    let longest = format!("  {}  ", "é".repeat(100));
    let ok = api.register_project(&other.access, &fresh, &longest).await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.text);
    assert_eq!(ok.body["project"]["name"], "é".repeat(100));

    // Oldest first.
    let second = api.new_project(&owner, "Second").await;
    let list = api.projects(&owner.access).await;
    let order: Vec<&str> = list["projects"]
        .as_array()
        .expect("projects")
        .iter()
        .map(|p| p["id"].as_str().expect("id"))
        .collect();
    assert_eq!(order, [id.as_str(), second.as_str()]);

    // Every route needs a session.
    assert_error(&api.get("/v1/projects").await, 401, "unauthorized");
    assert_error(
        &api.post("/v1/projects", json!({ "id": fresh, "name": "x" }))
            .await,
        401,
        "unauthorized",
    );
}

#[tokio::test]
async fn invitations_are_emailed_with_a_link_that_opens_the_project() {
    let Some((api, outbox)) = setup_with_mail().await else {
        return;
    };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let p = api.new_project(&owner, "Website").await;
    let sent = || outbox.lock().unwrap().clone();
    let wait_for = |n: usize| {
        let outbox = outbox.clone();
        async move {
            for _ in 0..200 {
                if outbox.lock().unwrap().len() >= n {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("{n} emails expected, {} sent", outbox.lock().unwrap().len());
        }
    };

    let invited = api
        .invite_in(&owner.access, &p, "Bo@Example.com", "vi-VN")
        .await;
    assert_eq!(invited.status, StatusCode::CREATED, "{}", invited.text);
    assert_eq!(invited.body["emailed"], true);
    wait_for(1).await;
    let email = &sent()[0];
    assert_eq!(email.to, "bo@example.com");
    assert_eq!(
        email.subject,
        "Test User mời bạn vào “Website” trên Workdesk"
    );
    let link = format!("{}/invite#{p}", api.server.base_url);
    assert!(email.text.contains(&link), "{}", email.text);
    assert!(email.html.contains(&format!("href=\"{link}\"")));
    assert_eq!(
        email.reply_to.as_ref().map(|r| r.email.to_string()),
        Some("ada@example.com".to_string())
    );

    // Inviting again sends the email again, in English when no locale is given; a fourth email to one address
    // within hours is not sent, but the invitation stays.
    let again = api.invite(&owner.access, &p, "bo@example.com").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);
    assert_eq!(again.body["emailed"], true);
    wait_for(2).await;
    assert!(sent()[1]
        .subject
        .starts_with("Test User invited you to “Website”"));
    assert_eq!(
        api.invite(&owner.access, &p, "bo@example.com").await.body["emailed"],
        true
    );
    let capped = api.invite(&owner.access, &p, "bo@example.com").await;
    assert_eq!(capped.status, StatusCode::OK, "{}", capped.text);
    assert_eq!(capped.body["emailed"], false);
    wait_for(3).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(sent().len(), 3);
}

#[tokio::test]
async fn without_smtp_no_email_is_sent() {
    let Some(api) = setup().await else { return };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let p = api.new_project(&owner, "Website").await;
    let invited = api.invite(&owner.access, &p, "bo@example.com").await;
    assert_eq!(invited.status, StatusCode::CREATED, "{}", invited.text);
    assert_eq!(invited.body["emailed"], false);
}

#[tokio::test]
async fn invitations_join_and_decline() {
    let Some(api) = setup().await else { return };
    let owner = api.sign_in_as("sub-ada", "ada@example.com", "dev-a").await;
    let bo = api.sign_in_as("sub-bo", "bo@example.com", "dev-b").await;
    let cy = api.sign_in_as("sub-cy", "cy@example.com", "dev-c").await;
    let p = api.new_project(&owner, "Website").await;

    // Invite, with the address trimmed and lowercased; inviting again returns the same invitation.
    let invited = api.invite(&owner.access, &p, "  Bo@Example.COM ").await;
    assert_eq!(invited.status, StatusCode::CREATED, "{}", invited.text);
    assert_eq!(invited.body["invite"]["email"], "bo@example.com");
    let invited_at = invited.body["invite"]["invited_at"]
        .as_i64()
        .expect("invited_at");
    let again = api.invite(&owner.access, &p, "bo@example.com").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);
    assert_eq!(again.body, invited.body);
    let project = listed(&api.projects(&owner.access).await, &p)
        .cloned()
        .expect("listed");
    assert_eq!(
        project["invites"],
        json!([{ "email": "bo@example.com", "invited_at": invited_at, "role": "manager" }])
    );
    for bad in [
        "",
        "bo",
        "@example.com",
        "bo@",
        "a@b@c",
        "a b@c",
        "ab",
        &format!("{}@x.io", "x".repeat(250)),
    ] {
        assert_field_error(&api.invite(&owner.access, &p, bad).await, "email");
    }

    // Bo sees the invitation (not the project yet) and cannot reach the project before joining.
    assert_eq!(
        api.projects(&bo.access).await,
        json!({
            "projects": [],
            "invitations": [{ "project_id": p, "project_name": "Website",
                              "invited_by": { "name": "Test User", "email": "ada@example.com" },
                              "invited_at": invited_at, "role": "manager" }]
        })
    );
    assert_error(
        &api.pull_ws_resp(&bo.access, &p, 0, None).await,
        404,
        "not_found",
    );
    let early = api
        .push_ok(
            &bo.access,
            vec![task(&p, "t", &hlc(1, 0), "dev-b", json!({ "title": "x" }))],
        )
        .await;
    assert_eq!(early["refused"][0]["reason"], "not_member");

    // Cy, not invited: join is 404, decline is 204 (nothing to decline), and the project stays hidden.
    assert_error(&api.join(&cy.access, &p).await, 404, "not_found");
    let declined = api
        .post_auth(&format!("/v1/projects/{p}/decline"), &cy.access, None)
        .await;
    assert_eq!(declined.status, StatusCode::NO_CONTENT);
    // Outsiders get 404 on the owner's routes; join / decline of an unknown project.
    assert_error(
        &api.invite(&cy.access, &p, "x@example.com").await,
        404,
        "not_found",
    );
    let unknown = Uuid::new_v4().to_string();
    assert_error(&api.join(&cy.access, &unknown).await, 404, "not_found");
    assert_error(&api.join(&cy.access, "not-a-uuid").await, 404, "not_found");
    for id in [unknown.as_str(), "not-a-uuid"] {
        let resp = api
            .post_auth(&format!("/v1/projects/{id}/decline"), &cy.access, None)
            .await;
        assert_eq!(resp.status, StatusCode::NO_CONTENT);
    }

    // Bo joins as a manager (the default role); the invitation is gone. Joining again is fine.
    let joined = api.join(&bo.access, &p).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.text);
    let project = &joined.body["project"];
    assert_eq!(project["role"], "manager");
    assert_eq!(project["owner_id"], owner.user["id"]);
    assert_eq!(project["invites"], json!([]));
    let members: Vec<(&str, &str)> = project["members"]
        .as_array()
        .expect("members")
        .iter()
        .map(|m| {
            (
                m["email"].as_str().expect("email"),
                m["role"].as_str().expect("role"),
            )
        })
        .collect();
    assert_eq!(
        members,
        [("ada@example.com", "owner"), ("bo@example.com", "manager")]
    );
    let again = api.join(&bo.access, &p).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.body, joined.body);
    let bo_list = api.projects(&bo.access).await;
    assert_eq!(bo_list["invitations"], json!([]));
    assert_eq!(bo_list["projects"], json!([project]));
    assert_eq!(
        api.pull_ws(&bo.access, &p, 0, None).await["records"][0]["entity"],
        "workspaces"
    );

    // A member's address cannot be invited (nor the owner's).
    assert_error(
        &api.invite(&owner.access, &p, "BO@example.com").await,
        409,
        "conflict",
    );
    assert_error(
        &api.invite(&owner.access, &p, "ada@example.com").await,
        409,
        "conflict",
    );
    // An editor calling an owner's route: 403.
    assert_error(
        &api.invite(&bo.access, &p, "x@example.com").await,
        403,
        "forbidden",
    );
    assert_error(
        &api.delete_auth(
            &format!("/v1/projects/{p}/invites/x@example.com"),
            &bo.access,
        )
        .await,
        403,
        "forbidden",
    );

    // Cy is invited and declines: gone for both.
    assert_eq!(
        api.invite(&owner.access, &p, "cy@example.com").await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        api.projects(&cy.access).await["invitations"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    let declined = api
        .post_auth(&format!("/v1/projects/{p}/decline"), &cy.access, None)
        .await;
    assert_eq!(declined.status, StatusCode::NO_CONTENT);
    assert_eq!(api.projects(&cy.access).await["invitations"], json!([]));
    assert_eq!(
        listed(&api.projects(&owner.access).await, &p).expect("listed")["invites"],
        json!([])
    );
    assert_error(&api.join(&cy.access, &p).await, 404, "not_found");

    // The owner cancels an invitation (the address in the path compared like any other); also when there is none.
    assert_eq!(
        api.invite(&owner.access, &p, "dee@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    for _ in 0..2 {
        let resp = api
            .delete_auth(
                &format!("/v1/projects/{p}/invites/%20DEE@Example.com"),
                &owner.access,
            )
            .await;
        assert_eq!(resp.status, StatusCode::NO_CONTENT, "{}", resp.text);
    }
    assert_eq!(
        listed(&api.projects(&owner.access).await, &p).expect("listed")["invites"],
        json!([])
    );

    // Membership is by user id: Bo's address changes and Bo stays a member. A pending invitation stays with the
    // address: whoever signs in with it next sees it.
    let p2 = api.new_project(&owner, "Second").await;
    assert_eq!(
        api.invite(&owner.access, &p2, "bo@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    let bo_moved = api
        .sign_in_as("sub-bo", "bo.new@example.com", "dev-b")
        .await;
    assert_eq!(bo_moved.user["id"], bo.user["id"]);
    let moved_list = api.projects(&bo_moved.access).await;
    assert!(listed(&moved_list, &p).is_some());
    assert_eq!(moved_list["invitations"], json!([]));
    let newcomer = api.sign_in_as("sub-new", "bo@example.com", "dev-n").await;
    assert_ne!(newcomer.user["id"], bo.user["id"]);
    let new_list = api.projects(&newcomer.access).await;
    assert_eq!(new_list["projects"], json!([]));
    assert_eq!(new_list["invitations"][0]["project_id"], p2.as_str());
    assert_error(
        &api.pull_ws_resp(&newcomer.access, &p, 0, None).await,
        404,
        "not_found",
    );
}

#[tokio::test]
async fn members_leave_and_are_removed() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let ed1 = api.new_user().await;
    let ed2 = api.new_user().await;
    let outsider = api.new_user().await;
    let p = api.new_project(&owner, "Team").await;
    api.add_member(&owner, &p, &ed1).await;
    api.add_member(&owner, &p, &ed2).await;
    let member_path = |s: &Session| format!("/v1/projects/{p}/members/{}", s.user_id());

    // An editor cannot remove someone else; an outsider sees no project; the owner cannot leave.
    assert_error(
        &api.delete_auth(&member_path(&ed2), &ed1.access).await,
        403,
        "forbidden",
    );
    assert_error(
        &api.delete_auth(&member_path(&owner), &ed1.access).await,
        403,
        "forbidden",
    );
    assert_error(
        &api.delete_auth(&member_path(&ed2), &outsider.access).await,
        404,
        "not_found",
    );
    assert_field_error(
        &api.delete_auth(&member_path(&owner), &owner.access).await,
        "user_id",
    );
    // Removing someone who is not a member.
    for path in [
        member_path(&outsider),
        format!("/v1/projects/{p}/members/{}", Uuid::new_v4()),
        format!("/v1/projects/{p}/members/not-a-uuid"),
    ] {
        assert_error(
            &api.delete_auth(&path, &owner.access).await,
            404,
            "not_found",
        );
    }

    // The owner removes ed2: at once, ed2 can neither pull nor push, and no longer lists the project.
    let ok = api
        .push_ok(
            &ed2.access,
            vec![task(&p, "t2", &hlc(1, 0), "dev-2", json!({ "title": "x" }))],
        )
        .await;
    assert_eq!(outcome(&ok, "accepted").len(), 1);
    let removed = api.delete_auth(&member_path(&ed2), &owner.access).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text);
    let refused = api
        .push_ok(
            &ed2.access,
            vec![task(&p, "t2", &hlc(2, 0), "dev-2", json!({ "title": "y" }))],
        )
        .await;
    assert_eq!(
        refused["refused"],
        json!([{ "entity": "board_tasks", "id": "t2", "workspace_id": p, "reason": "not_member" }])
    );
    assert_error(
        &api.pull_ws_resp(&ed2.access, &p, 0, None).await,
        404,
        "not_found",
    );
    assert!(listed(&api.projects(&ed2.access).await, &p).is_none());
    assert_error(
        &api.delete_auth(&member_path(&ed2), &owner.access).await,
        404,
        "not_found",
    );
    // ed2's record stays in the project.
    let ids_now = ids(&api.pull_ws(&owner.access, &p, 0, None).await);
    assert!(ids_now.contains(&"t2".to_string()), "{ids_now:?}");

    // ed1 leaves; leaving again: no longer a member of the project.
    let left = api.delete_auth(&member_path(&ed1), &ed1.access).await;
    assert_eq!(left.status, StatusCode::NO_CONTENT, "{}", left.text);
    assert_error(
        &api.delete_auth(&member_path(&ed1), &ed1.access).await,
        404,
        "not_found",
    );
    let members =
        listed(&api.projects(&owner.access).await, &p).expect("listed")["members"].clone();
    assert_eq!(members.as_array().map(Vec::len), Some(1));
    assert_eq!(members[0]["user_id"], owner.user["id"]);
}

#[tokio::test]
async fn deleting_a_project() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let editor = api.new_user().await;
    let outsider = api.new_user().await;
    let p = api.new_project(&owner, "Doomed").await;
    api.add_member(&owner, &p, &editor).await;
    api.push_ok(
        &editor.access,
        vec![task(&p, "t", &hlc(1, 0), "dev-e", json!({ "title": "x" }))],
    )
    .await;
    assert_eq!(
        api.invite(&owner.access, &p, "later@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    let path = format!("/v1/projects/{p}");

    assert_error(
        &api.delete_auth(&path, &editor.access).await,
        403,
        "forbidden",
    );
    assert_error(
        &api.delete_auth(&path, &outsider.access).await,
        404,
        "not_found",
    );
    assert_error(
        &api.delete_auth("/v1/projects/not-a-uuid", &owner.access)
            .await,
        404,
        "not_found",
    );
    let deleted = api.delete_auth(&path, &owner.access).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text);
    assert_error(
        &api.delete_auth(&path, &owner.access).await,
        404,
        "not_found",
    );

    // Gone for everyone: lists, pulls, pushes; nothing of it is left in the database.
    for s in [&owner, &editor] {
        assert_eq!(api.projects(&s.access).await["projects"], json!([]));
        assert_error(
            &api.pull_ws_resp(&s.access, &p, 0, None).await,
            404,
            "not_found",
        );
        let refused = api
            .push_ok(&s.access, vec![task(&p, "t", &hlc(2, 0), "dev", json!({}))])
            .await;
        assert_eq!(refused["refused"][0]["reason"], "not_member");
    }
    let project_id = Uuid::parse_str(&p).expect("uuid");
    for table in ["project_records", "project_members", "project_invites"] {
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE project_id = $1"
        )))
        .bind(project_id)
        .fetch_one(api.server.pool())
        .await
        .expect("count");
        assert_eq!(left, 0, "{table}");
    }
    // The id is free again.
    assert_eq!(
        api.register_project(&owner.access, &p, "Again")
            .await
            .status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn limits() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    // 100 owned projects.
    let mut first = None;
    for i in 0..100 {
        let id = api.new_project(&owner, &format!("P{i}")).await;
        first.get_or_insert(id);
    }
    let first = first.expect("a project");
    assert_field_error(
        &api.register_project(&owner.access, &Uuid::new_v4().to_string(), "One too many")
            .await,
        "projects",
    );
    // Registering one it owns already is still fine; another account is not limited by it.
    assert_eq!(
        api.register_project(&owner.access, &first, "x")
            .await
            .status,
        StatusCode::OK
    );
    let other = api.new_user().await;
    api.new_project(&other, "Theirs").await;
    // Deleting one makes room.
    assert_eq!(
        api.delete_auth(&format!("/v1/projects/{first}"), &owner.access)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    api.new_project(&owner, "Room again").await;

    // 50 members and pending invitations together: the owner plus 49.
    let p = api.new_project(&other, "Crowded").await;
    let member = api.new_user().await;
    api.add_member(&other, &p, &member).await;
    for i in 0..48 {
        let resp = api
            .invite(&other.access, &p, &format!("guest{i}@example.com"))
            .await;
        assert_eq!(resp.status, StatusCode::CREATED, "{i}: {}", resp.text);
    }
    assert_field_error(
        &api.invite(&other.access, &p, "one-more@example.com").await,
        "invites",
    );
    // Inviting someone already invited is no new invitation.
    assert_eq!(
        api.invite(&other.access, &p, "guest0@example.com")
            .await
            .status,
        StatusCode::OK
    );
    // Cancelling one makes room.
    assert_eq!(
        api.delete_auth(
            &format!("/v1/projects/{p}/invites/guest0@example.com"),
            &other.access
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        api.invite(&other.access, &p, "one-more@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    let project = listed(&api.projects(&other.access).await, &p)
        .cloned()
        .expect("listed");
    assert_eq!(project["members"].as_array().map(Vec::len), Some(2));
    assert_eq!(project["invites"].as_array().map(Vec::len), Some(48));
}

#[tokio::test]
async fn the_project_name_is_the_owners() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let editor = api.new_user().await;
    let invitee = api
        .sign_in_as("sub-inv", "invitee@example.com", "dev-i")
        .await;
    let p = api.new_project(&owner, "Website").await;
    api.add_member(&owner, &p, &editor).await;
    assert_eq!(
        api.invite(&owner.access, &p, "invitee@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    let registered = api.pull_ws(&owner.access, &p, 0, None).await["records"][0].clone();

    // An editor's rename is rejected with the stored record (which it replaces its row with).
    let h1 = hlc(1_000, 0);
    let rename = workspace_record(
        &p,
        &h1,
        "dev-e",
        json!({ "name": "Hijacked", "updated_at": 5 }),
    );
    let answer = api.push_ok(&editor.access, vec![rename]).await;
    assert_eq!(outcome(&answer, "accepted").len(), 0);
    assert_eq!(answer["rejected"][0]["server_record"], registered);

    // The owner renames: accepted, and the name follows (projects list, invitations).
    let h2 = hlc(2_000, 0);
    let rename = with_fields(
        workspace_record(
            &p,
            &h2,
            "dev-o",
            json!({ "name": "Renamed", "updated_at": 7 }),
        ),
        json!({ "deleted": fstamp(LOWEST, "server") }),
    );
    let answer = api.push_ok(&owner.access, vec![rename]).await;
    assert_eq!(outcome(&answer, "accepted").len(), 1, "{answer}");
    for s in [&owner, &editor] {
        assert_eq!(
            listed(&api.projects(&s.access).await, &p).expect("listed")["name"],
            "Renamed"
        );
    }
    assert_eq!(
        api.projects(&invitee.access).await["invitations"][0]["project_name"],
        "Renamed"
    );
    let now = records(&api.pull_ws(&editor.access, &p, 0, None).await)
        .into_iter()
        .find(|r| r["entity"] == "workspaces")
        .expect("workspaces record");
    assert_eq!(
        now["data"],
        json!({ "name": "Renamed", "created_at": registered["data"]["created_at"], "updated_at": 7 })
    );

    // Nobody deletes or purges it through a push, the owner included.
    let mut trash = workspace_record(&p, &hlc(3_000, 0), "dev-o", json!({ "name": "Renamed" }));
    trash["deleted"] = json!(true);
    let mut purge = workspace_record(&p, &hlc(3_001, 0), "dev-o", Value::Null);
    purge["deleted"] = json!(true);
    let answer = api.push_ok(&owner.access, vec![trash, purge]).await;
    let rejected = outcome(&answer, "rejected");
    assert_eq!(rejected.len(), 2);
    for r in rejected {
        assert_eq!(r["server_record"], now);
    }
    // A workspaces record must be its own workspace's.
    let mut wrong = workspace_record(&p, &hlc(4_000, 0), "dev-o", json!({ "name": "x" }));
    wrong["id"] = json!(Uuid::new_v4().to_string());
    assert_field_error(&api.push(&owner.access, vec![wrong]).await, "records[0].id");
    // Notes never go to a project.
    let note = record_in(
        &p,
        "notes",
        "n1",
        &hlc(4_000, 0),
        "dev-o",
        json!({ "title": "T", "body": "", "pinned": 0, "created_at": 1, "updated_at": 1 }),
    );
    assert_field_error(
        &api.push(&owner.access, vec![note]).await,
        "records[0].entity",
    );
    // Everything else is every member's.
    let answer = api
        .push_ok(
            &editor.access,
            vec![
                record_in(
                    &p,
                    "board_columns",
                    "c1",
                    &hlc(5_000, 0),
                    "dev-e",
                    json!({ "name": "Doing" }),
                ),
                task(
                    &p,
                    "t1",
                    &hlc(5_001, 0),
                    "dev-e",
                    json!({ "title": "x", "column_id": "c1" }),
                ),
            ],
        )
        .await;
    assert_eq!(outcome(&answer, "accepted").len(), 2);
    assert_eq!(ids(&api.pull_ws(&owner.access, &p, 0, None).await).len(), 3);
}

/// Two members change different fields of one task at the same time: both changes are kept, on the server and for
/// each of them.
#[tokio::test]
async fn members_merge_each_others_changes() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let editor = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &editor).await;
    // A project's tasks are assigned to its members' people.
    let editor_person =
        member_person_id(Uuid::parse_str(&p).expect("project id"), editor.user_id()).to_string();
    let h0 = hlc(1_000, 0);
    let at0 = fstamp(&h0, "dev-o");
    api.push_ok(
        &owner.access,
        vec![task(
            &p,
            "t",
            &h0,
            "dev-o",
            json!({ "title": "T", "description": "", "column_id": "c1", "assignees": [] }),
        )],
    )
    .await;

    let (ho, he) = (hlc(2_000, 0), hlc(2_000, 5));
    let owner_edit = with_fields(
        task(
            &p,
            "t",
            &ho,
            "dev-o",
            json!({ "title": "T", "description": "Spec", "column_id": "c1", "assignees": [] }),
        ),
        json!({ "title": at0, "column_id": at0, "assignees": at0, "deleted": at0 }),
    );
    let editor_edit = with_fields(
        task(
            &p,
            "t",
            &he,
            "dev-e",
            json!({ "title": "T", "description": "", "column_id": "c1", "assignees": [editor_person] }),
        ),
        json!({ "title": at0, "column_id": at0, "description": at0, "deleted": at0 }),
    );
    let a = api.push_ok(&owner.access, vec![owner_edit]).await;
    assert_eq!(outcome(&a, "accepted").len(), 1);
    let b = api.push_ok(&editor.access, vec![editor_edit]).await;
    let merged = &b["merged"][0]["server_record"];
    // (`number` is the server's, given at the first push.)
    assert_eq!(
        merged["data"],
        json!({ "title": "T", "description": "Spec", "column_id": "c1", "assignees": [editor_person],
                "number": 1 })
    );
    assert_eq!(merged["workspace_id"], p.as_str());
    let pulled = api.pull_ws(&owner.access, &p, 0, None).await;
    let pulled_task = pulled["records"]
        .as_array()
        .expect("records")
        .iter()
        .find(|r| r["id"] == "t")
        .cloned()
        .expect("task");
    assert_eq!(&pulled_task, merged);
}

/// `?workspace=` chooses the stream; streams are separate; sequence numbers come from one global sequence, so a
/// project's have gaps, and its pages (`limit`, `has_more`, the size budget) follow them.
#[tokio::test]
async fn pulls_per_workspace() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let editor = api.new_user().await;
    let p = api.new_project(&owner, "Paged").await;
    let q = api.new_project(&owner, "Other").await;
    api.add_member(&owner, &p, &editor).await;

    // Interleaved personal and project pushes, the same id in each workspace. (Columns in the projects: only the
    // server adds a project's people.)
    let mut project_seqs = Vec::new();
    let mut personal_seqs = Vec::new();
    for i in 0..4 {
        let h = hlc(1_000 + i, 0);
        let both = api
            .push_ok(
                &owner.access,
                vec![
                    record(
                        &owner,
                        "people",
                        "same",
                        &h,
                        "dev-o",
                        json!({ "name": format!("personal {i}") }),
                    ),
                    record_in(
                        &p,
                        "board_columns",
                        &format!("p{i}"),
                        &h,
                        "dev-o",
                        json!({ "name": format!("p {i}") }),
                    ),
                    record_in(
                        &q,
                        "board_columns",
                        "same",
                        &h,
                        "dev-o",
                        json!({ "name": format!("q {i}") }),
                    ),
                ],
            )
            .await;
        let s = seqs(&both);
        personal_seqs.push(s[0]);
        project_seqs.push(s[1]);
    }
    let personal = api.pull(&owner.access, 0, None).await;
    assert_eq!(ids(&personal), ["same"]);
    assert_eq!(personal["records"][0]["data"]["name"], "personal 3");
    for workspace in [owner.workspace_id()] {
        assert_eq!(
            api.pull_ws(&owner.access, &workspace, 0, None).await,
            personal
        );
    }
    let qs = api.pull_ws(&owner.access, &q, 0, None).await;
    assert_eq!(ids(&qs), [q.as_str(), "same"]);
    assert_eq!(records(&qs)[1]["data"]["name"], "q 3");
    let ps = api.pull_ws(&editor.access, &p, 0, None).await;
    assert_eq!(ids(&ps), [p.as_str(), "p0", "p1", "p2", "p3"]);
    let pulled: Vec<i64> = records(&ps)[1..]
        .iter()
        .map(|r| r["server_seq"].as_i64().expect("seq"))
        .collect();
    assert_eq!(pulled, project_seqs);
    assert!(
        project_seqs.windows(2).all(|w| w[1] > w[0] + 1),
        "gaps: {project_seqs:?}"
    );

    // Pages of 2, after the records the server wrote (the project's name and its member people).
    let start = ps["records"]
        .as_array()
        .expect("records")
        .iter()
        .take_while(|r| r["id"] != "p0")
        .last()
        .and_then(|r| r["server_seq"].as_i64())
        .expect("records before p0");
    let page1 = api.pull_ws(&editor.access, &p, start, Some(2)).await;
    assert_eq!(ids(&page1), ["p0", "p1"]);
    assert_eq!(page1["has_more"], true);
    assert_eq!(page1["next_seq"], project_seqs[1]);
    let page2 = api
        .pull_ws(&editor.access, &p, project_seqs[1], Some(2))
        .await;
    assert_eq!(ids(&page2), ["p2", "p3"]);
    assert_eq!(page2["has_more"], false);
    let end = api
        .pull_ws(&editor.access, &p, project_seqs[3], Some(2))
        .await;
    assert_eq!(
        end,
        json!({ "records": [], "next_seq": project_seqs[3], "has_more": false })
    );

    // The size budget: 1.5 MiB tasks, two per page.
    let big = "x".repeat(1_536 * 1024);
    for i in 0..3 {
        let h = hlc(2_000 + i, 0);
        let resp = api
            .push(
                &editor.access,
                vec![task(
                    &p,
                    &format!("big{i}"),
                    &h,
                    "dev-e",
                    json!({ "description": big }),
                )],
            )
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
    }
    let mut cursor = project_seqs[3];
    let mut pages = Vec::new();
    loop {
        let page = api.pull_ws(&editor.access, &p, cursor, None).await;
        pages.push(ids(&page));
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            break;
        }
    }
    assert_eq!(pages, [vec!["big0", "big1"], vec!["big2"]]);

    // Bad and foreign workspaces; a version-2 pull is always the personal workspace.
    for bad in ["not-a-uuid", &p.to_uppercase(), ""] {
        assert_field_error(
            &api.pull_ws_resp(&owner.access, bad, 0, None).await,
            "workspace",
        );
    }
    let stranger = api.new_user().await;
    for ws in [p.clone(), Uuid::new_v4().to_string(), owner.workspace_id()] {
        assert_error(
            &api.pull_ws_resp(&stranger.access, &ws, 0, None).await,
            404,
            "not_found",
        );
    }
    let v2 = api
        .request(
            reqwest::Method::GET,
            &format!("/v1/sync/pull?workspace={p}"),
            Some(&owner.access),
            None,
            &[("workdesk-protocol", "2")],
        )
        .await;
    assert_eq!(v2.status, StatusCode::OK);
    assert_eq!(ids(&v2.body), ["same"]);
    // And a version-2 push may not name a project.
    let resp = api
        .push_in(
            "2",
            &owner.access,
            vec![task(&p, "t", &hlc(9, 0), "dev", json!({}))],
        )
        .await;
    assert_field_error(&resp, "records[0].workspace_id");
}

/// One push may write the personal workspace and several projects; each record is refused or stored on its own.
#[tokio::test]
async fn a_push_across_workspaces() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let me = api.new_user().await;
    let mine = api.new_project(&me, "Mine").await;
    let shared = api.new_project(&owner, "Shared").await;
    let foreign = api.new_project(&owner, "Not shared").await;
    api.add_member(&owner, &shared, &me).await;
    let h = hlc(1_000, 0);
    let answer = api
        .push_ok(
            &me.access,
            vec![
                record(
                    &me,
                    "board_tasks",
                    "t",
                    &h,
                    "dev-m",
                    json!({ "w": "personal" }),
                ),
                task(&shared, "t", &h, "dev-m", json!({ "w": "shared" })),
                task(&foreign, "t", &h, "dev-m", json!({ "w": "foreign" })),
                task(&mine, "t", &h, "dev-m", json!({ "w": "mine" })),
                task("not-a-workspace", "t", &h, "dev-m", json!({})),
            ],
        )
        .await;
    assert_eq!(outcome(&answer, "accepted").len(), 3);
    let refused: Vec<&str> = outcome(&answer, "refused")
        .iter()
        .map(|r| r["workspace_id"].as_str().expect("workspace_id"))
        .collect();
    assert_eq!(refused, [foreign.as_str(), "not-a-workspace"]);
    assert_eq!(
        api.pull(&me.access, 0, None).await["records"][0]["data"]["w"],
        "personal"
    );
    for (ws, w) in [(&shared, "shared"), (&mine, "mine")] {
        let pulled = api.pull_ws(&me.access, ws, 0, None).await;
        assert_eq!(records(&pulled)[1]["data"]["w"], w);
    }
    assert_eq!(
        ids(&api.pull_ws(&owner.access, &foreign, 0, None).await),
        [foreign.as_str()]
    );
}

/// Pushes to one project from several members are serialized, so a member following `next_seq` never skips a
/// record while pushes commit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_pushes_to_a_project_never_skip_sequence_numbers() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let p = api.new_project(&owner, "Busy").await;
    let mut writers_sessions = vec![owner.clone()];
    for _ in 0..3 {
        let member = api.new_user().await;
        api.add_member(&owner, &p, &member).await;
        writers_sessions.push(member);
    }
    let api = Arc::new(api);
    const BATCHES: usize = 5;
    const PER_BATCH: usize = 5;
    let mut writers = Vec::new();
    for (w, s) in writers_sessions.iter().cloned().enumerate() {
        let (api, p) = (api.clone(), p.clone());
        writers.push(tokio::spawn(async move {
            let mut out: Vec<i64> = Vec::new();
            for b in 0..BATCHES {
                // Each writer also writes its personal workspace in the same push.
                let mut records: Vec<Value> = (0..PER_BATCH)
                    .map(|i| {
                        task(
                            &p,
                            &format!("w{w}-b{b}-{i}"),
                            &hlc(5, i as u32),
                            &format!("dev-{w}"),
                            json!({}),
                        )
                    })
                    .collect();
                records.push(record(
                    &s,
                    "people",
                    &format!("b{b}"),
                    &hlc(5, 0),
                    "dev",
                    json!({}),
                ));
                let body = api.push_ok(&s.access, records).await;
                let s = seqs(&body);
                out.extend(&s[..PER_BATCH]);
            }
            out
        }));
    }
    let total = writers_sessions.len() * BATCHES * PER_BATCH;
    let mut seen = HashSet::new();
    let (mut cursor, mut last) = (0i64, 0i64);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    let reader = &writers_sessions[1];
    while seen.len() < total && tokio::time::Instant::now() < deadline {
        let page = api.pull_ws(&reader.access, &p, cursor, Some(7)).await;
        for r in page["records"].as_array().expect("records") {
            let seq = r["server_seq"].as_i64().expect("seq");
            assert!(seq > last, "sequence must increase");
            last = seq;
            if r["entity"] == "board_tasks" {
                seen.insert(r["id"].as_str().expect("id").to_string());
            }
        }
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }
    let mut all = BTreeSet::new();
    for w in writers {
        for seq in w.await.expect("writer") {
            assert!(all.insert(seq), "duplicate seq {seq}");
        }
    }
    assert_eq!(all.len(), total);
    assert_eq!(seen.len(), total, "the incremental puller missed records");
}

/// Deleting an account deletes the projects it owns and its memberships (there is no endpoint: the operator's SQL).
#[tokio::test]
async fn deleting_an_account_cascades() {
    let Some(api) = setup().await else { return };
    let gone = api.new_user().await;
    let stays = api.new_user().await;
    let owned = api.new_project(&gone, "Owned by the leaver").await;
    let joined = api.new_project(&stays, "Joined by the leaver").await;
    api.add_member(&gone, &owned, &stays).await;
    api.add_member(&stays, &joined, &gone).await;
    assert_eq!(
        api.invite(&gone.access, &owned, "x@example.com")
            .await
            .status,
        StatusCode::CREATED
    );
    api.push_ok(
        &gone.access,
        vec![task(
            &joined,
            "t",
            &hlc(1, 0),
            "dev",
            json!({ "by": "leaver" }),
        )],
    )
    .await;

    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(gone.user_id())
        .execute(api.server.pool())
        .await
        .expect("delete account");

    let list = api.projects(&stays.access).await;
    assert!(listed(&list, &owned).is_none());
    assert_error(
        &api.pull_ws_resp(&stays.access, &owned, 0, None).await,
        404,
        "not_found",
    );
    let joined_now = listed(&list, &joined).expect("listed");
    assert_eq!(joined_now["members"].as_array().map(Vec::len), Some(1));
    // The leaver's records in the other project stay with that project.
    assert_eq!(
        ids(&api.pull_ws(&stays.access, &joined, 0, None).await),
        [joined.as_str(), "t"]
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE owner_id = $1")
        .bind(gone.user_id())
        .fetch_one(api.server.pool())
        .await
        .expect("count");
    assert_eq!(count, 0);
}
