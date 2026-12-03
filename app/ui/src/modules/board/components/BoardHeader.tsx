import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';
import { BOARD_SORTS, effectiveSort, fieldSort, type SortChoice } from '../sort';
import { SORTABLE_KINDS } from '../fields';
import { BoardSwitcher } from './BoardSwitcher';

/** Module header: the board switcher (title), search + filters + sort, the one primary button. (Trash: the app's Trash view.) */
export function BoardHeader() {
  const filter = useBoard((s) => s.filter);
  const types = useBoard((s) => s.types);
  const people = useBoard((s) => s.people);
  const setSearchText = useBoard((s) => s.setSearchText);
  const setFilter = useBoard((s) => s.setFilter);
  // A field sort whose field is gone shows (and works) as the default.
  const sort = useBoard((s) => effectiveSort(s.sort, s.fields));
  const fields = useBoard((s) => s.fields);
  const sortableFields = fields.filter((f) => SORTABLE_KINDS.includes(f.kind));
  const setSort = useBoard((s) => s.setSort);
  const openCreate = useBoard((s) => s.openCreate);
  const ready = useBoard((s) => s.status === 'ready' && s.columns.length > 0);

  return (
    <header className="flex flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <BoardSwitcher />
      <div role="search" className="flex min-w-0 flex-1 flex-wrap items-center gap-x-4 gap-y-3">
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
        <div className="flex shrink-0 items-center gap-2">
          <label htmlFor="board-sort" className="wd-text-pencil-note text-ink-muted">
            {S.board.sortBy}
          </label>
          <div className="relative w-32">
            <select id="board-sort" className="field" value={sort} onChange={(e) => setSort(e.target.value as SortChoice)}>
              {BOARD_SORTS.map((k) => (
                <option key={k} value={k}>
                  {S.board.sorts[k]}
                </option>
              ))}
              {sortableFields.length > 0 && (
                <optgroup label={S.board.sortFields}>
                  {sortableFields.map((f) => (
                    <option key={f.id} value={fieldSort(f.id)}>
                      {f.name}
                    </option>
                  ))}
                </optgroup>
              )}
            </select>
            <Icon name="chevron" className="pointer-events-none absolute right-1 top-2 size-4 text-ink" />
          </div>
        </div>
      </div>
      <Button variant="primary" className="ml-auto" disabled={!ready} onClick={() => openCreate(null)} title={S.board.newTaskShortcut}>
        <Icon name="plus" className="size-4" />
        {S.board.newTask}
      </Button>
    </header>
  );
}
