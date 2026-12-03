import { useState } from 'react';
import type { Note } from '@/lib/api';
import { S } from '@/lib/strings';
import { useNow } from '@/lib/syncStatus';
import { Button } from '@/components/ui/Button';
import { Dialog } from '@/components/ui/Dialog';
import { Icon } from '@/components/sketch/Icon';
import { MarkdownView } from '@/components/editor';
import { useNotes } from '../store';
import { displayTitle, noteTime } from '../text';

/** A note in the trash: read-only, with Restore and Delete forever (asks first). */
export function TrashedNotePage({ note }: { note: Note }) {
  const restoreNote = useNotes((s) => s.restoreNote);
  const purgeNote = useNotes((s) => s.purgeNote);
  const [purging, setPurging] = useState(false);
  const now = useNow();
  const title = displayTitle(note.title);

  return (
    <div className="h-full overflow-y-auto">
      <article aria-label={title} className="mx-auto flex max-w-prose flex-col px-6 pb-16 pt-2">
        <h2 className="wd-text-prose-h1 break-words p-half text-ink">{title}</h2>
        <p className="wd-text-pencil-note px-half text-ink-muted">
          {S.notes.inTrash} · {S.notes.edited(noteTime(note.updatedAt, now))}
        </p>
        <div className="mt-3 flex flex-wrap items-center gap-3 px-half">
          <Button onClick={() => void restoreNote(note.id)}>
            <Icon name="restore" className="size-4" />
            {S.trash.restore}
          </Button>
          <Button variant="danger" onClick={() => setPurging(true)}>
            {S.trash.purge}
          </Button>
          <p className="wd-text-caption text-ink-muted">{S.notes.readOnly}</p>
        </div>
        <div className="mt-6 px-half">
          {note.body.trim() ? <MarkdownView source={note.body} /> : <p className="wd-text-prose text-ink-muted">{S.notes.emptyNote}</p>}
        </div>
      </article>
      {purging && (
        <Dialog
          title={S.notes.purgeTitle}
          onClose={() => setPurging(false)}
          footer={
            <>
              <Button onClick={() => setPurging(false)}>{S.common.cancel}</Button>
              <Button
                variant="danger"
                onClick={() => {
                  void purgeNote(note.id);
                  setPurging(false);
                }}
              >
                {S.trash.purge}
              </Button>
            </>
          }
        >
          <p className="wd-text-body text-ink">{S.trash.purgeDetail(title)}</p>
        </Dialog>
      )}
    </div>
  );
}
