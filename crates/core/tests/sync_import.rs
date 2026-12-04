//! Copying the local profile into an account (`docs/sync-protocol.md` → Copying local data into an account).

mod support;

use support::{assert_same_data, device, local_db, FakeServer};
use workdesk_core::board::{self, NewTask, TaskPatch};
use workdesk_core::notes::{self, NewNote};
use workdesk_core::sync::{
    self, copy_local_into_account, local_summary, pending_import, seed_id, set_pending_import,
};
use workdesk_core::Store;

fn names<T>(items: Vec<T>, name: impl Fn(&T) -> String) -> Vec<String> {
    items.iter().map(name).collect()
}

#[test]
fn the_local_summary_says_whether_there_is_anything_to_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut local = Store::open(&local_db(dir.path())).unwrap();
    let s = local_summary(&local).unwrap();
    assert_eq!(
        (s.tasks, s.columns, s.types, s.people, s.notes),
        (0, 5, 4, 0, 0)
    );
    assert!(
        !s.has_data(),
        "a fresh local profile has nothing worth copying"
    );
    assert_eq!(
        serde_json::to_value(s).unwrap(),
        serde_json::json!({"tasks": 0, "columns": 5, "types": 4, "people": 0, "notes": 0, "drawings": 0})
    );

    // Colours alone don't count; names do.
    board::set_column_color(&mut local, None, "Done", "pink").unwrap();
    assert!(!local_summary(&local).unwrap().has_data());
    board::rename_column(&mut local, None, "Done", "Finished").unwrap();
    assert!(local_summary(&local).unwrap().has_data());
    board::rename_column(&mut local, None, "Finished", "done").unwrap();
    assert!(
        !local_summary(&local).unwrap().has_data(),
        "case-insensitive"
    );
    board::delete_type(&mut local, None, "Question").unwrap();
    assert!(local_summary(&local).unwrap().has_data());
    board::create_type(&mut local, None, "Question", None).unwrap();
    assert!(!local_summary(&local).unwrap().has_data());

    // A task in the trash counts.
    let t = board::create_task(
        &mut local,
        None,
        NewTask {
            title: "Old".into(),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(&mut local, None, &t.id).unwrap();
    let s = local_summary(&local).unwrap();
    assert_eq!(s.tasks, 1);
    assert!(s.has_data());
}

#[test]
fn a_local_profile_with_only_notes_has_data() {
    let dir = tempfile::tempdir().unwrap();
    let mut local = Store::open(&local_db(dir.path())).unwrap();
    let n = notes::create_note(&mut local, note("Ideas", "")).unwrap();
    let s = local_summary(&local).unwrap();
    assert_eq!((s.tasks, s.people, s.notes), (0, 0, 1));
    assert!(s.has_data());
    assert_eq!(serde_json::to_value(s).unwrap()["notes"], 1);
    // Only live notes count.
    notes::delete_note(&mut local, &n.id).unwrap();
    let s = local_summary(&local).unwrap();
    assert_eq!(s.notes, 0);
    assert!(!s.has_data());
}

fn note(title: &str, body: &str) -> NewNote {
    NewNote {
        title: Some(title.into()),
        body: Some(body.into()),
        pinned: None,
    }
}

#[tokio::test]
async fn local_notes_are_copied_and_a_purged_one_never_comes_back() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let mut local = Store::open(&local_db(a.dir.path())).unwrap();
    let plain = notes::create_note(&mut local, note("Shopping", "- eggs\n- milk")).unwrap();
    let pinned = notes::create_note(
        &mut local,
        NewNote {
            pinned: Some(true),
            ..note("Inbox", "")
        },
    )
    .unwrap();
    let trashed = notes::create_note(&mut local, note("Old idea", "")).unwrap();
    let trashed = notes::delete_note(&mut local, &trashed.id).unwrap();
    assert!(local_summary(&local).unwrap().has_data());

    set_pending_import(&mut a.app, true).unwrap();
    let rep = a.sync().await;
    let imported = rep.imported.expect("the import ran after the first pull");
    assert_eq!(
        (
            imported.notes_copied,
            imported.notes_skipped,
            imported.notes_purged
        ),
        (3, 0, 0)
    );
    assert_eq!(imported.tasks_copied, 0);
    assert_eq!(sync::pending_changes(&a.app).unwrap(), 0, "pushed");
    // Same ids, same fields, dates kept, trash kept.
    for n in [&plain, &pinned, &trashed] {
        assert_eq!(&notes::get_note(&a.app, &n.id).unwrap(), n);
    }
    assert_eq!(notes::list_note_trash(&a.app).unwrap().len(), 1);

    // Copying again duplicates nothing.
    let again = copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!((again.notes_copied, again.notes_skipped), (0, 3));

    // The account deletes a note for good; not pushed yet, a copy leaves it out too.
    notes::purge_note(&mut a.app, &trashed.id).unwrap();
    let again = copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!(
        (again.notes_copied, again.notes_skipped, again.notes_purged),
        (0, 2, 1)
    );
    a.sync().await;
    assert!(server.record("notes", &trashed.id).unwrap().is_purge());

    // C copies the same local data at its first sign-in: the purge pulled in that cycle keeps the note out.
    let mut c = device(&server);
    copy_database(&local_db(a.dir.path()), &local_db(c.dir.path()));
    set_pending_import(&mut c.app, true).unwrap();
    let rep = c.sync().await;
    let imported = rep.imported.expect("the import ran");
    assert_eq!(
        (
            imported.notes_copied,
            imported.notes_skipped,
            imported.notes_purged
        ),
        (0, 2, 1),
        "{imported:?}"
    );
    assert_eq!(rep.pushed, 0, "{rep:?}");
    a.sync().await;
    for d in [&a, &c] {
        assert!(notes::get_note(&d.app, &trashed.id).is_err());
        assert_eq!(notes::get_note(&d.app, &plain.id).unwrap(), plain);
    }
    assert_same_data(&a, &c);
}

/// A local profile with a bit of everything.
fn fill_local(local: &mut Store) -> (String, String, String) {
    board::create_column(local, None, "Review", Some("orange"), None).unwrap();
    // A column of finished tasks: its flag is copied with it.
    board::set_column_done(local, None, "Review", true).unwrap();
    board::create_type(local, None, "Chore", Some("pink")).unwrap();
    let bug = board::create_task(
        local,
        None,
        NewTask {
            title: "Fix the login".into(),
            task_type: Some("Bug".into()),
            assignees: vec!["an".into(), "Chi".into()],
            description: "Steps…".into(),
            source: "Email".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let review = board::create_task(
        local,
        None,
        NewTask {
            title: "Review the spec".into(),
            column: Some("Review".into()),
            task_type: Some("Chore".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let trashed = board::create_task(
        local,
        None,
        NewTask {
            title: "Never mind".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    board::delete_task(local, None, &trashed.id).unwrap();
    (bug.id, review.id, trashed.id)
}

#[tokio::test]
async fn local_data_is_copied_into_a_new_account() {
    let server = FakeServer::new();
    let mut dev = device(&server);
    let mut local = Store::open(&local_db(dev.dir.path())).unwrap();
    let (bug, review, trashed) = fill_local(&mut local);
    let before = local_summary(&local).unwrap();
    assert!(before.has_data());

    set_pending_import(&mut dev.app, true).unwrap();
    assert!(pending_import(&dev.app).unwrap());
    let rep = dev.sync().await;
    assert!(rep.seeded);
    let imported = rep.imported.expect("the import ran after the first pull");
    assert_eq!((imported.columns_copied, imported.columns_merged), (1, 5));
    assert_eq!((imported.types_copied, imported.types_merged), (1, 4));
    assert_eq!((imported.people_copied, imported.people_merged), (2, 0));
    assert_eq!(imported.tasks_copied, 3);
    assert!(!pending_import(&dev.app).unwrap());
    assert_eq!(
        sync::pending_changes(&dev.app).unwrap(),
        0,
        "pushed in the same cycle"
    );

    let app = &dev.app;
    let ws = &server.workspace_id;
    assert_eq!(
        names(board::list_columns(app, None).unwrap(), |c| c.name.clone()),
        [
            "Pending",
            "Inprocess",
            "Waiting confirm",
            "Done",
            "Blocking",
            "Review"
        ]
    );
    let t = board::get_task(app, None, &bug).unwrap();
    assert_eq!(t.column_id, seed_id(ws, "board_columns", "Pending"));
    assert_eq!(t.type_id, Some(seed_id(ws, "board_task_types", "Bug")));
    assert_eq!(
        names(t.assignees.clone(), |p| p.name.clone()),
        ["an", "Chi"]
    );
    assert_eq!(
        (t.source.as_str(), t.description.as_str()),
        ("Email", "Steps…")
    );
    let r = board::get_task(app, None, &review).unwrap();
    assert_eq!(r.column_name, "Review");
    assert!(board::resolve_column(app, None, "Review").unwrap().done);
    assert!(board::resolve_column(app, None, "Done").unwrap().done);
    assert!(!board::resolve_column(app, None, "Pending").unwrap().done);
    assert_eq!(r.type_name.as_deref(), Some("Chore"));
    let trash = board::list_trash(app, None).unwrap();
    assert_eq!(
        names(trash, |t| t.id.clone()),
        std::slice::from_ref(&trashed)
    );
    assert_eq!(
        board::get_task(app, None, &trashed).unwrap().column_name,
        "Done"
    );

    // The local profile is left as it was.
    assert_eq!(local_summary(&local).unwrap(), before);
    assert_ne!(
        board::resolve_column(&local, None, "Pending").unwrap().id,
        seed_id(ws, "board_columns", "Pending")
    );

    // Another device of the account gets all of it.
    let other = device(&server);
    other.sync().await;
    assert_eq!(board::get_task(&other.app, None, &bug).unwrap(), t);
    assert_same_data(&dev, &other);
}

#[tokio::test]
async fn local_data_merges_by_name_into_an_existing_account() {
    let server = FakeServer::new();
    let mut first = device(&server);
    first.sync().await;
    board::update_type(&mut first.app, None, "Bug", Some("bug"), None).unwrap();
    board::create_task(
        &mut first.app,
        None,
        NewTask {
            title: "From the other device".into(),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap();
    first.sync().await;

    let mut dev = device(&server);
    let mut local = Store::open(&local_db(dev.dir.path())).unwrap();
    let (bug, _, _) = fill_local(&mut local);
    set_pending_import(&mut dev.app, true).unwrap();
    let rep = dev.sync().await;
    assert!(!rep.seeded);
    let imported = rep.imported.unwrap();
    assert_eq!((imported.columns_copied, imported.columns_merged), (1, 5));
    assert_eq!((imported.types_copied, imported.types_merged), (1, 4));
    assert_eq!((imported.people_copied, imported.people_merged), (1, 1));

    let app = &dev.app;
    assert_eq!(board::list_columns(app, None).unwrap().len(), 6);
    let types = names(board::list_types(app, None).unwrap(), |t| t.name.clone());
    assert_eq!(types, ["bug", "Feature", "Task", "Question", "Chore"]);
    let people = names(board::list_people(app, None).unwrap(), |p| p.name.clone());
    assert_eq!(people, ["An", "Chi"]);
    let t = board::get_task(app, None, &bug).unwrap();
    assert_eq!(t.type_name.as_deref(), Some("bug"));
    assert_eq!(names(t.assignees, |p| p.name.clone()), ["An", "Chi"]);

    // Copying again duplicates nothing.
    let again = copy_local_into_account(&local, &mut dev.app).unwrap();
    assert_eq!(again.tasks_copied, 0);
    assert_eq!(again.tasks_skipped, 3);
    assert_eq!(
        (
            again.columns_copied,
            again.types_copied,
            again.people_copied
        ),
        (0, 0, 0)
    );
    assert_eq!(board::list_columns(&dev.app, None).unwrap().len(), 6);
    assert_eq!(board::list_types(&dev.app, None).unwrap().len(), 5);
    assert_eq!(board::list_people(&dev.app, None).unwrap().len(), 2);
    assert_eq!(dev.count("SELECT count(*) FROM board_tasks"), 4);

    // An edit made in the account since is not overwritten by another copy.
    board::update_task(
        &mut dev.app,
        None,
        &bug,
        TaskPatch {
            title: Some("Fixed in the account".into()),
            ..Default::default()
        },
    )
    .unwrap();
    copy_local_into_account(&local, &mut dev.app).unwrap();
    assert_eq!(
        board::get_task(&dev.app, None, &bug).unwrap().title,
        "Fixed in the account"
    );

    dev.sync().await;
    first.sync().await;
    assert_same_data(&first, &dev);
}

/// A copy of the local database at `from` (e.g. a backup restored on another computer).
fn copy_database(from: &std::path::Path, to: &std::path::Path) {
    rusqlite::Connection::open(from)
        .unwrap()
        .execute("VACUUM INTO ?1", [to.to_str().unwrap()])
        .unwrap();
}

#[tokio::test]
async fn a_second_copy_never_brings_back_a_task_the_account_purged() {
    let server = FakeServer::new();
    // A copies its local data into the new account.
    let mut a = device(&server);
    let mut local = Store::open(&local_db(a.dir.path())).unwrap();
    let (bug, review, trashed) = fill_local(&mut local);
    set_pending_import(&mut a.app, true).unwrap();
    assert_eq!(a.sync().await.imported.unwrap().tasks_copied, 3);

    // The trashed task is deleted for good in the account. Not pushed yet, a copy on A leaves it out too.
    board::purge_task(&mut a.app, None, &trashed).unwrap();
    let again = copy_local_into_account(&local, &mut a.app).unwrap();
    assert_eq!(
        (again.tasks_copied, again.tasks_skipped, again.tasks_purged),
        (0, 2, 1)
    );
    assert!(board::get_task(&a.app, None, &trashed).is_err());
    a.sync().await;
    assert!(server.record("board_tasks", &trashed).unwrap().is_purge());

    // C has the same local data and copies it into the account at its first sign-in: the purge pulled in the
    // same cycle (C never had that task) keeps it out.
    let mut c = device(&server);
    copy_database(&local_db(a.dir.path()), &local_db(c.dir.path()));
    set_pending_import(&mut c.app, true).unwrap();
    let rep = c.sync().await;
    let imported = rep.imported.expect("the import ran after the first pull");
    assert_eq!(
        (
            imported.tasks_copied,
            imported.tasks_skipped,
            imported.tasks_purged
        ),
        (0, 2, 1),
        "{imported:?}"
    );
    assert_eq!(rep.pushed, 0, "nothing to push: {rep:?}");
    a.sync().await;
    for d in [&a, &c] {
        assert!(board::get_task(&d.app, None, &trashed).is_err());
        assert!(board::get_task(&d.app, None, &bug).is_ok());
        assert!(board::get_task(&d.app, None, &review).is_ok());
    }
    assert!(server.record("board_tasks", &trashed).unwrap().is_purge());
    assert_same_data(&a, &c);
}

#[tokio::test]
async fn a_pending_import_without_a_local_database_is_dropped() {
    let server = FakeServer::new();
    let mut dev = device(&server);
    set_pending_import(&mut dev.app, true).unwrap();
    let rep = dev.sync().await;
    assert_eq!(rep.imported, Some(Default::default()));
    assert!(!pending_import(&dev.app).unwrap());
    assert!(
        !local_db(dev.dir.path()).exists(),
        "no local database is created"
    );
    assert_eq!(board::list_columns(&dev.app, None).unwrap().len(), 5);
}

#[test]
fn only_the_local_profile_is_copied_into_an_account_database() {
    let dir = tempfile::tempdir().unwrap();
    let local = Store::open(&local_db(dir.path())).unwrap();
    let mut not_an_account = Store::open(&dir.path().join("other.db")).unwrap();
    assert_eq!(
        copy_local_into_account(&local, &mut not_an_account)
            .unwrap_err()
            .code(),
        "invalid"
    );
}
