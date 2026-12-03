import { useEffect } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useProjects } from '@/stores/projects';
import { hasFilter, useBoard } from './store';
import { Board } from './components/Board';
import { BoardHeader } from './components/BoardHeader';
import { QuickCreateDialog } from './components/QuickCreateDialog';
import { TaskContextMenu } from './components/TaskContextMenu';
import { TaskDetailPanel } from './components/TaskDetailPanel';
import { AddColumn } from './components/AddColumn';
import { useCreateShortcut } from './hooks/useCreateShortcut';

/** The Board module: kanban columns, detail panel, quick create. Deleted tasks are in the app's Trash view (./trash.ts). */
export function BoardModule() {
  const status = useBoard((s) => s.status);
  const error = useBoard((s) => s.error);
  const columns = useBoard((s) => s.columns);
  const taskCount = useBoard((s) => s.tasks.length);
  const filter = useBoard((s) => s.filter);
  const creating = useBoard((s) => s.creating);
  const load = useBoard((s) => s.load);
  const closeCreate = useBoard((s) => s.closeCreate);
  const clearFilters = useBoard((s) => s.clearFilters);
  useCreateShortcut();

  useEffect(() => {
    if (useBoard.getState().status === 'idle') void load();
    // The header names the current board (App loads the projects too; this covers the module on its own).
    if (useProjects.getState().status === 'idle') void useProjects.getState().load();
  }, [load]);

  const filtered = hasFilter(filter);
  let body;
  if (status === 'idle' || status === 'loading') body = <LoadingState title={S.board.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.board.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else if (columns.length === 0)
    body = (
      <div className="flex flex-col items-center">
        <StateMessage picture="notebook" title={S.board.noColumnsTitle} detail={S.board.noColumnsDetail} />
        <AddColumn />
      </div>
    );
  else
    body = (
      <div className="flex h-full flex-col">
        {filtered && taskCount === 0 && (
          <StateMessage
            picture="search"
            title={S.board.noMatchesTitle}
            detail={S.board.noMatchesDetail(filter.text.trim())}
            action={<Button onClick={clearFilters}>{S.board.clearFilters}</Button>}
            className="py-4"
          />
        )}
        <div className="min-h-0 flex-1">
          <Board filtered={filtered} />
        </div>
      </div>
    );

  return (
    <div className="relative flex h-full flex-col">
      <BoardHeader />
      <div className="dot-grid relative min-h-0 flex-1">{body}</div>
      <TaskDetailPanel />
      <TaskContextMenu />
      {creating && <QuickCreateDialog columnId={creating.columnId} onClose={closeCreate} />}
    </div>
  );
}
