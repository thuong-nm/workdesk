//! Two accounts on one server never see or change each other's data, whatever ids or workspace ids a client sends,
//! and the client refuses to sync one account's database with another account's session.

use reqwest::{redirect, StatusCode};
use serde_json::{json, Value};
use workdesk_core::account::ApiError;
use workdesk_core::board::{self, NewTask};
use workdesk_core::sync::{SyncEngine, SyncRecord};

use crate::support::{pull_all, Cloud, GoogleUser, Import, Machine};

const VERIFIER: &str = "e2e-raw-verifier-0123456789-0123456789-0123456789";

fn http() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .build()
        .unwrap()
}

/// A sign-in done by hand over HTTP (a second session of `who`), returning the `Tokens` body: the access and
/// refresh tokens an attacker holding them could use directly.
async fn raw_tokens(cloud: &Cloud, who: &GoogleUser) -> Value {
    cloud.google.set_user(&who.subject, &who.email, &who.name);
    let mut url = url::Url::parse(&format!("{}/v1/auth/google/start", cloud.url)).unwrap();
    url.query_pairs_mut()
        .append_pair("redirect_uri", "http://127.0.0.1:9/callback")
        .append_pair("state", "e2e-raw-state")
        .append_pair(
            "code_challenge",
            &workdesk_server::oauth::pkce_challenge(VERIFIER),
        )
        .append_pair("code_challenge_method", "S256");
    // start → fake Google → callback → the app's redirect URI (not followed).
    let mut next = url.to_string();
    for _ in 0..3 {
        let resp = http().get(&next).send().await.unwrap();
        assert!(resp.status().is_redirection(), "{next}: {}", resp.status());
        next = resp.headers()["location"].to_str().unwrap().to_string();
    }
    let to_app = url::Url::parse(&next).unwrap();
    let code = to_app
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| panic!("no code in {to_app}"));
    let resp = http()
        .post(format!("{}/v1/auth/google/exchange", cloud.url))
        .header("workdesk-protocol", "1")
        .json(&json!({ "code": code, "code_verifier": VERIFIER, "device_id": "raw", "device_name": "raw" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json().await.unwrap()
}

async fn get(cloud: &Cloud, path: &str, bearer: &str) -> (StatusCode, Value) {
    let resp = http()
        .get(format!("{}{path}", cloud.url))
        .header("workdesk-protocol", "1")
        .bearer_auth(bearer)
        .send()
        .await
        .unwrap();
    let status = resp.status();
    (status, resp.json().await.unwrap_or(Value::Null))
}

/// The pulled records of a raw `GET /v1/sync/pull` answer.
fn pulled(body: &Value) -> Vec<SyncRecord> {
    serde_json::from_value(body["records"].clone()).unwrap()
}

fn task_record(id: &str, workspace_id: &str, column_id: &str, title: &str) -> SyncRecord {
    SyncRecord {
        entity: "board_tasks".into(),
        id: id.into(),
        workspace_id: workspace_id.into(),
        data: Some(json!({
            "column_id": column_id, "title": title, "type_id": null, "source": "", "description": "",
            "sort_key": "V", "assignees": [], "created_at": 1, "updated_at": 1
        })),
        version: 99,
        // Newer than every version written so far (all machines of this process share one clock), so it would beat
        // X's versions in a last-writer-wins comparison. Not a far-future value: Y pulls this record and the shared
        // clock follows what it pulls, which would disturb the tests running alongside.
        hlc: workdesk_core::sync::hlc::clock().tick().to_string(),
        deleted: false,
        device_id: "attacker".into(),
        server_seq: None,
        updated_at: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accounts_are_isolated() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (xu, yu) = (GoogleUser::new("xavier"), GoogleUser::new("yen"));
    let mut x = Machine::new("X", &cloud);
    let mut y = Machine::new("Y", &cloud);
    x.sign_in(&cloud, &xu, Import::No).await;
    y.sign_in(&cloud, &yu, Import::No).await;
    let (xs, ys) = (x.user().clone(), y.user().clone());
    assert_ne!(xs.id, ys.id);
    assert_ne!(xs.workspace_id, ys.workspace_id);
    x.sync().await;
    y.sync().await;
    let x_task = board::create_task(
        x.store(),
        NewTask {
            title: "X's secret".into(),
            assignees: vec!["Xavier".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let y_task = board::create_task(
        y.store(),
        NewTask {
            title: "Y's own".into(),
            ..Default::default()
        },
    )
    .unwrap();
    x.sync().await;
    y.sync().await;
    x.sync().await;
    let x_board = x.board();
    let x_records = pull_all(&x.client).await;
    let x_ids: Vec<&str> = x_records.iter().map(|r| r.id.as_str()).collect();

    // Y's pulls never contain X's records, and Y's board shows none of X's data.
    let y_records = pull_all(&y.client).await;
    assert!(!y_records.is_empty());
    for r in &y_records {
        assert_eq!(r.workspace_id, ys.workspace_id, "{r:?}");
        assert!(!x_ids.contains(&r.id.as_str()), "Y pulled X's {r:?}");
    }
    assert!(y.find_task(&x_task.id).is_none());
    assert!(y.people().is_empty());
    assert!(x_records.iter().all(|r| r.workspace_id == xs.workspace_id));

    // Y pushes records naming X's workspace: refused as a whole, nothing stored.
    let y_pending = board::resolve_column(y.store(), "Pending").unwrap();
    let x_pending = board::resolve_column(x.store(), "Pending").unwrap();
    for bad in [
        task_record(&x_task.id, &xs.workspace_id, &x_pending.id, "Hijacked"),
        SyncRecord {
            entity: "workspaces".into(),
            id: xs.workspace_id.clone(),
            workspace_id: xs.workspace_id.clone(),
            data: Some(json!({ "name": "Hijacked", "created_at": 1, "updated_at": 1 })),
            ..task_record("", "", "", "")
        },
        SyncRecord {
            entity: "workspaces".into(),
            id: xs.workspace_id.clone(),
            workspace_id: ys.workspace_id.clone(),
            data: Some(json!({ "name": "Hijacked", "created_at": 1, "updated_at": 1 })),
            ..task_record("", "", "", "")
        },
    ] {
        let err = y.client.push_records(&[bad]).await.unwrap_err();
        assert!(
            matches!(err, ApiError::Validation { .. }),
            "expected a validation error, got {err:?}"
        );
    }

    // Y pushes X's task id (and a purge of X's person) under Y's own workspace: stored for Y only.
    let x_person = &x_task.assignees[0];
    let hijack = task_record(&x_task.id, &ys.workspace_id, &y_pending.id, "Hijacked");
    let purge = SyncRecord {
        entity: "people".into(),
        id: x_person.id.clone(),
        workspace_id: ys.workspace_id.clone(),
        data: None,
        deleted: true,
        ..task_record("", "", "", "")
    };
    let resp = y.client.push_records(&[hijack, purge]).await.unwrap();
    assert_eq!(resp.accepted.len(), 2, "{resp:?}");
    y.sync().await;
    assert_eq!(
        y.task(&x_task.id).title,
        "Hijacked",
        "Y has its own record with that id"
    );
    x.sync().await;
    assert_eq!(x.board(), x_board, "X's data is unchanged");
    assert_eq!(
        pull_all(&x.client).await,
        x_records,
        "X's server data is unchanged"
    );

    // An engine bound to X's database but given Y's session refuses to run and pushes nothing.
    let unsynced = board::create_task(
        x.store(),
        NewTask {
            title: "X's unsynced secret".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let x_pending_changes = x.pending();
    assert!(x_pending_changes > 0);
    let y_before = pull_all(&y.client).await;
    let wrong = SyncEngine::new(&x.account_db(), &ys.workspace_id, y.client.clone()).unwrap();
    let err = wrong.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "wrong_account", "{err}");
    // Even when told X's workspace id, Y's session can't push X's rows: the server refuses them.
    let lying = SyncEngine::new(&x.account_db(), &xs.workspace_id, y.client.clone()).unwrap();
    let err = lying.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "server", "{err}");
    assert_eq!(
        pull_all(&y.client).await,
        y_before,
        "nothing reached Y's account"
    );
    assert_eq!(
        x.pending(),
        x_pending_changes,
        "X's changes are still waiting"
    );
    assert!(y.find_task(&unsynced.id).is_none());
    x.sync().await;
    assert_eq!(x.pending(), 0);
    assert!(pull_all(&x.client)
        .await
        .iter()
        .any(|r| r.id == unsynced.id));
    y.sync().await;
    assert!(y.find_task(&unsynced.id).is_none());

    // X's tokens can't read Y's data: no request selects another account.
    let tokens = raw_tokens(&cloud, &xu).await;
    assert_eq!(tokens["user"]["id"], xs.id.as_str());
    let access = tokens["access_token"].as_str().unwrap();
    let refresh = tokens["refresh_token"].as_str().unwrap();
    let y_ids: Vec<String> = pull_all(&y.client)
        .await
        .into_iter()
        .map(|r| r.id)
        .filter(|id| *id != x_task.id && *id != x_person.id)
        .collect();
    let y_query = format!(
        "/v1/sync/pull?since=0&limit=500&user_id={}&workspace_id={}",
        ys.id, ys.workspace_id
    );
    for path in ["/v1/sync/pull?since=0&limit=500", y_query.as_str()] {
        let (status, body) = get(&cloud, path, access).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        for r in pulled(&body) {
            assert_eq!(r.workspace_id, xs.workspace_id, "{path}: {r:?}");
            assert!(!y_ids.contains(&r.id), "{path}: X read Y's {r:?}");
            if r.id == x_task.id {
                assert_eq!(r.data.as_ref().unwrap()["title"], "X's secret");
            }
        }
    }
    let (status, me) = get(&cloud, "/v1/auth/me", access).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["user"]["id"], xs.id.as_str());
    // A refresh token is not an access token.
    let (status, _) = get(&cloud, "/v1/sync/pull", refresh).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Refreshing X's session gives X's session again.
    let resp = http()
        .post(format!("{}/v1/auth/refresh", cloud.url))
        .header("workdesk-protocol", "1")
        .json(&json!({ "refresh_token": refresh }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let refreshed: Value = resp.json().await.unwrap();
    assert_eq!(refreshed["user"]["id"], xs.id.as_str());
    let (status, body) = get(
        &cloud,
        &y_query,
        refreshed["access_token"].as_str().unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(pulled(&body)
        .iter()
        .all(|r| r.workspace_id == xs.workspace_id && !y_ids.contains(&r.id)));

    // Y's data is still Y's.
    assert_eq!(y.task(&y_task.id).title, "Y's own");
}
