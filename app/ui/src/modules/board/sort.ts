// How the cards inside each column are ordered (the sort control in the board header). Pure and unit-tested.
// The choice belongs to this computer, not to an account, so it lives in localStorage (like the theme).
import { PRIORITIES, type Field, type Task } from '@/lib/api';
import { SORTABLE_KINDS, isEmptyValue, valueOf } from './fields';

/** The built-in sorts. */
export type BoardSort = 'due' | 'title' | 'created' | 'updated' | 'priority' | 'manual';
/** Sort by a custom field (`field:<id>`). */
export type FieldSort = `field:${string}`;
export type SortChoice = BoardSort | FieldSort;
/** In the order the sort control lists them (custom fields follow). `manual` = drag order (`sortKey`). */
export const BOARD_SORTS: readonly BoardSort[] = ['due', 'title', 'created', 'updated', 'priority', 'manual'];
export const DEFAULT_SORT: BoardSort = 'due';
export const SORT_STORAGE_KEY = 'workdesk.board.sort';

export const fieldSort = (fieldId: string): FieldSort => `field:${fieldId}`;
export const isFieldSort = (v: string): v is FieldSort => v.startsWith('field:') && v.length > 'field:'.length;
const isSort = (v: unknown): v is SortChoice =>
  typeof v === 'string' && ((BOARD_SORTS as readonly string[]).includes(v) || isFieldSort(v));

/** The field a sort orders by, when it is an active field of a sortable kind. */
export function sortField(sort: SortChoice, fields: Field[]): Field | null {
  if (!isFieldSort(sort)) return null;
  const id = sort.slice('field:'.length);
  return fields.find((f) => f.id === id && !f.deleted && SORTABLE_KINDS.includes(f.kind)) ?? null;
}

/** The sort to apply: a field sort whose field is gone (deleted, unknown, not sortable) falls back to the default. */
export function effectiveSort(sort: SortChoice, fields: Field[]): SortChoice {
  return isFieldSort(sort) && !sortField(sort, fields) ? DEFAULT_SORT : sort;
}

/** The saved choice; the default (due date) when missing, invalid or when storage can't be read. */
export function readSortPref(): SortChoice {
  try {
    const value = window.localStorage.getItem(SORT_STORAGE_KEY);
    if (isSort(value)) return value;
  } catch {
    // Storage unavailable: the default.
  }
  return DEFAULT_SORT;
}

export function storeSortPref(sort: SortChoice) {
  try {
    window.localStorage.setItem(SORT_STORAGE_KEY, sort);
  } catch {
    // Not saved: the choice still applies until the app closes.
  }
}

const cmp = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
/** Vietnamese-aware, ignoring case and accents ("anh" = "Ánh"). */
const titles = new Intl.Collator('vi', { sensitivity: 'base' });

/** Tasks with a due date first, soonest first; then the others, most recently updated first. */
const byDue = (a: Task, b: Task) => {
  if (a.dueDate && b.dueDate) return cmp(a.dueDate, b.dueDate);
  if (a.dueDate || b.dueDate) return a.dueDate ? -1 : 1;
  return b.updatedAt - a.updatedAt;
};
/** Most urgent first; no priority last. */
const rank = (t: Task) => (t.priority ? PRIORITIES.indexOf(t.priority) : PRIORITIES.length);

const ORDER: Record<Exclude<BoardSort, 'manual'>, (a: Task, b: Task) => number> = {
  due: byDue,
  // Most urgent first, then as by due date.
  priority: (a, b) => rank(a) - rank(b) || byDue(a, b),
  title: (a, b) => titles.compare(a.title, b.title),
  created: (a, b) => b.createdAt - a.createdAt,
  updated: (a, b) => b.updatedAt - a.updatedAt,
};

/** A task's value for a field as something to compare; null when it has none. */
function fieldKey(field: Field, task: Task): number | string | null {
  const v = valueOf(task, field.id);
  if (isEmptyValue(v)) return null;
  switch (field.kind) {
    case 'number':
      return typeof v === 'number' && Number.isFinite(v) ? v : null;
    case 'select': {
      const i = field.options.findIndex((o) => o.id === v);
      return i >= 0 ? i : null;
    }
    case 'checkbox':
      return typeof v === 'boolean' ? (v ? 0 : 1) : null; // ticked first
    default:
      return typeof v === 'string' && v.trim() ? v : null;
  }
}

/**
 * By a field: tasks with a value first, ascending (numbers, dates, text by locale, select by option order, ticked
 * checkboxes first); tasks without one after them, most recently updated first.
 */
function byField(field: Field) {
  const text = field.kind === 'text' || field.kind === 'url';
  return (a: Task, b: Task) => {
    const ka = fieldKey(field, a);
    const kb = fieldKey(field, b);
    if (ka !== null && kb !== null) {
      if (typeof ka === 'number' && typeof kb === 'number') return ka - kb;
      return text ? titles.compare(String(ka), String(kb)) : cmp(String(ka), String(kb));
    }
    if (ka !== null || kb !== null) return ka !== null ? -1 : 1;
    return b.updatedAt - a.updatedAt;
  };
}

/**
 * Tasks in the order the columns show them. Ties fall back to the drag order (`sortKey`), then the id, so the order
 * is stable. `manual` keeps the board order as it comes from Rust (already the drag order). A field sort needs
 * `fields`; when its field is gone it sorts like the default.
 */
export function sortTasks(tasks: Task[], sort: SortChoice, fields: Field[] = []): Task[] {
  const applied = effectiveSort(sort, fields);
  if (applied === 'manual') return tasks;
  const field = sortField(applied, fields);
  const order = field ? byField(field) : ORDER[applied as Exclude<BoardSort, 'manual'>];
  return [...tasks].sort((a, b) => order(a, b) || cmp(a.sortKey, b.sortKey) || cmp(a.id, b.id));
}
