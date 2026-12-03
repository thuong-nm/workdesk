import { useCallback, useMemo, useRef, useState } from 'react';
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
import { arrayMove, columnDragId, columnIdOf, isColumnDragId, moveAcross, moveWithin, resolveTaskDrop, type ColumnItems } from '../dnd';
import { useBoard } from '../store';
import { AddColumn } from './AddColumn';
import { BoardColumn } from './BoardColumn';
import { DeleteColumnDialog } from './DeleteColumnDialog';
import { TaskCard } from './TaskCard';
import { StatusDot } from '@/components/ui/Marks';

/** Tasks grouped by column, in board order. */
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
  const moveTask = useBoard((s) => s.moveTask);
  const moveColumn = useBoard((s) => s.moveColumn);

  const taskById = useMemo(() => new Map(tasks.map((t) => [t.id, t])), [tasks]);
  const grouped = useMemo(() => groupTasks(columns, tasks), [columns, tasks]);
  const [dragItems, setDragItems] = useState<ColumnItems | null>(null);
  const [active, setActive] = useState<{ type: 'task' | 'column'; id: string } | null>(null);
  const startItems = useRef<ColumnItems | null>(null);
  const [deleting, setDeleting] = useState<Column | null>(null);
  const items = dragItems ?? grouped;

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
    startItems.current = grouped;
    setDragItems(grouped);
    setActive({ type: 'task', id });
  };

  const onDragOver = ({ active: a, over }: DragOverEvent) => {
    if (!over || isColumnDragId(String(a.id))) return;
    const overRect = over.rect;
    const activeRect = a.rect.current.translated;
    const below = !!activeRect && activeRect.top > overRect.top + overRect.height / 2;
    setDragItems((cur) => (cur ? moveAcross(cur, String(a.id), String(over.id), below) : cur));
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
    let after = dragItems;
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
        <div className="flex h-full items-start gap-4 overflow-x-auto overflow-y-hidden px-4 pb-4 pt-2">
          <SortableContext items={columns.map((c) => columnDragId(c.id))} strategy={horizontalListSortingStrategy}>
            {columns.map((c) => (
              <BoardColumn
                key={c.id}
                column={c}
                taskIds={items[c.id] ?? []}
                taskById={taskById}
                filtered={filtered}
                selectedId={selectedId}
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
