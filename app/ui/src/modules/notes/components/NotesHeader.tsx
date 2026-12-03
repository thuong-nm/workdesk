import { api } from '@/lib/api';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useNotes } from '../store';

/** Module header: title, search, "Import .md" and the one primary button. */
export function NotesHeader() {
  const search = useNotes((s) => s.search);
  const setSearch = useNotes((s) => s.setSearch);
  const createNote = useNotes((s) => s.createNote);
  const importFiles = useNotes((s) => s.importFiles);
  const ready = useNotes((s) => s.status === 'ready');
  // The browser preview has no file dialogs.
  const canPick = api.canPickFiles();

  return (
    <header className="flex min-h-16 flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <h1 className="wd-text-module-title text-ink">{S.notes.title}</h1>
      <div role="search" className="flex min-w-0 flex-1 items-center">
        <div className="relative min-w-32 max-w-72 flex-1">
          <Icon name="search" className="pointer-events-none absolute left-0 top-2 size-4 text-ink-muted" />
          <input
            type="search"
            aria-label={S.notes.search}
            placeholder={S.notes.searchPlaceholder}
            className="field pl-6"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && search) {
                e.stopPropagation();
                setSearch('');
              }
            }}
          />
        </div>
      </div>
      <div className="ml-auto flex items-center gap-3">
        <Button disabled={!ready || !canPick} onClick={() => void importFiles()} title={canPick ? S.notes.importHint : S.notes.desktopOnly}>
          <Icon name="import" className="size-4" />
          {S.notes.import}
        </Button>
        <Button variant="primary" disabled={!ready} onClick={() => void createNote()} title={S.notes.newNoteShortcut}>
          <Icon name="plus" className="size-4" />
          {S.notes.newNote}
        </Button>
      </div>
    </header>
  );
}
