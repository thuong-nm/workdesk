import { memo, useState } from 'react';
import { SortableContext, useSortable, verticalListSortingStrategy } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { Column, Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { hashString } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { StatusDot } from '@/components/ui/Marks';
import { Icon } from '@/components/sketch/Icon';
import { RoughArrow, RoughUnderline } from '@/components/sketch/rough';
import { columnDragId } from '../dnd';
import { useBoard } from '../store';
import { ColumnMenu } from './ColumnMenu';
import { SortableTask } from './SortableTask';

interface BoardColumnProps {
  column: Column;
  taskIds: string[];
  taskById: Map<string, Task>;
  filtered: boolean;
  selectedId: string | null;
  onDelete: (column: Column) => void;
}

/** One column: handwritten header (dot, name, rough underline, pencil count, +, ⋯) and its sortable cards. */
export const BoardColumn = memo(function BoardColumn({ column, taskIds, taskById, filtered, selectedId, onDelete }: BoardColumnProps) {
  const { setNodeRef, setActivatorNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: columnDragId(column.id),
    data: { type: 'column', columnId: column.id },
  });
  const [menu, setMenu] = useState(false);
  const openCreate = useBoard((s) => s.openCreate);
  const visible = taskIds.length;
  const total = filtered ? Math.max(column.taskCount, visible) : visible;

  return (
    <section
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      aria-label={column.name}
      className={cn(
        'flex max-h-full w-column shrink-0 flex-col rounded-sketch-2 bg-surface-sunken',
        isDragging && 'border border-dashed border-ink-faint',
      )}
    >
      <header className={cn('relative px-3 pb-2 pt-3', isDragging && 'invisible')}>
        <div className="flex items-center gap-2">
          <StatusDot color={column.color} />
          <div
            ref={setActivatorNodeRef}
            {...attributes}
            {...listeners}
            aria-label={S.board.moveColumn(column.name)}
            aria-roledescription="sortable column"
            className="min-w-0 flex-1 cursor-grab"
          >
            <h2 className="wd-text-column-title truncate text-ink">{column.name}</h2>
          </div>
          <span className="wd-text-pencil-note shrink-0 text-ink-muted" aria-label={S.board.countLabel(visible, total)}>
            {S.board.count(visible, total)}
          </span>
          <button type="button" className="btn-quiet" aria-label={S.board.addTaskTo(column.name)} onClick={() => openCreate(column.id)}>
            <Icon name="plus" />
          </button>
          <div className="relative">
            <button
              type="button"
              className="btn-quiet"
              aria-label={S.board.columnActions(column.name)}
              aria-expanded={menu}
              aria-haspopup="dialog"
              onClick={() => setMenu((v) => !v)}
            >
              <Icon name="more" />
            </button>
            {menu && (
              <ColumnMenu
                column={column}
                onClose={() => setMenu(false)}
                onDelete={() => {
                  setMenu(false);
                  onDelete(column);
                }}
              />
            )}
          </div>
        </div>
        <RoughUnderline seed={(hashString(column.id) % 97) + 1} className="mt-half text-ink" />
      </header>

      <SortableContext items={taskIds} strategy={verticalListSortingStrategy}>
        <ol className={cn('flex min-h-24 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-4 pt-1', isDragging && 'invisible')}>
          {taskIds.map((id) => {
            const task = taskById.get(id);
            return task ? (
              <li key={id}>
                <SortableTask task={task} color={column.color} selected={selectedId === id} />
              </li>
            ) : null;
          })}
          {taskIds.length === 0 && !filtered && (
            <li className="flex flex-col items-center gap-1 px-2 py-4 text-center text-ink-muted">
              <RoughArrow className="self-end text-ink-muted" />
              <span className="wd-text-pencil-note">{S.board.emptyColumn}</span>
              <span className="wd-text-caption">{S.board.emptyColumnHint}</span>
            </li>
          )}
        </ol>
      </SortableContext>
    </section>
  );
});
