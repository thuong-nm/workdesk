import { memo, useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { useDroppable } from '@dnd-kit/core';
import { SortableContext, useSortable, verticalListSortingStrategy, type SortingStrategy } from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type { Column, Task } from '@/lib/api';
import { cn } from '@/lib/cn';
import { hashString } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { StatusDot } from '@/components/ui/Marks';
import { Icon } from '@/components/sketch/Icon';
import { currentProject, useProjects } from '@/stores/projects';
import { RoughArrow, RoughUnderline } from '@/components/sketch/rough';
import { columnDragId, columnEndId } from '../dnd';
import { useBoard } from '../store';
import { ColumnMenu } from './ColumnMenu';
import { SortableTask } from './SortableTask';

interface BoardColumnProps {
  column: Column;
  /** The cards it draws, in order (during a drag, with the dragged card where it would land). */
  taskIds: string[];
  /** All its cards after filters and search, drawn or not (the header count). */
  count: number;
  /** It has cards below the drawn ones: scrolling near the bottom draws more. */
  more: boolean;
  /** Changes with the filter, the search and the sort: the column scrolls back to its top. */
  resetKey: string;
  taskById: Map<string, Task>;
  filtered: boolean;
  selectedId: string | null;
  /** Manual sort: cards make room while one is dragged over them. Sorted: they stay put (a drop can't reorder). */
  manual: boolean;
  onDelete: (column: Column) => void;
}

/** Sorted columns: the cards don't shift to make room, since dropping a card between them would not stick. */
const keepStill: SortingStrategy = () => null;

/**
 * One column: handwritten header (dot, name, rough underline, pencil count, +, ⋯) and its sortable cards. The cards
 * scroll inside the column; a long one draws its first cards and more as it is scrolled down.
 */
export const BoardColumn = memo(function BoardColumn({ column, taskIds, count, more, resetKey, taskById, filtered, selectedId, manual, onDelete }: BoardColumnProps) {
  const { setNodeRef, setActivatorNodeRef, attributes, listeners, transform, transition, isDragging } = useSortable({
    id: columnDragId(column.id),
    data: { type: 'column', columnId: column.id },
  });
  const [menu, setMenu] = useState(false);
  // A developer can't change the board's columns.
  const developer = useProjects((s) => currentProject(s)?.role === 'developer');
  const openCreate = useBoard((s) => s.openCreate);
  const showMore = useBoard((s) => s.showMore);
  const loadMore = useCallback(() => showMore(column.id), [showMore, column.id]);
  const listRef = useRef<HTMLOListElement>(null);
  const total = filtered ? Math.max(column.taskCount, count) : count;

  useEffect(() => {
    if (listRef.current) listRef.current.scrollTop = 0;
  }, [resetKey]);

  return (
    <section
      ref={setNodeRef}
      style={{ transform: CSS.Translate.toString(transform), transition }}
      aria-label={column.name}
      className={cn(
        'flex max-h-full w-column shrink-0 flex-col rounded-sketch-2 bg-surface-sunken',
        isDragging && 'border border-dashed border-ink-faint',
      )}
    >
      <header className={cn('relative px-3 pb-2 pt-3', isDragging && 'invisible')}>
        <div className="flex items-center gap-2">
          <StatusDot color={column.color} />
          <div
            ref={setActivatorNodeRef}
            {...attributes}
            {...listeners}
            aria-label={S.board.moveColumn(column.name)}
            aria-roledescription="sortable column"
            className="flex min-w-0 flex-1 cursor-grab items-center gap-1"
          >
            <h2 className="wd-text-column-title truncate text-ink">{column.name}</h2>
            {column.done && (
              <span title={S.column.doneMark} className="shrink-0 text-ink-muted">
                <Icon name="check" className="size-4" />
              </span>
            )}
          </div>
          {column.done && <span className="sr-only">{S.column.doneMark}</span>}
          <span className="wd-text-pencil-note shrink-0 text-ink-muted" aria-label={S.board.countLabel(count, total)}>
            {S.board.count(count, total)}
          </span>
          <button type="button" className="btn-quiet" aria-label={S.board.addTaskTo(column.name)} onClick={() => openCreate(column.id)}>
            <Icon name="plus" />
          </button>
          {!developer && (
            <div className="relative">
              <button
                type="button"
                className="btn-quiet"
                aria-label={S.board.columnActions(column.name)}
                aria-expanded={menu}
                aria-haspopup="dialog"
                onClick={() => setMenu((v) => !v)}
              >
                <Icon name="more" />
              </button>
              {menu && (
                <ColumnMenu
                  column={column}
                  onClose={() => setMenu(false)}
                  onDelete={() => {
                    setMenu(false);
                    onDelete(column);
                  }}
                />
              )}
            </div>
          )}
        </div>
        <RoughUnderline seed={(hashString(column.id) % 97) + 1} className="mt-half text-ink" />
      </header>

      <SortableContext items={taskIds} strategy={manual ? verticalListSortingStrategy : keepStill}>
        <ol ref={listRef} className={cn('flex min-h-24 flex-1 flex-col gap-3 overflow-y-auto px-3 pb-4 pt-1', isDragging && 'invisible')}>
          {taskIds.map((id) => {
            const task = taskById.get(id);
            return task ? (
              <li key={id}>
                <SortableTask task={task} color={column.color} selected={selectedId === id} />
              </li>
            ) : null;
          })}
          {more && <LoadMore columnId={column.id} root={listRef} drawn={taskIds.length} onMore={loadMore} />}
          {taskIds.length === 0 && !filtered && (
            <li className="flex flex-col items-center gap-1 px-2 py-4 text-center text-ink-muted">
              <RoughArrow className="self-end text-ink-muted" />
              <span className="wd-text-pencil-note">{S.board.emptyColumn}</span>
              <span className="wd-text-caption">{S.board.emptyColumnHint}</span>
            </li>
          )}
        </ol>
      </SortableContext>
    </section>
  );
});

/** Drawn earlier than the bottom is reached, so the next cards are there when it is. */
const AHEAD = '0px 0px 240px 0px';

/**
 * The line under a long column's drawn cards. Once it comes near the bottom of the column's scroll area, the column
 * draws more. Each batch gets a new observer, which says at once whether the line is still in sight (one more batch).
 * A card dragged onto it goes under the drawn cards (a drag near the bottom scrolls the column and draws more).
 */
function LoadMore({ columnId, root, drawn, onMore }: {
  columnId: string;
  root: RefObject<HTMLOListElement>;
  drawn: number;
  onMore: () => void;
}) {
  const ref = useRef<HTMLLIElement | null>(null);
  const { setNodeRef } = useDroppable({ id: columnEndId(columnId), data: { type: 'end', columnId } });
  useEffect(() => {
    const line = ref.current;
    if (!line) return;
    // No observer to ask (an old web view): draw everything, batch by batch.
    if (typeof IntersectionObserver === 'undefined') {
      onMore();
      return;
    }
    let done = false;
    const observer = new IntersectionObserver(
      (entries) => {
        if (done || !entries.some((e) => e.isIntersecting)) return;
        done = true;
        onMore();
      },
      { root: root.current, rootMargin: AHEAD },
    );
    observer.observe(line);
    return () => observer.disconnect();
  }, [root, drawn, onMore]);
  return (
    <li
      ref={(el) => {
        ref.current = el;
        setNodeRef(el);
      }}
      aria-hidden
      className="wd-text-pencil-note py-2 text-center text-ink-muted"
    >
      {S.board.loadingMore}
    </li>
  );
}
