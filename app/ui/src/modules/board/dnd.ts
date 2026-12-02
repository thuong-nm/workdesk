// Pure drag & drop maths for the board (unit-tested). The UI keeps a `Record<columnId, taskId[]>` of what is
// VISIBLE (filters may hide cards); positions sent to Rust are always relative to visible neighbours.
import type { Position } from '@/lib/api';

export type ColumnItems = Record<string, string[]>;

export const COLUMN_PREFIX = 'column:';
export const columnDragId = (columnId: string) => `${COLUMN_PREFIX}${columnId}`;
export const isColumnDragId = (id: string) => id.startsWith(COLUMN_PREFIX);
export const columnIdOf = (dragId: string) => dragId.slice(COLUMN_PREFIX.length);

/**
 * Where a dropped task lands: before the visible card that now follows it, or at the bottom when it is last.
 * `orderedIds` is the target column's visible order AFTER the drop (it contains `activeId`).
 */
export function dropPosition(orderedIds: string[], activeId: string): Position {
  const i = orderedIds.indexOf(activeId);
  if (i < 0) return { kind: 'bottom' };
  const next = orderedIds[i + 1];
  return next ? { kind: 'before', value: next } : { kind: 'bottom' };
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
  if (isColumnDragId(id)) {
    const col = columnIdOf(id);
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
 * slot (or the slot after it when `below`); over the column itself → appended. Same column → unchanged.
 */
export function moveAcross(items: ColumnItems, activeId: string, overId: string, below = false): ColumnItems {
  const from = findContainer(items, activeId);
  const to = findContainer(items, overId);
  if (!from || !to || from === to) return items;
  const target = items[to].slice();
  let index = isColumnDragId(overId) ? target.length : target.indexOf(overId) + (below ? 1 : 0);
  if (index < 0) index = target.length;
  target.splice(index, 0, activeId);
  return { ...items, [from]: items[from].filter((id) => id !== activeId), [to]: target };
}

/** Drag-end inside one column: puts `activeId` where `overId` is. */
export function moveWithin(items: ColumnItems, activeId: string, overId: string): ColumnItems {
  const col = findContainer(items, activeId);
  if (!col || isColumnDragId(overId) || col !== findContainer(items, overId) || activeId === overId) return items;
  const ids = items[col];
  return { ...items, [col]: arrayMove(ids, ids.indexOf(activeId), ids.indexOf(overId)) };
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
