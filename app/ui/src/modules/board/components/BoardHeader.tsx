import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';

function ViewTab({ active, onClick, children }: { active: boolean; onClick: () => void; children: string }) {
  return (
    <button type="button" aria-pressed={active} onClick={onClick} className={cn('wd-text-label px-2 py-1', active ? 'text-ink' : 'text-ink-muted hover:text-ink')}>
      <span className={cn('rounded-swash px-1', active && 'bg-highlight-yellow text-on-highlight')}>{children}</span>
    </button>
  );
}

/** Module header: title, Board/Trash switch, search + filters, the one primary button. */
export function BoardHeader() {
  const view = useBoard((s) => s.view);
  const setView = useBoard((s) => s.setView);
  const filter = useBoard((s) => s.filter);
  const types = useBoard((s) => s.types);
  const people = useBoard((s) => s.people);
  const setSearchText = useBoard((s) => s.setSearchText);
  const setFilter = useBoard((s) => s.setFilter);
  const openCreate = useBoard((s) => s.openCreate);
  const ready = useBoard((s) => s.status === 'ready' && s.columns.length > 0);

  return (
    <header className="flex flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <h1 className="wd-text-module-title text-ink">{S.board.title}</h1>
      <nav aria-label={S.board.viewSwitch} className="flex items-center gap-1">
        <ViewTab active={view === 'board'} onClick={() => setView('board')}>
          {S.board.title}
        </ViewTab>
        <ViewTab active={view === 'trash'} onClick={() => setView('trash')}>
          {S.board.trash}
        </ViewTab>
      </nav>
      {view === 'board' && (
        <>
          <div role="search" className="flex min-w-0 flex-1 items-center gap-4">
            <div className="relative min-w-32 max-w-72 flex-1">
              <Icon name="search" className="pointer-events-none absolute left-0 top-2 size-4 text-ink-muted" />
              <input
                type="search"
                aria-label={S.board.search}
                placeholder={S.board.searchPlaceholder}
                className="field pl-6"
                value={filter.text}
                onChange={(e) => setSearchText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape' && filter.text) {
                    e.stopPropagation();
                    setSearchText('');
                  }
                }}
              />
            </div>
            <div className="relative w-32 shrink-0">
              <select aria-label={S.board.filterType} className="field" value={filter.taskType} onChange={(e) => setFilter({ taskType: e.target.value })}>
                <option value="">{S.common.anyType}</option>
                {types.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.name}
                  </option>
                ))}
              </select>
              <Icon name="chevron" className="pointer-events-none absolute right-1 top-2 size-4 text-ink" />
            </div>
            <div className="relative w-32 shrink-0">
              <select aria-label={S.board.filterAssignee} className="field" value={filter.assignee} onChange={(e) => setFilter({ assignee: e.target.value })}>
                <option value="">{S.common.any}</option>
                {people.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              <Icon name="chevron" className="pointer-events-none absolute right-1 top-2 size-4 text-ink" />
            </div>
          </div>
          <Button variant="primary" className="ml-auto" disabled={!ready} onClick={() => openCreate(null)} title={S.board.newTaskShortcut}>
            <Icon name="plus" className="size-4" />
            {S.board.newTask}
          </Button>
        </>
      )}
    </header>
  );
}
