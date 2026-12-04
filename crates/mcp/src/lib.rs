//! Workdesk MCP server: lets an AI app (Claude, Cursor, VS Code, …) read and change the user's Workdesk (the Board,
//! Notes and Drawings) over stdio.
//!
//! The server holds no business logic: every tool calls `workdesk-core`, which owns the SQLite store and its
//! rules. Each app module has its own file of tools (`board.rs`, `notes.rs`, `drawings.rs`, `report.rs`) with its own
//! `ToolRouter`, and
//! [`WorkdeskServer::new`] adds the routers together.
//!
//! The desktop app runs this server when started as `workdesk --mcp` (that is the command AI apps are
//! configured with); the `workdesk-mcp` binary is the same server for development. Both call [`run_stdio`].
//! stdout carries the MCP protocol only; logs go to stderr.

mod board;
mod client;
mod drawings;
mod notes;
mod output;
mod position;
mod report;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{
    CallToolResult, ContentBlock, Implementation, InitializeRequestParams, InitializeResult,
    ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{tool_handler, ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde::Serialize;
use workdesk_core::profile::DataDir;
use workdesk_core::{Error, Store};

/// What the AI app reads first: what Workdesk is and how the tools fit together.
pub const INSTRUCTIONS: &str = "Workdesk is the user's offline personal workspace; these tools read and \
change its Board and its Notes. The Board (board_* tools) is a kanban board of columns (default: Pending, \
Inprocess, Waiting confirm, Done, Blocking) holding tasks. Each task has a title, a markdown description, an \
optional type (Bug, Feature, …), a free-text source (where it came from), assignees (people), optional start and \
due dates (\"YYYY-MM-DD\"), the values of the board's custom fields (board_list_fields, board_set_field_value) \
and a timeline of updates (board_list_task_updates, board_add_task_update). New tasks go to the \"Pending\" \
column unless a column is given. board_list_due lists the tasks overdue or due soon on every board; tasks in a \
done column (board_set_column_done; the \"Done\" column by default) count as finished. Wherever a tool asks for a column, type, person or field you can pass its id or \
its name (case-insensitive); a task can be named by its id or its exact title, so prefer ids from \
board_list_tasks when titles may repeat. Deleting a task moves it to the trash (board_list_trash, \
board_restore_task); only board_purge_task and board_empty_trash delete for good. A signed-in user may have \
several boards: the personal one and projects shared with other people (board_list_projects). Every board tool \
works on the board the Workdesk app shows unless you pass `project` (a project's name or id). Notes (notes_* \
tools) are Markdown documents, each with a one-line title (like a file name) and a Markdown body; pinned notes \
are listed first. notes_list searches them (every word must appear in the title or body, ignoring case and \
accents); a note can be named by its id or its exact title, so prefer ids from notes_list. To add to a note use \
notes_update with `append`; `body` replaces the whole note. Deleting a note moves it to the trash \
(notes_list_trash, notes_restore). Drawings (drawings_* tools) are sketches and diagrams on an infinite \
sheet: shapes with text inside, arrows (connectors) that stay attached to the shapes they join, free texts and \
freehand strokes. Read one with drawings_get before changing it: it lists every element with its id, place and \
size, in px with x growing to the right and y growing downward. drawings_diagram draws a whole diagram from nodes \
and edges and lays it out itself; drawings_draw adds elements at coordinates; drawings_edit and drawings_erase \
change or remove elements by id. Colours in drawings are palette roles, never hex: ink, pencil, blue, green, red, \
orange for lines and text; pencil, blue, yellow, green, pink, orange, red or none for fills. Deleting a drawing \
moves it to the trash (drawings_list_trash, drawings_restore). report_activity tells what happened on the tasks \
of every board in a day, a week, a month or any range of days (created, moved, updates written, fields edited), \
for \"what did I do today?\" and work reports. The Workdesk app shows changes made here within a few seconds.";

/// The Workdesk MCP server. Cheap to clone (the store is shared).
#[derive(Clone)]
pub struct WorkdeskServer {
    db: Arc<Db>,
    tool_router: ToolRouter<Self>,
}

impl WorkdeskServer {
    /// A server for the database at `db_path`, which stays pinned; `None` follows the **active** database
    /// ([`workdesk_core::default_db_path`]: the signed-in account's database named by `profile.json`, else the local
    /// one, honouring `WORKDESK_DB`). That path is resolved again on every tool call and the connection is reopened
    /// when it changed, so a sign-in or sign-out in the app is followed without restarting the server. The database
    /// is opened now; if that fails the server still works and every tool call retries and reports the error.
    pub fn new(db_path: Option<PathBuf>) -> Self {
        let db = Db {
            pinned: db_path,
            store: Mutex::new(None),
            author: Mutex::new(client::author_for(None)),
        };
        match db.with(|_| Ok(())) {
            Ok(()) => tracing::info!(path = %db.path_display(), "opened the Workdesk database"),
            Err(e) => tracing::error!("{}", e.0),
        }
        Self {
            db: Arc::new(db),
            tool_router: Self::board_router()
                + Self::notes_router()
                + Self::drawings_router()
                + Self::report_router(),
        }
    }

    /// Runs `f` with the store on a blocking thread and turns its result into a tool result: pretty JSON
    /// on success, the readable message (with `is_error`) on failure.
    pub(crate) async fn run<T, F>(&self, f: F) -> CallToolResult
    where
        T: Serialize + Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, ToolError> + Send + 'static,
    {
        let db = self.db.clone();
        let outcome = tokio::task::spawn_blocking(move || db.with(f)).await;
        match outcome {
            Ok(Ok(value)) => match serde_json::to_string_pretty(&value) {
                Ok(json) => CallToolResult::success(vec![ContentBlock::text(json)]),
                Err(e) => error_result(format!("Couldn't format the result: {e}")),
            },
            Ok(Err(e)) => error_result(e.0),
            Err(e) => error_result(format!("The tool failed unexpectedly: {e}")),
        }
    }

    /// [`Self::run`] for a tool that answers in plain text (drawings_get): the text itself rather than JSON.
    pub(crate) async fn run_text<F>(&self, f: F) -> CallToolResult
    where
        F: FnOnce(&mut Store) -> Result<String, ToolError> + Send + 'static,
    {
        let db = self.db.clone();
        match tokio::task::spawn_blocking(move || db.with(f)).await {
            Ok(Ok(text)) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Ok(Err(e)) => error_result(e.0),
            Err(e) => error_result(format!("The tool failed unexpectedly: {e}")),
        }
    }
}

fn error_result(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for WorkdeskServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(
                Implementation::new("workdesk", env!("CARGO_PKG_VERSION"))
                    .with_title("Workdesk")
                    .with_description(
                        "The user's offline personal workspace (kanban board, notes and drawings)",
                    ),
            )
            .with_instructions(INSTRUCTIONS)
    }

    /// The default handshake, which also learns who writes through this connection: what the AI app does here is
    /// credited to its name, like its updates (D111, D122).
    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        context.peer.set_peer_info(request.clone());
        self.db
            .set_author(client::author_for(Some(&request.client_info)));
        self.negotiate_initialize(&request)
    }
}

/// Which database to use and its connection, opened on first use (and re-tried while it fails).
struct Db {
    /// `Some` = the caller's path, always used; `None` = the active database, resolved on every call.
    pinned: Option<PathBuf>,
    /// The open connection and the path it was opened at. rusqlite's `Connection` is `Send` but not `Sync`.
    store: Mutex<Option<(PathBuf, Store)>>,
    /// The AI app's name ([`client::author_for`]), set at the handshake: a task's creator, an update's author and a
    /// column change made here are credited to it (D122).
    author: Mutex<String>,
}

impl Db {
    fn set_author(&self, name: String) {
        *self.author.lock().unwrap_or_else(|p| p.into_inner()) = name;
    }

    fn path_display(&self) -> String {
        let guard = self.store.lock().unwrap_or_else(|p| p.into_inner());
        match (&*guard, &self.pinned) {
            (Some((p, _)), _) | (None, Some(p)) => p.display().to_string(),
            (None, None) => "(unknown)".into(),
        }
    }

    /// The database this call must use (cheap: one small `profile.json` read). Same rule as
    /// [`workdesk_core::default_db_path`]; an account database that doesn't exist yet is never created here (the app
    /// creates it at sign-in with the account's workspace id).
    fn path(&self) -> Result<PathBuf, ToolError> {
        if let Some(p) = &self.pinned {
            return Ok(p.clone());
        }
        let data = DataDir::resolve().map_err(|e| {
            ToolError(format!(
                "Can't find the Workdesk database: {e}. Set the WORKDESK_DB environment variable to the \
                 database file's path."
            ))
        })?;
        let profile = data.load_profile();
        let path = data.db_path_for(&profile);
        if profile.active_account().is_some() && !path.exists() {
            return Err(ToolError(format!(
                "The signed-in account's Workdesk database ({}) doesn't exist yet. Open the Workdesk app (it \
                 creates it when you sign in), then try again.",
                path.display()
            )));
        }
        Ok(path)
    }

    fn with<T>(&self, f: impl FnOnce(&mut Store) -> Result<T, ToolError>) -> Result<T, ToolError> {
        let path = self.path()?;
        // A panic in an earlier call can't leave the store half-written (writes are transactions).
        let mut guard = self.store.lock().unwrap_or_else(|p| p.into_inner());
        if guard.as_ref().is_none_or(|(open, _)| *open != path) {
            // The app switched profile (sign-in / sign-out): never keep writing to the previous database.
            if let Some((previous, _)) = guard.take() {
                tracing::info!(
                    from = %previous.display(),
                    to = %path.display(),
                    "the active Workdesk database changed; reopening"
                );
            }
            let store = Self::open(&path)?;
            *guard = Some((path, store));
        }
        let (_, store) = guard.as_mut().expect("store was just opened");
        store.set_author(&self.author.lock().unwrap_or_else(|p| p.into_inner()));
        f(store)
    }

    fn open(path: &Path) -> Result<Store, ToolError> {
        Store::open(path).map_err(|e| {
            let reason = match &e {
                Error::Io(io) => io.to_string(),
                other => other.to_string(),
            };
            ToolError(format!(
                "Can't open the database at {}: {reason}. Check that the folder exists and is writable \
                 (or point WORKDESK_DB at another file), then try again.",
                path.display()
            ))
        })
    }
}

/// A tool failure, phrased for the AI app's model: what went wrong and how to fix it.
#[derive(Debug)]
pub(crate) struct ToolError(pub(crate) String);

impl ToolError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl From<Error> for ToolError {
    fn from(e: Error) -> Self {
        let mut message = e.to_string();
        match &e {
            Error::NotFound { kind: "task", .. } => message.push_str(
                " To find it, call board_list_tasks with a `query` of a few words from its title, then use \
                 the id; deleted tasks are listed by board_list_trash.",
            ),
            Error::NotFound { kind: "note", .. } => message.push_str(
                " To find it, call notes_list with a `query` of a few words from its title or body, then use \
                 the id; deleted notes are listed by notes_list_trash.",
            ),
            Error::NotFound {
                kind: "drawing", ..
            } => message.push_str(
                " To find it, call drawings_list with a `query` of a few words from its title or text, then use \
                 the id; deleted drawings are listed by drawings_list_trash.",
            ),
            Error::NotFound {
                kind: "element", ..
            } => message.push_str(" drawings_get lists the drawing's elements with their ids."),
            Error::NotFound { kind: "person", .. } => message.push_str(
                " People exist once they have been assigned to a task; board_list_people lists them.",
            ),
            Error::NotFound { kind: "project", .. } => {
                message.push_str(" board_list_projects lists the boards.")
            }
            Error::NotFound { kind: "field", .. } => {
                message.push_str(" board_list_fields lists the board's custom fields.")
            }
            Error::NotFound { kind: "update", .. } => message
                .push_str(" board_list_task_updates lists a task's updates with their ids."),
            Error::NeedsAccount => message.push_str(" Signing in is done in the Workdesk app."),
            Error::ColumnNotEmpty { .. } => {
                message.push_str(" Pass that column as `move_tasks_to`.")
            }
            Error::Sqlite(_) if message.contains("locked") || message.contains("busy") => message
                .push_str(" The Workdesk app may be writing at the same moment; try again shortly."),
            _ => {}
        }
        ToolError(message)
    }
}

/// Serves MCP over stdin/stdout until stdin closes. Builds its own tokio runtime, so it can be called from
/// a plain `main` (the `workdesk --mcp` path of the desktop app). Initialises logging to stderr unless the
/// caller already set up a `tracing` subscriber. `db_path`: `None` = follow the active database (the signed-in
/// account's, else the local one: `WORKDESK_DB` or the app's data folder); `Some` = always that file.
pub fn run_stdio(db_path: Option<PathBuf>) -> anyhow::Result<()> {
    init_logging();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async move {
        let server = WorkdeskServer::new(db_path);
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            "Workdesk MCP server ready on stdio"
        );
        let running = server.serve(rmcp::transport::stdio()).await?;
        let reason = running.waiting().await?;
        tracing::info!(?reason, "Workdesk MCP server stopped");
        anyhow::Ok(())
    });
    // A blocking stdin read can't be cancelled; don't wait for it on shutdown.
    runtime.shutdown_timeout(Duration::from_millis(200));
    result
}

/// Logs to stderr (stdout is the protocol). `RUST_LOG` overrides the default `info` level. Does nothing if a
/// global subscriber is already installed.
fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use workdesk_core::profile::Profile;

    const UID: &str = "0190a2b4-5c6d-7e8f-9a0b-1c2d3e4f5a6b";

    #[test]
    fn an_explicit_path_stays_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let pinned = dir.path().join("workdesk.db");
        let data = DataDir::new(dir.path());
        let account = data.account_db_path(UID).unwrap();
        std::fs::create_dir_all(account.parent().unwrap()).unwrap();
        Store::open(&account).unwrap();
        data.save_profile(&Profile {
            active_user_id: Some(UID.into()),
            ..Profile::default()
        })
        .unwrap();
        let db = Db {
            pinned: Some(pinned.clone()),
            store: Mutex::new(None),
            author: Mutex::new(client::author_for(None)),
        };
        for _ in 0..2 {
            db.with(|_| Ok(())).unwrap();
            assert_eq!(db.path_display(), pinned.display().to_string());
        }
    }
}
