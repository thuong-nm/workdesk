// The ONLY bridge between the UI and Rust (docs/ipc.md). Typed wrappers around Tauri `invoke`, `listen`,
// `Channel` and the opener plugin. Tests mock this module.
import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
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
export interface SearchHit {
  kind: 'task';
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

export type ApiErrorCode = 'not_found' | 'ambiguous' | 'column_not_empty' | 'invalid' | 'storage' | (string & {});
export interface ApiError {
  code: ApiErrorCode;
  message: string;
}

/** Settings keys (docs/ipc.md). */
export const SETTING_AUTO_UPDATE = 'autoUpdate';
export const DATA_CHANGED_EVENT = 'workdesk://data-changed';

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

  // Search, settings, app
  search: (text: string, limit?: number) => call<SearchHit[]>('search', { query: { text, kinds: ['task'], limit } }),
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

  // Events and system
  /** `workdesk://data-changed`: another process (the MCP server) wrote to the database. Returns an unsubscribe. */
  onDataChanged: async (handler: () => void): Promise<() => void> => listen(DATA_CHANGED_EVENT, () => handler()),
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
