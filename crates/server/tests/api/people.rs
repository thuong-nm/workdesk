//! A project's people are its members' people (docs/sync-protocol.md → Projects → Project people): a person a
//! client pushes is refused, a task keeps only the project's live people in its `assignees`, and the free-text people
//! clients created before are deleted at start. A personal workspace is unchanged.

use reqwest::Method;
use serde_json::{json, Value};
use uuid::Uuid;
use workdesk_server::projects::member_person_id;

use crate::common::*;

fn person_of(project: &str, s: &Session) -> String {
    member_person_id(Uuid::parse_str(project).expect("project id"), s.user_id()).to_string()
}

fn in_project(p: &str, entity: &str, id: &str, ms: u64, dev: &str, data: Value) -> Value {
    record_in(p, entity, id, &hlc(ms, 0), dev, data)
}

/// Every record of the project the member pulls from `since` on, all pages.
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

fn find<'a>(records: &'a [Value], id: &str) -> &'a Value {
    records
        .iter()
        .rev()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("{id} not pulled: {records:?}"))
}

fn refused(answer: &Value) -> Vec<(String, String)> {
    outcome(answer, "refused")
        .iter()
        .map(|r| {
            (
                r["id"].as_str().expect("id").to_string(),
                r["reason"].as_str().expect("reason").to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn only_the_server_adds_a_projects_people() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let manager = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &manager).await;

    // A person typed by name, from the owner, a manager, and a version-3 client (Workdesk 1.2): refused, nothing
    // stored. A purge of an unknown person too.
    let answer = api
        .push_ok(
            &owner.access,
            vec![in_project(
                &p,
                "people",
                "free-o",
                1_000,
                "dev-o",
                json!({ "name": "Ada" }),
            )],
        )
        .await;
    assert_eq!(
        refused(&answer),
        [("free-o".to_string(), "forbidden".to_string())]
    );
    let mut purge = in_project(&p, "people", "free-x", 1_000, "dev-m", Value::Null);
    purge["deleted"] = json!(true);
    let answer = api
        .push_ok(
            &manager.access,
            vec![
                in_project(
                    &p,
                    "people",
                    "free-m",
                    1_000,
                    "dev-m",
                    json!({ "name": "Bo" }),
                ),
                purge,
            ],
        )
        .await;
    assert_eq!(
        refused(&answer),
        [
            ("free-m".to_string(), "forbidden".to_string()),
            ("free-x".to_string(), "forbidden".to_string())
        ]
    );
    let v3 = api
        .request(
            Method::POST,
            "/v1/sync/push",
            Some(&manager.access),
            Some(json!({ "records": [in_project(&p, "people", "free-3", 1_000, "dev-m", json!({ "name": "Cy" }))] })),
            &[("workdesk-protocol", "3")],
        )
        .await;
    assert_eq!(v3.status.as_u16(), 200, "{}", v3.text);
    assert_eq!(
        refused(&v3.body),
        [("free-3".to_string(), "forbidden".to_string())]
    );
    let (records, _) = pull_from(&api, &owner, &p, 0).await;
    let people: Vec<&str> = records
        .iter()
        .filter(|r| r["entity"] == "people")
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    let mut expected = vec![person_of(&p, &owner), person_of(&p, &manager)];
    expected.sort();
    let mut people: Vec<String> = people.into_iter().map(str::to_string).collect();
    people.sort();
    assert_eq!(people, expected, "only the member people");

    // The personal workspace keeps its people.
    let personal = api
        .push_ok(
            &owner.access,
            vec![record(
                &owner,
                "people",
                "ada",
                &hlc(1_000, 0),
                "dev-o",
                json!({ "name": "Ada" }),
            )],
        )
        .await;
    assert_eq!(outcome(&personal, "accepted").len(), 1, "{personal}");
}

#[tokio::test]
async fn a_projects_tasks_are_assigned_to_its_members_only() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let manager = api.new_user().await;
    let dev = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &manager).await;
    let invited = api
        .post_auth(
            &format!("/v1/projects/{p}/invites"),
            &owner.access,
            Some(json!({ "email": dev.user["email"], "role": "developer" })),
        )
        .await;
    assert_eq!(invited.status.as_u16(), 201, "{}", invited.text);
    assert_eq!(api.join(&dev.access, &p).await.status.as_u16(), 200);
    let (o, m, d) = (
        person_of(&p, &owner),
        person_of(&p, &manager),
        person_of(&p, &dev),
    );

    // Free-text names and unknown ids are dropped, the members kept in their order, with a server stamp that wins
    // over the pushed one: merged.
    let answer = api
        .push_ok(
            &manager.access,
            vec![
                in_project(&p, "board_columns", "c1", 1_000, "dev-m", json!({ "name": "Todo" })),
                in_project(
                    &p,
                    "board_tasks",
                    "t",
                    1_001,
                    "dev-m",
                    json!({ "title": "T", "column_id": "c1", "number": 1, "assignees": [o, "free", m, 7, "gone"] }),
                ),
            ],
        )
        .await;
    let t = &outcome(&answer, "merged")
        .iter()
        .find(|r| r["id"] == "t")
        .unwrap_or_else(|| panic!("{answer}"))["server_record"];
    assert_eq!(t["data"]["assignees"], json!([o, m]));
    let next = format!("{:015}-00001", 1_001);
    assert_eq!(
        (t["hlc"].as_str(), t["device_id"].as_str()),
        (Some(next.as_str()), Some("server"))
    );
    assert_eq!(t["fields"]["assignees"], fstamp(&next, "server"));
    assert_eq!(t["fields"]["title"], fstamp(&hlc(1_001, 0), "dev-m"));
    // Only members: accepted as before.
    let answer = api
        .push_ok(
            &manager.access,
            vec![in_project(
                &p,
                "board_tasks",
                "u",
                1_002,
                "dev-m",
                json!({ "title": "U", "column_id": "c1", "number": 2, "assignees": [m] }),
            )],
        )
        .await;
    assert_eq!(outcome(&answer, "accepted").len(), 1, "{answer}");

    // The developer's task, with an update: it sees both. Assigned to a free name only (an older client's push),
    // the task loses its last assignee, and its update is re-numbered: the developer gets both hidden.
    api.push_ok(
        &manager.access,
        vec![
            in_project(
                &p,
                "board_tasks",
                "dt",
                2_000,
                "dev-m",
                json!({ "title": "D", "column_id": "c1", "number": 3, "assignees": [d, "free"] }),
            ),
            in_project(
                &p,
                "board_task_updates",
                "du",
                2_001,
                "dev-m",
                json!({ "task_id": "dt", "at": 1, "text": "x", "author": "", "created_at": 1, "updated_at": 1 }),
            ),
        ],
    )
    .await;
    let (records, cursor) = pull_from(&api, &dev, &p, 0).await;
    assert_eq!(find(&records, "dt")["data"]["assignees"], json!([d]));
    assert!(find(&records, "du")["data"].is_object());
    let answer = api
        .push_ok(
            &manager.access,
            vec![in_project(
                &p,
                "board_tasks",
                "dt",
                3_000,
                "dev-old",
                json!({ "assignees": ["free"] }),
            )],
        )
        .await;
    assert_eq!(
        outcome(&answer, "merged")[0]["server_record"]["data"]["assignees"],
        json!([])
    );
    let (records, _) = pull_from(&api, &dev, &p, cursor).await;
    for id in ["dt", "du"] {
        assert_eq!(find(&records, id)["hidden"], true, "{id}: {records:?}");
    }

    // A personal workspace assigns anyone, as before.
    let personal = api
        .push_ok(
            &owner.access,
            vec![record(
                &owner,
                "board_tasks",
                "mine",
                &hlc(1_000, 0),
                "dev-o",
                json!({ "title": "Mine", "number": 1, "assignees": ["anyone"] }),
            )],
        )
        .await;
    assert_eq!(outcome(&personal, "accepted").len(), 1, "{personal}");
}

/// Inserts a person into a project as a client stored it before projects assigned members only.
async fn insert_free_person(api: &Api, p: &str, id: &str, name: &str) {
    sqlx::query(
        "INSERT INTO project_records (project_id, entity, id, workspace_id, data, field_hlcs, field_hlcs_stamp, \
         version, hlc, deleted, device_id, server_seq, updated_at) \
         VALUES ($1, 'people', $2, $3, $4, '{}'::jsonb, $5, 1, $6, false, 'dev-old', nextval('records_server_seq'), 0)",
    )
    .bind(Uuid::parse_str(p).expect("project id"))
    .bind(id)
    .bind(p)
    .bind(json!({ "name": name, "created_at": 1, "updated_at": 1 }))
    .bind(fstamp(&hlc(500, 0), "dev-old"))
    .bind(hlc(500, 0))
    .execute(api.server.pool())
    .await
    .expect("free person");
}

/// At start, every person of a project that is not a member's person (also of a member who left) is deleted, with a
/// server stamp, and leaves every task's assignees; the tasks' updates are re-numbered for developers. A second start
/// changes nothing.
#[tokio::test]
async fn free_people_are_removed_at_start() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let member = api.new_user().await;
    let gone = api.new_user().await;
    let p = api.new_project(&owner, "Board").await;
    api.add_member(&owner, &p, &member).await;
    api.add_member(&owner, &p, &gone).await;
    let left = api
        .delete_auth(
            &format!("/v1/projects/{p}/members/{}", gone.user_id()),
            &gone.access,
        )
        .await;
    assert_eq!(left.status.as_u16(), 204, "{}", left.text);
    let (o, gone_person) = (person_of(&p, &owner), person_of(&p, &gone));

    // What clients stored before: free-text people (a random id, and a UUID v5 that is nobody's member person),
    // assigned to tasks next to members.
    let v5 = Uuid::new_v5(&Uuid::new_v4(), b"people/free").to_string();
    insert_free_person(&api, &p, "free-1", "Ada").await;
    insert_free_person(&api, &p, &v5, "Bo").await;
    api.push_ok(
        &owner.access,
        vec![
            in_project(&p, "board_columns", "c1", 1_000, "dev-o", json!({ "name": "Todo" })),
            in_project(
                &p,
                "board_tasks",
                "t1",
                1_001,
                "dev-o",
                json!({ "title": "T1", "column_id": "c1", "assignees": ["free-1", o, v5, gone_person] }),
            ),
            in_project(
                &p,
                "board_tasks",
                "t2",
                1_002,
                "dev-o",
                json!({ "title": "T2", "column_id": "c1", "assignees": [o] }),
            ),
            in_project(
                &p,
                "board_task_updates",
                "u1",
                1_003,
                "dev-o",
                json!({ "task_id": "t1", "at": 1, "text": "x", "author": "", "created_at": 1, "updated_at": 1 }),
            ),
        ],
    )
    .await;
    let (before, cursor) = pull_from(&api, &member, &p, 0).await;
    assert_eq!(
        find(&before, "t1")["data"]["assignees"],
        json!(["free-1", o, v5, gone_person]),
        "live people are kept on a push"
    );
    let u1_seq = find(&before, "u1")["server_seq"].as_i64().expect("seq");

    workdesk_server::prepare_data(api.server.pool()).await;

    let (changed, after) = pull_from(&api, &member, &p, cursor).await;
    let mut ids: Vec<&str> = changed.iter().map(|r| r["id"].as_str().unwrap()).collect();
    ids.sort();
    let mut expected = vec!["free-1", v5.as_str(), "t1", "u1"];
    expected.sort();
    assert_eq!(ids, expected, "{changed:?}");
    for id in ["free-1", v5.as_str()] {
        let person = find(&changed, id);
        assert_eq!(person["deleted"], true);
        assert!(person["data"].is_object(), "deleted, not purged: {person}");
        assert_eq!(person["device_id"], "server");
        assert_eq!(
            person["fields"]["deleted"],
            fstamp(person["hlc"].as_str().unwrap(), "server")
        );
    }
    let t1 = find(&changed, "t1");
    assert_eq!(t1["data"]["assignees"], json!([o, gone_person]));
    assert_eq!(
        t1["fields"]["assignees"],
        fstamp(t1["hlc"].as_str().unwrap(), "server")
    );
    assert!(find(&changed, "u1")["server_seq"].as_i64().expect("seq") > u1_seq);
    // The person of the member who left stays, like the owner's.
    let (all, _) = pull_from(&api, &owner, &p, 0).await;
    for id in [o.as_str(), gone_person.as_str()] {
        assert_eq!(find(&all, id)["deleted"], false, "{id}");
    }

    // A second start changes nothing.
    workdesk_server::prepare_data(api.server.pool()).await;
    assert_eq!(
        pull_from(&api, &member, &p, after).await.0,
        Vec::<Value>::new()
    );
}
