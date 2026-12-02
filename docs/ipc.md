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
interface SearchHit { kind: 'task'; id: string; title: string; container: string | null; snippet: string | null }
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
| `search` | `{ query: { text, kinds?: ['task'], limit? } }` | `SearchHit[]` |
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
