# Workdesk

An offline personal workspace for your desktop. Everything stays in a local SQLite file, and nothing needs an
account or a network connection (only the optional update check goes online). The first module is a **kanban
board** for todos. More modules, starting with notes, will join it in the same window later.

Claude can work on your board too. Workdesk ships an **MCP server**, so Claude Code or Claude Desktop can read,
create, move and update tasks for you. Anything you can do in the window, Claude can do through MCP.

- **Board:** columns (default *Pending, Inprocess, Waiting confirm, Done, Blocking*) that you can add, rename,
  recolour, reorder and delete. Tasks have a title, a type (editable list: Bug, Feature, Task, Question), a source
  (free text, opens in the browser if it is a link), assignees, and a description in Markdown.
- **Working with tasks:** drag and drop between and within columns. Search by title or description, ignoring case
  and accents, and filter by type and assignee. Deleted tasks go to a trash where you can restore them.
- **Look:** a hand-drawn bullet-journal style, described in [`DESIGN.md`](DESIGN.md).
- **Updates:** installed copies update themselves. Updates are signed; see [`RELEASING.md`](RELEASING.md).

## Download

| Platform | Installer |
|---|---|
| Windows 10/11 (64-bit) | [Workdesk-windows-x64-setup.exe](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-windows-x64-setup.exe) |
| macOS (Apple Silicon + Intel) | [Workdesk-macos-universal.dmg](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-macos-universal.dmg) |
| Linux x86_64 | [Workdesk-linux-x86_64.AppImage](https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-linux-x86_64.AppImage) |

The installers are not code-signed yet, so on first install Windows SmartScreen asks you to confirm. On macOS,
right-click the app and choose Open the first time. On Linux, make the AppImage executable
(`chmod +x Workdesk-linux-x86_64.AppImage`) and keep it in a fixed place such as `~/Applications`, because
Claude is configured with its path.

## Connect Claude (MCP)

The MCP server is the Workdesk app itself, started with `--mcp`. It talks over stdin/stdout, opens the same
database as the window, and works whether the window is open or not. While the window is open, changes Claude
makes show up on the board within about a second.

**Settings → MCP** in the app shows the exact command for your machine, ready to copy. The path stays the same
across updates. Typical paths:

| Platform | Command |
|---|---|
| Windows | `%LOCALAPPDATA%\Workdesk\workdesk.exe` |
| macOS | `/Applications/Workdesk.app/Contents/MacOS/workdesk` |
| Linux | the AppImage file, e.g. `~/Applications/Workdesk-linux-x86_64.AppImage` |

**Claude Code:**

```bash
claude mcp add workdesk -- "/Applications/Workdesk.app/Contents/MacOS/workdesk" --mcp
```

**Claude Desktop.** Add this to `claude_desktop_config.json` (Settings → Developer → Edit Config), then restart
Claude Desktop:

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

On Windows, escape backslashes in JSON: `"C:\\Users\\you\\AppData\\Local\\Workdesk\\workdesk.exe"`.

### Tools

Columns, types and people can be given by id or by name (case-insensitive). Tasks can be given by id or by exact
title. Every result includes both ids and names.

| Tool | What it does |
|---|---|
| `board_list_columns` | Columns in order, with task counts |
| `board_list_tasks` | Tasks, filtered by `column`, `assignee`, `type`, search `query`, `limit` (default 50) |
| `board_get_task` | One task with its full Markdown description |
| `board_create_task` | `title` (required), `column` (default Pending), `type`, `source`, `description`, `assignees`, `position` |
| `board_update_task` | Change any of title, type, source, description, assignees |
| `board_move_task` | Move to another column and/or position (`top` by default, `bottom`, or `1`, `2`, …) |
| `board_delete_task` / `board_restore_task` | Move a task to the trash, or bring it back |
| `board_list_trash` / `board_purge_task` / `board_empty_trash` | See the trash, or delete for good |
| `board_create_column` / `board_rename_column` / `board_move_column` / `board_set_column_color` / `board_delete_column` | Manage columns |
| `board_list_types` / `board_create_type` / `board_update_type` / `board_delete_type` | Manage the list of types |
| `board_list_people` | Known assignees |

When a call goes wrong, Claude gets a message that says how to fix it, for example the list of valid column
names.

## Data

The database is a single SQLite file in WAL mode:

- Linux: `~/.local/share/io.github.thuongnm.workdesk/workdesk.db`
- macOS: `~/Library/Application Support/io.github.thuongnm.workdesk/workdesk.db`
- Windows: `%APPDATA%\io.github.thuongnm.workdesk\workdesk.db`

To back it up, close the app and copy the folder. Setting `WORKDESK_DB=/path/to/file.db` points both the app and
the MCP server at another file, which is useful for testing.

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

On WSL2, if the window stays white, start it with
`WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1`.

## Repository layout

| Path | What |
|---|---|
| `crates/core` | Models, rules and the SQLite store (all SQL lives here). One Rust module per app module (`board`) |
| `crates/mcp` | The MCP server: one file of tools per module (`board.rs`) |
| `app/src-tauri` | Thin Tauri shell: commands that call core, the change watcher, the updater, `--mcp` |
| `app/ui` | React + TypeScript UI: `src/modules/<module>/`, shared components (`components/editor/` = Markdown editor) |
| `docs/ipc.md` | The UI ↔ Tauri command contract |
| `DESIGN.md`, `DECISIONS.md`, `RELEASING.md` | Design system, design decisions, release process |

## License

[MIT](LICENSE)
