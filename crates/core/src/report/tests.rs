use serde_json::json;

use super::*;
use crate::board::{
    add_task_update, create_field, create_task, delete_task, move_task, restore_task,
    set_field_value, update_task, FieldKind, NewTask, NewTaskUpdate, Position, TaskPatch,
};
use crate::{now_ms, Store};

const MIN: i64 = 60_000;

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn task(s: &mut Store, title: &str) -> String {
    create_task(
        s,
        None,
        NewTask {
            title: title.into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

/// Makes the task `id` look created `ms` ago, with every field last set then (as a task made earlier would be).
fn age(s: &Store, id: &str, ms: i64) {
    let at = now_ms() - ms;
    let hlc = format!("{at:015}-00000");
    s.conn()
        .execute(
            "UPDATE board_tasks SET created_at = ?2, updated_at = ?2, hlc = ?3, field_hlcs = '' WHERE id = ?1",
            params![id, at, hlc],
        )
        .unwrap();
}

/// The last half hour and the next one.
fn now_query() -> ActivityQuery {
    let now = now_ms();
    ActivityQuery {
        from: now - 30 * MIN,
        to: now + 30 * MIN,
        ..Default::default()
    }
}

fn kinds(t: &TaskActivity) -> Vec<&'static str> {
    t.events
        .iter()
        .map(|e| match e {
            ActivityEvent::Created { .. } => "created",
            ActivityEvent::Moved { .. } => "moved",
            ActivityEvent::Update { .. } => "update",
            ActivityEvent::Edited { .. } => "edited",
            ActivityEvent::Trashed { .. } => "trashed",
            ActivityEvent::Restored { .. } => "restored",
        })
        .collect()
}

fn find<'a>(a: &'a Activity, title: &str) -> Option<&'a TaskActivity> {
    a.boards
        .iter()
        .flat_map(|b| &b.tasks)
        .find(|t| t.title == title)
}

#[test]
fn a_day_of_work_on_an_older_task_and_a_new_one() {
    let mut s = store();
    let old = task(&mut s, "Old task");
    age(&s, &old, 2 * DAY_MS);
    let untouched = task(&mut s, "Untouched");
    age(&s, &untouched, 2 * DAY_MS);

    move_task(&mut s, None, &old, Some("Inprocess"), Position::Top).unwrap();
    add_task_update(
        &mut s,
        None,
        &old,
        NewTaskUpdate {
            text: "Called the client".into(),
            ..Default::default()
        },
    )
    .unwrap();
    update_task(
        &mut s,
        None,
        &old,
        TaskPatch {
            description: Some("Details".into()),
            due_date: Some("2026-12-31".into()),
            ..Default::default()
        },
    )
    .unwrap();
    move_task(&mut s, None, &old, Some("Done"), Position::Top).unwrap();
    task(&mut s, "New task");

    let a = activity(&s, &now_query()).unwrap();
    assert_eq!(a.boards.len(), 1);
    assert_eq!(a.boards[0].tasks.len(), 2, "the untouched task is left out");
    assert_eq!(
        a.summary,
        ActivitySummary {
            tasks: 2,
            done: 1,
            created: 1,
            updates: 1,
            moves: 2
        }
    );
    assert!(find(&a, "Untouched").is_none());

    let new = find(&a, "New task").unwrap();
    assert_eq!(
        kinds(new),
        ["created"],
        "creating a task is not an edit too"
    );

    let old = find(&a, "Old task").unwrap();
    assert_eq!(old.column_name, "Done");
    assert!(old.column_done);
    assert!(!kinds(old).contains(&"created"));
    let moves: Vec<(&str, &str, bool)> = old
        .events
        .iter()
        .filter_map(|e| match e {
            ActivityEvent::Moved { from, to, done, .. } => {
                Some((from.as_str(), to.as_str(), *done))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        moves,
        [("Pending", "Inprocess", false), ("Inprocess", "Done", true)]
    );
    assert!(old
        .events
        .iter()
        .any(|e| matches!(e, ActivityEvent::Update { text, .. } if text == "Called the client")));
    let edited: Vec<&String> = old
        .events
        .iter()
        .flat_map(|e| match e {
            ActivityEvent::Edited { fields, .. } => fields.iter().collect(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(edited, ["description", "dueDate"], "moves are not edits");
    assert!(
        old.events.windows(2).all(|w| w[0].at() <= w[1].at()),
        "oldest first"
    );
}

#[test]
fn only_the_range_counts() {
    let mut s = store();
    let t = task(&mut s, "Task");
    age(&s, &t, 3 * DAY_MS);
    add_task_update(
        &mut s,
        None,
        &t,
        NewTaskUpdate {
            at: Some(now_ms() - 2 * DAY_MS),
            text: "Two days ago".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let a = activity(&s, &now_query()).unwrap();
    // Writing the update is not an edit of the task: only the update's own time counts.
    assert!(a.boards.is_empty(), "{a:?}");

    let now = now_ms();
    let earlier = activity(
        &s,
        &ActivityQuery {
            from: now - 2 * DAY_MS - HOUR_MS,
            to: now - 2 * DAY_MS + HOUR_MS,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(kinds(find(&earlier, "Task").unwrap()), ["update"]);
}

#[test]
fn the_range_is_checked() {
    let s = store();
    let now = now_ms();
    let empty = activity(
        &s,
        &ActivityQuery {
            from: now,
            to: now,
            ..Default::default()
        },
    );
    assert!(matches!(empty, Err(Error::Invalid(m)) if m.contains("after its start")));
    let long = activity(
        &s,
        &ActivityQuery {
            from: now - 400 * DAY_MS,
            to: now,
            ..Default::default()
        },
    );
    assert!(matches!(long, Err(Error::Invalid(m)) if m.contains("at most 366 days")));
    // A year of local days (with a clock change) is fine.
    activity(
        &s,
        &ActivityQuery {
            from: now - MAX_SPAN_DAYS * DAY_MS - HOUR_MS,
            to: now,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn trash_and_back() {
    let mut s = store();
    let gone = task(&mut s, "Gone");
    age(&s, &gone, DAY_MS);
    let back = task(&mut s, "Back");
    age(&s, &back, DAY_MS);
    delete_task(&mut s, None, &gone).unwrap();
    delete_task(&mut s, None, &back).unwrap();
    restore_task(&mut s, None, &back).unwrap();

    let a = activity(&s, &now_query()).unwrap();
    let gone = find(&a, "Gone").unwrap();
    assert!(gone.deleted);
    assert_eq!(kinds(gone), ["trashed"]);
    let back = find(&a, "Back").unwrap();
    assert!(!back.deleted);
    assert!(kinds(back).contains(&"restored"), "{:?}", kinds(back));
    assert!(!kinds(back).contains(&"trashed"));
}

#[test]
fn custom_field_values_are_edits() {
    let mut s = store();
    create_field(&mut s, None, "Points", FieldKind::Number, Vec::new()).unwrap();
    let t = task(&mut s, "Task");
    age(&s, &t, DAY_MS);
    set_field_value(&mut s, None, &t, "Points", json!(5)).unwrap();

    let a = activity(&s, &now_query()).unwrap();
    let t = find(&a, "Task").unwrap();
    assert_eq!(
        t.events,
        [ActivityEvent::Edited {
            at: t.events[0].at(),
            fields: Vec::new(),
            custom_fields: vec!["Points".into()],
        }]
    );
}

#[test]
fn filtered_by_author() {
    let mut s = store();
    s.set_author("Claude");
    let from_mail = task(&mut s, "From an email");
    s.set_author("");
    let mine = task(&mut s, "Mine");
    age(&s, &mine, DAY_MS);
    add_task_update(
        &mut s,
        None,
        &mine,
        NewTaskUpdate {
            text: "Done my part".into(),
            ..Default::default()
        },
    )
    .unwrap();
    update_task(
        &mut s,
        None,
        &mine,
        TaskPatch {
            title: Some("Mine, renamed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let _ = from_mail;

    let all = activity(&s, &now_query()).unwrap();
    assert_eq!(all.me, "", "the local profile writes no author");
    assert_eq!(all.authors, ["", "Claude"], "me first");
    assert_eq!(all.unattributed_hidden, 0);

    let claude = activity(
        &s,
        &ActivityQuery {
            author: Some("claude".into()),
            ..now_query()
        },
    )
    .unwrap();
    assert_eq!(claude.boards[0].tasks.len(), 1);
    assert_eq!(kinds(find(&claude, "From an email").unwrap()), ["created"]);
    assert_eq!(
        claude.authors,
        ["", "Claude"],
        "authors come before the filter"
    );
    assert_eq!(claude.unattributed_hidden, 1, "the rename has no author");

    let me = activity(
        &s,
        &ActivityQuery {
            author: Some(String::new()),
            ..now_query()
        },
    )
    .unwrap();
    assert_eq!(kinds(find(&me, "Mine, renamed").unwrap()), ["update"]);
    assert!(find(&me, "From an email").is_none());
}

#[test]
fn boards_can_be_chosen() {
    // Projects live in account databases; an account's personal board gets its columns with the first sync.
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open_account(
        &dir.path().join("a.db"),
        "0190a5d0-0000-7000-8000-000000000001",
    )
    .unwrap();
    crate::board::create_column(&mut s, None, "Pending", None, Some(Position::Bottom)).unwrap();
    task(&mut s, "Personal task");
    crate::projects::create_project(&mut s, "Website", "WEB", "").unwrap();
    let web = create_task(
        &mut s,
        Some("WEB"),
        NewTask {
            title: "Web task".into(),
            ..Default::default()
        },
    )
    .unwrap();

    let all = activity(&s, &now_query()).unwrap();
    let names: Vec<&str> = all.boards.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names.len(), 2);
    assert_eq!(names[1], "Website", "the personal board first");

    let only = activity(
        &s,
        &ActivityQuery {
            projects: vec!["website".into()],
            ..now_query()
        },
    )
    .unwrap();
    assert_eq!(only.boards.len(), 1);
    assert_eq!(only.boards[0].code, "WEB");
    assert_eq!(only.boards[0].tasks[0].code, web.code);
    assert!(web.code.starts_with("WEB-"));

    let unknown = activity(
        &s,
        &ActivityQuery {
            projects: vec!["Nope".into()],
            ..now_query()
        },
    );
    assert!(matches!(unknown, Err(Error::NotFound { .. })));
}

#[test]
fn edits_close_together_read_as_one() {
    let at = 1_000_000;
    let edit = |at: i64, f: &str| ActivityEvent::Edited {
        at,
        fields: vec![f.into()],
        custom_fields: Vec::new(),
    };
    let merged = merge_edits(vec![
        edit(at, "dueDate"),
        edit(at + MIN, "title"),
        ActivityEvent::Trashed { at: at + MIN },
        edit(at + 2 * MIN, "title"),
        edit(at + 10 * MIN, "priority"),
    ]);
    assert_eq!(
        merged,
        [
            ActivityEvent::Edited {
                at: at + MIN,
                fields: vec!["title".into(), "dueDate".into()],
                custom_fields: Vec::new(),
            },
            ActivityEvent::Trashed { at: at + MIN },
            edit(at + 2 * MIN, "title"),
            edit(at + 10 * MIN, "priority"),
        ]
    );
}

#[test]
fn local_days_cover_whole_days() {
    let (from, to) = local_days("2026-03-14", "2026-03-14").unwrap();
    assert!((23 * HOUR_MS..=25 * HOUR_MS).contains(&(to - from)));
    let (week_from, week_to) = local_days("2026-03-09", "2026-03-15").unwrap();
    assert!(week_from < from && week_to > to);
    assert!(local_days("2026-03-15", "2026-03-14")
        .unwrap_err()
        .to_string()
        .contains("before the first day"));
    assert!(local_days("14/03/2026", "2026-03-14")
        .unwrap_err()
        .to_string()
        .contains("YYYY-MM-DD"));
    assert_eq!(local_today().len(), 10);
    let t = local_time(from);
    assert!(t.starts_with("2026-03-14T00:00:00"), "{t}");
}

#[test]
fn the_ui_gets_camel_case_events_tagged_by_kind() {
    let edited = ActivityEvent::Edited {
        at: 5,
        fields: vec!["dueDate".into()],
        custom_fields: vec!["Points".into()],
    };
    assert_eq!(
        serde_json::to_value(&edited).unwrap(),
        json!({ "kind": "edited", "at": 5, "fields": ["dueDate"], "customFields": ["Points"] })
    );
    let moved = ActivityEvent::Moved {
        at: 1,
        author: "Claude".into(),
        from: "Pending".into(),
        to: "Done".into(),
        done: true,
    };
    assert_eq!(
        serde_json::to_value(&moved).unwrap(),
        json!({ "kind": "moved", "at": 1, "author": "Claude", "from": "Pending", "to": "Done", "done": true })
    );
    let a = activity(&store(), &now_query()).unwrap();
    let v = serde_json::to_value(&a).unwrap();
    for key in [
        "from",
        "to",
        "me",
        "authors",
        "unattributedHidden",
        "summary",
        "boards",
    ] {
        assert!(v.get(key).is_some(), "{key} missing: {v}");
    }
}
