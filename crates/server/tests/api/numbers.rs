//! Task numbers (docs/sync-protocol.md → Projects → Task numbers): the server decides every task's `number`, per
//! stream; a client's free proposal is kept (`accepted`), anything else replaced with a server stamp (`merged`), a
//! stored number never changes nor is reused, and stored tasks are numbered at start.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};
use uuid::Uuid;

use crate::common::*;

const LOWEST_STAMP: &str = "000000000000000-00000/server";

fn task(ws: &str, id: &str, ms: u64, dev: &str, data: Value) -> Value {
    record_in(ws, "board_tasks", id, &hlc(ms, 0), dev, data)
}

/// Every record of a workspace, all pages, from `since`.
async fn pull_all(api: &Api, s: &Session, ws: &str, since: i64) -> (Vec<Value>, i64) {
    let (mut all, mut cursor) = (Vec::new(), since);
    loop {
        let page = api.pull_ws(&s.access, ws, cursor, None).await;
        all.extend(page["records"].as_array().expect("records").iter().cloned());
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            return (all, cursor);
        }
    }
}

/// The number of each live task among `records` (the latest version of each), by id.
fn numbers_of(records: &[Value]) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for r in records.iter().filter(|r| r["entity"] == "board_tasks") {
        let id = r["id"].as_str().expect("id").to_string();
        match r["data"]["number"].as_i64() {
            Some(n) => {
                out.insert(id, n);
            }
            None => {
                out.remove(&id);
            }
        }
    }
    out
}

/// The `merged` answer for `id`.
fn merged<'a>(answer: &'a Value, id: &str) -> &'a Value {
    &outcome(answer, "merged")
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or_else(|| panic!("{id} not merged: {answer}"))["server_record"]
}

fn accepted_ids(answer: &Value) -> Vec<String> {
    outcome(answer, "accepted")
        .iter()
        .map(|a| a["id"].as_str().expect("id").to_string())
        .collect()
}

/// A server stamp: newer than the pushed record's (the HLC after it), device `server`, and the result's record stamp.
#[track_caller]
fn assert_server_stamp(result: &Value, key: &str, pushed_ms: u64) {
    let next = format!("{:015}-00001", pushed_ms);
    assert_eq!(result["hlc"], next.as_str(), "{result}");
    assert_eq!(result["device_id"], "server", "{result}");
    assert_eq!(result["fields"][key], fstamp(&next, "server"), "{result}");
}

#[tokio::test]
async fn a_free_proposal_is_kept_anything_else_gets_the_next_number() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let ws = s.workspace_id();

    // Free proposals are kept: accepted as before.
    let answer = api
        .push_ok(
            &s.access,
            vec![
                task(
                    &ws,
                    "t1",
                    1_000,
                    "dev-a",
                    json!({ "title": "one", "number": 1 }),
                ),
                task(
                    &ws,
                    "t2",
                    1_001,
                    "dev-a",
                    json!({ "title": "two", "number": 2 }),
                ),
            ],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["t1", "t2"], "{answer}");

    // Another device proposed 2 as well (it had not seen t2): taken, so the next number, with a server stamp that
    // wins over the device's; the rest of what it pushed is kept as it is.
    let answer = api
        .push_ok(
            &s.access,
            vec![task(
                &ws,
                "t3",
                2_000,
                "dev-b",
                json!({ "title": "three", "number": 2 }),
            )],
        )
        .await;
    assert_eq!(accepted_ids(&answer), Vec::<String>::new(), "{answer}");
    let t3 = merged(&answer, "t3");
    assert_eq!(t3["data"], json!({ "title": "three", "number": 3 }));
    assert_server_stamp(t3, "number", 2_000);
    assert_eq!(t3["fields"]["title"], fstamp(&hlc(2_000, 0), "dev-b"));
    // The device takes it and pushes its next change with the server's stamp for the number: accepted.
    let mut edit = with_fields(
        task(
            &ws,
            "t3",
            3_000,
            "dev-b",
            json!({ "title": "three!", "number": 3 }),
        ),
        json!({ "number": t3["fields"]["number"] }),
    );
    edit["version"] = json!(2);
    let answer = api.push_ok(&s.access, vec![edit]).await;
    assert_eq!(accepted_ids(&answer), ["t3"], "{answer}");

    // Invalid proposals get the next numbers, in the order of the push.
    let answer = api
        .push_ok(
            &s.access,
            vec![
                task(&ws, "t4", 4_000, "dev-a", json!({ "number": 0 })),
                task(&ws, "t5", 4_001, "dev-a", json!({ "number": "5" })),
                task(&ws, "t6", 4_002, "dev-a", json!({ "number": -6 })),
                task(&ws, "t7", 4_003, "dev-a", json!({ "number": 2.5 })),
                task(&ws, "t8", 4_004, "dev-a", json!({ "number": null })),
                task(
                    &ws,
                    "t9",
                    4_005,
                    "dev-a",
                    json!({ "number": 1_000_000_000 }),
                ),
            ],
        )
        .await;
    assert_eq!(accepted_ids(&answer), Vec::<String>::new(), "{answer}");
    for (i, id) in ["t4", "t5", "t6", "t7", "t8", "t9"].iter().enumerate() {
        let r = merged(&answer, id);
        assert_eq!(r["data"]["number"], 4 + i as i64, "{id}");
        assert_server_stamp(r, "number", 4_000 + i as u64);
    }

    // A client that does not know numbers (no key): it gets the next one at its own record stamp, and is accepted as
    // before, in version 3 and in version 2 too.
    let answer = api
        .push_ok(
            &s.access,
            vec![task(
                &ws,
                "old",
                5_000,
                "dev-old",
                json!({ "title": "no number" }),
            )],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["old"], "{answer}");
    let v2 = api
        .push_in(
            "2",
            &s.access,
            vec![task(
                &ws,
                "old-v2",
                5_001,
                "dev-old",
                json!({ "title": "v2" }),
            )],
        )
        .await;
    assert_eq!(accepted_ids(&v2.body), ["old-v2"], "{}", v2.text);
    let (records, _) = pull_all(&api, &s, &ws, 0).await;
    let old = records.iter().find(|r| r["id"] == "old").expect("old");
    assert_eq!(old["data"]["number"], 10);
    assert_eq!(old["fields"]["number"], fstamp(&hlc(5_000, 0), "dev-old"));
    assert_eq!(old["device_id"], "dev-old");
    assert_eq!(numbers_of(&records)["old-v2"], 11);

    // A free proposal with a gap is kept; the next number follows the highest.
    let answer = api
        .push_ok(
            &s.access,
            vec![
                task(&ws, "far", 6_000, "dev-a", json!({ "number": 100 })),
                task(&ws, "after", 6_001, "dev-a", json!({})),
            ],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["far", "after"], "{answer}");
    let (records, _) = pull_all(&api, &s, &ws, 0).await;
    let numbers = numbers_of(&records);
    assert_eq!(numbers["far"], 100);
    assert_eq!(numbers["after"], 101);
    let all: BTreeSet<i64> = numbers.values().copied().collect();
    assert_eq!(all.len(), numbers.len(), "unique: {numbers:?}");
}

#[tokio::test]
async fn a_stored_number_never_changes_nor_comes_back() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let ws = s.workspace_id();
    let answer = api
        .push_ok(
            &s.access,
            vec![task(
                &ws,
                "t",
                1_000,
                "dev-a",
                json!({ "title": "T", "number": 5 }),
            )],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["t"]);

    // A later version naming another number: the stored one stays, with a server stamp that wins.
    let answer = api
        .push_ok(
            &s.access,
            vec![task(
                &ws,
                "t",
                2_000,
                "dev-b",
                json!({ "title": "T2", "number": 9 }),
            )],
        )
        .await;
    let t = merged(&answer, "t");
    assert_eq!(t["data"], json!({ "title": "T2", "number": 5 }));
    assert_server_stamp(t, "number", 2_000);
    // Pushed again as it was (a retry): the same result, nothing new to pull.
    let seq = t["server_seq"].as_i64().expect("seq");
    let again = api
        .push_ok(
            &s.access,
            vec![task(
                &ws,
                "t",
                2_000,
                "dev-b",
                json!({ "title": "T2", "number": 9 }),
            )],
        )
        .await;
    assert_eq!(merged(&again, "t")["server_seq"], seq);
    assert_eq!(merged(&again, "t")["data"]["number"], 5);

    // Without the key (an older client), trashed, purged and created again: still 5.
    let mut trashed = task(&ws, "t", 3_000, "dev-old", json!({ "title": "T3" }));
    trashed["deleted"] = json!(true);
    assert_eq!(
        accepted_ids(&api.push_ok(&s.access, vec![trashed]).await),
        ["t"]
    );
    let mut purge = task(&ws, "t", 4_000, "dev-a", Value::Null);
    purge["deleted"] = json!(true);
    assert_eq!(
        accepted_ids(&api.push_ok(&s.access, vec![purge]).await),
        ["t"]
    );
    let answer = api
        .push_ok(
            &s.access,
            vec![task(&ws, "t", 5_000, "dev-old", json!({ "title": "back" }))],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["t"], "{answer}");
    let (records, _) = pull_all(&api, &s, &ws, 0).await;
    assert_eq!(numbers_of(&records)["t"], 5);

    // A purged task's number is never given again: proposing it, or the next after it, gets new ones.
    let mut purge_u = task(&ws, "u", 6_000, "dev-a", json!({ "number": 6 }));
    assert_eq!(
        accepted_ids(&api.push_ok(&s.access, vec![purge_u.clone()]).await),
        ["u"]
    );
    purge_u["data"] = Value::Null;
    purge_u["deleted"] = json!(true);
    purge_u["hlc"] = json!(hlc(6_001, 0));
    assert_eq!(
        accepted_ids(&api.push_ok(&s.access, vec![purge_u]).await),
        ["u"]
    );
    let answer = api
        .push_ok(
            &s.access,
            vec![
                task(&ws, "v", 7_000, "dev-b", json!({ "number": 6 })),
                task(&ws, "w", 7_001, "dev-b", json!({ "number": 5 })),
            ],
        )
        .await;
    assert_eq!(merged(&answer, "v")["data"]["number"], 7);
    assert_eq!(merged(&answer, "w")["data"]["number"], 8);
}

/// Numbers are per stream: each project and each personal workspace counts on its own; a member who sees only part
/// of a project proposes a taken number and gets the next.
#[tokio::test]
async fn numbers_are_per_stream() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let member = api.new_user().await;
    let p = api.new_project(&owner, "GBI").await;
    let q = api.new_project(&owner, "Other").await;
    api.add_member(&owner, &p, &member).await;
    api.push_ok(
        &owner.access,
        vec![
            task(
                &p,
                "a",
                1_000,
                "dev-o",
                json!({ "title": "a", "number": 1 }),
            ),
            task(
                &q,
                "a",
                1_000,
                "dev-o",
                json!({ "title": "a", "number": 1 }),
            ),
            task(
                &owner.workspace_id(),
                "a",
                1_000,
                "dev-o",
                json!({ "number": 1 }),
            ),
        ],
    )
    .await;
    let answer = api
        .push_ok(
            &member.access,
            vec![
                task(
                    &p,
                    "b",
                    1_001,
                    "dev-m",
                    json!({ "title": "b", "number": 1 }),
                ),
                task(
                    &member.workspace_id(),
                    "x",
                    1_001,
                    "dev-m",
                    json!({ "number": 1 }),
                ),
            ],
        )
        .await;
    assert_eq!(accepted_ids(&answer), ["x"], "{answer}");
    assert_eq!(merged(&answer, "b")["data"]["number"], 2);
    let (in_p, _) = pull_all(&api, &owner, &p, 0).await;
    assert_eq!(
        numbers_of(&in_p),
        BTreeMap::from([("a".to_string(), 1), ("b".to_string(), 2)])
    );
    let (in_q, _) = pull_all(&api, &owner, &q, 0).await;
    assert_eq!(numbers_of(&in_q), BTreeMap::from([("a".to_string(), 1)]));
}

/// Pushes into one stream are serialized: pushes at the same moment, each proposing the same numbers, never get the
/// same number.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pushes_at_the_same_time_never_share_a_number() {
    let Some(api) = setup().await else { return };
    let owner = api.new_user().await;
    let member = api.new_user().await;
    let p = api.new_project(&owner, "Busy").await;
    api.add_member(&owner, &p, &member).await;
    let api = Arc::new(api);
    const ROUNDS: usize = 5;
    const PER_PUSH: usize = 4;
    // Two members into the project, and two devices of one account into its personal workspace.
    let writers: Vec<(Session, String, &str)> = vec![
        (owner.clone(), p.clone(), "dev-o"),
        (member.clone(), p.clone(), "dev-m"),
        (owner.clone(), owner.workspace_id(), "dev-o1"),
        (owner.clone(), owner.workspace_id(), "dev-o2"),
    ];
    for round in 0..ROUNDS {
        let mut handles = Vec::new();
        for (s, ws, dev) in writers.clone() {
            let api = api.clone();
            handles.push(tokio::spawn(async move {
                let records: Vec<Value> = (0..PER_PUSH)
                    .map(|i| {
                        // Each proposes the numbers it believes free: the same ones as the others.
                        task(
                            &ws,
                            &format!("{dev}-r{round}-{i}"),
                            1_000 + round as u64,
                            dev,
                            json!({ "number": round * PER_PUSH + i + 1 }),
                        )
                    })
                    .collect();
                api.push_ok(&s.access, records).await
            }));
        }
        for h in handles {
            h.await.expect("push");
        }
    }
    for ws in [p.clone(), owner.workspace_id()] {
        let (records, _) = pull_all(&api, &owner, &ws, 0).await;
        let numbers = numbers_of(&records);
        assert_eq!(numbers.len(), 2 * ROUNDS * PER_PUSH, "{ws}: {numbers:?}");
        let distinct: BTreeSet<i64> = numbers.values().copied().collect();
        let expected: BTreeSet<i64> = (1..=(2 * ROUNDS * PER_PUSH) as i64).collect();
        assert_eq!(distinct, expected, "{ws}: no number twice, none skipped");
    }
}

/// Inserts a task record as a binary without numbers stored it (no field stamps, no entry in the numbers table).
async fn insert_legacy_task(api: &Api, stream: Legacy<'_>, id: &str, ms: u64, data: Value) {
    let pool = api.server.pool();
    let h = hlc(ms, 0);
    let (sql, key, ws) = match stream {
        Legacy::Personal(s) => (
            "INSERT INTO records (user_id, entity, id, workspace_id, data, version, hlc, deleted, device_id, \
             server_seq, updated_at) VALUES ($1, 'board_tasks', $2, $3, $4, 1, $5, $6, 'dev-old', \
             nextval('records_server_seq'), 0)",
            s.user_id(),
            s.workspace_id(),
        ),
        Legacy::Project(p) => (
            "INSERT INTO project_records (project_id, entity, id, workspace_id, data, version, hlc, deleted, \
             device_id, server_seq, updated_at) VALUES ($1, 'board_tasks', $2, $3, $4, 1, $5, $6, 'dev-old', \
             nextval('records_server_seq'), 0)",
            Uuid::parse_str(p).expect("project id"),
            p.to_string(),
        ),
    };
    let data = (!data.is_null()).then_some(data);
    sqlx::query(sql)
        .bind(key)
        .bind(id)
        .bind(ws)
        .bind(&data)
        .bind(&h)
        .bind(data.is_none())
        .execute(pool)
        .await
        .expect("legacy task");
}

#[derive(Clone, Copy)]
enum Legacy<'a> {
    Personal(&'a Session),
    Project(&'a str),
}

/// At start, every stored task gets its number: in the order of `created_at` then id, after the stream's highest; a
/// valid number nobody else holds is kept; a task the numbers table knows gets the table's back. Every change has a
/// server stamp newer than the lowest one and a new `server_seq`; a second start changes nothing.
#[tokio::test]
async fn stored_tasks_are_numbered_at_start() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let member = api.new_user().await;
    let ws = s.workspace_id();
    let p = api.new_project(&s, "Board").await;
    api.add_member(&s, &p, &member).await;

    // Tasks stored through this server: numbered already.
    api.push_ok(
        &s.access,
        vec![
            task(
                &ws,
                "t",
                500,
                "dev-a",
                json!({ "title": "pushed", "created_at": 5, "number": 1 }),
            ),
            task(
                &p,
                "pt",
                500,
                "dev-a",
                json!({ "title": "pushed", "created_at": 5 }),
            ),
        ],
    )
    .await;
    // What a previous binary stored: tasks without numbers, one with a free number, one with a number another task
    // holds, a purged one; and (after a rollback) a numbered task whose number a client changed.
    let personal = Legacy::Personal(&s);
    insert_legacy_task(
        &api,
        personal,
        "l-c",
        1_000,
        json!({ "title": "c", "created_at": 30 }),
    )
    .await;
    insert_legacy_task(
        &api,
        personal,
        "l-a",
        1_001,
        json!({ "title": "a", "created_at": 10, "number": 2 }),
    )
    .await;
    insert_legacy_task(
        &api,
        personal,
        "l-b",
        1_002,
        json!({ "title": "b", "created_at": 20 }),
    )
    .await;
    insert_legacy_task(
        &api,
        personal,
        "l-d",
        1_003,
        json!({ "title": "d", "created_at": 20, "number": 2 }),
    )
    .await;
    insert_legacy_task(&api, personal, "l-gone", 1_004, Value::Null).await;
    sqlx::query(
        "UPDATE records SET data = data || '{\"number\": 9}'::jsonb WHERE user_id = $1 AND id = 't'",
    )
    .bind(s.user_id())
    .execute(api.server.pool())
    .await
    .expect("a rolled-back write");
    let project = Legacy::Project(&p);
    insert_legacy_task(
        &api,
        project,
        "pa",
        1_000,
        json!({ "title": "pa", "created_at": 2 }),
    )
    .await;
    insert_legacy_task(
        &api,
        project,
        "pb",
        1_001,
        json!({ "title": "pb", "created_at": 1 }),
    )
    .await;
    let (_, personal_before) = pull_all(&api, &s, &ws, 0).await;
    let (_, project_before) = pull_all(&api, &s, &p, 0).await;

    workdesk_server::prepare_data(api.server.pool()).await;

    let (changed, personal_after) = pull_all(&api, &s, &ws, personal_before).await;
    let changed_ids: BTreeSet<&str> = changed.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(changed_ids, BTreeSet::from(["t", "l-b", "l-c", "l-d"]));
    for r in &changed {
        assert_eq!(r["device_id"], "server", "{r}");
        let number_stamp = r["fields"]["number"].as_str().expect("number stamp");
        assert_eq!(number_stamp, fstamp(r["hlc"].as_str().unwrap(), "server"));
        assert!(number_stamp > LOWEST_STAMP, "{r}");
    }
    let (all, _) = pull_all(&api, &s, &ws, 0).await;
    assert_eq!(
        numbers_of(&all),
        BTreeMap::from([
            ("t".to_string(), 1),
            ("l-a".to_string(), 2),
            ("l-b".to_string(), 3),
            ("l-d".to_string(), 4),
            ("l-c".to_string(), 5),
        ])
    );
    // The task kept its own fields; only the number is the server's.
    let l_b = all.iter().find(|r| r["id"] == "l-b").expect("l-b");
    assert_eq!(l_b["data"]["title"], "b");
    assert_eq!(l_b["fields"]["title"], fstamp(&hlc(1_002, 0), "dev-old"));
    assert_eq!(l_b["hlc"], format!("{:015}-00001", 1_002));

    let (project_changed, project_after) = pull_all(&api, &s, &p, project_before).await;
    assert_eq!(numbers_of(&project_changed).len(), 2);
    let (all_p, _) = pull_all(&api, &member, &p, 0).await;
    assert_eq!(
        numbers_of(&all_p),
        BTreeMap::from([
            ("pt".to_string(), 1),
            ("pb".to_string(), 2),
            ("pa".to_string(), 3)
        ])
    );

    // A second start changes nothing; new tasks go on after the highest.
    workdesk_server::prepare_data(api.server.pool()).await;
    assert_eq!(
        pull_all(&api, &s, &ws, personal_after).await.0,
        Vec::<Value>::new()
    );
    assert_eq!(
        pull_all(&api, &s, &p, project_after).await.0,
        Vec::<Value>::new()
    );
    let answer = api
        .push_ok(
            &s.access,
            vec![task(&ws, "new", 9_000, "dev-a", json!({ "number": 2 }))],
        )
        .await;
    assert_eq!(merged(&answer, "new")["data"]["number"], 6);
}
