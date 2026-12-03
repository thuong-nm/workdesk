import { useEffect } from 'react';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useNotes } from './store';
import { NotesHeader } from './components/NotesHeader';
import { NoteList } from './components/NoteList';
import { NotePage } from './components/NotePage';
import { useNewNoteShortcut } from './hooks/useNewNoteShortcut';

/** Right pane: the open note, or a state saying why there is none. */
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

/**
 * The Notes module: a list of Markdown notes beside the open one, search, pins, .md import / export. Deleted notes are
 * in the app's Trash view (./trash.ts).
 */
export function NotesModule() {
  const status = useNotes((s) => s.status);
  const error = useNotes((s) => s.error);
  const load = useNotes((s) => s.load);
  useNewNoteShortcut();

  // Load when first shown, and again after a profile switch reset the store.
  useEffect(() => {
    if (status === 'idle') void load();
  }, [status, load]);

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
  if (status === 'idle' || status === 'loading') body = <LoadingState title={S.notes.loadingTitle} className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.notes.errorTitle} error={error} onRetry={() => void load()} className="pt-24" />;
  else body = <NotesView />;

  return (
    <div className="flex h-full flex-col">
      <NotesHeader />
      <div className="min-h-0 flex-1">{body}</div>
    </div>
  );
}
