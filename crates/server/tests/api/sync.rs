//! `/v1/sync/*` in the personal workspace: push / pull, last writer wins per field, field stamps, sequence numbers,
//! paging, validation, limits, isolation, and what each protocol version may push and pull (version 2: no field
//! stamps, `accepted` / `rejected` only; version 1 is no longer served). Projects are in `projects.rs`.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::common::*;

/// One record of every entity, in dependency order.
fn board(s: &Session) -> Vec<Value> {
    let ws = s.workspace_id();
    vec![
        record(
            s,
            "workspaces",
            &ws,
            &hlc(1_731_340_800_000, 0),
            "dev-a",
            json!({ "name": "Personal", "created_at": 1, "updated_at": 1 }),
        ),
        record(
            s,
            "people",
            "p1",
            &hlc(1_731_340_800_001, 0),
            "dev-a",
            json!({ "name": "Ada", "created_at": 1, "updated_at": 1 }),
        ),
        record(
            s,
            "board_columns",
            "c1",
            &hlc(1_731_340_800_002, 0),
            "dev-a",
            json!({ "name": "Todo", "color": "#aaa", "sort_key": "a", "created_at": 1, "updated_at": 1 }),
        ),
        record(
            s,
            "board_task_types",
            "y1",
            &hlc(1_731_340_800_003, 0),
            "dev-a",
            json!({ "name": "Bug", "color": "#f00", "sort_key": "a", "created_at": 1, "updated_at": 1 }),
        ),
        record(
            s,
            "board_tasks",
            "t1",
            &hlc(1_731_340_800_004, 0),
            "dev-a",
            json!({
                "column_id": "c1", "title": "Write the server", "type_id": null, "source": "", "description": "…",
                "sort_key": "a", "assignees": ["p1"], "created_at": 1, "updated_at": 1, "future_field": { "x": [1, 2.5] },
                "number": 1
            }),
        ),
    ]
}

#[tokio::test]
async fn push_and_pull_round_trip() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let mut records = board(&s);
    let mut purged = record(
        &s,
        "people",
        "p-gone",
        &hlc(1_731_340_800_005, 0),
        "dev-a",
        Value::Null,
    );
    purged["deleted"] = json!(true);
    purged["version"] = json!(7);
    records.push(purged);

    let body = api.push_ok(&s.access, records.clone()).await;
    for list in ["merged", "rejected", "refused"] {
        assert_eq!(body[list], json!([]), "{list}");
    }
    let accepted = body["accepted"].as_array().expect("accepted");
    assert_eq!(accepted.len(), 6);
    for (a, r) in accepted.iter().zip(&records) {
        assert_eq!(a["entity"], r["entity"]);
        assert_eq!(a["id"], r["id"]);
        assert_eq!(a.as_object().map(|o| o.len()), Some(3), "{a}");
    }
    let seq = seqs(&body);
    assert!(
        seq.windows(2).all(|w| w[0] < w[1]),
        "strictly increasing: {seq:?}"
    );

    let resp = api.get_auth("/v1/sync/pull", &s.access).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        resp.header("workdesk-protocol"),
        Some(current_protocol().as_str())
    );
    assert_eq!(resp.body["has_more"], false);
    assert_eq!(resp.body["next_seq"], *seq.last().expect("seq"));
    let pulled = resp.body["records"].as_array().expect("records");
    assert_eq!(pulled.len(), 6);
    let now = chrono::Utc::now().timestamp_millis();
    for (i, (p, r)) in pulled.iter().zip(&records).enumerate() {
        for key in [
            "entity",
            "id",
            "workspace_id",
            "data",
            "version",
            "hlc",
            "deleted",
            "device_id",
        ] {
            assert_eq!(p[key], r[key], "record {i} field {key}");
        }
        assert_eq!(p["server_seq"], seq[i]);
        let updated_at = p["updated_at"].as_i64().expect("updated_at");
        assert!((now - updated_at).abs() < 60_000);
        assert_eq!(p.as_object().map(|o| o.len()), Some(11), "{p}");
        // Field stamps written out: every data key and `deleted` at the record's stamp (none were sent).
        let record_stamp = fstamp(r["hlc"].as_str().expect("hlc"), "dev-a");
        let mut keys: Vec<String> = r["data"]
            .as_object()
            .map(|d| d.keys().cloned().collect())
            .unwrap_or_default();
        keys.push("deleted".into());
        let expected: serde_json::Map<String, Value> =
            keys.into_iter().map(|k| (k, json!(record_stamp))).collect();
        assert_eq!(p["fields"], Value::Object(expected), "record {i}");
    }
    // A version-2 pull is the same without field stamps.
    let mut without_fields = resp.body.clone();
    for r in without_fields["records"].as_array_mut().expect("records") {
        r.as_object_mut().expect("record").remove("fields");
    }
    assert_eq!(api.pull_in("2", &s.access, 0, None).await, without_fields);
}

/// A note (protocol version 2).
fn note(s: &Session, id: &str, h: &str, title: &str, body: &str) -> Value {
    record(
        s,
        "notes",
        id,
        h,
        "dev-a",
        json!({ "title": title, "body": body, "pinned": 0, "created_at": 1, "updated_at": 1 }),
    )
}

#[tokio::test]
async fn notes_sync_in_version_2() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    // A note body is Markdown of up to about 1 MiB.
    let long_body = format!(
        "# Plan\n\n{}",
        "- [ ] a line with \"quotes\", a \\ backslash, ünïcödé and a tab\t\n".repeat(16_000)
    );
    assert!(long_body.len() > 1024 * 1024, "{}", long_body.len());
    let mut records = board(&s);
    records.push(note(
        &s,
        "n1",
        &hlc(1_731_340_800_010, 0),
        "Plan",
        &long_body,
    ));
    records.push(record(
        &s,
        "notes",
        "n2",
        &hlc(1_731_340_800_011, 0),
        "dev-a",
        json!({ "title": "Pinned", "body": "", "pinned": 1, "created_at": 2, "updated_at": 2 }),
    ));

    let body = api.push_in("2", &s.access, records.clone()).await;
    assert_eq!(body.status, StatusCode::OK, "{}", body.text);
    assert_eq!(body.body["rejected"], json!([]));
    let seq = seqs(&body.body);
    assert_eq!(seq.len(), 7);

    let pulled = api.pull_in("2", &s.access, 0, None).await;
    assert_eq!(pulled["has_more"], false);
    assert_eq!(pulled["next_seq"], seq[6]);
    let pulled = pulled["records"].as_array().expect("records");
    assert_eq!(pulled.len(), 7);
    for (i, (p, r)) in pulled.iter().zip(&records).enumerate() {
        for key in [
            "entity",
            "id",
            "workspace_id",
            "data",
            "version",
            "hlc",
            "deleted",
            "device_id",
        ] {
            assert_eq!(p[key], r[key], "record {i} field {key}");
        }
        assert_eq!(p["server_seq"], seq[i]);
    }
    assert_eq!(pulled[5]["data"]["body"], long_body.as_str());

    // Notes follow the rules of every entity: merged field by field, the later change of a field wins, and a
    // version-2 push that did not win whole is rejected with the stored result.
    let pin = record(
        &s,
        "notes",
        "n1",
        &hlc(1_731_340_800_020, 0),
        "dev-b",
        json!({ "pinned": 1, "updated_at": 3 }),
    );
    let pinned = api.push_in("2", &s.access, vec![pin]).await;
    assert_eq!(pinned.status, StatusCode::OK, "{}", pinned.text);
    let pin_seq = seqs(&pinned.body)[0];
    // Older than the pin, newer than the note's title and body: those two fields win, the pin stays.
    let stale = api
        .push_in(
            "2",
            &s.access,
            vec![note(&s, "n1", &hlc(1_731_340_800_015, 0), "Old", "old")],
        )
        .await;
    assert_eq!(stale.status, StatusCode::OK, "{}", stale.text);
    assert_eq!(stale.body["accepted"], json!([]));
    let rejected = &stale.body["rejected"][0];
    assert_eq!(rejected["entity"], "notes");
    let stored = &rejected["server_record"];
    assert_eq!(stored["entity"], "notes");
    assert!(stored["server_seq"].as_i64().expect("seq") > pin_seq);
    assert_eq!(stored["hlc"], hlc(1_731_340_800_020, 0).as_str());
    assert_eq!(stored["device_id"], "dev-b");
    assert!(stored.get("fields").is_none(), "{stored}");
    assert_eq!(
        stored["data"],
        json!({ "title": "Old", "body": "old", "pinned": 1, "created_at": 1, "updated_at": 3 })
    );
}

/// A task's updates (its timeline) are records of version 3: a version-2 request may neither push nor pull them, a
/// version-3 request syncs them like any entity, and two updates added at once are both kept.
#[tokio::test]
async fn task_updates_sync_from_version_3() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let update = |id: &str, h: &str, dev: &str, at: i64, text: &str| {
        record(
            &s,
            "board_task_updates",
            id,
            h,
            dev,
            json!({ "task_id": "t1", "at": at, "text": text, "author": "Ada", "created_at": 1, "updated_at": 1 }),
        )
    };
    let task = record(
        &s,
        "board_tasks",
        "t1",
        &hlc(1_000, 0),
        "dev-a",
        json!({ "title": "x", "column_id": "c1", "start_date": "2026-12-01", "due_date": null }),
    );
    let u1 = update("u1", &hlc(1_001, 0), "dev-a", 1_764_547_200_000, "Kick-off");

    // Version 2 does not know the entity.
    let refused = api
        .push_in("2", &s.access, vec![task.clone(), u1.clone()])
        .await;
    assert_field_error(&refused, "records[1].entity");
    assert_eq!(api.pull(&s.access, 0, None).await["records"], json!([]));

    // Version 3 pushes and pulls it; two devices adding an update at once both keep theirs.
    let pushed = api
        .push_ok(
            &s.access,
            vec![
                task.clone(),
                u1.clone(),
                update("u2", &hlc(1_002, 0), "dev-b", 1_764_633_600_000, "Review"),
            ],
        )
        .await;
    assert_eq!(outcome(&pushed, "accepted").len(), 3);
    let pulled = api.pull(&s.access, 0, None).await;
    assert_eq!(ids(&pulled), ["t1", "u1", "u2"]);
    assert_eq!(pulled["records"][1]["data"]["text"], "Kick-off");
    assert_eq!(pulled["records"][0]["data"]["start_date"], "2026-12-01");

    // A version-2 pull never sends them (the task, with its new fields kept in `data`, it does).
    let old = api.pull_in("2", &s.access, 0, None).await;
    assert_eq!(ids(&old), ["t1"]);
    assert_eq!(old["next_seq"], seqs(&pushed)[0]);
    assert_eq!(old["has_more"], false);
    assert_eq!(old["records"][0]["data"]["start_date"], "2026-12-01");

    // An edit of one update's text leaves the other alone, and the later change of a field wins.
    let mut edit = update(
        "u1",
        &hlc(1_010, 0),
        "dev-b",
        1_764_547_200_000,
        "Kick-off, moved",
    );
    edit["data"] = json!({ "text": "Kick-off, moved", "updated_at": 2 });
    api.push_ok(&s.access, vec![edit]).await;
    let pulled = api.pull(&s.access, 0, None).await;
    let records = pulled["records"].as_array().expect("records");
    let u1 = records.iter().find(|r| r["id"] == "u1").expect("u1");
    let u2 = records.iter().find(|r| r["id"] == "u2").expect("u2");
    assert_eq!(u1["data"]["text"], "Kick-off, moved");
    assert_eq!(u1["data"]["at"], 1_764_547_200_000_i64);
    assert_eq!(u2["data"]["text"], "Review");

    // In a project, every member adds updates.
    let editor = api.new_user().await;
    let p = api.new_project(&s, "Board").await;
    api.add_member(&s, &p, &editor).await;
    let in_project = |id: &str, h: &str, dev: &str, text: &str| {
        record_in(
            &p,
            "board_task_updates",
            id,
            h,
            dev,
            json!({ "task_id": "pt", "at": 5, "text": text, "author": "", "created_at": 5, "updated_at": 5 }),
        )
    };
    api.push_ok(
        &s.access,
        vec![
            record_in(
                &p,
                "board_tasks",
                "pt",
                &hlc(2_000, 0),
                "dev-a",
                json!({ "title": "p" }),
            ),
            in_project("pu1", &hlc(2_001, 0), "dev-a", "owner"),
        ],
    )
    .await;
    api.push_ok(
        &editor.access,
        vec![in_project("pu2", &hlc(2_001, 0), "dev-e", "editor")],
    )
    .await;
    let both = api.pull_ws(&editor.access, &p, 0, None).await;
    let both = ids(&both);
    assert!(
        both.ends_with(&["pt".to_string(), "pu1".to_string(), "pu2".to_string()]),
        "{both:?}"
    );
}

/// Custom fields are records of version 3: a field, then one record per task value. Two fields of one task filled
/// in at once are both kept; the same value set on two devices (one deterministic id) keeps the later one.
#[tokio::test]
async fn custom_fields_sync_from_version_3() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let field = |id: &str, h: &str, name: &str, kind: &str| {
        record(
            &s,
            "board_fields",
            id,
            h,
            "dev-a",
            json!({ "name": name, "kind": kind, "options": [], "show_on_card": 0, "sort_key": "a",
                    "created_at": 1, "updated_at": 1 }),
        )
    };
    let value = |id: &str, h: &str, dev: &str, field_id: &str, v: Value| {
        record(
            &s,
            "board_field_values",
            id,
            h,
            dev,
            json!({ "task_id": "t1", "field_id": field_id, "value": v, "created_at": 1, "updated_at": 1 }),
        )
    };
    let task = record(
        &s,
        "board_tasks",
        "t1",
        &hlc(1_000, 0),
        "dev-a",
        json!({ "title": "x" }),
    );
    let mut status = field("f1", &hlc(1_001, 0), "Status", "select");
    status["data"]["options"] = json!([{ "id": "o1", "name": "Blocked", "color": "red" }]);
    let points = field("f2", &hlc(1_002, 0), "Points", "number");

    for (i, r) in [&status, &points].into_iter().enumerate() {
        let refused = api
            .push_in("2", &s.access, vec![task.clone(), r.clone()])
            .await;
        assert_field_error(&refused, "records[1].entity");
        let v = value(&format!("v{i}"), &hlc(1_003, 0), "dev-a", "f1", json!("o1"));
        let refused = api.push_in("2", &s.access, vec![task.clone(), v]).await;
        assert_field_error(&refused, "records[1].entity");
    }

    // Two devices fill in two fields of the task at once: both values are kept.
    api.push_ok(&s.access, vec![task, status, points]).await;
    api.push_ok(
        &s.access,
        vec![value("v-f1", &hlc(2_000, 0), "dev-a", "f1", json!("o1"))],
    )
    .await;
    api.push_ok(
        &s.access,
        vec![value("v-f2", &hlc(2_000, 0), "dev-b", "f2", json!(3.5))],
    )
    .await;
    // The same value set on two devices: one record, the later change wins whatever the order of the pushes.
    let later = value("v-f2", &hlc(2_100, 0), "dev-a", "f2", json!(8));
    let earlier = value("v-f2", &hlc(2_050, 0), "dev-b", "f2", json!(5));
    api.push_ok(&s.access, vec![later]).await;
    let answer = api.push_ok(&s.access, vec![earlier]).await;
    assert_eq!(outcome(&answer, "accepted"), &Vec::<Value>::new());

    let pulled = api.pull(&s.access, 0, None).await;
    let records = pulled["records"].as_array().expect("records");
    let get = |id: &str| records.iter().find(|r| r["id"] == id).expect(id).clone();
    assert_eq!(get("f1")["data"]["options"][0]["name"], "Blocked");
    assert_eq!(get("v-f1")["data"]["value"], "o1");
    assert_eq!(get("v-f2")["data"]["value"], 8);
    assert_eq!(
        records.iter().filter(|r| r["id"] == "v-f2").count(),
        1,
        "{records:?}"
    );

    // A version-2 pull sends neither the fields nor the values.
    assert_eq!(ids(&api.pull_in("2", &s.access, 0, None).await), ["t1"]);

    // In a project every member adds fields and fills them in.
    let editor = api.new_user().await;
    let p = api.new_project(&s, "Board").await;
    api.add_member(&s, &p, &editor).await;
    api.push_ok(
        &editor.access,
        vec![
            record_in(&p, "board_tasks", "pt", &hlc(3_000, 0), "dev-e", json!({ "title": "p" })),
            record_in(
                &p,
                "board_fields",
                "pf",
                &hlc(3_001, 0),
                "dev-e",
                json!({ "name": "Done", "kind": "checkbox", "options": [], "show_on_card": 1, "sort_key": "a",
                        "created_at": 3, "updated_at": 3 }),
            ),
            record_in(
                &p,
                "board_field_values",
                "pv",
                &hlc(3_002, 0),
                "dev-e",
                json!({ "task_id": "pt", "field_id": "pf", "value": 1, "created_at": 3, "updated_at": 3 }),
            ),
        ],
    )
    .await;
    let seen = ids(&api.pull_ws(&s.access, &p, 0, None).await);
    assert!(
        seen.ends_with(&["pt".to_string(), "pf".to_string(), "pv".to_string()]),
        "{seen:?}"
    );
}

/// Version 1 (announced, or no header) is no longer served; version 2 still pushes and pulls notes.
#[tokio::test]
async fn version_1_is_no_longer_served() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let task = record(
        &s,
        "board_tasks",
        "t1",
        &hlc(1, 0),
        "dev-a",
        json!({ "title": "x" }),
    );
    let n1 = note(&s, "n1", &hlc(2, 0), "T", "B");
    let mut unknown = n1.clone();
    unknown["entity"] = json!("not_an_entity");

    for protocol in ["1", "", "0", "6"] {
        let push = api.push_in(protocol, &s.access, vec![task.clone()]).await;
        assert_error(&push, 426, "unsupported_protocol");
        let pull = api
            .request(
                reqwest::Method::GET,
                "/v1/sync/pull",
                Some(&s.access),
                None,
                &[("workdesk-protocol", protocol)],
            )
            .await;
        assert_error(&pull, 426, "unsupported_protocol");
    }
    assert_eq!(api.pull(&s.access, 0, None).await["records"], json!([]));

    // Versions 2 and 3 push notes; an unknown entity stays unknown in both.
    for protocol in ["2", "3"] {
        let resp = api
            .push_in(protocol, &s.access, vec![task.clone(), n1.clone()])
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
        assert_eq!(resp.body["accepted"][1]["entity"], "notes");
        let bad = api
            .push_in(protocol, &s.access, vec![task.clone(), unknown.clone()])
            .await;
        assert_field_error(&bad, "records[1].entity");
        assert_eq!(
            bad.body["error"]["message"],
            "records[1].entity is not a known entity."
        );
    }
}

/// A page stops early when its records' `data` passes about 4 MiB (big notes), always keeps at least one record, and
/// says `has_more` so the client goes on; nothing is lost or repeated.
#[tokio::test]
async fn pull_pages_stop_at_a_size_budget() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    // 1.5 MiB each: two fit in 4 MiB, a third does not. One per push (a request is at most 5 MiB).
    let big = "x".repeat(1_536 * 1024);
    let names = ["big1", "big2", "big3", "big4", "big5"];
    for (i, id) in names.iter().enumerate() {
        let h = hlc(1_731_340_800_100 + i as u64, 0);
        let resp = api
            .push_in("2", &s.access, vec![note(&s, id, &h, id, &big)])
            .await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
    }
    let small = note(&s, "small", &hlc(1_731_340_800_200, 0), "small", "tiny");
    assert_eq!(
        api.push_in("2", &s.access, vec![small]).await.status,
        StatusCode::OK
    );

    let mut cursor = 0;
    let mut seen = Vec::new();
    let mut pages = Vec::new();
    loop {
        let page = api.pull_in("2", &s.access, cursor, None).await;
        let got = ids(&page);
        assert!(!got.is_empty() || page["has_more"] == false, "{page}");
        pages.push(got.len());
        seen.extend(got);
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            break;
        }
    }
    assert_eq!(seen, ["big1", "big2", "big3", "big4", "big5", "small"]);
    assert_eq!(pages, [2, 2, 2], "pages of at most 4 MiB of data");

    // A single record over the budget still comes alone (a page always holds one), with has_more when more follow.
    let huge = "y".repeat(4_608 * 1024);
    let h = hlc(1_731_340_800_300, 0);
    let resp = api
        .push_in("2", &s.access, vec![note(&s, "huge", &h, "huge", &huge)])
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
    let after = api.pull_in("2", &s.access, cursor, None).await;
    assert_eq!(ids(&after), ["huge"]);
    assert_eq!(after["has_more"], false);
    // A limit smaller than the size cut still wins.
    let first = api.pull_in("2", &s.access, 0, Some(1)).await;
    assert_eq!(ids(&first), ["big1"]);
    assert_eq!(first["has_more"], true);
}

/// Versions 2 and 3 pull the same records page by page (every entity is known to both); only version 3 gets field
/// stamps.
#[tokio::test]
async fn versions_2_and_3_page_alike() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let order = ["n0", "p1", "n1", "p2", "n2", "p3", "n3"];
    let records: Vec<Value> = order
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let h = hlc(1_000 + i as u64, 0);
            if id.starts_with('n') {
                note(&s, id, &h, id, "text")
            } else {
                record(&s, "people", id, &h, "dev-a", json!({ "name": id }))
            }
        })
        .collect();
    api.push_ok(&s.access, records).await;
    let mut purge = record(&s, "notes", "n3", &hlc(2_000, 0), "dev-a", Value::Null);
    purge["deleted"] = json!(true);
    api.push_ok(&s.access, vec![purge]).await;

    let page_through = |protocol: &'static str| {
        let (api, s) = (&api, &s);
        async move {
            let (mut pages, mut cursor) = (Vec::new(), 0);
            for _ in 0..10 {
                let page = api.pull_in(protocol, &s.access, cursor, Some(3)).await;
                for r in page["records"].as_array().expect("records") {
                    assert_eq!(
                        r.get("fields").is_some(),
                        protocol == "3",
                        "{protocol}: {r}"
                    );
                }
                cursor = page["next_seq"].as_i64().expect("next_seq");
                let more = page["has_more"] == true;
                pages.push((ids(&page), cursor, more));
                if !more {
                    break;
                }
            }
            pages
        }
    };
    let v2 = page_through("2").await;
    let v3 = page_through("3").await;
    assert_eq!(v2, v3);
    let seen: Vec<String> = v3.iter().flat_map(|(ids, _, _)| ids.clone()).collect();
    assert_eq!(seen, ["n0", "p1", "n1", "p2", "n2", "p3", "n3"]);
    assert_eq!(v3.len(), 3);
    assert_eq!(v3.last().map(|p| p.2), Some(false));
}

/// One field, many versions: the later `(hlc, device_id)` wins it. Version 3 gets `merged` (the stored result) when
/// its change lost; version 2 gets `rejected` with the same result. (On a column: a task also gets its number from the
/// server, see numbers.rs.)
#[tokio::test]
async fn last_writer_wins_by_hlc_then_device_id() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let (h1, h2, h3) = (hlc(1_000, 0), hlc(1_000, 1), hlc(2_000, 0));
    let task = |h: &str, dev: &str, title: &str| {
        record(&s, "board_columns", "t", h, dev, json!({ "title": title }))
    };

    let s1 = seqs(&api.push_ok(&s.access, vec![task(&h2, "dev-b", "B")]).await)[0];

    // Lesser pair → merged: nothing changed, the stored record comes back (with its field stamps).
    let older = api
        .push_ok(&s.access, vec![task(&h1, "dev-z", "old")])
        .await;
    assert_eq!(older["accepted"], json!([]));
    assert_eq!(older["rejected"], json!([]));
    let merged = &older["merged"][0];
    assert_eq!(
        (merged["entity"].as_str(), merged["id"].as_str()),
        (Some("board_columns"), Some("t"))
    );
    let stored = &merged["server_record"];
    assert_eq!(stored["hlc"], h2.as_str());
    assert_eq!(stored["device_id"], "dev-b");
    assert_eq!(stored["data"], json!({ "title": "B" }));
    assert_eq!(stored["server_seq"], s1);
    assert_eq!(stored["workspace_id"], s.workspace_id().as_str());
    assert!(stored["updated_at"].is_i64());
    assert_eq!(
        stored["fields"],
        json!({ "title": fstamp(&h2, "dev-b"), "deleted": fstamp(&h2, "dev-b") })
    );
    assert_eq!(stored.as_object().map(|o| o.len()), Some(11), "{stored}");
    // The same in version 2: rejected, without field stamps.
    let older_v2 = api
        .push_in("2", &s.access, vec![task(&h1, "dev-z", "old")])
        .await;
    assert_eq!(
        older_v2.body.as_object().map(|o| o.len()),
        Some(2),
        "{}",
        older_v2.text
    );
    let mut without_fields = stored.clone();
    without_fields
        .as_object_mut()
        .expect("record")
        .remove("fields");
    assert_eq!(
        older_v2.body["rejected"][0]["server_record"],
        without_fields
    );

    // Same HLC: the device id decides, byte-wise ("dev-D" < "dev-b" < "dev-c").
    let tie_lose = api.push_ok(&s.access, vec![task(&h2, "dev-D", "D")]).await;
    assert_eq!(tie_lose["merged"][0]["server_record"]["device_id"], "dev-b");
    let s2 = seqs(&api.push_ok(&s.access, vec![task(&h2, "dev-c", "C")]).await)[0];
    assert!(s2 > s1);

    // Equal pair → the same change, stored once: an identical retry is accepted with the stored seq, nothing new to
    // pull. A "retry" carrying another value under the same stamp keeps the stored value: version 3 gets it back as
    // merged, version 2 (which compares record stamps only) is accepted.
    let retry = api.push_ok(&s.access, vec![task(&h2, "dev-c", "C")]).await;
    assert_eq!(seqs(&retry), vec![s2]);
    assert_eq!(outcome(&retry, "merged").len(), 0);
    let odd = api
        .push_ok(&s.access, vec![task(&h2, "dev-c", "C (retry)")])
        .await;
    assert_eq!(
        odd["merged"][0]["server_record"]["data"],
        json!({ "title": "C" })
    );
    assert_eq!(odd["merged"][0]["server_record"]["server_seq"], s2);
    let odd_v2 = api
        .push_in("2", &s.access, vec![task(&h2, "dev-c", "C (retry)")])
        .await;
    assert_eq!(seqs(&odd_v2.body), vec![s2]);
    assert_eq!(api.pull(&s.access, s2, None).await["records"], json!([]));

    // Greater HLC wins whatever the device; a delete is a change of the field `deleted` like any other (the title
    // keeps the stamp of its last change).
    let mut delete = with_fields(
        task(&h3, "dev-a", "C"),
        json!({ "title": fstamp(&h2, "dev-c") }),
    );
    delete["deleted"] = json!(true);
    let s3 = seqs(&api.push_ok(&s.access, vec![delete]).await)[0];
    assert!(s3 > s2);
    // An older edit made offline that also says "not deleted" (every field at its record stamp: a version without
    // field stamps) loses `deleted`, but wins the title it changed after the title's last change.
    let stale = api
        .push_ok(
            &s.access,
            vec![task(&hlc(1_500, 0), "dev-z", "renamed offline")],
        )
        .await;
    let result = &stale["merged"][0]["server_record"];
    assert_eq!(result["deleted"], true);
    assert_eq!(result["data"], json!({ "title": "renamed offline" }));
    assert_eq!(result["hlc"], h3.as_str());
    assert_eq!(
        result["fields"],
        json!({ "title": fstamp(&hlc(1_500, 0), "dev-z"), "deleted": fstamp(&h3, "dev-a") })
    );
    assert!(result["server_seq"].as_i64().expect("seq") > s3);

    // Several versions of one record in one push are applied in order.
    let (h4, h5) = (hlc(3_000, 0), hlc(3_000, 1));
    let batch = api
        .push_ok(
            &s.access,
            vec![task(&h5, "dev-a", "h5"), task(&h4, "dev-a", "h4")],
        )
        .await;
    assert_eq!(batch["accepted"].as_array().map(Vec::len), Some(1));
    assert_eq!(batch["merged"][0]["server_record"]["hlc"], h5.as_str());
    assert_eq!(
        batch["merged"][0]["server_record"]["data"],
        json!({ "title": "h5" })
    );

    let all = api.pull(&s.access, 0, None).await;
    let records = all["records"].as_array().expect("records");
    assert_eq!(records.len(), 1, "one row per record: the latest version");
    assert_eq!(records[0]["data"], json!({ "title": "h5" }));
    assert_eq!(records[0]["deleted"], false);
}

/// The account's only record, as pulled.
async fn the_only_record(api: &Api, s: &Session) -> Value {
    let pulled = api.pull(&s.access, 0, None).await;
    let records = pulled["records"].as_array().expect("records");
    assert_eq!(records.len(), 1, "one row per record: {pulled}");
    records[0].clone()
}

/// `records.data` of the account's record `t` (a column), as stored.
async fn stored_task_data(api: &Api, s: &Session) -> Option<Value> {
    sqlx::query_scalar(
        "SELECT data FROM records WHERE user_id = $1 AND entity = 'board_columns' AND id = 't'",
    )
    .bind(s.user_id())
    .fetch_one(api.server.pool())
    .await
    .expect("stored row")
}

/// On a column: a task also gets its number from the server (see numbers.rs).
#[tokio::test]
async fn data_is_merged_key_by_key() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let task = |h: &str, data: Value| record(&s, "board_columns", "t", h, "dev-a", data);
    let stored = || the_only_record(&api, &s);
    let stored_in_db = || stored_task_data(&api, &s);

    // A newer client stores {a, b}; an older one, which does not know `b`, pushes a newer version without it.
    api.push_ok(
        &s.access,
        vec![task(&hlc(1_000, 0), json!({ "a": 1, "b": 2 }))],
    )
    .await;
    let older_client = api
        .push_ok(&s.access, vec![task(&hlc(2_000, 0), json!({ "a": 3 }))])
        .await;
    assert_eq!(older_client["rejected"], json!([]));
    let s2 = seqs(&older_client)[0];
    let merged = stored().await;
    assert_eq!(merged["data"], json!({ "a": 3, "b": 2 }));
    assert_eq!(merged["hlc"], hlc(2_000, 0).as_str());
    assert_eq!(merged["server_seq"], s2);
    assert_eq!(stored_in_db().await, Some(json!({ "a": 3, "b": 2 })));

    // A key sent as null is cleared, not kept; an object value is replaced whole.
    api.push_ok(
        &s.access,
        vec![task(
            &hlc(3_000, 0),
            json!({ "b": null, "n": { "x": 1, "y": 2 } }),
        )],
    )
    .await;
    api.push_ok(
        &s.access,
        vec![task(&hlc(3_500, 0), json!({ "n": { "x": 5 } }))],
    )
    .await;
    assert_eq!(
        stored().await["data"],
        json!({ "a": 3, "b": null, "n": { "x": 5 } })
    );

    // An older version still wins the keys the stored version does not have (no stamp there): it gets `merged`
    // with the result.
    let stale = api
        .push_ok(
            &s.access,
            vec![task(&hlc(1_500, 0), json!({ "z": 1, "a": 0 }))],
        )
        .await;
    assert_eq!(
        stale["merged"][0]["server_record"]["data"],
        json!({ "a": 3, "b": null, "n": { "x": 5 }, "z": 1 })
    );
    assert_eq!(
        stale["merged"][0]["server_record"]["hlc"],
        hlc(3_500, 0).as_str()
    );

    // A purge replaces the data with null.
    let mut purge = task(&hlc(4_000, 0), Value::Null);
    purge["deleted"] = json!(true);
    assert_eq!(seqs(&api.push_ok(&s.access, vec![purge]).await).len(), 1);
    let purged = stored().await;
    assert_eq!(purged["data"], Value::Null);
    assert_eq!(purged["deleted"], true);
    assert_eq!(stored_in_db().await, None);

    // Created again after the purge: only the new version's data, nothing of before.
    api.push_ok(&s.access, vec![task(&hlc(5_000, 0), json!({ "c": 1 }))])
        .await;
    let recreated = stored().await;
    assert_eq!(recreated["data"], json!({ "c": 1 }));
    assert_eq!(recreated["deleted"], false);
    assert_eq!(
        recreated["fields"],
        json!({ "c": fstamp(&hlc(5_000, 0), "dev-a"), "deleted": fstamp(&hlc(5_000, 0), "dev-a") })
    );
    // And later versions merge into that again.
    api.push_ok(&s.access, vec![task(&hlc(6_000, 0), json!({ "d": 2 }))])
        .await;
    assert_eq!(stored().await["data"], json!({ "c": 1, "d": 2 }));
}

#[tokio::test]
async fn sequence_numbers_strictly_increase_and_pages_follow_them() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let mut all_seqs = Vec::new();
    for batch in 0..3 {
        let records = (0..3)
            .map(|i| {
                record(
                    &s,
                    "people",
                    &format!("p{batch}-{i}"),
                    &hlc(10 + batch, i as u32),
                    "dev-a",
                    json!({}),
                )
            })
            .collect();
        all_seqs.extend(seqs(&api.push_ok(&s.access, records).await));
    }
    // A newer version gets a new, greater number than everything before it.
    all_seqs.extend(seqs(
        &api.push_ok(
            &s.access,
            vec![record(
                &s,
                "people",
                "p0-0",
                &hlc(99, 0),
                "dev-a",
                json!({ "v": 2 }),
            )],
        )
        .await,
    ));
    assert!(all_seqs.windows(2).all(|w| w[0] < w[1]), "{all_seqs:?}");

    // 9 live records (p0-0 moved to the end). Pages of 4.
    let page1 = api.pull(&s.access, 0, Some(4)).await;
    assert_eq!(page1["records"].as_array().map(Vec::len), Some(4));
    assert_eq!(page1["has_more"], true);
    let next1 = page1["next_seq"].as_i64().expect("next_seq");
    assert_eq!(page1["records"][3]["server_seq"], next1);
    let page2 = api.pull(&s.access, next1, Some(4)).await;
    assert_eq!(page2["records"].as_array().map(Vec::len), Some(4));
    assert_eq!(page2["has_more"], true);
    let next2 = page2["next_seq"].as_i64().expect("next_seq");
    let page3 = api.pull(&s.access, next2, Some(4)).await;
    assert_eq!(page3["records"].as_array().map(Vec::len), Some(1));
    assert_eq!(page3["has_more"], false);
    assert_eq!(page3["records"][0]["id"], "p0-0");
    let last = page3["next_seq"].as_i64().expect("next_seq");
    assert_eq!(last, *all_seqs.last().expect("seq"));
    let pulled: Vec<i64> = [&page1, &page2, &page3]
        .iter()
        .flat_map(|p| {
            p["records"]
                .as_array()
                .expect("records")
                .iter()
                .map(|r| r["server_seq"].as_i64().expect("seq"))
        })
        .collect();
    assert!(
        pulled.windows(2).all(|w| w[0] < w[1]),
        "ascending: {pulled:?}"
    );

    // Nothing after the end: next_seq stays at `since`. Exactly `limit` left: has_more is false.
    let empty = api.pull(&s.access, last, Some(4)).await;
    assert_eq!(
        empty,
        json!({ "records": [], "next_seq": last, "has_more": false })
    );
    assert_eq!(api.pull(&s.access, next2, Some(1)).await["has_more"], false);

    // Bad query parameters.
    for (query, field) in [
        ("since=-1", "since"),
        ("since=abc", "since"),
        ("limit=0", "limit"),
        ("limit=501", "limit"),
        ("limit=ten", "limit"),
    ] {
        assert_field_error(
            &api.get_auth(&format!("/v1/sync/pull?{query}"), &s.access)
                .await,
            field,
        );
    }
}

/// Pushes of one user are serialized, so a puller following `next_seq` never skips a record while pushes commit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_pushes_never_skip_sequence_numbers() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let api = Arc::new(api);
    const WRITERS: usize = 6;
    const BATCHES: usize = 5;
    const PER_BATCH: usize = 5;
    let mut writers = Vec::new();
    for w in 0..WRITERS {
        let (api, s) = (api.clone(), s.clone());
        writers.push(tokio::spawn(async move {
            let mut out = Vec::new();
            for b in 0..BATCHES {
                let records = (0..PER_BATCH)
                    .map(|i| {
                        record(
                            &s,
                            "board_tasks",
                            &format!("w{w}-b{b}-{i}"),
                            &hlc(5, i as u32),
                            &format!("dev-{w}"),
                            json!({}),
                        )
                    })
                    .collect();
                out.extend(seqs(&api.push_ok(&s.access, records).await));
            }
            out
        }));
    }
    let total = WRITERS * BATCHES * PER_BATCH;
    let mut seen = HashSet::new();
    let (mut cursor, mut last) = (0i64, 0i64);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    while seen.len() < total && tokio::time::Instant::now() < deadline {
        let page = api.pull(&s.access, cursor, Some(7)).await;
        for r in page["records"].as_array().expect("records") {
            let seq = r["server_seq"].as_i64().expect("seq");
            assert!(seq > last, "sequence must increase");
            last = seq;
            seen.insert(r["id"].as_str().expect("id").to_string());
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

#[tokio::test]
async fn invalid_pushes_are_rejected_whole() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let ok = || {
        record(
            &s,
            "board_tasks",
            "t1",
            &hlc(1, 0),
            "dev-a",
            json!({ "title": "x" }),
        )
    };
    let with = |patch: Value| {
        let mut r = ok();
        for (k, v) in patch.as_object().expect("object") {
            if v == "<remove>" {
                r.as_object_mut().expect("object").remove(k);
            } else {
                r[k] = v.clone();
            }
        }
        r
    };
    for (bad, field) in [
        (
            with(json!({ "entity": "board_task_assignees" })),
            "records[1].entity",
        ),
        (
            with(json!({ "entity": "app_settings" })),
            "records[1].entity",
        ),
        (
            with(json!({ "workspace_id": "<remove>" })),
            "records[1].workspace_id",
        ),
        (
            with(json!({ "workspace_id": "w".repeat(65) })),
            "records[1].workspace_id",
        ),
        (
            with(json!({ "entity": "notes", "workspace_id": uuid::Uuid::new_v4().to_string() })),
            "records[1].entity",
        ),
        (
            with(json!({ "entity": "workspaces", "id": uuid::Uuid::new_v4().to_string() })),
            "records[1].id",
        ),
        (
            with(json!({ "hlc": "1731340800000-00000" })),
            "records[1].hlc",
        ),
        (
            with(json!({ "hlc": "001731340800000:00000" })),
            "records[1].hlc",
        ),
        (with(json!({ "hlc": "<remove>" })), "records[1].hlc"),
        (with(json!({ "id": "" })), "records[1].id"),
        (with(json!({ "id": "x".repeat(65) })), "records[1].id"),
        (with(json!({ "id": "nul\u{0}id" })), "records[1].id"),
        (with(json!({ "device_id": "" })), "records[1].device_id"),
        (
            with(json!({ "device_id": "d".repeat(65) })),
            "records[1].device_id",
        ),
        (
            with(json!({ "device_id": "d\u{0}" })),
            "records[1].device_id",
        ),
        (with(json!({ "data": [1, 2] })), "records[1].data"),
        (with(json!({ "data": "text" })), "records[1].data"),
        (with(json!({ "version": -1 })), "records[1].version"),
        (with(json!({ "deleted": "yes" })), "records[1].deleted"),
        (json!("not an object"), "records[1]"),
        (with(json!({ "fields": [] })), "records[1].fields"),
        (
            with(json!({ "fields": { "title": 1 } })),
            "records[1].fields",
        ),
        (
            with(json!({ "fields": { "title": "000000000000001-00000" } })),
            "records[1].fields.title",
        ),
        (
            with(json!({ "fields": { "title": fstamp(&hlc(2, 0), "dev-a") } })),
            "records[1].fields.title",
        ),
        (
            with(json!({ "fields": { "deleted": fstamp(&hlc(1, 0), "dev-b") } })),
            "records[1].fields.deleted",
        ),
        (
            with(json!({ "fields": { "other": fstamp(&hlc(1, 0), "dev-a") } })),
            "records[1].fields.other",
        ),
    ] {
        let resp = api.push(&s.access, vec![ok(), bad.clone()]).await;
        assert_field_error(&resp, field);
        assert_eq!(
            resp.body["error"]["message"], resp.body["error"]["fields"][field],
            "{bad}"
        );
    }
    let resp = api
        .push(&s.access, vec![ok(), with(json!({ "hlc": "bad" }))])
        .await;
    assert_eq!(
        resp.body["error"]["message"],
        "records[1].hlc is not a valid HLC."
    );
    // Version 2: only this account's workspace (another one is invalid input, not refused); field stamps ignored.
    let elsewhere = with(json!({ "workspace_id": uuid::Uuid::new_v4().to_string() }));
    assert_field_error(
        &api.push_in("2", &s.access, vec![ok(), elsewhere.clone()])
            .await,
        "records[1].workspace_id",
    );
    let v2_stamps = with(json!({ "fields": { "title": "not a stamp" } }));
    let v2_ok = api.push_in("2", &s.access, vec![v2_stamps]).await;
    assert_eq!(v2_ok.status, StatusCode::OK, "{}", v2_ok.text);
    sqlx::query("DELETE FROM records WHERE user_id = $1")
        .bind(s.user_id())
        .execute(api.server.pool())
        .await
        .expect("clean up");
    // Version 3: valid input, refused (the account is not a member of such a project); nothing stored.
    let refused = api.push_ok(&s.access, vec![ok(), elsewhere.clone()]).await;
    assert_eq!(outcome(&refused, "accepted").len(), 1);
    assert_eq!(
        refused["refused"],
        json!([{ "entity": "board_tasks", "id": "t1", "workspace_id": elsewhere["workspace_id"],
                 "reason": "not_member" }])
    );
    sqlx::query("DELETE FROM records WHERE user_id = $1")
        .bind(s.user_id())
        .execute(api.server.pool())
        .await
        .expect("clean up");

    // More than 500 records.
    let too_many: Vec<Value> = (0..501)
        .map(|i| {
            record(
                &s,
                "people",
                &format!("p{i}"),
                &hlc(1, 0),
                "dev-a",
                json!({}),
            )
        })
        .collect();
    assert_field_error(&api.push(&s.access, too_many).await, "records");

    // Malformed bodies.
    assert_field_error(
        &api.post_auth("/v1/sync/push", &s.access, Some(json!({})))
            .await,
        "records",
    );
    assert_field_error(
        &api.post_auth("/v1/sync/push", &s.access, Some(json!({ "records": 5 })))
            .await,
        "records",
    );
    let raw = api
        .http
        .post(api.server.url("/v1/sync/push"))
        .bearer_auth(&s.access)
        .header("content-type", "application/json")
        .header("workdesk-protocol", current_protocol())
        .body("{not json")
        .send()
        .await
        .expect("send");
    assert_eq!(raw.status(), StatusCode::BAD_REQUEST);
    let body: Value = raw.json().await.expect("json");
    assert_eq!(body["error"]["code"], "validation");
    assert!(body["error"]["fields"]["body"].is_string());

    // Nothing was stored by any of them; exactly 500 records is fine.
    assert_eq!(api.pull(&s.access, 0, None).await["records"], json!([]));
    let max: Vec<Value> = (0..500)
        .map(|i| {
            record(
                &s,
                "people",
                &format!("p{i}"),
                &hlc(1, 0),
                "dev-a",
                json!({ "i": i }),
            )
        })
        .collect();
    assert_eq!(
        api.push_ok(&s.access, max).await["accepted"]
            .as_array()
            .map(Vec::len),
        Some(500)
    );
    assert_eq!(
        api.push_ok(&s.access, vec![]).await,
        json!({ "accepted": [], "merged": [], "rejected": [], "refused": [] })
    );
    let empty_v2 = api.push_in("2", &s.access, vec![]).await;
    assert_eq!(empty_v2.body, json!({ "accepted": [], "rejected": [] }));
}

#[tokio::test]
async fn nul_inside_data_is_replaced() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let body = api
        .push_ok(
            &s.access,
            vec![record(
                &s,
                "board_tasks",
                "t-nul",
                &hlc(1, 0),
                "dev-a",
                json!({ "title": "a\u{0}b", "k\u{0}": ["\u{0}"], "number": 1 }),
            )],
        )
        .await;
    assert_eq!(body["accepted"].as_array().map(Vec::len), Some(1));
    let pulled = api.pull(&s.access, 0, None).await;
    assert_eq!(
        pulled["records"][0]["data"],
        json!({ "title": "a\u{FFFD}b", "k\u{FFFD}": ["\u{FFFD}"], "number": 1 })
    );
}

#[tokio::test]
async fn bodies_over_5_mib_are_refused() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let big = json!({ "records": [record(&s, "board_tasks", "big", &hlc(1, 0), "dev-a", json!({ "description": "x".repeat(5 * 1024 * 1024) }))] });
    // Repeated: the 413 must reliably reach the client although it is decided before the upload finishes.
    for _ in 0..5 {
        let resp = api
            .http
            .post(api.server.url("/v1/sync/push"))
            .bearer_auth(&s.access)
            .header("workdesk-protocol", "2")
            .json(&big)
            .send()
            .await
            .expect("send oversized push");
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            resp.headers()["workdesk-protocol"],
            current_protocol().as_str()
        );
        let err: Value = resp.json().await.expect("413 body");
        assert_eq!(err["error"]["code"], "payload_too_large");
    }
    // Chunked (no Content-Length) is limited too.
    let stream = chunked_body(serde_json::to_vec(&big).expect("bytes"));
    let resp = api
        .http
        .post(api.server.url("/v1/sync/push"))
        .bearer_auth(&s.access)
        .header("content-type", "application/json")
        .header("workdesk-protocol", current_protocol())
        .body(reqwest::Body::wrap_stream(stream))
        .send()
        .await
        .expect("send chunked");
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let err: Value = resp.json().await.expect("413 body");
    assert_eq!(err["error"]["code"], "payload_too_large");

    // Just under the limit is accepted.
    let ok = record(
        &s,
        "board_tasks",
        "big",
        &hlc(1, 0),
        "dev-a",
        json!({ "description": "x".repeat(4 * 1024 * 1024) }),
    );
    assert_eq!(api.push(&s.access, vec![ok]).await.status, StatusCode::OK);
}

/// A body stream of 64 KiB chunks (no `Content-Length`).
fn chunked_body(
    bytes: Vec<u8>,
) -> impl futures_core::Stream<Item = Result<Vec<u8>, std::io::Error>> + Send + 'static {
    struct Chunks(Vec<u8>, usize);
    impl futures_core::Stream for Chunks {
        type Item = Result<Vec<u8>, std::io::Error>;
        fn poll_next(
            mut self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Self::Item>> {
            let start = self.1;
            if start >= self.0.len() {
                return std::task::Poll::Ready(None);
            }
            let end = (start + 64 * 1024).min(self.0.len());
            self.1 = end;
            std::task::Poll::Ready(Some(Ok(self.0[start..end].to_vec())))
        }
    }
    Chunks(bytes, 0)
}

#[tokio::test]
async fn users_are_isolated() {
    let Some(api) = setup().await else { return };
    let x = api.sign_in_as("sub-x", "x@example.com", "dev-x").await;
    let y = api.sign_in_as("sub-y", "y@example.com", "dev-y").await;
    assert_ne!(x.workspace_id(), y.workspace_id());

    let y_body = api
        .push_ok(
            &y.access,
            vec![
                record(
                    &y,
                    "board_tasks",
                    "same-id",
                    &hlc(100, 0),
                    "dev-y",
                    json!({ "owner": "Y" }),
                ),
                record(
                    &y,
                    "workspaces",
                    &y.workspace_id(),
                    &hlc(100, 0),
                    "dev-y",
                    json!({ "name": "Y's" }),
                ),
                record(
                    &y,
                    "notes",
                    "same-note",
                    &hlc(100, 0),
                    "dev-y",
                    json!({ "title": "Y's note", "body": "secret", "pinned": 1 }),
                ),
            ],
        )
        .await;
    assert_eq!(y_body["accepted"].as_array().map(Vec::len), Some(3));
    let y_before = api.pull(&y.access, 0, None).await;
    let y_before_v2 = api.pull_in("2", &y.access, 0, None).await;
    assert_eq!(
        ids(&y_before_v2),
        ["same-id", y.workspace_id().as_str(), "same-note"]
    );

    // X cannot read Y's records, in either version, nor by naming Y's workspace.
    for protocol in ["2", "3"] {
        assert_eq!(
            api.pull_in(protocol, &x.access, 0, None).await,
            json!({ "records": [], "next_seq": 0, "has_more": false })
        );
    }
    assert_error(
        &api.pull_ws_resp(&x.access, &y.workspace_id(), 0, None)
            .await,
        404,
        "not_found",
    );
    // A version-2 pull always reads the caller's own workspace, whatever it names.
    let v2_named = api
        .request(
            reqwest::Method::GET,
            &format!("/v1/sync/pull?workspace={}", y.workspace_id()),
            Some(&x.access),
            None,
            &[("workdesk-protocol", "2")],
        )
        .await;
    assert_eq!(v2_named.status, StatusCode::OK, "{}", v2_named.text);
    assert_eq!(v2_named.body["records"], json!([]));

    // X pushing the same entity + id (even with a greater HLC) creates X's own record; Y's is unchanged.
    let x_body = api
        .push_ok(
            &x.access,
            vec![record(
                &x,
                "board_tasks",
                "same-id",
                &hlc(999, 0),
                "dev-x",
                json!({ "owner": "X" }),
            )],
        )
        .await;
    assert_eq!(x_body["accepted"].as_array().map(Vec::len), Some(1));
    // An older HLC from X is not compared with Y's records either (a note included).
    let x_old = api
        .push_ok(
            &x.access,
            vec![
                record(&x, "people", "p", &hlc(1, 0), "dev-x", json!({})),
                record(
                    &x,
                    "notes",
                    "same-note",
                    &hlc(1, 0),
                    "dev-x",
                    json!({ "title": "X's note" }),
                ),
            ],
        )
        .await;
    assert_eq!(x_old["rejected"], json!([]));
    assert_eq!(x_old["accepted"].as_array().map(Vec::len), Some(2));

    // X cannot push into Y's workspace (records or the workspace row): version 3 refuses those records (another
    // workspace is not a project X is a member of), version 2 rejects the request as invalid.
    let mut into_y = record(
        &x,
        "board_tasks",
        "same-id",
        &hlc(5_000, 0),
        "dev-x",
        json!({ "owner": "X" }),
    );
    into_y["workspace_id"] = json!(y.workspace_id());
    let mut ws = record(
        &x,
        "workspaces",
        &y.workspace_id(),
        &hlc(5_000, 0),
        "dev-x",
        json!({ "name": "pwned" }),
    );
    for protocol in ["2", "3"] {
        assert_field_error(
            &api.push_in(protocol, &x.access, vec![ws.clone()]).await,
            "records[0].id",
        );
    }
    ws["workspace_id"] = json!(y.workspace_id());
    let refused = api
        .push_ok(&x.access, vec![into_y.clone(), ws.clone()])
        .await;
    assert_eq!(outcome(&refused, "accepted").len(), 0);
    let refused = outcome(&refused, "refused");
    assert_eq!(refused.len(), 2);
    for r in refused {
        assert_eq!(r["workspace_id"], y.workspace_id().as_str());
        assert_eq!(r["reason"], "not_member");
    }
    for bad in [into_y, ws] {
        assert_field_error(
            &api.push_in("2", &x.access, vec![bad]).await,
            "records[0].workspace_id",
        );
    }

    // Notes belong to the personal workspace only: naming another workspace is invalid in every version.
    let mut into_y_note = record(
        &x,
        "notes",
        "same-note",
        &hlc(5_000, 0),
        "dev-x",
        json!({ "title": "pwned" }),
    );
    into_y_note["workspace_id"] = json!(y.workspace_id());
    assert_field_error(
        &api.push(&x.access, vec![into_y_note.clone()]).await,
        "records[0].entity",
    );
    assert_field_error(
        &api.push_in("2", &x.access, vec![into_y_note]).await,
        "records[0].workspace_id",
    );

    assert_eq!(
        api.pull(&y.access, 0, None).await,
        y_before,
        "Y's data is untouched"
    );
    assert_eq!(api.pull_in("2", &y.access, 0, None).await, y_before_v2);
    let x_pull = api.pull(&x.access, 0, None).await;
    assert_eq!(ids(&x_pull), ["same-id", "p", "same-note"]);
    assert_eq!(x_pull["records"][2]["data"], json!({ "title": "X's note" }));
    let x_records = x_pull["records"].as_array().expect("records");
    assert!(x_records
        .iter()
        .all(|r| r["workspace_id"] == x.workspace_id().as_str()));
    assert_eq!(
        ids(&api.pull_in("2", &x.access, 0, None).await),
        ["same-id", "p", "same-note"]
    );
    assert_eq!(
        api.scalar_i64(
            "SELECT count(*) FROM records WHERE user_id = $1",
            y.user_id()
        )
        .await,
        3
    );
}

#[tokio::test]
async fn sync_requires_a_live_session() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    assert_error(
        &api.post("/v1/sync/push", json!({ "records": [] })).await,
        401,
        "unauthorized",
    );
    assert_error(&api.get("/v1/sync/pull").await, 401, "unauthorized");
    api.post_auth("/v1/auth/logout", &s.access, None).await;
    assert_error(&api.push(&s.access, vec![]).await, 401, "unauthorized");
    assert_error(
        &api.get_auth("/v1/sync/pull", &s.access).await,
        401,
        "unauthorized",
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Per-field merge (protocol version 3)
// ---------------------------------------------------------------------------------------------------------------

/// A task of the session's workspace with explicit field stamps.
fn stamped_task(s: &Session, h: &str, dev: &str, data: Value, fields: Value) -> Value {
    with_fields(record(s, "board_tasks", "t", h, dev, data), fields)
}

#[tokio::test]
async fn concurrent_changes_to_different_fields_are_both_kept() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let base_h = hlc(1_000, 0);
    let base = json!({ "title": "Task", "description": "", "column_id": "c1", "sort_key": "a" });
    let s0 = seqs(
        &api.push_ok(
            &s.access,
            vec![record(&s, "board_tasks", "t", &base_h, "dev-a", base)],
        )
        .await,
    )[0];
    let at_base = fstamp(&base_h, "dev-a");

    // Device A edits the description; device B, offline from the same base, drags the task to another column
    // (`column_id` and `sort_key` in one change). Each sends the whole task with the stamps it knows.
    let (ha, hb) = (hlc(2_000, 0), hlc(2_500, 0));
    let edit = stamped_task(
        &s,
        &ha,
        "dev-a",
        json!({ "title": "Task", "description": "Details", "column_id": "c1", "sort_key": "a" }),
        json!({ "title": at_base, "column_id": at_base, "sort_key": at_base, "deleted": at_base,
                "description": fstamp(&ha, "dev-a") }),
    );
    let mv = stamped_task(
        &s,
        &hb,
        "dev-b",
        json!({ "title": "Task", "description": "", "column_id": "c2", "sort_key": "m" }),
        json!({ "title": at_base, "description": at_base, "deleted": at_base,
                "column_id": fstamp(&hb, "dev-b"), "sort_key": fstamp(&hb, "dev-b") }),
    );
    // A is first and wins everything it sent: accepted.
    let a = api.push_ok(&s.access, vec![edit.clone()]).await;
    let sa = seqs(&a)[0];
    assert!(sa > s0);
    // B is later; its description (at the base stamp) loses to A's: merged, with both changes. (The number the
    // server gave the task, which neither device sent, stays at the base stamp.)
    let b = api.push_ok(&s.access, vec![mv.clone()]).await;
    assert_eq!(outcome(&b, "accepted").len(), 0);
    let result = b["merged"][0]["server_record"].clone();
    let expected_data = json!({ "title": "Task", "description": "Details", "column_id": "c2", "sort_key": "m",
                                "number": 1 });
    assert_eq!(result["data"], expected_data);
    assert_eq!(result["hlc"], hb.as_str());
    assert_eq!(result["device_id"], "dev-b");
    assert_eq!(
        result["fields"],
        json!({ "title": at_base, "deleted": at_base, "description": fstamp(&ha, "dev-a"),
                "column_id": fstamp(&hb, "dev-b"), "sort_key": fstamp(&hb, "dev-b"), "number": at_base })
    );
    let sb = result["server_seq"].as_i64().expect("seq");
    assert!(sb > sa);
    // What is pulled is that result.
    let pulled = api.pull(&s.access, sa, None).await;
    assert_eq!(pulled["records"], json!([result]));

    // The other order ends with the same record (on another account, to compare).
    let t = api.new_user().await;
    let rebased = |r: &Value| {
        let mut r = r.clone();
        r["workspace_id"] = json!(t.workspace_id());
        r
    };
    api.push_ok(
        &t.access,
        vec![rebased(&record(
            &s,
            "board_tasks",
            "t",
            &base_h,
            "dev-a",
            json!({ "title": "Task", "description": "", "column_id": "c1", "sort_key": "a" }),
        ))],
    )
    .await;
    let first = api.push_ok(&t.access, vec![rebased(&mv)]).await;
    assert_eq!(outcome(&first, "accepted").len(), 1, "{first}");
    let second = api.push_ok(&t.access, vec![rebased(&edit)]).await;
    let other = &second["merged"][0]["server_record"];
    for key in ["data", "fields", "hlc", "device_id", "deleted", "version"] {
        assert_eq!(other[key], result[key], "{key}");
    }

    // Both change the same field: the later change wins, whichever arrives first.
    let (h1, h2) = (hlc(3_000, 0), hlc(3_000, 1));
    let title = |h: &str, dev: &str, t: &str| {
        stamped_task(
            &s,
            h,
            dev,
            json!({ "title": t }),
            json!({ "deleted": at_base }),
        )
    };
    let later = api
        .push_ok(&s.access, vec![title(&h2, "dev-b", "B's title")])
        .await;
    assert_eq!(outcome(&later, "accepted").len(), 1);
    let earlier = api
        .push_ok(&s.access, vec![title(&h1, "dev-a", "A's title")])
        .await;
    let kept = &earlier["merged"][0]["server_record"];
    assert_eq!(kept["data"]["title"], "B's title");
    assert_eq!(kept["data"]["description"], "Details");
    // Nothing changed, so no new number.
    assert_eq!(kept["server_seq"], seqs(&later)[0]);
}

/// `accepted` only when the push won everything it sent (and keys it did not send keep their value); anything else is
/// `merged`. An idempotent retry is accepted with the stored seq.
#[tokio::test]
async fn accepted_and_merged_boundary() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let h0 = hlc(1_000, 0);
    let first = record(
        &s,
        "board_tasks",
        "t",
        &h0,
        "dev-a",
        json!({ "title": "T", "future": "kept" }),
    );
    let s0 = seqs(&api.push_ok(&s.access, vec![first.clone()]).await)[0];
    // An identical retry: accepted with the stored seq, nothing new to pull.
    let retry = api.push_ok(&s.access, vec![first]).await;
    assert_eq!(seqs(&retry), vec![s0]);
    assert_eq!(api.pull(&s.access, s0, None).await["records"], json!([]));

    // A push that names only `title` (it does not know `future`) and wins it: accepted, `future` kept.
    let h1 = hlc(2_000, 0);
    let older_client = record(
        &s,
        "board_tasks",
        "t",
        &h1,
        "dev-b",
        json!({ "title": "T1" }),
    );
    let s1 = seqs(&api.push_ok(&s.access, vec![older_client.clone()]).await)[0];
    assert!(s1 > s0);
    let stored = api.pull(&s.access, s0, None).await["records"][0].clone();
    // (`number` is the server's, given at the first push.)
    assert_eq!(
        stored["data"],
        json!({ "title": "T1", "future": "kept", "number": 1 })
    );
    assert_eq!(stored["fields"]["future"], fstamp(&h0, "dev-a"));
    // Retried after it was stored: still accepted, same seq.
    assert_eq!(
        seqs(&api.push_ok(&s.access, vec![older_client]).await),
        vec![s1]
    );

    // The newest record stamp, but one of its field stamps is older than the stored one: merged.
    let h2 = hlc(3_000, 0);
    let partly_stale = stamped_task(
        &s,
        &h2,
        "dev-c",
        json!({ "title": "stale title", "future": "new" }),
        json!({ "title": fstamp(&h0, "dev-c") }),
    );
    let answer = api.push_ok(&s.access, vec![partly_stale.clone()]).await;
    assert_eq!(outcome(&answer, "accepted").len(), 0);
    let merged = &answer["merged"][0]["server_record"];
    assert_eq!(
        merged["data"],
        json!({ "title": "T1", "future": "new", "number": 1 })
    );
    assert_eq!(merged["hlc"], h2.as_str());
    let s2 = merged["server_seq"].as_i64().expect("seq");
    assert!(s2 > s1);
    // Its retry changes nothing: merged again with the same seq.
    let again = api.push_ok(&s.access, vec![partly_stale]).await;
    assert_eq!(again["merged"][0]["server_record"]["server_seq"], s2);

    // Every field newer, record stamp too: accepted.
    let h3 = hlc(4_000, 0);
    let s3 = seqs(
        &api.push_ok(
            &s.access,
            vec![record(
                &s,
                "board_tasks",
                "t",
                &h3,
                "dev-a",
                json!({ "title": "T3" }),
            )],
        )
        .await,
    )[0];
    assert!(s3 > s2);

    // Field stamps lower than the record's and still winning every key: accepted (the record stamp is the push's).
    let h4 = hlc(5_000, 0);
    let h35 = hlc(4_500, 0);
    let accepted = api
        .push_ok(
            &s.access,
            vec![stamped_task(
                &s,
                &h4,
                "dev-a",
                json!({ "future": "f4" }),
                json!({ "future": fstamp(&h35, "dev-a"), "deleted": fstamp(&h35, "dev-a") }),
            )],
        )
        .await;
    assert_eq!(outcome(&accepted, "accepted").len(), 1, "{accepted}");
    let last = api.pull(&s.access, s3, None).await["records"][0].clone();
    assert_eq!(
        last["data"],
        json!({ "title": "T3", "future": "f4", "number": 1 })
    );
    assert_eq!(
        last["fields"],
        json!({ "title": fstamp(&h3, "dev-a"), "future": fstamp(&h35, "dev-a"),
                "deleted": fstamp(&h35, "dev-a"), "number": fstamp(&h0, "dev-a") })
    );
    assert_eq!(
        (last["hlc"].as_str(), last["device_id"].as_str()),
        (Some(h4.as_str()), Some("dev-a"))
    );
}

/// Purges stay whole-record: a purge and an edit are compared by record stamp.
#[tokio::test]
async fn purge_against_edit() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    api.push_ok(
        &s.access,
        vec![record(
            &s,
            "board_tasks",
            "t",
            &hlc(1_000, 0),
            "dev-a",
            json!({ "title": "T", "x": 1 }),
        )],
    )
    .await;
    let mut purge = record(&s, "board_tasks", "t", &hlc(3_000, 0), "dev-b", Value::Null);
    purge["deleted"] = json!(true);
    let sp = seqs(&api.push_ok(&s.access, vec![purge.clone()]).await)[0];

    // An edit older than the purge (even with a field stamp the purge never had): merged, the purge comes back.
    let old_edit = record(
        &s,
        "board_tasks",
        "t",
        &hlc(2_000, 0),
        "dev-a",
        json!({ "title": "edited", "y": 2 }),
    );
    let answer = api.push_ok(&s.access, vec![old_edit]).await;
    let kept = &answer["merged"][0]["server_record"];
    assert_eq!(kept["data"], Value::Null);
    assert_eq!(kept["deleted"], true);
    assert_eq!(kept["server_seq"], sp);
    assert_eq!(
        kept["fields"],
        json!({ "deleted": fstamp(&hlc(3_000, 0), "dev-b") })
    );
    // In version 2: rejected with the purge.
    let old_v2 = record(
        &s,
        "board_tasks",
        "t",
        &hlc(2_000, 0),
        "dev-a",
        json!({ "title": "edited" }),
    );
    let rejected = api.push_in("2", &s.access, vec![old_v2]).await;
    assert_eq!(
        rejected.body["rejected"][0]["server_record"]["data"],
        Value::Null
    );

    // A purge older than the stored purge: merged. The same purge again: accepted, same seq.
    let mut older_purge = purge.clone();
    older_purge["hlc"] = json!(hlc(2_500, 0));
    let answer = api.push_ok(&s.access, vec![older_purge, purge]).await;
    assert_eq!(
        answer["merged"][0]["server_record"]["hlc"],
        hlc(3_000, 0).as_str()
    );
    assert_eq!(seqs(&answer), vec![sp]);

    // An edit newer than the purge brings the record back as it is: none of the keys from before the purge (but the
    // task's number, which the server keeps for its id).
    let new_edit = record(
        &s,
        "board_tasks",
        "t",
        &hlc(4_000, 0),
        "dev-a",
        json!({ "title": "again" }),
    );
    assert_eq!(
        outcome(&api.push_ok(&s.access, vec![new_edit]).await, "accepted").len(),
        1
    );
    let back = api.pull(&s.access, sp, None).await["records"][0].clone();
    assert_eq!(back["data"], json!({ "title": "again", "number": 1 }));
    assert_eq!(back["deleted"], false);

    // A purge older than the live version loses whole: merged with the live record.
    let mut late_purge = record(&s, "board_tasks", "t", &hlc(3_500, 0), "dev-z", Value::Null);
    late_purge["deleted"] = json!(true);
    let answer = api.push_ok(&s.access, vec![late_purge]).await;
    assert_eq!(
        answer["merged"][0]["server_record"]["data"],
        json!({ "title": "again", "number": 1 })
    );
}

/// Version 2: no field stamps either way, `accepted` when the result has the pushed record stamp, else `rejected`
/// with the stored result; its records are merged like any other.
#[tokio::test]
async fn version_2_requests_are_merged_without_field_stamps() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let v2 = |records: Vec<Value>| {
        let (api, s) = (&api, &s);
        async move {
            let resp = api.push_in("2", &s.access, records).await;
            assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
            let keys: Vec<&String> = resp.body.as_object().expect("object").keys().collect();
            assert_eq!(keys, ["accepted", "rejected"], "{}", resp.text);
            resp.body
        }
    };
    let h1 = hlc(1_000, 0);
    let body = v2(vec![record(
        &s,
        "board_tasks",
        "t",
        &h1,
        "dev-old",
        json!({ "title": "T", "desc": "D" }),
    )])
    .await;
    let s1 = seqs(&body)[0];

    // A version-3 device changes the description only.
    let h3 = hlc(3_000, 0);
    api.push_ok(
        &s.access,
        vec![stamped_task(
            &s,
            &h3,
            "dev-new",
            json!({ "title": "T", "desc": "D3" }),
            json!({ "title": fstamp(&h1, "dev-old"), "deleted": fstamp(&h1, "dev-old") }),
        )],
    )
    .await;

    // The version-2 device renamed the task at 2000, before that: its record stamp loses, its title (newer than
    // the title's stamp) wins. Rejected with the result, which changed (a new seq).
    let h2 = hlc(2_000, 0);
    let body = v2(vec![record(
        &s,
        "board_tasks",
        "t",
        &h2,
        "dev-old",
        json!({ "title": "T2", "desc": "D" }),
    )])
    .await;
    assert_eq!(body["accepted"], json!([]));
    let result = &body["rejected"][0]["server_record"];
    assert!(result.get("fields").is_none(), "{result}");
    // (`number` is the server's, given at the first push at that push's stamp.)
    assert_eq!(
        result["data"],
        json!({ "title": "T2", "desc": "D3", "number": 1 })
    );
    assert_eq!(result["hlc"], h3.as_str());
    let s2 = result["server_seq"].as_i64().expect("seq");
    assert!(s2 > s1);
    // Version 3 sees the stamps of that result.
    let pulled = api.pull(&s.access, s1, None).await["records"][0].clone();
    assert_eq!(
        pulled["fields"],
        json!({ "title": fstamp(&h2, "dev-old"), "desc": fstamp(&h3, "dev-new"),
                "deleted": fstamp(&h2, "dev-old"), "number": fstamp(&h1, "dev-old") })
    );
    // Version 2 pulls never carry them.
    let pulled_v2 = api.pull_in("2", &s.access, 0, None).await;
    assert!(pulled_v2["records"][0].get("fields").is_none());
    assert_eq!(
        pulled_v2["records"][0]["data"],
        json!({ "title": "T2", "desc": "D3", "number": 1 })
    );

    // A version-2 push with the newest record stamp wins every key it sends: accepted; keys it lacks are kept.
    let h4 = hlc(4_000, 0);
    let body = v2(vec![record(
        &s,
        "board_tasks",
        "t",
        &h4,
        "dev-old",
        json!({ "title": "T4" }),
    )])
    .await;
    let s4 = seqs(&body)[0];
    assert!(s4 > s2);
    assert_eq!(
        api.pull_in("2", &s.access, s2, None).await["records"][0]["data"],
        json!({ "title": "T4", "desc": "D3", "number": 1 })
    );
    // Its idempotent retry: accepted with the stored seq.
    let body = v2(vec![record(
        &s,
        "board_tasks",
        "t",
        &h4,
        "dev-old",
        json!({ "title": "T4" }),
    )])
    .await;
    assert_eq!(seqs(&body), vec![s4]);
}

/// Rows stored before field stamps existed (or written since by a binary that does not know them) have every field
/// at their record stamp.
#[tokio::test]
async fn rows_without_field_stamps_have_every_field_at_the_record_stamp() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let pool = api.server.pool();
    // What the previous binary stored: no field stamps at all. (A column: a task the server would also number, see
    // numbers.rs.)
    let h1 = hlc(1_000, 0);
    sqlx::query(
        "INSERT INTO records (user_id, entity, id, workspace_id, data, version, hlc, deleted, device_id, server_seq, \
         updated_at) VALUES ($1, 'board_columns', 'legacy', $2, $3, 1, $4, false, 'dev-old', \
         nextval('records_server_seq'), 0)",
    )
    .bind(s.user_id())
    .bind(s.workspace_id())
    .bind(json!({ "title": "T", "desc": "D" }))
    .bind(&h1)
    .execute(pool)
    .await
    .expect("legacy row");
    let pulled = api.pull(&s.access, 0, None).await["records"][0].clone();
    let at_h1 = fstamp(&h1, "dev-old");
    assert_eq!(
        pulled["fields"],
        json!({ "title": at_h1, "desc": at_h1, "deleted": at_h1 })
    );
    let legacy_seq = pulled["server_seq"].as_i64().expect("seq");
    // An identical version-2 retry changes nothing (the stamps are only written out, not a change).
    let retry = api
        .push_in(
            "2",
            &s.access,
            vec![record(
                &s,
                "board_columns",
                "legacy",
                &h1,
                "dev-old",
                json!({ "title": "T", "desc": "D" }),
            )],
        )
        .await;
    assert_eq!(seqs(&retry.body), vec![legacy_seq]);
    // A version-3 change merges against those stamps.
    let h2 = hlc(2_000, 0);
    let older_field = fstamp(&hlc(500, 0), "dev-new");
    let answer = api
        .push_ok(
            &s.access,
            vec![with_fields(
                record(
                    &s,
                    "board_columns",
                    "legacy",
                    &h2,
                    "dev-new",
                    json!({ "title": "T2", "desc": "stale" }),
                ),
                json!({ "desc": older_field, "deleted": older_field }),
            )],
        )
        .await;
    let result = &answer["merged"][0]["server_record"];
    assert_eq!(result["data"], json!({ "title": "T2", "desc": "D" }));
    let stored: (Value, String) = sqlx::query_as(
        "SELECT field_hlcs, field_hlcs_stamp FROM records WHERE user_id = $1 AND id = 'legacy'",
    )
    .bind(s.user_id())
    .fetch_one(pool)
    .await
    .expect("stored stamps");
    assert_eq!(stored.0, result["fields"]);
    assert_eq!(stored.1, fstamp(&h2, "dev-new"));

    // The previous binary (after a rollback) writes a newer version with its own statement, leaving the stamps of
    // the version before: those no longer belong to the row, so every field is at the new record stamp.
    let h3 = hlc(3_000, 0);
    sqlx::query(
        "UPDATE records SET data = data || $2, version = 9, hlc = $3, device_id = 'dev-old', deleted = false, \
         server_seq = nextval('records_server_seq'), updated_at = 0 WHERE user_id = $1 AND id = 'legacy'",
    )
    .bind(s.user_id())
    .bind(json!({ "desc": "rolled back" }))
    .bind(&h3)
    .execute(pool)
    .await
    .expect("old binary's write");
    let after = api.pull(&s.access, 0, None).await["records"][0].clone();
    let at_h3 = fstamp(&h3, "dev-old");
    assert_eq!(
        after["fields"],
        json!({ "title": at_h3, "desc": at_h3, "deleted": at_h3 })
    );
    assert_eq!(
        after["data"],
        json!({ "title": "T2", "desc": "rolled back" })
    );
}

/// Drawings (protocol 5): a version-5 client pushes and pulls them, an element's properties merge key by key, and a
/// version-4 client neither sees them nor may push them.
#[tokio::test]
async fn drawings_sync_in_version_5_only() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let mut records = board(&s);
    let n = records.len();
    records.push(record(
        &s,
        "drawings",
        "d1",
        &hlc(1_731_340_800_010, 0),
        "dev-a",
        json!({ "title": "Kiến trúc", "pinned": 0, "created_at": 1, "updated_at": 1 }),
    ));
    records.push(record(
        &s,
        "drawing_elements",
        "e1",
        &hlc(1_731_340_800_011, 0),
        "dev-a",
        json!({
            "drawing_id": "d1", "kind": "shape", "shape": "rect", "sort_key": "V", "group_id": "",
            "geometry": { "x": 0, "y": 0, "w": 160, "h": 60 }, "style": { "stroke": "ink", "seed": 3 },
            "text": "API", "binding": {}, "created_at": 1, "updated_at": 1
        }),
    ));
    let pushed = api.push_in("5", &s.access, records.clone()).await;
    assert_eq!(pushed.status, StatusCode::OK, "{}", pushed.text);
    assert_eq!(seqs(&pushed.body).len(), n + 2);

    // Another device moves the element while this one renames it: both keys win.
    let moved = record(
        &s,
        "drawing_elements",
        "e1",
        &hlc(1_731_340_800_020, 0),
        "dev-b",
        json!({ "geometry": { "x": 40, "y": 0, "w": 160, "h": 60 }, "updated_at": 2 }),
    );
    let renamed = record(
        &s,
        "drawing_elements",
        "e1",
        &hlc(1_731_340_800_021, 0),
        "dev-a",
        json!({ "text": "API gateway", "updated_at": 3 }),
    );
    for r in [moved, renamed] {
        let resp = api.push_in("5", &s.access, vec![r]).await;
        assert_eq!(resp.status, StatusCode::OK, "{}", resp.text);
    }
    let pulled = api.pull_in("5", &s.access, 0, None).await;
    let element = pulled["records"]
        .as_array()
        .expect("records")
        .iter()
        .find(|r| r["entity"] == "drawing_elements")
        .expect("the element")
        .clone();
    assert_eq!(element["data"]["geometry"]["x"], 40);
    assert_eq!(element["data"]["text"], "API gateway");
    assert_eq!(element["data"]["kind"], "shape");

    // Version 4 knows no drawings: none are pulled, and pushing one is invalid.
    let old = api.pull_in("4", &s.access, 0, None).await;
    assert!(old["records"]
        .as_array()
        .expect("records")
        .iter()
        .all(|r| r["entity"] != "drawings" && r["entity"] != "drawing_elements"));
    let refused = api.push_in("4", &s.access, vec![records[n].clone()]).await;
    assert_error(&refused, 400, "validation");
}
