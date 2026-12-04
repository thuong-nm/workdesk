import { memo, useRef, type KeyboardEvent, type ReactNode } from 'react';
import type { Drawing } from '@/lib/api';
import { cn } from '@/lib/cn';
import { sketchRadius } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { useNow } from '@/lib/syncStatus';
import { Icon } from '@/components/sketch/Icon';
import { noteTime } from '../../notes/text';
import { displayTitle } from '../store';

interface RowProps {
  drawing: Drawing;
  selected: boolean;
  /** The one row Tab reaches (roving focus). */
  tabbable: boolean;
  now: number;
  onSelect: (id: string) => void;
}

/** One drawing in the list: title, how much is on it, the edited time, a pin when pinned. */
const DrawingRow = memo(function DrawingRow({ drawing, selected, tabbable, now, onSelect }: RowProps) {
  const title = displayTitle(drawing.title);
  const when = noteTime(drawing.updatedAt, now);
  return (
    <button
      type="button"
      data-drawing-id={drawing.id}
      tabIndex={tabbable ? 0 : -1}
      aria-current={selected ? 'true' : undefined}
      aria-label={S.drawings.row(title, when, drawing.pinned)}
      onClick={() => onSelect(drawing.id)}
      className={cn(
        'block w-full p-3 text-left text-ink',
        sketchRadius(drawing.id),
        selected ? 'sketchy bg-surface' : 'border border-transparent hover:bg-surface',
      )}
    >
      <span className="flex items-start gap-2">
        <span className="wd-text-card-title min-w-0 flex-1 truncate">{title}</span>
        {drawing.pinned && <Icon name="pin" className="mt-half size-4" />}
      </span>
      <span className="wd-text-caption mt-1 block text-ink-muted">{S.drawings.elements(drawing.elementCount)}</span>
      <span className="wd-text-pencil-note mt-1 block text-ink-muted">{when}</span>
    </button>
  );
});

const STEP: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };

/** The left pane: a sunken column of drawings. Up / Down (Home / End) move the selection and the focus. */
export function DrawingList({ drawings, selectedId, onSelect, header, empty }: {
  drawings: Drawing[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  header?: ReactNode;
  /** Shown instead of the rows when there are none (no search results). */
  empty?: ReactNode;
}) {
  const now = useNow();
  const listRef = useRef<HTMLUListElement>(null);
  const tabbableId = drawings.some((d) => d.id === selectedId) ? selectedId : (drawings[0]?.id ?? null);

  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>) => {
    if (!(e.key in STEP) && e.key !== 'Home' && e.key !== 'End') return;
    if (drawings.length === 0) return;
    const fromId = (e.target as HTMLElement).closest<HTMLElement>('[data-drawing-id]')?.dataset.drawingId ?? selectedId;
    const i = drawings.findIndex((d) => d.id === fromId);
    let next: number;
    if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = drawings.length - 1;
    else next = i < 0 ? 0 : Math.min(drawings.length - 1, Math.max(0, i + STEP[e.key]));
    e.preventDefault();
    const id = drawings[next].id;
    onSelect(id);
    listRef.current?.querySelector<HTMLElement>(`[data-drawing-id="${id.replace(/["\\]/g, '\\$&')}"]`)?.focus();
  };

  return (
    <div className="flex w-64 shrink-0 flex-col rounded-sketch-2 bg-surface-sunken">
      {header}
      {drawings.length === 0 && empty ? (
        <div className="min-h-0 flex-1 overflow-y-auto">{empty}</div>
      ) : (
        <ul ref={listRef} aria-label={S.drawings.list} onKeyDown={onKeyDown} className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-3">
          {drawings.map((d) => (
            <li key={d.id}>
              <DrawingRow drawing={d} selected={d.id === selectedId} tabbable={d.id === tabbableId} now={now} onSelect={onSelect} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
