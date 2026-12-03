//! `/v1/sync/*`: push / pull, last writer wins, sequence numbers, paging, validation, limits, isolation, and what
//! each protocol version may push and pull (`notes` is version 2).

use std::collections::{BTreeSet, HashMap, HashSet};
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
                "sort_key": "a", "assignees": ["p1"], "created_at": 1, "updated_at": 1, "future_field": { "x": [1, 2.5] }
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
    assert_eq!(body["rejected"], json!([]));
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
    assert_eq!(resp.header("workdesk-protocol"), Some("2"));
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
        assert_eq!(p.as_object().map(|o| o.len()), Some(10), "{p}");
    }
    // Without notes, a version-1 pull is the same.
    assert_eq!(api.pull_in("1", &s.access, 0, None).await, resp.body);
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

/// The `id`s of a pull answer's records, in order.
fn ids(pull: &Value) -> Vec<String> {
    pull["records"]
        .as_array()
        .expect("records")
        .iter()
        .map(|r| r["id"].as_str().expect("id").to_string())
        .collect()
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

    // Notes follow the rules of every entity: data merged key by key, last writer wins, the stored record returned.
    let pin = record(
        &s,
        "notes",
        "n1",
        &hlc(1_731_340_800_020, 0),
        "dev-b",
        json!({ "pinned": 1, "updated_at": 3 }),
    );
    let pin_seq = seqs(&api.push_ok(&s.access, vec![pin]).await)[0];
    let stale = api
        .push_ok(
            &s.access,
            vec![note(&s, "n1", &hlc(1_731_340_800_015, 0), "Old", "old")],
        )
        .await;
    assert_eq!(stale["accepted"], json!([]));
    let rejected = &stale["rejected"][0];
    assert_eq!(rejected["entity"], "notes");
    let stored = &rejected["server_record"];
    assert_eq!(stored["entity"], "notes");
    assert_eq!(stored["server_seq"], pin_seq);
    assert_eq!(stored["device_id"], "dev-b");
    assert_eq!(
        stored["data"],
        json!({ "title": "Plan", "body": long_body, "pinned": 1, "created_at": 1, "updated_at": 3 })
    );
}

#[tokio::test]
async fn version_1_cannot_push_notes() {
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

    // Version 1, announced or by default (no header): exactly like an unknown entity, and the whole push is refused.
    for protocol in ["1", ""] {
        let resp = api
            .push_in(protocol, &s.access, vec![task.clone(), n1.clone()])
            .await;
        assert_field_error(&resp, "records[1].entity");
        assert_eq!(
            resp.body["error"]["message"],
            "records[1].entity is not a known entity."
        );
        let as_unknown = api
            .push_in(protocol, &s.access, vec![task.clone(), unknown.clone()])
            .await;
        assert_eq!(resp.status, as_unknown.status);
        assert_eq!(resp.body, as_unknown.body);
    }
    assert_eq!(
        api.pull_in("2", &s.access, 0, None).await["records"],
        json!([])
    );

    // Version 1 still pushes what it knows; version 2 pushes notes; an unknown entity stays unknown in version 2.
    let v1 = api.push_in("1", &s.access, vec![task.clone()]).await;
    assert_eq!(v1.status, StatusCode::OK, "{}", v1.text);
    assert_eq!(v1.body["accepted"].as_array().map(Vec::len), Some(1));
    let v2 = api.push_in("2", &s.access, vec![n1.clone()]).await;
    assert_eq!(v2.status, StatusCode::OK, "{}", v2.text);
    assert_eq!(v2.body["accepted"][0]["entity"], "notes");
    assert_field_error(
        &api.push_in("2", &s.access, vec![unknown]).await,
        "records[0].entity",
    );
    // A version-1 push of a note that exists is refused too (it is never compared with the stored one).
    let mut newer = n1;
    newer["hlc"] = json!(hlc(3, 0));
    assert_field_error(
        &api.push_in("1", &s.access, vec![newer]).await,
        "records[0].entity",
    );
    // Unsupported versions are refused before anything else.
    for protocol in ["3", "0"] {
        let resp = api.push_in(protocol, &s.access, vec![task.clone()]).await;
        assert_error(&resp, 426, "unsupported_protocol");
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

/// Notes before, between and after the records version 1 knows: version 1 pulls only those, page by page, with
/// `next_seq` and `has_more` counting only them; version 2 pulls everything.
#[tokio::test]
async fn version_1_pulls_never_see_notes() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let order = [
        "n0", "p1", "n1", "n2", "p2", "n3", "p3", "p4", "n4", "n5", "p5", "n6", "n7",
    ];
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
    let mut seq_of: HashMap<String, i64> = order
        .iter()
        .map(|id| id.to_string())
        .zip(seqs(&api.push_ok(&s.access, records).await))
        .collect();
    // A purged note (tombstone) and a later version of the first note: both hidden from version 1 as well.
    let mut purge = record(&s, "notes", "n7", &hlc(2_000, 0), "dev-a", Value::Null);
    purge["deleted"] = json!(true);
    let n0 = note(&s, "n0", &hlc(2_001, 0), "n0", "edited");
    let later = seqs(&api.push_ok(&s.access, vec![purge, n0]).await);
    seq_of.insert("n7".into(), later[0]);
    seq_of.insert("n0".into(), later[1]);
    let seq = |id: &str| seq_of[id];
    let everything = [
        "p1", "n1", "n2", "p2", "n3", "p3", "p4", "n4", "n5", "p5", "n6", "n7", "n0",
    ];
    let visible_to_1 = ["p1", "p2", "p3", "p4", "p5"];

    // Version 2 sees everything.
    let all = api.pull_in("2", &s.access, 0, None).await;
    assert_eq!(ids(&all), everything);
    assert_eq!(all["next_seq"], seq("n0"));
    assert_eq!(all["has_more"], false);

    // Version 1 (announced, or no header): only the records it knows, identical to version 2's; next_seq is the
    // last returned record's, not the last note's.
    for protocol in ["1", ""] {
        let v1 = api.pull_in(protocol, &s.access, 0, None).await;
        assert_eq!(ids(&v1), visible_to_1, "{protocol:?}");
        assert_eq!(v1["next_seq"], seq("p5"));
        assert_eq!(v1["has_more"], false);
        for r in v1["records"].as_array().expect("records") {
            let same = all["records"]
                .as_array()
                .expect("records")
                .iter()
                .find(|a| a["id"] == r["id"]);
            assert_eq!(Some(r), same);
        }
    }

    // Pages of 2 in version 1: the notes neither fill a page nor make has_more true.
    let mut pages = Vec::new();
    let mut cursor = 0;
    for _ in 0..10 {
        let page = api.pull_in("1", &s.access, cursor, Some(2)).await;
        cursor = page["next_seq"].as_i64().expect("next_seq");
        let more = page["has_more"] == true;
        pages.push((ids(&page), cursor, more));
        if !more {
            break;
        }
    }
    let page = |ids: &[&str], next: &str, more: bool| {
        (
            ids.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            seq(next),
            more,
        )
    };
    assert_eq!(
        pages,
        [
            page(&["p1", "p2"], "p2", true),
            page(&["p3", "p4"], "p4", true),
            page(&["p5"], "p5", false),
        ]
    );
    // Exactly `limit` visible records left, then only notes: has_more is false.
    let rest = api.pull_in("1", &s.access, seq("p3"), Some(2)).await;
    assert_eq!(ids(&rest), ["p4", "p5"]);
    assert_eq!(rest["has_more"], false);
    assert_eq!(rest["next_seq"], seq("p5"));
    // A cursor inside a run of notes.
    let inside = api.pull_in("1", &s.access, seq("n1"), Some(1)).await;
    assert_eq!(ids(&inside), ["p2"]);
    assert_eq!(inside["has_more"], true);
    assert_eq!(inside["next_seq"], seq("p2"));
    // Only notes after the cursor: nothing, and next_seq stays at `since`.
    for limit in [Some(2), None] {
        assert_eq!(
            api.pull_in("1", &s.access, seq("p5"), limit).await,
            json!({ "records": [], "next_seq": seq("p5"), "has_more": false })
        );
    }

    // Version 2 pages through everything, notes included: nothing lost or repeated.
    let (mut seen, mut cursor, mut done) = (Vec::new(), 0, false);
    for _ in 0..10 {
        let page = api.pull_in("2", &s.access, cursor, Some(3)).await;
        seen.extend(ids(&page));
        cursor = page["next_seq"].as_i64().expect("next_seq");
        if page["has_more"] == false {
            done = true;
            break;
        }
    }
    assert!(done);
    assert_eq!(seen, everything);
    assert_eq!(cursor, seq("n0"));
}

#[tokio::test]
async fn last_writer_wins_by_hlc_then_device_id() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let (h1, h2, h3) = (hlc(1_000, 0), hlc(1_000, 1), hlc(2_000, 0));
    let task = |h: &str, dev: &str, title: &str| {
        record(&s, "board_tasks", "t", h, dev, json!({ "title": title }))
    };

    let s1 = seqs(&api.push_ok(&s.access, vec![task(&h2, "dev-b", "B")]).await)[0];

    // Lesser pair → rejected with the stored record.
    let older = api
        .push_ok(&s.access, vec![task(&h1, "dev-z", "old")])
        .await;
    assert_eq!(older["accepted"], json!([]));
    let rejected = &older["rejected"][0];
    assert_eq!(
        (rejected["entity"].as_str(), rejected["id"].as_str()),
        (Some("board_tasks"), Some("t"))
    );
    let stored = &rejected["server_record"];
    assert_eq!(stored["hlc"], h2.as_str());
    assert_eq!(stored["device_id"], "dev-b");
    assert_eq!(stored["data"], json!({ "title": "B" }));
    assert_eq!(stored["server_seq"], s1);
    assert_eq!(stored["workspace_id"], s.workspace_id().as_str());
    assert!(stored["updated_at"].is_i64());
    assert_eq!(stored.as_object().map(|o| o.len()), Some(10), "{stored}");

    // Same HLC: the device id decides, byte-wise ("dev-D" < "dev-b" < "dev-c").
    let tie_lose = api.push_ok(&s.access, vec![task(&h2, "dev-D", "D")]).await;
    assert_eq!(
        tie_lose["rejected"][0]["server_record"]["device_id"],
        "dev-b"
    );
    let s2 = seqs(&api.push_ok(&s.access, vec![task(&h2, "dev-c", "C")]).await)[0];
    assert!(s2 > s1);

    // Equal pair → idempotent: accepted with the stored seq, nothing new to pull.
    let retry = api
        .push_ok(&s.access, vec![task(&h2, "dev-c", "C (retry)")])
        .await;
    assert_eq!(retry["rejected"], json!([]));
    assert_eq!(seqs(&retry), vec![s2]);
    assert_eq!(api.pull(&s.access, s2, None).await["records"], json!([]));

    // Greater HLC wins whatever the device; a delete is a version like any other.
    let mut delete = task(&h3, "dev-a", "deleted");
    delete["deleted"] = json!(true);
    let s3 = seqs(&api.push_ok(&s.access, vec![delete]).await)[0];
    assert!(s3 > s2);
    let stale = api
        .push_ok(&s.access, vec![task(&hlc(1_500, 0), "dev-z", "undelete")])
        .await;
    assert_eq!(stale["rejected"][0]["server_record"]["deleted"], true);

    // Several versions of one record in one push are applied in order.
    let (h4, h5) = (hlc(3_000, 0), hlc(3_000, 1));
    let batch = api
        .push_ok(
            &s.access,
            vec![task(&h5, "dev-a", "h5"), task(&h4, "dev-a", "h4")],
        )
        .await;
    assert_eq!(batch["accepted"].as_array().map(Vec::len), Some(1));
    assert_eq!(batch["rejected"][0]["server_record"]["hlc"], h5.as_str());

    let all = api.pull(&s.access, 0, None).await;
    let records = all["records"].as_array().expect("records");
    assert_eq!(records.len(), 1, "one row per record: the latest version");
    assert_eq!(records[0]["data"], json!({ "title": "h5" }));
}

/// The account's only record, as pulled.
async fn the_only_record(api: &Api, s: &Session) -> Value {
    let pulled = api.pull(&s.access, 0, None).await;
    let records = pulled["records"].as_array().expect("records");
    assert_eq!(records.len(), 1, "one row per record: {pulled}");
    records[0].clone()
}

/// `records.data` of the account's task `t`, as stored.
async fn stored_task_data(api: &Api, s: &Session) -> Option<Value> {
    sqlx::query_scalar(
        "SELECT data FROM records WHERE user_id = $1 AND entity = 'board_tasks' AND id = 't'",
    )
    .bind(s.user_id())
    .fetch_one(api.server.pool())
    .await
    .expect("stored row")
}

#[tokio::test]
async fn data_is_merged_key_by_key() {
    let Some(api) = setup().await else { return };
    let s = api.new_user().await;
    let task = |h: &str, data: Value| record(&s, "board_tasks", "t", h, "dev-a", data);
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

    // A losing version changes nothing, and the rejection returns the merged record.
    let stale = api
        .push_ok(&s.access, vec![task(&hlc(1_500, 0), json!({ "z": 1 }))])
        .await;
    assert_eq!(
        stale["rejected"][0]["server_record"]["data"],
        json!({ "a": 3, "b": null, "n": { "x": 5 } })
    );

    // A purge replaces the data with null.
    let mut purge = task(&hlc(4_000, 0), Value::Null);
    purge["deleted"] = json!(true);
    api.push_ok(&s.access, vec![purge]).await;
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
            with(json!({ "workspace_id": uuid::Uuid::new_v4().to_string() })),
            "records[1].workspace_id",
        ),
        (
            with(json!({ "workspace_id": "<remove>" })),
            "records[1].workspace_id",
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
        json!({ "accepted": [], "rejected": [] })
    );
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
                json!({ "title": "a\u{0}b", "k\u{0}": ["\u{0}"] }),
            )],
        )
        .await;
    assert_eq!(body["accepted"].as_array().map(Vec::len), Some(1));
    let pulled = api.pull(&s.access, 0, None).await;
    assert_eq!(
        pulled["records"][0]["data"],
        json!({ "title": "a\u{FFFD}b", "k\u{FFFD}": ["\u{FFFD}"] })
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
            .header("workdesk-protocol", "1")
            .json(&big)
            .send()
            .await
            .expect("send oversized push");
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(resp.headers()["workdesk-protocol"], "2");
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
    let y_before_v1 = api.pull_in("1", &y.access, 0, None).await;
    assert_eq!(ids(&y_before_v1), ["same-id", y.workspace_id().as_str()]);

    // X cannot read Y's records, in either version.
    for protocol in ["1", "2"] {
        assert_eq!(
            api.pull_in(protocol, &x.access, 0, None).await,
            json!({ "records": [], "next_seq": 0, "has_more": false })
        );
    }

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

    // X cannot push into Y's workspace (records or the workspace row).
    let mut into_y = record(
        &x,
        "board_tasks",
        "same-id",
        &hlc(5_000, 0),
        "dev-x",
        json!({ "owner": "X" }),
    );
    into_y["workspace_id"] = json!(y.workspace_id());
    assert_field_error(
        &api.push(&x.access, vec![into_y]).await,
        "records[0].workspace_id",
    );
    let mut ws = record(
        &x,
        "workspaces",
        &y.workspace_id(),
        &hlc(5_000, 0),
        "dev-x",
        json!({ "name": "pwned" }),
    );
    assert_field_error(
        &api.push(&x.access, vec![ws.clone()]).await,
        "records[0].id",
    );
    ws["workspace_id"] = json!(y.workspace_id());
    assert_field_error(
        &api.push(&x.access, vec![ws]).await,
        "records[0].workspace_id",
    );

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
        &api.push(&x.access, vec![into_y_note]).await,
        "records[0].workspace_id",
    );

    assert_eq!(
        api.pull(&y.access, 0, None).await,
        y_before,
        "Y's data is untouched"
    );
    assert_eq!(api.pull_in("1", &y.access, 0, None).await, y_before_v1);
    let x_pull = api.pull(&x.access, 0, None).await;
    assert_eq!(ids(&x_pull), ["same-id", "p", "same-note"]);
    assert_eq!(x_pull["records"][2]["data"], json!({ "title": "X's note" }));
    let x_records = x_pull["records"].as_array().expect("records");
    assert!(x_records
        .iter()
        .all(|r| r["workspace_id"] == x.workspace_id().as_str()));
    assert_eq!(
        ids(&api.pull_in("1", &x.access, 0, None).await),
        ["same-id", "p"]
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
