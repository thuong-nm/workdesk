use super::*;
use crate::{Error, Store};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn new(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..Default::default()
    }
}

fn titles(s: &Store, column: &str) -> Vec<String> {
    list_tasks(
        s,
        None,
        &TaskFilter {
            column: Some(column.into()),
            ..Default::default()
        },
    )
    .unwrap()
    .into_iter()
    .map(|t| t.title)
    .collect()
}

#[test]
fn first_run_seeds_five_columns_in_order() {
    let s = store();
    let cols = list_columns(&s, None).unwrap();
    let names: Vec<_> = cols.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Pending",
            "Inprocess",
            "Waiting confirm",
            "Done",
            "Blocking"
        ]
    );
    let colors: Vec<_> = cols.iter().map(|c| c.color.as_str()).collect();
    assert_eq!(colors, ["pencil", "blue", "yellow", "green", "red"]);
    assert!(cols.iter().all(|c| c.task_count == 0));
    let types: Vec<_> = list_types(&s, None)
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(types, ["Bug", "Feature", "Task", "Question"]);
}

#[test]
fn task_crud() {
    let mut s = store();
    let t = create_task(
        &mut s,
        None,
        NewTask {
            title: "  Fix   the login  ".into(),
            task_type: Some("bug".into()),
            source: " https://example.com/ticket/1 ".into(),
            description: "## Steps\n- open".into(),
            assignees: vec!["An".into(), "Bình".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.title, "Fix the login");
    assert_eq!(t.column_name, "Pending");
    assert_eq!(t.type_name.as_deref(), Some("Bug"));
    assert_eq!(t.source, "https://example.com/ticket/1");
    assert_eq!(t.description, "## Steps\n- open");
    assert_eq!(
        t.assignees
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["An", "Bình"]
    );
    assert!(uuid::Uuid::parse_str(&t.id).unwrap().get_version_num() == 7);

    // Read by id and by exact title (case-insensitive).
    assert_eq!(get_task(&s, None, &t.id).unwrap(), t);
    assert_eq!(get_task(&s, None, "fix THE login").unwrap().id, t.id);

    // Partial update: only the given fields change.
    let u = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            title: Some("Fix login on Safari".into()),
            task_type: Some("".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(u.title, "Fix login on Safari");
    assert_eq!(u.type_id, None);
    assert_eq!(u.source, t.source);
    assert_eq!(u.description, t.description);
    assert_eq!(u.assignees, t.assignees);
    assert!(u.updated_at >= t.updated_at);

    // Validation.
    assert!(matches!(
        create_task(&mut s, None, new("   ")),
        Err(Error::Invalid(_))
    ));
    let err = create_task(
        &mut s,
        None,
        NewTask {
            title: "x".into(),
            task_type: Some("Epic".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Type \"Epic\" not found. Valid types: Bug, Feature, Task, Question."
    );
    let err = create_task(
        &mut s,
        None,
        NewTask {
            title: "x".into(),
            column: Some("Doing".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(err
        .to_string()
        .contains("Valid columns: Pending, Inprocess, Waiting confirm, Done, Blocking."));
}

#[test]
fn new_tasks_go_to_the_top_unless_told_otherwise() {
    let mut s = store();
    create_task(&mut s, None, new("a")).unwrap();
    create_task(&mut s, None, new("b")).unwrap();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "c".into(),
            position: Position::Bottom,
            ..Default::default()
        },
    )
    .unwrap();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "d".into(),
            position: Position::Index(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(titles(&s, "Pending"), ["b", "d", "a", "c"]);
}

#[test]
fn moving_tasks_between_and_within_columns() {
    let mut s = store();
    let a = create_task(&mut s, None, new("a")).unwrap();
    let b = create_task(&mut s, None, new("b")).unwrap();
    let c = create_task(&mut s, None, new("c")).unwrap();
    assert_eq!(titles(&s, "pending"), ["c", "b", "a"]);

    // Within a column: only the moved row changes.
    let before: Vec<_> = list_tasks(&s, None, &TaskFilter::default()).unwrap();
    let moved = move_task(&mut s, None, &c.id, None, Position::After(a.id.clone())).unwrap();
    assert_eq!(titles(&s, "Pending"), ["b", "a", "c"]);
    let after: Vec<_> = list_tasks(&s, None, &TaskFilter::default()).unwrap();
    for t in &after {
        let old = before.iter().find(|o| o.id == t.id).unwrap();
        if t.id == moved.id {
            assert_ne!(t.sort_key, old.sort_key);
        } else {
            assert_eq!(t.sort_key, old.sort_key, "only the moved task changes");
        }
    }

    // To another column, by name, at a position.
    let m = move_task(&mut s, None, &b.id, Some("done"), Position::Top).unwrap();
    assert_eq!(m.column_name, "Done");
    move_task(
        &mut s,
        None,
        &a.id,
        Some("Done"),
        Position::Before(b.id.clone()),
    )
    .unwrap();
    assert_eq!(titles(&s, "Done"), ["a", "b"]);
    move_task(&mut s, None, &c.id, Some("Done"), Position::Index(99)).unwrap();
    assert_eq!(titles(&s, "Done"), ["a", "b", "c"]);
    assert!(titles(&s, "Pending").is_empty());
    let counts: Vec<_> = list_columns(&s, None)
        .unwrap()
        .into_iter()
        .map(|c| c.task_count)
        .collect();
    assert_eq!(counts, [0, 0, 0, 3, 0]);

    // A neighbour from another column is an error.
    let z = create_task(&mut s, None, new("z")).unwrap();
    assert!(move_task(&mut s, None, &z.id, None, Position::After(a.id.clone())).is_err());
}

#[test]
fn many_moves_to_the_same_spot_respread_keys() {
    let mut s = store();
    let first = create_task(&mut s, None, new("first")).unwrap();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "second".into(),
            position: Position::Bottom,
            ..Default::default()
        },
    )
    .unwrap();
    // Insert 200 tasks right after "first": keys between two neighbours keep growing until re-spread.
    for i in 0..200 {
        create_task(
            &mut s,
            None,
            NewTask {
                title: format!("t{i}"),
                position: Position::After(first.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let all = list_tasks(&s, None, &TaskFilter::default()).unwrap();
    assert!(all
        .iter()
        .all(|t| t.sort_key.len() <= crate::sortkey::MAX_LEN));
    let t = titles(&s, "Pending");
    assert_eq!(t.first().unwrap(), "first");
    assert_eq!(t[1], "t199");
    assert_eq!(t.last().unwrap(), "second");
}

#[test]
fn assignees_are_people_created_on_the_fly() {
    let mut s = store();
    let t = create_task(
        &mut s,
        None,
        NewTask {
            title: "a".into(),
            assignees: vec!["Thuỳ".into(), "an".into(), "AN".into(), " ".into()],
            ..Default::default()
        },
    )
    .unwrap();
    // "an" and "AN" are the same person; blanks are ignored.
    assert_eq!(t.assignees.len(), 2);
    let people = list_people(&s, None).unwrap();
    assert_eq!(people.len(), 2);

    // Reusing a name (any case) reuses the person.
    let t2 = create_task(
        &mut s,
        None,
        NewTask {
            title: "b".into(),
            assignees: vec!["THUỲ".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t2.assignees[0].id, t.assignees[0].id);
    assert_eq!(list_people(&s, None).unwrap().len(), 2);

    // Filter by assignee (name or id).
    let mine = list_tasks(
        &s,
        None,
        &TaskFilter {
            assignee: Some("thuỳ".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(mine.len(), 2);
    let err = list_tasks(
        &s,
        None,
        &TaskFilter {
            assignee: Some("Nobody".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Valid persons: an, Thuỳ."),
        "{err}"
    );

    // Replace the list; [] clears it.
    let u = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec!["Chi".into(), "an".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        u.assignees
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Chi", "an"]
    );
    let u = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            assignees: Some(vec![]),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(u.assignees.is_empty());
}

#[test]
fn filters_combine() {
    let mut s = store();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "Login bug".into(),
            task_type: Some("Bug".into()),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "Login page".into(),
            task_type: Some("Feature".into()),
            assignees: vec!["An".into()],
            ..Default::default()
        },
    )
    .unwrap();
    create_task(
        &mut s,
        None,
        NewTask {
            title: "Other bug".into(),
            task_type: Some("Bug".into()),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let f = |filter: TaskFilter| -> Vec<String> {
        list_tasks(&s, None, &filter)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    };
    assert_eq!(
        f(TaskFilter {
            task_type: Some("bug".into()),
            ..Default::default()
        }),
        ["Login bug", "Other bug"]
    );
    assert_eq!(
        f(TaskFilter {
            text: Some("login".into()),
            assignee: Some("an".into()),
            task_type: Some("Feature".into()),
            ..Default::default()
        }),
        ["Login page"]
    );
    assert_eq!(
        f(TaskFilter {
            limit: Some(1),
            ..Default::default()
        })
        .len(),
        1
    );
}

#[test]
fn soft_delete_restore_and_purge() {
    let mut s = store();
    let a = create_task(&mut s, None, new("a")).unwrap();
    let b = create_task(&mut s, None, new("b")).unwrap();
    let d = delete_task(&mut s, None, &a.id).unwrap();
    assert!(d.deleted);
    assert_eq!(titles(&s, "Pending"), ["b"]);
    assert_eq!(list_trash(&s, None).unwrap().len(), 1);
    // Still readable by id.
    assert!(get_task(&s, None, &a.id).unwrap().deleted);
    // Moving a trashed task is refused.
    assert!(move_task(&mut s, None, &a.id, Some("Done"), Position::Top).is_err());

    let r = restore_task(&mut s, None, &a.id).unwrap();
    assert!(!r.deleted);
    assert_eq!(titles(&s, "Pending"), ["a", "b"]);
    assert!(list_trash(&s, None).unwrap().is_empty());

    // Purge only works from the trash.
    assert!(purge_task(&mut s, None, &b.id).is_err());
    delete_task(&mut s, None, &b.id).unwrap();
    purge_task(&mut s, None, &b.id).unwrap();
    assert!(matches!(
        get_task(&s, None, &b.id),
        Err(Error::NotFound { .. })
    ));

    delete_task(&mut s, None, &a.id).unwrap();
    assert_eq!(empty_trash(&mut s, None).unwrap(), 1);
    assert!(list_tasks(&s, None, &TaskFilter::default())
        .unwrap()
        .is_empty());
}

#[test]
fn restoring_into_a_deleted_column_falls_back_to_pending() {
    let mut s = store();
    let t = create_task(
        &mut s,
        None,
        NewTask {
            title: "a".into(),
            column: Some("Blocking".into()),
            ..Default::default()
        },
    )
    .unwrap();
    delete_task(&mut s, None, &t.id).unwrap();
    delete_column(&mut s, None, "Blocking", None).unwrap();
    let r = restore_task(&mut s, None, &t.id).unwrap();
    assert_eq!(r.column_name, "Pending");
}

#[test]
fn column_management() {
    let mut s = store();
    let c = create_column(&mut s, None, " Review ", Some("orange"), None).unwrap();
    assert_eq!(c.name, "Review");
    assert_eq!(
        list_columns(&s, None).unwrap().last().unwrap().name,
        "Review"
    );
    assert!(create_column(&mut s, None, "review", None, None).is_err());
    assert!(create_column(&mut s, None, "x", Some("purple"), None).is_err());

    let r = rename_column(&mut s, None, "review", "Code review").unwrap();
    assert_eq!(r.id, c.id);
    assert!(rename_column(&mut s, None, &c.id, "done").is_err());
    // Renaming to itself (other case) is fine.
    rename_column(&mut s, None, &c.id, "CODE review").unwrap();

    move_column(&mut s, None, &c.id, Position::Index(1)).unwrap();
    let names: Vec<_> = list_columns(&s, None)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(
        names,
        [
            "Pending",
            "CODE review",
            "Inprocess",
            "Waiting confirm",
            "Done",
            "Blocking"
        ]
    );
    set_column_color(&mut s, None, &c.id, "Blue").unwrap();
    assert_eq!(resolve_column(&s, None, &c.id).unwrap().color, "blue");

    // Deleting a column with tasks needs a target.
    create_task(
        &mut s,
        None,
        NewTask {
            title: "in review".into(),
            column: Some(c.id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let err = delete_column(&mut s, None, &c.id, None).unwrap_err();
    assert!(matches!(err, Error::ColumnNotEmpty { count: 1, .. }));
    assert!(err.to_string().contains("one of: Pending, Inprocess"));
    assert!(delete_column(&mut s, None, &c.id, Some(&c.id)).is_err());
    create_task(
        &mut s,
        None,
        NewTask {
            title: "already done".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    delete_column(&mut s, None, &c.id, Some("done")).unwrap();
    assert_eq!(titles(&s, "Done"), ["already done", "in review"]);
    assert_eq!(list_columns(&s, None).unwrap().len(), 5);

    // Empty columns delete without a target; the last one can't be deleted.
    for name in ["Inprocess", "Waiting confirm", "Blocking", "Pending"] {
        delete_column(&mut s, None, name, None).unwrap();
    }
    assert!(delete_column(&mut s, None, "Done", Some("Done")).is_err());
    assert!(delete_column(&mut s, None, "Done", None).is_err());
    // Without "Pending", new tasks go to the first column.
    assert_eq!(
        create_task(&mut s, None, new("n")).unwrap().column_name,
        "Done"
    );
}

#[test]
fn type_management() {
    let mut s = store();
    let t = create_type(&mut s, None, "Chore", None).unwrap();
    assert_eq!(list_types(&s, None).unwrap().last().unwrap().id, t.id);
    assert!(create_type(&mut s, None, "bug", None).is_err());
    let u = update_type(&mut s, None, "chore", Some("Housekeeping"), Some("orange")).unwrap();
    assert_eq!(
        (u.name.as_str(), u.color.as_str()),
        ("Housekeeping", "orange")
    );

    let task = create_task(
        &mut s,
        None,
        NewTask {
            title: "sweep".into(),
            task_type: Some("housekeeping".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(task.type_name.as_deref(), Some("Housekeeping"));
    assert_eq!(delete_type(&mut s, None, &u.id).unwrap(), 1);
    let task = get_task(&s, None, &task.id).unwrap();
    assert_eq!((task.type_id, task.type_name), (None, None));
    assert_eq!(list_types(&s, None).unwrap().len(), 4);
}

#[test]
fn ambiguous_titles_ask_for_an_id() {
    let mut s = store();
    create_task(&mut s, None, new("Call An")).unwrap();
    create_task(&mut s, None, new("call an")).unwrap();
    let err = get_task(&s, None, "Call An").unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }));
    assert!(err.to_string().contains("Use the id instead"));
}

#[test]
fn source_suggestions_are_distinct_and_recent_first() {
    let mut s = store();
    for src in ["Slack", "Email khách A", "Slack", ""] {
        create_task(
            &mut s,
            None,
            NewTask {
                title: "t".into(),
                source: src.into(),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let sources = list_sources(&s, None, 10).unwrap();
    assert_eq!(sources.len(), 2);
    assert!(sources.contains(&"Slack".to_string()));
}

#[test]
fn a_move_between_two_tasks_with_the_same_key_respreads_the_column() {
    // Sync can leave two neighbours with equal keys (two devices moved tasks to the same place offline).
    let mut s = store();
    let a = create_task(&mut s, None, new("A")).unwrap();
    let b = create_task(&mut s, None, new("B")).unwrap();
    let c = create_task(&mut s, None, new("C")).unwrap();
    s.conn()
        .execute(
            "UPDATE board_tasks SET sort_key = 'V' WHERE id IN (?1, ?2)",
            [&a.id, &b.id],
        )
        .unwrap();
    // A and B now share a key (A first: ties break by id); drop C between them.
    move_task(&mut s, None, &c.id, None, Position::After(a.id.clone())).unwrap();
    assert_eq!(titles(&s, "Pending"), ["A", "C", "B"]);
    let keys: Vec<String> = list_tasks(&s, None, &TaskFilter::default())
        .unwrap()
        .into_iter()
        .map(|t| t.sort_key)
        .collect();
    let mut sorted = keys.clone();
    sorted.dedup();
    assert_eq!(sorted.len(), 3, "keys are distinct again: {keys:?}");
}

/// Makes `name` a member of the project `ws` as the server would (its member person and the member list; D123).
fn add_member(s: &Store, ws: &str, user: &str, name: &str) -> String {
    let person = crate::projects::member_person_id(ws, user).unwrap();
    s.conn()
        .execute(
            "INSERT INTO people (id, workspace_id, created_at, updated_at, name) VALUES (?1, ?2, 0, 0, ?3)",
            rusqlite::params![person, ws, name],
        )
        .unwrap();
    let members: String = s
        .conn()
        .query_row(
            "SELECT members FROM projects WHERE workspace_id = ?1",
            [ws],
            |r| r.get(0),
        )
        .unwrap();
    let mut list: Vec<serde_json::Value> = serde_json::from_str(&members).unwrap();
    list.push(serde_json::json!({
        "user_id": user, "name": name, "email": format!("{user}@example.com"), "role": "editor"
    }));
    s.conn()
        .execute(
            "UPDATE projects SET members = ?2 WHERE workspace_id = ?1",
            rusqlite::params![ws, serde_json::to_string(&list).unwrap()],
        )
        .unwrap();
    person
}

fn account() -> Store {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.db");
    let store = Store::open_account(&path, "0190a5d0-0000-7000-8000-000000000001").unwrap();
    // Keep the directory for the test's duration.
    std::mem::forget(dir);
    store
}

fn patch_dates(start: Option<&str>, due: Option<&str>) -> TaskPatch {
    TaskPatch {
        start_date: start.map(Into::into),
        due_date: due.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn start_and_due_dates_are_checked_and_cleared() {
    let mut s = store();
    let e = create_task(
        &mut s,
        None,
        NewTask {
            due_date: Some("2026-02-30".into()),
            ..new("A")
        },
    )
    .unwrap_err();
    assert!(matches!(e, Error::Invalid(_)), "{e}");
    assert!(
        e.to_string().starts_with("Due date \"2026-02-30\"")
            && e.to_string().contains("YYYY-MM-DD"),
        "{e}"
    );
    let e = create_task(
        &mut s,
        None,
        NewTask {
            start_date: Some("2026-03-20".into()),
            due_date: Some("2026-03-14".into()),
            ..new("A")
        },
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("2026-03-20") && e.contains("2026-03-14"), "{e}");
    assert!(list_tasks(&s, None, &TaskFilter::default())
        .unwrap()
        .is_empty());

    let t = create_task(
        &mut s,
        None,
        NewTask {
            start_date: Some(" 2026-03-01 ".into()),
            due_date: Some("2026-03-14".into()),
            ..new("A")
        },
    )
    .unwrap();
    assert_eq!(
        (t.start_date.as_deref(), t.due_date.as_deref()),
        (Some("2026-03-01"), Some("2026-03-14"))
    );
    // Whichever date a patch changes, the start may not end up after the due date.
    let e = update_task(&mut s, None, &t.id, patch_dates(Some("2026-03-15"), None))
        .unwrap_err()
        .to_string();
    assert!(e.contains("2026-03-15") && e.contains("2026-03-14"), "{e}");
    let e = update_task(&mut s, None, &t.id, patch_dates(None, Some("2026-02-28")))
        .unwrap_err()
        .to_string();
    assert!(e.contains("2026-03-01") && e.contains("2026-02-28"), "{e}");
    let e = update_task(&mut s, None, &t.id, patch_dates(Some("14/03/2026"), None))
        .unwrap_err()
        .to_string();
    assert!(
        e.starts_with("Start date") && e.contains("YYYY-MM-DD"),
        "{e}"
    );
    // Left out = kept; "" (or blanks) = cleared.
    let t = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            title: Some("B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.due_date.as_deref(), Some("2026-03-14"));
    let t = update_task(&mut s, None, &t.id, patch_dates(None, Some(" "))).unwrap();
    assert_eq!(
        (t.start_date.as_deref(), t.due_date.as_deref()),
        (Some("2026-03-01"), None)
    );
    // Without a due date, any start date goes; then both are cleared.
    let t = update_task(&mut s, None, &t.id, patch_dates(Some("2027-01-01"), None)).unwrap();
    assert_eq!(t.start_date.as_deref(), Some("2027-01-01"));
    let t = update_task(&mut s, None, &t.id, patch_dates(Some(""), Some(""))).unwrap();
    assert_eq!((t.start_date, t.due_date), (None, None));
}

fn upd(text: &str, at: i64) -> NewTaskUpdate {
    NewTaskUpdate {
        at: Some(at),
        text: text.into(),
        author: "Ada".into(),
    }
}

fn update_texts(s: &Store, task: &str) -> Vec<String> {
    list_task_updates(s, None, task)
        .unwrap()
        .into_iter()
        .map(|u| u.text)
        .collect()
}

#[test]
fn task_updates_are_listed_newest_first_and_can_be_undone() {
    let mut s = store();
    let t = create_task(&mut s, None, new("Launch")).unwrap();
    assert!(list_task_updates(&s, None, &t.id).unwrap().is_empty());
    let kickoff = add_task_update(&mut s, None, &t.id, upd("  Kick-off \n", 1_000)).unwrap();
    assert_eq!(
        (
            kickoff.text.as_str(),
            kickoff.at,
            kickoff.author.as_str(),
            kickoff.task_id.as_str()
        ),
        ("Kick-off", 1_000, "Ada", t.id.as_str())
    );
    // By title too.
    let review = add_task_update(&mut s, None, "launch", upd("Review", 3_000)).unwrap();
    let same_time = add_task_update(&mut s, None, &t.id, upd("Also then", 1_000)).unwrap();
    let before = crate::now_ms();
    let now = add_task_update(
        &mut s,
        None,
        &t.id,
        NewTaskUpdate {
            text: "Now".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        now.at >= before && now.author.is_empty(),
        "at defaults to now: {now:?}"
    );
    // Same `at`: the one created later first.
    s.conn()
        .execute(
            "UPDATE board_task_updates SET created_at = 5 WHERE id = ?1",
            [&kickoff.id],
        )
        .unwrap();
    assert!(same_time.created_at > 5);
    assert_eq!(
        update_texts(&s, &t.id),
        ["Now", "Review", "Also then", "Kick-off"]
    );

    // Editing: time and/or text, checked like a new one.
    let moved = update_task_update(
        &mut s,
        None,
        &kickoff.id,
        TaskUpdatePatch {
            at: Some(4_000),
            text: Some("Kick-off, moved".into()),
        },
    )
    .unwrap();
    assert_eq!(
        (moved.at, moved.text.as_str(), moved.author.as_str()),
        (4_000, "Kick-off, moved", "Ada")
    );
    assert_eq!(update_texts(&s, &t.id)[1], "Kick-off, moved");
    for (patch, msg) in [
        (
            TaskUpdatePatch {
                text: Some(" \n".into()),
                ..Default::default()
            },
            "needs some text",
        ),
        (
            TaskUpdatePatch {
                text: Some("x".repeat(MAX_UPDATE_TEXT + 1)),
                ..Default::default()
            },
            "at most 10000",
        ),
        (
            TaskUpdatePatch {
                at: Some(-1),
                ..Default::default()
            },
            "between 1970-01-01 and 9999-12-31",
        ),
    ] {
        let e = update_task_update(&mut s, None, &kickoff.id, patch).unwrap_err();
        assert!(
            matches!(e, Error::Invalid(_)) && e.to_string().contains(msg),
            "{e}"
        );
    }
    let e = add_task_update(&mut s, None, &t.id, upd("", 1)).unwrap_err();
    assert!(e.to_string().contains("needs some text"), "{e}");
    let e = add_task_update(&mut s, None, &t.id, upd("Far", 253_402_300_800_000)).unwrap_err();
    assert!(e.to_string().contains("9999-12-31"), "{e}");
    assert_eq!(update_texts(&s, &t.id).len(), 4);

    // Delete, then Undo.
    let deleted = delete_task_update(&mut s, None, &review.id).unwrap();
    assert_eq!(deleted.text, "Review");
    assert!(!update_texts(&s, &t.id).contains(&"Review".to_string()));
    let e = update_task_update(
        &mut s,
        None,
        &review.id,
        TaskUpdatePatch {
            text: Some("x".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("Restore it first"), "{e}");
    let back = restore_task_update(&mut s, None, &review.id).unwrap();
    assert_eq!(
        (back.id, back.text, back.at),
        (review.id.clone(), review.text.clone(), review.at)
    );
    assert_eq!(update_texts(&s, &t.id).len(), 4);
    let e = delete_task_update(&mut s, None, "no-such-update").unwrap_err();
    assert!(
        matches!(e, Error::NotFound { .. }) && e.to_string().contains("Use the update's id"),
        "{e}"
    );

    // A trashed task keeps its updates (they come back with it) but takes no new one.
    delete_task(&mut s, None, &t.id).unwrap();
    assert_eq!(list_task_updates(&s, None, &t.id).unwrap().len(), 4);
    let e = add_task_update(&mut s, None, &t.id, upd("Late", 1)).unwrap_err();
    assert!(e.to_string().contains("in the trash"), "{e}");
    restore_task(&mut s, None, &t.id).unwrap();
    assert_eq!(update_texts(&s, &t.id).len(), 4);

    // Deleting the task for good deletes them (deleted ones included).
    delete_task_update(&mut s, None, &now.id).unwrap();
    delete_task(&mut s, None, &t.id).unwrap();
    purge_task(&mut s, None, &t.id).unwrap();
    let left: i64 = s
        .conn()
        .query_row("SELECT count(*) FROM board_task_updates", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn priorities_are_checked_set_cleared_and_filtered() {
    let mut s = store();
    let t = create_task(
        &mut s,
        None,
        NewTask {
            priority: Some(" High ".into()),
            ..new("Fix login")
        },
    )
    .unwrap();
    assert_eq!(t.priority.as_deref(), Some("high"));
    let other = create_task(&mut s, None, new("Write notes")).unwrap();
    assert_eq!(other.priority, None);
    let e = create_task(
        &mut s,
        None,
        NewTask {
            priority: Some("asap".into()),
            ..new("Nope")
        },
    )
    .unwrap_err();
    assert!(
        e.to_string().contains("urgent, high, medium, low"),
        "the error lists the priorities: {e}"
    );
    let by = |p: &str| -> Vec<String> {
        list_tasks(
            &s,
            None,
            &TaskFilter {
                priority: Some(p.into()),
                ..Default::default()
            },
        )
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
    };
    assert_eq!(by("HIGH"), ["Fix login"]);
    assert!(by("low").is_empty());
    let t = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            priority: Some("urgent".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.priority.as_deref(), Some("urgent"));
    let t = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            title: Some("Fix the login".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.priority.as_deref(), Some("urgent"), "kept by other edits");
    let t = update_task(
        &mut s,
        None,
        &t.id,
        TaskPatch {
            priority: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t.priority, None);
}

#[test]
fn my_board_lists_the_tasks_of_every_board_matched_by_name() {
    let mut s = account();
    let personal = s.workspace_id().to_string();
    let web = crate::projects::create_project(&mut s, "Website", "WEB", "").unwrap();
    let app = crate::projects::create_project(&mut s, "App", "APP", "").unwrap();
    // An account's personal board gets its columns with the first sync; here they are made by hand.
    for name in ["Pending", "Done"] {
        create_column(&mut s, None, name, None, Some(Position::Bottom)).unwrap();
    }
    create_task(&mut s, None, new("Mine")).unwrap();
    add_member(&s, &web.id, "u-an", "An");
    create_task(
        &mut s,
        Some("WEB"),
        NewTask {
            column: Some("Done".into()),
            task_type: Some("Bug".into()),
            assignees: vec!["An".into()],
            ..new("Web bug")
        },
    )
    .unwrap();
    create_task(
        &mut s,
        Some("app"),
        NewTask {
            priority: Some("low".into()),
            ..new("App task")
        },
    )
    .unwrap();
    let all = |f: TaskFilter| -> Vec<(String, String)> {
        list_all_tasks(&s, &f)
            .unwrap()
            .into_iter()
            .map(|t| (t.title, t.project_id))
            .collect()
    };
    assert_eq!(
        all(TaskFilter::default()),
        [
            ("Mine".to_string(), personal.clone()),
            ("Web bug".to_string(), web.id.clone()),
            ("App task".to_string(), app.id.clone()),
        ],
        "the personal board first, then the projects, oldest first"
    );
    // A personal column, type or person stands for its name on every board.
    let done = list_columns(&s, None)
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Done")
        .unwrap();
    let names = |f: TaskFilter| -> Vec<String> { all(f).into_iter().map(|(t, _)| t).collect() };
    assert_eq!(
        names(TaskFilter {
            column: Some(done.id),
            ..Default::default()
        }),
        ["Web bug"]
    );
    assert_eq!(
        names(TaskFilter {
            task_type: Some("bug".into()),
            ..Default::default()
        }),
        ["Web bug"]
    );
    assert_eq!(
        names(TaskFilter {
            assignee: Some("an".into()),
            ..Default::default()
        }),
        ["Web bug"],
        "a board without that person has no task in the result"
    );
    assert_eq!(
        names(TaskFilter {
            priority: Some("low".into()),
            ..Default::default()
        }),
        ["App task"]
    );
    assert_eq!(
        names(TaskFilter {
            projects: vec!["app".into(), personal.clone()],
            ..Default::default()
        }),
        ["App task", "Mine"]
    );
    assert_eq!(
        names(TaskFilter {
            text: Some("bug".into()),
            ..Default::default()
        }),
        ["Web bug"]
    );
    assert_eq!(
        names(TaskFilter {
            limit: Some(2),
            ..Default::default()
        })
        .len(),
        2
    );
    assert_eq!(
        list_all_tasks(
            &s,
            &TaskFilter {
                projects: vec!["Nope".into()],
                ..Default::default()
            }
        )
        .unwrap_err()
        .code(),
        "not_found"
    );
}

#[test]
fn moving_a_task_to_another_project_copies_its_dates_and_updates() {
    let mut s = account();
    crate::projects::create_project(&mut s, "Ops", "OPS", "").unwrap();
    let launch = crate::projects::create_project(&mut s, "Launch", "LAUNCH", "").unwrap();
    let ops = Some("Ops");
    let t = create_task(
        &mut s,
        ops,
        NewTask {
            start_date: Some("2026-03-01".into()),
            due_date: Some("2026-03-14".into()),
            priority: Some("medium".into()),
            ..new("Ship it")
        },
    )
    .unwrap();
    let kickoff = add_task_update(&mut s, ops, &t.id, upd("Kick-off", 1_000)).unwrap();
    let review = add_task_update(&mut s, ops, &t.id, upd("Review", 2_000)).unwrap();
    let wrong = add_task_update(&mut s, ops, &t.id, upd("Wrong", 3_000)).unwrap();
    delete_task_update(&mut s, ops, &wrong.id).unwrap();

    let moved = move_task_to_project(&mut s, ops, &t.id, "launch").unwrap();
    assert_ne!(moved.id, t.id);
    assert_eq!(moved.project_id, launch.id);
    assert_eq!(moved.priority.as_deref(), Some("medium"));
    assert_eq!(
        (moved.start_date.as_deref(), moved.due_date.as_deref()),
        (Some("2026-03-01"), Some("2026-03-14"))
    );
    let copies = list_task_updates(&s, Some("Launch"), &moved.id).unwrap();
    assert_eq!(
        copies
            .iter()
            .map(|u| (u.text.as_str(), u.at, u.author.as_str(), u.created_at))
            .collect::<Vec<_>>(),
        [
            ("Review", 2_000, "Ada", review.created_at),
            ("Kick-off", 1_000, "Ada", kickoff.created_at)
        ],
        "live updates only, same time, text and author"
    );
    assert!(copies
        .iter()
        .all(|u| u.task_id == moved.id && u.id != kickoff.id && u.id != review.id));
    let in_target: i64 = s
        .conn()
        .query_row(
            "SELECT count(*) FROM board_task_updates WHERE workspace_id = ?1 AND task_id = ?2",
            [&launch.id, &moved.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(in_target, 2);
    // The original is in its board's trash, with its updates.
    assert!(get_task(&s, ops, &t.id).unwrap().deleted);
    let left: Vec<String> = list_task_updates(&s, ops, &t.id)
        .unwrap()
        .into_iter()
        .map(|u| u.text)
        .collect();
    assert_eq!(left, ["Review", "Kick-off"]);
    // An update is worked on in its own project.
    let e = delete_task_update(&mut s, ops, &copies[0].id)
        .unwrap_err()
        .to_string();
    assert!(e.contains("\"Launch\"") && e.contains("\"Ops\""), "{e}");
    delete_task_update(&mut s, Some("Launch"), &copies[0].id).unwrap();
}

fn opt(name: &str) -> FieldOptionInput {
    FieldOptionInput {
        name: name.into(),
        ..Default::default()
    }
}

fn field_names(s: &Store, include_deleted: bool) -> Vec<String> {
    list_fields(s, None, include_deleted)
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect()
}

#[test]
fn custom_fields_are_checked_ordered_and_soft_deleted() {
    use serde_json::json;
    let mut s = store();
    assert!(list_fields(&s, None, true).unwrap().is_empty());
    let status = create_field(
        &mut s,
        None,
        "  Priority ",
        FieldKind::Select,
        vec![opt("High"), opt("Low")],
    )
    .unwrap();
    assert_eq!(
        (
            status.name.as_str(),
            status.kind,
            status.options.len(),
            status.show_on_card,
            status.deleted
        ),
        ("Priority", FieldKind::Select, 2, false, false)
    );
    let ipc = serde_json::to_value(&status).unwrap();
    assert_eq!(ipc["kind"], "select");
    assert_eq!(ipc["showOnCard"], false);
    assert!(ipc["sortKey"].is_string() && ipc["createdAt"].is_number());
    assert_eq!(ipc["options"][0]["name"], "High");
    let estimate = create_field(&mut s, None, "Estimate", FieldKind::Number, vec![]).unwrap();
    create_field(&mut s, None, "Link", FieldKind::Url, vec![]).unwrap();
    assert_eq!(field_names(&s, false), ["Priority", "Estimate", "Link"]);

    // Names: required, at most 100 characters, unique among the active fields (case-insensitive).
    for (name, msg) in [
        (" ", "needs a name"),
        ("priority", "already a field called"),
    ] {
        let e = create_field(&mut s, None, name, FieldKind::Text, vec![]).unwrap_err();
        assert!(
            matches!(e, Error::Invalid(_)) && e.to_string().contains(msg),
            "{e}"
        );
    }
    let e = create_field(&mut s, None, &"x".repeat(101), FieldKind::Text, vec![]).unwrap_err();
    assert!(e.to_string().contains("at most 100"), "{e}");
    let e = create_field(&mut s, None, "Notes", FieldKind::Text, vec![opt("x")]).unwrap_err();
    assert!(
        e.to_string().contains("Only select and multi-select"),
        "{e}"
    );
    let e = update_field(
        &mut s,
        None,
        &estimate.id,
        FieldPatch {
            name: Some("PRIORITY".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("already a field called"), "{e}");

    // Moving, showing on cards, renaming.
    move_field(&mut s, None, "link", Position::Top).unwrap();
    assert_eq!(field_names(&s, false), ["Link", "Priority", "Estimate"]);
    let estimate = update_field(
        &mut s,
        None,
        "Estimate",
        FieldPatch {
            name: Some("Points".into()),
            show_on_card: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (estimate.name.as_str(), estimate.show_on_card),
        ("Points", true)
    );

    // A value, hidden while its field is deleted and back when it is restored.
    let t = create_task(&mut s, None, new("A")).unwrap();
    let t = set_field_value(&mut s, None, &t.id, "Points", json!(5)).unwrap();
    assert_eq!(t.values.get(&estimate.id), Some(&json!(5)));
    let deleted = delete_field(&mut s, None, "points").unwrap();
    assert!(deleted.deleted);
    assert_eq!(field_names(&s, false), ["Link", "Priority"]);
    assert_eq!(field_names(&s, true), ["Link", "Priority", "Points"]);
    assert!(get_task(&s, None, &t.id).unwrap().values.is_empty());
    let e = set_field_value(&mut s, None, &t.id, &estimate.id, json!(1)).unwrap_err();
    assert!(e.to_string().contains("Restore it first"), "{e}");
    // Its name is free meanwhile; restoring then needs it back.
    let other = create_field(&mut s, None, "points", FieldKind::Text, vec![]).unwrap();
    let e = restore_field(&mut s, None, &estimate.id).unwrap_err();
    assert!(e.to_string().contains("Rename it first"), "{e}");
    delete_field(&mut s, None, &other.id).unwrap();
    let back = restore_field(&mut s, None, &estimate.id).unwrap();
    assert!(!back.deleted);
    assert_eq!(field_names(&s, false), ["Link", "Priority", "Points"]);
    assert_eq!(
        get_task(&s, None, &t.id).unwrap().values.get(&estimate.id),
        Some(&json!(5))
    );

    // At most 50 active fields.
    for i in 3..MAX_FIELDS {
        create_field(&mut s, None, &format!("F{i}"), FieldKind::Checkbox, vec![]).unwrap();
    }
    let e = create_field(&mut s, None, "One more", FieldKind::Text, vec![]).unwrap_err();
    assert!(e.to_string().contains("at most 50 fields"), "{e}");
    let e = restore_field(&mut s, None, &other.id).unwrap_err();
    assert!(e.to_string().contains("at most 50 fields"), "{e}");
}

#[test]
fn a_field_in_the_trash_is_purged_with_its_values() {
    use serde_json::json;
    let mut s = store();
    let points = create_field(&mut s, None, "Points", FieldKind::Number, vec![]).unwrap();
    let a = create_task(&mut s, None, new("A")).unwrap();
    let b = create_task(&mut s, None, new("B")).unwrap();
    set_field_value(&mut s, None, &a.id, "Points", json!(3)).unwrap();
    set_field_value(&mut s, None, &b.id, "Points", json!(5)).unwrap();

    // Only a field in the trash goes for good.
    let e = purge_field(&mut s, None, "points").unwrap_err();
    assert!(e.to_string().contains("not in the trash"), "{e}");
    assert!(fields_trashed_at(&s, None).unwrap().is_empty());

    let before = crate::now_ms();
    delete_field(&mut s, None, &points.id).unwrap();
    let at = fields_trashed_at(&s, None).unwrap();
    assert!(
        at.get(&points.id).is_some_and(|&t| t >= before - 1),
        "{at:?}"
    );

    purge_field(&mut s, None, &points.id).unwrap();
    assert!(list_fields(&s, None, true).unwrap().is_empty());
    let count = |sql: &str| -> i64 { s.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(count("SELECT count(*) FROM board_field_values"), 0);
    // The field and each value leave a purge record to push (docs/sync-protocol.md → Entities).
    assert_eq!(
        count("SELECT count(*) FROM sync_purged WHERE entity = 'board_fields'"),
        1
    );
    assert_eq!(
        count("SELECT count(*) FROM sync_purged WHERE entity = 'board_field_values'"),
        2
    );
    // The tasks stay, without the value.
    assert!(get_task(&s, None, &a.id).unwrap().values.is_empty());
    let e = purge_field(&mut s, None, &points.id).unwrap_err();
    assert!(matches!(e, Error::NotFound { .. }), "{e}");
}

#[test]
fn task_values_by_kind_with_options_kept_up_to_date() {
    use serde_json::json;
    let mut s = store();
    let t = create_task(&mut s, None, new("A")).unwrap();
    let tags = create_field(
        &mut s,
        None,
        "Tags",
        FieldKind::MultiSelect,
        vec![opt("UI"), opt("Sync"), opt("Docs")],
    )
    .unwrap();
    let ui = tags.options[0].id.clone();
    let sync = tags.options[1].id.clone();
    let done = create_field(&mut s, None, "Reviewed", FieldKind::Checkbox, vec![]).unwrap();
    let due = create_field(&mut s, None, "Ship date", FieldKind::Date, vec![]).unwrap();
    let note = create_field(&mut s, None, "Note", FieldKind::Text, vec![]).unwrap();

    set_field_value(&mut s, None, &t.id, "Tags", json!(["sync", "UI"])).unwrap();
    set_field_value(&mut s, None, &t.id, "Reviewed", json!(false)).unwrap();
    set_field_value(&mut s, None, &t.id, "Ship date", json!(" 2026-03-14 ")).unwrap();
    let got = set_field_value(&mut s, None, "A", "note", json!("  hello ")).unwrap();
    assert_eq!(
        got.values,
        [
            (tags.id.clone(), json!([sync.clone(), ui.clone()])),
            (done.id.clone(), json!(false)),
            (due.id.clone(), json!("2026-03-14")),
            (note.id.clone(), json!("hello")),
        ]
        .into_iter()
        .collect()
    );
    let ipc = serde_json::to_value(&got).unwrap();
    assert_eq!(
        ipc["values"][&done.id],
        json!(false),
        "a checkbox is a bool for the app"
    );
    let wire: String = s
        .conn()
        .query_row(
            "SELECT value FROM board_field_values WHERE field_id = ?1",
            [&done.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(wire, "0", "and 0/1 when stored");
    let id: String = s
        .conn()
        .query_row(
            "SELECT id FROM board_field_values WHERE field_id = ?1",
            [&note.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(id, field_value_id(s.workspace_id(), &t.id, &note.id));
    // The same values come with the board's task list.
    let listed = list_tasks(&s, None, &TaskFilter::default()).unwrap();
    assert_eq!(listed[0].values, got.values);

    // Wrong values say what the field takes.
    let e = set_field_value(&mut s, None, &t.id, "Ship date", json!("14/03/2026")).unwrap_err();
    assert!(e.to_string().contains("YYYY-MM-DD"), "{e}");
    let e = set_field_value(&mut s, None, &t.id, "Tags", json!(["Ops"])).unwrap_err();
    assert!(e.to_string().contains("UI, Sync, Docs"), "{e}");
    let e = set_field_value(&mut s, None, &t.id, "Nope", json!(1)).unwrap_err();
    assert!(matches!(e, Error::NotFound { .. }), "{e}");

    // An option removed from the field disappears from the values; renaming one keeps it.
    let mut options: Vec<FieldOptionInput> = tags
        .options
        .iter()
        .filter(|o| o.id != ui)
        .map(|o| FieldOptionInput {
            id: Some(o.id.clone()),
            name: o.name.clone(),
            color: Some(o.color.clone()),
        })
        .collect();
    options[0].name = "Sync engine".into();
    options.push(opt("New"));
    let tags = update_field(
        &mut s,
        None,
        &tags.id,
        FieldPatch {
            options: Some(options),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        tags.options
            .iter()
            .map(|o| o.name.as_str())
            .collect::<Vec<_>>(),
        ["Sync engine", "Docs", "New"]
    );
    assert_eq!(tags.options[0].id, sync);
    let t = get_task(&s, None, &t.id).unwrap();
    assert_eq!(t.values.get(&tags.id), Some(&json!([sync.clone()])));

    // null (or an empty value) clears.
    let t = set_field_value(&mut s, None, &t.id, "Note", serde_json::Value::Null).unwrap();
    assert!(!t.values.contains_key(&note.id));
    let t = set_field_value(&mut s, None, &t.id, "Tags", json!([])).unwrap();
    assert!(!t.values.contains_key(&tags.id));

    // Deleting the task for good deletes its values.
    delete_task(&mut s, None, &t.id).unwrap();
    purge_task(&mut s, None, &t.id).unwrap();
    let left: i64 = s
        .conn()
        .query_row("SELECT count(*) FROM board_field_values", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn search_finds_text_and_url_values() {
    use serde_json::json;
    let mut s = store();
    let t = create_task(&mut s, None, new("Release")).unwrap();
    create_task(&mut s, None, new("Other")).unwrap();
    let customer = create_field(&mut s, None, "Customer", FieldKind::Text, vec![]).unwrap();
    create_field(&mut s, None, "Ticket", FieldKind::Url, vec![]).unwrap();
    create_field(&mut s, None, "Size", FieldKind::Number, vec![]).unwrap();
    set_field_value(&mut s, None, &t.id, "Customer", json!("Công ty Đặng")).unwrap();
    set_field_value(
        &mut s,
        None,
        &t.id,
        "Ticket",
        json!("https://tracker.example/T-4711"),
    )
    .unwrap();
    set_field_value(&mut s, None, &t.id, "Size", json!(4242)).unwrap();
    let find = |s: &Store, text: &str| {
        crate::search::search(
            s,
            &crate::search::SearchQuery {
                text: text.into(),
                ..Default::default()
            },
        )
        .unwrap()
        .into_iter()
        .map(|h| (h.id, h.snippet))
        .collect::<Vec<_>>()
    };
    let hits = find(&s, "dang");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, t.id);
    assert!(
        hits[0].1.as_deref().unwrap_or("").contains("Đặng"),
        "{hits:?}"
    );
    assert_eq!(find(&s, "T-4711 release").len(), 1);
    assert!(find(&s, "4242").is_empty(), "numbers are not text");
    // A deleted field's values are not searched.
    delete_field(&mut s, None, &customer.id).unwrap();
    assert!(find(&s, "dang").is_empty());
    let filtered = list_tasks(
        &s,
        None,
        &TaskFilter {
            text: Some("tracker".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(filtered.len(), 1);
}

#[test]
fn moving_a_task_to_another_project_carries_its_field_values() {
    use serde_json::json;
    let mut s = account();
    crate::projects::create_project(&mut s, "Ops", "OPS", "").unwrap();
    crate::projects::create_project(&mut s, "Launch", "LAUNCH", "").unwrap();
    let ops = Some("Ops");
    let launch = Some("Launch");
    // Ops: Priority (select), Tags (multi), Points (number), Owner (text).
    create_field(
        &mut s,
        ops,
        "Priority",
        FieldKind::Select,
        vec![opt("High"), opt("Low")],
    )
    .unwrap();
    create_field(
        &mut s,
        ops,
        "Tags",
        FieldKind::MultiSelect,
        vec![opt("UI"), opt("Sync")],
    )
    .unwrap();
    create_field(&mut s, ops, "Points", FieldKind::Number, vec![]).unwrap();
    create_field(&mut s, ops, "Owner", FieldKind::Text, vec![]).unwrap();
    // Launch has a Priority with only "high" (other id), and an Owner that is a checkbox.
    let target_priority = create_field(
        &mut s,
        launch,
        "priority",
        FieldKind::Select,
        vec![opt("high")],
    )
    .unwrap();
    create_field(&mut s, launch, "Owner", FieldKind::Checkbox, vec![]).unwrap();

    let t = create_task(&mut s, ops, new("Ship it")).unwrap();
    set_field_value(&mut s, ops, &t.id, "Priority", json!("High")).unwrap();
    set_field_value(&mut s, ops, &t.id, "Tags", json!(["Sync", "UI"])).unwrap();
    set_field_value(&mut s, ops, &t.id, "Points", json!(2.5)).unwrap();
    set_field_value(&mut s, ops, &t.id, "Owner", json!("Ada")).unwrap();

    let moved = move_task_to_project(&mut s, ops, &t.id, "Launch").unwrap();
    let fields = list_fields(&s, launch, false).unwrap();
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["priority", "Owner", "Tags", "Points"],
        "missing fields are created at the end"
    );
    let by_name = |name: &str| fields.iter().find(|f| f.name == name).unwrap().clone();
    let tags = by_name("Tags");
    assert_eq!(
        tags.options
            .iter()
            .map(|o| o.name.as_str())
            .collect::<Vec<_>>(),
        ["UI", "Sync"],
        "a created field comes with its options"
    );
    assert_eq!(
        moved.values.get(&target_priority.id),
        Some(&json!(target_priority.options[0].id))
    );
    assert_eq!(
        moved.values.get(&tags.id),
        Some(&json!([tags.options[1].id, tags.options[0].id]))
    );
    assert_eq!(moved.values.get(&by_name("Points").id), Some(&json!(2.5)));
    assert!(
        !moved.values.contains_key(&by_name("Owner").id),
        "a field of the same name but another kind takes nothing"
    );
    assert_eq!(moved.values.len(), 3);
    // An option of a select field matched by name; a missing one is added.
    restore_task(&mut s, ops, &t.id).unwrap();
    set_field_value(&mut s, ops, &t.id, "Priority", json!("Low")).unwrap();
    let again = move_task_to_project(&mut s, ops, &t.id, "Launch").unwrap();
    let priority = resolve_field(&s, launch, "Priority").unwrap();
    assert_eq!(
        priority
            .options
            .iter()
            .map(|o| o.name.as_str())
            .collect::<Vec<_>>(),
        ["high", "Low"]
    );
    assert_eq!(
        again.values.get(&priority.id),
        Some(&json!(priority.options[1].id))
    );
}

// ------------------------------------------------------------------ task codes, source detail, authors (D119–D123)

/// Signs `user` in on `s` as the sync engine would (its name is the author of what the store writes, D122).
fn sign_in(s: &Store, user: &str, name: &str) {
    let u = crate::account::User {
        id: user.into(),
        email: format!("{}@example.com", name.to_lowercase()),
        name: name.into(),
        workspace_id: s.workspace_id().into(),
        created_at: 1,
        ..Default::default()
    };
    crate::sync::state::set(
        s.conn(),
        crate::projects::ACCOUNT_USER,
        &serde_json::to_string(&u).unwrap(),
    )
    .unwrap();
}

#[test]
fn tasks_are_numbered_per_board_and_found_by_their_code() {
    let mut s = account();
    create_column(&mut s, None, "Pending", None, None).unwrap();
    crate::projects::create_project(&mut s, "Website", "WEB", "").unwrap();
    let first = create_task(&mut s, None, new("First")).unwrap();
    let second = create_task(&mut s, None, new("Second")).unwrap();
    let web = create_task(&mut s, Some("WEB"), new("Web one")).unwrap();
    assert_eq!((first.number, first.code.as_str()), (Some(1), "#00001"));
    assert_eq!((second.number, second.code.as_str()), (Some(2), "#00002"));
    assert_eq!(
        (web.number, web.code.as_str()),
        (Some(1), "WEB-00001"),
        "each board counts on its own"
    );

    for key in ["#2", "#00002", " #2 "] {
        assert_eq!(get_task(&s, None, key).unwrap().id, second.id, "{key}");
    }
    for key in ["WEB-00001", "web-1", "#1"] {
        assert_eq!(get_task(&s, Some("WEB"), key).unwrap().id, web.id, "{key}");
    }
    assert_eq!(
        get_task(&s, None, "WEB-1").unwrap().id,
        web.id,
        "without a board, a code names its board"
    );
    assert!(get_task(&s, None, "#9").is_err());

    // A number is never given twice on a board, even after its task went to the trash.
    delete_task(&mut s, None, &second.id).unwrap();
    assert_eq!(
        create_task(&mut s, None, new("Third")).unwrap().number,
        Some(3)
    );

    // Searching for a code finds its task.
    let found = |project: Option<&str>, text: &str| -> Vec<String> {
        let filter = TaskFilter {
            text: Some(text.into()),
            ..Default::default()
        };
        list_tasks(&s, project, &filter)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    };
    assert_eq!(found(None, "#1"), ["First"]);
    assert_eq!(found(Some("WEB"), "web-00001"), ["Web one"]);
    // So does its number alone, whole: `1` is not `#00003`, and `9` is nobody's.
    for text in ["1", "00001", " 1 "] {
        assert_eq!(found(None, text), ["First"], "{text:?}");
        assert_eq!(found(Some("WEB"), text), ["Web one"], "{text:?}");
    }
    assert!(found(None, "9").is_empty());
}

#[test]
fn a_source_detail_is_kept_changed_and_limited() {
    let mut s = store();
    let t = create_task(
        &mut s,
        None,
        NewTask {
            source: "JIRA-12".into(),
            source_detail: "## Steps\n1. Open it".into(),
            ..new("Bug")
        },
    )
    .unwrap();
    assert_eq!(t.source_detail, "## Steps\n1. Open it");
    let patch = |v: &str| TaskPatch {
        source_detail: Some(v.into()),
        ..Default::default()
    };
    let t = update_task(&mut s, None, &t.id, patch("Fixed upstream")).unwrap();
    assert_eq!(t.source_detail, "Fixed upstream");
    let t = update_task(&mut s, None, &t.id, patch("  \n")).unwrap();
    assert_eq!(t.source_detail, "", "blank clears it");
    let long = "x".repeat(super::tasks::MAX_SOURCE_DETAIL + 1);
    let e = update_task(&mut s, None, &t.id, patch(&long)).unwrap_err();
    assert_eq!(e.code(), "invalid");
}

#[test]
fn who_creates_and_moves_a_task_is_recorded() {
    // The local profile knows nobody.
    let mut local = store();
    let t = create_task(&mut local, None, new("Local")).unwrap();
    assert_eq!(
        (t.created_by.as_str(), t.created_by_person.as_str()),
        ("", "")
    );

    let mut s = account();
    create_column(&mut s, None, "Pending", None, None).unwrap();
    let ada = "0190a5d0-0000-7000-8000-0000000000a0";
    sign_in(&s, ada, "Ada");
    let web = crate::projects::create_project(&mut s, "Website", "WEB", "").unwrap();
    let ada_on_web = add_member(&s, &web.id, ada, "Ada");

    let mine = create_task(&mut s, None, new("Mine")).unwrap();
    assert_eq!(
        (mine.created_by.as_str(), mine.created_by_person.as_str()),
        ("Ada", ""),
        "on the personal board, a name only"
    );
    let shared = create_task(&mut s, Some("WEB"), new("Shared")).unwrap();
    assert_eq!(
        (
            shared.created_by.as_str(),
            shared.created_by_person.as_str()
        ),
        ("Ada", ada_on_web.as_str()),
        "on a project, the member's person too"
    );

    // A column change and an update say who.
    let other = list_columns(&s, Some("WEB"))
        .unwrap()
        .into_iter()
        .find(|c| c.id != shared.column_id)
        .unwrap();
    move_task(
        &mut s,
        Some("WEB"),
        &shared.id,
        Some(&other.id),
        Position::Top,
    )
    .unwrap();
    add_task_update(
        &mut s,
        Some("WEB"),
        &shared.id,
        NewTaskUpdate {
            text: "Started".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let updates = list_task_updates(&s, Some("WEB"), &shared.id).unwrap();
    assert_eq!(updates.len(), 2);
    for u in &updates {
        assert_eq!(
            (u.author.as_str(), u.author_person.as_str()),
            ("Ada", ada_on_web.as_str()),
            "{}",
            u.kind
        );
    }

    // Writes through a store with an author (the MCP server) are its.
    s.set_author("Claude");
    let by_claude = create_task(&mut s, Some("WEB"), new("From Claude")).unwrap();
    assert_eq!(
        (
            by_claude.created_by.as_str(),
            by_claude.created_by_person.as_str()
        ),
        ("Claude", "")
    );
}

#[test]
fn a_project_gives_tasks_to_its_members_only() {
    let mut s = account();
    create_column(&mut s, None, "Pending", None, None).unwrap();
    let web = crate::projects::create_project(&mut s, "Website", "WEB", "").unwrap();
    let an = add_member(&s, &web.id, "u-an", "An");
    s.conn()
        .execute(
            "UPDATE people SET avatar = 'data:image/png;base64,iVBORw0KGgo=' WHERE id = ?1",
            [&an],
        )
        .unwrap();

    let t = create_task(
        &mut s,
        Some("WEB"),
        NewTask {
            assignees: vec!["an".into()],
            ..new("For An")
        },
    )
    .unwrap();
    assert_eq!(t.assignees[0].id, an);
    let people = list_people(&s, Some("WEB")).unwrap();
    assert_eq!(people.len(), 1);
    assert!(people[0].member);
    assert_eq!(people[0].avatar, "data:image/png;base64,iVBORw0KGgo=");

    // Nobody else can be named, and nobody is created.
    let e = create_task(
        &mut s,
        Some("WEB"),
        NewTask {
            assignees: vec!["Bob".into()],
            ..new("For Bob")
        },
    )
    .unwrap_err();
    assert_eq!(e.code(), "invalid");
    assert!(e.to_string().contains("Its members: An."), "{e}");
    assert_eq!(list_people(&s, Some("WEB")).unwrap().len(), 1);

    // The personal board still takes any name.
    let mine = create_task(
        &mut s,
        None,
        NewTask {
            assignees: vec!["Bob".into()],
            ..new("For Bob")
        },
    )
    .unwrap();
    assert_eq!(mine.assignees[0].name, "Bob");
    assert!(!list_people(&s, None).unwrap()[0].member);

    // A former member stays on the tasks they had, and can't be given new ones.
    s.conn()
        .execute(
            "UPDATE projects SET members = '[]' WHERE workspace_id = ?1",
            [&web.id],
        )
        .unwrap();
    let kept = update_task(
        &mut s,
        Some("WEB"),
        &t.id,
        TaskPatch {
            title: Some("For An, still".into()),
            assignees: Some(vec![an.clone()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(kept.assignees[0].id, an);
    assert!(create_task(
        &mut s,
        Some("WEB"),
        NewTask {
            assignees: vec![an.clone()],
            ..new("For An again")
        },
    )
    .is_err());
}
