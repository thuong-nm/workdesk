// Notes module state (Zustand). All data comes from `@/lib/api`.
//
// Saving never loses typing: the body autosaves while you type (debounced), and pending changes are flushed before
// switching notes or views, before trash / export, and when the module goes away. Saves of one note run one after the
// other, and text typed here that the database has not confirmed yet wins over anything a save or a reload (MCP,
// sync) brings back — until it is saved; then the last writer wins.
import { create } from 'zustand';
import { api, errorMessage, toApiError, type Note, type NoteFilter, type NotePatch } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast, toastError } from '@/stores/toasts';
import { displayTitle, safeFileName, sortNotes } from './text';

export const SEARCH_DEBOUNCE_MS = 200;
export const SAVE_DEBOUNCE_MS = 800;

type Status = 'idle' | 'loading' | 'ready' | 'error';
export type NotesView = 'notes' | 'trash';
type Editable = Pick<Note, 'title' | 'body' | 'pinned'>;

export interface NotesState {
  status: Status;
  error: string | null;
  /** Live notes matching the search, in list order (pinned first, then most recently edited). */
  notes: Note[];
  search: string;
  view: NotesView;
  /** The open note (Notes view); kept while you visit other modules. */
  selectedId: string | null;
  /** Latest known copy of it (the search may hide it from the list); null while loading or once gone. */
  selected: Note | null;
  selectedGone: boolean;
  /** Notes with changes the database has not confirmed: 'saving', or 'failed' after an error (kept, retried). */
  saveState: Record<string, 'saving' | 'failed'>;
  /** A new note whose title gets the focus, text selected. */
  focusTitleId: string | null;

  trash: Note[];
  trashStatus: Status;
  trashError: string | null;
  /** The open note in the Trash view. */
  trashSelectedId: string | null;

  load: () => Promise<void>;
  /** Silent reload (data-changed): no loading flash, text being edited stays. */
  reload: () => Promise<void>;
  /** Another database is now active: forget everything at once (the module loads again when shown). */
  resetForProfile: () => void;
  reloadList: () => Promise<void>;
  setSearch: (text: string) => void;
  clearSearch: () => void;
  setView: (view: NotesView) => void;
  select: (id: string | null) => void;
  selectTrash: (id: string | null) => void;
  titleFocused: () => void;

  createNote: () => Promise<Note | null>;
  /** Text typed in the body: shown at once, saved after a pause. */
  editBody: (id: string, body: string) => void;
  /** Save the body now (editing ended). */
  commitBody: (id: string, body: string) => Promise<void>;
  renameNote: (id: string, title: string) => Promise<void>;
  setPinned: (id: string, pinned: boolean) => Promise<void>;
  /** Sends every pending change (or those of one note) and waits for the saves in flight. */
  flush: (id?: string) => Promise<void>;
  deleteNote: (id: string) => Promise<void>;
  exportNote: (id: string) => Promise<void>;
  importFiles: () => Promise<void>;

  loadTrash: () => Promise<void>;
  restoreNote: (id: string, reopen?: boolean) => Promise<void>;
  purgeNote: (id: string) => Promise<void>;
  emptyTrash: () => Promise<void>;
}

const filterOf = (search: string): NoteFilter => (search.trim() ? { text: search.trim() } : {});

let searchTimer: ReturnType<typeof setTimeout> | undefined;
let listRequest = 0;
/** Bumped when the active database changes: answers to requests made before are dropped. */
let epoch = 0;

/** Changes made here that the database has not confirmed yet (they win over loaded copies). */
const local = new Map<string, Partial<Editable>>();
/** The body text of the save in flight per note (a flush doesn't send the same text twice). */
const sentBody = new Map<string, string>();
const saveTimers = new Map<string, ReturnType<typeof setTimeout>>();
/** One chain of saves per note: they reach the database in the order they were made. */
const queues = new Map<string, Promise<void>>();
/** Last save error shown per note (the same error is not toasted on every retry). */
const lastError = new Map<string, string>();

const withLocal = (n: Note): Note => {
  const l = local.get(n.id);
  return l ? { ...n, ...l } : n;
};

function setLocal(id: string, patch: Partial<Editable>) {
  local.set(id, { ...local.get(id), ...patch });
}

/** The database now has `patch`: forget local values it confirms (newer typing stays). */
function confirmLocal(id: string, patch: NotePatch) {
  const l = local.get(id);
  if (!l) return;
  for (const key of Object.keys(patch) as (keyof NotePatch)[]) if (l[key] === patch[key]) delete l[key];
  if (Object.keys(l).length === 0) local.delete(id);
}

function dropLocal(id: string, key: keyof Editable) {
  const l = local.get(id);
  if (!l) return;
  delete l[key];
  if (Object.keys(l).length === 0) local.delete(id);
}

function enqueue(id: string, run: () => Promise<void>): Promise<void> {
  const p = (queues.get(id) ?? Promise.resolve()).then(run).catch(() => {});
  queues.set(id, p);
  void p.then(() => {
    if (queues.get(id) === p) queues.delete(id);
  });
  return p;
}

const baseName = (path: string) => path.split(/[\\/]/).pop() || path;

export const useNotes = create<NotesState>((set, get) => {
  /** Mirror `local` into `saveState` for one note; a new edit turns 'failed' back into 'saving' (it retries). */
  const markSaving = (id: string, edited = false) =>
    set((s) => {
      const current = s.saveState[id];
      const next = !local.has(id) ? undefined : edited ? 'saving' : (current ?? 'saving');
      if (next === current) return {};
      const saveState = { ...s.saveState };
      if (next) saveState[id] = next;
      else delete saveState[id];
      return { saveState };
    });

  /** Put a copy from the database on screen (list and open note), with unconfirmed local changes on top. */
  const apply = (n: Note) =>
    set((s) => {
      const note = withLocal(n);
      const inList = s.notes.some((x) => x.id === n.id);
      return {
        notes: inList ? sortNotes(s.notes.map((x) => (x.id === n.id ? note : x))) : s.notes,
        selected: s.selectedId === n.id ? note : s.selected,
      };
    });

  /** Show a local change at once (list row and open note). */
  const patchShown = (id: string, patch: Partial<Editable>, resort = false) =>
    set((s) => {
      const notes = s.notes.map((x) => (x.id === id ? { ...x, ...patch } : x));
      return {
        notes: resort ? sortNotes(notes) : notes,
        selected: s.selected?.id === id ? { ...s.selected, ...patch } : s.selected,
      };
    });

  const saveFailed = (id: string, e: unknown) => {
    const err = toApiError(e);
    if (err.code === 'not_found') {
      // Deleted for good somewhere else: nothing left to save into.
      local.delete(id);
      sentBody.delete(id);
      markSaving(id);
      if (get().selectedId === id) set({ selected: null, selectedGone: true });
      return;
    }
    set((s) => ({ saveState: { ...s.saveState, [id]: 'failed' } }));
    if (lastError.get(id) !== err.message) {
      lastError.set(id, err.message);
      toastError(S.notes.saveFailed, err);
    }
  };

  /** Send the body typed in note `id`, unless that exact text was already sent. */
  const sendBody = (id: string): Promise<void> => {
    clearTimeout(saveTimers.get(id));
    saveTimers.delete(id);
    const body = local.get(id)?.body;
    if (body === undefined || sentBody.get(id) === body) return queues.get(id) ?? Promise.resolve();
    sentBody.set(id, body);
    const ep = epoch;
    return enqueue(id, async () => {
      try {
        const note = await api.notesUpdate(id, { body });
        if (ep !== epoch) return;
        if (sentBody.get(id) === body) sentBody.delete(id);
        lastError.delete(id);
        confirmLocal(id, { body });
        apply(note);
        markSaving(id);
      } catch (e) {
        if (ep !== epoch) return;
        if (sentBody.get(id) === body) sentBody.delete(id);
        saveFailed(id, e);
      }
    });
  };

  /** Load the open note's own copy when the list doesn't have it (search hides it, or it was trashed elsewhere). */
  const refreshSelected = async () => {
    const id = get().selectedId;
    if (!id || get().notes.some((n) => n.id === id)) return;
    const ep = epoch;
    try {
      const n = await api.notesGet(id);
      if (ep === epoch && get().selectedId === id) set({ selected: n.deleted ? null : withLocal(n), selectedGone: n.deleted });
    } catch (e) {
      if (ep === epoch && get().selectedId === id && toApiError(e).code === 'not_found') set({ selected: null, selectedGone: true });
    }
  };

  return {
    status: 'idle',
    error: null,
    notes: [],
    search: '',
    view: 'notes',
    selectedId: null,
    selected: null,
    selectedGone: false,
    saveState: {},
    focusTitleId: null,
    trash: [],
    trashStatus: 'idle',
    trashError: null,
    trashSelectedId: null,

    load: async () => {
      set({ status: 'loading', error: null });
      const req = ++listRequest;
      const ep = epoch;
      try {
        const notes = await api.notesList(filterOf(get().search));
        if (ep !== epoch) return;
        if (req === listRequest) {
          set((s) => {
            const list = sortNotes(notes.map(withLocal));
            const sel = s.selectedId ? list.find((n) => n.id === s.selectedId) : undefined;
            return { notes: list, status: 'ready', ...(sel && { selected: sel, selectedGone: false }) };
          });
        } else set({ status: 'ready' });
        await refreshSelected();
      } catch (e) {
        if (ep === epoch) set({ status: 'error', error: errorMessage(e) });
      }
    },

    reload: async () => {
      const { status, view, trashStatus } = get();
      if (status === 'idle') return; // never shown: it loads when opened
      if (status !== 'ready') return get().load();
      await get().reloadList();
      await refreshSelected();
      if (view === 'trash' || trashStatus !== 'idle') void get().loadTrash();
    },

    resetForProfile: () => {
      epoch++;
      listRequest++;
      clearTimeout(searchTimer);
      saveTimers.forEach((t) => clearTimeout(t));
      saveTimers.clear();
      // Pending changes belong to the previous database: they must not be written into this one.
      local.clear();
      sentBody.clear();
      queues.clear();
      lastError.clear();
      set(useNotes.getInitialState(), true);
    },

    reloadList: async () => {
      const req = ++listRequest;
      const ep = epoch;
      try {
        const notes = await api.notesList(filterOf(get().search));
        if (ep !== epoch || req !== listRequest) return;
        set((s) => {
          const list = sortNotes(notes.map(withLocal));
          const sel = s.selectedId ? list.find((n) => n.id === s.selectedId) : undefined;
          return { notes: list, ...(sel && { selected: sel, selectedGone: false }) };
        });
      } catch (e) {
        if (ep === epoch && req === listRequest) toastError(S.notes.errorTitle, e);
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

    setView: (view) => {
      if (view === get().view) return;
      void get().flush();
      set({ view });
      if (view === 'trash') void get().loadTrash();
    },

    select: (id) => {
      if (id === get().selectedId) return;
      void get().flush();
      const note = id ? (get().notes.find((n) => n.id === id) ?? null) : null;
      set({ selectedId: id, selected: note, selectedGone: false });
      if (id && !note) void refreshSelected();
    },
    selectTrash: (id) => set({ trashSelectedId: id }),
    titleFocused: () => set({ focusTitleId: null }),

    createNote: async () => {
      void get().flush();
      const ep = epoch;
      try {
        const note = await api.notesCreate({});
        if (ep !== epoch) return null;
        const searching = !!get().search.trim();
        clearTimeout(searchTimer);
        set((s) => ({
          view: 'notes',
          search: '',
          notes: sortNotes([note, ...s.notes.filter((n) => n.id !== note.id)]),
          selectedId: note.id,
          selected: note,
          selectedGone: false,
          focusTitleId: note.id,
        }));
        // The list showed search results: show every note again.
        if (searching) void get().reloadList();
        return note;
      } catch (e) {
        toastError(S.notes.createFailed, e);
        return null;
      }
    },

    editBody: (id, body) => {
      setLocal(id, { body });
      patchShown(id, { body });
      markSaving(id, true);
      clearTimeout(saveTimers.get(id));
      saveTimers.set(
        id,
        setTimeout(() => void sendBody(id), SAVE_DEBOUNCE_MS),
      );
    },

    commitBody: (id, body) => {
      setLocal(id, { body });
      patchShown(id, { body });
      markSaving(id, true);
      return sendBody(id);
    },

    renameNote: async (id, title) => {
      const before = (get().selected?.id === id ? get().selected : get().notes.find((n) => n.id === id))?.title;
      setLocal(id, { title });
      patchShown(id, { title });
      markSaving(id, true);
      const ep = epoch;
      await enqueue(id, async () => {
        try {
          const note = await api.notesUpdate(id, { title });
          if (ep !== epoch) return;
          confirmLocal(id, { title });
          apply(note);
        } catch (e) {
          if (ep !== epoch) return;
          dropLocal(id, 'title');
          if (before !== undefined) patchShown(id, { title: before });
          toastError(S.notes.saveFailed, e);
        }
        markSaving(id);
      });
    },

    setPinned: async (id, pinned) => {
      setLocal(id, { pinned });
      patchShown(id, { pinned }, true);
      markSaving(id, true);
      const ep = epoch;
      await enqueue(id, async () => {
        try {
          const note = await api.notesUpdate(id, { pinned });
          if (ep !== epoch) return;
          confirmLocal(id, { pinned });
          apply(note);
        } catch (e) {
          if (ep !== epoch) return;
          dropLocal(id, 'pinned');
          patchShown(id, { pinned: !pinned }, true);
          toastError(S.notes.saveFailed, e);
        }
        markSaving(id);
      });
    },

    flush: async (id) => {
      const ids = id ? [id] : [...new Set([...local.keys(), ...saveTimers.keys()])];
      await Promise.all(ids.map((n) => sendBody(n)));
      await Promise.all(id ? [queues.get(id)] : [...queues.values()]);
    },

    deleteNote: async (id) => {
      await get().flush(id);
      const ep = epoch;
      try {
        const note = await api.notesDelete(id);
        if (ep !== epoch) return;
        local.delete(id);
        sentBody.delete(id);
        markSaving(id);
        set((s) => {
          const i = s.notes.findIndex((n) => n.id === id);
          const notes = s.notes.filter((n) => n.id !== id);
          // The open note goes: open its neighbour, like closing a page in a notebook shows the next one.
          const next = s.selectedId === id && i >= 0 ? (notes[Math.min(i, notes.length - 1)] ?? null) : null;
          return {
            notes,
            ...(s.selectedId === id && { selectedId: next?.id ?? null, selected: next, selectedGone: false }),
            ...(s.trashStatus !== 'idle' && { trash: [note, ...s.trash.filter((t) => t.id !== id)] }),
          };
        });
        toast({
          title: S.notes.movedToTrash(displayTitle(note.title)),
          action: { label: S.notes.undo, onClick: () => void get().restoreNote(id, true) },
        });
      } catch (e) {
        toastError(S.notes.deleteFailed, e);
      }
    },

    exportNote: async (id) => {
      await get().flush(id);
      const s = get();
      const note = s.selected?.id === id ? s.selected : s.notes.find((n) => n.id === id);
      try {
        const path = await api.pickSavePath(`${safeFileName(note?.title ?? '')}.md`);
        if (!path) return; // cancelled
        await api.notesExport(id, path);
        toast({ title: S.notes.exported(baseName(path)) });
      } catch (e) {
        toastError(S.notes.exportFailed, e);
      }
    },

    importFiles: async () => {
      const ep = epoch;
      try {
        const paths = await api.pickMarkdownFiles();
        if (paths.length === 0) return; // cancelled
        const imported = await api.notesImport(paths);
        if (ep !== epoch) return;
        clearTimeout(searchTimer);
        set({ search: '', view: 'notes' });
        await get().reloadList();
        if (imported[0]) get().select(imported[0].id);
        toast({ title: S.notes.imported(imported.length) });
      } catch (e) {
        toastError(S.notes.importFailed, e);
      }
    },

    loadTrash: async () => {
      set({ trashStatus: get().trashStatus === 'ready' ? 'ready' : 'loading', trashError: null });
      const ep = epoch;
      try {
        const trash = await api.notesListTrash();
        if (ep !== epoch) return;
        set((s) => ({
          trash,
          trashStatus: 'ready',
          trashSelectedId: s.trashSelectedId && trash.some((t) => t.id === s.trashSelectedId) ? s.trashSelectedId : null,
        }));
      } catch (e) {
        if (ep === epoch) set({ trashStatus: 'error', trashError: errorMessage(e) });
      }
    },

    restoreNote: async (id, reopen = false) => {
      const ep = epoch;
      try {
        const note = await api.notesRestore(id);
        if (ep !== epoch) return;
        set((s) => ({
          trash: s.trash.filter((t) => t.id !== id),
          trashSelectedId: s.trashSelectedId === id ? null : s.trashSelectedId,
        }));
        await get().reloadList();
        const open = () => {
          get().setView('notes');
          get().select(id);
        };
        if (reopen) open();
        else toast({ title: S.notes.restored(displayTitle(note.title)), action: { label: S.notes.open, onClick: open } });
      } catch (e) {
        toastError(S.notes.saveFailed, e);
      }
    },

    purgeNote: async (id) => {
      try {
        await api.notesPurge(id);
        set((s) => ({
          trash: s.trash.filter((t) => t.id !== id),
          trashSelectedId: s.trashSelectedId === id ? null : s.trashSelectedId,
        }));
      } catch (e) {
        toastError(S.notes.deleteFailed, e);
      }
    },

    emptyTrash: async () => {
      try {
        const n = await api.notesEmptyTrash();
        set({ trash: [], trashSelectedId: null });
        toast({ title: S.notes.emptied(n) });
      } catch (e) {
        toastError(S.notes.deleteFailed, e);
      }
    },
  };
});
