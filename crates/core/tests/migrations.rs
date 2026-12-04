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

/// The `field_hlcs` migrations 0006 and 0010 give a task that had no field stamps.
const UNSET_PRIORITY: &str = concat!(
    r#"{"priority":"000000000000000-00000/server","number":"000000000000000-00000/server","#,
    r#""source_detail":"000000000000000-00000/server","created_by":"000000000000000-00000/server","#,
    r#""created_by_person":"000000000000000-00000/server"}"#
);

/// Hashes of migrations that shipped (or are about to ship) in a release. When you add a migration, add
/// its hash here; never change an existing entry — write a new migration instead.
const RELEASED: &[(&str, u64)] = &[
    ("0001_init.sql", 15626065559181951825),
    ("0002_app_settings.sql", 7043143306649602201),
    ("0003_sync.sql", 4896998269562635297),
    ("0004_notes.sql", 16911470740242985625),
    ("0005_projects.sql", 2376362002659895855),
    ("0006_project_code_icon_priority.sql", 15033260291826629060),
    ("0007_task_update_moves.sql", 13436963994910412685),
    ("0008_drawings.sql", 13788111760339206399),
    ("0009_notifications.sql", 16105420923294180219),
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
    let cols: Vec<_> = board::list_columns(&store, None)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(cols, ["Pending", "Done"]);
    let tasks = board::list_tasks(&store, None, &TaskFilter::default()).unwrap();
    assert_eq!(tasks.len(), 1);
    let t = &tasks[0];
    assert_eq!(
        (t.title.as_str(), t.type_name.as_deref(), t.source.as_str()),
        ("Old task", Some("Bug"), "Slack")
    );
    assert_eq!(t.assignees[0].name, "An");

    // The new table works, and the old data can be changed with the new code.
    settings::set(&mut store, "autoUpdate", "false").unwrap();
    board::move_task(&mut store, None, "t1", Some("Done"), board::Position::Top).unwrap();
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(
        settings::get(&store, "autoUpdate").unwrap().as_deref(),
        Some("false")
    );
    assert_eq!(
        board::get_task(&store, None, "old task")
            .unwrap()
            .column_name,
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
    let tasks = board::list_tasks(&store, None, &TaskFilter::default()).unwrap();
    assert_eq!(tasks.len(), 1);
    let names: Vec<_> = tasks[0].assignees.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["An", "Bình"], "assignees keep their order");
    let trash = board::list_trash(&store, None).unwrap();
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
        None,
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
    let old4 = dir.path().join("old4.db");
    v4_database(&old4);
    drop(Store::open(&old4).unwrap());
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
    assert_eq!(schema(&old4), schema(&fresh));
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
        board::list_tasks(&store, None, &TaskFilter::default())
            .unwrap()
            .len(),
        1
    );
    // The sync bookkeeping is kept, and the cursor is known to come from protocol 1. Migration 0006 starts every
    // pull cursor again (its new keys' values arrive with a full pull).
    assert_eq!(
        workdesk_core::sync::state::last_pulled_seq(&store).unwrap(),
        0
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

/// Builds a database exactly as the last build before projects (schema v4: `0001`–`0004`) left it: synced with
/// protocol 2, a note and a task edited after the last sync.
fn v4_database(path: &std::path::Path) {
    v3_database(path);
    let mut conn = Connection::open(path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    Migrations::new(
        MIGRATION_SOURCES[..4]
            .iter()
            .map(|sql| M::up(sql))
            .collect(),
    )
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        "INSERT OR REPLACE INTO sync_state (key, value) VALUES ('pull_protocol', '2');
         INSERT INTO notes (id, workspace_id, title, body, pinned, created_at, updated_at, hlc, dirty, device_id)
         VALUES ('n1', 'ws', 'Old note', 'body', 1, 1, 1, '001731340800000-00001', 0, 'dev');
         UPDATE board_tasks SET hlc = '001731340800000-00002', dirty = 1, device_id = 'dev'
         WHERE id = (SELECT min(id) FROM board_tasks);",
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 4);
}

#[test]
fn a_database_from_before_projects_upgrades_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v4_database(&path);

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    let tasks = board::list_tasks(&store, None, &TaskFilter::default()).unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(
        (tasks[0].start_date.as_deref(), tasks[0].due_date.as_deref()),
        (None, None)
    );
    assert!(tasks[0].values.is_empty());
    assert_eq!(
        workdesk_core::notes::get_note(&store, "n1").unwrap().title,
        "Old note"
    );
    assert_eq!(
        workdesk_core::sync::state::pull_protocol(&store).unwrap(),
        2,
        "the cursor is known to come from protocol 2 (pulled again once)"
    );
    let conn = Connection::open(&path).unwrap();
    // Upgrading changes no stamp, no dirty flag, and every field is at its row's stamp, but for the key migration
    // 0006 added (at the lowest stamp: never set here).
    let rows: Vec<(String, String, i64, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT 'task', hlc, dirty, field_hlcs FROM board_tasks
                 UNION ALL SELECT 'note', hlc, dirty, field_hlcs FROM notes ORDER BY 1, 2",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        rows,
        [
            (
                "note".into(),
                "001731340800000-00001".into(),
                0,
                String::new()
            ),
            (
                "task".into(),
                "001731340800000-00000".into(),
                0,
                UNSET_PRIORITY.into()
            ),
            (
                "task".into(),
                "001731340800000-00002".into(),
                1,
                UNSET_PRIORITY.into()
            ),
        ]
    );
    for table in [
        "projects",
        "board_task_updates",
        "board_fields",
        "board_field_values",
    ] {
        let n: i64 = conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }

    // An edit after the upgrade stamps only what it changed.
    let t = &tasks[0];
    board::update_task(
        &mut store,
        None,
        &t.id,
        board::TaskPatch {
            due_date: Some("2026-03-14".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let (hlc, device, fields): (String, String, String) = conn
        .query_row(
            "SELECT hlc, device_id, field_hlcs FROM board_tasks WHERE id = ?1",
            [&t.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&fields).unwrap();
    assert!(map.values().all(|s| s != &format!("{hlc}/{device}")));
    assert!(!map.contains_key("due_date") && !map.contains_key("updated_at"));
    assert_eq!(map["title"], "001731340800000-00002/dev");
    assert_eq!(map["priority"], "000000000000000-00000/server");
}

/// Builds a database as a v5-schema build (Workdesk 1.0) leaves it: an account database with a stamped project, a
/// task whose fields have stamps of their own, and pull cursors.
fn v5_database(path: &std::path::Path) {
    v4_database(path);
    let mut conn = Connection::open(path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    workdesk_core::sync::stamp::register_fields_function(&conn).unwrap();
    Migrations::new(
        MIGRATION_SOURCES[..5]
            .iter()
            .map(|sql| M::up(sql))
            .collect(),
    )
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        r#"INSERT OR REPLACE INTO sync_state (key, value) VALUES ('account_workspace_id', 'ws');
         INSERT INTO workspaces (id, name, created_at, updated_at, hlc, dirty, version, device_id)
         VALUES ('p1', 'Website', 2, 2, '001731340800000-00005', 0, 3, 'dev');
         INSERT INTO projects (workspace_id, role, owner_id, registered, last_pulled_seq)
         VALUES ('p1', 'owner', 'u1', 1, 17);
         UPDATE board_tasks SET field_hlcs = '{"title":"001731340800000-00001/dev"}'
         WHERE hlc = '001731340800000-00002';"#,
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 5);
}

/// Migration 0006 adds a project's code and icon and a task's priority. Their stamps on the rows it finds are the
/// lowest one (this device never set them), it stamps nothing else and starts every pull cursor again.
#[test]
fn a_database_from_before_codes_and_priorities_upgrades_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v5_database(&path);
    let rows = |conn: &Connection| -> Vec<(String, String, i64, i64)> {
        let mut stmt = conn
            .prepare(
                "SELECT id, hlc, dirty, version FROM workspaces
                 UNION ALL SELECT id, hlc, dirty, version FROM board_tasks ORDER BY 1",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let before = rows(&Connection::open(&path).unwrap());

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    let conn = Connection::open(&path).unwrap();
    assert_eq!(
        rows(&conn),
        before,
        "no stamp, version or dirty flag changed"
    );
    let fields = |table: &str, id: &str| -> serde_json::Value {
        let text: String = conn
            .query_row(
                &format!("SELECT field_hlcs FROM {table} WHERE id = ?1"),
                [id],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&text).unwrap()
    };
    const UNSET: &str = "000000000000000-00000/server";
    assert_eq!(
        fields("workspaces", "p1"),
        serde_json::json!({"code": UNSET, "icon": UNSET})
    );
    let task: String = conn
        .query_row(
            "SELECT id FROM board_tasks WHERE hlc = '001731340800000-00002'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        fields("board_tasks", &task),
        serde_json::json!({
            "title": "001731340800000-00001/dev",
            "priority": UNSET,
            "number": UNSET,
            "source_detail": UNSET,
            "created_by": UNSET,
            "created_by_person": UNSET
        }),
        "the stamps it had are kept"
    );
    assert_eq!(
        workdesk_core::sync::state::last_pulled_seq(&store).unwrap(),
        0
    );
    let cursor: i64 = conn
        .query_row("SELECT last_pulled_seq FROM projects", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cursor, 0);
    let p = workdesk_core::projects::resolve_project(&store, "Website").unwrap();
    assert_eq!((p.code.as_str(), p.icon.as_str()), ("", ""));
    let t = board::get_task(&store, None, &task).unwrap();
    assert_eq!(t.priority, None);

    // Setting a priority stamps it like any other field; an edit of another field leaves it at the lowest stamp.
    board::update_task(
        &mut store,
        None,
        &task,
        board::TaskPatch {
            title: Some("Renamed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(fields("board_tasks", &task)["priority"], UNSET);
    board::update_task(
        &mut store,
        None,
        &task,
        board::TaskPatch {
            priority: Some("High".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(fields("board_tasks", &task).get("priority").is_none());
    assert_eq!(
        board::get_task(&store, None, &task)
            .unwrap()
            .priority
            .as_deref(),
        Some("high")
    );
}

/// Builds a database as a v6-schema build (Workdesk 1.1) leaves it: the v5 one, migrated, with a stamped update on
/// its task and pull cursors.
fn v6_database(path: &std::path::Path) {
    v5_database(path);
    let mut conn = Connection::open(path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    workdesk_core::sync::stamp::register_fields_function(&conn).unwrap();
    Migrations::new(
        MIGRATION_SOURCES[..6]
            .iter()
            .map(|sql| M::up(sql))
            .collect(),
    )
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        r#"INSERT INTO board_task_updates (id, workspace_id, task_id, at, text, author, created_at, updated_at, hlc,
                                         dirty, version, device_id, field_hlcs)
         SELECT 'u1', workspace_id, id, 5, 'Kick-off', 'Ada', 5, 5, '001731340800000-00003', 0, 2, 'dev',
                '{"text":"001731340800000-00002/dev"}'
         FROM board_tasks WHERE hlc = '001731340800000-00002';
         UPDATE sync_state SET value = '23' WHERE key = 'last_pulled_seq';
         UPDATE projects SET last_pulled_seq = 23;"#,
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 6);
}

/// Migration 0007 adds a task update's kind and columns (a recorded column change, D94). Their stamps on the rows it
/// finds are the lowest one, it stamps nothing else and starts every pull cursor again; a move is then recorded.
#[test]
fn a_database_from_before_column_history_upgrades_and_keeps_its_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v6_database(&path);
    let row = |conn: &Connection| -> (String, i64, i64, String) {
        conn.query_row(
            "SELECT hlc, dirty, version, text FROM board_task_updates WHERE id = 'u1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    };
    let before = row(&Connection::open(&path).unwrap());

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    let conn = Connection::open(&path).unwrap();
    assert_eq!(
        row(&conn),
        before,
        "no stamp, version or dirty flag changed"
    );
    let fields: String = conn
        .query_row(
            "SELECT field_hlcs FROM board_task_updates WHERE id = 'u1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    const UNSET: &str = "000000000000000-00000/server";
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&fields).unwrap(),
        serde_json::json!({
            "text": "001731340800000-00002/dev",
            "kind": UNSET,
            "from_column": UNSET,
            "to_column": UNSET,
            "author_person": UNSET
        }),
        "the stamps it had are kept"
    );
    assert_eq!(
        workdesk_core::sync::state::last_pulled_seq(&store).unwrap(),
        0
    );
    let cursor: i64 = conn
        .query_row("SELECT last_pulled_seq FROM projects", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cursor, 0);

    let task: String = conn
        .query_row(
            "SELECT task_id FROM board_task_updates WHERE id = 'u1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let updates = board::list_task_updates(&store, None, &task).unwrap();
    assert_eq!(
        (updates[0].kind.as_str(), updates[0].text.as_str()),
        ("", "Kick-off")
    );

    // Moving the task to another column records it on its timeline.
    let t = board::get_task(&store, None, &task).unwrap();
    let other = board::list_columns(&store, None)
        .unwrap()
        .into_iter()
        .find(|c| c.id != t.column_id)
        .unwrap();
    board::move_task(
        &mut store,
        None,
        &task,
        Some(&other.id),
        board::Position::Top,
    )
    .unwrap();
    let updates = board::list_task_updates(&store, None, &task).unwrap();
    assert_eq!(updates.len(), 2);
    assert_eq!(
        (
            updates[0].kind.as_str(),
            updates[0].from_column.as_str(),
            updates[0].to_column.as_str()
        ),
        ("move", t.column_name.as_str(), other.name.as_str())
    );
}

/// A database as Workdesk 1.4 (schema v9: drawings and notifications) leaves it, with v6's data and pull cursors.
fn v9_database(path: &std::path::Path) {
    v6_database(path);
    let mut conn = Connection::open(path).unwrap();
    let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
    conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
        .unwrap();
    conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
        .unwrap();
    workdesk_core::sync::stamp::register_fields_function(&conn).unwrap();
    Migrations::new(
        MIGRATION_SOURCES[..9]
            .iter()
            .map(|sql| M::up(sql))
            .collect(),
    )
    .to_latest(&mut conn)
    .unwrap();
    conn.execute_batch(
        "UPDATE sync_state SET value = '31' WHERE key = 'last_pulled_seq';
         UPDATE projects SET last_pulled_seq = 31;",
    )
    .unwrap();
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 9);
}

/// Migration 0010 numbers the tasks of each board in the order they were created (D119) and adds the new keys (source
/// detail, creator, update author's person, people's avatars) at the lowest stamp, without stamping anything else;
/// every pull cursor starts again. A new task then gets the next number and its code.
#[test]
fn a_database_from_before_task_codes_upgrades_and_numbers_its_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v9_database(&path);
    let rows = |conn: &Connection| -> Vec<(String, String, i64, i64)> {
        conn.prepare("SELECT id, hlc, dirty, version FROM board_tasks ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let before = rows(&Connection::open(&path).unwrap());
    assert!(!before.is_empty(), "the fixture has tasks");

    let mut store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), latest_schema_version());
    let conn = Connection::open(&path).unwrap();
    assert_eq!(
        rows(&conn),
        before,
        "no stamp, version or dirty flag changed"
    );

    // Numbers follow the creation order on each board, from 1.
    let numbered: Vec<(String, i64, String, Option<i64>)> = conn
        .prepare("SELECT workspace_id, created_at, id, number FROM board_tasks ORDER BY workspace_id, created_at, id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut expected = 0;
    let mut board = String::new();
    for (ws, _, _, number) in &numbered {
        if *ws != board {
            board.clone_from(ws);
            expected = 0;
        }
        expected += 1;
        assert_eq!(*number, Some(expected));
    }

    const UNSET: &str = "000000000000000-00000/server";
    let fields: Vec<String> = conn
        .prepare("SELECT field_hlcs FROM board_tasks")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for f in fields {
        let f: serde_json::Value = serde_json::from_str(&f).unwrap();
        for key in ["number", "source_detail", "created_by", "created_by_person"] {
            assert_eq!(f[key], UNSET, "{key}");
        }
    }
    let people: Vec<String> = conn
        .prepare("SELECT field_hlcs FROM people")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for f in people {
        let f: serde_json::Value = serde_json::from_str(&f).unwrap();
        assert_eq!(f["avatar"], UNSET);
    }
    let update: String = conn
        .query_row(
            "SELECT field_hlcs FROM board_task_updates WHERE id = 'u1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let update: serde_json::Value = serde_json::from_str(&update).unwrap();
    assert_eq!(update["author_person"], UNSET);
    assert_eq!(
        update["text"], "001731340800000-00002/dev",
        "the stamps it had are kept"
    );
    assert_eq!(
        workdesk_core::sync::state::last_pulled_seq(&store).unwrap(),
        0
    );
    let cursor: i64 = conn
        .query_row("SELECT last_pulled_seq FROM projects", [], |r| r.get(0))
        .unwrap();
    assert_eq!(cursor, 0);

    // The next task of the personal board gets the next number.
    let personal = store.workspace_id().to_string();
    let highest = numbered
        .iter()
        .filter(|(ws, ..)| *ws == personal)
        .filter_map(|(.., n)| *n)
        .max()
        .unwrap_or(0);
    let t = board::create_task(
        &mut store,
        None,
        board::NewTask {
            title: "After the upgrade".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.number, Some(highest + 1));
    assert_eq!(t.code, format!("#{:05}", highest + 1));
}

/// Upgrading marks the columns named "Done" (trimmed, case-insensitive) done, and stamps nothing: every device derives
/// the same value, at the row's own stamp.
#[test]
fn upgrading_marks_the_done_columns_without_stamping() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workdesk.db");
    v4_database(&path);
    let stamps = |conn: &Connection| -> Vec<(String, String, i64, i64, String)> {
        let mut stmt = conn
            .prepare(
                "SELECT name, hlc, dirty, version, device_id FROM board_columns ORDER BY sort_key",
            )
            .unwrap();
        stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
    };
    let before = {
        let conn = Connection::open(&path).unwrap();
        let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8;
        conn.create_scalar_function("wd_sync_suppressed", 0, flags, |_| Ok(1))
            .unwrap();
        conn.create_scalar_function("wd_sync_hlc", 1, flags, |_| Ok(String::new()))
            .unwrap();
        conn.execute_batch(
            "UPDATE board_columns SET name = '  dOnE ', hlc = '001731340800000-00003', device_id = 'dev'
             WHERE name = 'Done';
             INSERT INTO board_columns (id, workspace_id, created_at, updated_at, name, color, sort_key)
             VALUES ('c3', 'ws', 1, 1, 'Done soon', 'green', 'Z');",
        )
        .unwrap();
        stamps(&conn)
    };

    let store = Store::open(&path).unwrap();
    let flags: Vec<(String, bool)> = board::list_columns(&store, None)
        .unwrap()
        .into_iter()
        .map(|c| (c.name, c.done))
        .collect();
    assert_eq!(
        flags,
        [
            ("Pending".to_string(), false),
            ("  dOnE ".to_string(), true),
            ("Done soon".to_string(), false)
        ]
    );
    let conn = Connection::open(&path).unwrap();
    assert_eq!(
        stamps(&conn),
        before,
        "no stamp, version or dirty flag changed"
    );
    let fields: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT field_hlcs FROM board_columns")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert!(fields.iter().all(String::is_empty), "{fields:?}");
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
