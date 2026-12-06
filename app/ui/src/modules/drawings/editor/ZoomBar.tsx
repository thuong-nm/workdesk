// The bottom-left island: zoom, fit, undo / redo, snap to grid, and whether the last changes are written.
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Icon } from '@/components/sketch/Icon';
import { useEditor } from '../editorStore';

const zoomBy = (factor: number) => window.dispatchEvent(new CustomEvent('workdesk:drawings-zoom', { detail: factor }));

export function ZoomBar() {
  const zoom = useEditor((s) => s.view.zoom);
  const canUndo = useEditor((s) => s.canUndo);
  const canRedo = useEditor((s) => s.canRedo);
  const grid = useEditor((s) => s.grid);
  const saving = useEditor((s) => s.saving);
  const st = useEditor.getState;
  const pct = Math.round(zoom * 100);
  return (
    <div className="absolute bottom-3 left-3 z-10 flex items-center gap-2">
      <div className="sketchy shadow-float flex items-center gap-half rounded-sketch-1 bg-surface p-1">
        <button type="button" className="btn-quiet" aria-label={S.drawings.zoomOut} title={`${S.drawings.zoomOut} — Ctrl -`} onClick={() => zoomBy(0.8)}>
          <Icon name="minus" className="size-4" />
        </button>
        <button
          type="button"
          className="btn-quiet wd-text-badge min-w-12"
          aria-label={S.drawings.zoomLevel(pct)}
          title={`${S.drawings.zoomReset} — Ctrl 0`}
          onClick={() => st().setView({ ...st().view, zoom: 1 })}
        >
          {pct}%
        </button>
        <button type="button" className="btn-quiet" aria-label={S.drawings.zoomIn} title={`${S.drawings.zoomIn} — Ctrl +`} onClick={() => zoomBy(1.25)}>
          <Icon name="plus" className="size-4" />
        </button>
        <button
          type="button"
          className="btn-quiet"
          aria-label={S.drawings.zoomFit}
          title={`${S.drawings.zoomFit} — Shift 1`}
          onClick={() => window.dispatchEvent(new CustomEvent('workdesk:drawings-fit'))}
        >
          <Icon name="fit" className="size-4" />
        </button>
      </div>
      <div className="sketchy shadow-float flex items-center gap-half rounded-sketch-3 bg-surface p-1">
        <button type="button" className="btn-quiet" disabled={!canUndo} aria-label={S.drawings.undo} title={`${S.drawings.undo} — Ctrl Z`} onClick={() => st().undo()}>
          <Icon name="undo" className="size-4" />
        </button>
        <button type="button" className="btn-quiet" disabled={!canRedo} aria-label={S.drawings.redo} title={`${S.drawings.redo} — Ctrl Shift Z`} onClick={() => st().redo()}>
          <Icon name="redo" className="size-4" />
        </button>
        <button
          type="button"
          className={cn('btn-quiet', grid && 'bg-accent')}
          aria-pressed={grid}
          aria-label={S.drawings.grid}
          title={`${S.drawings.grid} — Ctrl '`}
          onClick={() => st().setGrid(!grid)}
        >
          <Icon name="grid" className="size-4" />
        </button>
      </div>
      {saving !== 'idle' && (
        <span role="status" className={cn('wd-text-pencil-note', saving === 'failed' ? 'text-danger' : 'text-ink-muted')}>
          {saving === 'failed' ? S.drawings.saveFailed : S.drawings.saving}
        </span>
      )}
    </div>
  );
}
