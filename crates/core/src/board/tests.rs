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
    let cols = list_columns(&s).unwrap();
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
    let types: Vec<_> = list_types(&s)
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
    assert_eq!(get_task(&s, &t.id).unwrap(), t);
    assert_eq!(get_task(&s, "fix THE login").unwrap().id, t.id);

    // Partial update: only the given fields change.
    let u = update_task(
        &mut s,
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
        create_task(&mut s, new("   ")),
        Err(Error::Invalid(_))
    ));
    let err = create_task(
        &mut s,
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
    create_task(&mut s, new("a")).unwrap();
    create_task(&mut s, new("b")).unwrap();
    create_task(
        &mut s,
        NewTask {
            title: "c".into(),
            position: Position::Bottom,
            ..Default::default()
        },
    )
    .unwrap();
    create_task(
        &mut s,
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
    let a = create_task(&mut s, new("a")).unwrap();
    let b = create_task(&mut s, new("b")).unwrap();
    let c = create_task(&mut s, new("c")).unwrap();
    assert_eq!(titles(&s, "pending"), ["c", "b", "a"]);

    // Within a column: only the moved row changes.
    let before: Vec<_> = list_tasks(&s, &TaskFilter::default()).unwrap();
    let moved = move_task(&mut s, &c.id, None, Position::After(a.id.clone())).unwrap();
    assert_eq!(titles(&s, "Pending"), ["b", "a", "c"]);
    let after: Vec<_> = list_tasks(&s, &TaskFilter::default()).unwrap();
    for t in &after {
        let old = before.iter().find(|o| o.id == t.id).unwrap();
        if t.id == moved.id {
            assert_ne!(t.sort_key, old.sort_key);
        } else {
            assert_eq!(t.sort_key, old.sort_key, "only the moved task changes");
        }
    }

    // To another column, by name, at a position.
    let m = move_task(&mut s, &b.id, Some("done"), Position::Top).unwrap();
    assert_eq!(m.column_name, "Done");
    move_task(&mut s, &a.id, Some("Done"), Position::Before(b.id.clone())).unwrap();
    assert_eq!(titles(&s, "Done"), ["a", "b"]);
    move_task(&mut s, &c.id, Some("Done"), Position::Index(99)).unwrap();
    assert_eq!(titles(&s, "Done"), ["a", "b", "c"]);
    assert!(titles(&s, "Pending").is_empty());
    let counts: Vec<_> = list_columns(&s)
        .unwrap()
        .into_iter()
        .map(|c| c.task_count)
        .collect();
    assert_eq!(counts, [0, 0, 0, 3, 0]);

    // A neighbour from another column is an error.
    let z = create_task(&mut s, new("z")).unwrap();
    assert!(move_task(&mut s, &z.id, None, Position::After(a.id.clone())).is_err());
}

#[test]
fn many_moves_to_the_same_spot_respread_keys() {
    let mut s = store();
    let first = create_task(&mut s, new("first")).unwrap();
    create_task(
        &mut s,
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
            NewTask {
                title: format!("t{i}"),
                position: Position::After(first.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let all = list_tasks(&s, &TaskFilter::default()).unwrap();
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
        NewTask {
            title: "a".into(),
            assignees: vec!["Thuỳ".into(), "an".into(), "AN".into(), " ".into()],
            ..Default::default()
        },
    )
    .unwrap();
    // "an" and "AN" are the same person; blanks are ignored.
    assert_eq!(t.assignees.len(), 2);
    let people = list_people(&s).unwrap();
    assert_eq!(people.len(), 2);

    // Reusing a name (any case) reuses the person.
    let t2 = create_task(
        &mut s,
        NewTask {
            title: "b".into(),
            assignees: vec!["THUỲ".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(t2.assignees[0].id, t.assignees[0].id);
    assert_eq!(list_people(&s).unwrap().len(), 2);

    // Filter by assignee (name or id).
    let mine = list_tasks(
        &s,
        &TaskFilter {
            assignee: Some("thuỳ".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(mine.len(), 2);
    let err = list_tasks(
        &s,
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
        NewTask {
            title: "Other bug".into(),
            task_type: Some("Bug".into()),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let f = |filter: TaskFilter| -> Vec<String> {
        list_tasks(&s, &filter)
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
    let a = create_task(&mut s, new("a")).unwrap();
    let b = create_task(&mut s, new("b")).unwrap();
    let d = delete_task(&mut s, &a.id).unwrap();
    assert!(d.deleted);
    assert_eq!(titles(&s, "Pending"), ["b"]);
    assert_eq!(list_trash(&s).unwrap().len(), 1);
    // Still readable by id.
    assert!(get_task(&s, &a.id).unwrap().deleted);
    // Moving a trashed task is refused.
    assert!(move_task(&mut s, &a.id, Some("Done"), Position::Top).is_err());

    let r = restore_task(&mut s, &a.id).unwrap();
    assert!(!r.deleted);
    assert_eq!(titles(&s, "Pending"), ["a", "b"]);
    assert!(list_trash(&s).unwrap().is_empty());

    // Purge only works from the trash.
    assert!(purge_task(&mut s, &b.id).is_err());
    delete_task(&mut s, &b.id).unwrap();
    purge_task(&mut s, &b.id).unwrap();
    assert!(matches!(get_task(&s, &b.id), Err(Error::NotFound { .. })));

    delete_task(&mut s, &a.id).unwrap();
    assert_eq!(empty_trash(&mut s).unwrap(), 1);
    assert!(list_tasks(&s, &TaskFilter::default()).unwrap().is_empty());
}

#[test]
fn restoring_into_a_deleted_column_falls_back_to_pending() {
    let mut s = store();
    let t = create_task(
        &mut s,
        NewTask {
            title: "a".into(),
            column: Some("Blocking".into()),
            ..Default::default()
        },
    )
    .unwrap();
    delete_task(&mut s, &t.id).unwrap();
    delete_column(&mut s, "Blocking", None).unwrap();
    let r = restore_task(&mut s, &t.id).unwrap();
    assert_eq!(r.column_name, "Pending");
}

#[test]
fn column_management() {
    let mut s = store();
    let c = create_column(&mut s, " Review ", Some("orange"), None).unwrap();
    assert_eq!(c.name, "Review");
    assert_eq!(list_columns(&s).unwrap().last().unwrap().name, "Review");
    assert!(create_column(&mut s, "review", None, None).is_err());
    assert!(create_column(&mut s, "x", Some("purple"), None).is_err());

    let r = rename_column(&mut s, "review", "Code review").unwrap();
    assert_eq!(r.id, c.id);
    assert!(rename_column(&mut s, &c.id, "done").is_err());
    // Renaming to itself (other case) is fine.
    rename_column(&mut s, &c.id, "CODE review").unwrap();

    move_column(&mut s, &c.id, Position::Index(1)).unwrap();
    let names: Vec<_> = list_columns(&s)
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
    set_column_color(&mut s, &c.id, "Blue").unwrap();
    assert_eq!(resolve_column(&s, &c.id).unwrap().color, "blue");

    // Deleting a column with tasks needs a target.
    create_task(
        &mut s,
        NewTask {
            title: "in review".into(),
            column: Some(c.id.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    let err = delete_column(&mut s, &c.id, None).unwrap_err();
    assert!(matches!(err, Error::ColumnNotEmpty { count: 1, .. }));
    assert!(err.to_string().contains("one of: Pending, Inprocess"));
    assert!(delete_column(&mut s, &c.id, Some(&c.id)).is_err());
    create_task(
        &mut s,
        NewTask {
            title: "already done".into(),
            column: Some("Done".into()),
            ..Default::default()
        },
    )
    .unwrap();
    delete_column(&mut s, &c.id, Some("done")).unwrap();
    assert_eq!(titles(&s, "Done"), ["already done", "in review"]);
    assert_eq!(list_columns(&s).unwrap().len(), 5);

    // Empty columns delete without a target; the last one can't be deleted.
    for name in ["Inprocess", "Waiting confirm", "Blocking", "Pending"] {
        delete_column(&mut s, name, None).unwrap();
    }
    assert!(delete_column(&mut s, "Done", Some("Done")).is_err());
    assert!(delete_column(&mut s, "Done", None).is_err());
    // Without "Pending", new tasks go to the first column.
    assert_eq!(create_task(&mut s, new("n")).unwrap().column_name, "Done");
}

#[test]
fn type_management() {
    let mut s = store();
    let t = create_type(&mut s, "Chore", None).unwrap();
    assert_eq!(list_types(&s).unwrap().last().unwrap().id, t.id);
    assert!(create_type(&mut s, "bug", None).is_err());
    let u = update_type(&mut s, "chore", Some("Housekeeping"), Some("orange")).unwrap();
    assert_eq!(
        (u.name.as_str(), u.color.as_str()),
        ("Housekeeping", "orange")
    );

    let task = create_task(
        &mut s,
        NewTask {
            title: "sweep".into(),
            task_type: Some("housekeeping".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(task.type_name.as_deref(), Some("Housekeeping"));
    assert_eq!(delete_type(&mut s, &u.id).unwrap(), 1);
    let task = get_task(&s, &task.id).unwrap();
    assert_eq!((task.type_id, task.type_name), (None, None));
    assert_eq!(list_types(&s).unwrap().len(), 4);
}

#[test]
fn ambiguous_titles_ask_for_an_id() {
    let mut s = store();
    create_task(&mut s, new("Call An")).unwrap();
    create_task(&mut s, new("call an")).unwrap();
    let err = get_task(&s, "Call An").unwrap_err();
    assert!(matches!(err, Error::Ambiguous { .. }));
    assert!(err.to_string().contains("Use the id instead"));
}

#[test]
fn source_suggestions_are_distinct_and_recent_first() {
    let mut s = store();
    for src in ["Slack", "Email khách A", "Slack", ""] {
        create_task(
            &mut s,
            NewTask {
                title: "t".into(),
                source: src.into(),
                ..Default::default()
            },
        )
        .unwrap();
    }
    let sources = list_sources(&s, 10).unwrap();
    assert_eq!(sources.len(), 2);
    assert!(sources.contains(&"Slack".to_string()));
}

#[test]
fn a_move_between_two_tasks_with_the_same_key_respreads_the_column() {
    // Sync can leave two neighbours with equal keys (two devices moved tasks to the same place offline).
    let mut s = store();
    let a = create_task(&mut s, new("A")).unwrap();
    let b = create_task(&mut s, new("B")).unwrap();
    let c = create_task(&mut s, new("C")).unwrap();
    s.conn()
        .execute(
            "UPDATE board_tasks SET sort_key = 'V' WHERE id IN (?1, ?2)",
            [&a.id, &b.id],
        )
        .unwrap();
    // A and B now share a key (A first: ties break by id); drop C between them.
    move_task(&mut s, &c.id, None, Position::After(a.id.clone())).unwrap();
    assert_eq!(titles(&s, "Pending"), ["A", "C", "B"]);
    let keys: Vec<String> = list_tasks(&s, &TaskFilter::default())
        .unwrap()
        .into_iter()
        .map(|t| t.sort_key)
        .collect();
    let mut sorted = keys.clone();
    sorted.dedup();
    assert_eq!(sorted.len(), 3, "keys are distinct again: {keys:?}");
}
