import { useEffect, useId, useRef, useState } from 'react';
import { api, type Note } from '@/lib/api';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { useNow } from '@/lib/syncStatus';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { MarkdownEditor } from '@/components/editor';
import { useNotes } from '../store';
import { displayTitle, noteTime } from '../text';

/**
 * The title, edited in place like a file name: Enter (or leaving the field) saves, Escape puts it back. Fresh data
 * doesn't overwrite what you are typing; typing that never left the field is saved when the page goes away.
 */
function TitleField({ note, onDone }: { note: Note; onDone: () => void }) {
  const renameNote = useNotes((s) => s.renameNote);
  const focusTitleId = useNotes((s) => s.focusTitleId);
  const titleFocused = useNotes((s) => s.titleFocused);
  const ref = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(note.title);
  const [focused, setFocused] = useState(false);
  const [base, setBase] = useState(note.title);
  if (!focused && base !== note.title) {
    setBase(note.title);
    setDraft(note.title);
  }
  /** Typed and not saved yet (saved on unmount if the field never blurred). */
  const pending = useRef<string | null>(null);
  const reverting = useRef(false);
  const saved = useRef({ id: note.id, title: note.title });
  useEffect(() => {
    saved.current = { id: note.id, title: note.title };
  }, [note.id, note.title]);

  // A new note: its title gets the focus with the text selected, so typing replaces "Untitled".
  useEffect(() => {
    if (focusTitleId !== note.id || !ref.current) return;
    ref.current.focus();
    ref.current.select();
    titleFocused();
  }, [focusTitleId, note.id, titleFocused]);

  useEffect(() => {
    const p = pending;
    const s = saved;
    return () => {
      const v = p.current?.trim();
      if (v && v !== s.current.title) void useNotes.getState().renameNote(s.current.id, v);
    };
  }, []);

  return (
    <input
      ref={ref}
      aria-label={S.notes.titleLabel}
      value={draft}
      placeholder={S.notes.untitled}
      spellCheck
      className="title-field wd-text-prose-h1"
      onFocus={() => setFocused(true)}
      onChange={(e) => {
        setDraft(e.target.value);
        pending.current = e.target.value;
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          onDone(); // focus moves to the body; the blur saves
        } else if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          reverting.current = true;
          pending.current = null;
          setDraft(note.title);
          onDone();
        }
      }}
      onBlur={() => {
        setFocused(false);
        pending.current = null;
        if (reverting.current) {
          reverting.current = false;
          return;
        }
        const v = draft.trim();
        if (!v || v === note.title) setDraft(note.title);
        else void renameNote(note.id, v);
      }}
    />
  );
}

/** The open note as a page: title, meta line, page actions, and the Markdown body (rendered; click to edit). */
export function NotePage({ note }: { note: Note }) {
  const editBody = useNotes((s) => s.editBody);
  const commitBody = useNotes((s) => s.commitBody);
  const flush = useNotes((s) => s.flush);
  const setPinned = useNotes((s) => s.setPinned);
  const exportNote = useNotes((s) => s.exportNote);
  const deleteNote = useNotes((s) => s.deleteNote);
  const saveState = useNotes((s) => s.saveState[note.id]);
  const now = useNow();
  const bodyId = useId();
  const canPick = api.canPickFiles();
  const focusBody = () => document.getElementById(bodyId)?.focus();

  return (
    <div className="h-full overflow-y-auto">
      <article aria-label={displayTitle(note.title)} className="mx-auto flex max-w-prose flex-col px-6 pb-16 pt-2">
        <div className="flex items-start gap-2">
          <div className="min-w-0 flex-1">
            <TitleField note={note} onDone={focusBody} />
          </div>
          <div className="flex shrink-0 items-center gap-1 pt-1">
            <Button
              variant="quiet"
              aria-label={note.pinned ? S.notes.unpin : S.notes.pin}
              title={note.pinned ? S.notes.unpin : S.notes.pin}
              onClick={() => void setPinned(note.id, !note.pinned)}
            >
              <span className={cn('rounded-swash p-half', note.pinned && 'bg-highlight-yellow text-on-highlight')}>
                <Icon name="pin" />
              </span>
            </Button>
            <Button
              variant="quiet"
              aria-label={S.notes.export}
              title={canPick ? S.notes.export : S.notes.desktopOnly}
              disabled={!canPick}
              onClick={() => void exportNote(note.id)}
            >
              <Icon name="export" />
            </Button>
            <Button variant="quiet" aria-label={S.notes.moveToTrash} title={S.notes.moveToTrash} onClick={() => void deleteNote(note.id)}>
              <Icon name="trash" />
            </Button>
          </div>
        </div>
        <p className="wd-text-pencil-note mt-1 px-half text-ink-muted">
          {saveState === 'failed' ? (
            <span className="text-danger">{S.notes.saveFailed}</span>
          ) : saveState === 'saving' ? (
            S.notes.saving
          ) : (
            S.notes.edited(noteTime(note.updatedAt, now))
          )}
          {note.pinned && ` · ${S.notes.pinned}`}
        </p>
        <MarkdownEditor
          id={bodyId}
          variant="page"
          label={S.notes.body}
          value={note.body}
          placeholder={S.notes.bodyEmpty}
          hint={S.notes.bodyHint}
          onChange={(body) => editBody(note.id, body)}
          onSave={(body) => void commitBody(note.id, body)}
          onBlur={() => void flush(note.id)}
          className="-mx-4 mt-4"
        />
      </article>
    </div>
  );
}
