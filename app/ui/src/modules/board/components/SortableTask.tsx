import { memo } from 'react';
import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { Color, Task } from '@/lib/api';
import { useBoard } from '../store';
import { TaskCard } from './TaskCard';

/** A card that can be dragged (pointer or keyboard: Space to pick up) and opened (click / Enter). */
export const SortableTask = memo(function SortableTask({ task, color, selected }: { task: Task; color: Color; selected: boolean }) {
  const { setNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: task.id,
    data: { type: 'task', columnId: task.columnId },
  });
  const select = useBoard((s) => s.select);
  return (
    <TaskCard
      cardRef={setNodeRef}
      task={task}
      color={color}
      selected={selected}
      placeholder={isDragging}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      {...attributes}
      {...listeners}
      aria-roledescription="task card"
      onClick={() => select(task.id)}
      onKeyDown={(e) => {
        listeners?.onKeyDown?.(e);
        if (e.key === 'Enter' && !isDragging && !e.defaultPrevented) {
          e.preventDefault();
          select(task.id);
        }
      }}
    />
  );
});
