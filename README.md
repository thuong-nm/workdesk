# Workdesk

**Website:** [workdesk.thuongnm.info.vn](https://workdesk.thuongnm.info.vn/)

An offline-first personal workspace for your desktop. Everything lives in a local SQLite file and works without an
account or a network connection. If you sign in with Google, your board also syncs between your computers through
a Workdesk sync server (the public one, or [your own](#self-hosting-the-sync-server)). It has five modules in one
window: a **kanban board** for todos, **notes** written in Markdown, **drawings**: sketches and diagrams on an
infinite sheet, a **report** of what you did on your tasks, and **tools** for everyday development work.

Claude and other AI apps can work on your board, notes and drawings too. Workdesk ships an **MCP server**, so Claude
Code, Claude Desktop, Grok Build (Cursor), VS Code, Gemini CLI or any other app that supports MCP can read, create,
move and update tasks, read and write notes, and read drawings or draw diagrams on them, for you. Anything you can do
in the window, the AI app can do through MCP.

- **Board:** columns (default *Pending, Inprocess, Waiting confirm, Done, Blocking*) that you can add, rename,
  recolour, reorder and delete. Tasks have a title, a type (editable list: Bug, Feature, Task, Question), a source
  (free text, opens in the browser if it is a link), assignees, and a description in Markdown.
- **Working with tasks:** drag and drop between and within columns. Search by title or description, ignoring case
  and accents, and filter by type and assignee. Deleted tasks go to a trash where you can restore them.
  Finished tasks nobody changed for 3 days move there on their own (Settings → Board: 1 to 30 days, or never).
- **Notes:** each note is a page of Markdown with a title, like a `.md` file. It shows rendered; click it (or press
  Enter) to edit the Markdown itself, and it saves as you type. Pin notes to the top, search them by title or text,
  restore deleted ones from the trash. **Import .md** turns Markdown files into notes and **Export** saves a note as
  a `.md` file.
- **Drawings:** an infinite sheet laid out like Excalidraw. Draw by hand with a pen (pressure-sensitive with a
  stylus) or a highlighter, erase; add rectangles, diamonds, ellipses and draw.io-style shapes (database, document,
  person, cloud …) with text inside; connect them with arrows that stay attached when a shape moves, straight or
  at right angles; write free text. Select, move, resize, copy and paste, change colours, line styles and how
  hand-drawn the lines look, undo and redo, pan and zoom, snap to the grid, and export an SVG or PNG. Colours follow
  the light or dark page.
- **Report:** what happened on your tasks today, or in any day, week (Monday to Sunday), month or range of days you
  pick, on every board: each task you created, moved, edited or wrote an update on, with what happened and when.
  Group a longer period by task or by day, show only what you (or Claude) did, open a task from it, and **Copy
  report** puts it on the clipboard as Markdown for a daily or weekly report.
- **Tools:** small utilities for development work, all offline: format and check JSON, SQL and XML (big numbers stay
  exact), convert JSON to YAML and back or a JSON array into a table or CSV, read a cron expression and its next runs,
  encode and decode Base64, URLs and HTML entities, gzip text or files, escape strings for JSON, code, CSV, SQL or XML,
  decode a JWT and check its signature, convert dates and time zones or number bases, compare two texts or two lists,
  preview Markdown, count and transform text, test a regular expression or a JSONPath query, check XML against an XSD
  schema (with libxml2, as `xmllint` does), compute MD5 / SHA / CRC32
  checksums and HMACs of text or files, generate UUIDs, passwords and Lorem Ipsum, make and read QR codes, read X.509
  certificates and chains, turn images into base64 and back, convert images to PNG or JPEG (WebP where the system
  writes it) many at a time, and see an image as people with colour blindness do. Files can be opened, dropped on a
  tool, or pasted as images. Nothing typed into a tool is saved or sent anywhere.
- **Sync (optional):** sign in with Google in Settings → Account and your board, notes and drawings follow you to
  your other computers. Edits made offline sync when the connection is back; see [Sign-in and sync](#sign-in-and-sync).
- **Look:** a hand-drawn bullet-journal style, described in [`DESIGN.md`](DESIGN.md), on light paper or a dark
  page: it follows your computer, or pick one in Settings → Appearance. Four more themes restyle the whole app —
  colours, type, corners and shadows: **Indigo** (clean and airy, after Stripe), **Blueprint** (square and precise,
  after IBM Carbon), **Nocturne** (a dark editor palette, after Dracula) and **Whiteboard** (a dotted board with
  sticky-note colours, after Miro).
- **Updates:** installed copies update themselves. Updates are signed; see [`RELEASING.md`](RELEASING.md).

## Download

| Platform | Installer |
|---|---|
| Windows 10/11 (64-bit) | [Workdesk-windows-x64-setup.exe](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-windows-x64-setup.exe) |
| Windows 10/11 (Microsoft Store) | [Work Desk on the Microsoft Store](https://apps.microsoft.com/detail/9NSDCH7394V6): signed and kept up to date by the Store, with its own data apart from the installer's |
| macOS (Apple Silicon + Intel) | [Workdesk-macos-universal.dmg](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-macos-universal.dmg) |
| Linux x86_64 | [Workdesk-linux-x86_64.AppImage](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-linux-x86_64.AppImage) |

The installers are not code-signed yet, so on first install Windows SmartScreen asks you to confirm. On macOS,
right-click the app and choose Open the first time. On Linux, make the AppImage executable
(`chmod +x Workdesk-linux-x86_64.AppImage`) and keep it in a fixed place such as `~/Applications`, because
AI apps are configured with its path.

## Connect an AI app (MCP)

The MCP server is the Workdesk app itself, started with `--mcp`. It talks over stdin/stdout, opens the same
database as the window, and works whether the window is open or not. While the window is open, changes the AI app
makes show up on the board within about a second.

Any app that can start a local MCP server works: Claude Code, Claude Desktop, Grok Build (formerly Cursor), VS Code
with Copilot, Gemini CLI, Codex, Windsurf, Zed, Cline and others. The server runs on your computer, so the app has
to run there too; AI chats in a web browser (claude.ai, ChatGPT, Gemini on the web) can't reach it.

**Settings → MCP** in the app (Settings → Claude in versions 0.1.1 to 1.3.0) shows the exact command and snippets
for your machine, ready to copy. The path stays the same across updates. Typical paths:

| Platform | Command |
|---|---|
| Windows (installer) | `%LOCALAPPDATA%\Workdesk\workdesk.exe` |
| Windows (Microsoft Store) | `%LOCALAPPDATA%\Microsoft\WindowsApps\workdesk.exe`, the app's execution alias |
| macOS | `/Applications/Workdesk.app/Contents/MacOS/workdesk` |
| Linux | the AppImage file, e.g. `~/Applications/Workdesk-linux-x86_64.AppImage` |

The examples below use the macOS path. On Windows, escape backslashes in JSON:
`"C:\\Users\\you\\AppData\\Local\\Workdesk\\workdesk.exe"`.

**Claude Code:**

```bash
claude mcp add workdesk -- "/Applications/Workdesk.app/Contents/MacOS/workdesk" --mcp
```

**Claude Desktop, Grok Build (Cursor), Gemini CLI, Windsurf** and most other apps read the same `mcpServers`
entry, each from its own file:

```json
{
  "mcpServers": {
    "workdesk": {
      "command": "/Applications/Workdesk.app/Contents/MacOS/workdesk",
      "args": ["--mcp"]
    }
  }
}
```

| App | Where it goes |
|---|---|
| Claude Desktop | `claude_desktop_config.json` (Settings → Developer → Edit Config), then restart Claude Desktop |
| Grok Build (Cursor) | `~/.cursor/mcp.json` for every project, or `.cursor/mcp.json` in a project |
| Gemini CLI | `~/.gemini/settings.json`, or `.gemini/settings.json` in a project |
| Windsurf (Devin Desktop) | `~/.codeium/windsurf/mcp_config.json`; Devin Desktop also reads `~/.config/devin/mcp_config.json` (`%APPDATA%\devin\mcp_config.json` on Windows) |

**VS Code** (Copilot Chat in Agent mode) uses `servers` and needs `"type": "stdio"`. Add this to `.vscode/mcp.json`
in a workspace, or to your user `mcp.json` (command *MCP: Open User Configuration*):

```json
{
  "servers": {
    "workdesk": {
      "type": "stdio",
      "command": "/Applications/Workdesk.app/Contents/MacOS/workdesk",
      "args": ["--mcp"]
    }
  }
}
```

**Codex:** run `codex mcp add workdesk -- "/Applications/Workdesk.app/Contents/MacOS/workdesk" --mcp`, or add this to
`~/.codex/config.toml`:

```toml
[mcp_servers.workdesk]
command = "/Applications/Workdesk.app/Contents/MacOS/workdesk"
args = ["--mcp"]
```

Task updates an AI app adds are signed with the app's name (for example "Claude", "Cursor" or "VS Code"), taken from
what the app reports when it connects; an app that reports no name signs as "AI".

### Tools

Columns, types, people, custom fields and projects can be given by id or by name (case-insensitive). Tasks and notes
can be given by id or by exact title. Every result includes both ids and names. The board tools (except the two
project ones) take an optional `project` (id or name); without it, the AI app works on the board the app shows. Deleting
a note, a custom field or a project is left to the app, and so is sharing a project.

| Tool | What it does |
|---|---|
| `board_list_columns` | Columns in order, with task counts |
| `board_list_tasks` | Tasks, filtered by `column`, `assignee`, `type`, search `query`, `limit` (default 50) |
| `board_get_task` | One task with its full Markdown description, dates and custom field values |
| `board_create_task` | `title` (required), `column` (default Pending), `type`, `source`, `description`, `assignees`, `start_date` / `due_date` (`YYYY-MM-DD`), `position` |
| `board_update_task` | Change any of title, type, source, description, assignees, start and due dates (`""` clears a date) |
| `board_list_task_updates` / `board_add_task_update` | A task's dated progress notes, newest first, or add one (signed with the AI app's name; `at` defaults to now) |
| `board_list_fields` / `board_create_field` / `board_set_field_value` | Custom fields (text, number, select, multi-select, date, checkbox, URL): list them, add one, set a task's value by field and option name |
| `board_move_task` | Move to another column and/or position (`top` by default, `bottom`, or `1`, `2`, …) |
| `board_delete_task` / `board_restore_task` | Move a task to the trash, or bring it back |
| `board_list_trash` / `board_purge_task` / `board_empty_trash` | See the trash (`all_projects` for every board's at once), or delete for good |
| `board_create_column` / `board_rename_column` / `board_move_column` / `board_set_column_color` / `board_set_column_done` / `board_delete_column` | Manage columns (a *done* column holds finished tasks: they get no due-date reminders) |
| `board_list_due` | Tasks that are overdue or due by a date (`today`, `until`), on every board unless `project` is given; done columns excluded |
| `board_list_types` / `board_create_type` / `board_update_type` / `board_delete_type` | Manage the list of types |
| `board_list_people` | Known assignees |
| `board_list_projects` / `board_create_project` | The personal board and the shared projects, with members and invitations; create a project (needs a Workdesk account; it is put on the sync server at the app's next sync) |
| `notes_list` | Notes, pinned first then most recently edited, with the start of each body; search `query`, `limit` |
| `notes_get` | One note with its full Markdown body |
| `notes_create` | `title`, `body` (Markdown), `pinned` |
| `notes_update` | Change the title, `pinned`, or the body: `body` replaces it, `append` adds to its end |
| `notes_delete` / `notes_restore` / `notes_list_trash` | Move a note to the trash, bring it back, or see the trash |
| `drawings_list` / `drawings_create` / `drawings_update` | Drawings, pinned first (search `query`); create one; rename or pin it |
| `drawings_get` | A drawing as text: its shapes with their text and position, its arrows as "A → B", free text, and how much is drawn by hand |
| `drawings_diagram` | Draw a diagram from `nodes` and `edges` (`direction` `TB` or `LR`): laid out in layers next to what is there, arrows attached |
| `drawings_draw` | Add shapes, text, lines and arrows at given positions; arrows can attach to elements by id, text or `key` |
| `drawings_edit` / `drawings_erase` | Change an element's text, colours, position or size; erase elements (their arrows go with them) |
| `drawings_delete` / `drawings_restore` / `drawings_list_trash` | Move a drawing to the trash, bring it back, or see the trash |
| `report_activity` | What happened on the tasks between two days (`from`, `to`; default today), on every board or one `project`, optionally only by one `author`: created, moved, updates written, fields edited, with local times and counts |

When a call goes wrong, the AI app gets a message that says how to fix it, for example the list of valid column
names.

## Data

The database is a single SQLite file in WAL mode:

- Linux: `~/.local/share/io.github.thuongnm.workdesk/workdesk.db`
- macOS: `~/Library/Application Support/io.github.thuongnm.workdesk/workdesk.db`
- Windows (installer): `%APPDATA%\io.github.thuongnm.workdesk\workdesk.db`
- Windows (Microsoft Store): `%LOCALAPPDATA%\Packages\<package family name>\LocalState\workdesk.db`. Windows
  deletes this folder when you uninstall the app, and it is not shared with the installer copy: sign in to sync, or
  close both and copy `workdesk.db`, to move your data.

That file is the **local profile**, used while nobody is signed in; it is never synced. Each Google account that
signs in on the computer gets its own database next to it, `accounts/<user id>/workdesk.db`, and `profile.json`
in the same folder names the active one. The app and the MCP server always open the active database, so the AI
app sees the same board as the window, before and after you sign in or out.

To back it up, close the app and copy the folder. Setting `WORKDESK_DB=/path/to/file.db` points both the app and
the MCP server at another file (and the folder around it), which is useful for testing.

## Sign-in and sync

Signing in is optional and never needed for anything but sync. In **Settings → Account**:

- **Server**: the sync server's address, `https://workdesk.thuongnm.info.vn` by default. Change it to use your own
  server (below). The Google button appears only when that server has Google sign-in configured.
- **Sign in with Google** opens your browser. The first time an account signs in on a computer that already has
  tasks or notes in its local profile, Workdesk asks whether to copy them into the account. Columns, types and
  people with the same name (ignoring case) are merged, and copying twice never duplicates a task or a note.
- Once signed in, the account's board and notes sync on their own: at start, a few seconds after each change (yours or
  an AI app's), every minute, and with **Sync now**. The small indicator in the sidebar shows syncing, synced, offline
  or an error. Without a connection everything keeps working and syncs later.
- **Sign out** switches back to the local profile. The account's data stays on the computer, and signing in again
  continues where it left off.

Conflicts are settled per item: when the same task or note is changed on two computers before they sync, the
later change wins and every computer ends up with the same result. Deleting, restoring and emptying the trash sync as well.
Notes sync between computers on Workdesk 0.1.1 or newer; a copy still on 0.1.0 keeps syncing the board and picks
up every note once it is updated.

The sign-in is kept in the operating system's keychain (Windows Credential Manager, macOS Keychain, Secret Service
on Linux). Where there is none, the sign-in lasts until the app quits. Workdesk never stores tokens in a file.

The protocol is documented in [`docs/sync-protocol.md`](docs/sync-protocol.md).

## Self-hosting the sync server

The server is `crates/server`: one binary (Axum) and a PostgreSQL database. It stores each account's records,
issues tokens and runs the Google sign-in; besides that it keeps only the website's anonymous daily counts (page
views, visitors, download clicks) for its admin page. With SMTP settings it emails project invitations (a link that
opens the project in Workdesk); without them it sends no email.

1. Build it: `cargo build --release -p workdesk-server` (Rust 1.94 or newer) → `target/release/workdesk-server`.
2. Create a PostgreSQL database and role for it. Migrations run when the server starts.
3. Configure it with environment variables; [`crates/server/.env.example`](crates/server/.env.example) lists them
   (`DATABASE_URL`, `JWT_SECRET`, `BIND_ADDR`, `PUBLIC_URL`, `TRUST_PROXY`, and optionally `GOOGLE_CLIENT_ID` /
   `GOOGLE_CLIENT_SECRET` and the `SMTP_*` settings of invitation emails). Keep the real values in a file only the
   service can read; never commit them. `workdesk-server --send-test-email <address>` checks the SMTP settings.
4. For Google sign-in, create an OAuth client of type *Web application* in the Google Cloud Console with the
   authorized redirect URI `<PUBLIC_URL>/v1/auth/google/callback`. Without it the server runs and the app simply
   shows no sign-in button.
5. Put it behind a reverse proxy with HTTPS that forwards `/v1/` and `/healthz`, and set `TRUST_PROXY=true`.
   `GET /healthz` answers `{"status":"ok","protocol":4}` when the server and its database are up (`protocol` is the
   newest sync protocol version the server speaks; it also serves versions 3 and 2). The invitation emails link to
   `<PUBLIC_URL>/invite#<project>`, so serve the website's `site/invite.html` there (the public server does).
6. Optionally, the admin page: serve the website's `site/` (its `/admin` page calls `/v1/admin/*` on the same origin)
   and create an account with `workdesk-server --set-admin-password <username>` (the password is read from standard
   input). It shows the website's visits and download clicks, the release downloads on GitHub
   (`STATS_GITHUB_REPO`) and the accounts.

[`deploy/`](deploy/) holds the systemd unit, nginx site, backup job and host setup script used for the public
server, and [`scripts/deploy-server.sh`](scripts/deploy-server.sh) updates a running server (build, upload, atomic
swap, restart, health check, automatic rollback). See [`DEPLOY.md`](DEPLOY.md). What the public server stores and for
how long is in its [privacy policy](https://workdesk.thuongnm.info.vn/privacy).

## Build from source

Requirements:

- Rust (stable)
- Node 22+ and pnpm 12
- On Linux, the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), for example on Ubuntu:
  `libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev patchelf`

```bash
pnpm install
pnpm tauri dev                 # run the app with hot reload
pnpm tauri build --debug       # build installers (no signing key needed)
cargo run -p workdesk-mcp      # the MCP server on its own (same as `workdesk --mcp`)
```

Checks (CI runs the same):

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all
pnpm ui:check                  # typecheck + lint (incl. design-token check) + tests of the UI
```

The server and end-to-end tests need PostgreSQL: they use `TEST_DATABASE_URL` (a server where they may create
databases) or start a throwaway `postgres:16-alpine` container with Docker. With neither, those tests print
`SKIPPED` and pass; set `WORKDESK_TEST_REQUIRE_DB=1` to make that a failure (CI does).

On WSL2, if the window stays white, start it with
`WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1`.

## Repository layout

| Path | What |
|---|---|
| `crates/core` | Models, rules and the SQLite store (all SQL lives here). One Rust module per app module (`board`, `notes`, `drawings`, `report`) |
| `crates/mcp` | The MCP server: one file of tools per module (`board.rs`, `notes.rs`, `drawings.rs`, `report.rs`) |
| `crates/server` | The sync server: Google sign-in, tokens, push/pull (Axum + PostgreSQL) |
| `crates/e2e` | End-to-end tests: real clients (core) against the real server |
| `app/src-tauri` | Thin Tauri shell: commands that call core, account & sync wiring, the change watcher, the updater, `--mcp` |
| `app/ui` | React + TypeScript UI: `src/modules/<module>/`, shared components (`components/editor/` = Markdown editor) |
| `docs/ipc.md` | The UI ↔ Tauri command contract |
| `docs/sync-protocol.md` | The sync protocol and the client rules (profiles, merge, scheduler) |
| `site/` | The website: static pages in the app's style, published with `scripts/deploy-site.sh` |
| `deploy/`, `scripts/deploy-server.sh`, `scripts/deploy-site.sh`, `DEPLOY.md` | Running the sync server and the website on a Linux host |
| `DESIGN.md`, `DECISIONS.md`, `RELEASING.md` | Design system, design decisions, release process |

## License

[MIT](LICENSE)
