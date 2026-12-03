import type { Color, Priority } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_MARK } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';

/** The highlighter of each priority, most urgent the warmest. */
export const PRIORITY_COLOR: Record<Priority, Color> = { urgent: 'red', high: 'orange', medium: 'yellow', low: 'blue' };

/** A task's priority: a pennant and its word on the priority's highlighter. */
export function PriorityBadge({ priority, className }: { priority: Priority; className?: string }) {
  const label = S.task.priorities[priority];
  return (
    <span
      title={S.task.priorityOf(label)}
      className={cn('wd-text-caption inline-flex shrink-0 items-center gap-1 rounded-swash px-1h text-on-highlight', ROLE_MARK[PRIORITY_COLOR[priority]], className)}
    >
      <Icon name="flag" className="size-3" />
      <span className="sr-only">{S.task.priority}: </span>
      {label}
    </span>
  );
}
