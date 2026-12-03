//! Installed apps update themselves, so a new build must open any database an older build wrote.
//! These tests pin the released migrations and upgrade an old-schema database to the latest one.

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};
use workdesk_core::board::{self, TaskFilter};
use workdesk_core::{latest_schema_version, MIGRATION_SOURCES};
use workdesk_core::{settings, Store};

/// FNV-1a 64 — enough to notice an edited migration.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Hashes of migrations that shipped (or are about to ship) in a release. When you add a migration, add
/// its hash here; never change an existing entry — write a new migration instead.
const RELEASED: &[(&str, u64)] = &[
    ("0001_init.sql", 15626065559181951825),
    ("0002_app_settings.sql", 7043143306649602201),
    ("0003_sync.sql", 4896998269562635297),
    ("0004_notes.sql", 16911470740242985625),
];

#[test]
fn released_migrations_are_unchanged() {
    assert!(MIGRATION_SOURCES.len() >= RELEASED.len());
    for (i, (name, hash)) in RELEASED.iter().enumerate() {
        assert_eq!(
            fnv(MIGRATION_SOURCES[i]),
            *hash,
            "migration {name} was edited after release; revert it and add a new migration instead"
        );
    }
}

/// Builds a database exactly as a v1-schema build (Workdesk before `app_settings`) would have left it,
/// with data in it.
fn v1_database(path: &std::path::Path) {
    let mut conn = Connection::open(path).unwrap();
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
        .unwrap();
    Migrations::new(vec![M::up(MIGRATION_SOURCES[0])])
        .to_latest(&mut conn)
        .unwrap();
    conn.execute_batch(
        "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES ('ws', 'Personal', 1, 1);
         INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key)
           VALUES ('c1', 'ws', 1, 1, 'Pending', 'pencil', 'G'), ('c2', 'ws', 1, 1, 'Done', 'green', 'V');
         INSERT INTO board_task_types (id, workspace_id, created_at, updated_at, name, color, sort_key)
           VALUES ('ty', 'ws', 1, 1, 'Bug', 'pink', 'V');
         INSERT INTO people (id, workspace_id, created_at, updated_at, name) VALUES ('p1', 'ws', 1, 1, 'An');
         INSERT INTO board_tasks (id, workspace_id, created_at, updated_at, column_id, title, type_id, source,
                                  description, sort_key)
           VALUES ('t1', 'ws', 1, 1, 'c1', 'Old task', 'ty', 'Slack', '# Notes', 'V');
         INSERT INTO board_task_assignees (task_id, person_id, position) VALUES ('t1', 'p1', 0);",
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
}

#[test]
fn an_old_database_upgrades_to_the_latest_schema_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v1_database(&path);

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    // The existing workspace is kept: no second seed.
    assert_eq!(store.workspace_id(), "ws");
    let cols: Vec<_> = board::list_columns(&store)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(cols, ["Pending", "Done"]);
    let tasks = board::list_tasks(&store, &TaskFilter::default()).unwrap();
    assert_eq!(tasks.len(), 1);
    let t = &tasks[0];
    assert_eq!(
        (t.title.as_str(), t.type_name.as_deref(), t.source.as_str()),
        ("Old task", Some("Bug"), "Slack")
    );
    assert_eq!(t.assignees[0].name, "An");

    // The new table works, and the old data can be changed with the new code.
    settings::set(&mut store, "autoUpdate", "false").unwrap();
    board::move_task(&mut store, "t1", Some("Done"), board::Position::Top).unwrap();
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(
        settings::get(&store, "autoUpdate").unwrap().as_deref(),
        Some("false")
    );
    assert_eq!(
        board::get_task(&store, "old task").unwrap().column_name,
        "Done"
    );
}

/// Builds a database exactly as the last build before sync (schema v2: `0001` + `0002`) left it, with data.
fn v2_database(path: &std::path::Path) {
    v1_database(path);
    let mut conn = Connection::open(path).unwrap();
    Migrations::new(vec![
        M::up(MIGRATION_SOURCES[0]),
        M::up(MIGRATION_SOURCES[1]),
    ])
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        "INSERT INTO app_settings (key, value) VALUES ('autoUpdate', 'false');
         INSERT INTO people (id, workspace_id, created_at, updated_at, name) VALUES ('p2', 'ws', 2, 2, 'Bình');
         INSERT INTO board_tasks (id, workspace_id, created_at, updated_at, deleted, column_id, title, source,
                                  description, sort_key)
           VALUES ('t2', 'ws', 2, 2, 1, 'c2', 'Trashed task', '', '', 'G');
         INSERT INTO board_task_assignees (task_id, person_id, position) VALUES ('t1', 'p2', 1);",
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2);
}

#[test]
fn a_database_from_before_sync_upgrades_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v2_database(&path);

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    assert_eq!(store.workspace_id(), "ws");
    assert_eq!(
        settings::get(&store, "autoUpdate").unwrap().as_deref(),
        Some("false")
    );
    let tasks = board::list_tasks(&store, &TaskFilter::default()).unwrap();
    assert_eq!(tasks.len(), 1);
    let names: Vec<_> = tasks[0].assignees.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["An", "Bình"], "assignees keep their order");
    let trash = board::list_trash(&store).unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].title, "Trashed task");

    // Old rows are marked "never stamped, not pushed yet" and keep their timestamps.
    let conn = Connection::open(&path).unwrap();
    let (hlc, dirty, version, device, updated): (String, i64, i64, String, i64) = conn
        .query_row(
            "SELECT hlc, dirty, version, device_id, updated_at FROM board_tasks WHERE id = 't2'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .unwrap();
    assert_eq!(
        (hlc.as_str(), dirty, version, device.as_str(), updated),
        ("", 1, 1, "", 2)
    );
    let device_id: String = conn
        .query_row(
            "SELECT value FROM sync_state WHERE key = 'device_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        device_id.len(),
        36,
        "the migration gives the database a device id"
    );

    // Changing old data stamps it.
    board::update_task(
        &mut store,
        "t1",
        board::TaskPatch {
            title: Some("Old task, edited".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (hlc, dirty, device): (String, i64, String) = conn
        .query_row(
            "SELECT hlc, dirty, device_id FROM board_tasks WHERE id = 't1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!(workdesk_core::sync::Hlc::is_valid(&hlc), "{hlc}");
    assert_eq!((dirty, device), (1, device_id));
}

#[test]
fn a_fresh_database_and_an_upgraded_one_have_the_same_schema() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.db");
    v1_database(&old);
    drop(Store::open(&old).unwrap());
    let old2 = dir.path().join("old2.db");
    v2_database(&old2);
    drop(Store::open(&old2).unwrap());
    let old3 = dir.path().join("old3.db");
    v3_database(&old3);
    drop(Store::open(&old3).unwrap());
    let fresh = dir.path().join("fresh.db");
    drop(Store::open(&fresh).unwrap());
    let schema = |p: &std::path::Path| -> Vec<String> {
        let conn = Connection::open(p).unwrap();
        let mut stmt = conn
            .prepare("SELECT sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(schema(&old), schema(&fresh));
    assert_eq!(schema(&old2), schema(&fresh));
    assert_eq!(schema(&old3), schema(&fresh));
}

/// Builds a database exactly as the last build before notes (schema v3: `0001`–`0003`) left it: synced once with
/// protocol 1.
fn v3_database(path: &std::path::Path) {
    v2_database(path);
    let mut conn = Connection::open(path).unwrap();
    // The stamping triggers call these; written as the sync engine writes pulled data (not stamped).
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    Migrations::new(
        MIGRATION_SOURCES[..3]
            .iter()
            .map(|sql| M::up(sql))
            .collect(),
    )
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        "INSERT INTO sync_state (key, value) VALUES ('last_pulled_seq', '42'), ('first_pull_done', '1');
         UPDATE board_tasks SET hlc = '001731340800000-00000', dirty = 0;",
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 3);
}

#[test]
fn a_database_from_before_notes_upgrades_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v3_database(&path);

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    assert_eq!(store.workspace_id(), "ws");
    assert_eq!(
        board::list_tasks(&store, &TaskFilter::default())
            .unwrap()
            .len(),
        1
    );
    // The sync bookkeeping is kept, and the cursor is known to come from protocol 1.
    assert_eq!(
        workdesk_core::sync::state::last_pulled_seq(&store).unwrap(),
        42
    );
    assert_eq!(
        workdesk_core::sync::state::pull_protocol(&store).unwrap(),
        1
    );
    let conn = Connection::open(&path).unwrap();
    let clean: i64 = conn
        .query_row(
            "SELECT count(*) FROM board_tasks WHERE dirty = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(clean, 2, "upgrading doesn't make old rows dirty");

    // Notes work and are stamped.
    let n = workdesk_core::notes::create_note(
        &mut store,
        workdesk_core::notes::NewNote {
            title: Some("First note".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (hlc, dirty): (String, i64) = conn
        .query_row("SELECT hlc, dirty FROM notes WHERE id = ?1", [&n.id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(workdesk_core::sync::Hlc::is_valid(&hlc), "{hlc}");
    assert_eq!(dirty, 1);
}

#[test]
fn a_database_from_a_newer_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.db");
    drop(Store::open(&path).unwrap());
    let conn = Connection::open(&path).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    drop(conn);
    assert!(Store::open(&path).is_err());
}
