// Board module state (Zustand). All data comes from `@/lib/api`; moves are optimistic and revert on failure.
import { create } from 'zustand';
import {
  api,
  errorMessage,
  toApiError,
  type Color,
  type Column,
  type NewTask,
  type Person,
  type Position,
  type Task,
  type TaskFilter,
  type TaskPatch,
  type TaskType,
} from '@/lib/api';
import { S } from '@/lib/strings';
import { toast, toastError } from '@/stores/toasts';
import { columnDropPosition, dropPosition } from './dnd';

export const SEARCH_DEBOUNCE_MS = 200;

export interface BoardFilter {
  text: string;
  /** Type id, "" = any. */
  taskType: string;
  /** Person id, "" = anyone. */
  assignee: string;
}

type Status = 'idle' | 'loading' | 'ready' | 'error';

export interface BoardState {
  status: Status;
  error: string | null;
  columns: Column[];
  /** Live tasks matching the filter, board order. */
  tasks: Task[];
  types: TaskType[];
  people: Person[];
  sources: string[];
  filter: BoardFilter;
  view: 'board' | 'trash';
  /** Detail panel. */
  selectedId: string | null;
  /** Latest known copy of the selected task (it may be hidden by the filter); null = gone. */
  selected: Task | null;
  selectedGone: boolean;
  /** Quick-create dialog: open with this column preselected (null = default column). */
  creating: { columnId: string | null } | null;
  trash: Task[];
  trashStatus: Status;
  trashError: string | null;

  load: () => Promise<void>;
  reload: () => Promise<void>;
  /** Another database is now active: forget everything (filters, selection, trash, dialogs) and load it. */
  resetForProfile: () => Promise<void>;
  reloadTasks: () => Promise<void>;
  setSearchText: (text: string) => void;
  setFilter: (patch: Partial<Omit<BoardFilter, 'text'>>) => void;
  clearFilters: () => void;
  setView: (view: 'board' | 'trash') => void;

  select: (id: string | null) => void;
  openCreate: (columnId?: string | null) => void;
  closeCreate: () => void;
  createTask: (input: NewTask) => Promise<Task | null>;
  updateTask: (id: string, patch: TaskPatch) => Promise<void>;
  moveTask: (taskId: string, columnId: string, orderedIds: string[]) => Promise<void>;
  moveTaskToColumn: (taskId: string, columnId: string) => Promise<void>;
  deleteTask: (id: string) => Promise<void>;

  createColumn: (name: string, color?: Color) => Promise<void>;
  renameColumn: (id: string, name: string) => Promise<void>;
  setColumnColor: (id: string, color: Color) => Promise<void>;
  moveColumn: (id: string, orderedIds: string[]) => Promise<void>;
  /** Resolves false when the column still has tasks and no target was given. */
  deleteColumn: (id: string, moveTasksTo?: string) => Promise<boolean>;

  loadTrash: () => Promise<void>;
  restoreTask: (id: string) => Promise<void>;
  purgeTask: (id: string) => Promise<void>;
  emptyTrash: () => Promise<void>;

  createType: (name: string, color?: Color) => Promise<void>;
  updateType: (id: string, changes: { name?: string; color?: Color }) => Promise<void>;
  deleteType: (id: string) => Promise<void>;
  /** How many live tasks use a type (Settings warns before deleting it). */
  countTasksWithType: (id: string) => Promise<number>;
}

const EMPTY_FILTER: BoardFilter = { text: '', taskType: '', assignee: '' };

/** The `TaskFilter` sent to `board_list_tasks` (only the parts that are set). */
export function toTaskFilter(f: BoardFilter): TaskFilter {
  const out: TaskFilter = {};
  if (f.text.trim()) out.text = f.text.trim();
  if (f.taskType) out.taskType = f.taskType;
  if (f.assignee) out.assignee = f.assignee;
  return out;
}

export const hasFilter = (f: BoardFilter) => !!(f.text.trim() || f.taskType || f.assignee);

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
  if (position.kind === 'top') {
    const i = rest.findIndex((t) => t.columnId === moved.columnId);
    return i >= 0 ? [...rest.slice(0, i), moved, ...rest.slice(i)] : [moved, ...rest];
  }
  let last = -1;
  rest.forEach((t, i) => t.columnId === moved.columnId && (last = i));
  return last >= 0 ? [...rest.slice(0, last + 1), moved, ...rest.slice(last + 1)] : [...rest, moved];
}

function recount(columns: Column[], fromId: string, toId: string): Column[] {
  if (fromId === toId) return columns;
  return columns.map((c) =>
    c.id === fromId ? { ...c, taskCount: Math.max(0, c.taskCount - 1) } : c.id === toId ? { ...c, taskCount: c.taskCount + 1 } : c,
  );
}

export const useBoard = create<BoardState>((set, get) => {
  const replaceTask = (t: Task) =>
    set((s) => ({
      tasks: s.tasks.map((x) => (x.id === t.id ? t : x)),
      selected: s.selectedId === t.id ? t : s.selected,
    }));

  const refreshLists = async () => {
    const [columns, people, sources] = await Promise.all([api.boardListColumns(), api.boardListPeople(), api.boardListSources()]);
    set({ columns, people, sources });
  };

  return {
    status: 'idle',
    error: null,
    columns: [],
    tasks: [],
    types: [],
    people: [],
    sources: [],
    filter: EMPTY_FILTER,
    view: 'board',
    selectedId: null,
    selected: null,
    selectedGone: false,
    creating: null,
    trash: [],
    trashStatus: 'idle',
    trashError: null,

    load: async () => {
      set({ status: 'loading', error: null });
      const req = ++tasksRequest;
      const ep = epoch;
      try {
        const [columns, tasks, types, people, sources] = await Promise.all([
          api.boardListColumns(),
          api.boardListTasks(toTaskFilter(get().filter)),
          api.boardListTypes(),
          api.boardListPeople(),
          api.boardListSources(),
        ]);
        if (ep !== epoch) return;
        set({ columns, types, people, sources, status: 'ready', ...(req === tasksRequest ? { tasks } : {}) });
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
        const [columns, tasks, types, people, sources] = await Promise.all([
          api.boardListColumns(),
          api.boardListTasks(toTaskFilter(get().filter)),
          api.boardListTypes(),
          api.boardListPeople(),
          api.boardListSources(),
        ]);
        if (ep !== epoch) return;
        set({ columns, types, people, sources, ...(req === tasksRequest ? { tasks } : {}) });
      } catch (e) {
        if (ep !== epoch) return;
        toastError(S.board.errorTitle, e);
      }
      const { selectedId, view } = get();
      if (selectedId) {
        try {
          const t = await api.boardGetTask(selectedId);
          if (get().selectedId === t.id) set({ selected: t.deleted ? null : t, selectedGone: t.deleted });
        } catch (e) {
          if (toApiError(e).code === 'not_found' && get().selectedId === selectedId) set({ selected: null, selectedGone: true });
        }
      }
      if (view === 'trash') void get().loadTrash();
    },

    resetForProfile: async () => {
      epoch++;
      tasksRequest++;
      clearTimeout(searchTimer);
      // Back to the initial state in one step, so nothing from the previous database stays on screen.
      set(useBoard.getInitialState(), true);
      await get().load();
    },

    reloadTasks: async () => {
      const req = ++tasksRequest;
      try {
        const tasks = await api.boardListTasks(toTaskFilter(get().filter));
        if (req === tasksRequest) set({ tasks });
      } catch (e) {
        if (req === tasksRequest) toastError(S.board.errorTitle, e);
      }
    },

    setSearchText: (text) => {
      set({ filter: { ...get().filter, text } });
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => void get().reloadTasks(), SEARCH_DEBOUNCE_MS);
    },
    setFilter: (patch) => {
      set({ filter: { ...get().filter, ...patch } });
      void get().reloadTasks();
    },
    clearFilters: () => {
      clearTimeout(searchTimer);
      set({ filter: EMPTY_FILTER });
      void get().reloadTasks();
    },
    setView: (view) => {
      set({ view, selectedId: null, selected: null });
      if (view === 'trash') void get().loadTrash();
    },

    select: (id) => {
      const task = id ? (get().tasks.find((t) => t.id === id) ?? null) : null;
      set({ selectedId: id, selected: task, selectedGone: false });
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
      try {
        const task = await api.boardUpdateTask(id, patch);
        replaceTask(task);
        if (patch.assignees || patch.source !== undefined) void refreshLists().catch(() => {});
        // The filter may now hide or show it.
        if (hasFilter(get().filter)) void get().reloadTasks();
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },

    moveTask: async (taskId, columnId, orderedIds) => {
      const { tasks, columns } = get();
      const task = tasks.find((t) => t.id === taskId);
      if (!task) return;
      const position = dropPosition(orderedIds, taskId);
      const column = columns.find((c) => c.id === columnId);
      const moved = { ...task, columnId, columnName: column?.name ?? task.columnName };
      set({ tasks: placeTask(tasks, moved, position), columns: recount(columns, task.columnId, columnId) });
      try {
        const result = await api.boardMoveTask(taskId, columnId, position);
        replaceTask(result);
      } catch (e) {
        set({ tasks, columns });
        toastError(S.board.moveFailed, e);
      }
    },

    moveTaskToColumn: async (taskId, columnId) => {
      const { tasks, columns, selected } = get();
      const task = tasks.find((t) => t.id === taskId) ?? (selected?.id === taskId ? selected : null);
      if (!task || task.columnId === columnId) return;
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
      try {
        const task = await api.boardDeleteTask(id);
        set((s) => ({
          tasks: s.tasks.filter((t) => t.id !== id),
          columns: s.columns.map((c) => (c.id === task.columnId ? { ...c, taskCount: Math.max(0, c.taskCount - 1) } : c)),
          selectedId: s.selectedId === id ? null : s.selectedId,
          selected: s.selectedId === id ? null : s.selected,
        }));
        toast({
          title: S.board.movedToTrash(task.title),
          action: { label: S.board.undo, onClick: () => void get().restoreTask(id) },
        });
      } catch (e) {
        toastError(S.board.deleteFailed, e);
      }
    },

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
        await Promise.all([get().reloadTasks(), api.boardListColumns().then((columns) => set({ columns }))]);
        return true;
      } catch (e) {
        if (toApiError(e).code === 'column_not_empty') return false;
        toastError(S.board.deleteFailed, e);
        return true;
      }
    },

    loadTrash: async () => {
      set({ trashStatus: get().trashStatus === 'ready' ? 'ready' : 'loading', trashError: null });
      const ep = epoch;
      try {
        const trash = await api.boardListTrash();
        if (ep === epoch) set({ trash, trashStatus: 'ready' });
      } catch (e) {
        if (ep === epoch) set({ trashStatus: 'error', trashError: errorMessage(e) });
      }
    },
    restoreTask: async (id) => {
      try {
        await api.boardRestoreTask(id);
        set((s) => ({ trash: s.trash.filter((t) => t.id !== id) }));
        await Promise.all([get().reloadTasks(), api.boardListColumns().then((columns) => set({ columns }))]);
      } catch (e) {
        toastError(S.board.saveFailed, e);
      }
    },
    purgeTask: async (id) => {
      try {
        await api.boardPurgeTask(id);
        set((s) => ({ trash: s.trash.filter((t) => t.id !== id) }));
      } catch (e) {
        toastError(S.board.deleteFailed, e);
      }
    },
    emptyTrash: async () => {
      try {
        const n = await api.boardEmptyTrash();
        set({ trash: [] });
        toast({ title: S.trash.emptied(n) });
      } catch (e) {
        toastError(S.board.deleteFailed, e);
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
  };
});

/** Default column for new tasks: "Pending" (case-insensitive), else the first column. */
export function defaultColumnId(columns: Column[]): string | null {
  return (columns.find((c) => c.name.trim().toLowerCase() === 'pending') ?? columns[0])?.id ?? null;
}
