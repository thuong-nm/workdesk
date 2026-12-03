// The unified Trash view's state: what every registered trash source has in the trash (modules/types.ts →
// TrashSource), merged newest-trashed first, filtered by kind and text. Restore / delete forever / empty go through
// the item's own source.
import { create } from 'zustand';
import { errorMessage } from '@/lib/api';
import { S } from '@/lib/strings';
import { MODULES } from '@/modules';
import type { TrashItem, TrashSource } from '@/modules/types';
import { toast, toastError } from '@/stores/toasts';

/** The kinds of trash, in module order. A module with a `trash` source gets its chip without any change here. */
export const trashSources = (): TrashSource[] => MODULES.flatMap((m) => (m.trash ? [m.trash] : []));
const sourceOf = (item: TrashItem) => trashSources().find((s) => s.id === item.source);

/** Unique across kinds. */
export const itemKey = (item: Pick<TrashItem, 'source' | 'id'>) => `${item.source}:${item.id}`;

/** `'all'` or a source id. */
export type TrashKind = string;

/**
 * Lower case without accents or đ ("Đặng Thuỳ" → "dang thuy"): what `Intl.Collator('vi', { sensitivity: 'base' })`
 * (modules/board/sort.ts) treats as equal, in a form that substrings can be looked for in.
 */
export const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').replace(/[đĐ]/g, 'd').toLowerCase();

/** Every word of the query is in the title or the text, ignoring case and accents. */
export function matchesQuery(item: TrashItem, query: string): boolean {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = fold(`${item.title}\n${item.body}`);
  return words.every((w) => hay.includes(w));
}

/** What the view lists for a kind and a search, in list order. */
export const visibleItems = (items: TrashItem[], kind: TrashKind, query: string) =>
  items.filter((i) => (kind === 'all' || i.source === kind) && matchesQuery(i, query));

const byNewest = (a: TrashItem, b: TrashItem) => b.trashedAt - a.trashedAt || (itemKey(a) < itemKey(b) ? -1 : 1);

type Status = 'idle' | 'loading' | 'ready' | 'error';

interface TrashState {
  status: Status;
  error: string | null;
  /** Every kind together, newest trashed first. */
  items: TrashItem[];
  /** Kinds that could not be read by the last load (the others still show). */
  failed: { source: string; error: string }[];
  kind: TrashKind;
  search: string;
  /** Items being restored or deleted (`itemKey`): their buttons wait. */
  busy: string[];

  /** Reads every source again (no loading flash once something is shown). */
  load: () => Promise<void>;
  /** `workdesk://data-changed`: reload when the view has been opened. */
  reload: () => Promise<void>;
  /** Another database is now active: forget everything (the view loads again when shown). */
  reset: () => void;
  setKind: (kind: TrashKind) => void;
  setSearch: (search: string) => void;
  restore: (item: TrashItem) => Promise<void>;
  purge: (item: TrashItem) => Promise<void>;
  /** Deletes exactly these items for good (the view passes what its filter shows). */
  empty: (items: TrashItem[]) => Promise<void>;
}

/** Bumped when the active database changes: answers to requests made before are dropped. */
let epoch = 0;
let loadRequest = 0;

export const useTrash = create<TrashState>((set, get) => {
  const setBusy = (item: TrashItem, on: boolean) =>
    set((s) => ({ busy: on ? [...s.busy, itemKey(item)] : s.busy.filter((k) => k !== itemKey(item)) }));
  const drop = (gone: TrashItem[]) => {
    const keys = new Set(gone.map(itemKey));
    set((s) => ({ items: s.items.filter((i) => !keys.has(itemKey(i))) }));
  };

  return {
    status: 'idle',
    error: null,
    items: [],
    failed: [],
    kind: 'all',
    search: '',
    busy: [],

    load: async () => {
      const ep = epoch;
      const req = ++loadRequest;
      const shown = get().status === 'ready';
      if (!shown) set({ status: 'loading', error: null });
      const sources = trashSources();
      const results = await Promise.allSettled(sources.map((s) => s.list()));
      if (ep !== epoch || req !== loadRequest) return;
      const items: TrashItem[] = [];
      const failed: TrashState['failed'] = [];
      results.forEach((r, i) => {
        if (r.status === 'fulfilled') items.push(...r.value);
        else failed.push({ source: sources[i].id, error: errorMessage(r.reason) });
      });
      if (sources.length > 0 && failed.length === sources.length) {
        // Nothing could be read: keep what is on screen (a silent reload), or say so.
        if (shown) toastError(S.trashView.errorTitle, { message: failed[0].error });
        else set({ status: 'error', error: failed[0].error, failed });
        return;
      }
      set({ status: 'ready', error: null, items: items.sort(byNewest), failed });
    },

    reload: async () => {
      if (get().status !== 'idle') await get().load();
    },

    reset: () => {
      epoch++;
      set(useTrash.getInitialState(), true);
    },

    setKind: (kind) => set({ kind }),
    setSearch: (search) => set({ search }),

    restore: async (item) => {
      const source = sourceOf(item);
      if (!source || get().busy.includes(itemKey(item))) return;
      const ep = epoch;
      setBusy(item, true);
      try {
        await source.restore(item);
        if (ep !== epoch) return;
        drop([item]);
        toast({ title: S.trashView.restored(item.title) });
      } catch (e) {
        if (ep === epoch) toastError(S.trashView.restoreFailed, e);
      } finally {
        if (ep === epoch) setBusy(item, false);
      }
    },

    purge: async (item) => {
      const source = sourceOf(item);
      if (!source || get().busy.includes(itemKey(item))) return;
      const ep = epoch;
      setBusy(item, true);
      try {
        await source.purge(item);
        if (ep === epoch) drop([item]);
      } catch (e) {
        if (ep === epoch) toastError(S.trashView.purgeFailed, e);
      } finally {
        if (ep === epoch) setBusy(item, false);
      }
    },

    empty: async (items) => {
      const ep = epoch;
      let removed = 0;
      try {
        for (const source of trashSources()) {
          const mine = items.filter((i) => i.source === source.id);
          if (mine.length === 0) continue;
          if (source.emptyAll) removed += await source.emptyAll(mine);
          else {
            for (const item of mine) {
              await source.purge(item);
              removed++;
            }
          }
        }
        if (ep === epoch) toast({ title: S.trashView.emptied(removed) });
      } catch (e) {
        if (ep === epoch) toastError(S.trashView.purgeFailed, e);
      }
      // What is really left (some may have gone before an error, or been restored elsewhere meanwhile).
      if (ep === epoch) await get().load();
    },
  };
});
