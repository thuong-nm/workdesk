// The open drawing: its title bar (rename in place, pin, export, trash, fold the list) over the sheet with its tool
// bar, properties and zoom islands. Loads the drawing into editorStore.ts and writes what is pending when it goes.
import { useEffect, useRef, useState } from 'react';
import { api, type Drawing } from '@/lib/api';
import { S } from '@/lib/strings';
import { cn } from '@/lib/cn';
import { Button } from '@/components/ui/Button';
import { Popover } from '@/components/ui/Popover';
import { Icon } from '@/components/sketch/Icon';
import { ErrorState, LoadingState, StateMessage } from '@/components/states/States';
import { useDrawings } from '../store';
import { useEditor } from '../editorStore';
import { resetTextMeasurements } from '../textLayout';
import { Canvas } from './Canvas';
import { Toolbar } from './Toolbar';
import { PropertiesPanel } from './PropertiesPanel';
import { ZoomBar } from './ZoomBar';

function TitleField({ drawing }: { drawing: Drawing }) {
  const rename = useDrawings((s) => s.rename);
  const focusTitleId = useDrawings((s) => s.focusTitleId);
  const titleFocused = useDrawings((s) => s.titleFocused);
  // What is typed while the field has the focus; otherwise the field shows the stored title (it may change elsewhere).
  const [draft, setDraft] = useState<string | null>(null);
  const ref = useRef<HTMLInputElement>(null);
  const reverting = useRef(false);

  // A new drawing: its title gets the focus with the text selected, so typing replaces the placeholder name.
  useEffect(() => {
    if (focusTitleId !== drawing.id || !ref.current) return;
    ref.current.focus();
    ref.current.select();
    titleFocused();
  }, [focusTitleId, drawing.id, titleFocused]);

  return (
    <input
      ref={ref}
      aria-label={S.drawings.titleLabel}
      value={draft ?? drawing.title}
      placeholder={S.drawings.untitled}
      className="title-field wd-text-section-title"
      onFocus={() => setDraft(drawing.title)}
      onChange={(e) => setDraft(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          e.currentTarget.blur();
        } else if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          reverting.current = true;
          e.currentTarget.blur();
        }
      }}
      onBlur={() => {
        const v = (draft ?? '').trim();
        setDraft(null);
        if (reverting.current) {
          reverting.current = false;
          return;
        }
        if (v && v !== drawing.title) void rename(drawing.id, v);
      }}
    />
  );
}

function ExportMenu() {
  const [open, setOpen] = useState(false);
  const exportDrawing = useDrawings((s) => s.exportDrawing);
  const canPick = api.canPickFiles();
  return (
    <div className="relative">
      <Button
        variant="quiet"
        aria-label={S.drawings.export}
        title={canPick ? S.drawings.export : S.drawings.desktopOnly}
        disabled={!canPick}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <Icon name="export" />
      </Button>
      {open && (
        <Popover label={S.drawings.export} onClose={() => setOpen(false)} className="right-0 top-full mt-1 w-40">
          <div className="flex flex-col gap-1">
            {(['svg', 'png'] as const).map((f) => (
              <button
                key={f}
                type="button"
                className="btn-quiet justify-start rounded-sketch-1 px-2"
                onClick={() => {
                  setOpen(false);
                  void exportDrawing(f);
                }}
              >
                <span className="wd-text-label">{f === 'svg' ? S.drawings.exportSvg : S.drawings.exportPng}</span>
              </button>
            ))}
          </div>
        </Popover>
      )}
    </div>
  );
}

/** The open drawing, filling the right pane. */
export function DrawingEditor({ drawing }: { drawing: Drawing }) {
  const status = useEditor((s) => s.status);
  const drawingId = useEditor((s) => s.drawingId);
  const error = useEditor((s) => s.error);
  const open = useEditor((s) => s.open);
  const setPinned = useDrawings((s) => s.setPinned);
  const deleteDrawing = useDrawings((s) => s.deleteDrawing);
  const select = useDrawings((s) => s.select);
  const listHidden = useDrawings((s) => s.listHidden);
  const setListHidden = useDrawings((s) => s.setListHidden);
  const sheet = useRef<HTMLDivElement>(null);
  const [, setFontsReady] = useState(0);

  useEffect(() => {
    const r = sheet.current?.getBoundingClientRect();
    void open(drawing.id, r ? { w: r.width, h: r.height } : undefined);
    return () => {
      void useEditor.getState().flush();
    };
  }, [drawing.id, open]);

  // Text is measured with the fonts it is drawn in; once they have loaded, measure again.
  useEffect(() => {
    let live = true;
    void Promise.all(
      ["20px 'Patrick Hand'", "20px 'Nunito'", "20px 'JetBrains Mono'"].map((f) => document.fonts?.load(f).catch(() => undefined)),
    ).then(() => {
      if (!live) return;
      resetTextMeasurements();
      setFontsReady((n) => n + 1);
    });
    return () => {
      live = false;
    };
  }, []);

  let body;
  if (drawingId !== drawing.id || status === 'loading' || status === 'idle') body = <LoadingState className="pt-24" />;
  else if (status === 'error') body = <ErrorState title={S.drawings.openErrorTitle} error={error} onRetry={() => void open(drawing.id)} className="pt-24" />;
  else if (status === 'gone')
    body = (
      <StateMessage
        picture="search"
        title={S.drawings.gone}
        detail={S.drawings.goneDetail}
        action={<Button onClick={() => select(null)}>{S.common.close}</Button>}
        className="pt-24"
      />
    );
  else
    body = (
      <>
        <Canvas background="dots" />
        <Toolbar />
        <PropertiesPanel />
        <ZoomBar />
      </>
    );

  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-2 pb-2">
        <Button
          variant="quiet"
          aria-label={listHidden ? S.drawings.showList : S.drawings.hideList}
          title={listHidden ? S.drawings.showList : S.drawings.hideList}
          aria-pressed={!listHidden}
          onClick={() => setListHidden(!listHidden)}
        >
          <Icon name="sidebar" />
        </Button>
        <div className="min-w-0 flex-1">
          <TitleField drawing={drawing} />
        </div>
        <Button
          variant="quiet"
          aria-label={drawing.pinned ? S.drawings.unpin : S.drawings.pin}
          title={drawing.pinned ? S.drawings.unpin : S.drawings.pin}
          onClick={() => void setPinned(drawing.id, !drawing.pinned)}
        >
          <span className={cn('rounded-swash p-half', drawing.pinned && 'bg-highlight-yellow text-on-highlight')}>
            <Icon name="pin" />
          </span>
        </Button>
        <ExportMenu />
        <Button variant="quiet" aria-label={S.drawings.moveToTrash} title={S.drawings.moveToTrash} onClick={() => void deleteDrawing(drawing.id)}>
          <Icon name="trash" />
        </Button>
      </div>
      <div ref={sheet} className="sketchy relative min-h-0 flex-1 overflow-hidden rounded-sketch-2">
        {body}
      </div>
    </div>
  );
}
