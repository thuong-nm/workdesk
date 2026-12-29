# UI ↔ Tauri contract

The React UI talks to Rust only through `app/ui/src/lib/api.ts` (`invoke` from `@tauri-apps/api/core`). Every
command is a thin wrapper over `workdesk-core`; tests mock `api.ts`. JSON is camelCase. Tauri maps a command
argument `move_tasks_to` to the JS key `moveTasksTo`.

Errors reject with `{ code: string; message: string }` — `code` is one of `not_found`, `ambiguous`,
`column_not_empty`, `invalid`, `storage` (and the codes of [Account & sync](#account--sync) and
[Projects](#projects)); `message` is a readable sentence that says how to fix it.

## Types

```ts
type Color = 'pencil' | 'blue' | 'yellow' | 'green' | 'pink' | 'orange' | 'red'; // palette roles, never hex
interface Column {
  id: string; name: string; color: Color; sortKey: string; taskCount: number;
  done: boolean; // its tasks are finished: no due-date notifications (the default "Done" column starts with it)
  createdAt: number; updatedAt: number;
}
interface TaskType { id: string; name: string; color: Color; sortKey: string }
interface Person {
  id: string; name: string;
  avatar?: string;   // board_list_people only: a data:image URL, a member's account picture (DECISIONS D121); absent = none
  member?: boolean;  // board_list_people only: a member of the project, so tasks can be given to them (D123)
}
type Priority = 'urgent' | 'high' | 'medium' | 'low';
interface Task {
  id: string; projectId: string /* its board: the personal board's id or a project's */;
  title: string; columnId: string; columnName: string;
  typeId: string | null; typeName: string | null; typeColor: Color | null;
  source: string; description: string /* markdown */; assignees: Person[] /* no avatar: look it up in the people */;
  sourceDetail: string;  // markdown: the task as its source has it; "" = none (D120)
  number: number | null; // its number on its board; null until it has one (D119)
  code: string;          // "WEB-00011", "#00011" on a board without a code; "" without a number
  createdBy: string;     // who created it (a name); "" = unknown (D122)
  createdByPerson: string; // that person's id on the board (a project member's person); "" = none
  sortKey: string;
  startDate: string | null; dueDate: string | null; // calendar dates "YYYY-MM-DD" (no time, no zone); null = not set
  priority: Priority | null; // null = none
  values: Record<string, FieldValue>; // custom field values by field id: active fields only, never null
  createdAt: number; updatedAt: number; deleted: boolean;
}
type FieldKind = 'text' | 'number' | 'select' | 'multi_select' | 'date' | 'checkbox' | 'url';
interface FieldOption { id: string; name: string; color: Color }
interface Field { // a custom task field of the current board (like a Notion property)
  id: string; name: string; kind: FieldKind; options: FieldOption[] /* select / multi_select */;
  showOnCard: boolean; sortKey: string; deleted: boolean /* soft-deleted: values kept */; createdAt: number; updatedAt: number;
}
// text / url: string; number: number; select: option id; multi_select: option ids; date: "YYYY-MM-DD";
// checkbox: boolean; null = empty
type FieldValue = string | number | boolean | string[] | null;
interface NewField { name: string; kind: FieldKind; options?: { name: string; color: Color }[] }
interface FieldChanges {
  name?: string;
  options?: { id?: string; name: string; color: Color }[]; // the full list in order; no id = new, missing = removed
  showOnCard?: boolean;
}
type Position =
  | { kind: 'top' } | { kind: 'bottom' } | { kind: 'index'; value: number }
  | { kind: 'before'; value: string /* task or column id */ } | { kind: 'after'; value: string };
interface NewTask {
  title: string; column?: string; taskType?: string; source?: string; description?: string; assignees?: string[]; position?: Position;
  sourceDetail?: string; // markdown, at most 100,000 characters
  startDate?: string; dueDate?: string; // "YYYY-MM-DD"; missing or "" = not set
  priority?: string; // a Priority, case-insensitive; missing or "" = none
}
interface TaskPatch {
  title?: string; taskType?: string /* "" clears */; source?: string; description?: string; assignees?: string[] /* replaces */;
  sourceDetail?: string; // markdown; "" clears
  startDate?: string; dueDate?: string; // "YYYY-MM-DD"; "" clears
  priority?: string; // a Priority; "" clears
}
interface TaskUpdate { // one entry of a task's Updates timeline
  id: string; taskId: string;
  at: number /* ms epoch UTC: when it happened */; text: string /* plain text */;
  author: string /* who wrote it, or moved the task (a column change): the signed-in account's name, "Claude" for the
                    MCP server, filled in by Rust; may be "" */;
  authorPerson: string /* the author's person id on the board (a project member's person); "" = none (D122) */;
  createdAt: number; updatedAt: number;
  kind: '' | 'move';    // 'move': a column change the app recorded (board_move_task to another column); read-only
  fromColumn: string;   // a column change: the columns' names as they were then; '' otherwise
  toColumn: string;
}
interface TaskFilter {
  column?: string; assignee?: string; taskType?: string; priority?: Priority; text?: string; limit?: number;
  projects?: string[]; // board_list_all_tasks only: the boards to list (ids, codes or names); missing or [] = all
}
interface SearchHit { kind: 'task' | 'note' | 'drawing'; id: string; title: string; container: string | null; snippet: string | null }
interface Note { id: string; title: string; body: string /* markdown */; pinned: boolean; createdAt: number; updatedAt: number; deleted: boolean }
interface NewNote { title?: string /* empty or missing → "Untitled" */; body?: string; pinned?: boolean }
interface NotePatch { title?: string /* empty → invalid */; body?: string; pinned?: boolean }
interface NoteFilter { text?: string; limit?: number }
interface Drawing {
  id: string; title: string; pinned: boolean; createdAt: number; updatedAt: number; deleted: boolean;
  elementCount: number; // live (not erased) elements
}
type ElementKind = 'stroke' | 'shape' | 'connector' | 'text'; // never changes after the element is created
interface DrawingElement {
  id: string;        // made by the UI (UUID v4; 1–64 of A–Z a–z 0–9 - _), so it draws at once
  kind: ElementKind;
  shape: string;     // shape: rect | diamond | ellipse | rounded | parallelogram | terminator | cylinder | document | note |
                     //   actor | cloud | hexagon | triangle; stroke: pen | highlighter; connector, text: ""
  sortKey: string;   // stacking order, later keys on top (base-62 fractional key, like Column.sortKey)
  groupId: string;   // "" = none
  geometry: Record<string, unknown>; // shape, text: { x, y, w, h, angle? } (w, h ≥ 0); stroke: { points: [[x, y, pressure?], …] }
                                     // (≥ 1 point); connector: { points } (≥ 2)
  style: Record<string, unknown>;    // `stroke`: 'ink' | 'pencil' | 'blue' | 'green' | 'red' | 'orange'; `fill`: a Color or 'none'
                                     // (palette roles, D108); every other key belongs to the UI
  text: string;      // inside a shape, on a connector, or of a text element
  binding: Record<string, unknown>;  // connector: { from: End, to: End, route?: 'straight' | 'elbow' }, End being
                                     // { element: id, side?: 'n' | 'e' | 's' | 'w' | 'auto' } or { point: [x, y] }; others: {}
  createdAt: number; updatedAt: number;
  deleted: boolean;  // erased; writing the element back with deleted: false is the undo
}
interface DrawingContent { drawing: Drawing; elements: DrawingElement[] /* live ones, bottom first */ }
interface NewDrawing { title?: string /* empty or missing → "Untitled drawing" */; pinned?: boolean }
interface DrawingPatch { title?: string /* empty → invalid */; pinned?: boolean }
interface DrawingFilter { text?: string; limit?: number }
type ElementInput = Omit<DrawingElement, 'createdAt' | 'updatedAt'>; // always the whole element
interface ElementChanges { upserts: ElementInput[]; erase: string[] /* element ids */ }
interface AppliedChanges {
  drawing: Drawing;  // after the change
  erased: string[];  // every element the change erased: the ones asked for and the connectors bound to them
}
interface DueTask { // a task of the notification bell's "Due" tab
  id: string; title: string; dueDate: string /* "YYYY-MM-DD" */; startDate: string | null;
  when: 'overdue' | 'today' | 'upcoming'; // the due date before, on or after the `today` sent
  columnId: string; columnName: string; columnColor: Color;
  projectId: string; projectName: string; personal: boolean /* the personal board */; role: 'owner' | 'editor';
}
interface GeneralNotification { // the notification bell's "General" tab (DECISIONS D115)
  id: string; // the server's seq, as text
  kind: 'taskAssigned' | 'roleChanged' | 'removedFromProject';
  projectId: string; projectName: string; // the name here when the project still is, else as it was
  taskId: string; taskTitle: string;      // taskAssigned only ('' otherwise); the title here when the task still is
  taskAvailable: boolean;                 // the task is on a board here (not trashed), so it can be opened
  role: '' | 'owner' | 'manager' | 'developer'; // roleChanged: the new role
  actorName: string;                      // who did it (a name, else an email address)
  createdAt: number; read: boolean;
}
interface BackgroundSettings { // this computer's, whatever profile is active (DECISIONS D116)
  runInBackground: boolean;    // closing the window keeps Workdesk in the tray (default true)
  autostart: boolean;          // starts with the computer, hidden in the tray (default false; read from the system)
  autostartAvailable: boolean; // false in the Microsoft Store copy
  notifyGeneral: boolean; notifyInvitations: boolean; notifyDue: boolean; // system notifications (default true)
}
interface ActivityQuery { // report_activity (DECISIONS D125)
  from: number; to: number;   // ms since the Unix epoch: `from` included, `to` excluded; at most 366 days apart
  projects?: string[];        // boards (ids, codes or names); missing or [] = every board
  author?: string | null;     // only what this author did (case-insensitive; "" = no author): edits and trash moves,
                              // which have no author, are then left out
}
interface Activity {
  from: number; to: number;
  me: string;                 // the author name of the person's own changes; "" on the local profile
  authors: string[];          // who created, moved or wrote something in the range, before `author`: `me` first
  unattributedHidden: number; // edits and trash moves the `author` filter left out (0 without it)
  summary: { tasks: number; done: number /* tasks moved to a done column */; created: number; updates: number; moves: number };
  boards: BoardActivity[];    // the personal board first, then the projects; only boards with something to show
}
interface BoardActivity { projectId: string; name: string; code: string; tasks: TaskActivity[] /* latest first */ }
interface TaskActivity {
  id: string; code: string; title: string; // as the task is now
  columnName: string; columnColor: Color; columnDone: boolean; typeName: string | null; typeColor: Color | null;
  deleted: boolean;                        // in the trash now
  events: ActivityEvent[];                 // oldest first
}
type ActivityEvent = // `at`: ms since the Unix epoch
  | { kind: 'created'; at: number; author: string }
  | { kind: 'moved'; at: number; author: string; from: string; to: string; done: boolean } // column names as they were; done: `to` holds finished tasks
  | { kind: 'update'; at: number; author: string; id: string; text: string /* markdown */ }
  | { kind: 'edited'; at: number; fields: EditedField[]; customFields: string[] /* field names */ }
  | { kind: 'trashed'; at: number }
  | { kind: 'restored'; at: number };
type EditedField = 'title' | 'description' | 'type' | 'priority' | 'startDate' | 'dueDate' | 'assignees' | 'source'
  | 'sourceDetail';
```

Wherever a command takes `column`, `taskType`, `assignee` or `task`, it accepts an id (the UI always sends ids)
or a name (case-insensitive) / exact task title.

The `board_*` commands work on the **current project**'s board (the personal board unless `projects_set_current`
chose a project, see [Projects](#projects)). The id of a task, field or update of another project rejects with
`invalid` naming that project; names are only looked up on the current board. A command whose arguments list
`project?` works on that board instead (an id, code or name, see [Projects](#projects)): My Board shows the tasks of
every board (`board_list_all_tasks`) and acts on a project's task, its columns, types, people, fields and updates
without switching boards; the Trash view does the same (see [Trash](#trash)).

## Commands

| Command | Arguments | Returns |
|---|---|---|
| `board_list_columns` | `{ project? }` | `Column[]` |
| `board_list_tasks` | `{ filter: TaskFilter }` | `Task[]` (board order, live tasks) |
| `board_list_all_tasks` | `{ filter: TaskFilter }` | `Task[]`: My Board — the live tasks of **every** board (`filter.projects` narrows it), the personal board first, then the projects (oldest first), each in board order. `column`, `taskType` and `assignee` are matched by name on each board (an id stands for its own name), so a board without one of that name contributes nothing |
| `board_get_task` | `{ task, project? }` | `Task` |
| `board_create_task` | `{ input: NewTask }` | `Task` (default: column "Pending", top) |
| `board_update_task` | `{ task, patch: TaskPatch, project? }` | `Task` |
| `board_move_task` | `{ task, column: string \| null, position: Position, project? }` | `Task`. A move to another column adds a `TaskUpdate` of kind `'move'` to the task's timeline |
| `board_delete_task` | `{ task, project? }` | `Task` (now in the trash) |
| `board_restore_task` | `{ task, project? }` | `Task` |
| `board_purge_task` | `{ task, project? }` | `null` (only from the trash) |
| `board_list_trash` | — | `Task[]` |
| `board_empty_trash` | `{ project? }` | `number` removed |
| `board_list_trash_all` | — | `TrashedTask[]`: the trash of every board, see [Trash](#trash) |
| `board_create_column` | `{ name, color?: Color, position?: Position }` | `Column` (default: right end) |
| `board_rename_column` | `{ column, name }` | `Column` |
| `board_set_column_color` | `{ column, color }` | `Column` |
| `board_set_column_done` | `{ column, done: boolean }` | `Column` |
| `board_move_column` | `{ column, position }` | `Column` |
| `board_delete_column` | `{ column, moveTasksTo?: string }` | `null`; `column_not_empty` if it has tasks and no target |
| `board_list_types` | `{ project? }` | `TaskType[]` |
| `board_create_type` | `{ name, color?: Color }` | `TaskType` |
| `board_update_type` | `{ taskType, name?, color? }` | `TaskType` |
| `board_delete_type` | `{ taskType }` | `number` of tasks left without a type |
| `board_list_people` | `{ project? }` | `Person[]` |
| `board_list_sources` | `{ project? }` | `string[]` (used Source values, most recent first) |
| `board_list_fields` | `{ includeDeleted: boolean, project? }` | `Field[]` (in order; deleted ones only with `includeDeleted`) |
| `board_create_field` | `{ input: NewField }` | `Field` (at the end); `invalid` past 50 fields or for a name already used |
| `board_update_field` | `{ field, changes: FieldChanges }` | `Field`; `invalid` for a name already used |
| `board_move_field` | `{ field, position: Position }` | `Field` |
| `board_delete_field` | `{ field }` | `Field` (`deleted: true`). To the trash: the field disappears from tasks' `values`, its values are kept |
| `board_restore_field` | `{ field, project? }` | `Field`: the field (at the end) and its values are back; `invalid` when another field took its name or the board is full |
| `board_purge_field` | `{ field, project? }` | `null`: a field in the trash and every task's value of it are deleted for good; `invalid` when it is not in the trash |
| `board_list_field_trash_all` | — | `TrashedField[]`: the trashed fields of every board, see [Trash](#trash) |
| `board_set_field_value` | `{ task, field, value: FieldValue, project? }` | `FieldValue` (stored value; `null` clears) |
| `board_list_task_updates` | `{ task, project? }` | `TaskUpdate[]` (newest `at` first, then newest `createdAt`; deleted ones left out; column changes included, kind `'move'`) |
| `board_add_task_update` | `{ task, at?: number /* default now */, text, project? }` | `TaskUpdate` |
| `board_update_task_update` | `{ update, at?: number, text?: string, project? }` | `TaskUpdate`; `invalid` for a column change (kind `'move'`) |
| `board_delete_task_update` | `{ update, project? }` | `null` (soft delete); `invalid` for a column change |
| `board_restore_task_update` | `{ update, project? }` | `TaskUpdate` |
| `board_move_task_to_project` | `{ task, project, from? }` | `Task`: the **new** task in `project` (another board's id, code or name, the personal board included), moved from the board `from` (default: the current one). See [Projects](#projects) |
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
| `drawings_list` | `{ filter: DrawingFilter }` | `Drawing[]` (live drawings: pinned first, then most recently changed) |
| `drawings_get` | `{ drawing }` | `DrawingContent` |
| `drawings_open` | `{ drawing }` | `DrawingContent`, after purging the drawing's elements erased more than 7 days ago: what the editor calls when it shows a drawing |
| `drawings_create` | `{ input: NewDrawing }` | `Drawing` (empty) |
| `drawings_update` | `{ drawing, patch: DrawingPatch }` | `Drawing` |
| `drawings_delete` | `{ drawing }` | `Drawing` (now in the trash; its elements stay as they are) |
| `drawings_restore` | `{ drawing }` | `Drawing` |
| `drawings_purge` | `{ drawing }` | `null` (only from the trash; its elements go with it) |
| `drawings_list_trash` | — | `Drawing[]` (most recently trashed first) |
| `drawings_empty_trash` | — | `number` of drawings removed |
| `drawings_apply` | `{ drawing, changes: ElementChanges }` | `AppliedChanges`: one change to the drawing's elements (one undo step), all or nothing; see Semantics |
| `drawings_export` | `{ path, data, encoding: 'utf8' \| 'base64' }` | `null`; writes `data` to `path`, replacing the file: a `.svg` path takes SVG text (`utf8`), a `.png` path a PNG in base64 (`base64`; the `data:image/png;base64,` prefix of `canvas.toDataURL()` may stay). `invalid` for another extension, the other encoding, or data that is not base64 or not a PNG, and then nothing is written |
| `files_save` | the file's bytes as the raw request body (`invoke('files_save', bytes, { headers })`), with header `x-workdesk-path`: the path from the save dialog, `encodeURIComponent`-encoded | `null`; writes the bytes to the path, replacing the file: what a tool of the Tools module made. Raw bytes cost no base64 on either side, and text is written exactly as its UTF-8 bytes (JSON strings are normalised to NFC). `invalid` when the header is missing or not UTF-8, the path is a folder, or the body is not bytes, and then nothing is written. The tools themselves run in the UI (DECISIONS D130) |
| `files_save_to_folder` | the file's bytes as the raw request body, with headers `x-workdesk-folder` (the folder from the open dialog, `directory: true`) and `x-workdesk-name` (a plain file name, no folder in it), both `encodeURIComponent`-encoded | `string`: the path written. Creates a **new** file and never replaces one: when the name is taken it becomes `name (2).ext`, `name (3).ext`… (up to 999). How a tool saves a batch (converted images) in one go. `invalid` when a header is missing, the name holds a slash or is `.` / `..`, the folder is gone, or writing fails (a half-written file is removed) |
| `notifications_due` | `{ today: string, until: string }` (`"YYYY-MM-DD"`) | `DueTask[]`: due on or before `until`, on **every** board of the open database (not only the current project) |
| `notifications_general` | — | `GeneralNotification[]`, newest first, at most 200 (`[]` on the local profile) |
| `notifications_mark_read` | `{ ids: string[] \| null }` | `null`; `null` marks every one read. Unknown ids are ignored |
| `report_activity` | `{ query: ActivityQuery }` | `Activity`: the tasks something happened to in the range, on **every** board (or those of `projects`); see [Report](#report) |
| `background_get` | — | `BackgroundSettings` |
| `background_set` | `{ settings: Partial<Omit<BackgroundSettings, 'autostartAvailable'>> }` | `BackgroundSettings` as they are now; `storage` when the system refused to change starting with the computer |
| `app_set_locale` | `{ locale: 'en' \| 'vi' \| 'zh-CN' }` | `null`: the language of system notifications and of the tray menu (the UI sends it at start and when it changes) |
| `search` | `{ query: { text, kinds?: ('task' \| 'note' \| 'drawing')[], limit? } }` | `SearchHit[]` (missing or `[]` kinds = every kind). A drawing matches on its title and the text of its live elements; `container` is `null` |
| `settings_get` | `{ key }` | `string \| null` |
| `settings_set` | `{ key, value }` | `null` |
| `app_info` | — | `{ version, dbPath, mcp: { command, args: string[] }, platform: 'linux' \| 'macos' \| 'windows' }` |
| `update_support` | — | `{ supported: boolean; currentVersion: string; reason: string \| null }` |
| `update_check` | — | `{ version, currentVersion, date: number \| null, notes: string \| null } \| null` |
| `update_download` | `{ onProgress: Channel<{ downloaded: number; total: number \| null }> }` | `string` version |
| `update_install` | — | never returns on success (restarts) |

Settings keys: `autoUpdate` (`"true"` / `"false"`, default on); `board.autoTrashDays` (days without a change after
which a task in a done column moves to the trash, as a decimal string; default `"3"`, `"0"` = never). Both belong to
the active database and are not synced. The app cleans up hourly and sends `workdesk://data-changed` when tasks moved.

## Events

- `workdesk://data-changed` (no payload): another process (the MCP server) wrote to the database. The UI
  reloads what it shows. Emitted within ~1 s of the write; the app's own writes don't trigger it.
- `workdesk://projects-changed` (payload `ProjectsState`, see [Projects](#projects)): such a write changed the
  projects or the invitations.
- `workdesk://notification-open` (payload `{ tab: 'general' | 'invitations' | 'due', projectId?: string, taskId?:
  string }`): a system notification was clicked (the window is already shown and focused). With `taskId` the UI opens
  that task on its board, otherwise the bell on `tab`.
- `workdesk://open-project` (no payload): a `workdesk://project/<id>` link reached the app (see [Links](#links)); the
  UI takes it with `app_take_open_request`.

## Links

`workdesk://project/<project id>` (DECISIONS D101) is the link the website's `/invite#<id>` page opens: the button of an
invitation email. The installers register the scheme (Windows: NSIS and the Store package; macOS: the app bundle;
Linux: the AppImage registers itself at start). A link starts the app or reaches the running one (one instance; it
comes to the front), and Rust keeps the project id until the UI takes it:

| Command | Arguments | Returns |
|---|---|---|
| `app_take_open_request` | — | `string \| null`: the project id of the last link, once. The UI calls it at start and on `workdesk://open-project` |

The UI then shows the board: the project when this database holds it; else it joins it (`projects_join`, the email's
button being the yes) and opens it when the sync brings it; signed out, it asks to sign in first and opens it after.

URLs (task Source, links in descriptions) open in the system browser with `openUrl` from
`@tauri-apps/plugin-opener`.

## Semantics (answers to common questions)

- `assignees` (NewTask/TaskPatch) take names or ids, matched case-insensitively. On the personal board an unknown name
  creates a person; on a project only its members can be named (and the task's current assignees kept), else `invalid`
  with the members listed (D123).
- A task is named by its id, its code (`WEB-00011`, `WEB-11`, `#11` on its board; D119) or its exact title, wherever a
  command takes a task. `TaskFilter.text` that is a code of the board, or only the number of
  one (`11`, `00011`), also finds that task.
- A new task gets the board's next number; on a synced board the server may replace it with a free one (it arrives with
  the next sync, `workdesk://data-changed`).
- `board_delete_column` with `moveTasksTo` puts the moved tasks at the bottom of the target column, in their order.
- `TaskFilter.text`: every word must appear (substring) in the title or description, ignoring case and accents.
- `Column.taskCount` excludes trashed tasks. `board_get_task` on a trashed task returns it with `deleted: true`.
- `board_delete_type` returns the number of tasks (trashed ones included) that lost the type.
- Custom fields: `field` is a field's id (the UI) or its name (case-insensitive, active fields). An unknown `kind`
  rejects with `invalid` listing the kinds. `board_set_field_value` takes a select option by id or name and returns
  the stored value: option ids, a checkbox as `true`/`false`, a number given as text as a number; a wrong option
  rejects with `invalid` listing the field's options; a value of the wrong kind rejects with `invalid`.
- `startDate` / `dueDate` are calendar days `YYYY-MM-DD` (a real day, no time). A malformed date, or a start date
  after the due date, rejects with `invalid` and a sentence that says how to fix it; `""` in a `TaskPatch` clears the
  date. The board can sort by due date in the UI; the commands' order stays the board order.
- Task updates: `update` is the update's id. `text` is plain text (line breaks kept), not empty and at most 10 000
  characters; `at` is any moment in a sensible range. Breaking a rule rejects with `invalid` and a readable sentence.
  The author is the signed-in account's name (`""` on the local profile); the UI never sends it.
- `Column.done`: any number of columns may be done; it syncs like the column's name and colour. A column named
  "Done" in a database from before it existed starts done.
- `notifications_due` (the bell's "Due" tab; in-app only, nothing is stored about having been seen): the UI sends
  today's and the last day's dates **in local time** (for "overdue, today, tomorrow": `until` = tomorrow). Tasks
  in the trash, in a done column or without a due date are left out. Order: by `dueDate` (so overdue first, then
  today, then upcoming), then the personal board before the projects (in `projects_list` order), then by column and
  place on the board. A malformed or missing date rejects with `invalid`. Call it again on
  `workdesk://data-changed`, after the app's own writes and at midnight.
- `notifications_general` (the bell's "General" tab): what other members did that concerns this account, fetched from
  the sync server by each sync cycle (`docs/sync-protocol.md` → Notifications) and kept on this device for 30 days;
  read marks stay on this device. New ones arrive with `workdesk://data-changed`. While the window is not in use the
  app also shows them as system notifications (once each), as it does for new invitations; tasks overdue or due
  today get one system notification a day, from 9:00 local time. Each kind can be turned off with `background_set`.
- Closing the main window with `runInBackground` on hides it into the tray (minimises it where there is no tray) and
  Workdesk keeps syncing; the tray menu's "Quit" ends it. Started by the autostart entry (`--background`), the window
  stays hidden until it is opened from the tray or Workdesk is launched again.
- Updater commands reject with code `update`. `settings_get` returns `null` for a missing key.
- Wherever a command takes `note`, it accepts an id (the UI always sends ids) or an exact title (case-insensitive).
  `NoteFilter.text` matches like `TaskFilter.text`, in the title or the body. A note's title is one line of at most
  500 characters and its body at most 1 MB (`invalid` beyond). Pinning or unpinning alone does not change
  `updatedAt`. `notes_get` on a trashed note returns it with `deleted: true`.
- Wherever a command takes `drawing`, it accepts an id (the UI always sends ids) or an exact title (case-insensitive,
  live drawings only). A drawing's title is one line of at most 500 characters (control characters and line breaks
  become spaces, runs of spaces collapse). Pinning or unpinning alone does not change `updatedAt`; a new title or a
  change to the elements does. `drawings_get` on a trashed drawing returns it with `drawing.deleted: true`.
  `DrawingFilter.text` matches like `TaskFilter.text`, in the title or the text of the live elements.
- `drawings_apply` writes whole elements: an upsert with a new id creates the element, one with a known id replaces
  every property (`invalid` when its `kind` would change or the id is another drawing's element); an element written
  as it already is keeps its `updatedAt`. A connector's bound elements must be on the drawing or in the same change.
  `erase` sets `deleted` on the elements named (`not_found` for an id that is not on this drawing) and, in the same
  change, on the live connectors bound to one of them (`binding.from.element` / `binding.to.element`); `erased` lists
  them all, so undo writes them back with `deleted: false`. One invalid element (`invalid`, naming the rule: kind,
  shape, sort key, geometry, colours, binding, size) rejects the whole change and nothing is written. `invalid` for a
  drawing in the trash (restore it first) and past 10 000 live elements.
- Element limits (`invalid` beyond): `geometry` at most 128 KB of JSON and 20 000 points, coordinates and sizes within
  ±10 000 000; `style` and `binding` at most 4 KB each; `text` at most 10 000 characters, stored with `\n` line
  breaks (other control characters except tab are dropped). Erased elements are kept, so undo and sync work, until
  `drawings_open` purges the ones erased more than 7 days ago. Colours are palette roles (DECISIONS D108): the UI
  resolves them for the theme, and exports use the paper values.
- The open and save dialogs for `notes_import` / `notes_export` / `drawings_export` come from
  `@tauri-apps/plugin-dialog` in the UI: `api.pickMarkdownFiles()`, `api.pickSavePath(defaultName)` (Markdown) and
  `api.pickDrawingSavePath(defaultName, 'svg' | 'png')`, which offers that one format. The commands only read and
  write the paths they are given. The browser preview has no dialogs (`api.canPickFiles()` is false) and its mock
  rejects the file commands with `invalid`.

## Account & sync

Sign-in, profiles and sync (wire protocol and client rules: `docs/sync-protocol.md`). The UI never sees a token.

```ts
interface AccountUser {
  id: string; email: string; name: string;
  avatar: string;        // the account's picture, a data:image URL: the uploaded one, else its Google picture; "" = none
  avatarCustom: boolean; // `avatar` is one the account uploaded (D121)
}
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
  | { kind: 'askImport'; user: AccountUser; localSummary: { tasks: number; columns: number; types: number; people: number; notes: number; drawings: number } };
```

| Command | Arguments | Returns |
|---|---|---|
| `account_status` | — | `AccountStatus` |
| `account_providers` | `{ serverUrl }` | `string[]` sign-in providers of that server (`['google']` or `[]`); rejects with `offline` / `server` / `invalid` (bad URL) |
| `account_sign_in_google` | `{ serverUrl }` | `SignInResult`. Opens the system browser and waits (up to 5 minutes) for Google; rejects with `cancelled`, `offline`, `server`, `auth`; `invalid` for a bad URL, while another sign-in is open, or while an account is signed in and syncing (sign out first); `storage` / `wrong_account` when the account's database can't be created or opened (nothing switched, the new session is ended) |
| `account_cancel_sign_in` | — | `null`; a waiting `account_sign_in_google` rejects with `cancelled`; after `askImport` it drops that sign-in (its session is ended on the server in the background) |
| `account_finish_sign_in` | `{ importLocal: boolean }` | `AccountStatus` (after `askImport`; `importLocal: true` copies the local data into the account); `invalid` when no sign-in waits for the answer |
| `account_set_avatar` | `{ avatar }` | `AccountStatus`. Uploads the account's picture: a `data:image/(png|jpeg|webp);base64,…` URL of at most 32 KB (the UI shrinks a picture to 96×96 first). The server writes it into the account's person on every project; it reaches the boards with the next sync. `invalid` for another type or size, `needs_account` signed out (D121). |
| `account_remove_avatar` | — | `AccountStatus`. Back to the account's Google picture. |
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
- `workdesk://projects-changed` (payload `ProjectsState`, see [Projects](#projects)): also fires after a sync changed
  the projects or the invitations.

## Projects

Shared boards (wire protocol and client rules: `docs/sync-protocol.md` → Projects, Projects on the client). An
account's database holds its **personal** board (private, the only home of the notes) and its **projects**: boards
that their owner shares with other Workdesk accounts by email address. The local profile has the personal board only.

```ts
// owner: everything; manager: every task and the board (columns, types, people, fields); developer: sees and changes
// only the tasks assigned to them, creates tasks (assigned to them), deletes none, can't change the board
// (docs/sync-protocol.md → Roles). The board_* commands refuse a developer's other changes with `invalid`.
type Role = 'owner' | 'manager' | 'developer';
interface ProjectMember {
  userId: string; name: string; email: string; role: Role; joinedAt: number;
  personId: string;           // the member's person on the board: assigning a task to it assigns the member
}
interface ProjectInvite { email: string; invitedAt: number; role: Role }  // pending: invited, not joined yet
interface SentInvite extends ProjectInvite { emailed: boolean }  // projects_invite: an email went out
interface Project {
  id: string;                 // its workspace id
  name: string;
  code: string;               // short code, upper case (e.g. "WEB"): 2–10 of A–Z / 0–9, starting with a letter, unique
                              // among the boards here. "" = none: the personal board, a project from before codes
  icon: string;               // "emoji:<emoji>", "data:image/(png|jpeg|webp);base64,…" (at most 96 KB), or "" = none
  personal: boolean;          // the personal board: can't be shared, renamed, deleted or left
  role: Role;                 // this account's role ('owner' for the personal board)
  personId: string;           // this account's person on the board ("" for the personal board)
  ownerId: string;            // "" while unknown (before the first sync, or a project created offline)
  members: ProjectMember[];   // the owner first, then by joining time; [] for the personal board
  invites: ProjectInvite[];   // oldest first
  registered: boolean;        // the sync server knows it. false: created here and not synced yet (can't be shared
                              // yet), and the personal board of the local profile
  current: boolean;           // the board the board_* commands work on (exactly one)
}
interface Invitation {        // an invitation to this account, as of the last sync (so it shows offline)
  projectId: string; projectName: string; invitedByName: string; invitedByEmail: string; invitedAt: number;
  role: Role;                 // the role joining gives
}
interface ProjectsState { projects: Project[]; invitations: Invitation[] }
```

Wherever a command takes `project`, it accepts an id (the UI always sends ids), a code or a name (both
case-insensitive), the personal board included. A code wins over another board's name; two boards with one code (a
project joined from another account may bring one) are `ambiguous`, like two names.

```ts
interface ProjectPatch { name?: string; code?: string /* can change, not be removed */; icon?: string /* "" removes */ }
```

| Command | Arguments | Returns |
|---|---|---|
| `projects_list` | — | `Project[]`: the personal board first, then the projects, oldest first. Local profile: the personal board only |
| `projects_current` | — | `Project` (the personal board when none was chosen, or when the chosen one is gone) |
| `projects_set_current` | `{ project }` | `Project`. The `board_*` commands work on it from now on (the UI reloads the board). Kept on this device only. Local profile: only the personal board exists |
| `projects_create` | `{ name, code, icon? }` | `Project` (`role: 'owner'`, `registered: false`, the default columns and types). Works offline; a sync is asked for at once and registers it on the server (then `workdesk://projects-changed` shows `registered: true`). `invalid` for an empty or taken name, or one over 100 characters; for a missing, malformed or taken code; for an icon that is not one emoji or a small PNG/JPEG/WebP image |
| `projects_rename` | `{ project, name }` | `Project`. Owner only; `invalid` for the personal board or a taken name. Synced like any edit |
| `projects_update` | `{ project, changes: ProjectPatch }` | `Project`. Owner only (`not_owner` names the owner); `invalid` for the personal board (it has no name, code or icon to change) and as for `projects_create`. Synced like any edit |
| `projects_delete` | `{ project }` | `null`. Owner only; `invalid` for the personal board. Not registered yet: deleted on this device at once, no network needed. Registered: deleted on the server, for every member; the sync that follows removes it here |
| `projects_invite` | `{ project, email, role?, locale? }` | `SentInvite`. Owner only. `role`: `manager` (default) or `developer`. A server set up for email sends the address a link to the project (`/invite#<id>`, which opens it in Workdesk) in `locale`, the app's language (`en`, `vi`, `zh`); `emailed` says whether one went out, else the UI tells the user to let the person know. They also see the invitation in Workdesk once signed in with that address. Inviting the same address again answers the pending invite with the role given and emails it again. `invalid` for a bad address or role, for someone who is already a member, and while `registered` is false (a sync is asked for: try again in a few seconds) |
| `projects_set_member_role` | `{ project, member, role }` | `null`. Owner only: `role` `manager` or `developer`; `member` as for `projects_remove_member`. `invalid` for the owner or another role. The member's next sync shows or hides the tasks |
| `projects_cancel_invite` | `{ project, email }` | `null` (also when that address had no invitation). Owner only |
| `projects_remove_member` | `{ project, member }` | `null`. Owner only. `member`: a user id, an email address or a name (case-insensitive); `not_found` lists the members, `ambiguous` when a name matches two; `invalid` for the owner (delete the project instead) |
| `projects_leave` | `{ project }` | `null`. Editors only: `invalid` for the owner (who deletes instead) and for the personal board. The sync that follows removes the project from this device **with its changes not synced yet**: the UI confirms first |
| `projects_invitations` | — | `Invitation[]` (as of the last sync; works offline). Local profile: `[]` |
| `projects_join` | `{ project }` | `null`. Accepts an invitation (`project`: the invitation's `projectId`, or its project name). `not_found` when it is no longer pending. The project arrives with the sync that follows (`workdesk://projects-changed`); the UI can then make it current |
| `projects_decline` | `{ project }` | `null` (also when there was no such invitation) |
| `board_move_task_to_project` | `{ task, project, from? }` | `Task`: the new task, see below |

Rules and errors:

- **Local profile**: every command above fails with `needs_account` ("Projects need a Workdesk account…") except
  `projects_list`, `projects_current`, `projects_set_current` and `projects_invitations`.
- **Owner-only** actions (rename, change the code or icon, delete, invite, cancel an invitation, remove a member)
  asked by an editor fail with `not_owner`; the message names the owner.
- **Membership** commands (`projects_delete` of a registered project, `projects_invite`, `projects_cancel_invite`,
  `projects_remove_member`, `projects_leave`, `projects_join`, `projects_decline`) are calls to the sync server, made
  with the account's session. Offline they fail with `offline` and change nothing. Other errors: `auth` (the sign-in
  has ended, or belongs to another account: sign in again), `server`, and the server's refusals as `not_found` (the
  project is gone or this account is no longer a member of it; no pending invitation), `not_owner`, `invalid`. Each
  returns once the server answered and asks for a sync at once; the local state follows with that sync, announced by
  `workdesk://projects-changed` (usually within a second or two).
- **Moving a task** (`board_move_task_to_project`, from the board `from` — default the current one — to `project`): a
  new task with a new id — same title, source, description, creation time, dates and priority; the column of the same
  name (else the default column), at the top; the type of the same name (created when missing); the assignees by name
  (on a project, those who are its members); the target board's next number; the source detail and creator;
  the live updates copied (same time, text, author); each custom field value to the target's field of the same name
  and kind (the field is created when missing, the value left out when that name has another kind there; select
  options matched by name) — and the original goes to the trash of its board, in one step. `invalid` for the same
  project or a task in the trash; `needs_account` in the local profile.

Event:

- `workdesk://projects-changed` (payload `ProjectsState`): another connection — a sync, or the MCP server (Claude
  created a project) — changed the projects or the invitations: an invitation arrived or was withdrawn, a project was
  joined, registered, renamed or deleted, this account left or was removed, members or invitations changed. The
  payload is what `projects_list` and `projects_invitations` return now. When the current project is gone, `current`
  is back on the personal board and the UI shows that board (`workdesk://data-changed` fires too). The app's own
  commands don't send it by themselves; after a profile switch (`workdesk://profile-changed`) the UI re-reads
  everything anyway.

## Report

`report_activity` puts the Report view together from what the database already keeps (DECISIONS D125), so it
covers any range, days from before the view existed included, and reads the same on every device:

- `created`: the task's `createdAt` and `createdBy`; `moved` and `update`: its timeline (`TaskUpdate`), by `at`.
- `edited`, `trashed`, `restored`: the wall time of each field's stamp (`docs/sync-protocol.md` → Local schema). A
  stamp is the **last** change of a field, so an edit is reported once, at its latest time, without the old value
  and without an author. Changes within a minute of the task's creation belong to creating it; the column (moves
  cover it), the order and the number are not edits; edits of one task less than two minutes apart, with nothing
  between them, are one event.
- The UI sends the range: the person's local day, week (Monday to Sunday) or month, or the days they picked.

## Trash

The UI's Trash view lists what is in the trash across the whole open database: the board tasks and the custom fields
of every board (the personal board and every project) and the notes, newest trashed first, filtered by kind and by
text.

```ts
interface TrashBoard { id: string; name: string; personal: boolean; role: Role }
interface TrashedTask {
  task: Task;          // deleted: true
  board: TrashBoard;   // the board it is in; pass board.id as `project` to act on it
  trashedAt: number;   // ms: when it went to the trash
}
interface TrashedField {
  field: Field;        // deleted: true
  board: TrashBoard;
  trashedAt: number;   // ms: the stamp of its `deleted` flag, as for tasks (else its updatedAt)
}
```

| Command | Arguments | Returns |
|---|---|---|
| `board_list_trash_all` | — | `TrashedTask[]`, newest `trashedAt` first (ties: by task id). Local profile: the personal board only |
| `board_restore_task` | `{ task, project? }` | `Task`: back at the top of its column (of the board's default column when its column is gone) |
| `board_purge_task` | `{ task, project? }` | `null` |
| `board_empty_trash` | `{ project? }` | `number` removed: that one board's trash (tasks only) |
| `board_list_field_trash_all` | — | `TrashedField[]`, newest `trashedAt` first (ties: by field id) |
| `board_restore_field` / `board_purge_field` | `{ field, project? }` | see Commands → board. Purging a field purges every task's value of it (each value a purge record of its own) |
| `notes_list_trash` | — | `Note[]` (notes live on the personal board only) |
| `notes_restore` / `notes_purge` / `notes_empty_trash` | see Commands → notes | unchanged |
| `drawings_list_trash` | — | `Drawing[]` (drawings live on the personal board only) |
| `drawings_restore` / `drawings_purge` / `drawings_empty_trash` | see Commands → drawings | as for notes |

- `project` (the `TrashedTask.board.id`; a name works too) names the board the task is in, so the Trash view restores
  or deletes a task of any board without `projects_set_current`; omitted or `""`, the current board, as before. The
  app's own writes send no event, so the UI reloads the board view itself when the task was on the current board.
- **`trashedAt` of a task** is the wall-clock part of the hybrid-clock stamp of its `deleted` flag (`field_hlcs`,
  `docs/sync-protocol.md` → Local schema): the moment it was trashed, on whichever device did it, and a later edit of
  the trashed task does not move it. A task row that was never stamped (written before sync existed and untouched
  since) falls back to its `updatedAt`. Being a hybrid clock, it can run a little ahead of this computer's clock when
  another device's clock did.
- **A note's time in the trash is its `updatedAt`**: trashing sets it (as restoring does), and pinning never moves
  it. Use it as the note's `trashedAt` to sort notes and tasks together (both are ms since the epoch). It moves if
  the note's title or body is edited while it is in the trash.
- **A drawing's time in the trash is its `updatedAt`**, as for a note. Its elements can't change while it is in the
  trash (`drawings_apply` refuses), but a new title moves it.
- `workdesk://data-changed` covers the Trash view too: reload the list on it.

**Adding a kind of trash later** (a new module whose items are soft-deleted): its core module keeps `deleted` and the
sync stamp like the others, and its commands follow the same shape — `<module>_list_trash_all` (or `<module>_list_trash`
when the module lives on the personal board only) returning entries that carry the item, its board when it has one,
and `trashedAt`, newest first; `<module>_restore` / `<module>_purge` taking the item's id (and `project` when it lives
on a board); `<module>_empty_trash`. The Trash view then merges the lists by `trashedAt`, adds the kind to its type
filter, and searches the item's title (and text). Nothing else changes: each kind keeps its own commands and rules.
