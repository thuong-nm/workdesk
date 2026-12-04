import { useMemo } from 'react';
import { formatMoment } from '@/lib/dates';
import { S } from '@/lib/strings';
import { useBoard } from '../store';
import { Author } from './Author';

/**
 * The task's status history, at the foot of its panel (DECISIONS D94): every move to another column the app recorded,
 * newest first — the columns' names as they were then, when, and who moved it (D122). Read-only. It shares the timeline the Updates section
 * loads (column changes are entries of it), so it shows nothing of its own while that loads or fails.
 */
export function TaskHistory({ taskId }: { taskId: string }) {
  const mine = useBoard((s) => s.updatesFor === taskId && s.updatesStatus === 'ready');
  const updates = useBoard((s) => s.updates);
  const moves = useMemo(() => updates.filter((u) => u.kind === 'move'), [updates]);
  if (!mine) return null;

  return (
    <section aria-labelledby="task-history-label" className="flex flex-col gap-2">
      <h3 id="task-history-label" className="field-label">
        {S.history.title}
      </h3>
      {moves.length === 0 ? (
        <p className="wd-text-body text-ink-muted">{S.history.empty}</p>
      ) : (
        <ol aria-labelledby="task-history-label" className="flex flex-col">
          {moves.map((m) => (
            <li key={m.id} className="flex items-baseline gap-3 border-b-thin border-dashed border-ink-faint py-1h last:border-b-0">
              <span className="wd-text-body min-w-0 flex-1 break-words text-ink">
                <span aria-hidden>
                  <span className="text-ink-muted">{m.fromColumn}</span> → {m.toColumn}
                </span>
                <span className="sr-only">{S.history.moved(m.fromColumn, m.toColumn)}</span>
              </span>
              <span className="wd-text-pencil-note flex shrink-0 flex-col items-end text-ink-muted">
                <time dateTime={new Date(m.at).toISOString()}>{formatMoment(m.at)}</time>
                {m.author && (
                  <span>
                    <span className="sr-only">{S.history.by(m.author)}</span>
                    <span aria-hidden>
                      <Author name={m.author} person={m.authorPerson} />
                    </span>
                  </span>
                )}
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
