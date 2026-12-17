// The drawing sheet: an infinite SVG page you pan and zoom, and every pointer gesture of the tools (DECISIONS D103).
// Gestures show their changes at once (`live`) and are written once, when they end (`commit`), as one undo step.
import { useCallback, useEffect, useId, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { GRID, MAX_ZOOM, MIN_ZOOM, stacked, topKey, useEditor, type View } from '../editorStore';
import { ElementView } from '../render';
import { aim, connectorPath } from '../routing';
import { bindTarget, textTarget, topHit } from '../hit';
import { center, contains, elementBox, inflate, inside, pointsBox, rectUnion, round1, snap, spanRect, strokeToStore } from '../geometry';
import { boxOf, bindingOf, newId, newSeed, pointsOf, type DrawingElement, type End, type Point, type Rect, type Side } from '../model';
import { sidePoint } from '../shapes';
import { copySelection, duplicateSelection, eraseSelection, nudge, paste, restack, selectAll, translated, withInnerConnectors } from '../actions';
import { layoutText } from '../textLayout';
import { TextEditor } from './TextEditor';

type Handle = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';
const HANDLES: Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
const SIDES: Exclude<Side, 'auto'>[] = ['n', 'e', 's', 'w'];

type Gesture =
  | { kind: 'pan'; sx: number; sy: number; view: View }
  | { kind: 'marquee'; start: Point; base: string[] }
  | {
      kind: 'move';
      start: Point;
      originals: DrawingElement[];
      before: Map<string, DrawingElement | null>;
      moved: boolean;
      /** A click (no drag) on one of several selected elements selects just it. */
      clickedId: string | null;
      /** Pressed inside the selection's frame but on none of its elements: a click clears the selection. */
      clearOnClick?: boolean;
    }
  | { kind: 'resize'; handle: Handle; original: DrawingElement; before: Map<string, DrawingElement | null> }
  | { kind: 'create'; start: Point; el: DrawingElement }
  | { kind: 'connector'; start: Point; el: DrawingElement }
  | { kind: 'endpoint'; which: 'from' | 'to'; original: DrawingElement; before: Map<string, DrawingElement | null> }
  | { kind: 'stroke'; el: DrawingElement; points: number[][] }
  | { kind: 'erase'; hits: Set<string>; last: Point }
  | { kind: 'text'; at: Point };

/** A freehand point as it is stored: one decimal, the pressure in hundredths (0.5 when the device gives none). */
const strokePoint = (p: Point, pressure: number): number[] => [round1(p.x), round1(p.y), Math.round((pressure || 0.5) * 100) / 100];

const isEditable = (t: EventTarget | null) =>
  t instanceof HTMLElement && (t.isContentEditable || t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT');

/** Resizes a box by one of its handles; `keep` keeps its proportions. */
export function resizeBox(r: Rect, handle: Handle, p: Point, keep: boolean): Rect {
  let x1 = r.x;
  let y1 = r.y;
  let x2 = r.x + r.w;
  let y2 = r.y + r.h;
  if (handle.includes('w')) x1 = p.x;
  if (handle.includes('e')) x2 = p.x;
  if (handle.includes('n')) y1 = p.y;
  if (handle.includes('s')) y2 = p.y;
  if (keep && handle.length === 2 && r.w > 0 && r.h > 0) {
    const scale = Math.max(Math.abs(x2 - x1) / r.w, Math.abs(y2 - y1) / r.h);
    const w = r.w * scale;
    const h = r.h * scale;
    if (handle.includes('w')) x1 = x2 - w;
    else x2 = x1 + w;
    if (handle.includes('n')) y1 = y2 - h;
    else y2 = y1 + h;
  }
  const out = spanRect({ x: x1, y: y1 }, { x: x2, y: y2 });
  return { ...out, w: Math.max(4, out.w), h: Math.max(4, out.h) };
}

function handlePoint(r: Rect, h: Handle): Point {
  const x = h.includes('w') ? r.x : h.includes('e') ? r.x + r.w : r.x + r.w / 2;
  const y = h.includes('n') ? r.y : h.includes('s') ? r.y + r.h : r.y + r.h / 2;
  return { x, y };
}

const CURSOR: Record<Handle, string> = {
  n: 'ns-resize',
  s: 'ns-resize',
  e: 'ew-resize',
  w: 'ew-resize',
  ne: 'nesw-resize',
  sw: 'nesw-resize',
  nw: 'nwse-resize',
  se: 'nwse-resize',
};

export function Canvas({ background }: { background: 'dots' | 'blank' }) {
  const patternId = useId();
  const boxRef = useRef<HTMLDivElement>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const elements = useEditor((s) => s.elements);
  const view = useEditor((s) => s.view);
  const tool = useEditor((s) => s.tool);
  const selection = useEditor((s) => s.selection);
  const editingId = useEditor((s) => s.editingId);
  const [draft, setDraft] = useState<DrawingElement | null>(null);
  const [marquee, setMarquee] = useState<Rect | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  const [erasing, setErasing] = useState<Set<string>>(new Set());
  const [spaceHeld, setSpaceHeld] = useState(false);
  const [panning, setPanning] = useState(false);
  const gesture = useRef<Gesture | null>(null);
  const lastPen = useRef(0);
  const pointer = useRef<Point>({ x: 0, y: 0 });

  const ordered = useMemo(() => stacked(elements), [elements]);
  const paths = useMemo(() => {
    const m = new Map<string, Point[] | null>();
    const lookup = (id: string) => elements[id] ?? (draft?.id === id ? draft : undefined);
    for (const el of ordered) if (el.kind === 'connector') m.set(el.id, connectorPath(el, lookup));
    if (draft?.kind === 'connector') m.set(draft.id, connectorPath(draft, lookup));
    return m;
  }, [elements, ordered, draft]);

  const toWorld = useCallback((clientX: number, clientY: number): Point => {
    const r = svgRef.current?.getBoundingClientRect();
    const v = useEditor.getState().view;
    return { x: (clientX - (r?.left ?? 0) - v.x) / v.zoom, y: (clientY - (r?.top ?? 0) - v.y) / v.zoom };
  }, []);

  const snapPoint = (p: Point): Point => (useEditor.getState().grid ? { x: snap(p.x, GRID), y: snap(p.y, GRID) } : p);

  /** Zooms to `zoom` keeping the drawing point under the screen point (sx, sy) in place. */
  const zoomAt = useCallback((zoom: number, sx: number, sy: number) => {
    const v = useEditor.getState().view;
    const z = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
    useEditor.getState().setView({ zoom: z, x: sx - ((sx - v.x) / v.zoom) * z, y: sy - ((sy - v.y) / v.zoom) * z });
  }, []);

  // Wheel: pan; with Ctrl / ⌘ (or a trackpad pinch) zoom at the pointer. Not passive, so the page doesn't scroll.
  useEffect(() => {
    const svg = svgRef.current;
    if (!svg) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const v = useEditor.getState().view;
      if (e.ctrlKey || e.metaKey) {
        const r = svg.getBoundingClientRect();
        zoomAt(v.zoom * Math.exp(-e.deltaY * 0.0025), e.clientX - r.left, e.clientY - r.top);
      } else {
        const dx = e.shiftKey && e.deltaX === 0 ? e.deltaY : e.deltaX;
        const dy = e.shiftKey && e.deltaX === 0 ? 0 : e.deltaY;
        useEditor.getState().setView({ ...v, x: v.x - dx, y: v.y - dy });
      }
    };
    svg.addEventListener('wheel', onWheel, { passive: false });
    return () => svg.removeEventListener('wheel', onWheel);
  }, [zoomAt]);

  const selectedEls = useMemo(() => selection.map((id) => elements[id]).filter((e): e is DrawingElement => !!e), [selection, elements]);
  const single = selectedEls.length === 1 ? selectedEls[0] : null;
  const resizable = single && (single.kind === 'shape') ? single : null;
  const endpointsOf = single && single.kind === 'connector' ? paths.get(single.id) : null;

  const boxOfEl = useCallback(
    (el: DrawingElement): Rect | null => {
      if (el.kind !== 'connector') return elementBox(el);
      const p = paths.get(el.id);
      return p ? pointsBox(p.map((q) => [q.x, q.y])) : null;
    },
    [paths],
  );
  const selectionBox = useMemo(() => rectUnion(selectedEls.map(boxOfEl).filter((r): r is Rect => !!r)), [selectedEls, boxOfEl]);

  // ——— Keyboard ———
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditable(e.target) || useEditor.getState().editingId) return;
      const st = useEditor.getState();
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (e.key === ' ' && !e.repeat) {
        setSpaceHeld(true);
        e.preventDefault();
        return;
      }
      if (mod) {
        if (k === 'z' && !e.shiftKey) st.undo();
        else if ((k === 'z' && e.shiftKey) || k === 'y') st.redo();
        else if (k === 'a') selectAll();
        else if (k === 'c') void copySelection();
        else if (k === 'x') void copySelection(true);
        else if (k === 'v') void paste();
        else if (k === 'd') duplicateSelection();
        else if (k === ']') restack(e.shiftKey ? 'front' : 'forward');
        else if (k === '[') restack(e.shiftKey ? 'back' : 'backward');
        else if (k === '=' || k === '+') zoomStep(1.25);
        else if (k === '-') zoomStep(0.8);
        else if (k === '0') st.setView({ ...st.view, zoom: 1 });
        else if (k === "'") st.setGrid(!st.grid);
        else return;
        e.preventDefault();
        return;
      }
      if (e.altKey) return;
      if (e.shiftKey && e.key === '!') {
        fit();
        e.preventDefault();
        return;
      }
      if (e.shiftKey && k === 's') {
        window.dispatchEvent(new CustomEvent('workdesk:drawings-library'));
        e.preventDefault();
        return;
      }
      if (e.shiftKey && !e.key.startsWith('Arrow')) return;
      const tools: Record<string, () => void> = {
        v: () => st.setTool('select'),
        '1': () => st.setTool('select'),
        h: () => st.setTool('hand'),
        r: () => st.setTool('shape', 'rect'),
        '2': () => st.setTool('shape', 'rect'),
        d: () => st.setTool('shape', 'diamond'),
        '3': () => st.setTool('shape', 'diamond'),
        o: () => st.setTool('shape', 'ellipse'),
        '4': () => st.setTool('shape', 'ellipse'),
        a: () => st.setTool('arrow'),
        '5': () => st.setTool('arrow'),
        l: () => st.setTool('line'),
        '6': () => st.setTool('line'),
        p: () => st.setTool('pen'),
        '7': () => st.setTool('pen'),
        m: () => st.setTool('highlighter'),
        t: () => st.setTool('text'),
        '8': () => st.setTool('text'),
        e: () => st.setTool('eraser'),
        '0': () => st.setTool('eraser'),
        q: () => st.setToolLocked(!st.toolLocked),
      };
      if (tools[k]) {
        tools[k]();
        e.preventDefault();
        return;
      }
      if (e.key === 'Delete' || e.key === 'Backspace') {
        eraseSelection();
        e.preventDefault();
      } else if (e.key === 'Escape') {
        if (gesture.current) cancelGesture();
        else if (st.selection.length) st.select([]);
        else st.setTool('select');
      } else if (e.key === 'Enter' && st.selection.length === 1) {
        const el = st.elements[st.selection[0]];
        if (el && el.kind !== 'stroke') st.startEditing(el.id);
        e.preventDefault();
      } else if (e.key.startsWith('Arrow')) {
        const step = e.shiftKey ? 10 : 1;
        const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
        if (d && st.selection.length) {
          nudge(d[0], d[1]);
          e.preventDefault();
        }
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key === ' ') setSpaceHeld(false);
    };
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('keyup', onKeyUp);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('keyup', onKeyUp);
    };
    // The handlers read the store when they run; they only need binding once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const zoomStep = (f: number) => {
    const r = svgRef.current?.getBoundingClientRect();
    zoomAt(useEditor.getState().view.zoom * f, (r?.width ?? 800) / 2, (r?.height ?? 600) / 2);
  };

  const fit = () => {
    const r = svgRef.current?.getBoundingClientRect();
    const els = Object.values(useEditor.getState().elements);
    const boxes = els.map((el) => (el.kind === 'connector' ? pointsBox(pointsOf(el)) : elementBox(el))).filter((b): b is Rect => !!b);
    const all = rectUnion(boxes);
    if (!all || !r) return;
    const pad = 60;
    const zoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.min((r.width - 2 * pad) / Math.max(1, all.w), (r.height - 2 * pad) / Math.max(1, all.h), 2)));
    const c = center(all);
    useEditor.getState().setView({ zoom, x: r.width / 2 - c.x * zoom, y: r.height / 2 - c.y * zoom });
  };

  useEffect(() => {
    const onFit = () => fit();
    const onZoom = (e: Event) => zoomStep((e as CustomEvent<number>).detail);
    window.addEventListener('workdesk:drawings-fit', onFit);
    window.addEventListener('workdesk:drawings-zoom', onZoom);
    return () => {
      window.removeEventListener('workdesk:drawings-fit', onFit);
      window.removeEventListener('workdesk:drawings-zoom', onZoom);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function cancelGesture() {
    const g = gesture.current;
    gesture.current = null;
    setDraft(null);
    setMarquee(null);
    setErasing(new Set());
    setPanning(false);
    if (g && (g.kind === 'move' || g.kind === 'resize' || g.kind === 'endpoint')) useEditor.getState().cancelLive(g.before);
  }

  /** A new element of `kind` with the current style, on top. */
  const fresh = (kind: DrawingElement['kind'], shape: string, geometry: Record<string, unknown>, extra: Partial<DrawingElement> = {}): DrawingElement => {
    const st = useEditor.getState();
    return {
      id: newId(),
      kind,
      shape,
      sortKey: topKey(st.elements),
      groupId: '',
      geometry,
      style: { ...st.current, seed: newSeed(), ...(kind === 'connector' && st.tool === 'line' ? { end: 'none', start: 'none' } : {}) },
      text: '',
      binding: {},
      createdAt: Date.now(),
      updatedAt: Date.now(),
      deleted: false,
      ...extra,
    };
  };

  /** A connector's end at `p`: bound to what is there, unless that holds the `other` end too, else free. */
  const endFor = (p: Point, other: Point | null): End => {
    const target = bindTarget(ordered, p, other);
    return target ? { element: target.id, side: 'auto' } : { point: [round1(p.x), round1(p.y)] };
  };

  /** A connector's stored points: the ends where they are now (stand-ins when a bound shape is gone). */
  const withEnds = (el: DrawingElement, lookup: (id: string) => DrawingElement | undefined): DrawingElement => {
    const p = connectorPath(el, lookup);
    if (!p || p.length < 2) return el;
    return { ...el, geometry: { points: [[round1(p[0].x), round1(p[0].y)], [round1(p[p.length - 1].x), round1(p[p.length - 1].y)]] } };
  };

  const afterDrawing = () => {
    const st = useEditor.getState();
    if (!st.toolLocked) st.setTool('select');
  };

  // ——— Pointer ———
  const onPointerDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    if (gesture.current) return;
    const st = useEditor.getState();
    if (st.editingId) return; // the text editor commits on blur first
    boxRef.current?.focus({ preventScroll: true });
    const p = toWorld(e.clientX, e.clientY);
    pointer.current = p;
    if (e.pointerType === 'pen') lastPen.current = Date.now();
    const palm = e.pointerType === 'touch' && Date.now() - lastPen.current < 2000;
    e.currentTarget.setPointerCapture(e.pointerId);
    if (e.button === 1 || spaceHeld || st.tool === 'hand' || palm) {
      gesture.current = { kind: 'pan', sx: e.clientX, sy: e.clientY, view: st.view };
      setPanning(true);
      return;
    }
    if (e.button !== 0) return;
    const tol = 6 / st.view.zoom;

    if (st.tool === 'select') {
      // Handles of the selection first.
      if (resizable) {
        const r = boxOf(resizable);
        for (const h of HANDLES) {
          const hp = handlePoint(r, h);
          if (Math.abs(hp.x - p.x) <= tol * 1.5 && Math.abs(hp.y - p.y) <= tol * 1.5) {
            gesture.current = { kind: 'resize', handle: h, original: resizable, before: new Map([[resizable.id, resizable]]) };
            return;
          }
        }
      }
      if (single?.kind === 'connector' && endpointsOf && endpointsOf.length >= 2) {
        const ends: ['from' | 'to', Point][] = [['from', endpointsOf[0]], ['to', endpointsOf[endpointsOf.length - 1]]];
        for (const [which, ep] of ends) {
          if (Math.hypot(ep.x - p.x, ep.y - p.y) <= tol * 1.6) {
            gesture.current = { kind: 'endpoint', which, original: single, before: new Map([[single.id, single]]) };
            return;
          }
        }
      }
      // A connection point of the shape under the pointer starts an arrow (like draw.io).
      if (hover && st.elements[hover]?.kind === 'shape') {
        const r = boxOf(st.elements[hover]);
        for (const side of SIDES) {
          const sp = sidePoint(r, side);
          if (Math.hypot(sp.x - p.x, sp.y - p.y) <= tol * 1.4) {
            const el = fresh('connector', '', { points: [[sp.x, sp.y], [p.x, p.y]] }, {
              binding: { from: { element: hover, side }, to: { point: [p.x, p.y] }, route: 'elbow' },
              style: { ...st.current, seed: newSeed(), start: 'none', end: 'arrow' },
            });
            gesture.current = { kind: 'connector', start: sp, el };
            setDraft(el);
            return;
          }
        }
      }
      const hit = topHit(ordered, p, tol, paths);
      if (hit) {
        let sel = st.selection;
        if (e.shiftKey) {
          sel = sel.includes(hit.id) ? sel.filter((id) => id !== hit.id) : [...sel, hit.id];
          st.select(sel);
          if (!sel.includes(hit.id)) return;
        } else if (!sel.includes(hit.id)) {
          sel = [hit.id];
          st.select(sel);
        }
        const originals = withInnerConnectors(sel.map((id) => st.elements[id]).filter((x): x is DrawingElement => !!x), st.elements);
        gesture.current = {
          kind: 'move',
          start: p,
          originals,
          before: new Map(originals.map((o) => [o.id, o])),
          moved: false,
          clickedId: e.shiftKey ? null : hit.id,
        };
        return;
      }
      // Inside the selection's frame, on none of its elements (an unfilled shape's inside), a drag moves the
      // selection and a click clears it, as in Excalidraw.
      if (!e.shiftKey && selectionBox && contains(inflate(selectionBox, 4 / st.view.zoom), p)) {
        const chosen = st.selection.map((id) => st.elements[id]).filter((x): x is DrawingElement => !!x);
        const originals = withInnerConnectors(chosen, st.elements);
        gesture.current = { kind: 'move', start: p, originals, before: new Map(originals.map((o) => [o.id, o])), moved: false, clickedId: null, clearOnClick: true };
        return;
      }
      gesture.current = { kind: 'marquee', start: p, base: e.shiftKey ? st.selection : [] };
      if (!e.shiftKey) st.select([]);
      return;
    }

    if (st.tool === 'shape') {
      const sp = snapPoint(p);
      const el = fresh('shape', st.shape, { x: sp.x, y: sp.y, w: 0, h: 0 });
      gesture.current = { kind: 'create', start: sp, el };
      setDraft(el);
      return;
    }
    if (st.tool === 'arrow' || st.tool === 'line') {
      const el = fresh('connector', '', { points: [[p.x, p.y], [p.x, p.y]] }, {
        binding: { from: { point: [p.x, p.y] }, to: { point: [p.x, p.y] }, route: st.tool === 'arrow' ? 'elbow' : 'straight' },
      });
      gesture.current = { kind: 'connector', start: p, el };
      setDraft(el);
      return;
    }
    if (st.tool === 'pen' || st.tool === 'highlighter') {
      const simulated = e.pointerType !== 'pen';
      const first = strokePoint(p, simulated ? 0.5 : e.pressure);
      const el = fresh('stroke', st.tool, { points: [first], simulated }, st.tool === 'highlighter' && st.current.fill === 'none' ? { style: { ...st.current, fill: 'yellow', seed: newSeed() } } : {});
      gesture.current = { kind: 'stroke', el, points: [first] };
      setDraft(el);
      return;
    }
    if (st.tool === 'eraser') {
      const hits = new Set<string>();
      const h = topHit(ordered, p, tol * 1.5, paths);
      if (h) hits.add(h.id);
      gesture.current = { kind: 'erase', hits, last: p };
      setErasing(new Set(hits));
      return;
    }
    if (st.tool === 'text') {
      // Started when the button is released: the browser moves the focus on press, which would end the typing at once.
      gesture.current = { kind: 'text', at: p };
    }
  };

  const startText = (p: Point) => {
    const st = useEditor.getState();
    const s = { ...st.current, align: 'left' as const };
    const t = layoutText('', s.font, s.fontSize);
    const el = fresh('text', '', { x: round1(p.x), y: round1(p.y - t.lineHeight / 2), w: 1, h: t.lineHeight }, { style: { ...s, seed: newSeed() } });
    // The tool changes first: changing it ends any text being typed.
    afterDrawing();
    st.live([el]);
    st.select([el.id]);
    st.startEditing(el.id, true);
  };

  const onPointerMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    const st = useEditor.getState();
    const p = toWorld(e.clientX, e.clientY);
    pointer.current = p;
    const g = gesture.current;
    if (!g) {
      if (st.tool === 'select' && !st.editingId) {
        const h = topHit(ordered, p, 10 / st.view.zoom, paths, (el) => el.kind === 'shape');
        // Keep the connection points while the pointer is near the shape (they sit on its outline).
        const near = hover && st.elements[hover] ? contains(inflate(boxOf(st.elements[hover]), 14 / st.view.zoom), p) : false;
        const next = h?.id ?? (near ? hover : null);
        if (next !== hover) setHover(next);
      } else if (hover) setHover(null);
      return;
    }
    switch (g.kind) {
      case 'pan': {
        st.setView({ ...g.view, x: g.view.x + e.clientX - g.sx, y: g.view.y + e.clientY - g.sy });
        return;
      }
      case 'marquee': {
        const r = spanRect(g.start, p);
        setMarquee(r);
        const inBox = ordered.filter((el) => {
          const b = boxOfEl(el);
          return b && inside(b, r);
        });
        st.select([...new Set([...g.base, ...inBox.map((el) => el.id)])]);
        return;
      }
      case 'move': {
        let dx = p.x - g.start.x;
        let dy = p.y - g.start.y;
        if (!g.moved && Math.hypot(dx, dy) * st.view.zoom < 3) return;
        g.moved = true;
        if (st.grid) {
          const first = g.originals.find((o) => o.kind === 'shape' || o.kind === 'text');
          if (first) {
            const b = boxOf(first);
            dx = snap(b.x + dx, GRID) - b.x;
            dy = snap(b.y + dy, GRID) - b.y;
          }
        }
        st.live(g.originals.map((o) => translated(o, dx, dy)));
        return;
      }
      case 'resize': {
        const r = resizeBox(boxOf(g.original), g.handle, snapPoint(p), e.shiftKey);
        st.live([{ ...g.original, geometry: { ...g.original.geometry, x: round1(r.x), y: round1(r.y), w: round1(r.w), h: round1(r.h) } }]);
        return;
      }
      case 'create': {
        const q = snapPoint(p);
        let r = spanRect(g.start, q);
        if (e.shiftKey) {
          const m = Math.max(r.w, r.h);
          r = { x: q.x < g.start.x ? g.start.x - m : g.start.x, y: q.y < g.start.y ? g.start.y - m : g.start.y, w: m, h: m };
        }
        const el = { ...g.el, geometry: { x: round1(r.x), y: round1(r.y), w: round1(r.w), h: round1(r.h) } };
        g.el = el;
        setDraft(el);
        return;
      }
      case 'connector': {
        // The start is bound once the line leaves the shape it was pressed in; a side it was pulled from stays bound.
        const pulled = bindingOf(g.el).from;
        const from = 'element' in pulled && pulled.side !== 'auto' ? pulled : endFor(g.start, p);
        const el = { ...g.el, binding: { ...g.el.binding, from, to: endFor(p, g.start) } };
        g.el = el;
        setDraft(el);
        return;
      }
      case 'endpoint': {
        const b = bindingOf(g.original);
        const other = g.which === 'from' ? b.to : b.from;
        const end = endFor(p, aim(other, (id) => st.elements[id]));
        st.live([{ ...g.original, binding: { ...g.original.binding, [g.which]: end } }]);
        return;
      }
      case 'stroke': {
        // Points are kept as they will be stored (rounded, at least a screen pixel apart), so the stroke seen while
        // drawing is the one saved.
        const native = e.nativeEvent as PointerEvent;
        const events = native.getCoalescedEvents?.() ?? [native];
        const gap = 1 / st.view.zoom;
        let added = false;
        for (const ev of events.length ? events : [native]) {
          const q = strokePoint(toWorld(ev.clientX, ev.clientY), g.el.geometry.simulated ? 0.5 : ev.pressure);
          const last = g.points[g.points.length - 1];
          if (Math.hypot(q[0] - last[0], q[1] - last[1]) < gap) continue;
          g.points.push(q);
          added = true;
        }
        if (!added) return;
        const el = { ...g.el, geometry: { ...g.el.geometry, points: [...g.points] } };
        g.el = el;
        setDraft(el);
        return;
      }
      case 'erase': {
        const steps = Math.max(1, Math.ceil(Math.hypot(p.x - g.last.x, p.y - g.last.y) / (4 / st.view.zoom)));
        let changed = false;
        for (let i = 1; i <= steps; i++) {
          const q = { x: g.last.x + ((p.x - g.last.x) * i) / steps, y: g.last.y + ((p.y - g.last.y) * i) / steps };
          const h = topHit(ordered, q, (9 / st.view.zoom), paths, (el) => !g.hits.has(el.id));
          if (h) {
            g.hits.add(h.id);
            changed = true;
          }
        }
        g.last = p;
        if (changed) setErasing(new Set(g.hits));
        return;
      }
    }
  };

  const onPointerUp = (e: ReactPointerEvent<SVGSVGElement>) => {
    const g = gesture.current;
    gesture.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    if (!g) return;
    const st = useEditor.getState();
    const lookup = (id: string) => st.elements[id];
    switch (g.kind) {
      case 'pan':
        setPanning(false);
        return;
      case 'marquee':
        setMarquee(null);
        return;
      case 'move': {
        if (!g.moved) {
          if (g.clearOnClick) st.select([]);
          else if (g.clickedId && st.selection.length > 1) st.select([g.clickedId]);
          st.cancelLive(g.before);
          return;
        }
        const now = g.originals.map((o) => st.elements[o.id]).filter((x): x is DrawingElement => !!x);
        st.commit(now.map((el) => (el.kind === 'connector' ? withEnds(el, lookup) : el)), [], g.before);
        return;
      }
      case 'resize':
      case 'endpoint': {
        const now = st.elements[g.original.id];
        if (now) st.commit([now.kind === 'connector' ? withEnds(now, lookup) : now], [], g.before);
        return;
      }
      case 'create': {
        setDraft(null);
        let el = g.el;
        const r = boxOf(el);
        if (r.w * st.view.zoom < 4 && r.h * st.view.zoom < 4) {
          // A click: a shape of the default size around it.
          const w = el.shape === 'actor' ? 40 : 160;
          const h = el.shape === 'actor' ? 70 : el.shape === 'ellipse' || el.shape === 'diamond' ? 100 : 80;
          el = { ...el, geometry: { x: round1(g.start.x - w / 2), y: round1(g.start.y - h / 2), w, h } };
        }
        st.commit([el]);
        st.select([el.id]);
        afterDrawing();
        return;
      }
      case 'connector': {
        setDraft(null);
        const path = connectorPath(g.el, lookup);
        if (!path || path.length < 2) return;
        const len = Math.hypot(path[path.length - 1].x - path[0].x, path[path.length - 1].y - path[0].y);
        if (len * st.view.zoom < 6) return;
        const el = withEnds(g.el, lookup);
        st.commit([el]);
        st.select([el.id]);
        afterDrawing();
        return;
      }
      case 'stroke': {
        setDraft(null);
        const pts = strokeToStore(g.points);
        if (pts.length === 1) pts.push([round1(pts[0][0] + 0.1), round1(pts[0][1] + 0.1), pts[0][2]]);
        st.commit([{ ...g.el, geometry: { ...g.el.geometry, points: pts } }]);
        return;
      }
      case 'erase': {
        setErasing(new Set());
        if (g.hits.size) st.commit([], [...g.hits]);
        return;
      }
      case 'text': {
        // Inside a shape (or on a text) the Text tool types its label; elsewhere a new free text.
        const target = textTarget(ordered, g.at, 6 / st.view.zoom, paths, false);
        if (!target) {
          startText(g.at);
          return;
        }
        afterDrawing(); // changing the tool ends any text being typed: first
        st.select([target.id]);
        st.startEditing(target.id);
        return;
      }
    }
  };

  const onDoubleClick = (e: React.MouseEvent<SVGSVGElement>) => {
    const st = useEditor.getState();
    if (st.tool !== 'select' || st.editingId) return;
    const p = toWorld(e.clientX, e.clientY);
    const target = textTarget(ordered, p, 6 / st.view.zoom, paths, true);
    if (target) {
      st.select([target.id]);
      st.startEditing(target.id);
      return;
    }
    startText(p);
  };

  const onContextMenu = (e: React.MouseEvent) => {
    if (gesture.current) e.preventDefault();
  };

  // ——— Rendering ———
  const editingEl = editingId ? elements[editingId] : null;
  const cursor = panning
    ? 'grabbing'
    : spaceHeld || tool === 'hand'
      ? 'grab'
      : tool === 'select'
        ? 'default'
        : tool === 'text'
          ? 'text'
          : 'crosshair';
  const empty = ordered.length === 0 && !draft;
  const inv = 1 / view.zoom;
  const hoverEl = hover ? elements[hover] : null;

  return (
    <div
      ref={boxRef}
      tabIndex={-1}
      className="relative h-full w-full select-none overflow-hidden bg-canvas outline-none"
      style={{ touchAction: 'none' }}
    >
      <svg
        ref={svgRef}
        role="img"
        aria-label={S.drawings.sheet}
        className="absolute inset-0 h-full w-full"
        style={{ cursor }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={() => cancelGesture()}
        onDoubleClick={onDoubleClick}
        onContextMenu={onContextMenu}
      >
        {background === 'dots' && (
          <>
            <defs>
              <pattern
                id={patternId}
                width={GRID * view.zoom}
                height={GRID * view.zoom}
                x={view.x}
                y={view.y}
                patternUnits="userSpaceOnUse"
              >
                <circle cx={1} cy={1} r={view.zoom < 0.5 ? 0.6 : 1} style={{ fill: 'var(--wd-color-ink-faint)' }} />
              </pattern>
            </defs>
            <rect width="100%" height="100%" fill={`url(#${patternId})`} />
          </>
        )}
        <g transform={`translate(${view.x} ${view.y}) scale(${view.zoom})`}>
          {ordered.map((el) =>
            erasing.has(el.id) ? (
              <g key={el.id} opacity={0.25}>
                <ElementView el={el} path={paths.get(el.id)} />
              </g>
            ) : (
              <ElementView key={el.id} el={el} path={paths.get(el.id)} hideText={el.id === editingId} />
            ),
          )}
          {draft && <ElementView el={draft} path={paths.get(draft.id)} />}

          {/* The selection: a dashed frame, handles on a single shape, ends on a single connector. */}
          {selectionBox && !editingId && (
            <g style={{ pointerEvents: 'none' }}>
              <rect
                x={selectionBox.x - 4 * inv}
                y={selectionBox.y - 4 * inv}
                width={selectionBox.w + 8 * inv}
                height={selectionBox.h + 8 * inv}
                style={{ fill: 'none', stroke: 'var(--wd-color-ink)', strokeWidth: inv, strokeDasharray: `${4 * inv} ${3 * inv}` }}
              />
              {resizable &&
                HANDLES.map((h) => {
                  const hp = handlePoint(boxOf(resizable), h);
                  return (
                    <rect
                      key={h}
                      x={hp.x - 4 * inv}
                      y={hp.y - 4 * inv}
                      width={8 * inv}
                      height={8 * inv}
                      style={{ fill: 'var(--wd-color-surface)', stroke: 'var(--wd-color-ink)', strokeWidth: 1.5 * inv, cursor: CURSOR[h] }}
                    />
                  );
                })}
              {endpointsOf && endpointsOf.length >= 2 &&
                [endpointsOf[0], endpointsOf[endpointsOf.length - 1]].map((ep, i) => (
                  <circle key={i} cx={ep.x} cy={ep.y} r={5 * inv} style={{ fill: 'var(--wd-color-surface)', stroke: 'var(--wd-color-ink)', strokeWidth: 1.5 * inv }} />
                ))}
            </g>
          )}

          {/* Connection points of the shape under the pointer (drag one to draw an arrow). */}
          {tool === 'select' && hoverEl && hoverEl.kind === 'shape' && !editingId && (
            <g style={{ pointerEvents: 'none' }}>
              {SIDES.map((side) => {
                const sp = sidePoint(boxOf(hoverEl), side);
                return <circle key={side} cx={sp.x} cy={sp.y} r={4.5 * inv} style={{ fill: 'var(--wd-color-highlight-blue)', stroke: 'var(--wd-color-ink)', strokeWidth: 1.2 * inv }} />;
              })}
            </g>
          )}
          {/* Where a connector being drawn will attach. */}
          {draft?.kind === 'connector' && (() => {
            const t = bindingOf(draft).to;
            const target = 'element' in t ? elements[t.element] : null;
            if (!target) return null;
            const r = boxOf(target);
            return (
              <rect
                x={r.x - 6 * inv}
                y={r.y - 6 * inv}
                width={r.w + 12 * inv}
                height={r.h + 12 * inv}
                style={{ fill: 'none', stroke: 'var(--wd-color-pen-blue)', strokeWidth: 2 * inv, pointerEvents: 'none' }}
              />
            );
          })()}

          {marquee && (
            <rect
              x={marquee.x}
              y={marquee.y}
              width={marquee.w}
              height={marquee.h}
              style={{ fill: 'var(--wd-color-highlight-blue)', fillOpacity: 0.25, stroke: 'var(--wd-color-ink-muted)', strokeWidth: inv, strokeDasharray: `${3 * inv} ${3 * inv}` }}
            />
          )}
        </g>
      </svg>
      {empty && (
        <p className={cn('wd-text-pencil-note pointer-events-none absolute inset-x-0 top-1/2 text-center text-ink-muted')}>{S.drawings.emptySheet}</p>
      )}
      {editingEl && <TextEditor key={editingEl.id} el={editingEl} paths={paths} />}
    </div>
  );
}
