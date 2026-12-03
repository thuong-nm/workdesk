import { memo, type HTMLAttributes, type Ref } from 'react';
import type { Color, Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_CARD, asUrl, sketchRadius } from '@/lib/sketch';
import { AvatarStack, TypeBadge } from '@/components/ui/Marks';
import { Icon } from '@/components/sketch/Icon';

export interface TaskCardProps extends HTMLAttributes<HTMLDivElement> {
  task: Task;
  /** The palette role of the column the card is in: the card takes its wash (DESIGN.md → Task card). */
  color?: Color;
  /** Drag overlay copy: tilted 2° (unless reduced motion). */
  overlay?: boolean;
  /** Original slot while its overlay is being dragged. */
  placeholder?: boolean;
  selected?: boolean;
  cardRef?: Ref<HTMLDivElement>;
}

function sourceLabel(source: string) {
  const url = asUrl(source);
  return url ? { text: url.hostname.replace(/^www\./, '') + (url.pathname.length > 1 ? url.pathname : ''), isUrl: true } : { text: source, isUrl: false };
}

/** Task card: title, type badge, source, assignee initials. Borders are CSS (one of 4 shapes by id hash). */
export const TaskCard = memo(function TaskCard({ task, color, overlay, placeholder, selected, cardRef, className, ...rest }: TaskCardProps) {
  const source = task.source.trim() ? sourceLabel(task.source.trim()) : null;
  return (
    <div
      ref={cardRef}
      data-task-id={task.id}
      className={cn(
        'group relative p-3 text-ink',
        ROLE_CARD[color ?? 'pencil'],
        sketchRadius(task.id),
        placeholder ? 'border border-dashed border-ink-faint' : overlay ? 'sketchy drag-tilt cursor-grabbing shadow-sketch-lift' : 'sketchy pressable cursor-grab',
        selected && !placeholder && 'shadow-sketch-lift',
        className,
      )}
      {...rest}
    >
      <div className={cn(placeholder && 'invisible')}>
        <p className="wd-text-card-title line-clamp-3 break-words">{task.title}</p>
        {(task.typeName || source || task.assignees.length > 0) && (
          <div className="mt-2 flex items-center gap-2">
            <div className="flex min-w-0 flex-1 items-center gap-2">
              {task.typeName && task.typeColor && <TypeBadge name={task.typeName} color={task.typeColor} className="shrink-0" />}
              {source && (
                <span className="wd-text-caption flex min-w-0 items-center gap-1 text-ink-muted" title={task.source}>
                  {source.isUrl && <Icon name="external" className="size-3 shrink-0" />}
                  <span className="truncate">{source.text}</span>
                </span>
              )}
            </div>
            <AvatarStack people={task.assignees} />
          </div>
        )}
      </div>
    </div>
  );
});
