// Editing commands that work on the selection: erase, duplicate, copy / paste (also between drawings), nudge, layers.
// Each is one undo step through `useEditor.commit`.
import { bindingOf, boundTo, newId, newSeed, pointsOf, type DrawingElement, type End } from './model';
import { keysAfter, keysBefore, between } from './sortkey';
import { stacked, useEditor } from './editorStore';

const MARKER = 'workdesk/drawing-elements';
/** What was copied last in this window (the system clipboard may be unavailable). */
let copied: DrawingElement[] = [];

const selected = () => {
  const { selection, elements } = useEditor.getState();
  return selection.map((id) => elements[id]).filter((e): e is DrawingElement => !!e);
};

/** The selection plus the connectors whose both ends are in it (they belong to what is copied or moved). */
export function withInnerConnectors(els: DrawingElement[], all: Record<string, DrawingElement>): DrawingElement[] {
  const ids = new Set(els.map((e) => e.id));
  const out = [...els];
  for (const el of Object.values(all)) {
    if (el.kind !== 'connector' || ids.has(el.id)) continue;
    const b = bindingOf(el);
    const a = boundTo(b.from);
    const z = boundTo(b.to);
    if (a && z && ids.has(a) && ids.has(z)) {
      out.push(el);
      ids.add(el.id);
    }
  }
  return out;
}

export function eraseSelection() {
  const ids = useEditor.getState().selection;
  if (ids.length === 0) return;
  useEditor.getState().commit([], ids);
  useEditor.getState().select([]);
}

/** Moves an element by (dx, dy): shapes and text by their box, strokes and connectors by their points (a bound end moves with its shape). */
export function translated(el: DrawingElement, dx: number, dy: number): DrawingElement {
  if (el.kind === 'shape' || el.kind === 'text') {
    const g = el.geometry as Record<string, number>;
    return { ...el, geometry: { ...el.geometry, x: (g.x ?? 0) + dx, y: (g.y ?? 0) + dy } };
  }
  const points = pointsOf(el).map(([x, y, p]) => (el.kind === 'stroke' ? [x + dx, y + dy, p] : [x + dx, y + dy]));
  if (el.kind === 'connector') {
    const b = bindingOf(el);
    const move = (end: End): End => ('point' in end ? { point: [end.point[0] + dx, end.point[1] + dy] } : end);
    return { ...el, geometry: { ...el.geometry, points }, binding: { ...el.binding, from: move(b.from), to: move(b.to) } };
  }
  return { ...el, geometry: { ...el.geometry, points } };
}

/** Copies of `els` with new ids, seeds and keys on top, moved by (dx, dy); connectors are rebound to the copies. */
export function cloneElements(els: DrawingElement[], dx: number, dy: number): DrawingElement[] {
  const { elements } = useEditor.getState();
  const ids = new Map(els.map((e) => [e.id, newId()]));
  const keys = keysAfter(maxKey(elements), els.length);
  const ordered = [...els].sort((a, b) => (a.sortKey < b.sortKey ? -1 : 1));
  return ordered.map((el, i) => {
    const moved = translated(el, dx, dy);
    const copy: DrawingElement = {
      ...moved,
      id: ids.get(el.id)!,
      sortKey: keys[i],
      groupId: '',
      style: { ...el.style, seed: newSeed() },
      deleted: false,
    };
    if (el.kind === 'connector') {
      const b = bindingOf(moved);
      const rebind = (end: End): End => {
        const target = boundTo(end);
        if (target === null) return end;
        const mapped = ids.get(target);
        if (mapped) return { element: mapped, side: 'side' in end ? end.side : 'auto' };
        // Bound to something not copied: the copy's end stays where it was drawn.
        const pts = pointsOf(moved);
        const p = end === b.from ? pts[0] : pts[pts.length - 1];
        return { point: p ? [p[0], p[1]] : [0, 0] };
      };
      copy.binding = { ...moved.binding, from: rebind(b.from), to: rebind(b.to) };
    }
    return copy;
  });
}

function maxKey(elements: Record<string, DrawingElement>): string | null {
  let max: string | null = null;
  for (const el of Object.values(elements)) if (max === null || el.sortKey > max) max = el.sortKey;
  return max;
}

export function duplicateSelection() {
  const { elements } = useEditor.getState();
  const els = withInnerConnectors(selected(), elements);
  if (els.length === 0) return;
  const copies = cloneElements(els, 20, 20);
  useEditor.getState().commit(copies);
  useEditor.getState().select(copies.filter((c) => c.kind !== 'connector' || els.length === 1).map((c) => c.id));
}

export async function copySelection(cut = false) {
  const { elements } = useEditor.getState();
  const els = withInnerConnectors(selected(), elements);
  if (els.length === 0) return;
  copied = els;
  try {
    await navigator.clipboard.writeText(JSON.stringify({ [MARKER]: 1, elements: els }));
  } catch {
    // The system clipboard is not available here: pasting in this window still works.
  }
  if (cut) eraseSelection();
}

/** Pastes what was copied, offset so it doesn't hide the original (or centred on `at`). */
export async function paste(at?: { x: number; y: number }) {
  let els = copied;
  try {
    const text = await navigator.clipboard.readText();
    const data = JSON.parse(text) as Record<string, unknown>;
    if (data[MARKER] === 1 && Array.isArray(data.elements)) els = data.elements as DrawingElement[];
  } catch {
    // Not ours, or no access: what was copied in this window.
  }
  if (els.length === 0) return;
  let dx = 20;
  let dy = 20;
  if (at) {
    const xs: number[] = [];
    const ys: number[] = [];
    for (const el of els) {
      if (el.kind === 'shape' || el.kind === 'text') {
        const g = el.geometry as Record<string, number>;
        xs.push(g.x ?? 0, (g.x ?? 0) + (g.w ?? 0));
        ys.push(g.y ?? 0, (g.y ?? 0) + (g.h ?? 0));
      } else {
        for (const [x, y] of pointsOf(el)) {
          xs.push(x);
          ys.push(y);
        }
      }
    }
    if (xs.length) {
      dx = at.x - (Math.min(...xs) + Math.max(...xs)) / 2;
      dy = at.y - (Math.min(...ys) + Math.max(...ys)) / 2;
    }
  }
  const copies = cloneElements(els, dx, dy);
  useEditor.getState().commit(copies);
  useEditor.getState().select(copies.map((c) => c.id));
}

export function selectAll() {
  useEditor.getState().select(Object.keys(useEditor.getState().elements));
}

export function nudge(dx: number, dy: number) {
  const els = selected();
  if (els.length === 0) return;
  useEditor.getState().commit(els.map((el) => translated(el, dx, dy)));
}

/** Moves the selection in the stacking order: to the front / back, or one step past its neighbour. */
export function restack(how: 'front' | 'back' | 'forward' | 'backward') {
  const { elements } = useEditor.getState();
  const sel = new Set(useEditor.getState().selection);
  if (sel.size === 0) return;
  const order = stacked(elements);
  const mine = order.filter((e) => sel.has(e.id));
  const others = order.filter((e) => !sel.has(e.id));
  let keys: string[];
  if (how === 'front') keys = keysAfter(others.length ? others[others.length - 1].sortKey : null, mine.length);
  else if (how === 'back') keys = keysBefore(others.length ? others[0].sortKey : null, mine.length);
  else {
    // Past the nearest other element above (or below) the selection's top (or bottom).
    if (how === 'forward') {
      const top = mine[mine.length - 1].sortKey;
      const i = others.findIndex((e) => e.sortKey > top);
      if (i < 0) return;
      const lo = others[i].sortKey;
      const hi = others[i + 1]?.sortKey ?? null;
      keys = [];
      let prev = lo;
      for (let n = 0; n < mine.length; n++) keys.push((prev = between(prev, hi)));
    } else {
      const bottom = mine[0].sortKey;
      const below = others.filter((e) => e.sortKey < bottom);
      if (below.length === 0) return;
      const hi = below[below.length - 1].sortKey;
      const lo = below[below.length - 2]?.sortKey ?? null;
      keys = [];
      let prev = lo;
      for (let n = 0; n < mine.length; n++) keys.push((prev = between(prev, hi)));
    }
  }
  useEditor.getState().commit(mine.map((el, i) => ({ ...el, sortKey: keys[i] })));
}
