//! End-to-end: runs the real `workdesk-mcp` binary on a temporary database and speaks newline-delimited
//! JSON-RPC to it over stdin/stdout, the way an AI app (Claude Code, Cursor, …) does.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// How long any single response may take before the test fails instead of hanging.
const TIMEOUT: Duration = Duration::from_secs(20);
/// A protocol version with the `initialize` handshake (rmcp's `ProtocolVersion::LATEST_WITH_INITIALIZE`).
const PROTOCOL_VERSION: &str = "2025-11-25";

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    stderr: thread::JoinHandle<String>,
    next_id: u64,
    dir: tempfile::TempDir,
}

impl Server {
    /// Starts the server on a temporary data folder (`WORKDESK_DB=<dir>/workdesk.db`).
    fn start() -> Server {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_workdesk-mcp"))
            .env("WORKDESK_DB", dir.path().join("workdesk.db"))
            .env("RUST_LOG", "debug")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start workdesk-mcp");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut stderr = child.stderr.take().unwrap();
        let stderr = thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        Server {
            stdin: child.stdin.take(),
            child,
            lines,
            stderr,
            next_id: 1,
            dir,
        }
    }

    /// The data folder.
    fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// `initialize` + `notifications/initialized`, as Claude Code.
    fn handshake(&mut self) {
        self.handshake_as(json!({ "name": "claude-code", "version": "0" }));
    }

    /// `initialize` + `notifications/initialized`, as the app described by `client_info`.
    fn handshake_as(&mut self, client_info: Value) {
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": client_info
            }),
        );
        self.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
    }

    /// The next stdout line; every one must be a JSON-RPC 2.0 message.
    fn read_message(&self) -> Value {
        let line = self
            .lines
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|e| panic!("no message from the server within {TIMEOUT:?}: {e}"));
        let message: Value = serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {line}"));
        assert_eq!(message["jsonrpc"], "2.0", "not JSON-RPC: {line}");
        message
    }

    /// Sends a request and returns its `result` (panics on a JSON-RPC error).
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let message = self.read_message();
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{method} failed: {message}");
                return message["result"].clone();
            }
            // A notification or a server request: allowed, but must be valid JSON-RPC (checked above).
        }
    }

    /// Calls a tool; returns (is_error, text of the first content block).
    fn call(&mut self, tool: &str, arguments: Value) -> (bool, String) {
        let result = self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        );
        let is_error = result["isError"].as_bool().unwrap_or(false);
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool}: no text content: {result}"))
            .to_string();
        (is_error, text)
    }

    /// Calls a tool that must succeed and parses its JSON text.
    fn call_ok(&mut self, tool: &str, arguments: Value) -> Value {
        let (is_error, text) = self.call(tool, arguments);
        assert!(!is_error, "{tool} failed: {text}");
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{tool}: not JSON ({e}): {text}"))
    }

    /// Closes stdin and waits for a clean exit; returns stderr.
    fn finish(mut self) -> String {
        drop(self.stdin.take());
        let started = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if started.elapsed() > TIMEOUT {
                let _ = self.child.kill();
                panic!("the server did not exit after stdin closed");
            }
            thread::sleep(Duration::from_millis(20));
        };
        // Nothing but JSON-RPC may follow on stdout either.
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
            let v: Value = serde_json::from_str(&line).expect("trailing stdout line is not JSON");
            assert_eq!(v["jsonrpc"], "2.0");
        }
        let stderr = self.stderr.join().unwrap();
        assert!(status.success(), "exit status {status}; stderr:\n{stderr}");
        stderr
    }
}

const EXPECTED_TOOLS: &[&str] = &[
    "board_list_columns",
    "board_list_tasks",
    "board_get_task",
    "board_create_task",
    "board_update_task",
    "board_move_task",
    "board_delete_task",
    "board_restore_task",
    "board_list_trash",
    "board_purge_task",
    "board_empty_trash",
    "board_create_column",
    "board_rename_column",
    "board_move_column",
    "board_set_column_color",
    "board_set_column_done",
    "board_delete_column",
    "board_list_types",
    "board_create_type",
    "board_update_type",
    "board_delete_type",
    "board_list_people",
    "board_list_due",
    "board_list_projects",
    "board_create_project",
    "board_list_task_updates",
    "board_add_task_update",
    "board_list_fields",
    "board_create_field",
    "board_set_field_value",
    "notes_list",
    "notes_get",
    "notes_create",
    "notes_update",
    "notes_delete",
    "notes_restore",
    "notes_list_trash",
    "drawings_list",
    "drawings_get",
    "drawings_create",
    "drawings_update",
    "drawings_diagram",
    "drawings_draw",
    "drawings_edit",
    "drawings_erase",
    "drawings_delete",
    "drawings_restore",
    "drawings_list_trash",
    "report_activity",
];

#[test]
fn speaks_mcp_over_stdio() {
    let mut server = Server::start();

    // Handshake.
    let init = server.request(
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "stdio-test", "version": "0" }
        }),
    );
    assert_eq!(init["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(init["serverInfo"]["name"], "workdesk");
    assert!(init["capabilities"]["tools"].is_object(), "{init}");
    assert!(init["instructions"].as_str().unwrap().contains("Pending"));
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // Tools.
    let list = server.request("tools/list", json!({}));
    let tools = list["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in EXPECTED_TOOLS {
        assert!(
            names.contains(expected),
            "{expected} missing from {names:?}"
        );
    }
    assert_eq!(names.len(), EXPECTED_TOOLS.len(), "{names:?}");
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        assert!(
            name.starts_with("board_")
                || name.starts_with("notes_")
                || name.starts_with("drawings_")
                || name.starts_with("report_"),
            "{name} lacks a module prefix (board_, notes_, drawings_, report_)"
        );
        let description = tool["description"].as_str().unwrap_or_default();
        assert!(description.len() > 40, "{name} has no real description");
        assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
    }
    let create = tools
        .iter()
        .find(|t| t["name"] == "board_create_task")
        .unwrap();
    assert_eq!(create["inputSchema"]["required"], json!(["title"]));
    assert!(create["inputSchema"]["properties"]["column"]["description"]
        .as_str()
        .unwrap()
        .contains("Pending"));
    // Every board tool but the project ones takes an optional `project`.
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        if !name.starts_with("board_") || name.ends_with("_project") || name.ends_with("_projects")
        {
            continue;
        }
        let project = &tool["inputSchema"]["properties"]["project"];
        assert!(
            project["description"]
                .as_str()
                .is_some_and(|d| d.contains("board_list_projects")),
            "{name}: {tool}"
        );
        let required = tool["inputSchema"]["required"].as_array();
        assert!(
            !required.is_some_and(|r| r.contains(&json!("project"))),
            "{name}"
        );
    }

    // Create → move by name → list by (lower-case) column name.
    let task = server.call_ok(
        "board_create_task",
        json!({
            "title": "Write the MCP tests",
            "type": "feature",
            "description": "## Steps\n- spawn the binary\n- talk JSON-RPC",
            "assignees": ["An"],
        }),
    );
    let id = task["id"].as_str().unwrap().to_string();
    assert_eq!(task["column"]["name"], "Pending");
    assert_eq!(task["type"]["name"], "Feature");
    assert_eq!(task["assignees"][0]["name"], "An");
    assert_eq!(task["position"], 1);
    assert_eq!(
        task["code"], "#00001",
        "the personal board has no code (D119)"
    );
    assert_eq!(
        task["created_by"], "stdio-test",
        "a task is credited to the app named at the handshake (D111, D122)"
    );

    // A task is found by its code; its source detail is kept and returned whole (D120).
    let detailed = server.call_ok(
        "board_update_task",
        json!({ "task": "#1", "source_detail": "## Ticket\nFrom the tracker." }),
    );
    assert_eq!(detailed["id"], id.as_str());
    let got = server.call_ok("board_get_task", json!({ "task": "#00001" }));
    assert_eq!(got["source_detail"], "## Ticket\nFrom the tracker.");

    let moved = server.call_ok("board_move_task", json!({ "task": id, "column": "Done" }));
    assert_eq!(moved["task"]["column"]["name"], "Done");
    assert_eq!(moved["moved_from"]["name"], "Pending");

    let listed = server.call_ok("board_list_tasks", json!({ "column": "done" }));
    assert_eq!(listed["matched"], 1);
    let first = &listed["tasks"][0];
    assert_eq!(first["id"], id.as_str());
    assert_eq!(first["column"]["name"], "Done");
    assert!(first["column"]["id"].is_string());
    assert!(
        first.get("description").is_none(),
        "lists carry a preview only"
    );
    assert!(first["description_preview"]
        .as_str()
        .unwrap()
        .starts_with("## Steps"));

    // Search ignores case and word order.
    let found = server.call_ok("board_list_tasks", json!({ "query": "TESTS mcp" }));
    assert_eq!(found["matched"], 1);

    // Errors are tool results with a readable fix, not protocol errors.
    let (is_error, text) = server.call(
        "board_create_task",
        json!({ "title": "Nowhere", "column": "Doing" }),
    );
    assert!(is_error);
    assert!(
        text.contains("Valid columns: Pending, Inprocess, Waiting confirm, Done, Blocking"),
        "{text}"
    );
    let (is_error, text) = server.call(
        "board_move_task",
        json!({ "task": id, "position": "middle" }),
    );
    assert!(is_error);
    assert!(text.contains("\"top\", \"bottom\""), "{text}");
    let (is_error, text) = server.call("board_get_task", json!({ "task": "No such task" }));
    assert!(is_error);
    assert!(text.contains("board_list_tasks"), "{text}");
    let (is_error, text) = server.call("board_create_task", json!({ "column": "Done" }));
    assert!(is_error, "missing title must be a tool error: {text}");
    assert!(text.contains("title"), "{text}");

    // Trash round trip by title.
    server.call_ok(
        "board_delete_task",
        json!({ "task": "write the mcp tests" }),
    );
    let trash = server.call_ok("board_list_trash", json!({}));
    assert_eq!(trash["count"], 1);
    let restored = server.call_ok(
        "board_restore_task",
        json!({ "task": "Write the MCP tests" }),
    );
    assert_eq!(restored["restored"]["column"]["name"], "Done");

    let stderr = server.finish();
    assert!(
        stderr.contains("Workdesk MCP server"),
        "logs go to stderr:\n{stderr}"
    );
}

#[test]
fn notes_tools_over_stdio() {
    let mut server = Server::start();
    let init = server.request(
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "stdio-test", "version": "0" }
        }),
    );
    let instructions = init["instructions"].as_str().unwrap();
    assert!(instructions.contains("notes_list"), "{instructions}");
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let list = server.request("tools/list", json!({}));
    let create = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "notes_create")
        .unwrap()
        .clone();
    assert_eq!(create["inputSchema"]["required"], json!(["title"]));

    // Create, with Markdown and a CRLF that is stored as LF.
    let n = server.call_ok(
        "notes_create",
        json!({ "title": "Call with Đặng\nThuỳ", "body": "# Agenda\r\n- prices" }),
    );
    let id = n["id"].as_str().unwrap().to_string();
    assert_eq!(n["title"], "Call with Đặng Thuỳ");
    assert_eq!(n["body"], "# Agenda\n- prices");
    assert_eq!(n["pinned"], false);
    assert_eq!(n["in_trash"], false);
    assert!(n["updated_at"].as_str().unwrap().ends_with('Z'));
    server.call_ok(
        "notes_create",
        json!({ "title": "Groceries", "body": "eggs ".repeat(40), "pinned": true }),
    );

    // List: pinned first, snippets only; search ignores accents and case.
    let listed = server.call_ok("notes_list", json!({}));
    assert_eq!(listed["matched"], 2);
    assert_eq!(listed["notes"][0]["title"], "Groceries");
    assert_eq!(listed["notes"][0]["pinned"], true);
    assert_eq!(listed["notes"][0]["snippet_truncated"], true);
    assert!(
        listed["notes"][0]["snippet"]
            .as_str()
            .unwrap()
            .chars()
            .count()
            <= 121
    );
    assert!(
        listed["notes"][0].get("body").is_none(),
        "lists carry a snippet only"
    );
    let found = server.call_ok("notes_list", json!({ "query": "DANG prices" }));
    assert_eq!(found["matched"], 1);
    assert_eq!(found["notes"][0]["id"], id.as_str());
    let one = server.call_ok("notes_list", json!({ "limit": 1 }));
    assert_eq!(
        (one["returned"].clone(), one["omitted"].clone()),
        (json!(1), json!(1))
    );
    assert!(one["note"].as_str().unwrap().contains("1 more note"));

    // Get by (case-insensitive) title.
    let got = server.call_ok("notes_get", json!({ "note": "call with đặng thuỳ" }));
    assert_eq!(got["id"], id.as_str());
    assert_eq!(got["body"], "# Agenda\n- prices");

    // Append adds a paragraph; body replaces; both at once is an error.
    let up = server.call_ok(
        "notes_update",
        json!({ "note": id, "append": "- dates\n", "pinned": true }),
    );
    assert_eq!(up["body"], "# Agenda\n- prices\n\n- dates\n");
    assert_eq!(up["pinned"], true);
    let up = server.call_ok(
        "notes_update",
        json!({ "note": id, "title": "Call notes", "body": "Done." }),
    );
    assert_eq!(
        (up["title"].clone(), up["body"].clone()),
        (json!("Call notes"), json!("Done."))
    );
    let (is_error, text) = server.call(
        "notes_update",
        json!({ "note": id, "body": "x", "append": "y" }),
    );
    assert!(is_error);
    assert!(text.contains("not both"), "{text}");
    let (is_error, text) = server.call("notes_update", json!({ "note": id }));
    assert!(is_error);
    assert!(text.contains("Nothing to change"), "{text}");
    let (is_error, text) = server.call("notes_update", json!({ "note": id, "title": " " }));
    assert!(is_error);
    assert!(text.contains("needs a title"), "{text}");
    let (is_error, text) = server.call("notes_get", json!({ "note": "No such note" }));
    assert!(is_error);
    assert!(text.contains("notes_list"), "{text}");

    // Trash round trip by title.
    let gone = server.call_ok("notes_delete", json!({ "note": "call notes" }));
    assert_eq!(gone["moved_to_trash"]["id"], id.as_str());
    assert_eq!(server.call_ok("notes_list", json!({}))["matched"], 1);
    let trash = server.call_ok("notes_list_trash", json!({}));
    assert_eq!(trash["count"], 1);
    let in_trash = server.call_ok("notes_get", json!({ "note": "Call notes" }));
    assert_eq!(in_trash["in_trash"], true);
    let restored = server.call_ok("notes_restore", json!({ "note": "Call notes" }));
    assert_eq!(restored["restored"]["id"], id.as_str());
    assert_eq!(server.call_ok("notes_list", json!({}))["matched"], 2);

    // The app's database holds what the AI app wrote.
    let path = server.dir().join("workdesk.db");
    let store = workdesk_core::Store::open(&path).unwrap();
    let note = workdesk_core::notes::get_note(&store, &id).unwrap();
    assert_eq!(
        (note.title.as_str(), note.body.as_str()),
        ("Call notes", "Done.")
    );
    drop(store);
    server.finish();
}

#[test]
fn drawings_tools_over_stdio() {
    let mut server = Server::start();
    let init = server.request(
        "initialize",
        json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "stdio-test", "version": "0" }
        }),
    );
    let instructions = init["instructions"].as_str().unwrap();
    assert!(instructions.contains("drawings_get"), "{instructions}");
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let list = server.request("tools/list", json!({}));
    let tool = |name: &str| {
        list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("{name} missing"))
            .clone()
    };
    let diagram_tool = tool("drawings_diagram");
    assert!(diagram_tool["description"]
        .as_str()
        .unwrap()
        .contains("ink (default), pencil, blue"));
    let required = diagram_tool["inputSchema"]["required"].as_array().unwrap();
    assert!(required.contains(&json!("drawing")) && required.contains(&json!("nodes")));
    for name in ["drawings_get", "drawings_draw", "drawings_edit"] {
        let description = tool(name)["description"].as_str().unwrap().to_string();
        assert!(
            description.contains("DOWNWARD") || description.contains("downward"),
            "{name}"
        );
    }
    // An arrow's end is an element (string) or a point ([x, y]).
    let draw_tool = tool("drawings_draw").to_string();
    assert!(
        draw_tool.contains("anyOf") || draw_tool.contains("oneOf"),
        "{draw_tool}"
    );

    let created = server.call_ok("drawings_create", json!({ "title": "Sync architecture" }));
    let id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["element_count"], 0);

    // A diagram from nodes and edges, the drawing named by its title.
    let drawn = server.call_ok(
        "drawings_diagram",
        json!({
            "drawing": "sync architecture",
            "nodes": [
                { "key": "app", "label": "Desktop app" },
                { "key": "server", "label": "Sync server", "fill": "blue" },
                { "key": "db", "label": "PostgreSQL", "shape": "cylinder" },
            ],
            "edges": [
                { "from": "app", "to": "server", "label": "push / pull" },
                { "from": "server", "to": "db" },
            ],
        }),
    );
    assert_eq!(drawn["drawing"]["element_count"], 5);
    assert_eq!(drawn["nodes"][1]["key"], "server");
    let server_id = drawn["nodes"][1]["id"].as_str().unwrap().to_string();
    assert_eq!(drawn["edges"][0]["from"], "app");
    assert_eq!(drawn["bounds"]["x"], 0);
    let (is_error, text) = server.call(
        "drawings_diagram",
        json!({ "drawing": id, "nodes": [{ "key": "a" }], "edges": [{ "from": "a", "to": "b" }] }),
    );
    assert!(is_error);
    assert!(text.contains("The node keys are: a."), "{text}");

    // Read back as text.
    let (is_error, text) = server.call("drawings_get", json!({ "drawing": id }));
    assert!(!is_error, "{text}");
    assert!(text.starts_with("Drawing \"Sync architecture\""), "{text}");
    assert!(text.contains("3 shapes, 2 connectors"), "{text}");
    assert!(
        text.contains("\"Desktop app\" → \"Sync server\": \"push / pull\" (elbow"),
        "{text}"
    );
    assert!(text.contains("] cylinder \"PostgreSQL\" x="), "{text}");
    assert!(
        text.contains(&format!("- [{server_id}] rect \"Sync server\"")),
        "{text}"
    );

    // Add by coordinates: a title above, and an arrow from a new note to the server.
    let added = server.call_ok(
        "drawings_draw",
        json!({
            "drawing": id,
            "elements": [
                { "type": "text", "x": 0, "y": -80, "text": "Architecture", "font_size": "l" },
                { "type": "note", "key": "n", "x": 600, "y": 0, "text": "Runs on one VPS" },
                { "type": "arrow", "from": "n", "to": server_id, "dash": "dotted" },
                { "type": "line", "from": [0, 600], "to": [300, 600] },
            ],
        }),
    );
    assert_eq!(added["created"][1]["key"], "n");
    assert_eq!(added["created"][2]["type"], "arrow");
    assert_eq!(added["drawing"]["element_count"], 9);
    let (is_error, text) = server.call(
        "drawings_draw",
        json!({ "drawing": id, "elements": [{ "type": "rect", "y": 0 }] }),
    );
    assert!(is_error);
    assert!(
        text.contains("Element 1: a rect needs \"x\" and \"y\""),
        "{text}"
    );

    // Edit one element, by its text.
    let edited = server.call_ok(
        "drawings_edit",
        json!({ "drawing": id, "element": "Sync server", "text": "Workdesk server", "stroke": "green" }),
    );
    assert_eq!(edited["element"]["id"], server_id.as_str());
    assert_eq!(edited["element"]["text"], "Workdesk server");
    assert_eq!(edited["element"]["style"]["stroke"], "green");
    assert!(edited["element"]["bounds"]["w"].as_i64().unwrap() >= 140);
    let (is_error, text) = server.call(
        "drawings_edit",
        json!({ "drawing": id, "element": "Nobody", "fill": "red" }),
    );
    assert!(is_error);
    assert!(text.contains("drawings_get lists"), "{text}");

    // Erase the server: the three arrows attached to it go with it.
    let erased = server.call_ok(
        "drawings_erase",
        json!({ "drawing": id, "elements": [server_id] }),
    );
    assert_eq!(erased["erased"].as_array().unwrap().len(), 4);
    assert_eq!(erased["drawing"]["element_count"], 5);
    let (_, text) = server.call("drawings_get", json!({ "drawing": id }));
    assert!(!text.contains("Workdesk server"), "{text}");
    assert!(text.contains("3 shapes, 1 connector, 1 text."), "{text}");

    // Search by the text on it; trash round trip by title.
    let found = server.call_ok("drawings_list", json!({ "query": "postgresql" }));
    assert_eq!(found["matched"], 1);
    assert_eq!(found["drawings"][0]["id"], id.as_str());
    server.call_ok("drawings_update", json!({ "drawing": id, "pinned": true }));
    server.call_ok("drawings_delete", json!({ "drawing": "Sync architecture" }));
    assert_eq!(server.call_ok("drawings_list", json!({}))["matched"], 0);
    assert_eq!(server.call_ok("drawings_list_trash", json!({}))["count"], 1);
    let (is_error, text) = server.call(
        "drawings_draw",
        json!({ "drawing": id, "elements": [{ "type": "rect", "x": 0, "y": 0 }] }),
    );
    assert!(is_error);
    assert!(text.contains("in the trash"), "{text}");
    let (_, text) = server.call("drawings_get", json!({ "drawing": "Sync architecture" }));
    assert!(text.contains("In the trash"), "{text}");
    let restored = server.call_ok(
        "drawings_restore",
        json!({ "drawing": "sync architecture" }),
    );
    assert_eq!(restored["restored"]["pinned"], true);
    let (is_error, text) = server.call("drawings_get", json!({ "drawing": "Nothing here" }));
    assert!(is_error);
    assert!(text.contains("drawings_list"), "{text}");

    // The app's database holds what Claude drew.
    let path = server.dir().join("workdesk.db");
    let store = workdesk_core::Store::open(&path).unwrap();
    let content = workdesk_core::drawings::get_drawing(&store, &id).unwrap();
    assert_eq!(content.elements.len(), 5);
    assert!(content.elements.iter().any(|e| e.text == "PostgreSQL"));
    drop(store);
    server.finish();
}

#[test]
fn reports_an_unopenable_database_from_each_tool() {
    let dir = tempfile::tempdir().unwrap();
    // A directory where the database file should be: SQLite can't open it.
    let mut child = Command::new(env!("CARGO_BIN_EXE_workdesk-mcp"))
        .env("WORKDESK_DB", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let messages = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": PROTOCOL_VERSION, "capabilities": {},
            "clientInfo": { "name": "t", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": { "name": "board_list_columns", "arguments": {} } }),
    ];
    for m in messages {
        writeln!(stdin, "{m}").unwrap();
    }
    stdin.flush().unwrap();
    let response = loop {
        let line = rx.recv_timeout(TIMEOUT).expect("no response");
        let v: Value = serde_json::from_str(&line).unwrap();
        if v["id"] == 2 {
            break v;
        }
    };
    assert_eq!(response["result"]["isError"], true, "{response}");
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("Can't open the database at "), "{text}");
    drop(stdin);
    let _ = child.wait();
}

/// Writes `profile.json` the way the app does (temporary file + rename).
fn write_profile(dir: &Path, json: &str) {
    let tmp = dir.join(".profile.json.tmp");
    std::fs::write(&tmp, json).unwrap();
    std::fs::rename(tmp, dir.join("profile.json")).unwrap();
}

/// The titles `board_list_tasks` returns.
fn titles(server: &mut Server) -> Vec<String> {
    let listed = server.call_ok("board_list_tasks", json!({}));
    listed["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn follows_the_active_profile() {
    const UID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";
    const MISSING: &str = "0190a2b4-5c6d-7e8f-9a0b-ffffffffffff";
    let mut server = Server::start();
    server.handshake();
    let dir = server.dir().to_path_buf();

    // Local profile (no profile.json).
    server.call_ok("board_create_task", json!({ "title": "Local task" }));
    assert_eq!(titles(&mut server), ["Local task"]);

    // The app signs in: it creates the account's database, then names it in profile.json.
    let account_db = dir.join("accounts").join(UID).join("workdesk.db");
    let mut account = workdesk_core::Store::open(&account_db).unwrap();
    workdesk_core::board::create_task(
        &mut account,
        None,
        workdesk_core::board::NewTask {
            title: "Account task".into(),
            ..Default::default()
        },
    )
    .unwrap();
    drop(account);
    write_profile(
        &dir,
        &format!(
            r#"{{"active_user_id": "{UID}", "server_url": "https://workdesk.thuongnm.info.vn", "email": "a@gmail.com"}}"#
        ),
    );
    // The next tool call reads the account's database, without a restart.
    assert_eq!(titles(&mut server), ["Account task"]);
    server.call_ok(
        "board_create_task",
        json!({ "title": "Written while signed in" }),
    );

    // Sign out: back to the local database.
    write_profile(
        &dir,
        r#"{"active_user_id": null, "server_url": "https://workdesk.thuongnm.info.vn", "email": null}"#,
    );
    assert_eq!(titles(&mut server), ["Local task"]);

    // Sign in again: the account's data is still there.
    write_profile(&dir, &format!(r#"{{"active_user_id": "{UID}"}}"#));
    let mut account_titles = titles(&mut server);
    account_titles.sort();
    assert_eq!(account_titles, ["Account task", "Written while signed in"]);

    // An account whose database the app hasn't created: a readable tool error, and nothing is created.
    write_profile(&dir, &format!(r#"{{"active_user_id": "{MISSING}"}}"#));
    let (is_error, text) = server.call("board_list_tasks", json!({}));
    assert!(is_error, "{text}");
    assert!(text.contains("doesn't exist yet"), "{text}");
    assert!(!dir.join("accounts").join(MISSING).exists());

    // A garbled profile never blocks: the local database.
    write_profile(&dir, "{\"active_user_id\": ");
    assert_eq!(titles(&mut server), ["Local task"]);

    let stderr = server.finish();
    assert!(
        stderr.contains("the active Workdesk database changed"),
        "{stderr}"
    );
}

#[test]
fn dates_updates_and_custom_fields_over_stdio() {
    let mut server = Server::start();
    server.handshake();

    // Dates on create and update.
    let task = server.call_ok(
        "board_create_task",
        json!({ "title": "Launch page", "start_date": "2026-03-02", "due_date": "2026-03-14" }),
    );
    let id = task["id"].as_str().unwrap().to_string();
    assert_eq!(
        (task["start_date"].clone(), task["due_date"].clone()),
        (json!("2026-03-02"), json!("2026-03-14"))
    );
    assert_eq!(task["fields"], json!({}));
    let (is_error, text) = server.call(
        "board_create_task",
        json!({ "title": "Bad", "due_date": "14/03/2026" }),
    );
    assert!(is_error);
    assert!(text.contains("YYYY-MM-DD"), "{text}");
    let (is_error, text) = server.call(
        "board_update_task",
        json!({ "task": id, "start_date": "2026-04-01" }),
    );
    assert!(is_error);
    assert!(text.contains("after the due date"), "{text}");
    let up = server.call_ok("board_update_task", json!({ "task": id, "due_date": "" }));
    assert!(up["due_date"].is_null());
    assert_eq!(up["start_date"], "2026-03-02");

    // Custom fields: create, list, set by names; a wrong option lists the valid ones.
    let priority = server.call_ok(
        "board_create_field",
        json!({ "name": "Priority", "kind": "select", "options": ["Low", "High"] }),
    );
    assert_eq!(priority["kind"], "select");
    assert_eq!(priority["options"][1]["name"], "High");
    server.call_ok(
        "board_create_field",
        json!({ "name": "Points", "kind": "number" }),
    );
    let (is_error, text) = server.call(
        "board_create_field",
        json!({ "name": "Size", "kind": "tshirt" }),
    );
    assert!(is_error);
    assert!(text.contains("multi_select"), "{text}");
    let fields = server.call_ok("board_list_fields", json!({}));
    assert_eq!(fields["fields"].as_array().unwrap().len(), 2);
    assert!(fields["fields"][1].get("options").is_none());

    let set = server.call_ok(
        "board_set_field_value",
        json!({ "task": "launch page", "field": "priority", "value": "high" }),
    );
    assert_eq!(set["fields"], json!({ "Priority": "High" }));
    server.call_ok(
        "board_set_field_value",
        json!({ "task": id, "field": "Points", "value": 5 }),
    );
    let (is_error, text) = server.call(
        "board_set_field_value",
        json!({ "task": id, "field": "Priority", "value": "Urgent" }),
    );
    assert!(is_error);
    assert!(text.contains("Options: Low, High"), "{text}");
    let (is_error, text) = server.call(
        "board_set_field_value",
        json!({ "task": id, "field": "Owner", "value": "Ada" }),
    );
    assert!(is_error);
    assert!(
        text.contains("Valid fields: Priority, Points") && text.contains("board_list_fields"),
        "{text}"
    );
    let listed = server.call_ok("board_list_tasks", json!({}));
    assert_eq!(
        listed["tasks"][0]["fields"],
        json!({ "Priority": "High", "Points": 5 })
    );
    let cleared = server.call_ok(
        "board_set_field_value",
        json!({ "task": id, "field": "Points", "value": null }),
    );
    assert_eq!(cleared["fields"], json!({ "Priority": "High" }));

    // Task updates, signed "Claude" (the handshake's app is Claude Code).
    let update = server.call_ok(
        "board_add_task_update",
        json!({ "task": id, "text": "Copy approved", "at": "2026-03-14T09:30+07:00" }),
    );
    assert_eq!(
        (
            update["at"].clone(),
            update["text"].clone(),
            update["author"].clone()
        ),
        (
            json!("2026-03-14T02:30:00Z"),
            json!("Copy approved"),
            json!("Claude")
        )
    );
    server.call_ok(
        "board_add_task_update",
        json!({ "task": id, "text": "Kick-off" , "at": "2026-03-02" }),
    );
    let (is_error, text) = server.call(
        "board_add_task_update",
        json!({ "task": id, "text": "When?", "at": "last week" }),
    );
    assert!(is_error);
    assert!(text.contains("ISO 8601"), "{text}");
    let updates = server.call_ok("board_list_task_updates", json!({ "task": "Launch page" }));
    assert_eq!(updates["count"], 2);
    assert_eq!(updates["updates"][0]["text"], "Copy approved");
    assert_eq!(updates["updates"][1]["at"], "2026-03-02T12:00:00Z");
    assert!(updates["updates"][0].get("column_change").is_none());

    // A move to another column is on the timeline too, recorded by the app (D94); a move within it is not.
    let moved = server.call_ok(
        "board_move_task",
        json!({ "task": id, "column": "Blocking" }),
    );
    let from = moved["moved_from"]["name"].as_str().unwrap().to_string();
    server.call_ok("board_move_task", json!({ "task": id, "position": "top" }));
    let updates = server.call_ok("board_list_task_updates", json!({ "task": "Launch page" }));
    assert_eq!(updates["count"], 3);
    assert_eq!(
        updates["updates"][0]["column_change"],
        json!({ "from": from, "to": "Blocking" })
    );

    // The app's database holds what the AI app wrote.
    let store = workdesk_core::Store::open(&server.dir().join("workdesk.db")).unwrap();
    let updates = workdesk_core::board::list_task_updates(&store, None, &id).unwrap();
    assert_eq!(
        updates
            .iter()
            .map(|u| u.author.as_str())
            .collect::<Vec<_>>(),
        ["Claude", "Claude", "Claude"],
        "a column change Claude made is Claude's too (D122)"
    );
    drop(store);
    server.finish();
}

#[test]
fn updates_are_signed_with_the_app_name() {
    // A known app by its display name, any other app by its own title (else name), and "AI" without either (D111).
    for (client_info, author) in [
        (json!({ "name": "cursor-vscode", "version": "1" }), "Cursor"),
        (
            json!({ "name": "acme-agent", "title": "Acme Agent", "version": "1" }),
            "Acme Agent",
        ),
        (json!({ "name": "", "version": "1" }), "AI"),
    ] {
        let mut server = Server::start();
        server.handshake_as(client_info);
        let task = server.call_ok("board_create_task", json!({ "title": "Launch page" }));
        assert_eq!(task["created_by"], author, "the task's creator too (D122)");
        let update = server.call_ok(
            "board_add_task_update",
            json!({ "task": "Launch page", "text": "Copy approved" }),
        );
        assert_eq!(update["author"], author);
        server.finish();
    }
}

#[test]
fn projects_over_stdio() {
    const UID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";
    const WS: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a01";
    let mut server = Server::start();
    server.handshake();
    let dir = server.dir().to_path_buf();

    // Local profile: only the personal board, and no projects.
    let listed = server.call_ok("board_list_projects", json!({}));
    assert_eq!(listed["projects"].as_array().unwrap().len(), 1);
    assert_eq!(listed["projects"][0]["personal"], true);
    assert_eq!(listed["projects"][0]["current"], true);
    assert!(listed["note"].as_str().unwrap().contains("sign in"));
    let (is_error, text) = server.call(
        "board_create_project",
        json!({ "name": "Website", "code": "WEB" }),
    );
    assert!(is_error);
    assert!(
        text.contains("Workdesk account") && text.contains("Workdesk app"),
        "{text}"
    );
    // A tool called without arguments still works (the project is optional).
    let id = server.next_id;
    server.next_id += 1;
    server.send(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                        "params": { "name": "board_list_columns" } }));
    let response = loop {
        let message = server.read_message();
        if message["id"] == id {
            break message;
        }
    };
    assert_eq!(response["result"]["isError"], false, "{response}");

    // An account database (the app created it at sign-in; its first sync gave the personal board a column) holding a
    // project.
    let account_db = dir.join("accounts").join(UID).join("workdesk.db");
    std::fs::create_dir_all(account_db.parent().unwrap()).unwrap();
    let mut account = workdesk_core::Store::open_account(&account_db, WS).unwrap();
    workdesk_core::board::create_column(&mut account, None, "Pending", None, None).unwrap();
    workdesk_core::projects::create_project(&mut account, "Website", "WEB", "").unwrap();
    drop(account);
    write_profile(&dir, &format!(r#"{{"active_user_id": "{UID}"}}"#));

    let listed = server.call_ok("board_list_projects", json!({}));
    let names: Vec<&str> = listed["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Personal", "Website"]);
    assert_eq!(listed["projects"][1]["code"], "WEB");
    assert!(
        listed["projects"][0].get("code").is_none(),
        "the personal board has no code"
    );
    assert_eq!(listed["projects"][1]["role"], "owner");
    assert_eq!(listed["projects"][1]["on_server"], false);
    assert!(listed.get("note").is_none());

    // `project` picks the board (by code, here; case-insensitive); without it, the board the app shows (the personal
    // one).
    let created = server.call_ok(
        "board_create_task",
        json!({ "title": "Hero image", "project": "web", "column": "Inprocess", "priority": "High" }),
    );
    assert_eq!(created["column"]["name"], "Inprocess");
    assert_eq!(created["priority"], "high");
    server.call_ok("board_create_task", json!({ "title": "Mine" }));
    assert_eq!(titles(&mut server), ["Mine"]);
    let site = server.call_ok("board_list_tasks", json!({ "project": "Website" }));
    assert_eq!(site["tasks"][0]["title"], "Hero image");
    let got = server.call_ok(
        "board_get_task",
        json!({ "task": "hero image", "project": "Website" }),
    );
    assert_eq!(got["id"], created["id"]);
    let (is_error, text) = server.call("board_get_task", json!({ "task": "hero image" }));
    assert!(is_error, "not on the personal board: {text}");
    let (is_error, text) = server.call("board_list_columns", json!({ "project": "Nope" }));
    assert!(is_error);
    assert!(
        text.contains("Valid projects: Personal, Website (WEB)")
            && text.contains("board_list_projects"),
        "{text}"
    );

    // The AI app creates a project with a code (and an emoji), then works on it by that code.
    let (is_error, text) = server.call(
        "board_create_project",
        json!({ "name": "Campaign", "code": "camp-2" }),
    );
    assert!(is_error);
    assert!(text.contains("can't be a project code"), "{text}");
    let launch = server.call_ok(
        "board_create_project",
        json!({ "name": "Campaign", "code": "camp", "icon": "\u{1F680}" }),
    );
    assert_eq!(launch["project"]["code"], "CAMP");
    assert_eq!(launch["project"]["icon"], "\u{1F680}");
    let task = server.call_ok(
        "board_create_task",
        json!({ "title": "Press kit", "project": "CAMP" }),
    );
    assert!(task["priority"].is_null());
    let updated = server.call_ok(
        "board_update_task",
        json!({ "task": "Press kit", "project": "camp", "priority": "urgent" }),
    );
    assert_eq!(updated["priority"], "urgent");
    let urgent = server.call_ok(
        "board_list_tasks",
        json!({ "project": "Campaign", "priority": "urgent" }),
    );
    assert_eq!(urgent["tasks"][0]["title"], "Press kit");

    // The trash of every board at once, newest trashed first; a task is restored by naming its project.
    server.call_ok("board_delete_task", json!({ "task": "Mine" }));
    thread::sleep(Duration::from_millis(5));
    server.call_ok(
        "board_delete_task",
        json!({ "task": "Hero image", "project": "Website" }),
    );
    let personal = server.call_ok("board_list_trash", json!({}));
    assert_eq!(personal["count"], 1);
    assert!(personal["tasks"][0].get("project").is_none());
    let all = server.call_ok("board_list_trash", json!({ "all_projects": true }));
    let trashed: Vec<(&str, &str)> = all["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["title"].as_str().unwrap(),
                t["project"]["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(trashed, [("Hero image", "Website"), ("Mine", "Personal")]);
    assert!(all["tasks"][0]["trashed_at"]
        .as_str()
        .unwrap()
        .ends_with('Z'));
    let (is_error, text) = server.call(
        "board_list_trash",
        json!({ "all_projects": true, "project": "Website" }),
    );
    assert!(is_error);
    assert!(text.contains("not both"), "{text}");
    let hero = &all["tasks"][0];
    let restored = server.call_ok(
        "board_restore_task",
        json!({ "task": hero["id"], "project": hero["project"]["id"] }),
    );
    assert_eq!(restored["restored"]["title"], "Hero image");

    // A new project: created here, registered by the app's next sync.
    let launch = server.call_ok(
        "board_create_project",
        json!({ "name": "Launch", "code": "LAUNCH" }),
    );
    assert_eq!(launch["project"]["name"], "Launch");
    assert_eq!(launch["project"]["on_server"], false);
    assert!(launch["note"].as_str().unwrap().contains("next sync"));
    let columns = server.call_ok("board_list_columns", json!({ "project": "Launch" }));
    assert_eq!(columns["columns"].as_array().unwrap().len(), 5);
    let (is_error, text) = server.call(
        "board_create_project",
        json!({ "name": "launch", "code": "OTHER" }),
    );
    assert!(is_error);
    assert!(text.contains("already a project"), "{text}");
    server.finish();
}

#[test]
fn due_tasks_and_done_columns_over_stdio() {
    let mut server = Server::start();
    server.handshake();

    let columns = server.call_ok("board_list_columns", json!({}));
    let done: Vec<(String, bool)> = columns["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_string(),
                c["done"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        done,
        [
            ("Pending".to_string(), false),
            ("Inprocess".to_string(), false),
            ("Waiting confirm".to_string(), false),
            ("Done".to_string(), true),
            ("Blocking".to_string(), false),
        ]
    );

    for (title, column, due) in [
        ("Tomorrow", "Pending", "2026-12-04"),
        ("Today", "Inprocess", "2026-12-03"),
        ("Overdue", "Pending", "2026-12-01"),
        ("Finished", "Done", "2026-11-01"),
        ("Later", "Pending", "2026-12-20"),
    ] {
        server.call_ok(
            "board_create_task",
            json!({ "title": title, "column": column, "due_date": due }),
        );
    }
    let due = server.call_ok(
        "board_list_due",
        json!({ "today": "2026-12-03", "until": "2026-12-04" }),
    );
    assert_eq!(due["count"], 3);
    let got: Vec<(&str, &str)> = due["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["title"].as_str().unwrap(), t["when"].as_str().unwrap()))
        .collect();
    assert_eq!(
        got,
        [
            ("Overdue", "overdue"),
            ("Today", "today"),
            ("Tomorrow", "upcoming")
        ]
    );
    let today = &due["tasks"][1];
    assert_eq!(today["due_date"], "2026-12-03");
    assert_eq!(today["column"]["name"], "Inprocess");
    assert_eq!(today["project"]["name"], "Personal");
    assert_eq!(today["personal"], true);
    // `until` defaults to today; `project` narrows it to one board.
    let due = server.call_ok("board_list_due", json!({ "today": "2026-12-03" }));
    assert_eq!(due["count"], 2);
    let due = server.call_ok(
        "board_list_due",
        json!({ "today": "2026-12-03", "project": "personal" }),
    );
    assert_eq!(due["count"], 2);
    let (is_error, text) = server.call(
        "board_list_due",
        json!({ "today": "2026-12-03", "project": "Nope" }),
    );
    assert!(is_error);
    assert!(text.contains("board_list_projects"), "{text}");

    // A done column takes its tasks off the list.
    let column = server.call_ok(
        "board_set_column_done",
        json!({ "column": "inprocess", "done": true }),
    );
    assert_eq!(
        (column["name"].clone(), column["done"].clone()),
        (json!("Inprocess"), json!(true))
    );
    let due = server.call_ok("board_list_due", json!({ "today": "2026-12-03" }));
    assert_eq!(due["count"], 1);
    assert_eq!(due["tasks"][0]["title"], "Overdue");

    let (is_error, text) = server.call("board_list_due", json!({ "today": "03/12/2026" }));
    assert!(is_error);
    assert!(text.contains("YYYY-MM-DD"), "{text}");
    server.finish();
}

#[test]
fn report_activity_tells_what_happened_today() {
    let mut server = Server::start();
    server.handshake();
    let task = server.call_ok("board_create_task", json!({ "title": "Answer the client" }));
    server.call_ok(
        "board_move_task",
        json!({ "task": task["id"], "column": "Done" }),
    );
    server.call_ok(
        "board_add_task_update",
        json!({ "task": task["id"], "text": "Sent the file" }),
    );

    // Default: today on this computer, every board.
    let report = server.call_ok("report_activity", json!({}));
    assert_eq!(report["from"], report["to"]);
    assert_eq!(
        report["authors"],
        json!(["Claude"]),
        "an AI app writes as itself"
    );
    assert_eq!(
        report["summary"],
        json!({ "tasks": 1, "done": 1, "created": 1, "updates": 1, "moves": 1 })
    );
    let t = &report["boards"][0]["tasks"][0];
    assert_eq!(report["boards"][0]["project"]["name"], "Personal");
    assert_eq!(t["title"], "Answer the client");
    assert_eq!(t["column"], "Done");
    assert_eq!(t["column_done"], true);
    let kinds: Vec<&str> = t["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["created", "moved", "update"]);
    let moved = &t["events"][1];
    assert_eq!(
        (moved["from"].as_str(), moved["to"].as_str()),
        (Some("Pending"), Some("Done"))
    );
    assert_eq!(moved["done"], true);
    assert_eq!(moved["author"], "Claude");
    // Local time with its offset: "2026-12-04T09:12:00+07:00".
    let at = moved["at"].as_str().unwrap();
    assert_eq!(at.len(), 25, "{at}");
    assert!(at.starts_with(report["from"].as_str().unwrap()), "{at}");

    // Another day, another author: nothing.
    let none = server.call_ok(
        "report_activity",
        json!({ "from": "2020-01-01", "to": "2020-01-31" }),
    );
    assert_eq!(none["boards"], json!([]));
    let none = server.call_ok("report_activity", json!({ "author": "Someone else" }));
    assert_eq!(none["summary"]["tasks"], 0);

    let (is_error, text) = server.call(
        "report_activity",
        json!({ "from": "2026-12-05", "to": "2026-12-01" }),
    );
    assert!(is_error);
    assert!(text.contains("before the first day"), "{text}");
    let (is_error, text) = server.call(
        "report_activity",
        json!({ "from": "2025-01-01", "to": "2026-12-31" }),
    );
    assert!(is_error);
    assert!(text.contains("at most 366 days"), "{text}");
    server.finish();
}
