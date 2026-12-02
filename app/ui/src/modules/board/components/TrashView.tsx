import { useEffect, useState } from 'react';
import type { Task } from '@/lib/api';
import { S } from '@/lib/strings';
import { sketchRadius } from '@/lib/sketch';
import { cn } from '@/lib/cn';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { TypeBadge } from '@/components/ui/Marks';
import { useBoard } from '../store';

/** Deleted tasks: restore, delete forever, empty the trash. */
export function TrashView() {
  const trash = useBoard((s) => s.trash);
  const status = useBoard((s) => s.trashStatus);
  const error = useBoard((s) => s.trashError);
  const loadTrash = useBoard((s) => s.loadTrash);
  const restoreTask = useBoard((s) => s.restoreTask);
  const purgeTask = useBoard((s) => s.purgeTask);
  const emptyTrash = useBoard((s) => s.emptyTrash);
  const setView = useBoard((s) => s.setView);
  const [purging, setPurging] = useState<Task | null>(null);
  const [emptying, setEmptying] = useState(false);

  useEffect(() => {
    if (status === 'idle') void loadTrash();
  }, [status, loadTrash]);

  if (status === 'idle' || (status === 'loading' && trash.length === 0)) return <LoadingState title={S.board.loadingTitle} />;
  if (status === 'error') return <ErrorState title={S.board.errorTitle} error={error} onRetry={() => void loadTrash()} />;
  if (trash.length === 0) {
    return (
      <StateMessage
        picture="trash"
        title={S.trash.nothingTitle}
        detail={S.trash.nothingDetail}
        action={<Button onClick={() => setView('board')}>{S.trash.backToBoard}</Button>}
      />
    );
  }

  return (
    <div className="h-full overflow-y-auto px-4 pb-8">
      <div className="mx-auto flex max-w-prose flex-col gap-4">
        <div className="flex items-center justify-between">
          <p className="wd-text-pencil-note text-ink-muted">{S.common.tasks(trash.length)}</p>
          <Button variant="danger" onClick={() => setEmptying(true)}>
            <Icon name="trash" className="size-4" />
            {S.trash.empty}
          </Button>
        </div>
        <ul className="flex flex-col gap-3">
          {trash.map((t) => (
            <li key={t.id} className={cn('sketchy flex items-center gap-3 bg-surface p-3', sketchRadius(t.id))}>
              <div className="min-w-0 flex-1">
                <p className="wd-text-card-title break-words text-ink">{t.title}</p>
                <p className="wd-text-caption mt-1 flex items-center gap-2 text-ink-muted">
                  {t.typeName && t.typeColor && <TypeBadge name={t.typeName} color={t.typeColor} />}
                  {S.trash.deletedFrom(t.columnName)}
                </p>
              </div>
              <Button size="sm" onClick={() => void restoreTask(t.id)} aria-label={`${S.trash.restore} ${t.title}`}>
                <Icon name="restore" className="size-4" />
                {S.trash.restore}
              </Button>
              <Button size="sm" variant="danger" onClick={() => setPurging(t)} aria-label={`${S.trash.purge} ${t.title}`}>
                {S.trash.purge}
              </Button>
            </li>
          ))}
        </ul>
      </div>
      {purging && (
        <Dialog
          title={S.trash.purgeTitle}
          onClose={() => setPurging(null)}
          footer={
            <>
              <Button onClick={() => setPurging(null)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  void purgeTask(purging.id);
                  setPurging(null);
                }}
              >
                {S.trash.purge}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.trash.purgeDetail(purging.title)}</p>
        </Dialog>
      )}
      {emptying && (
        <Dialog
          title={S.trash.emptyTitle}
          onClose={() => setEmptying(false)}
          footer={
            <>
              <Button onClick={() => setEmptying(false)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  void emptyTrash();
                  setEmptying(false);
                }}
              >
                {S.trash.empty}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.trash.emptyDetail(trash.length)}</p>
        </Dialog>
      )}
    </div>
  );
}
