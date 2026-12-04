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
import { PRIORITY_BORDER, PriorityFlag } from './PriorityFlag';
import { ProjectBadge } from './ProjectBadge';
import { useWithAvatars } from '../hooks/useAvatars';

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
 * Task card (DECISIONS D95), top to bottom: a row of marks (the task's code, D119; on My Board, the project's icon;
 * the priority's pennant; the type), the title (3 lines at most), the source (2 lines at most), the custom fields
 * shown on cards, then the assignees (their pictures or initials) and the due date. Borders are CSS (one of 4 shapes
 * by id hash).
 */
export const TaskCard = memo(function TaskCard({ task, color, overlay, placeholder, selected, cardRef, className, ...rest }: TaskCardProps) {
  const source = task.source.trim() ? sourceLabel(task.source.trim()) : null;
  const fields = useBoard((s) => fieldsOf(s, task.projectId));
  // My Board: the badge of the project the task is on (not on the personal board's own tasks).
  const foreign = useBoard((s) => s.allBoards && task.projectId !== s.boardId);
  const project = useProjects((s) => (foreign ? s.projects.find((p) => p.id === task.projectId) : undefined));
  // A badge that would only repeat the code the task's code starts with is left out (the code says the board).
  const badge = project && !(!project.icon && project.code && task.code.startsWith(`${project.code}-`));
  const chips = cardChips(task, fields);
  const assignees = useWithAvatars(task.projectId, task.assignees);
  return (
    <div
      ref={cardRef}
      data-task-id={task.id}
      className={cn(
        'group relative p-3 text-ink',
        ROLE_CARD[color ?? 'pencil'],
        sketchRadius(task.id),
        placeholder ? 'border border-dashed border-ink-faint' : overlay ? 'sketchy drag-tilt cursor-grabbing shadow-sketch-lift' : 'sketchy pressable cursor-grab',
        !placeholder && task.priority && PRIORITY_BORDER[task.priority],
        selected && !placeholder && 'shadow-sketch-lift',
        className,
      )}
      {...rest}
    >
      <div className={cn('flex flex-col gap-1h', placeholder && 'invisible')}>
        {(task.code || project || task.priority || (task.typeName && task.typeColor)) && (
          <div className="flex min-w-0 items-center gap-2">
            {task.code && <span className="wd-text-caption shrink-0 tabular-nums text-ink-muted">{task.code}</span>}
            {project && (
              <>
                {badge && <ProjectBadge project={project} />}
                <span className="sr-only">{S.task.onBoard(boardName(project))}</span>
              </>
            )}
            {task.priority && <PriorityFlag priority={task.priority} />}
            {task.typeName && task.typeColor && <TypeBadge name={task.typeName} color={task.typeColor} className="min-w-0" />}
          </div>
        )}
        <p className="wd-text-card-title line-clamp-3 break-words">{task.title}</p>
        {source && (
          <p className="wd-text-caption flex min-w-0 items-start gap-1 text-ink-muted" title={task.source}>
            {source.isUrl && <Icon name="external" className="mt-half size-3 shrink-0" />}
            <span className={cn('line-clamp-2 min-w-0', source.isUrl ? 'break-all' : 'break-words')}>{source.text}</span>
          </p>
        )}
        {chips.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {chips.map((c) => (
              <FieldChip key={c.key} chip={c} />
            ))}
          </div>
        )}
        {(task.assignees.length > 0 || task.dueDate) && (
          <div className="mt-half flex min-w-0 items-center gap-2">
            <AvatarStack people={assignees} />
            {task.dueDate && (
              <span className="wd-text-caption flex shrink-0 items-center gap-1 text-ink-muted" title={S.task.dueOn(formatDayLong(task.dueDate))}>
                <Icon name="calendar" className="size-3 shrink-0" />
                <span className="sr-only">{S.task.due} </span>
                <time dateTime={task.dueDate}>{formatDay(task.dueDate)}</time>
              </span>
            )}
          </div>
        )}
      </div>
    </div>
  );
});
