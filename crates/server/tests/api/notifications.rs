//! `GET /v1/notifications` (protocol 5, docs/sync-protocol.md → Notifications): the events the server records when
//! someone else assigns a member a task, changes its role or removes it from a project; their pages, retention and
//! order under concurrent writers.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;
use workdesk_server::projects::member_person_id;

use crate::common::*;

/// Signs in as a new account named `name` (`""`: an account without a name, which others see by its address).
async fn named(api: &Api, name: &str) -> Session {
    let id = Uuid::new_v4().simple().to_string();
    api.google()
        .set_user(&format!("sub-{id}"), &format!("u-{id}@example.com"), name);
    Session::from_tokens(&api.sign_in_tokens("dev-a").await)
}

fn email(s: &Session) -> String {
    s.user["email"].as_str().expect("email").to_string()
}

fn person_of(project: &str, s: &Session) -> String {
    member_person_id(Uuid::parse_str(project).expect("project id"), s.user_id()).to_string()
}

/// A task of `project`.
fn task(project: &str, id: &str, ms: u64, dev: &str, data: Value) -> Value {
    record_in(project, "board_tasks", id, &hlc(ms, 0), dev, data)
}

/// `GET /v1/notifications<query>` (must succeed).
async fn notifications(api: &Api, s: &Session, query: &str) -> Value {
    let resp = api
        .get_auth(&format!("/v1/notifications{query}"), &s.access)
        .await;
    assert_eq!(resp.status, StatusCode::OK, "notifications: {}", resp.text);
    resp.body
}

/// Every event of the account, oldest first (one page).
async fn events(api: &Api, s: &Session) -> Vec<Value> {
    let body = notifications(api, s, "").await;
    assert_eq!(body["has_more"], false, "{body}");
    body["notifications"]
        .as_array()
        .expect("notifications")
        .clone()
}

fn list(body: &Value) -> &Vec<Value> {
    body["notifications"].as_array().expect("notifications")
}

fn task_ids(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|e| e["task_id"].as_str().expect("task_id"))
        .collect()
}

fn seq(event: &Value) -> i64 {
    event["seq"].as_i64().expect("seq")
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_millis() as i64
}

#[tokio::test]
async fn assigning_a_task_to_another_member_notifies_them() {
    let Some(api) = setup().await else { return };
    let an = named(&api, "An").await;
    let bo = named(&api, "Bo").await;
    let cy = named(&api, "Cy").await;
    let p = api.new_project(&an, "Web").await;
    api.add_member(&an, &p, &bo).await;
    let invited = api
        .post_auth(
            &format!("/v1/projects/{p}/invites"),
            &an.access,
            Some(json!({ "email": email(&cy), "role": "developer" })),
        )
        .await;
    assert_eq!(invited.status, StatusCode::CREATED, "{}", invited.text);
    assert_eq!(api.join(&cy.access, &p).await.status, StatusCode::OK);
    let (an_person, bo_person, cy_person) =
        (person_of(&p, &an), person_of(&p, &bo), person_of(&p, &cy));

    // An creates a task assigned to Bo: Bo gets one event, An none.
    let before = now_ms();
    api.push_ok(
        &an.access,
        vec![
            record_in(
                &p,
                "board_columns",
                "c1",
                &hlc(1_000, 0),
                "dev-a",
                json!({ "name": "Todo" }),
            ),
            task(
                &p,
                "t1",
                1_001,
                "dev-a",
                json!({ "title": "Fix login", "column_id": "c1", "assignees": [bo_person] }),
            ),
        ],
    )
    .await;
    let bo_events = events(&api, &bo).await;
    assert_eq!(bo_events.len(), 1, "{bo_events:?}");
    let event = &bo_events[0];
    assert!(seq(event) > 0, "{event}");
    let created_at = event["created_at"].as_i64().expect("created_at");
    assert!(
        (before - 60_000..=now_ms() + 60_000).contains(&created_at),
        "{event}"
    );
    assert_eq!(
        event,
        &json!({
            "seq": seq(event), "kind": "task_assigned", "project_id": p, "project_name": "Web",
            "task_id": "t1", "task_title": "Fix login", "role": null, "actor_name": "An", "created_at": created_at
        })
    );
    assert!(events(&api, &an).await.is_empty());

    // The same assignees again (another field changed), or a push that changes nothing: nothing new.
    let again = task(
        &p,
        "t1",
        1_002,
        "dev-a",
        json!({ "title": "Fix the login", "assignees": [bo_person] }),
    );
    api.push_ok(&an.access, vec![again.clone()]).await;
    api.push_ok(&an.access, vec![again]).await;
    assert_eq!(events(&api, &bo).await.len(), 1);

    // Assigning yourself records nothing. Bo then adds An: An gets one, with Bo as the actor.
    api.push_ok(
        &bo.access,
        vec![task(
            &p,
            "t2",
            2_000,
            "dev-b",
            json!({ "title": "Mine", "column_id": "c1", "assignees": [bo_person] }),
        )],
    )
    .await;
    assert_eq!(events(&api, &bo).await.len(), 1);
    api.push_ok(
        &bo.access,
        vec![task(
            &p,
            "t2",
            2_001,
            "dev-b",
            json!({ "assignees": [bo_person, an_person] }),
        )],
    )
    .await;
    let an_events = events(&api, &an).await;
    assert_eq!(an_events.len(), 1, "{an_events:?}");
    assert_eq!(an_events[0]["actor_name"], "Bo");
    assert_eq!(an_events[0]["task_id"], "t2");
    assert_eq!(an_events[0]["task_title"], "Mine");
    assert_eq!(events(&api, &bo).await.len(), 1);

    // A developer assigned a task gets one. Adding a second assignee notifies only the one added.
    api.push_ok(
        &an.access,
        vec![task(
            &p,
            "t3",
            3_000,
            "dev-a",
            json!({ "title": "Write docs", "column_id": "c1", "assignees": [cy_person] }),
        )],
    )
    .await;
    let cy_events = events(&api, &cy).await;
    assert_eq!(cy_events.len(), 1, "{cy_events:?}");
    assert_eq!(
        (
            &cy_events[0]["kind"],
            &cy_events[0]["task_id"],
            &cy_events[0]["actor_name"]
        ),
        (&json!("task_assigned"), &json!("t3"), &json!("An"))
    );
    api.push_ok(
        &an.access,
        vec![task(
            &p,
            "t3",
            3_001,
            "dev-a",
            json!({ "assignees": [cy_person, bo_person] }),
        )],
    )
    .await;
    assert_eq!(events(&api, &cy).await.len(), 1);
    let bo_events = events(&api, &bo).await;
    assert_eq!(task_ids(&bo_events), ["t1", "t3"]);
    assert!(seq(&bo_events[0]) < seq(&bo_events[1]));

    // A person who is not a member, and a task in the trash, record nothing.
    let mut trashed = task(
        &p,
        "t5",
        4_002,
        "dev-a",
        json!({ "title": "Old", "column_id": "c1", "assignees": [bo_person] }),
    );
    trashed["deleted"] = json!(true);
    api.push_ok(
        &an.access,
        vec![
            record_in(
                &p,
                "people",
                "someone",
                &hlc(4_000, 0),
                "dev-a",
                json!({ "name": "Someone" }),
            ),
            task(
                &p,
                "t4",
                4_001,
                "dev-a",
                json!({ "title": "x", "column_id": "c1", "assignees": ["someone"] }),
            ),
            trashed,
        ],
    )
    .await;
    assert_eq!(events(&api, &bo).await.len(), 2);

    // A task of a personal workspace has no members to notify.
    api.push_ok(
        &an.access,
        vec![record(
            &an,
            "board_tasks",
            "p1",
            &hlc(5_000, 0),
            "dev-a",
            json!({ "title": "x", "assignees": [bo_person] }),
        )],
    )
    .await;
    assert_eq!(events(&api, &bo).await.len(), 2);
}

#[tokio::test]
async fn role_changes_and_removals_notify_the_member() {
    let Some(api) = setup().await else { return };
    // An has no name: events show An's address instead.
    let an = named(&api, "").await;
    let bo = named(&api, "Bo").await;
    let cy = named(&api, "Cy").await;
    let p = api.new_project(&an, "Web").await;
    api.add_member(&an, &p, &bo).await;
    api.add_member(&an, &p, &cy).await;

    let changed = set_role(&api, &an, &p, &bo, "developer").await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text);
    let bo_events = events(&api, &bo).await;
    assert_eq!(bo_events.len(), 1, "{bo_events:?}");
    let event = &bo_events[0];
    assert_eq!(
        event,
        &json!({
            "seq": seq(event), "kind": "role_changed", "project_id": p, "project_name": "Web",
            "task_id": null, "task_title": null, "role": "developer", "actor_name": email(&an),
            "created_at": event["created_at"]
        })
    );
    // The role it has already: nothing new. Back to manager: one more.
    assert_eq!(
        set_role(&api, &an, &p, &bo, "developer").await.status,
        StatusCode::OK
    );
    assert_eq!(events(&api, &bo).await.len(), 1);
    assert_eq!(
        set_role(&api, &an, &p, &bo, "manager").await.status,
        StatusCode::OK
    );
    let bo_events = events(&api, &bo).await;
    assert_eq!(bo_events.len(), 2, "{bo_events:?}");
    assert_eq!(bo_events[1]["role"], "manager");

    // The owner renames the project, then removes Cy: Cy's event has the name of that moment, Bo's keep theirs.
    api.push_ok(
        &an.access,
        vec![record_in(
            &p,
            "workspaces",
            &p,
            &hlc(1_000, 0),
            "dev-a",
            json!({ "name": "Web app" }),
        )],
    )
    .await;
    let removed = api
        .delete_auth(
            &format!("/v1/projects/{p}/members/{}", cy.user_id()),
            &an.access,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text);
    let cy_events = events(&api, &cy).await;
    assert_eq!(cy_events.len(), 1, "{cy_events:?}");
    let event = &cy_events[0];
    assert_eq!(
        event,
        &json!({
            "seq": seq(event), "kind": "removed_from_project", "project_id": p, "project_name": "Web app",
            "task_id": null, "task_title": null, "role": null, "actor_name": email(&an),
            "created_at": event["created_at"]
        })
    );
    assert_eq!(events(&api, &bo).await[0]["project_name"], "Web");

    // Leaving records nothing, for anyone; the owner never gets events of its own actions.
    let left = api
        .delete_auth(
            &format!("/v1/projects/{p}/members/{}", bo.user_id()),
            &bo.access,
        )
        .await;
    assert_eq!(left.status, StatusCode::NO_CONTENT, "{}", left.text);
    assert_eq!(events(&api, &bo).await.len(), 2);
    assert!(events(&api, &an).await.is_empty());

    // Events outlive their project.
    assert_eq!(
        api.delete_auth(&format!("/v1/projects/{p}"), &an.access)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(events(&api, &cy).await.len(), 1);
}

#[tokio::test]
async fn notifications_come_in_pages_by_seq() {
    let Some(api) = setup().await else { return };
    let an = named(&api, "An").await;
    let bo = named(&api, "Bo").await;
    let p = api.new_project(&an, "Web").await;
    api.add_member(&an, &p, &bo).await;
    let bo_person = person_of(&p, &bo);
    let assigned = |id: &str, ms: u64| {
        task(
            &p,
            id,
            ms,
            "dev-a",
            json!({ "title": id, "column_id": "c1", "assignees": [bo_person] }),
        )
    };
    api.push_ok(
        &an.access,
        vec![
            record_in(
                &p,
                "board_columns",
                "c1",
                &hlc(1_000, 0),
                "dev-a",
                json!({ "name": "Todo" }),
            ),
            assigned("t1", 1_001),
            assigned("t2", 1_002),
            assigned("t3", 1_003),
        ],
    )
    .await;
    let all = events(&api, &bo).await;
    assert_eq!(task_ids(&all), ["t1", "t2", "t3"]);
    let seqs: Vec<i64> = all.iter().map(seq).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "ascending: {seqs:?}");
    assert_eq!(
        notifications(&api, &bo, "?after=0").await,
        notifications(&api, &bo, "").await
    );

    let first = notifications(&api, &bo, "?limit=2").await;
    assert_eq!(task_ids(list(&first)), ["t1", "t2"]);
    assert_eq!(first["has_more"], true);
    let rest = notifications(&api, &bo, &format!("?after={}&limit=2", seqs[1])).await;
    assert_eq!(task_ids(list(&rest)), ["t3"]);
    assert_eq!(rest["has_more"], false);
    // Exactly `limit` left: has_more is false. Nothing after the last one: an empty page.
    let last_one = notifications(&api, &bo, &format!("?after={}&limit=1", seqs[1])).await;
    assert_eq!(last_one["has_more"], false);
    assert_eq!(
        notifications(&api, &bo, &format!("?after={}", seqs[2])).await,
        json!({ "notifications": [], "has_more": false })
    );
    // Each account sees only its own events.
    assert!(events(&api, &an).await.is_empty());

    // Events older than 30 days are not listed any more, and the maintenance purge deletes them.
    sqlx::query("UPDATE notifications SET created_at = now() - interval '31 days' WHERE seq = $1")
        .bind(seqs[0])
        .execute(api.server.pool())
        .await
        .expect("age an event");
    assert_eq!(task_ids(&events(&api, &bo).await), ["t2", "t3"]);
    workdesk_server::purge_expired(api.server.pool())
        .await
        .expect("purge");
    let count = "SELECT count(*) FROM notifications WHERE user_id = $1";
    assert_eq!(api.scalar_i64(count, bo.user_id()).await, 2);

    // Bad query parameters.
    for (query, field) in [
        ("after=-1", "after"),
        ("after=abc", "after"),
        ("limit=0", "limit"),
        ("limit=201", "limit"),
        ("limit=ten", "limit"),
    ] {
        assert_field_error(
            &api.get_auth(&format!("/v1/notifications?{query}"), &bo.access)
                .await,
            field,
        );
    }
    // Bearer only; like /v1/projects, a version-2 request does not know the route.
    assert_error(&api.get("/v1/notifications").await, 401, "unauthorized");
    let v2 = api
        .request(
            Method::GET,
            "/v1/notifications",
            Some(&bo.access),
            None,
            &[("workdesk-protocol", "2")],
        )
        .await;
    assert_error(&v2, 404, "not_found");
}

/// Pushes to different projects are not serialized by a project lock, yet events become visible in `seq` order, so a
/// reader following `seq` never skips one while they commit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_assignments_never_skip_events() {
    let Some(api) = setup().await else { return };
    let bo = named(&api, "Bo").await;
    const WRITERS: usize = 4;
    const BATCHES: usize = 5;
    const PER_BATCH: usize = 3;
    let mut owners = Vec::new();
    for w in 0..WRITERS {
        let owner = named(&api, &format!("Owner {w}")).await;
        let p = api.new_project(&owner, &format!("Project {w}")).await;
        api.add_member(&owner, &p, &bo).await;
        owners.push((owner, p));
    }
    let api = Arc::new(api);
    let mut writers = Vec::new();
    for (w, (owner, p)) in owners.into_iter().enumerate() {
        let (api, person) = (api.clone(), person_of(&p, &bo));
        writers.push(tokio::spawn(async move {
            for b in 0..BATCHES {
                let records = (0..PER_BATCH)
                    .map(|i| {
                        task(
                            &p,
                            &format!("w{w}-b{b}-{i}"),
                            5,
                            &format!("dev-{w}"),
                            json!({ "assignees": [person] }),
                        )
                    })
                    .collect();
                api.push_ok(&owner.access, records).await;
            }
        }));
    }
    let total = WRITERS * BATCHES * PER_BATCH;
    let mut seen = HashSet::new();
    let (mut cursor, mut last) = (0i64, 0i64);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    while seen.len() < total && tokio::time::Instant::now() < deadline {
        let page = notifications(&api, &bo, &format!("?after={cursor}&limit=7")).await;
        for event in list(&page) {
            assert!(seq(event) > last, "seq must increase");
            last = seq(event);
            seen.insert(event["task_id"].as_str().expect("task_id").to_string());
        }
        cursor = last;
        if page["has_more"] == false {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }
    for w in writers {
        w.await.expect("writer");
    }
    let stored: BTreeSet<String> = events(&api, &bo)
        .await
        .iter()
        .map(|e| e["task_id"].as_str().expect("task_id").to_string())
        .collect();
    assert_eq!(stored.len(), total);
    assert_eq!(seen.len(), total, "the reader following seq missed events");
}
