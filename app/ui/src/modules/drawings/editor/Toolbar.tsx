// The tool bar floating at the top of the sheet (DESIGN.md → Components → Drawing canvas): the tools with their keys,
// the shape library (draw.io-style outlines) and the tool lock.
import { useEffect, useState } from 'react';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { INK, RoughSvg } from '@/components/sketch/rough';
import { Popover } from '@/components/ui/Popover';
import { useEditor, type Tool } from '../editorStore';
import { DEFAULT_STYLE, LIBRARY_SHAPES, type ShapeName } from '../model';
import { SHAPE_DEFS } from '../shapes';

interface ToolDef {
  tool: Tool;
  shape?: ShapeName;
  icon: IconName;
  label: () => string;
  key: string;
}

const TOOLS: ToolDef[] = [
  { tool: 'hand', icon: 'hand', label: () => S.drawings.tools.hand, key: 'H' },
  { tool: 'select', icon: 'pointer', label: () => S.drawings.tools.select, key: 'V' },
  { tool: 'shape', shape: 'rect', icon: 'square', label: () => S.drawings.tools.rect, key: 'R' },
  { tool: 'shape', shape: 'diamond', icon: 'diamond', label: () => S.drawings.tools.diamond, key: 'D' },
  { tool: 'shape', shape: 'ellipse', icon: 'circle', label: () => S.drawings.tools.ellipse, key: 'O' },
  { tool: 'arrow', icon: 'arrowRight', label: () => S.drawings.tools.arrow, key: 'A' },
  { tool: 'line', icon: 'line', label: () => S.drawings.tools.line, key: 'L' },
  { tool: 'pen', icon: 'pencil', label: () => S.drawings.tools.pen, key: 'P' },
  { tool: 'highlighter', icon: 'highlighter', label: () => S.drawings.tools.highlighter, key: 'M' },
  { tool: 'text', icon: 'text', label: () => S.drawings.tools.text, key: 'T' },
  { tool: 'eraser', icon: 'eraser', label: () => S.drawings.tools.eraser, key: 'E' },
];

/** A small drawing of an outline (the library's buttons). */
export function ShapePreview({ shape, className }: { shape: ShapeName; className?: string }) {
  const tall = shape === 'actor';
  const [w, h] = tall ? [18, 30] : [40, 28];
  return (
    <RoughSvg
      id={`drawing-shape:${shape}`}
      viewBox={[w, h]}
      className={cn('h-8', tall ? 'w-5' : 'w-10', className)}
      draw={(g) => SHAPE_DEFS[shape].draw(g, w, h, { ...INK, strokeWidth: 1.5, roughness: 0.8, seed: 3 }, DEFAULT_STYLE)}
    />
  );
}

function ShapeLibrary({ onClose }: { onClose: () => void }) {
  const setTool = useEditor((s) => s.setTool);
  return (
    <Popover label={S.drawings.tools.library} onClose={onClose} className="left-1/2 top-full mt-2 w-72 -translate-x-1/2">
      <ul className="grid grid-cols-3 gap-1">
        {LIBRARY_SHAPES.map((shape) => (
          <li key={shape}>
            <button
              type="button"
              className="btn-quiet flex w-full flex-col gap-1 rounded-sketch-1 py-2"
              onClick={() => {
                setTool('shape', shape);
                onClose();
              }}
            >
              <ShapePreview shape={shape} />
              <span className="wd-text-caption text-ink">{S.drawings.shapes[shape]}</span>
            </button>
          </li>
        ))}
      </ul>
    </Popover>
  );
}

export function Toolbar() {
  const tool = useEditor((s) => s.tool);
  const shape = useEditor((s) => s.shape);
  const locked = useEditor((s) => s.toolLocked);
  const setTool = useEditor((s) => s.setTool);
  const setLocked = useEditor((s) => s.setToolLocked);
  const [library, setLibrary] = useState(false);
  const libraryActive = tool === 'shape' && (LIBRARY_SHAPES as readonly string[]).includes(shape);

  useEffect(() => {
    const open = () => setLibrary(true);
    window.addEventListener('workdesk:drawings-library', open);
    return () => window.removeEventListener('workdesk:drawings-library', open);
  }, []);

  const active = (t: ToolDef) => tool === t.tool && (t.tool !== 'shape' || shape === t.shape);

  return (
    <div
      role="toolbar"
      aria-label={S.drawings.tools.toolbar}
      className="sketchy absolute left-1/2 top-3 z-10 flex -translate-x-1/2 items-center gap-half rounded-sketch-2 bg-surface p-1"
    >
      <button
        type="button"
        className={cn('btn-quiet', locked && 'bg-highlight-yellow')}
        aria-pressed={locked}
        title={S.drawings.tools.withKey(S.drawings.tools.lock, 'Q')}
        aria-label={S.drawings.tools.lock}
        onClick={() => setLocked(!locked)}
      >
        <Icon name="lock" className="size-4" />
      </button>
      <span className="mx-1 h-6 border-l border-ink-faint" aria-hidden />
      {TOOLS.map((t) => (
        <button
          key={`${t.tool}:${t.shape ?? ''}`}
          type="button"
          className={cn('btn-quiet', active(t) && 'bg-highlight-yellow')}
          aria-pressed={active(t)}
          title={S.drawings.tools.withKey(t.label(), t.key)}
          aria-label={t.label()}
          onClick={() => setTool(t.tool, t.shape)}
        >
          <Icon name={t.icon} className="size-5" />
        </button>
      ))}
      <span className="mx-1 h-6 border-l border-ink-faint" aria-hidden />
      <div className="relative">
        <button
          type="button"
          className={cn('btn-quiet', (libraryActive || library) && 'bg-highlight-yellow')}
          aria-pressed={libraryActive}
          aria-expanded={library}
          title={S.drawings.tools.withKey(S.drawings.tools.library, 'Shift+S')}
          aria-label={S.drawings.tools.library}
          onClick={() => setLibrary((v) => !v)}
        >
          {libraryActive ? <ShapePreview shape={shape} className="h-5 w-6" /> : <Icon name="shapes" className="size-5" />}
        </button>
        {library && <ShapeLibrary onClose={() => setLibrary(false)} />}
      </div>
    </div>
  );
}
