import { useDeferredValue, useMemo, useState } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { clamp, Panes } from '../components/Options';
import { CopyButton, TextPane } from '../components/TextPane';
import { saveFile } from '../lib/files';
import { canvasToBlob, pixelsToCanvas } from '../lib/image';
import { MARGIN, MAX_CAPACITY, makeQr, pngSide, qrPath, qrPixels, qrSvg, sideModules, SIZE, STANDARD_MARGIN, type MadeQr, type TooLong } from './logic';
import type { Patch, State } from './state';

const PNG = [{ name: 'PNG', extensions: ['png'] }];
const SVG = [{ name: 'SVG', extensions: ['svg'] }];
const NAME = 'qr-code';

const count = (n: number) => new Intl.NumberFormat(dateLocale()).format(n);

/** Why the text doesn't fit, and what to do: a lower level it fits at, or how much shorter it must be. */
function tooLongText(e: TooLong): string {
  const t = S.tool.qrCode;
  const unit = (n: number) => t.units[e.mode](count(n), n);
  if (e.fitsAt) return t.tooLongFits(unit(e.length), unit(e.limit), e.level, e.fitsAt);
  const most = MAX_CAPACITY[e.mode].L;
  const over = unit(e.length - most);
  return e.level === 'L' ? t.tooLongAtL(unit(e.length), unit(e.limit), over) : t.tooLong(unit(e.length), unit(e.limit), e.level, unit(most), over);
}

/** "Version 3 · 29 × 29 modules · Byte mode, 42 bytes" */
function infoText(qr: MadeQr): string {
  const t = S.tool.qrCode;
  const segments = qr.segments.map((s) => t.segment(t.modes[s.mode], t.units[s.mode](count(s.length), s.length))).join(' + ');
  return `${t.info(qr.version, qr.matrix.size)} · ${segments}`;
}

/** The code on screen: black on white whatever the theme, as scanners need, with its margin. */
function QrPreview({ qr, margin }: { qr: MadeQr; margin: number }) {
  const n = sideModules(qr.matrix, margin);
  const d = useMemo(() => qrPath(qr.matrix, margin), [qr, margin]);
  return (
    <svg role="img" aria-label={S.tool.qrCode.preview} viewBox={`0 0 ${n} ${n}`} shapeRendering="crispEdges" className="block size-64">
      <rect width={n} height={n} fill="white" />
      <path fill="black" d={d} />
    </svg>
  );
}

/**
 * Puts a PNG on the clipboard. The blob is made inside the clipboard write (a promise in the ClipboardItem), so the
 * write starts within the click, which WebKit requires. Some webviews refuse images: a toast says what to do instead.
 */
async function copyImage(png: () => Promise<Blob>): Promise<boolean> {
  const t = S.tool.qrCode;
  try {
    if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) throw new Error('no image clipboard');
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': png() })]);
    return true;
  } catch {
    toast({ title: t.copyImageFailed, description: t.copyImageFailedDetail, variant: 'error' });
    return false;
  }
}

function CopyImageButton({ png }: { png: () => Promise<Blob> }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="quiet"
      className="wd-text-label px-2"
      onClick={() =>
        void copyImage(png).then((ok) => {
          if (!ok) return;
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        })
      }
    >
      <Icon name={copied ? 'check' : 'copy'} className="size-4" />
      {copied ? S.tools.copied : S.tool.qrCode.copyImage}
    </Button>
  );
}

/** Make: the text, and its code with what it is made of, to save as PNG or SVG or copy. */
export function MakePane({ state, patch }: { state: State; patch: Patch }) {
  const t = S.tool.qrCode;
  const text = useDeferredValue(state.text);
  const result = useMemo(() => (text ? makeQr(text, state.level) : null), [text, state.level]);
  const qr = result?.ok ? result.qr : null;
  const margin = clamp(state.margin, MARGIN.min, MARGIN.max);
  const size = clamp(state.size, SIZE.min, SIZE.max);
  const side = qr ? pngSide(qr.matrix, margin, size) : size;

  const png = () => {
    if (!qr) return Promise.reject(new Error('no code'));
    return canvasToBlob(pixelsToCanvas(new ImageData(qrPixels(qr.matrix, margin, side), side, side)), 'png');
  };
  const savePng = () =>
    void png().then(
      (blob) => saveFile(`${NAME}.png`, blob, PNG),
      () => toast({ title: S.tools.saveFailed, variant: 'error' }),
    );
  const svg = () => (qr ? qrSvg(qr.matrix, margin, size) : null);

  return (
    <Panes>
      <TextPane
        label={S.tools.input}
        value={state.text}
        onChange={(value) => patch({ text: value })}
        placeholder={t.placeholder}
        sample={t.sample}
        mono={false}
        rows={8}
        error={result && !result.ok ? tooLongText(result.error) : undefined}
      />
      <section aria-label={t.preview} className="flex min-w-0 flex-col gap-3">
        {!state.text && <p className="wd-text-body text-ink-muted">{t.empty}</p>}
        {qr && (
          <>
            <div className="flex justify-center rounded-sketch-2 bg-surface-sunken p-4">
              <QrPreview qr={qr} margin={margin} />
            </div>
            <p className="wd-text-pencil-note text-ink-muted">{infoText(qr)}</p>
            <p className="wd-text-caption text-ink-muted">{t.levelHint}</p>
            {margin < STANDARD_MARGIN && <p className="wd-text-caption text-ink-muted">{t.marginHint(margin)}</p>}
            {side > size && <p className="wd-text-caption text-ink-muted">{t.grown(side)}</p>}
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="primary" onClick={savePng}>
                {t.savePng}
              </Button>
              <Button onClick={() => void saveFile(`${NAME}.svg`, qrSvg(qr.matrix, margin, size), SVG)}>{t.saveSvg}</Button>
              <CopyImageButton png={png} />
              <CopyButton text={svg} label={t.copySvg} />
            </div>
          </>
        )}
      </section>
    </Panes>
  );
}
