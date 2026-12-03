//! End-to-end: runs the real `workdesk-mcp` binary on a temporary database and speaks newline-delimited
//! JSON-RPC to it over stdin/stdout, the way Claude does.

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

    /// `initialize` + `notifications/initialized`.
    fn handshake(&mut self) {
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "stdio-test", "version": "0" }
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
    "board_delete_column",
    "board_list_types",
    "board_create_type",
    "board_update_type",
    "board_delete_type",
    "board_list_people",
    "notes_list",
    "notes_get",
    "notes_create",
    "notes_update",
    "notes_delete",
    "notes_restore",
    "notes_list_trash",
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
            name.starts_with("board_") || name.starts_with("notes_"),
            "{name} lacks a module prefix (board_, notes_)"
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

    // The app's database holds what Claude wrote.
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
