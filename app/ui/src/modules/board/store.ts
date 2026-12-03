// Board module state (Zustand). All data comes from `@/lib/api`; moves are optimistic and revert on failure.
import { create } from 'zustand';
import {
  api,
  errorMessage,
  toApiError,
  type Color,
  type Column,
  type Field,
  type FieldChanges,
  type FieldValue,
  type NewField,
  type NewTask,
  type Person,
  type Position,
  type Project,
  type Task,
  type TaskFilter,
  type TaskPatch,
  type TaskType,
  type TaskUpdate,
} from '@/lib/api';
import { S } from '@/lib/strings';
import { toast, toastError } from '@/stores/toasts';
import { boardName, currentProject, projectErrorMessage, useProjects } from '@/stores/projects';
import { columnDropPosition, dropPosition } from './dnd';
import { effectiveSort, readSortPref, sortTasks, storeSortPref, type SortChoice } from './sort';
import { DEFAULT_COLUMN_LIMIT, limitOf, readColumnLimits, storeColumnLimit, type ColumnLimits } from './columnLimits';
import { isEmptyValue } from './fields';

export const SEARCH_DEBOUNCE_MS = 200;

export interface BoardFilter {
  text: string;
  /** Type id, "" = any. */
  taskType: string;
  /** Person id, "" = anyone. */
  assignee: string;
  /** My Board: only this board's tasks (its id), "" = every board. */
  project: string;
}

/**
 * What My Board knows of another board whose tasks it shows: its own columns, types, people, fields and sources (the
 * panel, the card and the context menu of such a task use them).
 */
export interface BoardMeta {
  columns: Column[];
  types: TaskType[];
  people: Person[];
  fields: Field[];
  sources: string[];
}

/** The right-click menu of a card: the task, and where to draw it (viewport coordinates). */
export interface TaskMenu {
  taskId: string;
  x: number;
  y: number;
}

type Status = 'idle' | 'loading' | 'ready' | 'error';

export interface BoardState {
  status: Status;
  error: string | null;
  /** The board shown (its id; null until the projects are known). */
  boardId: string | null;
  /**
   * My Board: the personal board shows the tasks of every board (a signed-in account with projects). A project's task
   * shows in My Board's column of the same name as its own (see `displayColumnId`), and every command about it names
   * its board.
   */
  allBoards: boolean;
  /** My Board: the other boards' columns, types, people, fields and sources, by board id. */
  others: Record<string, BoardMeta>;
  /** The boards the loaded data covers (see `coverage`): a change of the projects that changes it reloads. */
  coverage: string;
  /** My Board: the column a project's task really is in (its own board's), by task id; `tasks` hold My Board's. */
  homes: Record<string, { columnId: string; columnName: string }>;
  columns: Column[];
  /** Live tasks matching the filter, board order (on My Board, a project's task under My Board's column). */
  tasks: Task[];
  types: TaskType[];
  people: Person[];
  sources: string[];
  filter: BoardFilter;
  /** How cards are ordered inside each column (a preference of this computer, see ./sort). */
  sort: SortChoice;
  /** Cards each column draws at first, by column id (a preference of this computer, see ./columnLimits). */
  columnLimits: ColumnLimits;
  /**
   * Cards a column draws now, by column id, once it differs from its limit (scrolled down, a task opened further
   * down, a card dropped in). Back to the limits when the filter, the search, the sort or the board changes.
   */
  shown: Record<string, number>;
  /** Custom fields of the board, in order (active ones). */
  fields: Field[];
  /** Soft-deleted fields (Settings → Fields → Deleted fields). */
  deletedFields: Field[];
  /** Set when the fields could not be loaded (the board works without them). */
  fieldsError: string | null;
  /** Detail panel. */
  selectedId: string | null;
  /** Latest known copy of the selected task (it may be hidden by the filter); null = gone. */
  selected: Task | null;
  selectedGone: boolean;
  /** Quick-create dialog: open with this column preselected (null = default column). */
  creating: { columnId: string | null } | null;
  /** Updates timeline of the task open in the detail panel (newest first). */
  updates: TaskUpdate[];
  /** The task `updates` belongs to (null = none loaded). */
  updatesFor: string | null;
  updatesStatus: Status;
  updatesError: string | null;
  /** The right-click menu of a card, when open. */
  menu: TaskMenu | null;

  load: () => Promise<void>;
  reload: () => Promise<void>;
  /** Another database is now active: forget everything (filters, selection, trash, dialogs) and load it. */
  resetForProfile: () => Promise<void>;
  /** Another board is now current (`projects_set_current`, or the current project is gone): forget this one, load it. */
  resetForProject: () => Promise<void>;
  reloadTasks: () => Promise<void>;
  setSearchText: (text: string) => void;
  setFilter: (patch: Partial<Omit<BoardFilter, 'text'>>) => void;
  clearFilters: () => void;
  setSort: (sort: SortChoice) => void;
  /** "Tasks shown" of a column (1–500, checked by the caller): saved on this computer; the column draws that many. */
  setColumnLimit: (columnId: string, limit: number) => void;
  /** The column was scrolled near its bottom: it draws its limit's worth of cards more. */
  showMore: (columnId: string) => void;

  select: (id: string | null) => void;
  openCreate: (columnId?: string | null) => void;
  closeCreate: () => void;
  createTask: (input: NewTask) => Promise<Task | null>;
  /** Resolves false when it could not be saved (the error is shown as a toast). */
  updateTask: (id: string, patch: TaskPatch) => Promise<boolean>;
  /**
   * A dropped card. Manual sort: lands where it was dropped (`orderedIds` = the target column's visible order after
   * the drop). Sorted: only a move to another column counts (it goes on top there; the sort decides where it shows);
   * a drop in its own column changes nothing.
   */
  moveTask: (taskId: string, columnId: string, orderedIds: string[]) => Promise<void>;
  /** To a column of the task's own board (on My Board, a project's task goes to its own project's column). */
  moveTaskToColumn: (taskId: string, columnId: string) => Promise<void>;
  deleteTask: (id: string) => Promise<void>;
  /** A task that left this board (moved to another project): off the board and out of the panel. */
  dropTask: (task: Task) => void;
  /**
   * Moves a task to another board (`board_move_task_to_project`): a copy goes there, the original to its board's
   * trash. Resolves with the error to show, or null when moved (a toast says so).
   */
  moveTaskToProject: (task: Task, projectId: string) => Promise<string | null>;
  openMenu: (menu: TaskMenu) => void;
  closeMenu: () => void;

  createColumn: (name: string, color?: Color) => Promise<void>;
  renameColumn: (id: string, name: string) => Promise<void>;
  setColumnColor: (id: string, color: Color) => Promise<void>;
  moveColumn: (id: string, orderedIds: string[]) => Promise<void>;
  /** Resolves false when the column still has tasks and no target was given. */
  deleteColumn: (id: string, moveTasksTo?: string) => Promise<boolean>;

  /** "Done column": its tasks are finished and send no due-date reminders. */
  setColumnDone: (id: string, done: boolean) => Promise<void>;
  /** Undo of a delete, on the board it was deleted from. (The trash itself is the app's Trash view, ./trash.ts.) */
  restoreTask: (id: string, project?: string) => Promise<void>;

  createType: (name: string, color?: Color) => Promise<void>;
  updateType: (id: string, changes: { name?: string; color?: Color }) => Promise<void>;
  deleteType: (id: string) => Promise<void>;
  /** How many live tasks use a type (Settings warns before deleting it). */
  countTasksWithType: (id: string) => Promise<number>;

  loadFields: () => Promise<void>;
  /** Resolves with the error message (e.g. the 50-field limit, a name already used), or null when created. */
  createField: (input: NewField) => Promise<string | null>;
  updateField: (id: string, changes: FieldChanges) => Promise<boolean>;
  moveField: (id: string, orderedIds: string[]) => Promise<void>;
  deleteField: (id: string) => Promise<void>;
  restoreField: (id: string) => Promise<void>;
  /** Optimistic; `null` (or "" / []) clears it. Resolves false when it was not saved (shown as a toast). */
  setFieldValue: (taskId: string, fieldId: string, value: FieldValue) => Promise<boolean>;

  /** Loads the updates of a task (silently when they are already shown). */
  loadUpdates: (taskId: string) => Promise<void>;
  /** `at` omitted = now. Resolves false when it was not added (the error is shown as a toast). */
  addUpdate: (taskId: string, text: string, at?: number) => Promise<boolean>;
  editUpdate: (id: string, changes: { at?: number; text?: string }) => Promise<boolean>;
  /** Deleted at once; the toast offers Undo. */
  deleteUpdate: (id: string) => Promise<void>;
  restoreUpdate: (id: string) => Promise<void>;
}

/** Newest `at` first, then the newest written. */
export const sortUpdates = (list: TaskUpdate[]) => [...list].sort((a, b) => b.at - a.at || b.createdAt - a.createdAt);

const EMPTY_FILTER: BoardFilter = { text: '', taskType: '', assignee: '', project: '' };

/** `board_list_fields(includeDeleted)` → active and deleted fields; null when it failed (the board still loads). */
async function fetchFields(): Promise<{ fields: Field[]; deletedFields: Field[]; fieldsError: string | null } | { fieldsError: string }> {
  try {
    const all = (await api.boardListFields(true)) ?? [];
    return { fields: all.filter((f) => !f.deleted), deletedFields: all.filter((f) => f.deleted), fieldsError: null };
  } catch (e) {
    return { fieldsError: errorMessage(e) };
  }
}

/** A task with one field value set (`null` / empty removes it, like the core's `values`). */
function withValue(task: Task, fieldId: string, value: FieldValue | undefined): Task {
  const values = { ...(task.values ?? {}) };
  if (value === undefined || isEmptyValue(value)) delete values[fieldId];
  else values[fieldId] = value;
  return { ...task, values };
}

/** The `TaskFilter` sent to `board_list_tasks` / `board_list_all_tasks` (only the parts that are set). */
export function toTaskFilter(f: BoardFilter): TaskFilter {
  const out: TaskFilter = {};
  if (f.text.trim()) out.text = f.text.trim();
  if (f.taskType) out.taskType = f.taskType;
  if (f.assignee) out.assignee = f.assignee;
  if (f.project) out.projects = [f.project];
  return out;
}

export const hasFilter = (f: BoardFilter) => !!(f.text.trim() || f.taskType || f.assignee || f.project);

/** Names compare like the core's references: trimmed, spaces collapsed, case-insensitive. */
const nameKey = (s: string) => s.normalize('NFC').trim().replace(/\s+/g, ' ').toLocaleLowerCase();

/**
 * Where a project's task shows on My Board: the column with its own column's name; else, when its own column is a done
 * one, My Board's first done column; else the first column.
 */
export function displayColumnId(task: Pick<Task, 'columnId' | 'columnName'>, columns: Column[], own: Column[] | undefined): string {
  const k = nameKey(task.columnName);
  const same = columns.find((c) => nameKey(c.name) === k);
  if (same) return same.id;
  if (own?.find((c) => c.id === task.columnId)?.done) {
    const done = columns.find((c) => c.done);
    if (done) return done.id;
  }
  return columns[0]?.id ?? task.columnId;
}

/** The board a command about `task` must name: its own on My Board, when it is not the board shown; else none. */
export const scopeOf = (s: Pick<BoardState, 'allBoards' | 'boardId'>, task: Pick<Task, 'projectId'>): string | undefined =>
  s.allBoards && task.projectId !== s.boardId ? task.projectId : undefined;

/** The board argument of a command: only when there is one, so a call on the board shown keeps its usual form. */
const on = (scope: string | undefined): [] | [string] => (scope ? [scope] : []);

/** A task's own board's metadata on My Board (stable references, for selectors); else the board shown's. */
const metaOf = (s: BoardState, projectId: string | undefined): BoardMeta | null =>
  projectId && s.allBoards && projectId !== s.boardId ? (s.others[projectId] ?? null) : null;
export const columnsOf = (s: BoardState, projectId?: string) => metaOf(s, projectId)?.columns ?? s.columns;
export const typesOf = (s: BoardState, projectId?: string) => metaOf(s, projectId)?.types ?? s.types;
export const peopleOf = (s: BoardState, projectId?: string) => metaOf(s, projectId)?.people ?? s.people;
export const fieldsOf = (s: BoardState, projectId?: string) => metaOf(s, projectId)?.fields ?? s.fields;
export const sourcesOf = (s: BoardState, projectId?: string) => metaOf(s, projectId)?.sources ?? s.sources;

/** The column a task really is in (on My Board, a project's task's own column). */
export const homeColumnId = (s: Pick<BoardState, 'homes'>, task: Task) => s.homes[task.id]?.columnId ?? task.columnId;

/** Which board the board shows, and whether it is My Board (the personal board, with other boards to show too). */
function boardMode(ps: { projects: Project[] } = useProjects.getState()) {
  const current = currentProject(ps);
  const allBoards = !!current?.personal && ps.projects.length > 1;
  const otherIds = allBoards ? ps.projects.filter((p) => !p.personal).map((p) => p.id) : [];
  return { boardId: current?.id ?? null, allBoards, otherIds, coverage: [current?.id ?? '', ...otherIds].join(' ') };
}

/** The boards the board covers with these projects (`BoardState.coverage`). */
const coverage = (ps: { projects: Project[] }) => boardMode(ps).coverage;

/**
 * Resolves once the projects are known (loading them when nobody has), so the board knows whether it is My Board
 * before it loads. It first lets the code that started it run on: after a profile switch the projects are reset right
 * after the board, and must not be read before that.
 */
async function projectsKnown(): Promise<void> {
  await Promise.resolve();
  const settled = (status: string) => status === 'ready' || status === 'error';
  if (settled(useProjects.getState().status)) return;
  await new Promise<void>((resolve) => {
    const unsubscribe = useProjects.subscribe((ps) => {
      if (!settled(ps.status)) return;
      unsubscribe();
      resolve();
    });
    if (useProjects.getState().status === 'idle') void useProjects.getState().load();
    else if (settled(useProjects.getState().status)) {
      unsubscribe();
      resolve();
    }
  });
}

/** The other boards' metadata (My Board); a board that can't be read is left out (its tasks show all the same). */
async function fetchOthers(ids: string[]): Promise<Record<string, BoardMeta>> {
  const read = async (id: string): Promise<[string, BoardMeta]> => {
    const [columns, types, people, fields, sources] = await Promise.all([
      api.boardListColumns(id),
      api.boardListTypes(id),
      api.boardListPeople(id),
      api.boardListFields(false, id),
      api.boardListSources(id),
    ]);
    return [id, { columns, types, people, fields, sources }];
  };
  const settled = await Promise.allSettled(ids.map(read));
  return Object.fromEntries(settled.flatMap((r) => (r.status === 'fulfilled' ? [r.value] : [])));
}

/**
 * Tasks as the board shows them: on My Board, a project's task goes under My Board's column (`displayColumnId`) and
 * `homes` keeps its own one.
 */
function forDisplay(
  tasks: Task[],
  s: Pick<BoardState, 'allBoards' | 'boardId' | 'columns' | 'others' | 'homes'>,
): { tasks: Task[]; homes: BoardState['homes'] } {
  if (!s.allBoards) return { tasks, homes: s.homes };
  const homes = { ...s.homes };
  const out = tasks.map((t) => {
    if (t.projectId === s.boardId) return t;
    homes[t.id] = { columnId: t.columnId, columnName: t.columnName };
    const columnId = displayColumnId(t, s.columns, s.others[t.projectId]?.columns);
    return { ...t, columnId, columnName: s.columns.find((c) => c.id === columnId)?.name ?? t.columnName };
  });
  return { tasks: out, homes };
}

let searchTimer: ReturnType<typeof setTimeout> | undefined;
let tasksRequest = 0;
/** Bumped when the active database changes: answers to requests made before are dropped. */
let epoch = 0;

/** Optimistic local placement of a moved task in the board-ordered list. */
function placeTask(tasks: Task[], moved: Task, position: Position): Task[] {
  const rest = tasks.filter((t) => t.id !== moved.id);
  if (position.kind === 'before') {
    const i = rest.findIndex((t) => t.id === position.value);
    if (i >= 0) return [...rest.slice(0, i), moved, ...rest.slice(i)];
  }
  if (position.kind === 'after') {
    const i = rest.findIndex((t) => t.id === position.value);
    if (i >= 0) return [...rest.slice(0, i + 1), moved, ...rest.slice(i + 1)];
  }
  if (position.kind === 'top') {
    const i = rest.findIndex((t) => t.columnId === moved.columnId);
    return i >= 0 ? [...rest.slice(0, i), moved, ...rest.slice(i)] : [moved, ...rest];
  }
  let last = -1;
  rest.forEach((t, i) => t.columnId === moved.columnId && (last = i));
  return last >= 0 ? [...rest.slice(0, last + 1), moved, ...rest.slice(last + 1)] : [...rest, moved];
}

/** How many of its cards a column draws now (see `shown`). */
export const shownIn = (s: Pick<BoardState, 'shown' | 'columnLimits'>, columnId: string): number =>
  s.shown[columnId] ?? limitOf(s.columnLimits, columnId);

/** Ids of a column's cards in the order it shows them (the sort applied). */
export const columnOrder = (s: Pick<BoardState, 'tasks' | 'sort' | 'fields'>, columnId: string): string[] =>
  sortTasks(s.tasks, s.sort, s.fields).flatMap((t) => (t.columnId === columnId ? [t.id] : []));

function recount(columns: Column[], fromId: string, toId: string): Column[] {
  if (fromId === toId) return columns;
  return columns.map((c) =>
    c.id === fromId ? { ...c, taskCount: Math.max(0, c.taskCount - 1) } : c.id === toId ? { ...c, taskCount: c.taskCount + 1 } : c,
  );
}

export const useBoard = create<BoardState>((set, get) => {
  /** A task as Rust returned it: on the board (under My Board's column when it is a project's), and in the panel. */
  const replaceTask = (t: Task) =>
    set((s) => {
      const view = forDisplay([t], s);
      return {
        tasks: s.tasks.map((x) => (x.id === t.id ? view.tasks[0] : x)),
        homes: view.homes,
        selected: s.selectedId === t.id ? t : s.selected,
      };
    });
  /** The task with that id: on the board, or the one open in the panel. */
  const findTask = (id: string) => {
    const s = get();
    return s.tasks.find((t) => t.id === id) ?? (s.selected?.id === id ? s.selected : null);
  };
  /** The board to name for the task with that id (see `scopeOf`). */
  const scopeFor = (id: string) => {
    const t = findTask(id);
    return t ? scopeOf(get(), t) : undefined;
  };
  /** The board of the task whose updates are shown (an update is named by its own id). */
  const updatesScope = () => {
    const taskId = get().updatesFor;
    return taskId ? scopeFor(taskId) : undefined;
  };

  /** The people and sources of the task's board changed (an assignee or source was added). */
  const refreshLists = async (project?: string) => {
    if (project) {
      const [people, sources] = await Promise.all([api.boardListPeople(project), api.boardListSources(project)]);
      set((s) => (s.others[project] ? { others: { ...s.others, [project]: { ...s.others[project], people, sources } } } : {}));
      return;
    }
    const [columns, people, sources] = await Promise.all([api.boardListColumns(), api.boardListPeople(), api.boardListSources()]);
    set({ columns, people, sources });
  };

  /** All of the board shown, in one go (the first load, and silent reloads). */
  const fetchBoard = async () => {
    await projectsKnown();
    const mode = boardMode();
    const filter = toTaskFilter(get().filter);
    const [columns, tasks, types, people, sources, fields, others] = await Promise.all([
      api.boardListColumns(),
      mode.allBoards ? api.boardListAllTasks(filter) : api.boardListTasks(filter),
      api.boardListTypes(),
      api.boardListPeople(),
      api.boardListSources(),
      fetchFields(),
      mode.allBoards ? fetchOthers(mode.otherIds) : Promise.resolve({}),
    ]);
    const view = forDisplay(tasks, { allBoards: mode.allBoards, boardId: mode.boardId, columns, others, homes: {} });
    return { boardId: mode.boardId, allBoards: mode.allBoards, coverage: mode.coverage, others, columns, types, people, sources, fields, view };
  };

  return {
    status: 'idle',
    error: null,
    boardId: null,
    allBoards: false,
    others: {},
    coverage: '',
    homes: {},
    columns: [],
    tasks: [],
    types: [],
    people: [],
    sources: [],
    filter: EMPTY_FILTER,
    sort: readSortPref(),
    columnLimits: readColumnLimits(),
    shown: {},
    fields: [],
    deletedFields: [],
    fieldsError: null,
    selectedId: null,
    selected: null,
    selectedGone: false,
    creating: null,
    updates: [],
    updatesFor: null,
    updatesStatus: 'idle',
    updatesError: null,
    menu: null,

    load: async () => {
      set({ status: 'loading', error: null });
      const req = ++tasksRequest;
      const ep = epoch;
      try {
        const { view, fields, ...rest } = await fetchBoard();
        if (ep !== epoch) return;
        set({ ...rest, ...fields, status: 'ready', ...(req === tasksRequest ? { tasks: view.tasks, homes: view.homes } : {}) });
      } catch (e) {
        if (ep === epoch) set({ status: 'error', error: errorMessage(e) });
      }
    },

    // Silent reload (data-changed from the MCP server): no loading flash; the panel keeps its focused edit.
    reload: async () => {
      if (get().status !== 'ready') return get().load();
      const req = ++tasksRequest;
      const ep = epoch;
      try {
        const { view, fields, ...rest } = await fetchBoard();
        if (ep !== epoch) return;
        set({ ...rest, ...fields, ...(req === tasksRequest ? { tasks: view.tasks, homes: view.homes } : {}) });
      } catch (e) {
        if (ep !== epoch) return;
        toastError(S.board.errorTitle, e);
      }
      const { selectedId, updatesFor } = get();
      if (selectedId && updatesFor === selectedId) void get().loadUpdates(selectedId);
      if (selectedId) {
        try {
          const t = await api.boardGetTask(selectedId, ...on(scopeFor(selectedId)));
          if (get().selectedId === t.id) set({ selected: t.deleted ? null : t, selectedGone: t.deleted });
        } catch (e) {
          if (toApiError(e).code === 'not_found' && get().selectedId === selectedId) set({ selected: null, selectedGone: true });
        }
      }
    },

    resetForProfile: async () => {
      epoch++;
      tasksRequest++;
      clearTimeout(searchTimer);
      // Back to the initial state in one step, so nothing from the previous database stays on screen. The sort and the
      // column limits are preferences of this computer: they stay.
      set({ ...useBoard.getInitialState(), sort: get().sort, columnLimits: get().columnLimits }, true);
      await get().load();
    },

    resetForProject: async () => {
      epoch++;
      tasksRequest++;
      clearTimeout(searchTimer);
      // Filters, selection and dialogs name rows of the other board. The sort and the column limits are this
      // computer's.
      const { sort, columnLimits } = get();
      set({ ...useBoard.getInitialState(), sort, columnLimits }, true);
      await get().load();
    },

    reloadTasks: async () => {
      const req = ++tasksRequest;
      try {
        const filter = toTaskFilter(get().filter);
        const tasks = await (get().allBoards ? api.boardListAllTasks(filter) : api.boardListTasks(filter));
        if (req === tasksRequest) {
          const view = forDisplay(tasks, get());
          set({ tasks: view.tasks, homes: view.homes });
        }
      } catch (e) {
        if (req === tasksRequest) toastError(S.board.errorTitle, e);
      }
    },

    // A new filter, search or sort: each column draws its first cards again.
    setSearchText: (text) => {
      set({ filter: { ...get().filter, text }, shown: {} });
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => void get().reloadTasks(), SEARCH_DEBOUNCE_MS);
    },
    setFilter: (patch) => {
      set({ filter: { ...get().filter, ...patch }, shown: {} });
      void get().reloadTasks();
    },
    clearFilters: () => {
      clearTimeout(searchTimer);
      set({ filter: EMPTY_FILTER, shown: {} });
      void get().reloadTasks();
    },
    setSort: (sort) => {
      storeSortPref(sort);
      set({ sort, shown: {} });
    },
    setColumnLimit: (columnId, limit) => {
      const columnLimits = storeColumnLimit(columnId, limit);
      const { [columnId]: _, ...shown } = get().shown;
      set({ columnLimits, shown });
    },
    showMore: (columnId) => {
      const s = get();
      set({ shown: { ...s.shown, [columnId]: shownIn(s, columnId) + limitOf(s.columnLimits, columnId) } });
    },

    select: (id) => {
      if (id === get().selectedId) return;
      const s = get();
      const task = id ? (s.tasks.find((t) => t.id === id) ?? null) : null;
      // Opened further down than its column draws (from search, a link…): the column draws down to it.
      const at = task ? columnOrder(s, task.columnId).indexOf(task.id) : -1;
      const reveal = task && at >= shownIn(s, task.columnId) ? { shown: { ...s.shown, [task.columnId]: at + 1 } } : {};
      set({ selectedId: id, selected: task, selectedGone: false, ...reveal });
      if (id && !task) {
        api.boardGetTask(id).then(
          (t) => get().selectedId === id && set({ selected: t }),
          () => get().selectedId === id && set({ selectedGone: true }),
        );
      }
    },
    openCreate: (columnId = null) => set({ creating: { columnId } }),
    closeCreate: () => set({ creating: null }),

    createTask: async (input) => {
      try {
        const task = await api.boardCreateTask({ position: { kind: 'top' }, ...input });
        set((s) => ({ columns: s.columns.map((c) => (c.id === task.columnId ? { ...c, taskCount: c.taskCount + 1 } : c)) }));
        await get().reloadTasks();
        if (input.source || input.assignees?.length) void refreshLists().catch(() => {});
        return task;
      } catch (e) {
        toastError(S.board.createFailed, e);
        return null;
      }
    },

    updateTask: async (id, patch) => {
      const scope = scopeFor(id);
      try {
        const task = await api.boardUpdateTask(id, patch, ...on(scope));
        replaceTask(task);
        if (patch.assignees || patch.source !== undefined) void refreshLists(scope).catch(() => {});
        // The filter may now hide or show it.
        if (hasFilter(get().filter)) void get().reloadTasks();
        return true;
      } catch (e) {
        toastError(S.board.saveFailed, e);
        return false;
      }
    },

    moveTask: async (taskId, columnId, orderedIds) => {
      const s = get();
      const { tasks, columns, sort, fields } = s;
      const task = tasks.find((t) => t.id === taskId);
      if (!task) return;
      const manual = effectiveSort(sort, fields) === 'manual';
      // Sorted: the card goes back to its sorted place in its own column; in another column it goes on top.
      if (!manual && task.columnId === columnId) return;
      const scope = scopeOf(s, task);
      const column = columns.find((c) => c.id === columnId);
      // On My Board a project's task goes to its own board's column of that name (or its done column, dropped in a
      // done one); its place is among the cards of its own board.
      let target = columnId;
      if (scope) {
        const own = s.others[scope]?.columns ?? [];
        const home =
          task.columnId === columnId
            ? own.find((c) => c.id === homeColumnId(s, task))
            : (own.find((c) => nameKey(c.name) === nameKey(column?.name ?? '')) ?? (column?.done ? own.find((c) => c.done) : undefined));
        if (!home) {
          const p = useProjects.getState().projects.find((x) => x.id === scope);
          toast({ title: S.board.moveFailed, description: S.board.noSuchColumn(p ? boardName(p) : '', column?.name ?? ''), variant: 'error' });
          return;
        }
        target = home.id;
      }
      const sameBoard = (id: string) => id === taskId || tasks.find((t) => t.id === id)?.projectId === task.projectId;
      const siblings = orderedIds.filter(sameBoard);
      // Cards of the column below the drawn ones (`orderedIds` has the drawn ones only).
      const here = tasks.filter((t) => t.columnId === columnId && t.id !== taskId && t.projectId === task.projectId);
      const more = here.some((t) => !orderedIds.includes(t.id));
      const position: Position = manual ? dropPosition(siblings, taskId, more) : { kind: 'top' };
      const moved = { ...task, columnId, columnName: column?.name ?? task.columnName };
      // A card dropped into a column that draws all it can: it draws one more, so the card stays in sight.
      const grow = task.columnId !== columnId && here.length >= shownIn(s, columnId);
      set({
        tasks: placeTask(tasks, moved, position),
        columns: recount(columns, task.columnId, columnId),
        ...(grow ? { shown: { ...s.shown, [columnId]: shownIn(s, columnId) + 1 } } : {}),
      });
      try {
        const result = await api.boardMoveTask(taskId, target, position, ...on(scope));
        replaceTask(result);
      } catch (e) {
        set({ tasks, columns });
        toastError(S.board.moveFailed, e);
      }
    },

    moveTaskToColumn: async (taskId, columnId) => {
      const { tasks, columns, selected } = get();
      const task = tasks.find((t) => t.id === taskId) ?? (selected?.id === taskId ? selected : null);
      if (!task) return;
      const scope = scopeOf(get(), task);
      if (scope) {
        // A project's task on My Board: to a column of its own board; it shows wherever that column's name leads.
        if (homeColumnId(get(), task) === columnId) return;
        try {
          replaceTask(await api.boardMoveTask(taskId, columnId, { kind: 'top' }, ...on(scope)));
        } catch (e) {
          toastError(S.board.moveFailed, e);
        }
        return;
      }
      if (task.columnId === columnId) return;
      const column = columns.find((c) => c.id === columnId);
      const moved = { ...task, columnId, columnName: column?.name ?? task.columnName };
      const position: Position = { kind: 'top' };
      set({
        tasks: tasks.some((t) => t.id === taskId) ? placeTask(tasks, moved, position) : tasks,
        columns: recount(columns, task.columnId, columnId),
        selected: selected?.id === taskId ? moved : selected,
      });
      try {
        replaceTask(await api.boardMoveTask(taskId, columnId, position));
      } catch (e) {
        set({ tasks, columns, selected });
        toastError(S.board.moveFailed, e);
      }
    },

    deleteTask: async (id) => {
      const scope = scopeFor(id);
      const project = scope ?? currentProject(useProjects.getState())?.id;
      try {
        const task = await api.boardDeleteTask(id, ...on(scope));
        set((s) => ({
          tasks: s.tasks.filter((t) => t.id !== id),
          // A project's task (My Board) is not counted in My Board's columns.
          columns: scope ? s.columns : s.columns.map((c) => (c.id === task.columnId ? { ...c, taskCount: Math.max(0, c.taskCount - 1) } : c)),
          selectedId: s.selectedId === id ? null : s.selectedId,
          selected: s.selectedId === id ? null : s.selected,
        }));
        toast({
          title: S.board.movedToTrash(task.title),
          action: { label: S.board.undo, onClick: () => void get().restoreTask(id, project) },
        });
      } catch (e) {
        toastError(S.board.deleteFailed, e);
      }
    },

    dropTask: (task) =>
      set((s) => ({
        tasks: s.tasks.filter((t) => t.id !== task.id),
        columns: scopeOf(s, task) ? s.columns : s.columns.map((c) => (c.id === task.columnId ? { ...c, taskCount: Math.max(0, c.taskCount - 1) } : c)),
        selectedId: s.selectedId === task.id ? null : s.selectedId,
        selected: s.selectedId === task.id ? null : s.selected,
      })),

    moveTaskToProject: async (task, projectId) => {
      const target = useProjects.getState().projects.find((p) => p.id === projectId);
      const from = scopeOf(get(), task);
      try {
        await api.boardMoveTaskToProject(task.id, projectId, ...on(from));
      } catch (e) {
        return projectErrorMessage(e);
      }
      get().dropTask(task);
      // My Board shows the board it went to as well: the copy appears there.
      if (get().allBoards) void Promise.all([get().reloadTasks(), api.boardListColumns().then((columns) => set({ columns }))]);
      toast({
        title: S.projects.moved(task.title, target ? boardName(target) : ''),
        description: S.projects.movedDetail,
        action: { label: S.projects.open, onClick: () => void useProjects.getState().switchTo(projectId) },
      });
      return null;
    },
    openMenu: (menu) => set({ menu }),
    closeMenu: () => set({ menu: null }),

    createColumn: async (name, color = 'pencil') => {
      try {
        const column = await api.boardCreateColumn(name, color);
        set((s) => ({ columns: [...s.columns, column] }));
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },
    renameColumn: async (id, name) => {
      try {
        const column = await api.boardRenameColumn(id, name);
        set((s) => ({
          columns: s.columns.map((c) => (c.id === id ? column : c)),
          tasks: s.tasks.map((t) => (t.columnId === id ? { ...t, columnName: column.name } : t)),
        }));
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },
    setColumnColor: async (id, color) => {
      const before = get().columns;
      set({ columns: before.map((c) => (c.id === id ? { ...c, color } : c)) });
      try {
        const column = await api.boardSetColumnColor(id, color);
        set((s) => ({ columns: s.columns.map((c) => (c.id === id ? column : c)) }));
      } catch (e) {
        set({ columns: before });
        toastError(S.board.saveFailed, e);
      }
    },
    setColumnDone: async (id, done) => {
      const before = get().columns;
      set({ columns: before.map((c) => (c.id === id ? { ...c, done } : c)) });
      try {
        const column = await api.boardSetColumnDone(id, done);
        set((s) => ({ columns: s.columns.map((c) => (c.id === id ? column : c)) }));
      } catch (e) {
        set({ columns: before });
        toastError(S.board.saveFailed, e);
      }
    },
    moveColumn: async (id, orderedIds) => {
      const before = get().columns;
      const byId = new Map(before.map((c) => [c.id, c]));
      set({ columns: orderedIds.map((cid) => byId.get(cid)).filter((c): c is Column => !!c) });
      try {
        const column = await api.boardMoveColumn(id, columnDropPosition(orderedIds, id));
        set((s) => ({ columns: s.columns.map((c) => (c.id === id ? column : c)) }));
      } catch (e) {
        set({ columns: before });
        toastError(S.board.moveColumnFailed, e);
      }
    },
    deleteColumn: async (id, moveTasksTo) => {
      try {
        await api.boardDeleteColumn(id, moveTasksTo);
        set((s) => ({ columns: s.columns.filter((c) => c.id !== id) }));
        if (id in get().columnLimits) set({ columnLimits: storeColumnLimit(id, DEFAULT_COLUMN_LIMIT) });
        await Promise.all([get().reloadTasks(), api.boardListColumns().then((columns) => set({ columns }))]);
        return true;
      } catch (e) {
        if (toApiError(e).code === 'column_not_empty') return false;
        toastError(S.board.deleteFailed, e);
        return true;
      }
    },

    restoreTask: async (id, project) => {
      try {
        await api.boardRestoreTask(id, project);
        // Switched boards since: the task went back to its own board, not this one (My Board shows them all).
        if (project && currentProject(useProjects.getState())?.id !== project && !get().allBoards) return;
        await Promise.all([get().reloadTasks(), api.boardListColumns().then((columns) => set({ columns }))]);
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },

    createType: async (name, color = 'yellow') => {
      try {
        const type = await api.boardCreateType(name, color);
        set((s) => ({ types: [...s.types, type] }));
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },
    updateType: async (id, changes) => {
      const before = get().types;
      set({ types: before.map((t) => (t.id === id ? { ...t, ...changes } : t)) });
      try {
        const type = await api.boardUpdateType(id, changes);
        set((s) => ({
          types: s.types.map((t) => (t.id === id ? type : t)),
          tasks: s.tasks.map((t) => (t.typeId === id ? { ...t, typeName: type.name, typeColor: type.color } : t)),
        }));
      } catch (e) {
        set({ types: before });
        toastError(S.board.saveFailed, e);
      }
    },
    deleteType: async (id) => {
      try {
        await api.boardDeleteType(id);
        set((s) => ({
          types: s.types.filter((t) => t.id !== id),
          tasks: s.tasks.map((t) => (t.typeId === id ? { ...t, typeId: null, typeName: null, typeColor: null } : t)),
          filter: s.filter.taskType === id ? { ...s.filter, taskType: '' } : s.filter,
        }));
      } catch (e) {
        toastError(S.board.deleteFailed, e);
      }
    },
    countTasksWithType: async (id) => (await api.boardListTasks({ taskType: id })).length,

    loadFields: async () => {
      const ep = epoch;
      const result = await fetchFields();
      if (ep === epoch) set(result);
    },
    createField: async (input) => {
      try {
        const field = await api.boardCreateField(input);
        set((s) => ({ fields: [...s.fields.filter((f) => f.id !== field.id), field] }));
        return null;
      } catch (e) {
        return errorMessage(e);
      }
    },
    updateField: async (id, changes) => {
      try {
        const field = await api.boardUpdateField(id, changes);
        set((s) => ({ fields: s.fields.map((f) => (f.id === id ? field : f)) }));
        return true;
      } catch (e) {
        toastError(S.fields.saveFailed, e);
        return false;
      }
    },
    moveField: async (id, orderedIds) => {
      const before = get().fields;
      const byId = new Map(before.map((f) => [f.id, f]));
      set({ fields: orderedIds.map((fid) => byId.get(fid)).filter((f): f is Field => !!f) });
      try {
        const field = await api.boardMoveField(id, columnDropPosition(orderedIds, id));
        set((s) => ({ fields: s.fields.map((f) => (f.id === id ? field : f)) }));
      } catch (e) {
        set({ fields: before });
        toastError(S.fields.moveFailed, e);
      }
    },
    deleteField: async (id) => {
      try {
        await api.boardDeleteField(id);
        set((s) => {
          const gone = s.fields.find((f) => f.id === id);
          return {
            fields: s.fields.filter((f) => f.id !== id),
            deletedFields: gone ? [...s.deletedFields, { ...gone, deleted: true }] : s.deletedFields,
          };
        });
      } catch (e) {
        toastError(S.fields.deleteFailed, e);
      }
    },
    restoreField: async (id) => {
      try {
        await api.boardRestoreField(id);
        // Back in its place, with its values on the tasks.
        await Promise.all([get().loadFields(), get().reloadTasks()]);
      } catch (e) {
        toastError(S.fields.restoreFailed, e);
      }
    },
    setFieldValue: async (taskId, fieldId, value) => {
      const scope = scopeFor(taskId);
      const { tasks, selected } = get();
      const previous = (tasks.find((t) => t.id === taskId) ?? (selected?.id === taskId ? selected : null))?.values?.[fieldId];
      const apply = (v: FieldValue | undefined) =>
        set((s) => ({
          tasks: s.tasks.map((t) => (t.id === taskId ? withValue(t, fieldId, v) : t)),
          selected: s.selected?.id === taskId ? withValue(s.selected, fieldId, v) : s.selected,
        }));
      apply(value);
      try {
        apply(await api.boardSetFieldValue(taskId, fieldId, isEmptyValue(value) ? null : value, ...on(scope)));
        return true;
      } catch (e) {
        apply(previous);
        toastError(S.fields.valueFailed, e);
        return false;
      }
    },

    loadUpdates: async (taskId) => {
      const ep = epoch;
      const shown = get().updatesFor === taskId && get().updatesStatus === 'ready';
      if (!shown) set({ updatesFor: taskId, updates: [], updatesStatus: 'loading', updatesError: null });
      const current = () => ep === epoch && get().updatesFor === taskId;
      try {
        const list = await api.boardListTaskUpdates(taskId, ...on(scopeFor(taskId)));
        if (current()) set({ updates: sortUpdates(list), updatesStatus: 'ready', updatesError: null });
      } catch (e) {
        // A silent reload that fails keeps what is shown.
        if (current() && !shown) set({ updatesStatus: 'error', updatesError: errorMessage(e) });
      }
    },
    addUpdate: async (taskId, text, at) => {
      try {
        const update = await api.boardAddTaskUpdate(taskId, text, at, ...on(scopeFor(taskId)));
        if (get().updatesFor === update.taskId) set((s) => ({ updates: sortUpdates([update, ...s.updates.filter((u) => u.id !== update.id)]) }));
        return true;
      } catch (e) {
        toastError(S.updates.addFailed, e);
        return false;
      }
    },
    editUpdate: async (id, changes) => {
      try {
        const update = await api.boardUpdateTaskUpdate(id, changes, ...on(updatesScope()));
        set((s) => ({ updates: sortUpdates(s.updates.map((u) => (u.id === id ? update : u))) }));
        return true;
      } catch (e) {
        toastError(S.updates.saveFailed, e);
        return false;
      }
    },
    deleteUpdate: async (id) => {
      const before = get().updates;
      const gone = before.find((u) => u.id === id);
      set({ updates: before.filter((u) => u.id !== id) });
      try {
        await api.boardDeleteTaskUpdate(id, ...on(updatesScope()));
        toast({ title: S.updates.deleted, action: { label: S.updates.undo, onClick: () => void get().restoreUpdate(id) } });
      } catch (e) {
        if (gone && get().updatesFor === gone.taskId) set((s) => ({ updates: sortUpdates([gone, ...s.updates.filter((u) => u.id !== id)]) }));
        toastError(S.updates.deleteFailed, e);
      }
    },
    restoreUpdate: async (id) => {
      try {
        const update = await api.boardRestoreTaskUpdate(id, ...on(updatesScope()));
        if (get().updatesFor === update.taskId) set((s) => ({ updates: sortUpdates([update, ...s.updates.filter((u) => u.id !== id)]) }));
      } catch (e) {
        toastError(S.updates.restoreFailed, e);
      }
    },
  };
});

// The board shows the current project. When another one becomes current (switched here, or the current one is gone),
// forget this board and load that one. Not on the first load of the projects, nor across a profile switch (where
// `resetForProfile` reloads), nor before the board was ever opened (it loads the current one then).
// My Board shows every board: when the boards it covers change (a project is created, joined, left or deleted), it
// reloads quietly.
useProjects.subscribe((s, prev) => {
  const now = currentProject(s)?.id;
  const before = currentProject(prev)?.id;
  const board = useBoard.getState();
  if (board.status === 'idle') return;
  if (now && before && now !== before) {
    void board.resetForProject();
    return;
  }
  if (board.status === 'ready' && s.status === 'ready' && coverage(s) !== board.coverage) void board.reload();
});

/** Default column for new tasks: "Pending" (case-insensitive), else the first column. */
export function defaultColumnId(columns: Column[]): string | null {
  return (columns.find((c) => c.name.trim().toLowerCase() === 'pending') ?? columns[0])?.id ?? null;
}
