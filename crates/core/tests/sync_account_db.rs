//! Account databases (`docs/sync-protocol.md` → Account databases and the default board) and the engine's
//! `wrong_account` guard.

mod support;

use rusqlite::OptionalExtension;
use support::{device, FakeServer};
use workdesk_core::board;
use workdesk_core::sync::{self, seed_id, Hlc, SyncEngine};
use workdesk_core::Store;

#[test]
fn an_account_database_starts_with_a_placeholder_workspace_and_no_board() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts").join("u1").join("workdesk.db");
    let ws = uuid::Uuid::now_v7().to_string();
    let store = Store::open_account(&path, &ws).unwrap();
    assert_eq!(store.workspace_id(), ws);
    assert_eq!(
        store.account_workspace_id().unwrap().as_deref(),
        Some(ws.as_str())
    );
    let db = rusqlite::Connection::open(&path).unwrap();
    let (hlc, dirty, version): (String, i64, i64) = db
        .query_row(
            "SELECT hlc, dirty, version FROM workspaces WHERE id = ?1",
            [&ws],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(hlc, Hlc::ZERO.to_string());
    assert_eq!((dirty, version), (0, 0));
    assert!(
        board::list_columns(&store, None).unwrap().is_empty(),
        "never seeded on open"
    );
    assert!(board::list_types(&store, None).unwrap().is_empty());
    assert_eq!(sync::pending_changes(&store).unwrap(), 0);
    drop(store);

    // Reopening (the same account, or any connection that does not know the account) keeps it as it is.
    let again = Store::open_account(&path, &ws).unwrap();
    assert_eq!(again.workspace_id(), ws);
    let any = Store::open(&path).unwrap();
    assert_eq!(any.workspace_id(), ws);
    assert!(board::list_columns(&any, None).unwrap().is_empty());
    let workspaces: i64 = db
        .query_row("SELECT count(*) FROM workspaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(workspaces, 1);

    // The local profile is not an account database.
    let local = Store::open(&dir.path().join("workdesk.db")).unwrap();
    assert_eq!(local.account_workspace_id().unwrap(), None);
}

#[test]
fn an_account_database_refuses_another_account() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let ws = uuid::Uuid::now_v7().to_string();
    drop(Store::open_account(&path, &ws).unwrap());
    let err = Store::open_account(&path, &uuid::Uuid::now_v7().to_string())
        .err()
        .unwrap();
    assert_eq!(err.code(), "wrong_account");
    assert!(err.to_string().contains("different account"), "{err}");

    // A local-profile database can't become an account database.
    let local = dir.path().join("workdesk.db");
    drop(Store::open(&local).unwrap());
    let err = Store::open_account(&local, &ws).err().unwrap();
    assert_eq!(err.code(), "wrong_account");
    let db = rusqlite::Connection::open(&local).unwrap();
    let bound: Option<String> = db
        .query_row(
            "SELECT value FROM sync_state WHERE key = 'account_workspace_id'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert_eq!(bound, None, "left untouched");
}

#[tokio::test]
async fn the_engine_refuses_a_database_of_another_account() {
    let server = FakeServer::new();
    let a = device(&server);

    let other = uuid::Uuid::now_v7().to_string();
    let engine = SyncEngine::new(&a.path, &other, server.transport()).unwrap();
    let err = engine.sync_once().await.unwrap_err();
    assert_eq!(err.code(), "wrong_account");

    // The local profile is never synced either.
    let local = a.dir.path().join("workdesk.db");
    drop(Store::open(&local).unwrap());
    let engine = SyncEngine::new(&local, &server.workspace_id, server.transport()).unwrap();
    assert_eq!(
        engine.sync_once().await.unwrap_err().code(),
        "wrong_account"
    );
    assert_eq!(server.calls(), 0, "nothing was sent with that session");

    // The right account syncs.
    assert!(a.engine.sync_once().await.is_ok());
}

#[test]
fn seeded_ids_are_uuid_v5_of_the_workspace() {
    let ws = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
    let id = seed_id(ws, "board_columns", "Pending");
    assert_eq!(id, seed_id(ws, "board_columns", "Pending"));
    let parsed = uuid::Uuid::parse_str(&id).unwrap();
    assert_eq!(parsed.get_version_num(), 5);
    let expected = uuid::Uuid::new_v5(
        &uuid::Uuid::parse_str(ws).unwrap(),
        b"board_columns/Pending",
    );
    assert_eq!(parsed, expected);
    assert_ne!(id, seed_id(ws, "board_task_types", "Pending"));
    assert_ne!(
        id,
        seed_id(
            "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5c",
            "board_columns",
            "Pending"
        )
    );
}
