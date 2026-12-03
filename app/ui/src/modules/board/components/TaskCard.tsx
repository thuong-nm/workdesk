import { memo, type HTMLAttributes, type Ref } from 'react';
import type { Color, Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_CARD, asUrl, sketchRadius } from '@/lib/sketch';
import { formatDay, formatDayLong } from '@/lib/dates';
import { S } from '@/lib/strings';
import { AvatarStack, StatusDot, TypeBadge } from '@/components/ui/Marks';
import { Icon } from '@/components/sketch/Icon';
import { boardName, useProjects } from '@/stores/projects';
import { fieldsOf, useBoard } from '../store';
import { cardChips, type CardChip } from '../fields';
import { PriorityBadge } from './PriorityBadge';
import { ProjectBadge } from './ProjectBadge';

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

const CHIP = 'wd-text-caption inline-flex min-w-0 max-w-full items-center gap-1 rounded-swash border-thin border-ink-muted px-1h text-ink';

/** A custom field on the card: an option (its colour as a dot), a ticked checkbox, or "Name: value". */
function FieldChip({ chip }: { chip: CardChip }) {
  if (chip.kind === 'option') {
    return (
      <span className={CHIP} title={chip.title}>
        <StatusDot color={chip.color} />
        <span className="truncate">{chip.name}</span>
      </span>
    );
  }
  if (chip.kind === 'check') {
    return (
      <span className={CHIP} title={chip.title}>
        <Icon name="check" className="size-3" />
        <span className="truncate">{chip.name}</span>
      </span>
    );
  }
  return (
    <span className={CHIP} title={chip.title}>
      <span className="shrink-0 text-ink-muted">{chip.name}:</span>
      <span className="truncate">{chip.value}</span>
    </span>
  );
}

function sourceLabel(source: string) {
  const url = asUrl(source);
  return url ? { text: url.hostname.replace(/^www\./, '') + (url.pathname.length > 1 ? url.pathname : ''), isUrl: true } : { text: source, isUrl: false };
}

/**
 * Task card: title (on My Board, a project's task has its project's icon at the top right), the custom fields shown
 * on cards, then priority, type badge, due date, source, assignee initials. Borders are CSS (one of 4 shapes by id
 * hash).
 */
export const TaskCard = memo(function TaskCard({ task, color, overlay, placeholder, selected, cardRef, className, ...rest }: TaskCardProps) {
  const source = task.source.trim() ? sourceLabel(task.source.trim()) : null;
  const fields = useBoard((s) => fieldsOf(s, task.projectId));
  // My Board: the badge of the project the task is on (not on the personal board's own tasks).
  const foreign = useBoard((s) => s.allBoards && task.projectId !== s.boardId);
  const project = useProjects((s) => (foreign ? s.projects.find((p) => p.id === task.projectId) : undefined));
  const chips = cardChips(task, fields);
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
        <div className="flex items-start gap-2">
          <p className="wd-text-card-title line-clamp-3 min-w-0 flex-1 break-words">{task.title}</p>
          {project && (
            <>
              <ProjectBadge project={project} />
              <span className="sr-only">{S.task.onBoard(boardName(project))}</span>
            </>
          )}
        </div>
        {chips.length > 0 && (
          <div className="mt-1h flex flex-wrap gap-1">
            {chips.map((c) => (
              <FieldChip key={c.key} chip={c} />
            ))}
          </div>
        )}
        {(task.priority || task.typeName || task.dueDate || source || task.assignees.length > 0) && (
          <div className="mt-2 flex items-center gap-2">
            <div className="flex min-w-0 flex-1 items-center gap-2">
              {task.priority && <PriorityBadge priority={task.priority} />}
              {task.typeName && task.typeColor && <TypeBadge name={task.typeName} color={task.typeColor} className="shrink-0" />}
              {task.dueDate && (
                <span className="wd-text-caption flex shrink-0 items-center gap-1 text-ink-muted" title={S.task.dueOn(formatDayLong(task.dueDate))}>
                  <Icon name="calendar" className="size-3 shrink-0" />
                  <span className="sr-only">{S.task.due} </span>
                  <time dateTime={task.dueDate}>{formatDay(task.dueDate)}</time>
                </span>
              )}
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
