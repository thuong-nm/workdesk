import { useMemo } from 'react';
import type { Person, TaskType } from '@/lib/api';
import { S } from '@/lib/strings';
import { boardName, currentProject, useProjects } from '@/stores/projects';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useBoard, type BoardMeta } from '../store';
import { BOARD_SORTS, effectiveSort, fieldSort, type SortChoice } from '../sort';
import { SORTABLE_KINDS } from '../fields';
import { BoardSwitcher } from './BoardSwitcher';

/** `own` then the others' entries whose name it lacks (case-insensitive): what a filter by name can pick. */
function byName<T extends { name: string }>(own: T[], others: Record<string, BoardMeta>, pick: (m: BoardMeta) => T[]): T[] {
  const seen = new Set(own.map((x) => x.name.trim().toLocaleLowerCase()));
  const out = [...own];
  for (const m of Object.values(others)) {
    for (const x of pick(m)) {
      const k = x.name.trim().toLocaleLowerCase();
      if (!seen.has(k)) {
        seen.add(k);
        out.push(x);
      }
    }
  }
  return out;
}

/**
 * Module header: the board switcher (title), search + filters + sort, the one primary button. On My Board the type
 * and person filters offer every board's (matched by name) and a board filter appears. (Trash: the app's Trash view.)
 */
export function BoardHeader() {
  const filter = useBoard((s) => s.filter);
  const allBoards = useBoard((s) => s.allBoards);
  const ownTypes = useBoard((s) => s.types);
  const ownPeople = useBoard((s) => s.people);
  const others = useBoard((s) => s.others);
  const boards = useProjects((s) => s.projects);
  const types = useMemo<TaskType[]>(() => (allBoards ? byName(ownTypes, others, (m) => m.types) : ownTypes), [allBoards, ownTypes, others]);
  const people = useMemo<Person[]>(() => (allBoards ? byName(ownPeople, others, (m) => m.people) : ownPeople), [allBoards, ownPeople, others]);
  const setSearchText = useBoard((s) => s.setSearchText);
  const setFilter = useBoard((s) => s.setFilter);
  // A field sort whose field is gone shows (and works) as the default.
  const sort = useBoard((s) => effectiveSort(s.sort, s.fields));
  const fields = useBoard((s) => s.fields);
  const sortableFields = fields.filter((f) => SORTABLE_KINDS.includes(f.kind));
  const setSort = useBoard((s) => s.setSort);
  const openCreate = useBoard((s) => s.openCreate);
  const ready = useBoard((s) => s.status === 'ready' && s.columns.length > 0);
  const developer = useProjects((s) => !allBoards && currentProject(s)?.role === 'developer');

  return (
    <header className="flex flex-wrap items-center gap-x-5 gap-y-3 px-4 pb-3 pt-4">
      <BoardSwitcher />
      {developer && <p className="wd-text-caption text-ink-muted">{S.projects.developerHint}</p>}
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
        {allBoards && (
          <div className="relative w-32 shrink-0">
            <select aria-label={S.board.filterProject} className="field" value={filter.project} onChange={(e) => setFilter({ project: e.target.value })}>
              <option value="">{S.board.allBoards}</option>
              {boards.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.code ? `${boardName(p)} (${p.code})` : boardName(p)}
                </option>
              ))}
            </select>
            <Icon name="chevron" className="pointer-events-none absolute right-1 top-2 size-4 text-ink" />
          </div>
        )}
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
