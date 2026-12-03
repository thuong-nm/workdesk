// The notes' part of the unified Trash view (src/trash/). Notes live on the personal board only; a note's time in the
// trash is its `updatedAt` (trashing sets it, docs/ipc.md → Trash).
import { api, type Note } from '@/lib/api';
import { S } from '@/lib/strings';
import type { TrashItem, TrashSource } from '../types';
import { useNotes } from './store';
import { displayTitle } from './text';

const SOURCE = 'notes';

const toItem = (n: Note): TrashItem => ({
  id: n.id,
  source: SOURCE,
  title: displayTitle(n.title),
  body: n.body,
  origin: S.notes.title,
  trashedAt: n.updatedAt,
});

export const notesTrash: TrashSource = {
  id: SOURCE,
  get label() {
    return S.notes.title;
  },
  icon: 'note',
  list: async () => (await api.notesListTrash()).map(toItem),
  restore: async (item) => {
    await api.notesRestore(item.id);
    // The app's own writes send no event: the note list shows it again (when it was ever opened).
    void useNotes.getState().reload();
  },
  purge: async (item) => {
    await api.notesPurge(item.id);
  },
  // The whole trash in one call when every note in it is asked for; otherwise only the asked ones, one by one.
  emptyAll: async (items) => {
    const wanted = new Set(items.map((i) => i.id));
    const ids = (await api.notesListTrash()).map((n) => n.id);
    const asked = ids.filter((id) => wanted.has(id));
    if (asked.length > 0 && asked.length === ids.length) return api.notesEmptyTrash();
    for (const id of asked) await api.notesPurge(id);
    return asked.length;
  },
};
