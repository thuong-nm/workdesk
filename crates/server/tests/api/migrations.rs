//! Rolling back a release: the server starts on a database that a newer release has already migrated further
//! (migrations are additive only, see `workdesk_server::db`).

use reqwest::StatusCode;
use serde_json::json;
use sqlx::migrate::{MigrateError, Migration, MigrationType, Migrator};
use sqlx::{Connection, PgConnection, PgPool, SqlSafeStr};
use workdesk_server::db::MIGRATOR;
use workdesk_server::test_support::test_database;

use crate::common::*;

/// This binary's migrations plus the one a next release would add (additive, as every migration must be).
fn next_release() -> (Migrator, i64) {
    let mut migrations: Vec<Migration> = MIGRATOR.iter().cloned().collect();
    let next = migrations
        .iter()
        .map(|m| m.version)
        .max()
        .expect("embedded migrations")
        + 1;
    migrations.push(Migration::new(
        next,
        "next release".into(),
        MigrationType::Simple,
        "ALTER TABLE records ADD COLUMN next_release_note TEXT NOT NULL DEFAULT '';
         ALTER TABLE users ADD COLUMN next_release_flag BOOLEAN;
         CREATE TABLE next_release_things (id BIGINT PRIMARY KEY);"
            .into_sql_str(),
        false,
    ));
    (Migrator::with_migrations(migrations), next)
}

#[tokio::test]
async fn the_previous_binary_runs_on_a_database_a_newer_release_migrated() {
    let Some(database_url) = test_database().await else {
        return;
    };
    // Users signed in and synced before the update.
    let before = setup_on(&database_url, |_| {}).await;
    let user = before
        .sign_in_as("sub-ada", "ada@example.com", "dev-a")
        .await;
    let task = |h: &str, title: &str| {
        record(
            &user,
            "board_tasks",
            "t1",
            h,
            "dev-a",
            json!({ "title": title }),
        )
    };
    before
        .push_ok(&user.access, vec![task(&hlc(1_000, 0), "before")])
        .await;
    before.server.shutdown().await;

    // The new release starts and migrates the database further; then it is rolled back.
    let pool = PgPool::connect(&database_url).await.expect("connect");
    let (newer, next) = next_release();
    newer
        .run(&pool)
        .await
        .expect("the next release's migrations");
    // sqlx's default refuses to run on that database: the rolled-back binary would crash-loop. (On its own
    // connection, closed after: a refusing migrator returns without releasing its session-level advisory lock.)
    let strict = Migrator::with_migrations(MIGRATOR.iter().cloned().collect());
    let mut conn = PgConnection::connect(&database_url).await.expect("connect");
    match strict.run(&mut conn).await {
        Err(MigrateError::VersionMissing(v)) => assert_eq!(v, next),
        other => panic!("expected VersionMissing({next}), got {other:?}"),
    }
    conn.close().await.expect("close");

    // The previous binary (this one) starts on it and serves everything.
    let after = setup_on(&database_url, |_| {}).await;
    let health = after.get("/healthz").await;
    assert_eq!(health.status, StatusCode::OK, "{}", health.text);
    // Sessions and records survive: the refresh token issued before the update still works.
    let refreshed = after
        .post("/v1/auth/refresh", json!({ "refresh_token": user.refresh }))
        .await;
    assert_eq!(refreshed.status, StatusCode::OK, "{}", refreshed.text);
    let session = Session::from_tokens(&refreshed.body);
    // (The task's number is the server's, given at its first push.)
    let pulled = after.pull(&session.access, 0, None).await;
    assert_eq!(
        pulled["records"][0]["data"],
        json!({ "title": "before", "number": 1 })
    );
    // Writes work on the newer schema (new columns have defaults or are nullable).
    after
        .push_ok(&session.access, vec![task(&hlc(2_000, 0), "after")])
        .await;
    let pulled = after.pull(&session.access, 0, None).await;
    assert_eq!(
        pulled["records"][0]["data"],
        json!({ "title": "after", "number": 1 })
    );
    let newcomer = after.new_user().await;
    assert_ne!(newcomer.user_id(), session.user_id());
    let me = after.get_auth("/v1/auth/me", &newcomer.access).await;
    assert_eq!(me.status, StatusCode::OK);

    // The newer migration is still recorded, so rolling forward again applies nothing and starts too.
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .expect("applied migrations");
    assert_eq!(versions.last(), Some(&next));
    newer.run(&pool).await.expect("roll forward again");
    pool.close().await;
}
