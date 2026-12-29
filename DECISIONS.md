# Decisions

Choices made where the spec left room, and why. Newest at the bottom of each section.

## Architecture

**D1 — Core owns all SQL.** `crates/core` (no Tauri dependency) holds models, rules and every SQL statement.
The Tauri commands (`app/src-tauri/src/commands/`) and the MCP tools (`crates/mcp/src/board.rs`) are one-line
wrappers. Each app module is a Rust module (`core::board`), a UI folder (`app/ui/src/modules/board/`), an MCP file
(`crates/mcp/src/board.rs`) and a commands file (`commands/board.rs`); a Notes module adds the same four.

**D2 — References instead of ids.** Every core function that names a column, type, person or task takes a
"reference": an id, or a name compared case-insensitively (trimmed, inner spaces collapsed, accents kept: "Tâm" ≠
"Tam"). Tasks can also be referenced by exact title; two tasks with the same title produce an `Ambiguous` error
listing both ids. The UI always sends ids; Claude can send names. One code path serves both.

**D3 — Errors explain the fix.** Core errors are sentences that list the valid alternatives ("Column "Doing" not
found. Valid columns: Pending, …"; "Column "Done" still has 2 task(s). Say which column they should move to (one
of: …)"). The UI shows them as they are and the MCP server returns them as tool errors (`isError: true`).

**D4 — People are shared, not board-specific.** The `people` table has no `board_` prefix because Notes will mention
people too. Assigning an unknown name creates the person. There is no screen to rename or delete people yet (the
spec only needs names); unused people simply stay in the list.

## Data

**D5 — Database location.** `<OS data dir>/io.github.thuongnm.workdesk/workdesk.db` (computed with `dirs`, the same
folder Tauri's `app_data_dir()` uses for that identifier): `~/.local/share/…` on Linux, `~/Library/Application
Support/…` on macOS, `%APPDATA%\…` on Windows. `WORKDESK_DB=<file>` overrides it (tests, development, a second
profile). The app and the MCP server compute it with the same function, so they always share the file.

**D6 — Workspace.** A `workspaces` table holds one row created on first run ("Personal"); its id fills
`workspace_id` everywhere. First run = no workspace row, so deleting every column never re-seeds the board.

**D7 — Colours are roles.** Columns and types store a palette role (`pencil`, `blue`, `yellow`, `green`, `pink`,
`orange`, `red`), never a hex value; the theme maps roles to colours. Seeds: Pending=pencil, Inprocess=blue,
Waiting confirm=yellow, Done=green, Blocking=red; types Bug=pink, Feature=green, Task=blue, Question=yellow.

**D8 — Sort keys.** Base-62 fractional strings (`0-9A-Za-z`, byte order = SQLite `BINARY` order) without trailing
`0`; a move writes the midpoint of its two neighbours, so only the moved row changes. Repeated inserts at the same
spot lengthen keys by about one character per five inserts; when a new key would exceed 24 characters the whole
list (one column) is re-spread in the same transaction — rare, and still correct.

**D9 — New tasks go to the top.** The "+" sits at the top of a column, so a new task appears right under it, and
`board_create_task` / `board_move_task` default to the top as well (one rule everywhere). Restored tasks also go to
the top of their column; tasks moved out of a deleted column go to the bottom of the target.

**D10 — Deleting.** Tasks: soft delete → Trash (restore, delete permanently, empty trash). Columns: soft delete; a
column with tasks requires a target column; the last column can't be deleted; a trashed task whose column was
deleted is restored into Pending (or the first column). Types: soft delete; tasks of that type are left without a
type (the UI says how many before confirming).

**D11 — Search.** One entry point, `core::search::search(query { text, kinds })`, with a kind per module (only
`task` today); `board::list_tasks` uses it for its text filter. Matching is accent- and case-insensitive
("dang thuy" finds "Đặng Thuỳ") through a `wd_fold()` SQL function registered on each connection; every word must
appear in the title or description; title matches rank first. A linear scan is instant at personal scale; FTS5
can replace it behind the same function later.

**D12 — Migrations.** `rusqlite_migration` (schema version in `user_version`), append-only. `0002_app_settings`
adds the per-installation settings table (auto-update switch). `crates/core/tests/migrations.rs` pins a hash of every
released migration (editing one fails the test), builds a v1 database with data, opens it with the current code
and checks the data and the upgraded schema (identical to a fresh one); a database from a newer version is refused
rather than damaged. `.gitattributes` forces LF so the hashes match on Windows checkouts.

**D13 — Concurrency.** WAL, `busy_timeout` 5 s, writes in `BEGIN IMMEDIATE` transactions (no lock-upgrade
deadlocks between the app and the MCP server), `foreign_keys` on.

## App ↔ MCP

**D14 — MCP server path: the app binary itself (`workdesk --mcp`).** Considered:

1. *`workdesk --mcp`*: `main()` checks for `--mcp` before starting Tauri and runs the MCP server
   (`workdesk_mcp::run_stdio`) on stdin/stdout; no window, no WebView.
2. *Sidecar copied to app-data on every start*: bundle `workdesk-mcp` as a Tauri `externalBin` and copy it to
   `<data dir>/bin/` at launch.

Chose 1. The path Claude is configured with is the installed app, which updates in place: Windows NSIS
`%LOCALAPPDATA%\Workdesk\workdesk.exe`, macOS `/Applications/Workdesk.app/Contents/MacOS/workdesk`, Linux the
AppImage file itself (`$APPIMAGE` — the binary inside lives in a fresh `/tmp/.mount_*` each run, so Settings shows
the AppImage path, which is what the updater replaces). The server is always the same version as the app, with no
copy step that could fail or lag (option 2 only refreshes after the app has been opened, can't overwrite a running
`.exe` on Windows without rename tricks, and needs per-target sidecar builds plus a `lipo` step for the universal
macOS build). Costs of option 1: each MCP start loads the app binary (WebKit libraries are linked but GTK is
never initialised — measured startup below); on Windows the release binary uses the GUI subsystem, which has no
console but does inherit the pipe handles a parent passes (Claude Desktop / Claude Code spawn servers with
redirected stdio), so stdio works; and the NSIS updater closes running `workdesk.exe` processes, which ends a
running MCP session until Claude restarts it. `crates/mcp` still builds a standalone `workdesk-mcp` binary for
development and tests.

**D15 — Change notification.** The app polls `PRAGMA data_version` every 400 ms on its own connection (the same one
its commands use, so its own writes never trigger it) and emits `workdesk://data-changed`; the UI reloads. Worst
case ≈ 0.4 s plus a reload, within the 1 s target, with no file watcher.

**D111 — Any MCP app, and updates signed with its name (after 1.3.0).** The server never depended on Claude: it
speaks plain MCP over stdio, so any app that starts a local MCP server can use `workdesk --mcp` (Claude Code and
Desktop, Grok Build — Cursor until 2026-11 —, VS Code with Copilot, Gemini CLI, Codex, Windsurf, Zed, Cline, …). Only
the signature of `board_add_task_update` was Claude's: every update was signed "Claude". It is now taken from the
`clientInfo` the app sends in `initialize` (`crates/mcp/src/client.rs`): a short table turns the technical names
apps were seen to send (their source or server logs, 2026-12) into the name people know — every Claude app stays
"Claude", as before; `cursor-vscode` → "Cursor"; `Visual Studio Code` → "VS Code"; `codex-mcp-client` → "Codex"; … —
and any other app signs with its `title`, else its `name` (one line, at most 40 characters), else "AI". Considered
letting the model pass an `author` parameter: rejected, because a model names itself inconsistently and the app that
connected is what the user configured. The name is the app's, not the model's (MCP doesn't say which model runs;
Cursor with a GPT model signs "Cursor"). Existing updates keep "Claude". The author is still a free string, so there is
no migration and no sync protocol change.

**D112 — Settings → MCP, local apps only.** The Settings tab is "MCP" in every language (it was "Claude"; the tab id
stays `claude`). It keeps the Claude Code command and the Claude Desktop JSON, and adds Grok Build (Cursor) (the same
`mcpServers` JSON, `~/.cursor/mcp.json`), VS Code (`servers` with `"type": "stdio"`), and for any other app the
command and the arguments on their own; README lists the files of Gemini CLI, Codex (TOML) and Windsurf too. Text
the model reads (tool descriptions) no longer says "Claude". Out of scope: AI chats in a browser (claude.ai, ChatGPT,
Gemini on the web) reach only remote MCP servers over HTTPS with OAuth; serving the board that way would mean an HTTP
transport and a way to reach a database that lives on the user's computer, a server-side feature of its own.

## Updates

**D16 — Updater like Rocketly, minus what doesn't apply.** Kept: minisign signatures, `requireSignedVersion`,
background download + verify, ask before restart, 6-hour checks, "Check for updates" + auto-update switch,
Mozilla roots trusted on top of the OS store, readable error messages. Dropped: Microsoft Store detection and the
certificate-probe diagnostics. Added: our own `version_comparator` (`updater::is_newer`, unit-tested): strictly
newer only, never a downgrade, pre-releases only for pre-release builds.

## UI and design

**D17 — Tailwind 3.4, theme replaced.** `scripts/tokens.py DESIGN.md --format tailwind` (design-md skill) emits a
v3 `theme.extend` object; it is checked in as `app/ui/src/styles/tokens.generated.*` (regenerate with
`DESIGN_MD_SKILL=<skill dir> pnpm --dir app/ui tokens`). The Tailwind theme is *replaced*, so only DESIGN.md tokens
exist, and colours resolve to `--wd-color-*` CSS variables: a chalkboard theme is one more set of values in
`themes.css`. `pnpm lint` runs `check-design.mjs` (no raw hex/rgb, arbitrary values, default palette, gradients,
blur, emoji) and `check-contrast.mjs` (17 text/background pairs, all ≥ 4.5:1).

**D18 — Contrast adjustments.** ink-faint (#a59c8f, 2.5:1) and the red ink (#d9483b, 4.0:1) never carry text:
placeholders use ink-muted and red text uses a darker `danger` token (#b3372b, ≥ 5.2:1). The red ink stays as the
Blocking status dot.

**D19 — Fonts.** Patrick Hand, Nunito (400/600) and JetBrains Mono from `@fontsource`, bundled into the build (no
network). A fontkit check against the imported woff2 files found every glyph of "Đặng Thuỳ Trâm ưỡn ẹo ở Huế" (NFC)
in all four faces, so no substitute was needed. The fontsource unicode ranges miss some combining marks used by
decomposed (NFD) text, so `api.ts` normalises all strings to NFC in both directions.

**D20 — Interaction details.** Search/filter is debounced and goes through `board_list_tasks` (core search). Drops
send `{before: <visible card>}` or `bottom`, so moves stay right while filters hide cards. The detail panel is
non-modal and autosaves each field on blur; Escape leaves the description editor first, then closes the panel.
Keyboard drag: Space picks up/drops, Enter opens a card. One primary button per screen ("New task"); the update
banner's "Restart now" is secondary. The Board module contributes the Types section to Settings through the
module registry.

## Sign-in and sync

The wire protocol and the client rules are in `docs/sync-protocol.md`; these are the choices behind them.

**D21 — Rocketly's protocol, trimmed.** Same server shape (Axum + sqlx/Postgres + JWT, LWW by `(hlc, device_id)`,
tombstones, `server_seq` cursor, rotating refresh tokens with reuse detection, server-run Google OAuth with a
loopback redirect and PKCE). Left out: email/password, email, vault, shares, transfers, admin, `/sync/status`.
Entities are the table names. A `Workdesk-Protocol` header carries the protocol version (server accepts `N` and
`N − 1`), because Rocketly's protocol had no version and the app updates itself one machine at a time.

**D22 — Assignees travel inside their task.** `board_task_assignees` has no id or tombstone and is cascaded, so it
is not an entity: a task's `data.assignees` is the ordered list of person ids and wins or loses with the task.
Triggers on `board_task_assignees` stamp the task, so a change made by any writer marks the task dirty.

**D23 — Stamping in SQLite, with a clock that never goes back for a row.** Triggers call `wd_sync_hlc(OLD.hlc)`:
the process-wide clock first observes the row's previous HLC. Without that, an edit made by the MCP server (another
process, another clock) right after a pull could get an HLC lower than the version it replaces and lose to it.
The device id lives in the database (`sync_state.device_id`, created by the migration), so the app and the MCP
server stamp the same id with no shared state.

**D24 — Pulls are staged, then applied in dependency order.** The server orders records by `server_seq`, so a task
can arrive pages before the column it is in (a later rename gives the column a newer seq). All pages go to
`sync_inbox` first (cursor saved with each page), then one transaction applies them sorted by entity order. A
record whose column or type is still missing stays in the inbox for the next cycle instead of failing the sync.

**D25 — One workspace per account, seeded once, with deterministic ids.** The server issues `workspace_id` when the
account is created. An account database starts with a placeholder workspace row (HLC zero, not dirty) so it can
never overwrite the server's, and is seeded only when its first successful pull returns nothing. The seeded
columns and types get UUID v5 ids derived from the workspace id, so two devices that sign in to a new account at
the same moment write the same five columns, which merge instead of becoming ten.

**D26 — The sync engine has its own SQLite connection.** Its writes then move `PRAGMA data_version` for the app's
connection, so the existing `workdesk://data-changed` path refreshes the UI after a pull, exactly as for MCP writes;
and its own `data_version` notices writes from the app and from the MCP server alike, which is how the scheduler
learns about local changes (debounced 3 s).

**D27 — Profiles.** The data folder is the parent of `$WORKDESK_DB` when set (tests and development keep working),
else the OS data folder. `profile.json` there names the active account; the MCP server re-reads it on every tool
call and reopens its connection when it changed. Each account has `accounts/<user id>/workdesk.db`.

**D28 — Copying local data into an account merges by name.** Columns and types (as the spec asks) and people too,
by the same trimmed case-insensitive comparison used everywhere, against live rows only. Tasks keep their ids, so
copying twice never duplicates. The copy runs after the first successful pull, when the account's names are known.

**D29 — Tasks are never hidden by a deleted column.** If one device deletes a column while another adds a task to
it offline, the task would end up in a deleted column, which the board does not show. After applying a pull, live
tasks in a deleted or missing column move to the end of the default column (a normal, synced write).

**D30 — Concurrent duplicates are kept.** Two devices that each create a column (or type) named "Review" offline
end up with two "Review" columns; only the copy from the local profile merges by name. Merging them automatically
would have to move tasks between columns the user did not touch.

**D31 — Tokens only in the OS keychain.** Unlike Rocketly there is no file fallback: without a keychain (e.g. WSL
without a Secret Service) the refresh token stays in memory and the app says sign-in will not be remembered.

**D32 — The server alone needs a newer Rust.** sqlx 0.9 needs Rust 1.94, so `crates/server` declares
`rust-version = "1.94"` while the app, core and MCP crates keep 1.89. CI and release builds use stable anyway.

**D33 — Server tests bring their own PostgreSQL.** Each test creates a throwaway database, on `TEST_DATABASE_URL`
or else in one `postgres:16-alpine` container started through Docker. With neither, the test prints `SKIPPED` and
passes, so `cargo test --all` still works on a machine without Postgres; CI sets `WORKDESK_TEST_REQUIRE_DB=1` so a
missing database fails the job instead of silently skipping. The helpers (fake Google included) sit behind the
`test-support` feature so the end-to-end crate reuses them and the release binary does not contain them.

**D34 — Strict input, no clamping.** Out-of-range `since`/`limit`, missing envelope fields or a malformed PKCE
verifier are `400 validation`, not silently fixed: a client bug shows up at once. Access tokens get no `exp`
leeway (15 minutes is already short and the client refreshes on `401`).

**D35 — Keychain through `keyring`, checked at start.** keyring 4 uses each OS's native store, and on Linux a
pure-Rust Secret Service client over the `zbus` the opener plugin already pulls in, so no system package is needed.
At start the app reads a never-written key on its own thread with a 4 s limit (a Secret Service being activated can
hang); if that fails it keeps the sign-in in memory and the UI says it won't be remembered.

**D36 — A lost session never switches data silently.** When the session ends (refresh refused, or no keychain after
a restart) the account's database stays active with sync state `signedOut` and a "Sign in again" button; the user
decides when to go back to the local profile by signing out. Signing in again to the active account keeps the open
connection and sends no `profile-changed` (nothing to reload).

**D37 — A token is proven to belong to the database before it syncs.** A refresh token found in the keychain at
start is checked with `GET /v1/auth/me` before the first push or pull; if its workspace is not the database's, the
app signs out on this device and syncs nothing. A new sign-in is refused while another is in progress or an account
is signed in and syncing, so two sessions never meet in one client.

**D38 — Switching is all or nothing.** The scheduler is stopped first; if the account database or `profile.json`
cannot be written, nothing switches and the new session is logged out. `profile.json` gets the server address as
soon as the import question is asked, so a token left by quitting at that question is found and cleared at the next
start. Sign-out always completes, offline included (the server call waits at most 10 s). The device id is the
local database's (stable across profiles); the device name is the host name.

**D39 — The board never ends up without a column.** Each device refuses to delete its last column, but two devices
can delete the last ones between them. After a pull that leaves no live column, the column deleted last (greatest
HLC, then id: the same choice on every device) is restored before orphaned tasks are moved, so tasks always have a
column to be in. Found by the randomized end-to-end test.

**D40 — The clock saturates instead of wrapping; no cap on future versions.** A record carrying the greatest HLC
used to make the next local tick wrap to an older value, so the edit lost to the row it replaced. The clock now
stays at its maximum. The server does not reject versions from the future: a bogus one can only come from the same
account's own devices, and refusing pushes from a machine whose clock is off would stop its sync altogether.

**D41 — Accounts are found by Google `sub`, never by email.** An organisation can give an address to someone else,
who arrives with a new `sub`; linking by email would hand them the previous owner's data. Email is informational,
not unique, and follows the Google account on each sign-in.

**D42 — The server merges a pushed record's `data` key by key.** The server accepts clients one protocol version
older and `data` may gain fields at any time; replacing `data` wholesale would let an older client erase a newer
field on every device. Fields are only added, a field is cleared by sending `null`, and a purge still replaces.

**D43 — Server migrations are additive and run with `ignore_missing`; every deploy dumps the database first.** sqlx
refuses to start on a database that has a migration the binary does not know, so an automatic rollback after any
migrating release would crash-loop. Additive migrations let the previous binary run on the newer schema; the
pre-deploy dump covers a migration that breaks the rule.

**D44 — The host setup only takes what is free and leaves no secret behind.** `setup-host.sh` refuses a port that
another program holds; the role's password is set with that session's statement logging off, so it never reaches
PostgreSQL's log; backups are written to a temp file and renamed only on success, so a failed dump never replaces a
good one or triggers the cleanup, which only touches `workdesk-*.dump` in its own folder.

**D45 — The keychain's refresh token comes first.** Two app instances share the keychain; presenting a token the
other one already rotated would make the server revoke the shared session and sign both out. A refresh uses the
keychain's token, retries once if it changed meanwhile, deletes only a token it actually tried, and never adopts a
token of another account (that would feed another account's records into this database).

**D46 — Sign-out is local and immediate.** The token is forgotten and the app is back on the local profile before
anything goes over the network; the server session is ended in the background with the tokens captured at that
moment, so a silent network never keeps the user waiting or signed in, and a new sign-in is never touched by it.

**D47 — Copying local data never brings back a purged task.** A purge of a task this device never had leaves no
trace, and the copy's newer HLC would win over the server's tombstone. The copy skips tasks whose purge the same
cycle's pull carried, and those in `sync_purged`. Known gap: if the app stops between that pull and the copy, the
copy runs in the next cycle without the purge list (the case needs a purge, a crash at that moment and a second copy
of the same local data).

**D48 — Defaults never outrank a real edit.** Seeded rows carry the lowest HLC, so a device that seeds an account late
(the first device's seed had not reached the server yet) cannot overwrite a rename made elsewhere; two identical
seeds settle by device id.

**D49 — The website is a static folder behind the same nginx site.** `site/` is plain HTML and CSS with a few lines of
JavaScript and no build step, served at `/` of `workdesk.thuongnm.info.vn` while `/v1/` and `/healthz` stay with the
sync server: one name, one certificate, one nginx file. Google's OAuth consent screen needs a home page and a privacy
policy on the authorized domain anyway. It reuses DESIGN.md's tokens and fonts (self-hosted, so the CSP stays
`'self'`); the app's sketch radii are restated in percentages for boxes much larger than a card (`--card-1..4`), so
they keep the shallow wobble instead of bulging. Releases are timestamped folders behind a `current` symlink switched
with a rename; no nginx reload per publish.

**D50 — Download buttons follow GitHub releases from the browser.** The page asks
`api.github.com/repos/thuong-nm/workdesk/releases/latest`: with a release, the buttons point at its files and the
version is shown; with none (today), they read "Not released yet" and a build-from-source note appears; if GitHub
cannot be reached, they stay links to the releases page. The site never needs a redeploy for a release; the cost is
one request to GitHub, which the privacy policy states.

**D51 — Account deletion is by request for now.** There is no self-service delete in the app or the server yet. The
privacy policy offers deletion (and access/correction) through the maintainer, starting from a GitHub issue without
personal details; DEPLOY.md has the operator's SQL (`DELETE FROM users …` cascades to everything the account owns).

**D52 — Website screenshots show an English demo board.** They are taken from the UI's browser preview with a
temporary English data set in the mock backend that is not committed; the dev mock keeps its Vietnamese data, which
exercises the fonts.

## After 0.1.0: Settings tabs and dark mode

**D53 — Dark mode is a second theme ("night"), not inverted colours.** Warm near-black paper, chalk-cream ink, cards
lighter than the page and columns darker. Highlighters become deep tones with light text (`on-highlight` = ink),
because swashes sit behind plain ink text in several places (`.mark-under`, a focused field, prose headings, links)
where the text colour cannot follow the swash. Hard shadows stay near-black; the slightly lifted surfaces keep them
visible (a light shadow read as a doubled border). `check-contrast.mjs` now checks every theme it finds in
`themes.css`, plus ink on each highlighter (24 pairs × 2 themes). The paper tokens are emitted for
`:root, [data-theme='paper']` so an element can show paper inside night (the theme previews).

**D54 — The theme choice belongs to the computer.** It is stored in the webview's localStorage (`workdesk.theme`:
`light` / `dark`, absent = System), not in the per-account settings table: signing in would otherwise change the
theme, the table is read too late to avoid a light flash at start, and a theme is a property of the screen, not of
the board. A blocking `public/theme-boot.js` sets `<html data-theme>` before the first paint (the CSP has no
`'unsafe-inline'` for scripts); `src/stores/theme.ts` takes over after that and follows the system while the choice
is System. The native window follows too (`setTheme`, capability `core:window:allow-set-theme`): the Windows title
bar turns dark, and on Windows the webview's `prefers-color-scheme` follows the window, so System goes back to `null`.
The choice is not synced.

**D55 — Settings in tabs.** Account, Appearance, one tab per module that contributes settings (Board → Types),
Claude (MCP server), About. The tabs reuse the board's Board / Trash switch look instead of notebook-divider tabs,
so the app has one switch pattern. ARIA tabs with automatic activation; the last tab is remembered while the app
runs (app store, not saved). `view.section` (the sync indicator opens Account) selects the tab holding that id and
focuses it. A tab with a single section of the same name (Account, About) shows no extra heading.

## After 0.1.0: Notes

**D56 — Notes live in the database and sync, like the board.** Chosen with the user over a folder of `.md` files:
one store gives sync, the trash, search and Claude (MCP) the machinery the board already has, and there is no
folder to watch or external editor to race. A note is a one-line title (≤ 500 characters, like a file name), a
Markdown body (≤ 1 MiB) and a pin; no folders or tags yet. "Like a `.md` file" is kept at the edges: **Export .md**
writes the body alone (UTF-8, `\n`) to a file named after the title, made safe for Windows, macOS and Linux
(forbidden characters removed, device names such as `CON` prefixed with `_`, at most 120 characters / 200 bytes);
**Import .md** makes one note per file, title = the file name without its extension, body = the text as it is
(BOM dropped, CRLF → LF). An import is all or nothing in one transaction: a file that is unreadable, over 1 MiB or
not UTF-8 stops it and is named in the error. The order is pinned first, then last edited; pinning alone does not
change `updated_at`, so pinning a note doesn't also move it to the top of its group.

**D57 — A note reads as a page; click to edit its Markdown.** Chosen with the user over a live WYSIWYG editor (a
large dependency that hides the Markdown one wants to edit as text) and over a split view. It is the task
description's editor with a `page` variant: prose-sized textarea, opening at the height of the rendered text without
moving the page, the caret on the word that was clicked (the rendered blocks carry their source offsets). Unlike the
description, which saves on blur, a note saves while you type (800 ms debounce) and its pending text is flushed on
blur, when another note is opened, when the window is hidden or closed and when the module goes away. The title is
edited in place like a file name (Enter or blur saves, Escape reverts). `N` creates a note, like `C` on the board.

**D58 — Notes need sync protocol version 2.** A new entity is a protocol change: Workdesk 0.1.0 does not know
`notes`. Each entity now records the version that introduced it; the server (which accepts `N` and `N − 1`) refuses
a version-1 push that contains notes (`400`) and leaves notes out of version-1 pulls, so 0.1.0 keeps syncing its
board against the new server. The cost is that the server moves a 0.1.0 client's cursor past notes it never sent,
so the client stores `pull_protocol` and, when it was built with an older version, sets the cursor to 0 and the new
version in one transaction and pulls everything again once; re-applying known records changes nothing under
last-writer-wins, and the full pull resumes like any pull after an interruption. Order of deployment: the server
first, then the app. A version-2 app against a version-1 server gets `426` and would tell the user to update the app,
which is wrong way round, so no version-2 app is released before the server runs version 2.

**D59 — Size budgets for big notes.** The body limit (1 MiB) is checked before a note is stored, never at push
time: a note the server can't accept would otherwise block the push queue for good. Push batches are cut at 500
records **or** 4 MiB of JSON (the request limit is 5 MiB, and escaping can double a body). Pull pages are cut at
500 records **or** about 4 MiB of record data, computed by the pull query itself (a running sum of
`octet_length(data::text)` over the page, window functions, no second query); a page keeps at least one record, so
one record over the budget comes alone. Without it, a page of 500 large notes could be hundreds of MiB.

**D60 — Claude's note tools add without rewriting.** Seven tools: `notes_list` (with search), `notes_get`,
`notes_create`, `notes_update`, `notes_delete`, `notes_restore`, `notes_list_trash`. `notes_update` takes `append`
besides `body`: adding a line to a long note doesn't mean sending the whole note back, and doesn't overwrite an edit
made in the window in the meantime. A note is named by id or exact title, like a task. There is no tool to delete a
note for good: what someone wrote can be trashed by Claude and always restored; emptying the trash is left to the
app.

**D61 — File dialogs come from `tauri-plugin-dialog`; the files are read and written in Rust.** Only the
`dialog:allow-open` and `dialog:allow-save` permissions are granted. The webview passes the chosen paths to the
`notes_import` / `notes_export` commands, which call core; the UI never touches file contents. The plugin's Rust
crate and its npm package are pinned to the same minor version (`~2.9`), which the plugin requires. In the browser
preview there are no dialogs, so Import and Export are disabled with "Available in the desktop app".

**D62 — Notes join search and the sign-in copy.** Search results include notes (`kind: 'note'`). Copying the local
profile into an account at the first sign-in copies notes as it copies tasks: they keep their ids (trash included),
so copying twice never duplicates one, and a note the account deleted for good is not brought back.

## After 0.1.0: app icon

**D63 — The app icon is a small kanban board on an ink tile.** The 0.1.0 icon (a ruled page with a red tick on a
transparent background) looked like a generic document and lost its outline on dark taskbars. Four options in the
app's own style were drawn and compared at 16–256px on light and dark backgrounds, in a Windows taskbar and a macOS
dock (a yellow spiral notebook, this board, a hand-drawn "W", an open notebook); the user chose the board. It says
what the app is at a glance, keeps the highlighter palette and hard shadows, and its filled tile reads on any
background. The tile is 880 of 1024 pixels: a little larger than macOS's 824 grid so it doesn't look small in the
Windows taskbar. The website uses the same images, now asked for with `?v=<commit>` like the screenshots. After
1.2.0 the user found the tile too close to black and chose, from three lighter steps compared on light and dark
backgrounds, the middle one: a warm grey-brown (`#5a5148` to `#3a342e`, rim `#776b60`) that the cards still stand
out on; the cards themselves are unchanged.

## After 0.1.1: interface languages

**D64 — English, Vietnamese and Simplified Chinese, without an i18n library.** The UI text was already one typed
object (`src/lib/strings.ts`), plural and list rules included as functions. It stays the English source (`en`), and
`src/lib/i18n/{vi,zh}.ts` are typed `Strings = typeof en`: a missing string, an extra one or a different parameter
list fails the typecheck, which a key-based library (i18next and the like) would only catch at runtime. Each language
writes its own plurals and lists ("a, b và c", "a、b和c"). Components keep reading `S`, whose contents
`applyLocale` swaps; the app shell is keyed on the language (`main.tsx`), so a switch renders everything again
while the stores keep the view, the Settings tab and the data. Nothing may copy text out of `S` at module load
(module names and settings titles are getters for that reason). Dates follow the language: English keeps what it
did before (the computer's regional format; "3 Dec" in the notes list), a translation formats in its own locale.
Out of scope for now: the website, the MCP server (its text is for Claude) and error sentences from Rust, which
stay English after a translated title. The Chinese is Simplified (chosen by the user), and both translations are
first drafts awaiting review.

**D65 — The language belongs to the computer and starts as the system's.** Like the theme (D54) it is stored in
localStorage (`workdesk.locale`: `en` / `vi` / `zh-CN`, absent = System), so signing in or out never changes it.
System takes the first of `navigator.languages` that Workdesk has (any `zh-*` → Simplified Chinese) and falls back
to English; it follows a `languagechange` event. `<html lang>` carries the language in use, for screen readers and
so the system picks Chinese glyph shapes. Chinese has no bundled font (DESIGN.md → Typography): each stack names
the system's Simplified Chinese font after the bundled family.

## After 0.1.1: shared projects and richer tasks

**D66 — Sharing is per project, and a project is a board.** Chosen with the user over sharing single notes or tasks:
a shared note or task would need a place on the other person's board (whose columns, types and people differ) and
per-person fields (a pin, a column), and the user's real need is a team working on one board. A project is a
workspace: the `workspace_id` every table already had since D6 finally holds more than one value. Notes stay
personal (the user's choice); the personal board stays private and can't be shared, so moving a task into a
project is how existing work gets shared.

**D67 — Members edit everything on the board; the owner alone manages the project.** Chosen with the user over a
second, read-only role. Editors add, change, move and delete tasks, columns and types and use the trash; only the
owner renames the project, invites, cancels invitations, removes members and deletes the project. The server
enforces it (an editor's change to the project's `workspaces` record is `rejected`, owner routes answer `403`), and
core refuses the same actions earlier with an error that names the owner.

**D68 — Invitations by email, accepted in the app; the server still sends no email.** Chosen with the user over an
invite link (a forwarded link lets a stranger in). The invitation waits until an account whose current, Google-
verified address matches signs in and asks for its projects; it joins or declines in the app. Membership is by user
id (D41): an address that passes to someone else carries only invitations still pending, never membership. The
owner tells the invitee themselves.

**D69 — Last writer wins per field, not per record.** Chosen with the user: on a shared board two people often
touch one task at once (one edits the description, the other drags it to Done), and record-level LWW (D21) would
silently drop one of the two. Every record now carries a stamp per field (`fields`: `"<hlc>/<device_id>"`, a
string whose byte order is the `(hlc, device_id)` order), triggers stamp only the columns an update really changed,
and the server and the clients merge versions key by key with the same commutative, idempotent rule, so every copy
converges whatever the order. Purges stay whole-record. Version-2 records (no `fields`) are every field at the
record's stamp, so they merge with the same code; a version-2 client still gets `accepted`/`rejected` only. One
visible change: `deleted` is a field like the others, so an edit made on one device while another device trashed the
same task or note is kept, but the item stays in the trash (before, the later edit brought it back).

**D70 — Project records are stored once, per project.** Considered: copying each shared record into every
member's own `records` (fan-out) — pulls would not change, but every push would lock and write N users, and
membership changes would have to copy or purge whole boards. Chosen: `(project_id, entity, id)` rows with their own
pull stream (`GET /pull?workspace=`) and a cursor per workspace on the client; pushes lock the account, then each
project in id order, so each stream's sequence numbers become visible in order. Membership is checked on every
request, so a removed member is cut off at once (`refused`, `404`), and the client removes a project it no longer
belongs to without pushing purges.

**D71 — Projects need an account.** A project exists to be shared, and sharing needs the server, so the local
profile has the personal board only and says so. A signed-in user can create a project offline; the device
registers it at the next sync (`POST /v1/projects` with the client-made id) and seeds its board with random ids
(only that device creates it).

**D72 — Moving a task to another project makes a new task.** Row ids are unique across a database, and the target
has its own columns, types and people: the copy takes the column and type of the same name (creating the type when
missing), the assignees by name, the start and due dates, copies of the task's updates, and its custom field values
(on the target's field of the same name and kind, created when missing). The original goes to its board's trash, in one transaction, so nothing is
lost if the move was a mistake.

**D73 — Protocol 3 drops version 1.** The server serves `N` and `N − 1` (D21); Workdesk 0.1.0 is told to update,
which its updater does. Deployment order as in D58: the server first, then the app.

**D74 — A task card takes its column's colour as a wash.** Asked by the user. Each palette role has a light tint
(`tint-<role>`, a night value in themes.css) chosen so ink and muted ink keep at least 4.5:1 on it
(`check-contrast.mjs` checks both); pencil columns keep plain paper. The full-strength colour stays on the column
header and the type chip, so the wash only groups cards.

**D75 — Start and due dates are calendar dates.** `start_date` / `due_date` are `"YYYY-MM-DD"` or null, not
instants: a due date means "that day" wherever the user is, and two members in different time zones see the same
day. They are task fields (merged per field like the others), new in protocol 3; a version-2 client keeps them in
`data` untouched.

**D76 — Sorting is a view setting.** Due date (default), title, created, updated, any sortable custom field, plus
Manual (the drag order) so the order the user arranged is not lost. A task without a due date sorts by its last update, after those with one.
The choice is stored on the device, not synced: two members of a project may sort the same board differently.
Dragging inside a column reorders only in Manual; in the other sorts a drop in another column moves the task to its
top. A field sort whose field is deleted falls back to the default and comes back if the field is restored.

**D77 — A task's updates are records of their own.** Asked by the user: a timeline of dated entries per task.
Considered: a list inside the task's `data` — a per-field merge would then keep only one of two updates added at
the same time on a shared board. Chosen: the entity `board_task_updates` (protocol 3: `task_id`, `at` in UTC
milliseconds, `text`, `author`), so adding, editing and deleting an entry never touches the others. The author is
the account's name, filled in by the app (empty in the local profile); an entry Claude adds through MCP says
"Claude", so the timeline shows where it came from; `at` is chosen by the user and defaults to now; the timeline shows the
newest first. Moving a task copies its updates with new ids.

**D78 — The server can be rolled back across the field stamps.** `records` gains `field_hlcs` and
`field_hlcs_stamp` (the record stamp those field stamps belong to). The previous build ignores both columns, so it
can still run on the migrated database. A row it writes keeps its old `field_hlcs` but gets a new record stamp; the
new build then sees the mismatch and treats every field as stamped at the record's stamp, the same as a row from
before the migration. No stale field stamp outlives a rollback.

**D79 — Custom task fields, per board, as in Notion.** Asked by the user. A board (personal or project) has its
own fields, so every member of a project sees the same ones. Seven kinds: text, number, select, multi-select, date,
checkbox, URL. Not offered: person (assignees exist), formula, relation, rollup, files. A field's kind never
changes; to change it, make a new field. Each task's value of a field is a record of its own (`board_field_values`)
with a deterministic id (UUID v5 of task and field), so two fields filled in at once are both kept, and the same
field set on two devices offline merges into one record whose later value wins. Considered: values as keys
inside the task's `data`. The server would merge them per key, but the client stamps per column, so each value
would need a column of its own. Deleting a field is soft: its values come back when it is restored. Limits: 50
fields per board, 100 options per field. Fields are managed in Settings → Board → Fields. A field can be shown
on cards and used to sort the board.

**D80 — Notifications: a bell for invitations, release notes and due dates.** Asked by the user, modelled on another
app of theirs; the scope was chosen with them.
- **Where:** a bell at the top of the sidebar with an unread badge, and a popover with the tabs All / Invitations /
  Updates / Due. New invitations also raise a toast.
- **Sources:** project invitations; the app's own release notes (bundled, so they work offline), plus "restart" when
  an update is downloaded; and tasks that are overdue, due today or due tomorrow on any board.
- **Read state** is kept on the device only.
- **Not built:** email (the server sends none), operating-system notifications, and activity from other project
  members (who changed what, @mentions). Those are team features, outside Workdesk's focus on one person's own work.
- **Done columns:** a task in a column marked `done` gets no reminder. Columns are the user's own, and on the user's
  board "Done" is not the last column, so a column's position cannot tell. The flag is synced (protocol 3), the
  seeded "Done" column has it, and upgraded databases set it on columns named "Done".

**D81 — Each column shows a limited number of tasks and loads more as you scroll.** Asked by the user: a "Tasks
shown" setting per column, 20 by default, and scrolling near the bottom of a column shows the next batch. Chosen
with the user: the limit is kept on the device (localStorage, per column id), like the sort (D76), and is not
synced. Only the rendering is paged. The board still reads every task from the local SQLite file, so search,
filters, sort and the column counts always cover every task, and no core or protocol change is needed.

**D82 — One Trash for every kind of item, in the sidebar.** Asked by the user. The Board and Notes headers no
longer have a Trash tab. A "Trash" item sits above Settings and lists, as one list with the newest first, the
trashed tasks of every board (the personal board and each project; chosen with the user) and the trashed notes.
Each row shows where the item came from and can be restored or deleted for good. Chips (All, Board, Notes) and a
text search filter the list; "Empty trash" empties what the filter shows, and its confirmation warns that items of
shared projects go for every member. Each kind is a trash source registered by its module, so a later kind
(deleted fields, say) adds a source and gets its chip without changes to the view.

**D83 — No sync indicator in the sidebar.** Asked by the user: the "Synced" line and its cloud are gone. The state
stays in Settings → Account. A problem the user must act on (the sign-in ended, the app must be updated, sync has
been failing for a while) becomes an entry in the notification bell that opens Settings → Account (chosen with the
user), so a failure is not silent.

## Microsoft Store

**D84 — The Microsoft Store gets an MSIX package; the GitHub installers stay.** Considered:

1. *MSI/EXE submission* (the route Tauri documents): the installer and every executable in it must be signed with a
   certificate from a CA in Microsoft's Trusted Root Program (the Store does not re-sign them), it must be an
   offline installer (WebView2 included, not the download bootstrapper), install silently and stay at a versioned
   URL that never changes; the app keeps updating itself.
2. *MSIX*: the uploaded package needs no signature (the Store signs it), so SmartScreen no longer warns, and the
   Store updates the app.

Chose 2: Workdesk has no code-signing certificate. Its costs are D85–D87 plus a packaging step: Tauri bundles only
NSIS and MSI, so the package is built with `makeappx` and `makepri` from the Windows SDK, in CI as a workflow
artifact, never as a release asset (it is unsigned, so nobody could install it outside the Store). The Store name is
**Work Desk** (chosen by the user); the window, the website and the docs keep "Workdesk". Category Productivity,
secondary category Developer tools. The Store copy never runs our updater (`updater::support` gives the Store as the
reason, which Settings → About already shows): the NSIS installer it would download installs a second copy next to
the Store one. This brings back the Store detection D16 left out, when there was no Store copy. The NSIS installer
stays on GitHub for computers without the Store, and keeps updating itself.

**D85 — The Store copy keeps its data in the package's `LocalState` folder.** On Windows 10 1903 and later, the new
files a packaged app creates under `%APPDATA%` go to a private per-package copy that only the app sees, while files
that already exist there are changed in place. With the usual `%APPDATA%\io.github.thuongnm.workdesk`, Settings →
About would show a path File Explorer doesn't have, and on a computer that had the NSIS copy, its `workdesk.db`
would be changed in place while the SQLite `-wal`/`-shm` files, `profile.json` (written to a temporary file and
renamed) and new account folders went to the private copy. `%LOCALAPPDATA%\Packages\<package family name>\LocalState`
is a real folder, the same for the app and for the MCP server. `core::packaged` reads the package identity
(`GetCurrentPackageFamilyName`, once per process) and `store::os_data_dir` uses it, so both processes follow it;
`$WORKDESK_DB` still wins. Costs: Windows deletes the folder when the app is uninstalled, and the Store and NSIS
copies don't share data (signing in syncs it; otherwise copy `workdesk.db` with both closed). Considered: turning
the redirection off (`FileSystemWriteVirtualization`, `ExcludedDirectories`), which needs the restricted capability
`unvirtualizedResources` that Microsoft reserves for games and external-location packages. Not built yet: importing
the NSIS copy's data on first start.

**D86 — Claude starts the Store copy through the execution alias `workdesk.exe`.** A packaged executable lives in
`C:\Program Files\WindowsApps\<package full name>\`, whose name changes with every version and which users can't
browse. The manifest declares the alias `workdesk.exe` (`uap3:AppExecutionAlias`), an entry in
`%LOCALAPPDATA%\Microsoft\WindowsApps` (on PATH) that passes its arguments on and starts the app as the package, and
`mcp_launch` gives that path when packaged, so the MCP configuration survives Store updates (D14 for the other
installs). Not verified yet, to try on Windows before the first submission: that a process started through the alias
has the package identity (and so opens `LocalState`), and that Claude Desktop and Claude Code get stdin/stdout
through the alias into the GUI-subsystem executable, as they do with the NSIS copy.

**D87 — The first Store version is 1.0.0.** An MSIX version has four parts: the first may not be 0 and the fourth is
reserved for the Store and must be 0. So 0.1.1 could not be submitted. The user chose to move to 1.0.0 rather than
map 0.x.y to another number, so the app and its package show the same version: Cargo `x.y.z` is package `x.y.z.0`.
Pre-releases never go to the Store. The release commit for 1.0.0 made the bump and carries the `v1.0.0` tag, which
was pushed before the Store changes (D84–D86). The Store package 1.0.0.0 is built from the commits after it, which
change only what a packaged copy does (and the docs and CI), so outside the package it behaves like the GitHub
release 1.0.0. From the next version on, the MSIX workflow builds every `v*` tag, so both come from one commit.

## After 1.0.0: My Board, project codes and priorities

**D88 — A project has a code and an icon.** Asked by the user. The code (2–10 of A–Z and 0–9, starting with a letter,
written upper case) is required when a project is created and unique among the boards of a database; projects from
before codes keep none until their owner gives them one. It is a board reference like the name and the id (D2), so
Claude can say "create a task in WEB": a code wins over another board's name, two boards with one code (a project
joined from another account may bring one) are ambiguous. The icon is one emoji or an image the app shrinks to
128×128 (at most 96 KB, a `data:` URL in the project's `workspaces` record, so it syncs with no file storage); without
one the badge shows the code. Both are owner-only, like the name (D67). Emoji stay out of the UI's own icons (DESIGN.md
→ Don't): a project's emoji is the user's content, and the picker keeps its list as code points.

**D89 — New keys of existing entities, without a protocol bump.** `workspaces.code`, `workspaces.icon` and
`board_tasks.priority` are new `data` keys: the server stores them like any key and older clients ignore them, so
neither the server nor the protocol version changes. The risk is a copy kept by Workdesk 1.0: it lacks the key, yet
its record stamp can be newer than the key's, and after the update its empty value would win. So migration 0006
writes the new keys out at the lowest stamp (`000000000000000-00000/server`) on the rows it finds, and starts every
pull cursor again so values set elsewhere arrive; comparing versions, a key holding its default at that stamp counts
as missing, so the full pull pushes nothing back (`crates/core/tests/sync_regressions.rs`, finding 7).

**D90 — My Board shows every board's tasks.** Asked by the user, and in line with the product's focus on one person's
own work: the personal board, signed in with projects, lists the tasks of every board (`board_list_all_tasks`).
Chosen with the user: a project's task shows in My Board's column of the same name (trimmed, case-insensitive, as in
D72), else — its own column being a done one — in My Board's first done column, else in the first column; a drag
moves it to its own board's column of that name, and a drop into a column its board lacks is refused with a message
naming the project (no column is created). Its project's icon sits at the card's top right, on My Board only (on a
project's own board every card would carry the same icon); My Board's own tasks have none. A filter by board narrows
the view. Every command about such a task names its board (`project`), so nothing switches boards; type and person
filters match by name across boards. A project's own board still shows only its tasks.

**D91 — Priority is a built-in task property.** Asked by the user: Urgent, High, Medium, Low, or none, stored as those
words (`board_tasks.priority`) rather than as a custom field, so every board has it, Claude can set and filter it by
name, and moving a task to another project keeps it. Cards show it as a pennant badge on its highlighter (red,
orange, yellow, blue); "Priority" sorts most urgent first, then as by due date. A board that already had a custom
field named "Priority" keeps it: the two are separate.

**D92 — A right-click menu on cards; the task panel loses its Column row and "Add field".** Asked by the user. Open,
Move to column ▸ (the task's own board's columns), Move to project ▸ (signed in, another board) and Move to trash;
also on Shift+F10 and the Menu key, with arrow keys inside and → / ← for the submenus. The panel shows each property
as one "label | value" row; the column is changed from the menu or by dragging, fields are added in Settings → Board
→ Fields, and Move to project / Move to trash stay at the panel's foot whatever it is scrolled to.

## After 1.1.0: cards, column history and fields in the trash

**D93 — A card shows priority as a coloured pennant, without its word.** Asked by the user, with the colours: Urgent
dark red (`status-red`), High light red (`highlight-red`), Medium yellow, Low sky blue (`highlight-blue`), replacing
D91's word on an orange-to-blue swash. The flag is inked and filled with the colour, so it reads on every card wash in
both themes (in night, where the highlighters darken, Urgent is the brighter red); the word stays in its tooltip and
for screen readers. The task panel and the right-click menu keep the words.

**D94 — A task's column changes are recorded on its timeline.** Asked by the user: from which status to which, and
when, shown at the foot of the task panel. Agreed with the user: each change is a `board_task_updates` record with
three new keys (`kind` `"move"`, `from_column`, `to_column`: the columns' names as they were then, so a renamed or
deleted column still reads right), rather than a new entity: new keys of an existing entity need no protocol bump and
no server deployment (D89's rule; migration 0007 does what 0006 did for the rows it finds), the record syncs and
merges like any update, and moving the task to another project carries it with the other updates. Its text, "Moved
from “A” to “B”.", is what Workdesk 1.1 shows (as a plain update). Core's `move_task` records it whenever the column
changes — a drag, the card menu, My Board, Claude — and not for a new place in the same column, a restore from the
trash or the sync's repair of a task whose column is gone. It is the app's record: the panel lists it apart (Status
history, newest first, read-only), the Updates list leaves it out, core refuses to edit or delete it, and MCP shows it
as `column_change`. Moves made before 1.2 were never recorded, so older tasks start with an empty history.

**D95 — The card's new order.** Asked by the user: a row of marks (project icon, priority pennant, type), the title
(3 lines), the source (2 lines instead of one line beside the due date), then assignees and due date. Two choices
were left: the project icon stays on My Board only (D90 — on a project's own board every card would carry the same
icon), and the custom fields marked "Show on card", which the user's sketch did not place, go between the source and
the last row, so the setting keeps working.

**D96 — A deleted custom field goes to the Trash.** Asked by the user, replacing Settings → Board → Fields →
"Deleted fields". The Trash view gets a "Fields" kind (a module may now register several trash sources): a field is
listed with its board and the time its `deleted` flag was stamped, like a task; Restore brings it back with its
values (refused, with the reason, when another field took its name or the board is full), and Delete forever purges
it and every task's value of it (`board_purge_field`), with the shared-project warning tasks have. No protocol
change: purging a field and its values was already part of protocol 3 (`docs/sync-protocol.md` → Entities). The MCP
server still has no tool to delete a field, so it gets none to purge one.

## After 1.2.0: card borders and a wider task panel

**D97 — A card's border takes its priority's colour.** Asked by the user. The colours are the pennant's (D93): Urgent
`status-red`, High `highlight-red`, Medium `highlight-yellow`, Low `highlight-blue`; a card without a priority keeps
its ink border, and the dragged copy keeps the colour. The pennant stays: it carries the priority's name for screen
readers and in its tooltip, and a reader who can't tell the colours apart still has its shape. The lighter borders
(High, Medium) are softer than ink on paper; they say "this card has a priority" at a glance and the pennant says
which.

**D98 — The task panel is half the window, in two columns once it is wide.** Asked by the user: 50% of the window,
and a layout that uses the width. The panel is `max(640px, 50vw)`, so windows under 1280px keep the old 640px panel
rather than squeezing the description. Its body is a container query: under 700px it is the one column it was; from
700px (a panel of about 744px, a window of about 1490px) the title spans the top, the description and updates take
the left column and the properties, captions and status history a 288px side column, each property's label above its
control so the column needs no 128px label gutter. The DOM order stays title, properties, description, updates,
history, so keyboard order is the same in both layouts.

## After 1.2.0: invitation emails, links and project roles (protocol 4)

**D99 — The sync server emails invitations.** Asked by the user, replacing D68's "the server sends no email". With
`SMTP_*` set (the operator's Gmail account through an app password), inviting an address sends it one email: HTML and
text, in the inviter's app language (`locale` in the request: en, vi, zh), naming the project, the inviter (replies go
to them) and the role, with one button to `<PUBLIC_URL>/invite#<project id>`. The template is the app's paper look in
inline styles (email clients ignore stylesheets), with the icon from the website. The email goes out in the
background after the invitation commits, so a slow or failing SMTP server never fails or slows the invitation; the
answer's `emailed` only says that one was queued. Limits keep the server from being a way to flood an address or to
use up the mailbox's daily quota: 3 per address, 20 per inviting account, 50 for the server, each refilling slowly.
Inviting the same address again sends the email again (the owner's "resend"), within those limits. Logs name the
project, never an address; an SMTP failure is logged by kind and reply code only (a server's text may quote the
address). `workdesk-server --send-test-email` checks the settings on a host. Without `SMTP_HOST` nothing changes.

**D100 — Project roles: owner, manager, developer; developers only see their tasks (protocol 4).** Asked by the user,
who chose the details: a developer changes everything on the tasks assigned to it and creates tasks (assigned to
itself), but deletes none and can't change columns, types, people or fields; a manager does everything an editor did
(editors become managers); only the owner manages the project and its members. "Only sees" is enforced by the server:
a developer's pull carries other tasks and their updates and field values as **hidden** records (no data), and its
pushes of them are refused, so neither the app nor Claude (MCP) on its computer can read them. A task is assigned to a
member through the member's **person**, a `people` record with a deterministic id (UUID v5 of the project and
`people/member/<user id>`) that the server writes when the member joins, so assignments need no new entity and old
clients see an ordinary person. Visibility follows `assignees`; when they change, or a member's role does, the
server re-numbers the affected records so the next pull shows or hides them (a pull is by sequence number and could
not otherwise know). Hidden records remove local copies without pushing and without remembering a purge, so a task
comes back when it is assigned again. This changes what a client must understand, so it is protocol 4 (server first);
a version-3 developer gets `426` ("update Workdesk") rather than data it would mishandle. Roles are stored additively:
managers keep the role `editor` and developers get `project_members.developer`, so the previous server binary still
runs after a rollback, at the cost of reading developers as managers until it is redeployed (DEPLOY.md).

**D101 — `workdesk://project/<id>` links through a page on the website.** Asked by the user: the email's link opens the
project when Workdesk is installed and goes to the download otherwise. An email can't know what is installed, so it
links to `https://workdesk.thuongnm.info.vn/invite#<id>`, a static page that asks the browser to open
`workdesk://project/<id>` and goes on to `/#download` when the page is still in front 2.5 s later (the app, or the
browser's "Open Workdesk?" prompt, takes the focus). The id stays in the fragment, which no server sees. Firefox
shows an error page for an unknown scheme and the site's CSP allows no frame to try it in, so there the page only
offers both buttons. The app registers the scheme with Tauri's deep-link plugin (installers on Windows and macOS, at
start for the AppImage, a `windows.protocol` extension in the Store package) and runs as a single instance in release
builds, so a link reaches the running app, which comes to the front. Opening a link joins the project when this
account is invited (the button was the yes) and shows its board once the sync brings it; signed out, it asks to sign
in and opens it afterwards.

**D102 — The server keeps serving protocol 2.** The rule is to serve `N` and `N − 1`; serving 2 as well cost nothing
(the code paths and their tests stay as they are), while dropping it would only have cut off very old copies (0.1.x)
and rewritten many tests.

## After 1.3.0: drawings (protocol 5)

**D103 — Drawings are a module of their own, written for Workdesk.** Asked by the user ("vẽ", then "như draw.io",
then "như excalidraw"), who chose a self-written editor to keep the app light over embedding Excalidraw (MIT, but
about 2.5 MB of JavaScript plus fonts to host, its own toolbars and hex colours) or draw.io (a whole web app). tldraw
was ruled out by its licence. A third module beside Board and Notes ("Drawings"; "Bản vẽ", "绘图"): a list of
drawings and an infinite sheet laid out like Excalidraw (tool bar at the top, properties on the left), with
draw.io-style shapes (cylinder, document, actor …) beside Excalidraw's rectangle, diamond and ellipse. Elements are
SVG; shapes and arrows are drawn by rough.js (already a dependency) and freehand strokes by `perfect-freehand`
(MIT, a few KB), the only new dependency. Only the personal profile has drawings, like notes; sharing them in a
project is a team feature and waits for a request.

**D104 — One sync record per element, its properties in separate columns.** A drawing (`drawings`) holds a title
and a pin; each stroke, shape, arrow or text is a `drawing_elements` row whose `geometry`, `style`, `text`,
`binding`, `sort_key` and `group_id` are separate columns, so the per-field merge (`field_hlcs`) keeps a move made on
one device and a text edit made on another. Storing a drawing as one JSON document would have lost one side of every
concurrent edit. Element ids are made by the client (UUID v4): the UI draws at once without waiting for the store,
and undo re-creates an element under the same id. `kind` (stroke, shape, connector, text) never changes after
creation.

**D105 — Arrows store what they connect, not their path.** A connector's `binding` names the element and side each
end is attached to (or a free point) and its route (straight or elbow); the path is computed when it is drawn, so
moving a shape writes that shape only. Deleting a shape deletes the connectors bound to it in the same operation (one
undo step); a connector whose end is gone because of another device is hidden.

**D106 — Drawings need sync protocol 5.** Two new entities, `drawings` and `drawing_elements`, in the personal
workspace only (like `notes`); the server is deployed before an app that sends them (D58), and keeps serving 2–4.

**D107 — Size limits and erased elements.** Checked by core before anything is stored, like D59: a title of at most
500 characters, `geometry` at most 128 KiB, `text` at most 10 000 characters, at most 10 000 live elements per
drawing. Erasing an element sets its `deleted` (undo clears it), so erasing and undoing sync like any edit; elements
erased more than 7 days ago are purged when their drawing is opened, so the table does not grow forever. Purging a
drawing purges its elements in the same transaction, each a purge record of its own.

**D108 — Colours in drawings are palette roles, plus `ink`.** Strokes and text use `ink`, `pencil`, `blue`, `green`,
`red` or `orange`; fills use the highlighter of a role (DESIGN.md → Palette roles in drawings), so a drawing follows
the theme. The coloured inks are new tokens (`pen-*`, ≥ 4.5:1 on canvas and surface in both themes) because the
highlighters are too light for strokes and `status-red` is too light for text. Exports (SVG, PNG) use the paper
values.

**D109 — Text is laid out by the UI, not by the browser's HTML.** Text inside shapes and on arrows is wrapped with
`measureText` into SVG `<text>` / `<tspan>` lines instead of an HTML `foreignObject`, so an exported SVG or PNG looks
like the screen.

**D110 — Claude reads drawings as text and draws diagrams from nodes and edges.** `drawings_get` describes a drawing
(each shape with its text and position, each arrow as "A → B: label", freehand strokes by count and extent);
`drawings_diagram` takes nodes and edges and lays them out in layers (a small Sugiyama-style layout in core, no new
crate), to the right of what the drawing already holds; text widths are estimated in Rust and the UI wraps the text
when it draws. There is no tool that deletes a drawing for good (D60).

**D117 — Claude names drawing elements like tasks, and gets plain text back.** `drawings_get` answers with a text
description, not JSON: it is meant to be read, and a drawing's raw geometry (stroke points) would only spend tokens.
In `drawings_edit`, `drawings_erase` and the ends of `drawings_draw` arrows an element is given by id or by its exact
text (case-insensitive, only when unique), extending D2 to elements; ambiguous text is an `Ambiguous` error. No tool
brings an erased element back: the app's undo does that.

**D118 — What Claude draws looks like what the app draws by default.** `drawings_diagram` and `drawings_draw` return
the new elements' ids (in input order) and the box they cover, so Claude can place or edit more next to them. A
diagram goes 160 px to the right of the content already there, level with its top; its edges are elbow connectors,
`drawings_draw` arrows straight ones. New elements get the app's defaults (ink, sloppiness 1, medium width and
handwriting) with a solid fill when one is asked for, and keys above the current top. Core cannot measure the fonts,
so a shape's size comes from an estimate (8 px per character, 24 px per line, wide characters double, at least
140 × 56); the app wraps the text when it draws it.

## After 1.3.0: the admin page

(D103–D110 and D117–D118 are the Drawings module's, decided on its own branch; D111–D112 are under Architecture.)

**D113 — An admin page on the website, with its own password accounts.** Asked by the user: one page,
`https://workdesk.thuongnm.info.vn/admin`, to see how many people visit, download and use Workdesk; read-only (no
editing or deleting accounts: that stays the manual procedure of DEPLOY.md). The page is a static file of the website
(`site/admin.html`, same CSP, no build step) calling `/v1/admin/*` on the sync server, which nginx already proxies, so
nothing on the host but the binary and the website changes. The routes are not versioned and not part of the sync
protocol: the website calls them, not the app. Operators are not Workdesk users (no Google account involved): a
username and an argon2id-hashed password, created on the host with `workdesk-server --set-admin-password <username>`,
which reads the password from standard input; `scripts/create-admin.sh` asks for it locally and pipes it over SSH.
No password is ever in the repository, which is public. A sign-in is an opaque token in an `HttpOnly; SameSite=Strict`
cookie limited to `/v1/admin` (`Secure` behind https), stored hashed, valid 12 hours; every `POST` takes JSON, which a
cross-site form cannot send. Sign-in and password changes are limited to 5 a minute per address, an unknown username
costs the same argon2 check as a wrong password, and neither the username of a refused attempt nor any password is
logged. Changing the password signs out the account's other sessions; setting it on the host signs out all of them.
The interface is in Vietnamese: its only readers are the operator. Release downloads come from GitHub's public API
(`download_count` per file, totals since the release, no daily history), read at most every 15 minutes
(`STATS_GITHUB_REPO`, `none` to turn it off); `latest.json` is counted apart as "update checks".

**D114 — The website counts visits and download clicks anonymously.** Asked by the user. The privacy policy promised
"no analytics", so the counting is designed to be describable in one honest paragraph there, which now replaces
that promise: the pages send one beacon when they open and one per download click (`/v1/stats/event`, same origin,
`sendBeacon`); the server keeps only totals per UTC day — views per page (`/`, `/privacy`, `/invite` only), visitors,
clicks per system (Windows, macOS, Linux only) — and stores no address, user agent, cookie or identifier. Visitors
are told apart within a day by a salted hash of address and user agent kept in memory, the salt random and replaced
each day, so the number is "different visitors per day", summed over days, and a restart may count a visitor twice.
Do Not Track and Global Privacy Control are honoured in the page and on the server, robots that say so and requests
over 60 a minute per address are dropped, and the endpoint always answers `204` so it reveals nothing. A third-party
analytics service was not considered: it would contradict the policy and add a script origin to the CSP.

## After 1.3.0: general notifications and running in the background

**D115 — A "General" tab in the bell, fed by events the sync server records.** Asked by the user: general
notifications, such as being assigned a task. Chosen with the user: the bell gets a General tab (All / General /
Invitations / Updates / Due) for three kinds: a task assigned to you by another member, your role changed by the
owner, and your removal from a project. This replaces two points of D80's "Not built": operating-system
notifications (D116), and activity from other members, limited to what concerns you. Who changed what in general and
@mentions are still not built.
- **Where the events come from.** Considered: (1) the client spots a task newly assigned to its member person while
  it applies pulled records; (2) the server records an event when it stores the change. Chose 2, with the user. The
  client sees only the device that wrote a record, not the account, so (1) could not say who assigned the task, would
  announce your own assignment made on another of your devices, and would announce history whenever records arrive
  again (a new device, a full re-pull, a developer seeing a task again). The server knows who pushed. It records an
  event in the transaction of the change, and never for what an account does to itself.
- **Protocol.** `GET /v1/notifications?after=<seq>` goes into protocol 5. Version 5 is not released or deployed yet,
  so there is no new version. Nothing in push or pull changes. A server without the endpoint answers `404`, which a
  client reads as no events. Events are kept 30 days. They are inserted last in their transaction, under one
  advisory lock, so they become visible in `seq` order and a client that follows `seq` never skips one.
- **On the client.** Each sync cycle fetches the new events into a local, never-synced `notifications` table
  (migration 0009). Read marks are kept per device, like the rest of the bell (D80), but in the database instead of
  localStorage, so they follow the profile. The first fetch on a device records its time (`notifications_since`);
  events created up to then are history: never announced, and read when more than a day older than that time. A time,
  not "the first page", because a long history spans several pages and cycles. The UI likewise toasts only events
  created after it first listed them (minus 5 minutes for clock skew). A row shows the task's and project's current
  names when they are still here, and the recorded ones otherwise.

**D116 — Workdesk keeps running in the tray and shows system notifications.** Asked by the user ("chạy ngầm, để có
notification sẽ show thông báo"). Chosen with the user:
- **Closing the window hides it into the system tray**, on by default (Settings → Background & notifications), so
  sync goes on. The first time, a notification says where Workdesk went. The tray menu has Open and Quit. On Linux
  the tray needs the AppIndicator library. Without it, Workdesk runs without a tray and closing the window minimises
  it instead. On macOS a click on the Dock icon brings the window back.
- **Starting with the computer**, off by default, hidden in the tray (`--background`, `tauri-plugin-autostart`);
  without a tray it starts minimised instead. An update's restart passes `--background` on (on Windows through the
  installer), so before installing, Workdesk sets `background.showAtNextStart` and the next start shows its window
  and clears it. The Microsoft Store copy does not offer starting with the computer yet: an MSIX package can't use
  the registry's Run key and needs a `StartupTask` in its manifest.
- **System notifications** (`tauri-plugin-notification`), shown by the Rust side so they work while the window is
  hidden: General events, new invitations, and one daily reminder at 9:00 local time (or at the first check after
  it) of the tasks overdue or due today. General events and invitations are announced only while the window is not
  in use, because the app shows its own toast otherwise. The due reminder is always shown, as nothing in the app
  announces it. Each of the three kinds can be turned off. A click focuses the window and opens the task, or the
  bell's tab (`workdesk://notification-open`). The text follows the UI's language (`app_set_locale`).
- These preferences belong to the computer, not to a profile: they are kept in the local database's `app_settings`
  (`background.*`) whatever profile is active.

## After 1.4.0: task codes, source detail, pictures, members-only assignees and who did what

**D119 — Every task has a number on its board, and a code.** Asked by the user: "GBI-00011", the board's code and the
task's number, counting up. Numbers are per board (a project's code names it, so `WEB-00011` and `DSN-00011` can both
exist), padded to five digits (more when needed), and a board without a code — the personal board, a project from
before codes — shows `#00011`. A number is never given twice on a board, trashed tasks included, and a task moved to
another project gets that project's next number (it is a new task there). Offline-first makes the count hard: a
device numbers the task it creates at once (the highest it holds + 1), and on a synced board the server, which sees
every task, keeps that number or gives the next free one, and numbers what older versions push without one; a
developer holds only part of a project, so its provisional numbers are often replaced a moment later. The other way,
waiting for the server before showing a code, would leave tasks made offline without one. Migration 0008 numbers the
existing tasks in creation order at the lowest stamp (the server's numbers, the same unless a device holds only part
of a board, win when they arrive). A code is a task reference like an id or a title (D2): `WEB-11`, `WEB-00011` or
`#11`, and without a board a code names the board whose code it starts with, so Claude can say "close WEB-11". The
search box finds a task by its code, or by the number alone (`11`); the code is on the card's row of marks and at the top of the panel, where a
click copies it.

**D120 — A task's source detail.** Asked by the user: the task as its source has it (a ticket's text, an email…),
Markdown, under the description as a button only — "Show source detail", or "Add source detail" when there is none —
that opens it in a wide dialog, rendered and edited in place like a note. It is a field of the task (a new key, no
protocol bump, D89), at most 100,000 characters, which Claude reads and writes through the MCP tools (task lists say
only whether there is one). Developers edit it on their own tasks like the rest. The source itself moved there too, out
of the properties (asked by the user after the first build): under the description sit the source's link field and,
on the same line, the source detail's button, since the two say the same thing about the task.

**D121 — People's pictures come from the members' accounts.** Asked by the user: an account's picture is its Google
picture, taken by the server at sign-in, or one the user uploads in Settings → Account; it shows on the account's
member person in every project, on the cards and in the panel. The app shrinks an upload to 96×96 (WebP, else JPEG;
at most 32 KB); the server keeps both pictures and writes the one in use into the member's person on every project, so
a picture syncs like any other field, with no file storage (like a project's icon, D88). The people typed on the
personal board have no picture: nobody owns them. A task's assignees carry no picture; the UI looks it up among the
board's people, so a task list doesn't repeat it.

**D122 — Who created a task, wrote an update or moved a task is recorded.** Asked by the user, for the history in the
panel. A task keeps its creator and an update its author, each as a name and, on a project, the member's person (for
the picture and so a renamed member still matches); a column change is now signed too. The name is the signed-in
account's, the AI app's name through the MCP server (the store's author, taken at the handshake as for updates,
D111: "Claude", "Cursor"…), and nobody on the local profile, where there is one person anyway. The panel says
"Created … by Ada" and puts the name under each status change and update.

**D123 — A project assigns tasks to its members only.** Asked by the user: typing a free name on a project is gone;
its Assignees field lists the members not yet assigned, and core refuses any other name with a message that lists
the members ("invite them first"). The personal board keeps typed names. The server enforces it for every version: it
refuses a person a client creates in a project, drops ids that aren't the project's people from a pushed task, and
once at start removed the free-text people that projects had (their tasks lost those assignees, as the user chose). A
former member stays on the tasks they had until someone removes them, but can't be given new ones; moving a task to
a project keeps the assignees who are members there.

**D124 — The description is edited like a note.** Asked by the user ("Markdown like the notes"): it already was
Markdown, rendered and edited on click; it now uses the note's editor — prose-sized, the caret where you click, saved
a moment after you stop typing and when you leave it — instead of the smaller field that saved only on leaving. The
source detail's dialog works the same way.

## After 1.5.0: the Report

**D125 — The Report is put together from what the database already keeps.** Asked by the user ("when I open it I
know what I did today on the tasks"; then by day, week, month and custom range). A fourth module, **Report**, lists
the tasks something happened to in a period, on every board, each with its events: created (`created_at`,
`created_by`), moved and updates written (the timeline, D94, by `at`), fields edited and trash moves (the wall time of
each field's stamp in `field_hlcs`). No activity log was added: an append-only log of every change would have to sync
to show work done on another device, so it would be a new entity, a protocol bump and a server deployed first, and it
would start empty. Built from synced data, the report needs none of that, reads the same on every device and covers
the days before it existed. The price, said in the view and the MCP tool: an edited field shows its last edit only,
without the old value, and without an author (a stamp names a device, and the MCP server shares the app's device).
Rules where the spec left room: changes within a minute of a task's creation belong to creating it; the column (moves
cover it), the order and the number are not edits; edits of one task less than two minutes apart with nothing
between them are one event; a move counts as finishing the task when its column, found by name among today's
columns, is a done column; weeks run Monday to Sunday; a report covers at most 366 days; the UI sends the range in
local time and core knows no time zone, except `local_days` for the MCP tool (`report_activity`, `from`/`to` days,
times written with their offset). Filtering by an author keeps only that author's events, so edits and trash moves
show only under Everyone, and the view says how many it hid. The author named in the events is "You" when it is the
signed-in name (or empty on the local profile); someone else's name is written next to the event. **Copy report**
writes Markdown for a daily or weekly report. Measured: 90 ms for 3000 active tasks (release build), so no index.

## After 1.6.0: themes in other styles

**D126 — A theme is a whole style, not only a palette.** Asked by the user: themes "that are the styles of the
design-md-library", like Stripe, IBM Carbon, Dracula and a whiteboard, under other names. Recolouring the notebook
would not have looked like any of them (Carbon is square and flat, Stripe soft and light), so the parts of the style
that were fixed became theme variables: four new colour roles (`line` for frame strokes, `primary` / `on-primary`
for the primary button, an "on" switch and the focus outline, `accent` for "this one" — the selected item and the
focus swash — which `highlight-yellow` used to double as), the three font roles with a size scale for the handwriting
role and a title weight, stroke widths, the three shadows, the hover / press offsets, the swash heights, the focus
line style, the dot grid and the spine holes (DESIGN.md → Themes). Paper and night keep their values and render pixel
for pixel as before. The generated paper block now matches every `[data-theme]` instead of `[data-theme='paper']`
(D53), so a theme nested inside another starts from paper, not from the outer theme; theme blocks list only what
differs. rough.js doodles follow too: a clean theme gets them as one exact stroke at ¾ width (same seeds, cached
per style), because a wobbly icon in a square Carbon frame reads as a mistake. The four themes, one variant each
(the user's choice; System still switches between paper and night): **Indigo** (Stripe), **Blueprint** (Carbon),
**Nocturne** (Dracula, which the library doesn't have; the scheme is MIT) and **Whiteboard** (Miro, the user's pick
for "Vertical Whiteboard Timeline", which the library doesn't have either). Names chosen by the user and not
translated, like Paper's look itself. They are inspired by, not copies of, the brands: their own names, no logos or
brand gradients, a generic indigo `#4f46e5` instead of Stripe's, free fonts for the proprietary ones (Inter for
Sohne, Be Vietnam Pro for Roobert; IBM Plex is open), all bundled with their Vietnamese subsets. Where a source's rule
and the app's differed, the app's needs won: Indigo's titles are light (300) but labels stay 400 for legibility at
14px; Whiteboard's tags are 8px rounded, not pills, because the same `swash` shape frames code blocks.

**D127 — What a theme does not change.** The stored choice keeps its key and its old values (`workdesk.theme`:
`light` / `dark` / absent, D54) and adds the theme names, so nobody's choice changes on update; `theme-boot.js` maps
the same names (a test runs it against the store for every choice). A drawing's sloppiness, fonts and exports stay
the drawing's (exports always use paper, D108). Layout, spacing and behaviour are the same in every theme: a
theme is variables only, so a component can't be "fixed for one theme" and a new component works in all six.

## After 1.7.0: the drawing sheet

**D128 — Strokes keep their points; typing and dragging inside a shape work as in Excalidraw.** Asked by the user
("the drawing isn't accurate"). A freehand stroke stores the points it was drawn with (one decimal, at least a screen
pixel apart), because perfect-freehand draws a thinned-out stroke differently; a stroke is a few KB instead of a few
hundred bytes, and only one over 5 000 points or 100 KiB is simplified to fit D107's limits. A double-click, or the
Text tool, inside a shape types that shape's label even when it is unfilled (Excalidraw's text container), and on an
existing text edits it; elsewhere it starts a free text. A press inside the selection's frame drags the selection
(Excalidraw's common bounding box); a click there clears it. An unfilled shape is still picked by its outline when it
is not selected (D103).

## After 1.7.1: AI app marks

**D129 — An AI app's work carries its mark.** Asked by the user ("when Claude updates, add the Claude logo; it could
also be ChatGPT or Gemini"). Where the task panel (updates, status history, "Created … by") and the Report (its lines
and author tabs) name who did something, an AI app's name gets its mark: Claude's and Gemini's own logos (Simple
Icons' paths, in `pen-orange` and `pen-blue`, the text's colour on a swash), and for Codex and ChatGPT a hand-drawn
sparkle, because OpenAI's logo is not offered for this kind of use (Simple Icons removed it at OpenAI's request) and
the repo is public. The UI recognises the names the MCP server signs with (D111): "Claude", "Gemini …", "Codex",
"ChatGPT" or "OpenAI…", and only without a person, which an AI app never has (D122), so a member called Claude keeps
their picture. Nothing new is stored or synced, so older entries get the mark too; before 1.3.0 every MCP app signed
as "Claude" and shows Claude's. Other apps (Cursor, VS Code…) keep their name alone, and an account itself named
"Claude" on the personal board, where nobody has a person, would show the mark: accepted.

## After 1.8.0: Tools

**D130 — The tools run in the UI and keep nothing.** Asked by the user: a **Tools** module of developer utilities
(converters, text, encoders / decoders, formatters, generators, graphic, testers; 30 tools, grouped and ordered as the
user listed them). They hold no data, and Claude can do all of them itself, so D1 (core owns the rules, one code path
for the UI and Claude) has nothing to share: each tool is TypeScript in `app/ui/src/modules/tools/<id>/` (a pure
`logic.ts`, tested with vitest, and a view) and runs offline, in the app and in the browser preview alike. No core
code, table, sync, protocol change or MCP tool. What is typed into a tool stays in memory while the app runs (leaving a
tool or the module and coming back finds it) and is never written to disk, because it may be a token, a password or a
key; only the open tool and a tool's options are remembered, on this computer (localStorage, like the board's sort,
D76). A tool's view and its libraries load the first time it is opened, so the app starts no slower; a library must run
under the app's CSP (`script-src 'self'`, so no `eval`; WebAssembly since D134), which `vite dev` does not enforce. A
tool's text lives beside it (`<id>/strings.ts`, en / vi / zh) and is gathered into `S.tool`, so a missing translation
still fails the typecheck. The one command the tools need is `files_save`: the bytes, sent raw as the request's body
(not JSON, so a file of hundreds of megabytes costs no base64), to the path the save dialog returned (D61), which
travels in a header; text goes as its UTF-8 bytes too, so it is written exactly instead of NFC-normalised like every
IPC string. (A batch of files has a second command, `files_save_to_folder`, D133.)

**D131 — JSONPath is our own RFC 9535 evaluator; libraries are checked for what the webviews can run.** Left open by
the plan (it named jsonpath-plus). jsonpath-plus evaluates filters either with `new Function` (blocked by the CSP) or
with its own safe evaluator, but its build is full of regular expressions with the `v` flag, which Safari only reads
from 17 on, so the JSONPath tool would fail to load in an older macOS webview. RFC 9535 is small and exact (filters,
comparisons without coercion, `length` / `count` / `match` / `search` / `value`, Normalized Paths), so the tool carries
its own evaluator, tested against the RFC's examples, over the JSON tool's parse tree (big numbers keep their digits).
A user's regular expression in `match()` / `search()` can backtrack for ever, so a query runs in a worker that is
stopped after a moment, as the Regular Expression tool does. The same check applies to every library a tool adds: no
`eval` or `new Function` on the path the tool uses, no syntax newer than the webviews (`v`-flag regexes, …), and no
workers built from `blob:` URLs (fflate's async API makes them; the tools use its synchronous API, in their own
worker when the input is big).

**D132 — Where two formats disagree, a converter keeps the data and says what it changed.** Left open by the plan.
Work that can take long (a regular expression, a JSONPath query, a comparison, formatting SQL, hashing or gzipping a
file) runs in the tool's own worker through one runner (`tools/lib/workerRunner.ts`): a new input or Cancel stops the
run in progress, a time limit stops one that may never end, and where workers don't start the same work runs on the UI
thread. YAML → JSON resolves anchors, aliases and `<<` merge keys; several documents become an array; `.inf` and
`.nan`, which JSON can't hold, become `null`; a key that isn't a string becomes its JSON text (`~` → `"null"`, a list
or map → compact JSON); each of these says so in a note. JSON → YAML quotes the strings a YAML 1.1 reader would take
for something else (`yes`, `on`, `0755`). Numbers keep the digits they were written with both ways. The SQL keyword
case also applies to data types and the dialect's own functions (`VARCHAR`, `COUNT`), not to names. The cron reader
takes what cron-parser runs (five fields, or six with seconds first, and the `@` macros) and refuses `W`, `H` and
`L-n` with a message, rather than accepting what would never run. The XML formatter leaves mixed content, an element
holding only whitespace and `xml:space="preserve"` exactly as written, so formatting never changes the data.

**D133 — The graphic tools use the webview's own image code; files come in by drop or paste, and batches go to a
folder.** Left open by the plan. An image is decoded by the webview (an `<img>`, so a tool opens what the system shows,
and a photo comes upright from its EXIF orientation) and written through a canvas: PNG and JPEG everywhere, WebP only
where `toBlob` really writes it, which WebKitGTK 2.52 does not, so Linux isn't offered it. A JPEG gets white under
transparency, no output keeps metadata, a HEIC photo is named from its first bytes as one this system can't open, and a
canvas over 100 megapixels or 16,384 px a side is refused with a message. The Image Converter takes 200 images at a
time and holds what it made until saved, at most 1 GiB together: past that the rest wait, unconverted, with a message,
and removing an image lets them through; new options let the old results go first. Several results are saved into one
folder picked once: `files_save_to_folder` creates each as a new file and never replaces one (a taken name becomes
`name (2).ext`), and it refuses a name holding a folder, so nothing lands outside the folder that was chosen. The
window's native file drop is off (`dragDropEnabled: false`), so the page receives dropped files as a browser does: a
tool's drop zone takes them, and anywhere else a drop does nothing (a guard stops the webview from opening the file).
The webview only ever holds files the user dropped, pasted or chose, and no command reads a path. Certificates are read
by our own strict DER reader, not `@peculiar/x509` (it patches the global `Reflect` through `reflect-metadata` and
brings about ten packages) or `pkijs` (large), since the tool only reads: names and serials are shown as OpenSSL shows
them, and the reader agrees with `openssl x509` on the 112 system CA certificates and on live server chains. It says
plainly that signatures are not verified (no trust store, no revocation check); private keys, requests, PKCS#7 and PFX
are named and refused, PFX with the `openssl` command that extracts the certificate. QR codes are made with `qrcode`
and drawn by the tool (one SVG path; a PNG exactly the size asked for), and read with `jsqr` in a worker, at up to
1,600 px and once more at up to 3,200 px; a code in another encoding is decoded by its ECI (Latin-1 by default), and a
link opens only when clicked, and only over http(s). The colour blindness simulation is Machado, Oliveira and Fernandes
(2009) in linear RGB, in 10 % steps of severity, with achromatopsia blending towards luminance.

**D134 — XML is checked against an XSD by libxml2 compiled to WebAssembly, which the CSP now allows.** Chosen by the
user from the plan's options (WebAssembly in the UI; libxml2 in Rust; no XSD). The webviews have no XSD validator and
no JavaScript one is complete, so the XML / XSD tool runs xmllint itself through `xmllint-wasm`, pinned to 5.3.0
exactly because the tool reads xmllint's report (one `file:line: kind : message` line per problem, a parse error
followed by the text around it and a caret) and an update has to be checked against it. `script-src` gains
`'wasm-unsafe-eval'`, which lets the page compile WebAssembly and nothing more: `eval` and `new Function` stay blocked,
and the `.wasm` file (779 kB, 278 kB gzipped, fetched only when the tool opens) comes from `'self'` like every script.
The library runs each check in a worker of its own, started from the tool's worker, so the runner (D132) stops it with
the rest when a new input comes or after 20 s; where the tool's worker can't start, the page calls the library
directly, without the time limit. xmllint gets 16 MiB and may grow to 512 MiB; more than 20 MB of input (XML, schema
and included files together) is refused, and running out of memory is reported as that. It is run as
`xmllint --schema schema.xsd --noout document.xml` over an in-memory file system holding only those two and the files
added under "Included files", by the name the schema's `schemaLocation` gives them (the tool lists the plain names it
refers to that are missing); so nothing is read from the disk or the network, no DTD is loaded and no entity is
expanded. A schema that doesn't compile is the schema's problem, with the files it lacks named; otherwise the XML is
either not well-formed or breaks the schema, each problem with its file and line. In `vite dev` the library is kept out
of dependency pre-bundling, because it finds its worker and `.wasm` next to itself.

## After 1.9.0: submitting to the Microsoft Store

**D135 — A release reaches the Microsoft Store from CI, with no approval step.** Asked by the user, who submitted each
version by hand (D84). The MSIX workflow's second job submits with the Microsoft Store Developer CLI (`msstore`, pinned
with the action that installs it), the tool Microsoft documents for this; the submission API under it needs a Microsoft
Entra application with the Manager role in Partner Center, which works with the Individual account. The job runs in a
GitHub environment, `microsoft-store`, that holds the Partner Center credentials, so no other job, workflow or pull
request can read them, and lets only `main` and `v*` tags use them. It first waited for the owner's approval, the
moment to try the test copy; the owner chose to drop that, so a tag goes to certification without anyone trying the
package (the environment can take a reviewer again). A run by hand can stop at a draft. It uploads the package into a
new submission made from the last published one and sets **What's new**, in every listing language, from the release
notes as plain text cut to the Store's 1,500 characters at a whole line, with a link to the full notes. The CLI
replaces a submission's whole JSON, listings included, so the JSON is edited in Node (PowerShell's `ConvertFrom-Json`
rewrites date-like strings), the listings are read back and compared before anything is sent, and the JSON, which holds
upload URLs, is never printed in the public logs. The CLI's telemetry is turned off.

## After 1.9.0: the status in the task panel

**D136 — The task panel changes the column again, as "Status".** Asked by the user, which takes back the part of D92
that removed the panel's Column row: the first property row is **Status**, a select of the task's own board's columns
(on My Board, a project's task: its project's), and choosing one moves the task to that column's top, the same move as
the card menu's Move to column, so the status history and the column counts follow. A developer may use it, as they
may drag a card. The hint under a project's Assignees ("Only the project's members can be assigned…") is gone, also
asked by the user: the list offers members only, and core's refusal still names them (D123).

## After 1.10.1: finished tasks go to the trash

**D137 — Finished tasks move to the trash after 3 days without a change.** Asked by the user, with the time as a
setting (Settings → Board → Finished tasks: never, 1, 3, 7, 14 or 30 days). A task counts when its column is a done
column and neither the task, its updates, its field values nor the column changed for that long; the column is
included so that marking an old column as done does not empty it. Restoring a task starts its days again, and nothing
is purged. Chosen with the user:
- **Only the personal board and the projects this account owns.** A project's trash is shared, so a member's computer
  does not clean up someone else's project.
- **The days count from when the clean-up was first on in the database** (`board.autoTrashSince`), so updating the app
  does not trash months of finished tasks at once.
- **The setting is not synced** (`app_settings`; syncing it needs a protocol bump). Any computer that has it on cleans
  up for all of them, and the setting says so.

The app does it (not core's store or the MCP server), a minute after start and then hourly. A signed-in database is
cleaned only within 5 minutes of a successful sync: a trashed task stays trashed even when another device edited it
(D69), so the newest changes must be here first. Offline, it waits.

## Verification (2026-12-02, WSL2 / Ubuntu, WSLg)

- `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all` (42 tests),
  `pnpm ui:check` (typecheck, lint + design/contrast checks, 46 UI tests) and `pnpm tauri build --debug` (deb, rpm,
  AppImage): all clean.
- Real app (X11 via XWayland, driven with XTEST): first run seeds the five columns; `C` → title → Enter creates a
  task; mouse drag moves it to Inprocess (persisted — confirmed through MCP); `workdesk --mcp` against the same
  database created a task while the window was open and it appeared on the board within 1 s; Settings → MCP
  shows the real path.
- `workdesk --mcp` stdio verified through the debug binary and through the AppImage (FUSE mount and
  `APPIMAGE_EXTRACT_AND_RUN=1`). Process start-up costs ~50 ms CPU. Not verifiable here: Windows (GUI-subsystem
  binary with piped stdio) and macOS — to check on the first release.
- `--config src-tauri/tauri.updater.conf.json` with the key produces `Workdesk_0.1.0_amd64.AppImage.sig`, signed
  by key id C69F65B3BE97B083 (the public key in `tauri.conf.json`). The full update path (feed → download →
  verify → install → restart) needs a published release: see RELEASING.md, "Verifying auto-update with v0.1.1".

## Verification of the 0.1.1 release (2026-12-03, WSL2 / Ubuntu, WSLg)

- The Release workflow built and published v0.1.1. `latest.json` lists 0.1.1 with the release notes and the four
  platforms (`darwin-aarch64`, `darwin-x86_64`, `linux-x86_64`, `windows-x86_64`), each with a signature, and every
  platform URL and the three permanent download links answer 200.
- **Auto-update on Linux, end to end:** the published v0.1.0 AppImage, started with a temporary data folder, found
  0.1.1 ten seconds after start, downloaded and verified it (87 MB), and after **Restart now** replaced its own
  AppImage file and came back as 0.1.1: the database migrated to version 4 (notes), the sidebar has Notes, Settings
  → About shows "Workdesk 0.1.1 is up to date". Its window icon is the new one.
- **Auto-update on Windows** (reported by the user, on their own computer): an installed 0.1.0 updated itself to
  0.1.1.
- Not verified: the update on macOS (the same feed and signatures; to check on a real Mac).
