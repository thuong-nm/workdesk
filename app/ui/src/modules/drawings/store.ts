// The Drawings module's list (Zustand): the drawings, the search, the open one. What is drawn on the open drawing is
// editorStore.ts. All data comes from `@/lib/api`.
import { create } from 'zustand';
import { api, type Drawing, type DrawingFilter } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast, toastError } from '@/stores/toasts';
import { safeFileName } from '../notes/text';
import { onDrawingWritten, useEditor } from './editorStore';
import { exportImage } from './exporter';

export const SEARCH_DEBOUNCE_MS = 200;

type Status = 'idle' | 'loading' | 'ready' | 'error';

export interface DrawingsState {
  status: Status;
  error: string | null;
  /** Live drawings matching the search: pinned first, then most recently changed. */
  drawings: Drawing[];
  search: string;
  /** The open drawing; kept while you visit other modules. */
  selectedId: string | null;
  /** Latest known copy of it (the search may hide it from the list). */
  selected: Drawing | null;
  /** The list column is folded away to give the sheet more room. */
  listHidden: boolean;
  /** A new drawing whose title gets the focus. */
  focusTitleId: string | null;

  load: () => Promise<void>;
  /** Silent reload (data-changed): the list and the open drawing. */
  reload: () => Promise<void>;
  resetForProfile: () => void;
  reloadList: () => Promise<void>;
  setSearch: (text: string) => void;
  clearSearch: () => void;
  select: (id: string | null) => void;
  setListHidden: (hidden: boolean) => void;
  titleFocused: () => void;
  createDrawing: () => Promise<Drawing | null>;
  rename: (id: string, title: string) => Promise<void>;
  setPinned: (id: string, pinned: boolean) => Promise<void>;
  deleteDrawing: (id: string) => Promise<void>;
  restoreDrawing: (id: string) => Promise<void>;
  exportDrawing: (format: 'svg' | 'png') => Promise<void>;
}

const filterOf = (search: string): DrawingFilter => (search.trim() ? { text: search.trim() } : {});

/** Pinned first, then most recently changed (the order core lists them in). */
export const sortDrawings = (list: Drawing[]) =>
  [...list].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt || (a.id < b.id ? -1 : 1));

export const displayTitle = (title: string) => title.trim() || S.drawings.untitled;

const baseName = (path: string) => path.split(/[\\/]/).pop() || path;

let searchTimer: ReturnType<typeof setTimeout> | undefined;
let listRequest = 0;
let epoch = 0;

const LIST_KEY = 'workdesk.drawings.listHidden';
function readListHidden(): boolean {
  try {
    return window.localStorage.getItem(LIST_KEY) === '1';
  } catch {
    return false;
  }
}

export const useDrawings = create<DrawingsState>((set, get) => {
  // A write of the open drawing moved its date and count: show them, and move it up the list.
  onDrawingWritten((d) => {
    set((s) => ({
      drawings: s.drawings.some((x) => x.id === d.id) ? sortDrawings(s.drawings.map((x) => (x.id === d.id ? d : x))) : s.drawings,
      selected: s.selected?.id === d.id ? d : s.selected,
    }));
  });

  return {
    status: 'idle',
    error: null,
    drawings: [],
    search: '',
    selectedId: null,
    selected: null,
    listHidden: readListHidden(),
    focusTitleId: null,

    load: async () => {
      const ep = epoch;
      set({ status: 'loading', error: null });
      try {
        const drawings = await api.drawingsList(filterOf(get().search));
        if (ep !== epoch) return;
        set((s) => ({
          status: 'ready',
          drawings,
          selected: s.selectedId ? (drawings.find((d) => d.id === s.selectedId) ?? s.selected) : null,
        }));
      } catch (e) {
        if (ep !== epoch) return;
        set({ status: 'error', error: e instanceof Error ? e.message : String(e) });
      }
    },

    reload: async () => {
      if (get().status !== 'ready') return;
      await get().reloadList();
      await useEditor.getState().refresh();
    },

    resetForProfile: () => {
      epoch++;
      listRequest++;
      clearTimeout(searchTimer);
      useEditor.getState().close();
      set({ ...useDrawings.getInitialState(), listHidden: get().listHidden }, true);
    },

    reloadList: async () => {
      const req = ++listRequest;
      const ep = epoch;
      try {
        const drawings = await api.drawingsList(filterOf(get().search));
        if (ep !== epoch || req !== listRequest) return;
        set((s) => {
          const sel = s.selectedId ? drawings.find((d) => d.id === s.selectedId) : undefined;
          return { drawings, ...(sel && { selected: sel }) };
        });
      } catch (e) {
        if (ep === epoch && req === listRequest) toastError(S.drawings.errorTitle, e);
      }
    },

    setSearch: (text) => {
      set({ search: text });
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => void get().reloadList(), SEARCH_DEBOUNCE_MS);
    },
    clearSearch: () => {
      clearTimeout(searchTimer);
      set({ search: '' });
      void get().reloadList();
    },

    select: (id) => {
      if (id === get().selectedId) return;
      void useEditor.getState().flush();
      const d = id ? (get().drawings.find((x) => x.id === id) ?? null) : null;
      set({ selectedId: id, selected: d });
    },

    setListHidden: (listHidden) => {
      set({ listHidden });
      try {
        window.localStorage.setItem(LIST_KEY, listHidden ? '1' : '0');
      } catch {
        // Not kept: it still applies until the app closes.
      }
    },

    titleFocused: () => set({ focusTitleId: null }),

    createDrawing: async () => {
      const ep = epoch;
      try {
        await useEditor.getState().flush();
        const d = await api.drawingsCreate({});
        if (ep !== epoch) return null;
        const searching = !!get().search.trim();
        clearTimeout(searchTimer);
        set((s) => ({
          search: '',
          drawings: sortDrawings([d, ...s.drawings.filter((x) => x.id !== d.id)]),
          selectedId: d.id,
          selected: d,
          focusTitleId: d.id,
        }));
        if (searching) void get().reloadList();
        return d;
      } catch (e) {
        toastError(S.drawings.createFailed, e);
        return null;
      }
    },

    rename: async (id, title) => {
      try {
        const d = await api.drawingsUpdate(id, { title });
        set((s) => ({
          drawings: sortDrawings(s.drawings.map((x) => (x.id === id ? d : x))),
          selected: s.selected?.id === id ? d : s.selected,
        }));
      } catch (e) {
        toastError(S.drawings.saveFailed, e);
      }
    },

    setPinned: async (id, pinned) => {
      try {
        const d = await api.drawingsUpdate(id, { pinned });
        set((s) => ({
          drawings: sortDrawings(s.drawings.map((x) => (x.id === id ? d : x))),
          selected: s.selected?.id === id ? d : s.selected,
        }));
      } catch (e) {
        toastError(S.drawings.saveFailed, e);
      }
    },

    deleteDrawing: async (id) => {
      const ep = epoch;
      try {
        await useEditor.getState().flush();
        const d = await api.drawingsDelete(id);
        if (ep !== epoch) return;
        set((s) => {
          const i = s.drawings.findIndex((x) => x.id === id);
          const drawings = s.drawings.filter((x) => x.id !== id);
          const next = s.selectedId === id && i >= 0 ? (drawings[Math.min(i, drawings.length - 1)] ?? null) : null;
          return { drawings, ...(s.selectedId === id && { selectedId: next?.id ?? null, selected: next }) };
        });
        toast({
          title: S.drawings.movedToTrash(displayTitle(d.title)),
          action: { label: S.drawings.undo, onClick: () => void get().restoreDrawing(id) },
        });
      } catch (e) {
        toastError(S.drawings.deleteFailed, e);
      }
    },

    restoreDrawing: async (id) => {
      const ep = epoch;
      try {
        await api.drawingsRestore(id);
        if (ep !== epoch) return;
        await get().reloadList();
        get().select(id);
      } catch (e) {
        toastError(S.drawings.saveFailed, e);
      }
    },

    exportDrawing: async (format) => {
      const d = get().selected;
      if (!d) return;
      try {
        await useEditor.getState().flush();
        const path = await api.pickDrawingSavePath(`${safeFileName(displayTitle(d.title))}.${format}`, format);
        if (!path) return; // cancelled
        const data = await exportImage(Object.values(useEditor.getState().elements), format);
        await api.drawingsExport(path, data, format === 'svg' ? 'utf8' : 'base64');
        toast({ title: S.drawings.exported(baseName(path)) });
      } catch (e) {
        toastError(S.drawings.exportFailed, e);
      }
    },
  };
});
