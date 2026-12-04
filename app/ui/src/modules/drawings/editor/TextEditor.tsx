// Typing text in place: a textarea laid over the text of a shape, a connector or a free text element, in its font,
// size and colour at the current zoom. Enter starts a new line; Escape, Ctrl+Enter or clicking elsewhere ends it.
// A shape grows taller when its text needs more room; a free text left empty is not kept.
import { useEffect, useRef, useState } from 'react';
import { S } from '@/lib/strings';
import { useEditor } from '../editorStore';
import { boxOf, FONT_FAMILY, INK_VAR, styleOf, type DrawingElement, type Point } from '../model';
import { shapeDef } from '../shapes';
import { layoutText } from '../textLayout';
import { midpoint } from '../routing';
import { round1 } from '../geometry';

const LABEL_WIDTH = 220;

export function TextEditor({ el, paths }: { el: DrawingElement; paths: Map<string, Point[] | null> }) {
  const view = useEditor((s) => s.view);
  const [text, setText] = useState(el.text);
  const ref = useRef<HTMLTextAreaElement>(null);
  const done = useRef(false);
  const s = styleOf(el);

  useEffect(() => {
    const t = ref.current;
    if (!t) return;
    t.focus();
    t.setSelectionRange(t.value.length, t.value.length);
  }, []);

  // Where the text goes, in drawing coordinates.
  let box: { x: number; y: number; w: number };
  let wrap = true;
  if (el.kind === 'shape') {
    const r = boxOf(el);
    const tb = shapeDef(el.shape).textBox(r.w, r.h);
    const t = layoutText(text || ' ', s.font, s.fontSize, tb.w);
    box = { x: r.x + tb.x, y: r.y + tb.y + (tb.h - t.height) / 2, w: tb.w };
  } else if (el.kind === 'connector') {
    const m = midpoint(paths.get(el.id) ?? []);
    const t = layoutText(text || ' ', s.font, s.fontSize, LABEL_WIDTH);
    const w = Math.max(t.width, 40);
    box = { x: m.x - w / 2, y: m.y - t.height / 2, w };
  } else {
    const r = boxOf(el);
    const t = layoutText(text || ' ', s.font, s.fontSize);
    box = { x: r.x, y: r.y, w: Math.max(t.width + 16, 40) };
    wrap = false;
  }
  const layout = layoutText(text || ' ', s.font, s.fontSize, wrap ? box.w : Infinity);

  const finish = () => {
    if (done.current) return;
    done.current = true;
    const st = useEditor.getState();
    const isNew = st.editingNew;
    st.startEditing(null);
    const value = text.replace(/\s+$/, '');
    const current = st.elements[el.id];
    if (!current) return;
    if (el.kind === 'text') {
      if (!value.trim()) {
        if (isNew) st.cancelLive(new Map([[el.id, null]]));
        else st.commit([], [el.id]);
        return;
      }
      const t = layoutText(value, s.font, s.fontSize);
      const next = { ...current, text: value, geometry: { ...current.geometry, w: round1(t.width), h: round1(t.height) } };
      st.commit([next], [], isNew ? new Map([[el.id, null]]) : undefined);
      return;
    }
    if (value === current.text) return;
    let geometry = current.geometry;
    if (current.kind === 'shape' && value) {
      const r = boxOf(current);
      const tb = shapeDef(current.shape).textBox(r.w, r.h);
      const need = layoutText(value, s.font, s.fontSize, tb.w).height;
      if (need > tb.h) geometry = { ...geometry, h: round1(r.h + need - tb.h + 8) };
    }
    st.commit([{ ...current, text: value, geometry }]);
  };

  return (
    <textarea
      ref={ref}
      aria-label={S.drawings.text}
      value={text}
      spellCheck={false}
      onChange={(e) => setText(e.target.value)}
      onBlur={finish}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === 'Escape' || (e.key === 'Enter' && (e.ctrlKey || e.metaKey))) {
          e.preventDefault();
          finish();
        }
      }}
      className="absolute m-0 resize-none overflow-hidden border-0 bg-transparent p-0 outline-none"
      style={{
        left: view.x + box.x * view.zoom,
        top: view.y + box.y * view.zoom,
        width: box.w * view.zoom,
        height: Math.max(layout.height, layout.lineHeight) * view.zoom + 2,
        fontFamily: FONT_FAMILY[s.font],
        fontSize: layout.fontPx * view.zoom,
        lineHeight: `${layout.lineHeight * view.zoom}px`,
        color: INK_VAR[s.stroke],
        textAlign: el.kind === 'text' ? 'left' : el.kind === 'connector' ? 'center' : s.align,
        whiteSpace: wrap ? 'pre-wrap' : 'pre',
        caretColor: 'var(--wd-color-ink)',
      }}
    />
  );
}
