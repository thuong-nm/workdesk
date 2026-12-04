import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useDrawings } from '../store';

/** Module header: title, search and the one primary button. */
export function DrawingsHeader() {
  const search = useDrawings((s) => s.search);
  const setSearch = useDrawings((s) => s.setSearch);
  const createDrawing = useDrawings((s) => s.createDrawing);
  const ready = useDrawings((s) => s.status === 'ready');

  return (
    <header className="flex min-h-16 flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <h1 className="wd-text-module-title text-ink">{S.drawings.title}</h1>
      <div role="search" className="flex min-w-0 flex-1 items-center">
        <div className="relative min-w-32 max-w-72 flex-1">
          <Icon name="search" className="pointer-events-none absolute left-0 top-2 size-4 text-ink-muted" />
          <input
            type="search"
            aria-label={S.drawings.search}
            placeholder={S.drawings.searchPlaceholder}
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
        <Button variant="primary" disabled={!ready} onClick={() => void createDrawing()} title={S.drawings.newDrawingShortcut}>
          <Icon name="plus" className="size-4" />
          {S.drawings.newDrawing}
        </Button>
      </div>
    </header>
  );
}
