//! A column's `done` flag (seeded, set, synced) and the due tasks of every board (the app's notification bell).

mod support;

use support::{device, FakeServer};
use workdesk_core::board::{self, DueWhen, NewTask};
use workdesk_core::projects;
use workdesk_core::sync::Role;
use workdesk_core::Store;

fn done_flags(s: &Store, project: Option<&str>) -> Vec<(String, bool)> {
    board::list_columns(s, project)
        .unwrap()
        .into_iter()
        .map(|c| (c.name, c.done))
        .collect()
}

fn only_done_is_done(flags: &[(String, bool)]) {
    assert_eq!(flags.len(), board::DEFAULT_COLUMNS.len(), "{flags:?}");
    for (name, done) in flags {
        assert_eq!(*done, name == board::DONE_COLUMN_NAME, "{name}");
    }
}

#[test]
fn the_default_done_column_is_seeded_done() {
    let dir = tempfile::tempdir().unwrap();
    // The local profile's seed.
    let local = Store::open(&dir.path().join("local.db")).unwrap();
    only_done_is_done(&done_flags(&local, None));
    // A project's seed.
    let mut account = Store::open_account(&dir.path().join("account.db"), "ws-account").unwrap();
    let p = projects::create_project(&mut account, "Website", "WEBSITE", "").unwrap();
    only_done_is_done(&done_flags(&account, Some(&p.id)));
}

#[tokio::test]
async fn the_account_seed_marks_done_and_the_flag_syncs() {
    let server = FakeServer::new();
    let mut a = device(&server);
    let b = device(&server);
    a.sync().await;
    // The account's deterministic seed (first pull of an empty account).
    only_done_is_done(&done_flags(&a.app, None));
    let done = board::resolve_column(&a.app, None, "Done").unwrap();
    assert_eq!(
        server
            .record("board_columns", &done.id)
            .unwrap()
            .data
            .unwrap()["done"],
        1
    );

    let c = board::set_column_done(&mut a.app, None, "Waiting confirm", true).unwrap();
    assert!(c.done);
    assert_eq!(
        a.count(&format!(
            "SELECT dirty FROM board_columns WHERE id = '{}'",
            c.id
        )),
        1
    );
    a.sync().await;
    b.sync().await;
    let theirs = board::resolve_column(&b.app, None, "Waiting confirm").unwrap();
    assert!(theirs.done);
    // Setting it to what it already is writes nothing.
    board::set_column_done(&mut a.app, None, "Waiting confirm", true).unwrap();
    assert_eq!(
        a.count(&format!(
            "SELECT dirty FROM board_columns WHERE id = '{}'",
            c.id
        )),
        0
    );
    // And back.
    board::set_column_done(&mut a.app, None, "Done", false).unwrap();
    a.sync().await;
    b.sync().await;
    assert!(!board::resolve_column(&b.app, None, "Done").unwrap().done);
    assert_eq!(
        board::set_column_done(&mut a.app, None, "Nope", true)
            .unwrap_err()
            .code(),
        "not_found"
    );
}

fn task(title: &str, column: &str, due: Option<&str>) -> NewTask {
    NewTask {
        title: title.into(),
        column: Some(column.into()),
        due_date: due.map(Into::into),
        ..Default::default()
    }
}

#[test]
fn due_tasks_of_every_board_in_due_date_then_board_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open_account(&dir.path().join("account.db"), "ws-account").unwrap();
    // The account's personal board before its first sync has no columns: give it two.
    board::create_column(&mut s, None, "Todo", None, None).unwrap();
    board::create_column(&mut s, None, "Shipped", None, None).unwrap();
    board::set_column_done(&mut s, None, "Shipped", true).unwrap();
    let alpha = projects::create_project(&mut s, "Alpha", "ALPHA", "").unwrap();
    let beta = projects::create_project(&mut s, "Beta", "BETA", "").unwrap();
    let (a, b) = (Some(alpha.id.as_str()), Some(beta.id.as_str()));

    board::create_task(&mut s, b, task("B overdue", "Pending", Some("2026-12-01"))).unwrap();
    board::create_task(&mut s, a, task("A tomorrow", "Pending", Some("2026-12-04"))).unwrap();
    board::create_task(
        &mut s,
        a,
        task("A today, 2nd column", "Inprocess", Some("2026-12-03")),
    )
    .unwrap();
    board::create_task(&mut s, a, task("A today", "Pending", Some("2026-12-03"))).unwrap();
    board::create_task(&mut s, None, task("P overdue", "Todo", Some("2026-12-01"))).unwrap();
    // Not listed: later than `until`, no due date, in a done column, in the trash.
    board::create_task(&mut s, a, task("A later", "Pending", Some("2026-12-10"))).unwrap();
    board::create_task(&mut s, a, task("A undated", "Pending", None)).unwrap();
    board::create_task(&mut s, a, task("A finished", "Done", Some("2026-11-01"))).unwrap();
    board::create_task(
        &mut s,
        None,
        task("P shipped", "Shipped", Some("2026-11-01")),
    )
    .unwrap();
    let trashed =
        board::create_task(&mut s, b, task("B trashed", "Pending", Some("2026-12-02"))).unwrap();
    board::delete_task(&mut s, b, &trashed.id).unwrap();

    let due = board::list_due_tasks(&s, "2026-12-03", "2026-12-04").unwrap();
    let got: Vec<(&str, DueWhen, &str)> = due
        .iter()
        .map(|t| (t.title.as_str(), t.when, t.project_name.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("P overdue", DueWhen::Overdue, "Personal"),
            ("B overdue", DueWhen::Overdue, "Beta"),
            ("A today", DueWhen::Today, "Alpha"),
            ("A today, 2nd column", DueWhen::Today, "Alpha"),
            ("A tomorrow", DueWhen::Upcoming, "Alpha"),
        ]
    );
    let first = &due[0];
    assert!(first.personal);
    assert_eq!(first.project_id, s.workspace_id());
    assert_eq!(first.role, Role::Owner);
    assert_eq!(first.column_name, "Todo");
    assert_eq!(first.due_date, "2026-12-01");
    assert_eq!(due[1].project_id, beta.id);
    assert!(!due[1].personal);
    assert_eq!(
        (due[2].column_name.as_str(), due[2].column_color.as_str()),
        ("Pending", "pencil")
    );
    let json = serde_json::to_value(&due[2]).unwrap();
    for key in [
        "id",
        "title",
        "dueDate",
        "startDate",
        "when",
        "columnId",
        "columnName",
        "columnColor",
        "projectId",
        "projectName",
        "personal",
        "role",
    ] {
        assert!(json.get(key).is_some(), "{key}: {json}");
    }
    assert_eq!(json["when"], "today");
    assert_eq!(json["role"], "owner");

    // A column marked done takes its tasks off the list.
    board::set_column_done(&mut s, a, "Pending", true).unwrap();
    let titles: Vec<String> = board::list_due_tasks(&s, "2026-12-03", "2026-12-04")
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, ["P overdue", "B overdue", "A today, 2nd column"]);

    for (today, until) in [
        ("", "2026-12-04"),
        ("2026-12-03", "tomorrow"),
        ("2026-02-30", "2026-03-01"),
    ] {
        assert_eq!(
            board::list_due_tasks(&s, today, until).unwrap_err().code(),
            "invalid",
            "{today} {until}"
        );
    }
}
