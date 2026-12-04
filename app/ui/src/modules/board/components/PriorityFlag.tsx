import type { Priority } from '@/lib/api';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';

/** The fill of each priority's pennant (DECISIONS D93): dark red, light red, yellow, sky blue. */
const PRIORITY_FILL: Record<Priority, string> = {
  urgent: 'text-status-red',
  high: 'text-highlight-red',
  medium: 'text-highlight-yellow',
  low: 'text-highlight-blue',
};

/** A card's border in its priority's colour, the pennant's (DECISIONS D97); a card without one keeps the ink border. */
export const PRIORITY_BORDER: Record<Priority, string> = {
  urgent: 'border-status-red',
  high: 'border-highlight-red',
  medium: 'border-highlight-yellow',
  low: 'border-highlight-blue',
};

/** A task's priority on its card: an inked pennant filled with the priority's colour, named for screen readers. */
export function PriorityFlag({ priority, className }: { priority: Priority; className?: string }) {
  const label = S.task.priorityOf(S.task.priorities[priority]);
  return (
    <span role="img" aria-label={label} title={label} className={cn('inline-flex shrink-0', PRIORITY_FILL[priority], className)}>
      <Icon name="pennant" />
    </span>
  );
}
