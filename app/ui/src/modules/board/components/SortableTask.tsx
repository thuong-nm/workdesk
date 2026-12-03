import { memo } from 'react';
import { useSortable } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { Color, Task } from '@/lib/api';
import { useBoard } from '../store';
import { TaskCard } from './TaskCard';

/**
 * A card that can be dragged (pointer or keyboard: Space to pick up), opened (click / Enter) and given its right-click
 * menu (right click, Shift+F10 or the Menu key).
 */
export const SortableTask = memo(function SortableTask({ task, color, selected }: { task: Task; color: Color; selected: boolean }) {
  const { setNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: task.id,
    data: { type: 'task', columnId: task.columnId },
  });
  const select = useBoard((s) => s.select);
  const openMenu = useBoard((s) => s.openMenu);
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
      onContextMenu={(e) => {
        e.preventDefault();
        openMenu({ taskId: task.id, x: e.clientX, y: e.clientY });
      }}
      onKeyDown={(e) => {
        if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
          e.preventDefault();
          const r = e.currentTarget.getBoundingClientRect();
          openMenu({ taskId: task.id, x: r.left + 16, y: r.top + 16 });
          return;
        }
        listeners?.onKeyDown?.(e);
        if (e.key === 'Enter' && !isDragging && !e.defaultPrevented) {
          e.preventDefault();
          select(task.id);
        }
      }}
    />
  );
});
