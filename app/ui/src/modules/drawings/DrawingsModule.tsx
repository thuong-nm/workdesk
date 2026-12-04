import { useEffect } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useDrawings } from './store';
import { useEditor } from './editorStore';
import { DrawingsHeader } from './components/DrawingsHeader';
import { DrawingList } from './components/DrawingList';
import { DrawingEditor } from './editor/DrawingEditor';
import { useNewDrawingShortcut } from './hooks/useNewDrawingShortcut';

/** Right pane: the open drawing, or a state saying why there is none. */
function OpenDrawing() {
  const selectedId = useDrawings((s) => s.selectedId);
  const selected = useDrawings((s) => s.selected);
  if (!selectedId || !selected) {
    return <StateMessage picture="page" title={S.drawings.pickTitle} detail={S.drawings.pickDetail} className="pt-24" />;
  }
  return <DrawingEditor key={selected.id} drawing={selected} />;
}

function DrawingsView() {
  const drawings = useDrawings((s) => s.drawings);
  const search = useDrawings((s) => s.search);
  const selectedId = useDrawings((s) => s.selectedId);
  const select = useDrawings((s) => s.select);
  const clearSearch = useDrawings((s) => s.clearSearch);
  const createDrawing = useDrawings((s) => s.createDrawing);
  const listHidden = useDrawings((s) => s.listHidden);
  const q = search.trim();

  if (drawings.length === 0 && !q && !selectedId) {
    return (
      <StateMessage
        picture="page"
        title={S.drawings.noDrawingsTitle}
        detail={S.drawings.noDrawingsDetail}
        action={
          <Button onClick={() => void createDrawing()}>
            <Icon name="plus" className="size-4" />
            {S.drawings.newDrawing}
          </Button>
        }
        className="pt-24"
      />
    );
  }
  return (
    <div className="flex h-full gap-4 px-4 pb-4">
      {!listHidden && (
        <DrawingList
          drawings={drawings}
          selectedId={selectedId}
          onSelect={select}
          header={drawings.length > 0 && <p className="wd-text-pencil-note px-4 pt-3 text-ink-muted">{S.drawings.count(drawings.length)}</p>}
          empty={
            <StateMessage
              picture="search"
              title={S.drawings.noMatchesTitle}
              detail={S.drawings.noMatchesDetail(q)}
              action={<Button size="sm" onClick={clearSearch}>{S.drawings.clearSearch}</Button>}
            />
          }
        />
      )}
      <div className="min-w-0 flex-1">
        <OpenDrawing />
      </div>
    </div>
  );
}

/**
 * The Drawings module (DECISIONS D103): a list of drawings beside the open one, drawn on an infinite sheet with the
 * tools of a whiteboard (freehand, shapes, arrows bound to shapes, text). Deleted drawings are in the app's Trash
 * view (./trash.ts).
 */
export function DrawingsModule() {
  const status = useDrawings((s) => s.status);
  const error = useDrawings((s) => s.error);
  const load = useDrawings((s) => s.load);
  useNewDrawingShortcut();

  useEffect(() => {
    if (status === 'idle') void load();
  }, [status, load]);

  // Never lose a stroke: what is waiting is written when the window hides or closes, and when the module goes away.
  useEffect(() => {
    const flush = () => void useEditor.getState().flush();
    const onHidden = () => document.visibilityState === 'hidden' && flush();
    window.addEventListener('pagehide', flush);
    document.addEventListener('visibilitychange', onHidden);
    return () => {
      window.removeEventListener('pagehide', flush);
      document.removeEventListener('visibilitychange', onHidden);
      flush();
    };
  }, []);

  let body;
  if (status === 'idle' || status === 'loading') body = <LoadingState title={S.drawings.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.drawings.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else body = <DrawingsView />;

  return (
    <div className="flex h-full flex-col">
      <DrawingsHeader />
      <div className="min-h-0 flex-1">{body}</div>
    </div>
  );
}
