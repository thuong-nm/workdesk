// The ONLY bridge between the UI and Rust (docs/ipc.md). Typed wrappers around Tauri `invoke`, `listen`,
// `Channel`, the opener plugin and the dialog plugin (open / save file). Tests mock this module.
import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as dialogOpen, save as dialogSave } from '@tauri-apps/plugin-dialog';
import { openUrl as openerOpenUrl } from '@tauri-apps/plugin-opener';
import type { Locale } from './i18n';

// ---------------------------------------------------------------------------------------------------------------
// Types (docs/ipc.md → Types). JSON is camelCase.

/** Palette role, never a hex value (DESIGN.md → Palette roles). */
export type Color = 'pencil' | 'blue' | 'yellow' | 'green' | 'pink' | 'orange' | 'red';
export const COLORS: readonly Color[] = ['pencil', 'blue', 'yellow', 'green', 'pink', 'orange', 'red'];

export interface Column {
  id: string;
  name: string;
  color: Color;
  sortKey: string;
  taskCount: number;
  /** Its tasks are finished: no due-date notifications (the default "Done" column starts with it). */
  done: boolean;
  createdAt: number;
  updatedAt: number;
}
export interface TaskType {
  id: string;
  name: string;
  color: Color;
  sortKey: string;
}
export interface Person {
  id: string;
  name: string;
  /** `boardListPeople` only: the person's picture, a `data:image/…` URL (a member's account picture; DECISIONS D121). */
  avatar?: string;
  /** `boardListPeople` only: a member of the project, so tasks can be given to them (D123). Never set on the personal board. */
  member?: boolean;
}
/** A task's priority, most urgent first; null = none. */
export type Priority = 'urgent' | 'high' | 'medium' | 'low';
export const PRIORITIES: readonly Priority[] = ['urgent', 'high', 'medium', 'low'];
export interface Task {
  id: string;
  /** The board it is on: the personal board's id or a project's. */
  projectId: string;
  title: string;
  columnId: string;
  columnName: string;
  typeId: string | null;
  typeName: string | null;
  typeColor: Color | null;
  source: string;
  /** Markdown. */
  description: string;
  /** Markdown: the task as its source has it (a ticket's text…); "" = none (D120). */
  sourceDetail: string;
  /** Its number on its board; null until it has one (D119). */
  number: number | null;
  /** Its code: the board's code and number, `WEB-00011`, or `#00011` on a board without a code; "" without a number. */
  code: string;
  /** Who created it (a name); "" = unknown (D122). */
  createdBy: string;
  /** That person's id on the board (a project member's person); "" = none. */
  createdByPerson: string;
  assignees: Person[];
  sortKey: string;
  /** Calendar date `YYYY-MM-DD` (no time, no zone); null = not set. */
  startDate: string | null;
  /** Calendar date `YYYY-MM-DD`; null = not set. Never before `startDate`. */
  dueDate: string | null;
  priority: Priority | null;
  /** Custom field values by field id: active fields only, never null (a missing key = empty). */
  values: Record<string, FieldValue>;
  createdAt: number;
  updatedAt: number;
  deleted: boolean;
}
export type Position =
  | { kind: 'top' }
  | { kind: 'bottom' }
  | { kind: 'index'; value: number }
  | { kind: 'before'; value: string }
  | { kind: 'after'; value: string };
export interface NewTask {
  title: string;
  column?: string;
  taskType?: string;
  source?: string;
  description?: string;
  /** Markdown (D120). */
  sourceDetail?: string;
  assignees?: string[];
  position?: Position;
  /** `YYYY-MM-DD`; missing or "" = not set. */
  startDate?: string;
  /** `YYYY-MM-DD`; missing or "" = not set. Not before the start date. */
  dueDate?: string;
  /** Missing or "" = none. */
  priority?: Priority | '';
}
export interface TaskPatch {
  title?: string;
  /** "" clears the type. */
  taskType?: string;
  source?: string;
  description?: string;
  /** Markdown; "" clears it (D120). */
  sourceDetail?: string;
  /** Replaces the list; names or ids. On the personal board new names create people; on a project, members only (D123). */
  assignees?: string[];
  /** `YYYY-MM-DD`; "" clears it. */
  startDate?: string;
  /** `YYYY-MM-DD`; "" clears it. */
  dueDate?: string;
  /** "" clears it. */
  priority?: Priority | '';
}
/** Kind of a custom task field (like a Notion property). */
export type FieldKind = 'text' | 'number' | 'select' | 'multi_select' | 'date' | 'checkbox' | 'url';
export const FIELD_KINDS: readonly FieldKind[] = ['text', 'number', 'select', 'multi_select', 'date', 'checkbox', 'url'];
/** A choice of a select / multi_select field. */
export interface FieldOption {
  id: string;
  name: string;
  color: Color;
}
/** A custom task field of the current board. */
export interface Field {
  id: string;
  name: string;
  kind: FieldKind;
  /** select / multi_select only (empty otherwise), in their order. */
  options: FieldOption[];
  showOnCard: boolean;
  sortKey: string;
  /** Soft-deleted: hidden, its values kept (they come back on restore). */
  deleted: boolean;
  createdAt: number;
  updatedAt: number;
}
/**
 * A task's value for a field. text / url: string; number: number; select: option id; multi_select: option ids;
 * date: "YYYY-MM-DD"; checkbox: boolean; null = empty.
 */
export type FieldValue = string | number | boolean | string[] | null;
export interface NewField {
  name: string;
  kind: FieldKind;
  options?: { name: string; color: Color }[];
}
export interface FieldChanges {
  name?: string;
  /** The full list, in order; an option without an id is new, a missing one is removed. */
  options?: { id?: string; name: string; color: Color }[];
  showOnCard?: boolean;
}
/** One entry of a task's Updates timeline. */
export interface TaskUpdate {
  id: string;
  taskId: string;
  /** ms epoch (UTC): when it happened. */
  at: number;
  /** Plain text, at most 10 000 characters. */
  text: string;
  /** Who wrote it, or moved the task for a column change (the signed-in account's name, "Claude"…); may be "". Filled
   *  in by Rust, never sent by the UI. */
  author: string;
  /** The author's person id on the board (a project member's person; D122); "" = none. */
  authorPerson: string;
  createdAt: number;
  updatedAt: number;
  /** `'move'`: a column change the app recorded (read-only; DECISIONS D94); `''`: an update someone wrote. */
  kind: '' | 'move';
  /** A column change: the columns' names as they were then; `''` otherwise. */
  fromColumn: string;
  toColumn: string;
}
export interface TaskFilter {
  column?: string;
  assignee?: string;
  taskType?: string;
  priority?: Priority;
  text?: string;
  limit?: number;
  /** `boardListAllTasks` only: the boards to list (ids); missing or [] = every board. */
  projects?: string[];
}
/** A Markdown note (Notes module). */
export interface Note {
  id: string;
  /** One line, like a file name ("Untitled" when created without one). */
  title: string;
  /** Markdown, at most 1 MB. */
  body: string;
  pinned: boolean;
  createdAt: number;
  updatedAt: number;
  deleted: boolean;
}
export interface NewNote {
  /** Empty or missing → "Untitled". */
  title?: string;
  body?: string;
  pinned?: boolean;
}
export interface NotePatch {
  /** An empty title is rejected (`invalid`). */
  title?: string;
  body?: string;
  /** Pinning alone does not change `updatedAt`. */
  pinned?: boolean;
}
export interface NoteFilter {
  /** Every word must appear in the title or body (case- and accent-insensitive). */
  text?: string;
  limit?: number;
}
/** A drawing (Drawings module): an infinite sheet of elements. */
export interface Drawing {
  id: string;
  /** One line ("Untitled drawing" when created without one). */
  title: string;
  pinned: boolean;
  createdAt: number;
  /** When its title or its elements last changed (pinning doesn't count); when it was trashed or restored. */
  updatedAt: number;
  /** In the trash. */
  deleted: boolean;
  /** How many live (not erased) elements it has. */
  elementCount: number;
}
/** What an element is; it never changes after the element is created. */
export type ElementKind = 'stroke' | 'shape' | 'connector' | 'text';
/** One stroke, shape, connector or text of a drawing. */
export interface DrawingElement {
  /** Made by the UI (UUID v4), so it draws at once; undo re-creates an element under the same id. */
  id: string;
  kind: ElementKind;
  /** A shape's outline (`rect`, `diamond`, `ellipse`, …) or a stroke's tool (`pen` | `highlighter`); "" otherwise. */
  shape: string;
  /** Stacking order: later keys are drawn on top (base-62 fractional key). */
  sortKey: string;
  /** "" = no group. */
  groupId: string;
  /** `{x, y, w, h, angle?}` for shapes and text; `{points: [[x, y, pressure?], …]}` for strokes and connectors. */
  geometry: Record<string, unknown>;
  /**
   * Colours are palette roles: `stroke` is 'ink' | 'pencil' | 'blue' | 'green' | 'red' | 'orange', `fill` a `Color`
   * (drawn as its highlighter) or 'none'. Every other key belongs to the UI.
   */
  style: Record<string, unknown>;
  /** The text inside a shape, on a connector, or of a text element. */
  text: string;
  /** Connectors: `{from, to, route?}`, an end being `{element, side?}` or `{point: [x, y]}`; `{}` otherwise. */
  binding: Record<string, unknown>;
  createdAt: number;
  updatedAt: number;
  /** Erased (undo clears it). */
  deleted: boolean;
}
/** A drawing with its live elements, bottom first. */
export interface DrawingContent {
  drawing: Drawing;
  elements: DrawingElement[];
}
export interface NewDrawing {
  /** Empty or missing → "Untitled drawing". */
  title?: string;
  pinned?: boolean;
}
export interface DrawingPatch {
  /** An empty title is rejected (`invalid`). */
  title?: string;
  /** Pinning alone does not change `updatedAt`. */
  pinned?: boolean;
}
export interface DrawingFilter {
  /** Every word must appear in the title or in the drawing's text (case- and accent-insensitive). */
  text?: string;
  limit?: number;
}
/** An element as `drawingsApply` writes it: the whole element. A new id creates it; a known id replaces it. */
export type ElementInput = Omit<DrawingElement, 'createdAt' | 'updatedAt'>;
/** One change to a drawing's elements (one undo step), applied all or nothing. */
export interface ElementChanges {
  upserts: ElementInput[];
  /** Ids to erase; the connectors bound to an erased element are erased with it. */
  erase: string[];
}
export interface AppliedChanges {
  /** The drawing after the change (`updatedAt` and `elementCount` moved). */
  drawing: Drawing;
  /** Every element the change erased: the ones asked for and the connectors bound to them. */
  erased: string[];
}
/** How `drawingsExport` sends the file: SVG as text, PNG as base64. */
export type ExportEncoding = 'utf8' | 'base64';
export type SearchKind = 'task' | 'note' | 'drawing';
export interface SearchHit {
  kind: SearchKind;
  id: string;
  title: string;
  container: string | null;
  snippet: string | null;
}
/** A task of the notification bell's "Due" tab (`notifications_due`), from any board of the open database. */
export interface DueTask {
  id: string;
  title: string;
  /** "YYYY-MM-DD". */
  dueDate: string;
  startDate: string | null;
  /** The due date before, on or after the `today` sent. */
  when: 'overdue' | 'today' | 'upcoming';
  columnId: string;
  columnName: string;
  columnColor: Color;
  projectId: string;
  projectName: string;
  /** On the personal board. */
  personal: boolean;
  role: Role;
}
/** What happened on the tasks of every board in a range of time (`report_activity`, DECISIONS D125). */
export interface ActivityQuery {
  /** ms epoch, included. */
  from: number;
  /** ms epoch, excluded; at most 366 days after `from`. */
  to: number;
  /** Boards (ids, codes or names); missing or [] = every board. */
  projects?: string[];
  /** Only what this author did (case-insensitive; "" = no author). Edits and trash moves, which have no author, are then left out. */
  author?: string | null;
}
export interface Activity {
  from: number;
  to: number;
  /** The author name of the person's own changes; "" on the local profile. */
  me: string;
  /** Who created, moved or wrote something in the range, before `author`: `me` first. */
  authors: string[];
  /** Edits and trash moves the `author` filter left out (0 without it). */
  unattributedHidden: number;
  /** What the report holds, counted (after `author`). */
  summary: ActivitySummary;
  /** The personal board first, then the projects; only boards with something to show. */
  boards: BoardActivity[];
}
export interface ActivitySummary {
  /** Tasks something happened to. */
  tasks: number;
  /** Tasks moved to a column of finished tasks. */
  done: number;
  created: number;
  updates: number;
  moves: number;
}
export interface BoardActivity {
  projectId: string;
  name: string;
  code: string;
  /** Most recently active first. */
  tasks: TaskActivity[];
}
export interface TaskActivity {
  id: string;
  code: string;
  title: string;
  columnName: string;
  columnColor: Color;
  columnDone: boolean;
  typeName: string | null;
  typeColor: Color | null;
  /** In the trash now. */
  deleted: boolean;
  /** Oldest first. */
  events: ActivityEvent[];
}
/** A task field whose edit a report names. */
export type EditedField = 'title' | 'description' | 'type' | 'priority' | 'startDate' | 'dueDate' | 'assignees' | 'source' | 'sourceDetail';
/** Something that happened to a task; `at`: ms epoch. */
export type ActivityEvent =
  | { kind: 'created'; at: number; author: string }
  /** Column names as they were; `done`: `to` holds finished tasks. */
  | { kind: 'moved'; at: number; author: string; from: string; to: string; done: boolean }
  | { kind: 'update'; at: number; author: string; id: string; text: string }
  /** The last edit in the range of these fields; who made it is not known. */
  | { kind: 'edited'; at: number; fields: EditedField[]; customFields: string[] }
  | { kind: 'trashed'; at: number }
  | { kind: 'restored'; at: number };
/** What a general notification reports: someone assigned you a task, changed your role, removed you from a project. */
export type GeneralKind = 'taskAssigned' | 'roleChanged' | 'removedFromProject';
/**
 * A notification of the bell's "General" tab (`notifications_general`): something another member did that concerns
 * you, recorded by the sync server and pulled with the sync. Read state is kept in this database.
 */
export interface GeneralNotification {
  /** The server's sequence number, as a string. */
  id: string;
  kind: GeneralKind;
  projectId: string;
  /** Its current name while the project is here, otherwise the name when it happened. */
  projectName: string;
  /** "" unless `taskAssigned`. */
  taskId: string;
  /** Its current title while the task is here. */
  taskTitle: string;
  /** The task is on a board here (not in the trash): it can be opened. */
  taskAvailable: boolean;
  /** `roleChanged`: the new role; "" otherwise. */
  role: '' | Role;
  actorName: string;
  /** ms epoch. */
  createdAt: number;
  read: boolean;
}
/** Running in the tray and system notifications: settings of this computer, not of a profile. */
export interface BackgroundSettings {
  /** Closing the window keeps Workdesk running in the system tray (default true). */
  runInBackground: boolean;
  /** Start hidden when the user signs in to the computer (default false). */
  autostart: boolean;
  /** false where this build can't start with the computer (the Microsoft Store package). */
  autostartAvailable: boolean;
  /** System notifications for the General tab (default true). */
  notifyGeneral: boolean;
  /** System notifications for new project invitations (default true). */
  notifyInvitations: boolean;
  /** One system notification a day about due tasks (default true). */
  notifyDue: boolean;
}
export type BackgroundChanges = Partial<Omit<BackgroundSettings, 'autostartAvailable'>>;
/**
 * Payload of `workdesk://notification-open`: a system notification was clicked (Rust has brought the window to the
 * front). With `projectId` and `taskId` it was about that task; otherwise it opens the bell on `tab`.
 */
export interface NotificationOpen {
  tab: 'general' | 'invitations' | 'due';
  projectId?: string | null;
  taskId?: string | null;
}
export interface AppInfo {
  version: string;
  dbPath: string;
  mcp: { command: string; args: string[] };
  platform: 'linux' | 'macos' | 'windows';
}
export interface UpdateSupport {
  supported: boolean;
  currentVersion: string;
  /** Why this build cannot update itself. */
  reason: string | null;
}
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  date: number | null;
  notes: string | null;
}
export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

// Account & sync (docs/ipc.md → Account & sync). The UI never sees a token.
export interface AccountUser {
  id: string;
  email: string;
  name: string;
  /** The account's picture, a `data:image/…` URL: one it uploaded, else its Google picture; "" = none (D121). */
  avatar: string;
  /** `avatar` is one the account uploaded (not its Google picture). */
  avatarCustom: boolean;
}
export interface AccountStatus {
  signedIn: boolean;
  /** null when signed out. */
  user: AccountUser | null;
  /** Last used server, or the default one. */
  serverUrl: string;
  /** Which database the app shows. */
  profile: 'local' | 'account';
  /** false when no OS keychain is available (sign-in lasts until the app quits). */
  rememberSignIn: boolean;
}
export type SyncState = 'disabled' | 'idle' | 'syncing' | 'offline' | 'error' | 'signedOut';
export interface SyncStatus {
  /** 'disabled' when signed out. */
  state: SyncState;
  /** ms epoch of the last successful sync. */
  lastSyncAt: number | null;
  /** Local changes not pushed yet. */
  pending: number;
  /** Readable sentence, never a token. */
  lastError: string | null;
  /** 'offline' | 'server' | 'signed_out' | 'unsupported_protocol' | 'wrong_account' | … */
  lastErrorCode: string | null;
}
/** What the local profile holds (asked about on the first sign-in of an account on this device). */
export interface LocalSummary {
  tasks: number;
  notes: number;
  /** Live drawings (not counting the trash). */
  drawings: number;
  columns: number;
  types: number;
  people: number;
}
export type SignInResult =
  | { kind: 'signedIn'; status: AccountStatus }
  /** First sign-in of this account here and the local profile has data: ask, then `accountFinishSignIn`. */
  | { kind: 'askImport'; user: AccountUser; localSummary: LocalSummary };

// Projects (docs/ipc.md → Projects): shared boards of the account database.
/**
 * owner: everything; manager: every task and the board (columns, types, people, fields); developer: sees and changes
 * only the tasks assigned to them, creates tasks (assigned to them), deletes none, can't change the board.
 */
export type Role = 'owner' | 'manager' | 'developer';
/** The roles an owner gives (`projectsInvite`, `projectsSetMemberRole`). */
export type MemberRole = Exclude<Role, 'owner'>;
export const MEMBER_ROLES: MemberRole[] = ['manager', 'developer'];
export interface ProjectMember {
  userId: string;
  name: string;
  email: string;
  role: Role;
  joinedAt: number;
  /** The member's person on the board: assigning a task to it assigns the member. */
  personId: string;
}
/** Pending: invited, not joined yet. */
export interface ProjectInvite {
  email: string;
  invitedAt: number;
  /** The role joining gives. */
  role: Role;
}
/** `projectsInvite`: the invitation, and whether the server emailed the address a link to the project. */
export interface SentInvite extends ProjectInvite {
  emailed: boolean;
}
/** A board of this database: the personal one or a project. */
export interface Project {
  /** Its workspace id. */
  id: string;
  name: string;
  /** Short code, upper case (e.g. "WEB"); "" = none (the personal board, a project from before codes). */
  code: string;
  /** "emoji:<emoji>", a `data:image/…;base64,…` URL, or "" = none. */
  icon: string;
  /** The personal board: can't be shared, renamed, deleted or left. */
  personal: boolean;
  /** This account's role ('owner' for the personal board). */
  role: Role;
  /** This account's person on the board ("" for the personal board): a developer sees only the tasks assigned to it. */
  personId: string;
  /** "" while unknown (before the first sync, or a project created offline). */
  ownerId: string;
  /** The owner first, then by joining time; [] for the personal board. */
  members: ProjectMember[];
  /** Oldest first. */
  invites: ProjectInvite[];
  /** The sync server knows it. false: created here and not synced yet (can't be shared yet), or the local profile's board. */
  registered: boolean;
  /** The board the `board_*` commands work on (exactly one). */
  current: boolean;
}
/** An invitation to this account, as of the last sync (so it shows offline). */
/** A change of a project's settings (`projectsUpdate`): what is missing stays as it is. */
export interface ProjectChanges {
  name?: string;
  code?: string;
  /** "" removes the icon. */
  icon?: string;
}
export interface Invitation {
  projectId: string;
  projectName: string;
  invitedByName: string;
  invitedByEmail: string;
  invitedAt: number;
  /** The role joining gives. */
  role: Role;
}
/** Payload of `workdesk://projects-changed`: what `projects_list` and `projects_invitations` return now. */
export interface ProjectsState {
  projects: Project[];
  invitations: Invitation[];
}

// Trash (docs/ipc.md → Trash): the trash of every board, for the Trash view.
/** The board a trashed task is in; pass its `id` as `project` to restore or purge the task. */
export interface TrashBoard {
  id: string;
  name: string;
  personal: boolean;
  role: Role;
}
export interface TrashedTask {
  /** `deleted: true`. */
  task: Task;
  board: TrashBoard;
  /** ms epoch: when it went to the trash (on whichever device did it). */
  trashedAt: number;
}
/** A custom field in the trash of any board; pass `board.id` as `project` to restore or purge it. */
export interface TrashedField {
  /** `deleted: true`. */
  field: Field;
  board: TrashBoard;
  /** ms epoch: when it went to the trash (on whichever device did it). */
  trashedAt: number;
}

export type ApiErrorCode =
  | 'not_found'
  | 'ambiguous'
  | 'column_not_empty'
  | 'invalid'
  | 'storage'
  | 'update'
  | 'offline'
  | 'server'
  | 'auth'
  | 'cancelled'
  | 'keychain'
  | 'needs_account'
  | 'not_owner'
  | (string & {});
export interface ApiError {
  code: ApiErrorCode;
  message: string;
}

/** Settings keys (docs/ipc.md). */
export const SETTING_AUTO_UPDATE = 'autoUpdate';
export const SETTING_AUTO_TRASH_DAYS = 'board.autoTrashDays';
export const DATA_CHANGED_EVENT = 'workdesk://data-changed';
export const PROFILE_CHANGED_EVENT = 'workdesk://profile-changed';
export const SYNC_STATUS_EVENT = 'workdesk://sync-status';
export const PROJECTS_CHANGED_EVENT = 'workdesk://projects-changed';
export const OPEN_PROJECT_EVENT = 'workdesk://open-project';
export const NOTIFICATION_OPEN_EVENT = 'workdesk://notification-open';
/** Server address offered when nothing else is known (`account_status` normally returns it). */
export const DEFAULT_SERVER_URL = 'https://workdesk.thuongnm.info.vn';

// ---------------------------------------------------------------------------------------------------------------
// Helpers

/** Every error the UI sees has the `{ code, message }` shape. */
export function toApiError(e: unknown): ApiError {
  if (e && typeof e === 'object' && 'message' in e) {
    const o = e as { code?: unknown; message: unknown };
    return { code: typeof o.code === 'string' ? o.code : 'unknown', message: String(o.message) };
  }
  return { code: 'unknown', message: typeof e === 'string' ? e : 'Something went wrong.' };
}

export function errorMessage(e: unknown): string {
  return toApiError(e).message;
}

/**
 * Vietnamese text may arrive decomposed (NFD, e.g. from some input methods). The bundled font subsets only cover
 * precomposed letters, so every string crossing the boundary is normalised to NFC.
 */
export function nfc<T>(value: T): T {
  if (typeof value === 'string') return value.normalize('NFC') as T;
  if (Array.isArray(value)) return value.map(nfc) as T;
  if (value && typeof value === 'object' && !(value instanceof Channel)) {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) out[k] = nfc(v);
    return out as T;
  }
  return value;
}

/** `args` with `project` when one is given (a command then works on that board instead of the current one). */
function withProject(args: Record<string, unknown>, project: string | undefined): Record<string, unknown> | undefined {
  if (project) return { ...args, project };
  return Object.keys(args).length ? args : undefined;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return nfc(await invoke<T>(cmd, args ? nfc(args) : undefined));
  } catch (e) {
    throw toApiError(e);
  }
}

/** `call` for a command that takes raw bytes (the request's body, not JSON); what else it needs goes in `headers`. */
async function callWithBytes<T>(cmd: string, bytes: Uint8Array, headers: Record<string, string>): Promise<T> {
  try {
    return nfc(await invoke<T>(cmd, bytes, { headers }));
  } catch (e) {
    throw toApiError(e);
  }
}

/** A kind of file a save dialog offers: its name and extensions without the dot. */
export interface FileFilter {
  name: string;
  extensions: string[];
}
/** What the open / save dialogs offer for notes. */
const MARKDOWN_FILTERS = [{ name: 'Markdown', extensions: ['md', 'markdown', 'txt'] }];
/** What the save dialog offers for an exported drawing: the one format being exported. */
const DRAWING_FILTERS = {
  svg: [{ name: 'SVG image', extensions: ['svg'] }],
  png: [{ name: 'PNG image', extensions: ['png'] }],
};

async function dialog<T>(run: () => Promise<T>): Promise<T> {
  try {
    return nfc(await run());
  } catch (e) {
    throw toApiError(e);
  }
}

// ---------------------------------------------------------------------------------------------------------------
// Commands

export const api = {
  // Board — columns
  /** `project`: another board than the current one (My Board acting on a project's task). */
  boardListColumns: (project?: string) => call<Column[]>('board_list_columns', withProject({}, project)),
  boardCreateColumn: (name: string, color?: Color, position?: Position) =>
    call<Column>('board_create_column', { name, color, position }),
  boardRenameColumn: (column: string, name: string) => call<Column>('board_rename_column', { column, name }),
  boardSetColumnColor: (column: string, color: Color) => call<Column>('board_set_column_color', { column, color }),
  /** A done column's tasks are finished: they get no due-date notifications. */
  boardSetColumnDone: (column: string, done: boolean) => call<Column>('board_set_column_done', { column, done }),
  boardMoveColumn: (column: string, position: Position) => call<Column>('board_move_column', { column, position }),
  boardDeleteColumn: (column: string, moveTasksTo?: string) =>
    call<null>('board_delete_column', moveTasksTo ? { column, moveTasksTo } : { column }),

  // Board — tasks
  boardListTasks: (filter: TaskFilter) => call<Task[]>('board_list_tasks', { filter }),
  /** My Board: the tasks of every board (`filter.projects` narrows it); column, type and person match by name. */
  boardListAllTasks: (filter: TaskFilter) => call<Task[]>('board_list_all_tasks', { filter }),
  // `project` (optional, last): the task's board when it is not the current one (My Board).
  boardGetTask: (task: string, project?: string) => call<Task>('board_get_task', withProject({ task }, project)),
  boardCreateTask: (input: NewTask) => call<Task>('board_create_task', { input }),
  boardUpdateTask: (task: string, patch: TaskPatch, project?: string) =>
    call<Task>('board_update_task', withProject({ task, patch }, project)),
  boardMoveTask: (task: string, column: string | null, position: Position, project?: string) =>
    call<Task>('board_move_task', withProject({ task, column, position }, project)),
  boardDeleteTask: (task: string, project?: string) => call<Task>('board_delete_task', withProject({ task }, project)),
  /** `project`: the board the task is in (`TrashedTask.board.id`); omitted = the current board. */
  boardRestoreTask: (task: string, project?: string) =>
    call<Task>('board_restore_task', project ? { task, project } : { task }),
  /** Only from the trash. `project` as for `boardRestoreTask`. */
  boardPurgeTask: (task: string, project?: string) => call<null>('board_purge_task', project ? { task, project } : { task }),
  boardListTrash: () => call<Task[]>('board_list_trash'),
  /** Empties one board's trash (`project` omitted = the current board); resolves with how many were removed. */
  boardEmptyTrash: (project?: string) => call<number>('board_empty_trash', project ? { project } : undefined),
  /** The trash of every board (the personal one and each project), newest `trashedAt` first. */
  boardListTrashAll: () => call<TrashedTask[]>('board_list_trash_all'),

  // Board — types, people, sources
  boardListTypes: (project?: string) => call<TaskType[]>('board_list_types', withProject({}, project)),
  boardCreateType: (name: string, color?: Color) => call<TaskType>('board_create_type', { name, color }),
  boardUpdateType: (taskType: string, changes: { name?: string; color?: Color }) =>
    call<TaskType>('board_update_type', { taskType, ...changes }),
  boardDeleteType: (taskType: string) => call<number>('board_delete_type', { taskType }),
  boardListPeople: (project?: string) => call<Person[]>('board_list_people', withProject({}, project)),
  boardListSources: (project?: string) => call<string[]>('board_list_sources', withProject({}, project)),

  // Board — custom fields
  /** In order; `includeDeleted` adds the soft-deleted ones (`deleted: true`). */
  boardListFields: (includeDeleted = false, project?: string) =>
    call<Field[]>('board_list_fields', withProject({ includeDeleted }, project)),
  boardCreateField: (input: NewField) => call<Field>('board_create_field', { input }),
  boardUpdateField: (field: string, changes: FieldChanges) => call<Field>('board_update_field', { field, changes }),
  boardMoveField: (field: string, position: Position) => call<Field>('board_move_field', { field, position }),
  /** To the trash: the values stay and come back with `boardRestoreField`. */
  boardDeleteField: (field: string) => call<unknown>('board_delete_field', { field }),
  /** `project`: the board the field is in (`TrashedField.board.id`); omitted = the current board. */
  boardRestoreField: (field: string, project?: string) => call<Field>('board_restore_field', withProject({ field }, project)),
  /** Only from the trash; every task's value of it goes too. `project` as for `boardRestoreField`. */
  boardPurgeField: (field: string, project?: string) => call<null>('board_purge_field', withProject({ field }, project)),
  /** The trashed fields of every board (the personal one and each project), newest `trashedAt` first. */
  boardListFieldTrashAll: () => call<TrashedField[]>('board_list_field_trash_all'),
  /** Resolves with the stored value (null = empty). */
  boardSetFieldValue: (task: string, field: string, value: FieldValue, project?: string) =>
    call<FieldValue>('board_set_field_value', withProject({ task, field, value }, project)),

  // Board — task updates (timeline)
  /** Newest `at` first, then newest `createdAt`. */
  boardListTaskUpdates: (task: string, project?: string) =>
    call<TaskUpdate[]>('board_list_task_updates', withProject({ task }, project)),
  /** `at` defaults to now. */
  boardAddTaskUpdate: (task: string, text: string, at?: number, project?: string) =>
    call<TaskUpdate>('board_add_task_update', withProject(at === undefined ? { task, text } : { task, at, text }, project)),
  boardUpdateTaskUpdate: (update: string, changes: { at?: number; text?: string }, project?: string) =>
    call<TaskUpdate>('board_update_task_update', withProject({ update, ...changes }, project)),
  /** Soft delete (`boardRestoreTaskUpdate` brings it back). */
  boardDeleteTaskUpdate: (update: string, project?: string) =>
    call<null>('board_delete_task_update', withProject({ update }, project)),
  boardRestoreTaskUpdate: (update: string, project?: string) =>
    call<TaskUpdate>('board_restore_task_update', withProject({ update }, project)),
  /**
   * Copies the task into another board (`project`: its id) and moves the original to its board's trash (`from`: that
   * board, when it is not the current one). Resolves with the new task.
   */
  boardMoveTaskToProject: (task: string, project: string, from?: string) =>
    call<Task>('board_move_task_to_project', from ? { task, project, from } : { task, project }),

  // Projects (shared boards). Membership commands need the server (`offline` otherwise); their result arrives with
  // the sync that follows, as `workdesk://projects-changed`.
  /** The personal board first, then the projects, oldest first. Local profile: the personal board only. */
  projectsList: () => call<Project[]>('projects_list'),
  projectsCurrent: () => call<Project>('projects_current'),
  /** The `board_*` commands work on that board from now on (kept on this device only). */
  projectsSetCurrent: (project: string) => call<Project>('projects_set_current', { project }),
  /** Works offline (`registered: false` until the next sync). `code` is required; `icon` as in `Project.icon`. */
  projectsCreate: (name: string, code: string, icon?: string) =>
    call<Project>('projects_create', icon ? { name, code, icon } : { name, code }),
  /** Owner only. */
  projectsRename: (project: string, name: string) => call<Project>('projects_rename', { project, name }),
  /** Owner only: the name, code and/or icon ("" removes the icon). */
  projectsUpdate: (project: string, changes: ProjectChanges) => call<Project>('projects_update', { project, changes }),
  /** Owner only; deleted for every member. */
  projectsDelete: (project: string) => call<null>('projects_delete', { project }),
  /**
   * Owner only. `role`: what joining gives (default manager). The server emails the address a link to the project, in
   * `locale` (the app's language), when it is set up for it (`emailed`); the person also sees the invitation in
   * Workdesk once signed in with that address.
   */
  projectsInvite: (project: string, email: string, role: MemberRole, locale: string) =>
    call<SentInvite>('projects_invite', { project, email, role, locale }),
  /** Owner only. `member`: a user id (the UI), an email address or a name. */
  projectsSetMemberRole: (project: string, member: string, role: MemberRole) =>
    call<null>('projects_set_member_role', { project, member, role }),
  projectsCancelInvite: (project: string, email: string) => call<null>('projects_cancel_invite', { project, email }),
  /** `member`: a user id (the UI), an email address or a name. */
  projectsRemoveMember: (project: string, member: string) => call<null>('projects_remove_member', { project, member }),
  /** Managers and developers. Changes not synced yet are lost with the project. */
  projectsLeave: (project: string) => call<null>('projects_leave', { project }),
  /** As of the last sync (works offline); [] in the local profile. */
  projectsInvitations: () => call<Invitation[]>('projects_invitations'),
  /** `project`: the invitation's `projectId`. The project arrives with the next sync. */
  projectsJoin: (project: string) => call<null>('projects_join', { project }),
  projectsDecline: (project: string) => call<null>('projects_decline', { project }),

  // Notes
  /** Live notes: pinned first, then most recently updated. */
  notesList: (filter: NoteFilter) => call<Note[]>('notes_list', { filter }),
  /** A trashed note comes back with `deleted: true`. */
  notesGet: (note: string) => call<Note>('notes_get', { note }),
  notesCreate: (input: NewNote) => call<Note>('notes_create', { input }),
  notesUpdate: (note: string, patch: NotePatch) => call<Note>('notes_update', { note, patch }),
  /** Moves the note to the trash. */
  notesDelete: (note: string) => call<Note>('notes_delete', { note }),
  notesRestore: (note: string) => call<Note>('notes_restore', { note }),
  /** Only from the trash. */
  notesPurge: (note: string) => call<null>('notes_purge', { note }),
  /** Most recently trashed first. */
  notesListTrash: () => call<Note[]>('notes_list_trash'),
  notesEmptyTrash: () => call<number>('notes_empty_trash'),
  /** Writes the stored body to that file. */
  notesExport: (note: string, path: string) => call<null>('notes_export', { note, path }),
  /** One note per file (title = file name without `.md`); all or nothing (`invalid` names the bad file). */
  notesImport: (paths: string[]) => call<Note[]>('notes_import', { paths }),

  // Drawings
  /** Live drawings: pinned first, then most recently changed. */
  drawingsList: (filter: DrawingFilter) => call<Drawing[]>('drawings_list', { filter }),
  /** A trashed drawing comes back with `drawing.deleted: true`. */
  drawingsGet: (drawing: string) => call<DrawingContent>('drawings_get', { drawing }),
  /** `drawingsGet` for the editor: first purges the elements erased more than 7 days ago. */
  drawingsOpen: (drawing: string) => call<DrawingContent>('drawings_open', { drawing }),
  drawingsCreate: (input: NewDrawing) => call<Drawing>('drawings_create', { input }),
  drawingsUpdate: (drawing: string, patch: DrawingPatch) => call<Drawing>('drawings_update', { drawing, patch }),
  /** Moves the drawing to the trash (its elements stay as they are). */
  drawingsDelete: (drawing: string) => call<Drawing>('drawings_delete', { drawing }),
  drawingsRestore: (drawing: string) => call<Drawing>('drawings_restore', { drawing }),
  /** Only from the trash; its elements go with it. */
  drawingsPurge: (drawing: string) => call<null>('drawings_purge', { drawing }),
  /** Most recently trashed first. */
  drawingsListTrash: () => call<Drawing[]>('drawings_list_trash'),
  drawingsEmptyTrash: () => call<number>('drawings_empty_trash'),
  /** One change (one undo step), all or nothing; `invalid` for a drawing in the trash. */
  drawingsApply: (drawing: string, changes: ElementChanges) =>
    call<AppliedChanges>('drawings_apply', { drawing, changes }),
  /** Writes an exported drawing to `path` (.svg: SVG text, `utf8`; .png: PNG bytes, `base64`), replacing the file. */
  drawingsExport: (path: string, data: string, encoding: ExportEncoding) =>
    call<null>('drawings_export', { path, data, encoding }),

  // Notifications
  /**
   * Tasks due on or before `until`, on every board of the open database; dates "YYYY-MM-DD" in local time. Leaves
   * out trashed tasks, done columns and tasks without a due date. Overdue first, then today, then upcoming.
   */
  notificationsDue: (today: string, until: string) => call<DueTask[]>('notifications_due', { today, until }),
  /** The General tab: newest first, at most 200; [] in the local profile. */
  notificationsGeneral: () => call<GeneralNotification[]>('notifications_general'),
  /** Marks those general notifications read; `null` = all of them. */
  notificationsMarkRead: (ids: string[] | null) => call<null>('notifications_mark_read', { ids }),

  // Report (docs/ipc.md → Report)
  /** The tasks something happened to between `query.from` and `query.to`, board by board. */
  reportActivity: (query: ActivityQuery) => call<Activity>('report_activity', { query }),

  // Tools (docs/ipc.md → files_save; the tools themselves run in the UI, DECISIONS D130)
  /** Writes `bytes` to `path`, picked with `pickToolSavePath`, replacing the file. The bytes go raw, not as JSON. */
  filesSave: (path: string, bytes: Uint8Array) =>
    callWithBytes<null>('files_save', bytes, { 'x-workdesk-path': encodeURIComponent(path) }),
  /**
   * Writes `bytes` as a new file `name` in `folder` (from `pickFolder`), never replacing a file: a taken name becomes
   * "name (2).ext". Resolves with the path written. `name` is a plain file name, no folder in it.
   */
  filesSaveToFolder: (folder: string, name: string, bytes: Uint8Array) =>
    callWithBytes<string>('files_save_to_folder', bytes, {
      'x-workdesk-folder': encodeURIComponent(folder),
      'x-workdesk-name': encodeURIComponent(name),
    }),

  // Files (dialog plugin)
  /** Native open / save dialogs exist (false in the browser preview). */
  canPickFiles: () => isTauri(),
  /** Asks for Markdown files to import; `[]` when cancelled. */
  pickMarkdownFiles: () =>
    dialog(async () => (await dialogOpen({ multiple: true, directory: false, filters: MARKDOWN_FILTERS })) ?? []),
  /** Asks where to save a Markdown file; `null` when cancelled. */
  pickSavePath: (defaultName: string) => dialog(() => dialogSave({ defaultPath: defaultName, filters: MARKDOWN_FILTERS })),
  /** Asks where to save what a tool made; `filters` are the kinds of file offered. `null` when cancelled. */
  pickToolSavePath: (defaultName: string, filters: FileFilter[]) =>
    dialog(() => dialogSave({ defaultPath: defaultName, filters })),
  /** Asks for a folder to save several files into (a tool's batch); `null` when cancelled. */
  pickFolder: () => dialog(() => dialogOpen({ directory: true, multiple: false })),
  /** Asks where to save an exported drawing in `format`; `null` when cancelled. */
  pickDrawingSavePath: (defaultName: string, format: 'svg' | 'png') =>
    dialog(() => dialogSave({ defaultPath: defaultName, filters: DRAWING_FILTERS[format] })),

  // Search, settings, app
  search: (text: string, limit?: number, kinds: SearchKind[] = ['task', 'note', 'drawing']) =>
    call<SearchHit[]>('search', { query: { text, kinds, limit } }),
  settingsGet: (key: string) => call<string | null>('settings_get', { key }),
  settingsSet: (key: string, value: string) => call<null>('settings_set', { key, value }),
  appInfo: () => call<AppInfo>('app_info'),
  /** The language of the system notifications Rust shows. */
  appSetLocale: (locale: Locale) => call<null>('app_set_locale', { locale }),
  backgroundGet: () => call<BackgroundSettings>('background_get'),
  /** Changes what is given; resolves with every setting as it is now. */
  backgroundSet: (settings: BackgroundChanges) => call<BackgroundSettings>('background_set', { settings }),

  // Updater
  updateSupport: () => call<UpdateSupport>('update_support'),
  updateCheck: () => call<UpdateInfo | null>('update_check'),
  /** Downloads and verifies the update found by the last check; resolves with its version. */
  updateDownload: (onProgress: (p: UpdateProgress) => void) => {
    const channel = new Channel<UpdateProgress>();
    channel.onmessage = onProgress;
    return call<string>('update_download', { onProgress: channel });
  },
  /** Installs the downloaded update and restarts the app (never resolves on success). */
  updateInstall: () => call<void>('update_install'),

  // Account & sync
  accountStatus: () => call<AccountStatus>('account_status'),
  /** Sign-in providers of that server (`['google']` or `[]`); rejects with `offline` / `server` / `invalid`. */
  accountProviders: (serverUrl: string) => call<string[]>('account_providers', { serverUrl }),
  /** Opens the system browser and waits (≤ 5 min); rejects with `cancelled`, `offline`, `server`, `auth`. */
  accountSignInGoogle: (serverUrl: string) => call<SignInResult>('account_sign_in_google', { serverUrl }),
  /** A waiting `accountSignInGoogle` then rejects with `cancelled`. */
  accountCancelSignIn: () => call<null>('account_cancel_sign_in'),
  /** After `askImport`; `importLocal: true` copies the local data into the account. */
  accountFinishSignIn: (importLocal: boolean) => call<AccountStatus>('account_finish_sign_in', { importLocal }),
  /** Signs out (works offline); the app goes back to the local profile. */
  accountSignOut: () => call<AccountStatus>('account_sign_out'),
  /** Uploads the signed-in account's picture (a `data:image/(png|jpeg|webp)` URL of at most 32 KB; D121). */
  accountSetAvatar: (avatar: string) => call<AccountStatus>('account_set_avatar', { avatar }),
  /** Back to the account's Google picture (D121). */
  accountRemoveAvatar: () => call<AccountStatus>('account_remove_avatar'),
  syncStatus: () => call<SyncStatus>('sync_status'),
  /** Starts a sync; progress arrives as `workdesk://sync-status`. */
  syncNow: () => call<null>('sync_now'),

  // Events and system
  /** `workdesk://data-changed`: another process (the MCP server) wrote to the database. Returns an unsubscribe. */
  onDataChanged: async (handler: () => void): Promise<() => void> => listen(DATA_CHANGED_EVENT, () => handler()),
  /** `workdesk://profile-changed`: the app switched database (sign-in, sign-out). Returns an unsubscribe. */
  onProfileChanged: async (handler: () => void): Promise<() => void> => listen(PROFILE_CHANGED_EVENT, () => handler()),
  /** `workdesk://sync-status`: the sync status changed. Returns an unsubscribe. */
  onSyncStatus: async (handler: (status: SyncStatus) => void): Promise<() => void> =>
    listen<SyncStatus>(SYNC_STATUS_EVENT, (e) => handler(nfc(e.payload))),
  /** `workdesk://projects-changed`: a sync or the MCP server changed the projects or the invitations. Returns an unsubscribe. */
  onProjectsChanged: async (handler: (state: ProjectsState) => void): Promise<() => void> =>
    listen<ProjectsState>(PROJECTS_CHANGED_EVENT, (e) => handler(nfc(e.payload))),
  /** The project a `workdesk://project/<id>` link asked to open, once (null when none waits). */
  appTakeOpenRequest: () => call<string | null>('app_take_open_request'),
  /** `workdesk://open-project`: a link waits (`appTakeOpenRequest`). Returns an unsubscribe. */
  onOpenProject: async (handler: () => void): Promise<() => void> => listen(OPEN_PROJECT_EVENT, () => handler()),
  /** `workdesk://notification-open`: a system notification was clicked. Returns an unsubscribe. */
  onNotificationOpen: async (handler: (open: NotificationOpen) => void): Promise<() => void> =>
    listen<NotificationOpen>(NOTIFICATION_OPEN_EVENT, (e) => handler(nfc(e.payload))),
  /** Opens a URL in the system browser. */
  openUrl: async (url: string) => {
    try {
      await openerOpenUrl(url);
    } catch (e) {
      throw toApiError(e);
    }
  },
};

export type Api = typeof api;
