// The ONLY bridge between the UI and Rust (docs/ipc.md). Typed wrappers around Tauri `invoke`, `listen`,
// `Channel`, the opener plugin and the dialog plugin (open / save file). Tests mock this module.
import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open as dialogOpen, save as dialogSave } from '@tauri-apps/plugin-dialog';
import { openUrl as openerOpenUrl } from '@tauri-apps/plugin-opener';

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
}
export interface Task {
  id: string;
  title: string;
  columnId: string;
  columnName: string;
  typeId: string | null;
  typeName: string | null;
  typeColor: Color | null;
  source: string;
  /** Markdown. */
  description: string;
  assignees: Person[];
  sortKey: string;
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
  assignees?: string[];
  position?: Position;
}
export interface TaskPatch {
  title?: string;
  /** "" clears the type. */
  taskType?: string;
  source?: string;
  description?: string;
  /** Replaces the list; names (new names create people). */
  assignees?: string[];
}
export interface TaskFilter {
  column?: string;
  assignee?: string;
  taskType?: string;
  text?: string;
  limit?: number;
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
export type SearchKind = 'task' | 'note';
export interface SearchHit {
  kind: SearchKind;
  id: string;
  title: string;
  container: string | null;
  snippet: string | null;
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
  columns: number;
  types: number;
  people: number;
}
export type SignInResult =
  | { kind: 'signedIn'; status: AccountStatus }
  /** First sign-in of this account here and the local profile has data: ask, then `accountFinishSignIn`. */
  | { kind: 'askImport'; user: AccountUser; localSummary: LocalSummary };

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
  | (string & {});
export interface ApiError {
  code: ApiErrorCode;
  message: string;
}

/** Settings keys (docs/ipc.md). */
export const SETTING_AUTO_UPDATE = 'autoUpdate';
export const DATA_CHANGED_EVENT = 'workdesk://data-changed';
export const PROFILE_CHANGED_EVENT = 'workdesk://profile-changed';
export const SYNC_STATUS_EVENT = 'workdesk://sync-status';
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

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return nfc(await invoke<T>(cmd, args ? nfc(args) : undefined));
  } catch (e) {
    throw toApiError(e);
  }
}

/** What the open / save dialogs offer for notes. */
const MARKDOWN_FILTERS = [{ name: 'Markdown', extensions: ['md', 'markdown', 'txt'] }];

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
  boardListColumns: () => call<Column[]>('board_list_columns'),
  boardCreateColumn: (name: string, color?: Color, position?: Position) =>
    call<Column>('board_create_column', { name, color, position }),
  boardRenameColumn: (column: string, name: string) => call<Column>('board_rename_column', { column, name }),
  boardSetColumnColor: (column: string, color: Color) => call<Column>('board_set_column_color', { column, color }),
  boardMoveColumn: (column: string, position: Position) => call<Column>('board_move_column', { column, position }),
  boardDeleteColumn: (column: string, moveTasksTo?: string) =>
    call<null>('board_delete_column', moveTasksTo ? { column, moveTasksTo } : { column }),

  // Board — tasks
  boardListTasks: (filter: TaskFilter) => call<Task[]>('board_list_tasks', { filter }),
  boardGetTask: (task: string) => call<Task>('board_get_task', { task }),
  boardCreateTask: (input: NewTask) => call<Task>('board_create_task', { input }),
  boardUpdateTask: (task: string, patch: TaskPatch) => call<Task>('board_update_task', { task, patch }),
  boardMoveTask: (task: string, column: string | null, position: Position) =>
    call<Task>('board_move_task', { task, column, position }),
  boardDeleteTask: (task: string) => call<Task>('board_delete_task', { task }),
  boardRestoreTask: (task: string) => call<Task>('board_restore_task', { task }),
  boardPurgeTask: (task: string) => call<null>('board_purge_task', { task }),
  boardListTrash: () => call<Task[]>('board_list_trash'),
  boardEmptyTrash: () => call<number>('board_empty_trash'),

  // Board — types, people, sources
  boardListTypes: () => call<TaskType[]>('board_list_types'),
  boardCreateType: (name: string, color?: Color) => call<TaskType>('board_create_type', { name, color }),
  boardUpdateType: (taskType: string, changes: { name?: string; color?: Color }) =>
    call<TaskType>('board_update_type', { taskType, ...changes }),
  boardDeleteType: (taskType: string) => call<number>('board_delete_type', { taskType }),
  boardListPeople: () => call<Person[]>('board_list_people'),
  boardListSources: () => call<string[]>('board_list_sources'),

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

  // Files (dialog plugin)
  /** Native open / save dialogs exist (false in the browser preview). */
  canPickFiles: () => isTauri(),
  /** Asks for Markdown files to import; `[]` when cancelled. */
  pickMarkdownFiles: () =>
    dialog(async () => (await dialogOpen({ multiple: true, directory: false, filters: MARKDOWN_FILTERS })) ?? []),
  /** Asks where to save a Markdown file; `null` when cancelled. */
  pickSavePath: (defaultName: string) => dialog(() => dialogSave({ defaultPath: defaultName, filters: MARKDOWN_FILTERS })),

  // Search, settings, app
  search: (text: string, limit?: number, kinds: SearchKind[] = ['task', 'note']) =>
    call<SearchHit[]>('search', { query: { text, kinds, limit } }),
  settingsGet: (key: string) => call<string | null>('settings_get', { key }),
  settingsSet: (key: string, value: string) => call<null>('settings_set', { key, value }),
  appInfo: () => call<AppInfo>('app_info'),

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
