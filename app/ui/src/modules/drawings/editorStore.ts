// The open drawing (Zustand): its elements, the tool, the selection, undo / redo and the writes (DECISIONS D104).
//
// Every change is shown at once and written in the background through one queue per drawing: elements are sent
// whole, newest copy per id, and erasing is writing the element with `deleted: true` (so undo is an ordinary write,
// and an element erased before its first write never needs it). While a write is in flight or a gesture (a drag, a
// stroke) is changing an element, a reload (MCP, sync: `workdesk://data-changed`) keeps the local copy of it.
import { create } from 'zustand';
import { api, errorMessage, toApiError, type Drawing, type DrawingElement, type ElementInput } from '@/lib/api';
import { S } from '@/lib/strings';
import { toastError } from '@/stores/toasts';
import { bindingOf, boundTo, DEFAULT_STYLE, toInput, type ShapeName, type Style } from './model';
import { between } from './sortkey';

export type Tool = 'hand' | 'select' | 'shape' | 'arrow' | 'line' | 'pen' | 'highlighter' | 'text' | 'eraser';

export interface View {
  /** Screen offset of the drawing's origin, px. */
  x: number;
  y: number;
  zoom: number;
}

export const MIN_ZOOM = 0.1;
export const MAX_ZOOM = 8;
export const GRID = 20;

/** One undoable step: each element touched, before and after (null = not there / erased). */
interface Step {
  before: Map<string, DrawingElement | null>;
  after: Map<string, DrawingElement | null>;
}

type Status = 'idle' | 'loading' | 'ready' | 'error' | 'gone';

export interface EditorState {
  drawingId: string | null;
  status: Status;
  error: string | null;
  /** Live elements by id. */
  elements: Record<string, DrawingElement>;
  tool: Tool;
  /** The outline the shape tool draws. */
  shape: ShapeName;
  /** Keep the tool after drawing (Excalidraw's lock); otherwise it goes back to Select. */
  toolLocked: boolean;
  /** The style new elements get (the properties panel edits it when nothing is selected). */
  current: Style;
  selection: string[];
  /** The element whose text is being typed in place. */
  editingId: string | null;
  /** It is a new text element, shown but not written yet: left empty, it is dropped. */
  editingNew: boolean;
  view: View;
  /** Snap to the 20px dot grid. */
  grid: boolean;
  canUndo: boolean;
  canRedo: boolean;
  /** Writes waiting or failing. */
  saving: 'idle' | 'saving' | 'failed';

  open: (id: string, size?: { w: number; h: number }) => Promise<void>;
  close: () => void;
  /** Reload after another process wrote (MCP, sync); keeps what this window has not written yet. */
  refresh: () => Promise<void>;
  setTool: (tool: Tool, shape?: ShapeName) => void;
  setToolLocked: (locked: boolean) => void;
  setView: (view: View) => void;
  setGrid: (grid: boolean) => void;
  select: (ids: string[]) => void;
  startEditing: (id: string | null, isNew?: boolean) => void;
  /** Shows elements changed by a gesture in progress, without writing them. */
  live: (elements: DrawingElement[]) => void;
  /**
   * Writes a change: elements to put (created or changed) and ids to erase. Erasing also erases the connectors bound to
   * what is erased (D105). `before` gives the state before a gesture that already showed its changes with `live`.
   */
  commit: (put: DrawingElement[], erase?: string[], before?: Map<string, DrawingElement | null>) => void;
  /** Ends a gesture without writing: what `live` showed goes back. */
  cancelLive: (before: Map<string, DrawingElement | null>) => void;
  undo: () => void;
  redo: () => void;
  /** Changes the style of the selection (and of what is drawn next). */
  setStyle: (patch: Partial<Style>) => void;
  /** Sends every waiting write and waits for it. */
  flush: () => Promise<void>;
}

const STYLE_KEY = 'workdesk.drawings.style';
const viewKey = (id: string) => `workdesk.drawings.view.${id}`;

function readJson<T>(key: string): T | null {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

function writeJson(key: string, value: unknown) {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Not kept: it still applies until the app closes.
  }
}

const initialStyle = (): Style => ({ ...DEFAULT_STYLE, ...(readJson<Partial<Style>>(STYLE_KEY) ?? {}) });

// The write queue: per drawing, the newest copy of each element waiting to be written.
const queue = new Map<string, Map<string, ElementInput>>();
const inFlight = new Set<string>();
let running: Promise<void> | null = null;
/** Elements a gesture is changing right now (a reload keeps them). */
const gesture = new Set<string>();
/** Listeners told when a write changed a drawing (the list shows the new date and count). */
const written = new Set<(d: Drawing) => void>();
/** Bumped when another drawing opens: answers to older requests are dropped. */
let epoch = 0;

export function onDrawingWritten(f: (d: Drawing) => void) {
  written.add(f);
  return () => written.delete(f);
}

let undoStack: Step[] = [];
let redoStack: Step[] = [];

export const useEditor = create<EditorState>((set, get) => {
  const enqueue = (els: DrawingElement[]) => {
    const id = get().drawingId;
    if (!id || els.length === 0) return;
    let q = queue.get(id);
    if (!q) queue.set(id, (q = new Map()));
    for (const el of els) q.set(el.id, toInput(el));
    set({ saving: 'saving' });
    if (!running) running = drain();
  };

  async function drain() {
    let failures = 0;
    while (queue.size > 0) {
      const [drawingId, q] = queue.entries().next().value as [string, Map<string, ElementInput>];
      queue.delete(drawingId);
      const upserts = [...q.values()];
      for (const u of upserts) inFlight.add(u.id);
      try {
        const res = await api.drawingsApply(drawingId, { upserts, erase: [] });
        failures = 0;
        for (const f of written) f(res.drawing);
      } catch (e) {
        const err = toApiError(e);
        failures += 1;
        // Put them back unless a newer copy was queued meanwhile, and retry a few times (the database may be busy).
        const retry = err.code !== 'invalid' && err.code !== 'not_found' && failures < 3;
        if (retry) {
          const again = queue.get(drawingId) ?? new Map<string, ElementInput>();
          for (const u of upserts) if (!again.has(u.id)) again.set(u.id, u);
          queue.set(drawingId, again);
          await new Promise((r) => setTimeout(r, 1000 * failures));
        } else {
          toastError(S.drawings.saveFailed, e);
          if (get().drawingId === drawingId) {
            set({ saving: 'failed', error: errorMessage(e) });
            // What the database has is the truth now: show it.
            queue.delete(drawingId);
            for (const u of upserts) inFlight.delete(u.id);
            void get().refresh();
          }
        }
      } finally {
        for (const u of upserts) inFlight.delete(u.id);
      }
    }
    running = null;
    if (get().saving === 'saving') set({ saving: 'idle' });
  }

  /** Puts a set of before/after copies into the elements and the queue. */
  const applyMap = (m: Map<string, DrawingElement | null>, from: Map<string, DrawingElement | null>) => {
    const elements = { ...get().elements };
    const writes: DrawingElement[] = [];
    for (const [id, el] of m) {
      if (el) {
        const live = { ...el, deleted: false };
        elements[id] = live;
        writes.push(live);
      } else {
        const prev = elements[id] ?? from.get(id);
        delete elements[id];
        if (prev) writes.push({ ...prev, deleted: true });
      }
    }
    const selection = get().selection.filter((id) => elements[id]);
    set({ elements, selection, canUndo: undoStack.length > 0, canRedo: redoStack.length > 0 });
    enqueue(writes);
  };

  return {
    drawingId: null,
    status: 'idle',
    error: null,
    elements: {},
    tool: 'select',
    shape: 'rect',
    toolLocked: false,
    current: initialStyle(),
    selection: [],
    editingId: null,
    editingNew: false,
    view: { x: 0, y: 0, zoom: 1 },
    grid: false,
    canUndo: false,
    canRedo: false,
    saving: 'idle',

    open: async (id, size) => {
      const ep = ++epoch;
      undoStack = [];
      redoStack = [];
      gesture.clear();
      set({ drawingId: id, status: 'loading', error: null, elements: {}, selection: [], editingId: null, canUndo: false, canRedo: false });
      try {
        const content = await api.drawingsOpen(id);
        if (ep !== epoch) return;
        if (content.drawing.deleted) {
          set({ status: 'gone' });
          return;
        }
        const elements: Record<string, DrawingElement> = {};
        for (const el of content.elements) if (!el.deleted) elements[el.id] = el;
        const saved = readJson<View>(viewKey(id));
        const view = saved && Number.isFinite(saved.zoom) && saved.zoom > 0 ? saved : fitView(Object.values(elements), size);
        set({ status: 'ready', elements, view });
      } catch (e) {
        if (ep !== epoch) return;
        const err = toApiError(e);
        set(err.code === 'not_found' ? { status: 'gone' } : { status: 'error', error: errorMessage(e) });
      }
    },

    close: () => {
      epoch++;
      undoStack = [];
      redoStack = [];
      gesture.clear();
      set({ drawingId: null, status: 'idle', elements: {}, selection: [], editingId: null, canUndo: false, canRedo: false });
    },

    refresh: async () => {
      const id = get().drawingId;
      if (!id || (get().status !== 'ready' && get().status !== 'gone')) return;
      const ep = epoch;
      try {
        const content = await api.drawingsGet(id);
        if (ep !== epoch || get().drawingId !== id) return;
        if (content.drawing.deleted) {
          set({ status: 'gone' });
          return;
        }
        const keep = new Set<string>([...inFlight, ...gesture, ...(queue.get(id)?.keys() ?? [])]);
        const local = get().elements;
        const elements: Record<string, DrawingElement> = {};
        for (const el of content.elements) {
          if (keep.has(el.id)) continue;
          if (!el.deleted) elements[el.id] = el;
        }
        for (const k of keep) if (local[k]) elements[k] = local[k];
        const selection = get().selection.filter((s) => elements[s]);
        set({ status: 'ready', elements, selection, editingId: get().editingId && elements[get().editingId!] ? get().editingId : null });
      } catch (e) {
        if (ep !== epoch) return;
        if (toApiError(e).code === 'not_found') set({ status: 'gone' });
      }
    },

    setTool: (tool, shape) => {
      set({ tool, ...(shape ? { shape } : {}), ...(tool !== 'select' ? { selection: [] } : {}), editingId: null });
    },
    setToolLocked: (toolLocked) => set({ toolLocked }),
    setView: (view) => {
      set({ view });
      const id = get().drawingId;
      if (id) writeJson(viewKey(id), view);
    },
    setGrid: (grid) => set({ grid }),
    select: (ids) => set({ selection: ids.filter((id) => get().elements[id]) }),
    startEditing: (editingId, isNew = false) => set({ editingId, editingNew: editingId !== null && isNew }),

    live: (els) => {
      const elements = { ...get().elements };
      for (const el of els) {
        gesture.add(el.id);
        elements[el.id] = el;
      }
      set({ elements });
    },

    cancelLive: (before) => {
      const elements = { ...get().elements };
      for (const [id, el] of before) {
        gesture.delete(id);
        if (el) elements[id] = el;
        else delete elements[id];
      }
      set({ elements });
    },

    commit: (put, erase = [], before) => {
      const cur = get().elements;
      const eraseSet = new Set(erase);
      // Connectors bound to an erased element go with it (D105), in the same undo step.
      if (eraseSet.size > 0) {
        for (const el of Object.values(cur)) {
          if (el.kind !== 'connector' || eraseSet.has(el.id)) continue;
          const b = bindingOf(el);
          const a = boundTo(b.from);
          const z = boundTo(b.to);
          if ((a && eraseSet.has(a)) || (z && eraseSet.has(z))) eraseSet.add(el.id);
        }
      }
      const step: Step = { before: new Map(), after: new Map() };
      for (const el of put) {
        step.before.set(el.id, before?.has(el.id) ? before.get(el.id)! : (cur[el.id] ?? null));
        step.after.set(el.id, { ...el, deleted: false });
      }
      for (const id of eraseSet) {
        const prev = before?.has(id) ? before.get(id)! : (cur[id] ?? null);
        if (!prev && !cur[id]) continue;
        step.before.set(id, prev);
        step.after.set(id, null);
      }
      for (const id of before?.keys() ?? []) gesture.delete(id);
      for (const el of put) gesture.delete(el.id);
      // A gesture that changed nothing (a click without a move) leaves no undo step.
      const changed = [...step.after].some(([id, el]) => {
        const b = step.before.get(id) ?? null;
        return el === null ? b !== null : !b || JSON.stringify(toInput({ ...b, deleted: false })) !== JSON.stringify(toInput(el));
      });
      if (!changed) {
        if (before) get().cancelLive(before);
        return;
      }
      undoStack.push(step);
      if (undoStack.length > 200) undoStack.shift();
      redoStack = [];
      applyMap(step.after, step.before);
    },

    undo: () => {
      const step = undoStack.pop();
      if (!step) return;
      redoStack.push(step);
      set({ editingId: null });
      applyMap(step.before, step.after);
    },

    redo: () => {
      const step = redoStack.pop();
      if (!step) return;
      undoStack.push(step);
      set({ editingId: null });
      applyMap(step.after, step.before);
    },

    setStyle: (patch) => {
      // A seed belongs to one element; what is drawn next gets its own.
      const current = { ...get().current, ...patch, seed: DEFAULT_STYLE.seed };
      set({ current });
      writeJson(STYLE_KEY, { ...current, seed: undefined });
      const sel = get().selection.map((id) => get().elements[id]).filter(Boolean);
      if (sel.length === 0) return;
      get().commit(sel.map((el) => ({ ...el, style: { ...el.style, ...patch } })));
    },

    flush: async () => {
      while (running) await running;
    },
  };
});

/** The key that puts a new element on top of everything. */
export function topKey(elements: Record<string, DrawingElement>): string {
  let max: string | null = null;
  for (const el of Object.values(elements)) if (max === null || el.sortKey > max) max = el.sortKey;
  return between(max, null);
}

/** Elements bottom first: highlighter strokes under everything (a swash behind the words, D108), then by key. */
export function stacked(elements: Record<string, DrawingElement>): DrawingElement[] {
  return Object.values(elements).sort((a, b) => {
    const ha = a.kind === 'stroke' && a.shape === 'highlighter' ? 0 : 1;
    const hb = b.kind === 'stroke' && b.shape === 'highlighter' ? 0 : 1;
    if (ha !== hb) return ha - hb;
    return a.sortKey < b.sortKey ? -1 : a.sortKey > b.sortKey ? 1 : a.id < b.id ? -1 : 1;
  });
}

/** A view that shows every element (or the origin), for a viewport of `size`. */
export function fitView(elements: DrawingElement[], size?: { w: number; h: number }): View {
  const w = size?.w ?? 1000;
  const h = size?.h ?? 700;
  const boxes = elements
    .map((el) => {
      if (el.kind === 'shape' || el.kind === 'text') {
        const g = el.geometry as Record<string, number>;
        return { x: g.x ?? 0, y: g.y ?? 0, w: g.w ?? 0, h: g.h ?? 0 };
      }
      const pts = (el.geometry.points as number[][] | undefined) ?? [];
      if (pts.length === 0) return null;
      const xs = pts.map((p) => p[0]);
      const ys = pts.map((p) => p[1]);
      return { x: Math.min(...xs), y: Math.min(...ys), w: Math.max(...xs) - Math.min(...xs), h: Math.max(...ys) - Math.min(...ys) };
    })
    .filter((b): b is { x: number; y: number; w: number; h: number } => b !== null);
  if (boxes.length === 0) return { x: w / 2 - 200, y: h / 3, zoom: 1 };
  const x1 = Math.min(...boxes.map((b) => b.x));
  const y1 = Math.min(...boxes.map((b) => b.y));
  const x2 = Math.max(...boxes.map((b) => b.x + b.w));
  const y2 = Math.max(...boxes.map((b) => b.y + b.h));
  const pad = 80;
  const zoom = Math.min(1, Math.max(MIN_ZOOM, Math.min((w - 2 * pad) / Math.max(1, x2 - x1), (h - 2 * pad) / Math.max(1, y2 - y1))));
  return { x: w / 2 - ((x1 + x2) / 2) * zoom, y: h / 2 - ((y1 + y2) / 2) * zoom, zoom };
}

/** Test hook: forget the module-level queue and history. */
export function resetEditorForTests() {
  queue.clear();
  inFlight.clear();
  gesture.clear();
  undoStack = [];
  redoStack = [];
  running = null;
  epoch++;
}
