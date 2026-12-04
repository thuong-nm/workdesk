// The drawings' part of the unified Trash view (src/trash/). Drawings live on the personal board only; a drawing's
// time in the trash is its `updatedAt` (trashing sets it). Its body for the preview and the search is the text on it.
import { api, type Drawing } from '@/lib/api';
import { S } from '@/lib/strings';
import type { TrashItem, TrashSource } from '../types';
import { displayTitle, useDrawings } from './store';

const SOURCE = 'drawings';

const toItem = async (d: Drawing): Promise<TrashItem> => {
  let body = '';
  try {
    const content = await api.drawingsGet(d.id);
    body = content.elements
      .filter((e) => e.text.trim())
      .map((e) => e.text)
      .join('\n\n');
  } catch {
    // Without its text the item still lists, restores and purges.
  }
  return { id: d.id, source: SOURCE, title: displayTitle(d.title), body, origin: S.drawings.title, trashedAt: d.updatedAt };
};

export const drawingsTrash: TrashSource = {
  id: SOURCE,
  get label() {
    return S.drawings.title;
  },
  icon: 'pencil',
  list: async () => Promise.all((await api.drawingsListTrash()).map(toItem)),
  restore: async (item) => {
    await api.drawingsRestore(item.id);
    // The app's own writes send no event: the list shows it again (when it was ever opened).
    void useDrawings.getState().reloadList();
  },
  purge: async (item) => {
    await api.drawingsPurge(item.id);
  },
  emptyAll: async (items) => {
    const wanted = new Set(items.map((i) => i.id));
    const ids = (await api.drawingsListTrash()).map((d) => d.id);
    const asked = ids.filter((id) => wanted.has(id));
    if (asked.length > 0 && asked.length === ids.length) return api.drawingsEmptyTrash();
    for (const id of asked) await api.drawingsPurge(id);
    return asked.length;
  },
};
