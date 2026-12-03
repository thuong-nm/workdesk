import { memo, useMemo, useRef, type KeyboardEvent, type ReactNode } from 'react';
import type { Note } from '@/lib/api';
import { cn } from '@/lib/cn';
import { sketchRadius } from '@/lib/sketch';
import { S } from '@/lib/strings';
import { useNow } from '@/lib/syncStatus';
import { Icon } from '@/components/sketch/Icon';
import { displayTitle, noteSnippet, noteTime } from '../text';

interface NoteRowProps {
  note: Note;
  selected: boolean;
  /** The one row Tab reaches (roving focus). */
  tabbable: boolean;
  now: number;
  onSelect: (id: string) => void;
}

/** One note in the list: title, a plain-text snippet, the edited time, a pin when pinned. */
const NoteRow = memo(function NoteRow({ note, selected, tabbable, now, onSelect }: NoteRowProps) {
  const title = displayTitle(note.title);
  const when = noteTime(note.updatedAt, now);
  // Only the start of a long body is needed for two lines.
  const snippet = useMemo(() => noteSnippet(note.body.slice(0, 2000), note.title), [note.body, note.title]);
  return (
    <button
      type="button"
      data-note-id={note.id}
      tabIndex={tabbable ? 0 : -1}
      aria-current={selected ? 'true' : undefined}
      aria-label={S.notes.row(title, when, note.pinned)}
      onClick={() => onSelect(note.id)}
      className={cn(
        'block w-full p-3 text-left text-ink',
        sketchRadius(note.id),
        selected ? 'sketchy bg-surface' : 'border border-transparent hover:bg-surface',
      )}
    >
      <span className="flex items-start gap-2">
        <span className="wd-text-card-title min-w-0 flex-1 truncate">{title}</span>
        {note.pinned && <Icon name="pin" className="mt-half size-4" />}
      </span>
      {snippet && <span className="wd-text-caption mt-1 line-clamp-2 break-words text-ink-muted">{snippet}</span>}
      <span className="wd-text-pencil-note mt-1 block text-ink-muted">{when}</span>
    </button>
  );
});

const STEP: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };

/**
 * The left pane: a sunken column of notes that scrolls on its own. Rows are buttons; Up / Down (Home / End) move the
 * selection and the focus.
 */
export function NoteList({ notes, selectedId, onSelect, label, header, empty }: {
  notes: Note[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  label: string;
  header?: ReactNode;
  /** Shown instead of the rows when there are none (no search results). */
  empty?: ReactNode;
}) {
  const now = useNow();
  const listRef = useRef<HTMLUListElement>(null);
  const tabbableId = notes.some((n) => n.id === selectedId) ? selectedId : (notes[0]?.id ?? null);

  const onKeyDown = (e: KeyboardEvent<HTMLUListElement>) => {
    if (!(e.key in STEP) && e.key !== 'Home' && e.key !== 'End') return;
    if (notes.length === 0) return;
    const fromId = (e.target as HTMLElement).closest<HTMLElement>('[data-note-id]')?.dataset.noteId ?? selectedId;
    const i = notes.findIndex((n) => n.id === fromId);
    let next: number;
    if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = notes.length - 1;
    else next = i < 0 ? 0 : Math.min(notes.length - 1, Math.max(0, i + STEP[e.key]));
    e.preventDefault();
    const id = notes[next].id;
    onSelect(id);
    listRef.current?.querySelector<HTMLElement>(`[data-note-id="${id.replace(/["\\]/g, '\\$&')}"]`)?.focus();
  };

  return (
    <div className="flex w-64 shrink-0 flex-col rounded-sketch-2 bg-surface-sunken xl:w-72">
      {header}
      {notes.length === 0 && empty ? (
        <div className="min-h-0 flex-1 overflow-y-auto">{empty}</div>
      ) : (
        <ul ref={listRef} aria-label={label} onKeyDown={onKeyDown} className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-3">
          {notes.map((n) => (
            <li key={n.id}>
              <NoteRow note={n} selected={n.id === selectedId} tabbable={n.id === tabbableId} now={now} onSelect={onSelect} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
