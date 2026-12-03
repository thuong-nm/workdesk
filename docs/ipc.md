# UI ↔ Tauri contract

The React UI talks to Rust only through `app/ui/src/lib/api.ts` (`invoke` from `@tauri-apps/api/core`). Every
command is a thin wrapper over `workdesk-core`; tests mock `api.ts`. JSON is camelCase. Tauri maps a command
argument `move_tasks_to` to the JS key `moveTasksTo`.

Errors reject with `{ code: string; message: string }` — `code` is one of `not_found`, `ambiguous`,
`column_not_empty`, `invalid`, `storage`; `message` is a readable sentence that says how to fix it.

## Types

```ts
type Color = 'pencil' | 'blue' | 'yellow' | 'green' | 'pink' | 'orange' | 'red'; // palette roles, never hex
interface Column { id: string; name: string; color: Color; sortKey: string; taskCount: number; createdAt: number; updatedAt: number }
interface TaskType { id: string; name: string; color: Color; sortKey: string }
interface Person { id: string; name: string }
interface Task {
  id: string; title: string; columnId: string; columnName: string;
  typeId: string | null; typeName: string | null; typeColor: Color | null;
  source: string; description: string /* markdown */; assignees: Person[];
  sortKey: string; createdAt: number; updatedAt: number; deleted: boolean;
}
type Position =
  | { kind: 'top' } | { kind: 'bottom' } | { kind: 'index'; value: number }
  | { kind: 'before'; value: string /* task or column id */ } | { kind: 'after'; value: string };
interface NewTask { title: string; column?: string; taskType?: string; source?: string; description?: string; assignees?: string[]; position?: Position }
interface TaskPatch { title?: string; taskType?: string /* "" clears */; source?: string; description?: string; assignees?: string[] /* replaces */ }
interface TaskFilter { column?: string; assignee?: string; taskType?: string; text?: string; limit?: number }
interface SearchHit { kind: 'task' | 'note'; id: string; title: string; container: string | null; snippet: string | null }
interface Note { id: string; title: string; body: string /* markdown */; pinned: boolean; createdAt: number; updatedAt: number; deleted: boolean }
interface NewNote { title?: string /* empty or missing → "Untitled" */; body?: string; pinned?: boolean }
interface NotePatch { title?: string /* empty → invalid */; body?: string; pinned?: boolean }
interface NoteFilter { text?: string; limit?: number }
```

Wherever a command takes `column`, `taskType`, `assignee` or `task`, it accepts an id (the UI always sends ids)
or a name (case-insensitive) / exact task title.

## Commands

| Command | Arguments | Returns |
|---|---|---|
| `board_list_columns` | — | `Column[]` |
| `board_list_tasks` | `{ filter: TaskFilter }` | `Task[]` (board order, live tasks) |
| `board_get_task` | `{ task }` | `Task` |
| `board_create_task` | `{ input: NewTask }` | `Task` (default: column "Pending", top) |
| `board_update_task` | `{ task, patch: TaskPatch }` | `Task` |
| `board_move_task` | `{ task, column: string \| null, position: Position }` | `Task` |
| `board_delete_task` | `{ task }` | `Task` (now in the trash) |
| `board_restore_task` | `{ task }` | `Task` |
| `board_purge_task` | `{ task }` | `null` (only from the trash) |
| `board_list_trash` | — | `Task[]` |
| `board_empty_trash` | — | `number` removed |
| `board_create_column` | `{ name, color?: Color, position?: Position }` | `Column` (default: right end) |
| `board_rename_column` | `{ column, name }` | `Column` |
| `board_set_column_color` | `{ column, color }` | `Column` |
| `board_move_column` | `{ column, position }` | `Column` |
| `board_delete_column` | `{ column, moveTasksTo?: string }` | `null`; `column_not_empty` if it has tasks and no target |
| `board_list_types` | — | `TaskType[]` |
| `board_create_type` | `{ name, color?: Color }` | `TaskType` |
| `board_update_type` | `{ taskType, name?, color? }` | `TaskType` |
| `board_delete_type` | `{ taskType }` | `number` of tasks left without a type |
| `board_list_people` | — | `Person[]` |
| `board_list_sources` | — | `string[]` (used Source values, most recent first) |
| `notes_list` | `{ filter: NoteFilter }` | `Note[]` (live notes: pinned first, then most recently updated) |
| `notes_get` | `{ note }` | `Note` |
| `notes_create` | `{ input: NewNote }` | `Note` |
| `notes_update` | `{ note, patch: NotePatch }` | `Note` |
| `notes_delete` | `{ note }` | `Note` (now in the trash) |
| `notes_restore` | `{ note }` | `Note` |
| `notes_purge` | `{ note }` | `null` (only from the trash) |
| `notes_list_trash` | — | `Note[]` (most recently trashed first) |
| `notes_empty_trash` | — | `number` removed |
| `notes_export` | `{ note, path }` | `null`; writes the note's body to `path` (UTF-8, LF), replacing the file |
| `notes_import` | `{ paths: string[] }` | `Note[]`, one per file (title = file name without the extension, body = the file); `invalid` naming the file when one is not UTF-8 or is over 1 MB, and then nothing is imported |
| `search` | `{ query: { text, kinds?: ('task' \| 'note')[], limit? } }` | `SearchHit[]` |
| `settings_get` | `{ key }` | `string \| null` |
| `settings_set` | `{ key, value }` | `null` |
| `app_info` | — | `{ version, dbPath, mcp: { command, args: string[] }, platform: 'linux' \| 'macos' \| 'windows' }` |
| `update_support` | — | `{ supported: boolean; currentVersion: string; reason: string \| null }` |
| `update_check` | — | `{ version, currentVersion, date: number \| null, notes: string \| null } \| null` |
| `update_download` | `{ onProgress: Channel<{ downloaded: number; total: number \| null }> }` | `string` version |
| `update_install` | — | never returns on success (restarts) |

Settings keys: `autoUpdate` (`"true"` / `"false"`, default on).

## Events

- `workdesk://data-changed` (no payload): another process (the MCP server) wrote to the database. The UI
  reloads what it shows. Emitted within ~1 s of the write; the app's own writes don't trigger it.

URLs (task Source, links in descriptions) open in the system browser with `openUrl` from
`@tauri-apps/plugin-opener`.

## Semantics (answers to common questions)

- `assignees` (NewTask/TaskPatch) take names or ids, matched case-insensitively; an unknown name creates a person.
- `board_delete_column` with `moveTasksTo` puts the moved tasks at the bottom of the target column, in their order.
- `TaskFilter.text`: every word must appear (substring) in the title or description, ignoring case and accents.
- `Column.taskCount` excludes trashed tasks. `board_get_task` on a trashed task returns it with `deleted: true`.
- `board_delete_type` returns the number of tasks (trashed ones included) that lost the type.
- Updater commands reject with code `update`. `settings_get` returns `null` for a missing key.
- Wherever a command takes `note`, it accepts an id (the UI always sends ids) or an exact title (case-insensitive).
  `NoteFilter.text` matches like `TaskFilter.text`, in the title or the body. A note's title is one line of at most
  500 characters and its body at most 1 MB (`invalid` beyond). Pinning or unpinning alone does not change
  `updatedAt`. `notes_get` on a trashed note returns it with `deleted: true`.
- The open and save dialogs for `notes_import` / `notes_export` come from `@tauri-apps/plugin-dialog` in the UI; the
  commands only read and write the paths they are given.

## Account & sync

Sign-in, profiles and sync (wire protocol and client rules: `docs/sync-protocol.md`). The UI never sees a token.

```ts
interface AccountUser { id: string; email: string; name: string }
interface AccountStatus {
  signedIn: boolean;                 // an account's database is active (= profile 'account'), also when its session
                                     // has ended (no keychain after a restart, or the server ended it): then
                                     // SyncStatus.state is 'signedOut' and signing in again with that account resumes
  user: AccountUser | null;          // null on the local profile; `name` is "" after a restart (not stored on disk)
  serverUrl: string;                 // last used / default "https://workdesk.thuongnm.info.vn"
  profile: 'local' | 'account';      // which database the app shows
  rememberSignIn: boolean;           // false when no OS keychain is available (sign-in lasts until the app quits)
}
type SyncState = 'disabled' | 'idle' | 'syncing' | 'offline' | 'error' | 'signedOut';
interface SyncStatus {
  state: SyncState;                  // 'disabled' when signed out
  lastSyncAt: number | null;         // ms epoch of the last successful sync
  pending: number;                   // local changes not pushed yet
  lastError: string | null;          // readable sentence, never a token
  lastErrorCode: string | null;      // 'offline' | 'server' | 'signed_out' | 'unsupported_protocol' | 'wrong_account' | …
}
type SignInResult =
  | { kind: 'signedIn'; status: AccountStatus }
  // First sign-in of this account on this device and the local profile has data: ask, then call account_finish_sign_in.
  | { kind: 'askImport'; user: AccountUser; localSummary: { tasks: number; columns: number; types: number; people: number; notes: number } };
```

| Command | Arguments | Returns |
|---|---|---|
| `account_status` | — | `AccountStatus` |
| `account_providers` | `{ serverUrl }` | `string[]` sign-in providers of that server (`['google']` or `[]`); rejects with `offline` / `server` / `invalid` (bad URL) |
| `account_sign_in_google` | `{ serverUrl }` | `SignInResult`. Opens the system browser and waits (up to 5 minutes) for Google; rejects with `cancelled`, `offline`, `server`, `auth`; `invalid` for a bad URL, while another sign-in is open, or while an account is signed in and syncing (sign out first); `storage` / `wrong_account` when the account's database can't be created or opened (nothing switched, the new session is ended) |
| `account_cancel_sign_in` | — | `null`; a waiting `account_sign_in_google` rejects with `cancelled`; after `askImport` it drops that sign-in (its session is ended on the server in the background) |
| `account_finish_sign_in` | `{ importLocal: boolean }` | `AccountStatus` (after `askImport`; `importLocal: true` copies the local data into the account); `invalid` when no sign-in waits for the answer |
| `account_sign_out` | — | `AccountStatus` (signed out, local profile). Returns as soon as sync has stopped (at most a couple of seconds) and this device is signed out: it never waits for the server, which is told in the background (best effort), so it works offline and on a network that silently drops packets. |
| `sync_status` | — | `SyncStatus` |
| `sync_now` | — | `null` (progress arrives as `workdesk://sync-status`) |

New error codes: `offline` (server unreachable), `server` (the server answered with an error), `auth` (sign-in
refused or expired), `cancelled`, `keychain`.

Events:

- `workdesk://profile-changed` (no payload): the app switched database (sign-in, sign-out). The UI reloads
  everything it shows and re-reads `account_status`. Not sent when signing in again to the account already shown
  (same database).
- `workdesk://sync-status` (payload `SyncStatus`): whenever the sync status changes.
- `workdesk://data-changed` (existing): also fires after a sync wrote pulled changes.
