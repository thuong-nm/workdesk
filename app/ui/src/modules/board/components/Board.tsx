import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  closestCenter,
  closestCorners,
  DndContext,
  DragOverlay,
  KeyboardSensor,
  PointerSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
} from '@dnd-kit/core';
import { horizontalListSortingStrategy, SortableContext, sortableKeyboardCoordinates } from '@dnd-kit/sortable';
import type { Column, Task } from '@/lib/api';
import { S } from '@/lib/strings';
import {
  arrayMove,
  columnDragId,
  columnIdOf,
  isColumnDragId,
  moveAcross,
  moveWithin,
  resolveTaskDrop,
  withNewCards,
  type ColumnItems,
} from '../dnd';
import { shownIn, useBoard } from '../store';
import { effectiveSort, sortTasks } from '../sort';
import { AddColumn } from './AddColumn';
import { BoardColumn } from './BoardColumn';
import { DeleteColumnDialog } from './DeleteColumnDialog';
import { TaskCard } from './TaskCard';
import { StatusDot } from '@/components/ui/Marks';

/** Tasks grouped by column, keeping the order of `tasks`. */
export function groupTasks(columns: Column[], tasks: Task[]): ColumnItems {
  const items: ColumnItems = Object.fromEntries(columns.map((c) => [c.id, [] as string[]]));
  for (const t of tasks) items[t.columnId]?.push(t.id);
  return items;
}

// Columns only collide with columns; cards prefer the card under the pointer, then the column under it.
const collision: CollisionDetection = (args) => {
  if (args.active.data.current?.type === 'column') {
    return closestCenter({ ...args, droppableContainers: args.droppableContainers.filter((c) => c.data.current?.type === 'column') });
  }
  const hits = pointerWithin(args);
  if (hits.length) {
    const card = hits.find((h) => !isColumnDragId(String(h.id)));
    return [card ?? hits[0]];
  }
  return closestCorners(args);
};

export function Board({ filtered }: { filtered: boolean }) {
  const columns = useBoard((s) => s.columns);
  const tasks = useBoard((s) => s.tasks);
  const selectedId = useBoard((s) => s.selectedId);
  const fields = useBoard((s) => s.fields);
  const sort = useBoard((s) => effectiveSort(s.sort, s.fields));
  const moveTask = useBoard((s) => s.moveTask);
  const moveColumn = useBoard((s) => s.moveColumn);
  const shown = useBoard((s) => s.shown);
  const columnLimits = useBoard((s) => s.columnLimits);
  // A new filter, search or sort takes each column back to its top.
  const resetKey = useBoard((s) => JSON.stringify([s.filter, s.sort]));

  const taskById = useMemo(() => new Map(tasks.map((t) => [t.id, t])), [tasks]);
  // Each column shows its cards in the chosen sort (Manual = the drag order the board comes in).
  const grouped = useMemo(() => groupTasks(columns, sortTasks(tasks, sort, fields)), [columns, tasks, sort, fields]);
  // A long column draws its first cards; scrolling near its bottom draws more (`showMore`). Only drawn cards take part
  // in a drag.
  const drawn = useMemo(() => {
    const out: ColumnItems = {};
    for (const [col, ids] of Object.entries(grouped)) {
      const n = shownIn({ shown, columnLimits }, col);
      out[col] = ids.length <= n ? ids : ids.slice(0, n);
    }
    return out;
  }, [grouped, shown, columnLimits]);
  const [dragItems, setDragItems] = useState<ColumnItems | null>(null);
  const [active, setActive] = useState<{ type: 'task' | 'column'; id: string } | null>(null);
  const startItems = useRef<ColumnItems | null>(null);
  const [deleting, setDeleting] = useState<Column | null>(null);
  const items = useMemo(() => (dragItems ? withNewCards(dragItems, drawn) : drawn), [dragItems, drawn]);
  const boardRef = useRef<HTMLDivElement>(null);

  // The task opened in the panel comes into sight (its column already draws down to it, see `select`).
  useEffect(() => {
    if (!selectedId) return;
    const cards = boardRef.current?.querySelectorAll<HTMLElement>('[data-task-id]') ?? [];
    const card = Array.from(cards).find((el) => el.dataset.taskId === selectedId);
    card?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [selectedId]);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
      keyboardCodes: { start: ['Space'], cancel: ['Escape'], end: ['Space', 'Enter'] },
    }),
  );

  const onDragStart = ({ active: a }: DragStartEvent) => {
    const id = String(a.id);
    if (isColumnDragId(id)) {
      setActive({ type: 'column', id: columnIdOf(id) });
      return;
    }
    startItems.current = drawn;
    setDragItems(drawn);
    setActive({ type: 'task', id });
  };

  const onDragOver = ({ active: a, over }: DragOverEvent) => {
    if (!over || isColumnDragId(String(a.id))) return;
    const overRect = over.rect;
    const activeRect = a.rect.current.translated;
    const below = !!activeRect && activeRect.top > overRect.top + overRect.height / 2;
    setDragItems((cur) => (cur ? moveAcross(withNewCards(cur, drawn), String(a.id), String(over.id), below) : cur));
  };

  const reset = useCallback(() => {
    setDragItems(null);
    setActive(null);
    startItems.current = null;
  }, []);

  const onDragEnd = ({ active: a, over }: DragEndEvent) => {
    const id = String(a.id);
    if (isColumnDragId(id)) {
      reset();
      if (!over || over.id === a.id || !isColumnDragId(String(over.id))) return;
      const ids = columns.map((c) => c.id);
      const from = ids.indexOf(columnIdOf(id));
      const to = ids.indexOf(columnIdOf(String(over.id)));
      if (from < 0 || to < 0) return;
      void moveColumn(columnIdOf(id), arrayMove(ids, from, to));
      return;
    }
    const before = startItems.current;
    let after: ColumnItems | null = dragItems ? items : null;
    if (after && over) after = moveWithin(after, id, String(over.id));
    reset();
    if (!before || !after || !over) return;
    const drop = resolveTaskDrop(before, after, id);
    if (drop) void moveTask(drop.taskId, drop.columnId, drop.orderedIds);
  };

  const activeTask = active?.type === 'task' ? taskById.get(active.id) : undefined;
  // While dragged, the card takes the wash of the column it is over (where it would land).
  const activeTaskColor = activeTask ? columns.find((c) => items[c.id]?.includes(activeTask.id))?.color : undefined;
  const activeColumn = active?.type === 'column' ? columns.find((c) => c.id === active.id) : undefined;

  return (
    <>
      <DndContext
        sensors={sensors}
        collisionDetection={collision}
        onDragStart={onDragStart}
        onDragOver={onDragOver}
        onDragEnd={onDragEnd}
        onDragCancel={reset}
        accessibility={{ screenReaderInstructions: { draggable: S.board.dragHelp } }}
      >
        <div ref={boardRef} className="flex h-full items-start gap-4 overflow-x-auto overflow-y-hidden px-4 pb-4 pt-2">
          <SortableContext items={columns.map((c) => columnDragId(c.id))} strategy={horizontalListSortingStrategy}>
            {columns.map((c) => (
              <BoardColumn
                key={c.id}
                column={c}
                taskIds={items[c.id] ?? []}
                // All its cards (after filters), counting the one dragged in or out right now.
                count={(grouped[c.id]?.length ?? 0) + (items[c.id]?.length ?? 0) - (drawn[c.id]?.length ?? 0)}
                more={(grouped[c.id]?.length ?? 0) > (drawn[c.id]?.length ?? 0)}
                resetKey={resetKey}
                taskById={taskById}
                filtered={filtered}
                selectedId={selectedId}
                manual={sort === 'manual'}
                onDelete={setDeleting}
              />
            ))}
          </SortableContext>
          <AddColumn />
        </div>
        <DragOverlay dropAnimation={null}>
          {activeTask ? (
            <TaskCard task={activeTask} color={activeTaskColor} overlay />
          ) : activeColumn ? (
            <div className="sketchy flex w-column items-center gap-2 rounded-sketch-2 bg-surface-sunken p-3">
              <StatusDot color={activeColumn.color} />
              <span className="wd-text-column-title text-ink">{activeColumn.name}</span>
            </div>
          ) : null}
        </DragOverlay>
      </DndContext>
      {deleting && <DeleteColumnDialog column={deleting} onClose={() => setDeleting(null)} />}
    </>
  );
}
