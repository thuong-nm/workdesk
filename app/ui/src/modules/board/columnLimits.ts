// How many cards a column draws at first (its menu → "Tasks shown"); scrolling down draws that many more. A choice of
// this computer, per column id, kept in localStorage like the sort (one JSON map). Pure and unit-tested.

export const COLUMN_LIMITS_KEY = 'workdesk.board.columnLimits';
export const DEFAULT_COLUMN_LIMIT = 20;
export const MIN_COLUMN_LIMIT = 1;
export const MAX_COLUMN_LIMIT = 500;

/** Column id → cards drawn at first. A column that is not in it draws the default. */
export type ColumnLimits = Record<string, number>;

export const isColumnLimit = (v: unknown): v is number =>
  typeof v === 'number' && Number.isInteger(v) && v >= MIN_COLUMN_LIMIT && v <= MAX_COLUMN_LIMIT;

/** The cards a column draws at first: its own limit, or the default when it has none (or a broken one). */
export function limitOf(limits: ColumnLimits, columnId: string): number {
  const v = limits[columnId];
  return isColumnLimit(v) ? v : DEFAULT_COLUMN_LIMIT;
}

/** What was typed in "Tasks shown": a whole number from 1 to 500, else null. */
export function parseColumnLimit(text: string): number | null {
  const t = text.trim();
  if (!/^\d+$/.test(t)) return null;
  const n = Number(t);
  return isColumnLimit(n) ? n : null;
}

/** The saved limits, without broken entries (they mean the default). Empty when missing or unreadable. */
export function readColumnLimits(): ColumnLimits {
  try {
    const raw = window.localStorage.getItem(COLUMN_LIMITS_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : null;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    return Object.fromEntries(Object.entries(parsed).filter(([, v]) => isColumnLimit(v)));
  } catch {
    // Storage unavailable or not JSON: every column draws the default.
    return {};
  }
}

/** Saves one column's limit (the default is saved as "none") and returns all of them. */
export function storeColumnLimit(columnId: string, limit: number): ColumnLimits {
  const next = { ...readColumnLimits() };
  if (limit === DEFAULT_COLUMN_LIMIT) delete next[columnId];
  else next[columnId] = limit;
  try {
    window.localStorage.setItem(COLUMN_LIMITS_KEY, JSON.stringify(next));
  } catch {
    // Storage unavailable: the limit still holds until the app closes.
  }
  return next;
}
