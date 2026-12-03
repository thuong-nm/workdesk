//! Claude's writes through the real MCP server process reach the user's other machines, and the other machines'
//! changes reach Claude.

use serde_json::json;
use workdesk_core::board::{self, TaskPatch};
use workdesk_core::Store;

use crate::support::{assert_converged, two_machines, Cloud, GoogleUser, Mcp};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_created_through_the_mcp_server_reaches_the_other_machine() {
    let Some(cloud) = Cloud::start().await else {
        return;
    };
    let (a, mut b) = two_machines(&cloud, &GoogleUser::new("ada")).await;

    // Claude creates a task through the MCP server running next to A's app.
    let mut mcp = Mcp::start(&a);
    let created = mcp.call(
        "board_create_task",
        json!({
            "title": "Created by Claude",
            "column": "inprocess",
            "type": "bug",
            "description": "Written through **MCP**",
            "assignees": ["Chi", "An"],
        }),
    );
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["column"]["name"], "Inprocess");

    // It went into the signed-in account's database (the app sees it), not into the local profile.
    let on_a = a.task(&id);
    assert_eq!(on_a.title, "Created by Claude");
    assert!(
        a.pending() > 0,
        "the MCP server's write is stamped for sync"
    );
    let local = Store::open(&a.local_db()).unwrap();
    assert!(board::get_task(&local, None, &id).is_err());
    drop(local);

    a.sync().await;
    b.sync().await;
    let on_b = b.task(&id);
    assert_eq!(on_b, a.task(&id));
    assert_eq!(on_b.column_name, "Inprocess");
    assert_eq!(on_b.type_name.as_deref(), Some("Bug"));
    assert_eq!(on_b.description, "Written through **MCP**");
    assert_eq!(
        on_b.assignees
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["Chi", "An"]
    );
    assert_converged(&a, &b);

    // B edits it; after A syncs, Claude reads B's version.
    board::update_task(
        b.store(),
        None,
        &id,
        TaskPatch {
            title: Some("Checked on B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    b.sync().await;
    a.sync().await;
    let got = mcp.call("board_get_task", json!({ "task": id }));
    assert_eq!(got["title"], "Checked on B");

    // Claude moves it; B follows.
    mcp.call("board_move_task", json!({ "task": id, "column": "Done" }));
    a.sync().await;
    b.sync().await;
    assert_eq!(b.task(&id).column_name, "Done");
    assert_converged(&a, &b);

    let log = mcp.finish();
    let account_dir = a.account_db().parent().unwrap().display().to_string();
    assert!(
        log.contains(&account_dir),
        "the MCP server used the account database:\n{log}"
    );
}
