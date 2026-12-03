import { useEffect, useState } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useNotes } from './store';
import { NotesHeader } from './components/NotesHeader';
import { NoteList } from './components/NoteList';
import { NotePage } from './components/NotePage';
import { TrashedNotePage } from './components/TrashedNotePage';
import { useNewNoteShortcut } from './hooks/useNewNoteShortcut';

/** Right pane of the Notes view: the open note, or a state saying why there is none. */
function OpenNote() {
  const selectedId = useNotes((s) => s.selectedId);
  const selected = useNotes((s) => s.selected);
  const gone = useNotes((s) => s.selectedGone);
  const select = useNotes((s) => s.select);
  if (!selectedId) return <StateMessage picture="page" title={S.notes.pickTitle} detail={S.notes.pickDetail} className="pt-24" />;
  if (selected) return <NotePage key={selected.id} note={selected} />;
  if (gone) {
    return (
      <StateMessage
        picture="search"
        title={S.notes.gone}
        detail={S.notes.goneDetail}
        action={<Button onClick={() => select(null)}>{S.common.close}</Button>}
        className="pt-24"
      />
    );
  }
  return <LoadingState className="pt-24" />;
}

function NotesView() {
  const notes = useNotes((s) => s.notes);
  const search = useNotes((s) => s.search);
  const selectedId = useNotes((s) => s.selectedId);
  const select = useNotes((s) => s.select);
  const clearSearch = useNotes((s) => s.clearSearch);
  const createNote = useNotes((s) => s.createNote);
  const q = search.trim();

  if (notes.length === 0 && !q) {
    return (
      <StateMessage
        picture="page"
        title={S.notes.noNotesTitle}
        detail={S.notes.noNotesDetail}
        action={
          <Button onClick={() => void createNote()}>
            <Icon name="plus" className="size-4" />
            {S.notes.newNote}
          </Button>
        }
        className="pt-24"
      />
    );
  }
  return (
    <div className="flex h-full gap-4 px-4 pb-4">
      <NoteList
        notes={notes}
        selectedId={selectedId}
        onSelect={select}
        label={S.notes.list}
        header={notes.length > 0 && <p className="wd-text-pencil-note px-4 pt-3 text-ink-muted">{S.notes.count(notes.length)}</p>}
        empty={
          <StateMessage
            picture="search"
            title={S.notes.noMatchesTitle}
            detail={S.notes.noMatchesDetail(q)}
            action={<Button size="sm" onClick={clearSearch}>{S.notes.clearSearch}</Button>}
          />
        }
      />
      <div className="min-w-0 flex-1">
        <OpenNote />
      </div>
    </div>
  );
}

function TrashView() {
  const trash = useNotes((s) => s.trash);
  const status = useNotes((s) => s.trashStatus);
  const error = useNotes((s) => s.trashError);
  const selectedId = useNotes((s) => s.trashSelectedId);
  const selectTrash = useNotes((s) => s.selectTrash);
  const loadTrash = useNotes((s) => s.loadTrash);
  const emptyTrash = useNotes((s) => s.emptyTrash);
  const setView = useNotes((s) => s.setView);
  const [emptying, setEmptying] = useState(false);

  if (status === 'idle' || (status === 'loading' && trash.length === 0)) return <LoadingState title={S.notes.loadingTitle} className="pt-24" />;
  if (status === 'error') return <ErrorState title={S.notes.errorTitle} error={error} onRetry={() => void loadTrash()} className="pt-24" />;
  if (trash.length === 0) {
    return (
      <StateMessage
        picture="trash"
        title={S.trash.nothingTitle}
        detail={S.notes.trashEmptyDetail}
        action={<Button onClick={() => setView('notes')}>{S.notes.backToNotes}</Button>}
        className="pt-24"
      />
    );
  }
  const open = trash.find((n) => n.id === selectedId);
  return (
    <div className="flex h-full gap-4 px-4 pb-4">
      <NoteList
        notes={trash}
        selectedId={selectedId}
        onSelect={selectTrash}
        label={S.notes.trashList}
        header={
          <div className="flex items-center justify-between gap-2 px-4 pt-3">
            <p className="wd-text-pencil-note text-ink-muted">{S.notes.count(trash.length)}</p>
            <Button size="sm" variant="danger" onClick={() => setEmptying(true)}>
              <Icon name="trash" className="size-4" />
              {S.trash.empty}
            </Button>
          </div>
        }
      />
      <div className="min-w-0 flex-1">
        {open ? (
          <TrashedNotePage key={open.id} note={open} />
        ) : (
          <StateMessage picture="trash" title={S.notes.pickTrashTitle} className="pt-24" />
        )}
      </div>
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
          <p className="wd-text-body text-ink">{S.notes.emptyDetail(trash.length)}</p>
        </Dialog>
      )}
    </div>
  );
}

/** The Notes module: a list of Markdown notes beside the open one, search, pins, trash, .md import / export. */
export function NotesModule() {
  const status = useNotes((s) => s.status);
  const error = useNotes((s) => s.error);
  const view = useNotes((s) => s.view);
  const trashStatus = useNotes((s) => s.trashStatus);
  const load = useNotes((s) => s.load);
  const loadTrash = useNotes((s) => s.loadTrash);
  useNewNoteShortcut();

  // Load when first shown, and again after a profile switch reset the store.
  useEffect(() => {
    if (status === 'idle') void load();
  }, [status, load]);
  useEffect(() => {
    if (view === 'trash' && trashStatus === 'idle') void loadTrash();
  }, [view, trashStatus, loadTrash]);

  // Never lose typing: pending changes are saved when the window hides or closes, and when the module goes away.
  useEffect(() => {
    const flush = () => void useNotes.getState().flush();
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
  if (view === 'trash') body = <TrashView />;
  else if (status === 'idle' || status === 'loading') body = <LoadingState title={S.notes.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.notes.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else body = <NotesView />;

  return (
    <div className="flex h-full flex-col">
      <NotesHeader />
      <div className="min-h-0 flex-1">{body}</div>
    </div>
  );
}
