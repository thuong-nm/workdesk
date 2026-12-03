// Pure drag & drop maths for the board (unit-tested). The UI keeps a `Record<columnId, taskId[]>` of what is
// VISIBLE (filters may hide cards, a long column draws its first ones); positions sent to Rust are always relative to
// visible neighbours.
import type { Position } from '@/lib/api';

export type ColumnItems = Record<string, string[]>;

export const COLUMN_PREFIX = 'column:';
export const columnDragId = (columnId: string) => `${COLUMN_PREFIX}${columnId}`;
export const isColumnDragId = (id: string) => id.startsWith(COLUMN_PREFIX);
export const columnIdOf = (dragId: string) => dragId.slice(COLUMN_PREFIX.length);

/** The "Loading more…" line under a long column's drawn cards is a drop target too: the end of what it draws. */
const END_PREFIX = 'end:';
export const columnEndId = (columnId: string) => `${END_PREFIX}${columnId}`;
export const isColumnEndId = (id: string) => id.startsWith(END_PREFIX);

/**
 * Where a dropped task lands: before the visible card that now follows it, or at the bottom when it is last.
 * `orderedIds` is the target column's visible order AFTER the drop (it contains `activeId`). `more`: the column has
 * cards below the drawn ones (not drawn yet); dropped last, it then lands right after the card above it, not under them.
 */
export function dropPosition(orderedIds: string[], activeId: string, more = false): Position {
  const i = orderedIds.indexOf(activeId);
  if (i < 0) return { kind: 'bottom' };
  const next = orderedIds[i + 1];
  if (next) return { kind: 'before', value: next };
  const prev = orderedIds[i - 1];
  return more && prev ? { kind: 'after', value: prev } : { kind: 'bottom' };
}

/** Column drop: before the column that now follows it, else after the one before it. */
export function columnDropPosition(orderedIds: string[], activeId: string): Position {
  const i = orderedIds.indexOf(activeId);
  const next = orderedIds[i + 1];
  if (i >= 0 && next) return { kind: 'before', value: next };
  const prev = orderedIds[i - 1];
  if (i > 0 && prev) return { kind: 'after', value: prev };
  return { kind: 'bottom' };
}

export function findContainer(items: ColumnItems, id: string): string | null {
  if (isColumnDragId(id) || isColumnEndId(id)) {
    const col = id.slice((isColumnDragId(id) ? COLUMN_PREFIX : END_PREFIX).length);
    return col in items ? col : null;
  }
  for (const [col, ids] of Object.entries(items)) if (ids.includes(id)) return col;
  return null;
}

function arrayMove<T>(list: T[], from: number, to: number): T[] {
  const out = list.slice();
  const [x] = out.splice(from, 1);
  out.splice(to, 0, x);
  return out;
}

/**
 * Drag-over across columns: moves `activeId` into the column under the pointer. Over a card → takes that card's
 * slot (or the slot after it when `below`); over the column itself → appended. Same column → unchanged. Over the
 * end of a column's drawn cards → last there (same column too).
 */
export function moveAcross(items: ColumnItems, activeId: string, overId: string, below = false): ColumnItems {
  if (isColumnEndId(overId)) return moveToEnd(items, activeId, overId);
  const from = findContainer(items, activeId);
  const to = findContainer(items, overId);
  if (!from || !to || from === to) return items;
  const target = items[to].slice();
  let index = isColumnDragId(overId) ? target.length : target.indexOf(overId) + (below ? 1 : 0);
  if (index < 0) index = target.length;
  target.splice(index, 0, activeId);
  return { ...items, [from]: items[from].filter((id) => id !== activeId), [to]: target };
}

/** Over the end of a column's drawn cards (its "Loading more…" line): `activeId` goes last there, from any column. */
export function moveToEnd(items: ColumnItems, activeId: string, endId: string): ColumnItems {
  const from = findContainer(items, activeId);
  const to = findContainer(items, endId);
  if (!from || !to || (from === to && items[from].at(-1) === activeId)) return items;
  const rest = { ...items, [from]: items[from].filter((id) => id !== activeId) };
  return { ...rest, [to]: [...rest[to], activeId] };
}

/** Drag-end inside one column: puts `activeId` where `overId` is. */
export function moveWithin(items: ColumnItems, activeId: string, overId: string): ColumnItems {
  if (isColumnEndId(overId)) return moveToEnd(items, activeId, overId);
  const col = findContainer(items, activeId);
  if (!col || isColumnDragId(overId) || col !== findContainer(items, overId) || activeId === overId) return items;
  const ids = items[col];
  return { ...items, [col]: arrayMove(ids, ids.indexOf(activeId), ids.indexOf(overId)) };
}

/**
 * During a drag the lists are a copy taken when it started. Cards a column draws meanwhile (the drag scrolled it down)
 * join the end of their column's list; the dragged card stays where the drag put it.
 */
export function withNewCards(items: ColumnItems, drawn: ColumnItems): ColumnItems {
  const present = new Set(Object.values(items).flat());
  let out: ColumnItems | null = null;
  for (const [col, ids] of Object.entries(drawn)) {
    const added = ids.filter((id) => !present.has(id));
    if (added.length) {
      out ??= { ...items };
      out[col] = [...(out[col] ?? []), ...added];
    }
  }
  return out ?? items;
}

export interface TaskDrop {
  taskId: string;
  columnId: string;
  /** Visible order of the target column after the drop. */
  orderedIds: string[];
  position: Position;
}

/**
 * Final result of a task drag: `before` = items when the drag started, `after` = items when it ended.
 * Returns null when nothing moved.
 */
export function resolveTaskDrop(before: ColumnItems, after: ColumnItems, taskId: string): TaskDrop | null {
  const fromCol = findContainer(before, taskId);
  const toCol = findContainer(after, taskId);
  if (!fromCol || !toCol) return null;
  const orderedIds = after[toCol];
  if (fromCol === toCol && before[fromCol].indexOf(taskId) === orderedIds.indexOf(taskId)) return null;
  return { taskId, columnId: toCol, orderedIds, position: dropPosition(orderedIds, taskId) };
}

export { arrayMove };
