import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { BlobImage } from '../components/BlobImage';
import { DropZone, IMAGE_FILES, OpenFileButton } from '../components/FilePick';
import { Choice, NumberOption, OptionBar } from '../components/Options';
import { IconPaneButton, PaneButton } from '../components/TextPane';
import { saveFile, saveFilesToFolder } from '../lib/files';
import {
  canEncode,
  canvasToBlob,
  decodeImage,
  drawImage,
  fitSize,
  IMAGE_KINDS,
  ImageError,
  kindOfMime,
  OUTPUT_KINDS,
  sniffImage,
  type DecodedImage,
  type ImageErrorCode,
  type ImageKind,
  type OutputKind,
} from '../lib/image';
import { formatBytes } from '../lib/text';
import { useTools, useToolState, type ToolChoices } from '../store';
import {
  canHold,
  DEFAULT_QUALITY,
  DEFAULT_SCALE,
  DEFAULT_SIDE,
  isLossy,
  MAX_HELD_BYTES,
  MAX_IMAGES,
  MAX_QUALITY,
  MAX_SCALE,
  MAX_SIDE,
  MIN_QUALITY,
  MIN_SCALE,
  MIN_SIDE,
  optionsKey,
  outputFile,
  RESIZES,
  roomFor,
  settleOptions,
  sizeChange,
  targetSize,
  totals,
  whyUnreadable,
  type ConvertOptions,
  type Resize,
} from './logic';

/** An image in the list. */
interface Item {
  id: string;
  file: File;
}

/** What an image is, learnt by its first conversion and kept through the next ones. */
interface Source {
  /** From its bytes (or its file type); `null`: no kind known. */
  kind: ImageKind | null;
  /** 0 when it could not be decoded. */
  width: number;
  height: number;
  /** A small PNG of it for the list; `null` when none could be made. */
  thumb: Blob | null;
  /** Why it can't be decoded whatever the options: it is not tried again. */
  problem: 'undecodable' | 'noSize' | null;
}

type Outcome =
  | { ok: true; kind: OutputKind; blob: Blob; width: number; height: number }
  /**
   * `width` × `height`: the size it was to be drawn at, when that was too big. `full`: not converted, because the
   * converted images already hold MAX_HELD_BYTES; it is tried again when an image is removed.
   */
  | { ok: false; code: ImageErrorCode | 'full'; width?: number; height?: number };

/** An image's conversion, and the options (`optionsKey`) it was made with. */
interface Result {
  key: string;
  outcome: Outcome;
}

const DEFAULTS = {
  items: [] as Item[],
  sources: {} as Record<string, Source>,
  results: {} as Record<string, Result>,
  format: 'png' as OutputKind,
  quality: DEFAULT_QUALITY,
  resize: 'none' as Resize,
  width: DEFAULT_SIDE,
  height: DEFAULT_SIDE,
  scale: DEFAULT_SCALE,
};
type State = typeof DEFAULTS;
const PERSIST = ['format', 'quality', 'resize', 'width', 'height', 'scale'] as const;
const CHOICES: ToolChoices<State> = { format: OUTPUT_KINDS, resize: RESIZES };

/** The images are converted this long after the list or the options stop changing. */
const DEBOUNCE_MS = 250;
/** The longer side of an image's picture in the list. */
const THUMB_SIDE = 96;

let lastId = 0;
const newId = () => `image-${++lastId}`;

/** The tool's state as it is now: a run reads it afresh between images, since the list may change meanwhile. */
const current = (): State => (useTools.getState().states.imageConvert as State | undefined) ?? DEFAULTS;

const errorCode = (e: unknown): ImageErrorCode => (e instanceof ImageError ? e.code : 'undecodable');

/** The bytes of converted images held now, but for image `except`'s, which its next result replaces. */
function heldBytes(results: Record<string, Result>, except: string): number {
  let held = 0;
  for (const [id, { outcome }] of Object.entries(results)) if (id !== except && outcome.ok) held += outcome.blob.size;
  return held;
}

const FULL: Outcome = { ok: false, code: 'full' };
const isFull = (outcome: Outcome) => !outcome.ok && outcome.code === 'full';

/** Lets go of a canvas's pixels now: WebKit holds them until the canvas is collected, and a batch makes many. */
function release(canvas: HTMLCanvasElement) {
  canvas.width = 0;
  canvas.height = 0;
}

/** What image `file` holds, from its first bytes, else from its type. */
async function kindOf(file: File): Promise<ImageKind | null> {
  try {
    return sniffImage(new Uint8Array(await file.slice(0, 4096).arrayBuffer())) ?? kindOfMime(file.type);
  } catch {
    return kindOfMime(file.type);
  }
}

/** A small PNG of `decoded` for the list; `null` when the webview won't make one. */
async function thumbnail(decoded: DecodedImage): Promise<Blob | null> {
  const { width, height } = fitSize(decoded.width, decoded.height, THUMB_SIDE);
  try {
    const canvas = drawImage(decoded.image, width, height);
    try {
      return await canvasToBlob(canvas, 'png');
    } finally {
      release(canvas);
    }
  } catch {
    return null;
  }
}

/**
 * Converts `file` with `options`: decoded by the webview (upright from its EXIF orientation; a GIF's first frame),
 * drawn at its new size (over white for a JPEG, which has no transparency) and encoded. `known` is what an earlier
 * conversion learnt about it; the result says it again, with what this one learnt.
 */
async function convert(file: File, known: Source | undefined, options: ConvertOptions): Promise<{ source: Source; outcome: Outcome }> {
  if (known?.problem) return { source: known, outcome: { ok: false, code: known.problem } };
  const kind = known ? known.kind : await kindOf(file);
  let decoded: DecodedImage;
  try {
    decoded = await decodeImage(file);
  } catch (e) {
    const problem = errorCode(e) === 'noSize' ? 'noSize' : 'undecodable';
    return { source: { kind, width: 0, height: 0, thumb: null, problem }, outcome: { ok: false, code: problem } };
  }
  try {
    const thumb = known ? known.thumb : await thumbnail(decoded);
    const source: Source = { kind, width: decoded.width, height: decoded.height, thumb, problem: null };
    const size = targetSize(decoded.width, decoded.height, options);
    if (!size.fits) return { source, outcome: { ok: false, code: 'tooBig', width: size.width, height: size.height } };
    try {
      const canvas = drawImage(decoded.image, size.width, size.height, options.format === 'jpeg' ? 'white' : undefined);
      try {
        const blob = await canvasToBlob(canvas, options.format, isLossy(options.format) ? options.quality / 100 : undefined);
        return { source, outcome: { ok: true, kind: options.format, blob, width: size.width, height: size.height } };
      } finally {
        release(canvas);
      }
    } catch (e) {
      return { source, outcome: { ok: false, code: errorCode(e), width: size.width, height: size.height } };
    }
  } finally {
    decoded.close();
  }
}

/**
 * Converts, one after another, the images without a result for `key`, a moment after the list or the options last
 * changed. The list is read afresh before each image, so images added meanwhile join the run and removed ones are
 * skipped. New options stop the run: the image under way finishes, but only what it taught about the image is kept,
 * and a run for the new options starts, letting the old results go. Converted images are held until saved, at most
 * MAX_HELD_BYTES together: past that the rest are marked `full`. Returns the id of the image being converted.
 */
function useConversion(options: ConvertOptions, key: string, pending: boolean, patch: (change: Partial<State>) => void): string | null {
  const [busy, setBusy] = useState<{ id: string; key: string } | null>(null);
  useEffect(() => {
    if (!pending) return;
    let stopped = false;
    const timer = setTimeout(async () => {
      // Results made with other options are not shown, and these replace them one by one: let them go now, so what
      // is held stays within MAX_HELD_BYTES while these are made.
      const start = current();
      if (Object.values(start.results).some((r) => r.key !== key)) {
        patch({ results: Object.fromEntries(Object.entries(start.results).filter(([, r]) => r.key === key)) });
      }
      for (;;) {
        const now = current();
        const next = now.items.find((i) => now.results[i.id]?.key !== key);
        if (!next) break;
        setBusy({ id: next.id, key });
        // Converted images stay in memory until saved. Once one doesn't fit beside them, the ones after it wait for
        // room too, unconverted: going on would decode and encode them only to drop the result.
        const full = heldBytes(now.results, next.id) >= MAX_HELD_BYTES || Object.values(now.results).some((r) => r.key === key && isFull(r.outcome));
        const converted = full ? { source: now.sources[next.id], outcome: FULL } : await convert(next.file, now.sources[next.id], options);
        const after = current();
        if (after.items.some((i) => i.id === next.id)) {
          const { source } = converted;
          const outcome = converted.outcome.ok && !canHold(heldBytes(after.results, next.id), converted.outcome.blob.size) ? FULL : converted.outcome;
          const sources = source ? { ...after.sources, [next.id]: source } : after.sources;
          patch(stopped ? { sources } : { sources, results: { ...after.results, [next.id]: { key, outcome } } });
        }
        if (stopped) return;
        // Let the window paint and take input between images.
        await new Promise((resolve) => setTimeout(resolve, 0));
        if (stopped) return;
      }
      setBusy(null);
    }, DEBOUNCE_MS);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [pending, key, options, patch]);
  return busy?.key === key ? busy.id : null;
}

const size = (bytes: number) => formatBytes(bytes, dateLocale());
const percentChange = (fraction: number) =>
  new Intl.NumberFormat(dateLocale(), { style: 'percent', maximumFractionDigits: 0, signDisplay: 'exceptZero' }).format(fraction);
const kindName = (kind: ImageKind) => IMAGE_KINDS[kind].name;

/** Why an image could not be converted, and what to do about it. */
function errorText(outcome: Outcome & { ok: false }, kind: ImageKind | null, format: OutputKind): string {
  const e = S.tool.imageConvert.errors;
  switch (outcome.code) {
    case 'undecodable': {
      const why = whyUnreadable(kind);
      return why === 'notImage' || kind === null ? e.notImage : e[why](kindName(kind));
    }
    case 'noSize':
      return e.noSize;
    case 'tooBig':
      return e.tooBig(outcome.width ?? 0, outcome.height ?? 0);
    case 'unsupported':
      return e.unsupported(kindName(format));
    case 'full':
      return e.full(size(MAX_HELD_BYTES));
  }
}

/** One image: its picture, name and what it is, then what it became (or why not, or that it waits), Save and Remove. */
function ImageRow({ item, source, outcome, format, busy, onRemove }: {
  item: Item;
  source: Source | undefined;
  outcome: Outcome | null;
  format: OutputKind;
  busy: boolean;
  onRemove: () => void;
}) {
  const t = S.tool.imageConvert;
  const name = item.file.name || t.pasted;
  const kind = source ? source.kind : kindOfMime(item.file.type);
  const from = [kind && kindName(kind), source?.width ? t.pixels(source.width, source.height) : null, size(item.file.size)].filter(Boolean).join(' · ');
  let status: ReactNode;
  let save: (() => void) | null = null;
  let saveName = '';
  if (outcome?.ok) {
    const to = [kindName(outcome.kind), t.pixels(outcome.width, outcome.height), size(outcome.blob.size)].join(' · ');
    status = <span className="wd-text-caption text-ink">{`→ ${to} (${percentChange(sizeChange(item.file.size, outcome.blob.size))})`}</span>;
    const out = outputFile(item.file.name, outcome.kind);
    saveName = out.name;
    save = () => void saveFile(out.name, outcome.blob, [out.filter]);
  } else if (outcome) {
    status = <span className="wd-text-caption text-danger">{errorText(outcome, kind, format)}</span>;
  } else {
    status = <span className="wd-text-caption text-ink-muted">{busy ? t.converting : t.waiting}</span>;
  }
  return (
    <li className="flex items-center gap-3 border-b-thin border-ink-faint py-2">
      <div className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-sketch-1 bg-surface-sunken">
        {source?.thumb && <BlobImage blob={source.thumb} alt="" className="max-h-full max-w-full object-contain" />}
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="wd-text-body-strong truncate text-ink" title={name}>
          {name}
        </span>
        <span className="wd-text-caption text-ink-muted">{from}</span>
        {status}
      </div>
      {save && (
        <PaneButton aria-label={t.saveOne(saveName)} onClick={save}>
          {S.tools.save}
        </PaneButton>
      )}
      <IconPaneButton icon="close" label={t.remove(name)} onClick={onRemove} />
    </li>
  );
}

/**
 * Image Converter: images added (opened, dropped or pasted, up to 200) are converted to PNG, JPEG or WebP, at their
 * size, fitted within a box or scaled, one after another as soon as the list or the options change, until the
 * converted ones hold 1 GiB; each is saved on its own, or all into a folder.
 */
export default function ImageConvertTool() {
  const t = S.tool.imageConvert;
  const [state, patch] = useToolState('imageConvert', DEFAULTS, PERSIST, CHOICES);
  // WebP only where the webview writes it; a remembered WebP elsewhere converts to PNG.
  const formats = OUTPUT_KINDS.filter((k) => k !== 'webp' || canEncode('webp'));
  const format = formats.includes(state.format) ? state.format : 'png';
  const options = useMemo(
    () => settleOptions({ format, quality: state.quality, resize: state.resize, width: state.width, height: state.height, scale: state.scale }),
    [format, state.quality, state.resize, state.width, state.height, state.scale],
  );
  const key = optionsKey(options);
  const pending = state.items.some((i) => state.results[i.id]?.key !== key);
  const busy = useConversion(options, key, pending, patch);

  const rows = state.items.map((item) => {
    const result = state.results[item.id];
    return { item, source: state.sources[item.id], outcome: result?.key === key ? result.outcome : null };
  });
  const sum = totals(rows.map((r) => ({ before: r.item.file.size, after: r.outcome ? (r.outcome.ok ? r.outcome.blob.size : null) : undefined })));
  const done = rows.flatMap((r) => (r.outcome?.ok ? [{ item: r.item, outcome: r.outcome }] : []));
  const hasGif = rows.some((r) => (r.source ? r.source.kind : kindOfMime(r.item.file.type)) === 'gif');

  const add = (files: File[]) => {
    const { items } = current();
    const room = roomFor(items.length, files.length);
    if (room < files.length) toast({ title: t.tooMany(MAX_IMAGES, files.length - room), variant: 'error' });
    if (room > 0) patch({ items: [...items, ...files.slice(0, room).map((file) => ({ id: newId(), file }))] });
  };
  // Removing an image makes room: the ones that waited for it are converted again.
  const remove = (id: string) => {
    const now = current();
    const { [id]: _source, ...sources } = now.sources;
    const results = Object.fromEntries(Object.entries(now.results).filter(([rid, r]) => rid !== id && !isFull(r.outcome)));
    patch({ items: now.items.filter((i) => i.id !== id), sources, results });
  };
  const saveAll = () =>
    void saveFilesToFolder(done.map(({ item, outcome }) => ({ name: outputFile(item.file.name, outcome.kind).name, data: outcome.blob })));

  const hints = [
    format === 'jpeg' && t.hints.jpeg,
    state.resize === 'fit' && t.hints.fit,
    state.resize === 'scale' && t.hints.scale,
    hasGif && t.hints.gif,
    t.hints.metadata,
    formats.length < OUTPUT_KINDS.length && t.hints.noWebp,
  ].filter(Boolean);

  let summary = '';
  if (pending) summary = t.progress(sum.done + sum.failed, rows.length);
  else {
    if (sum.done > 0) summary = t.totals(sum.done, size(sum.before), size(sum.after), percentChange(sizeChange(sum.before, sum.after)));
    if (sum.failed > 0) summary = `${summary ? `${summary} ` : ''}${t.failed(sum.failed)}`;
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <OptionBar>
          <Choice label={t.format} value={format} options={formats.map((k) => ({ value: k, label: kindName(k) }))} onChange={(next) => patch({ format: next })} />
          {isLossy(format) && (
            <NumberOption label={t.quality} value={state.quality} min={MIN_QUALITY} max={MAX_QUALITY} onChange={(quality) => patch({ quality })} />
          )}
          <Choice label={t.resize} value={state.resize} options={RESIZES.map((r) => ({ value: r, label: t.resizes[r] }))} onChange={(resize) => patch({ resize })} />
          {state.resize === 'fit' && (
            <>
              <NumberOption label={t.maxWidth} value={state.width} min={MIN_SIDE} max={MAX_SIDE} onChange={(width) => patch({ width })} className="w-24" />
              <NumberOption label={t.maxHeight} value={state.height} min={MIN_SIDE} max={MAX_SIDE} onChange={(height) => patch({ height })} className="w-24" />
            </>
          )}
          {state.resize === 'scale' && (
            <NumberOption label={t.percent} value={state.scale} min={MIN_SCALE} max={MAX_SCALE} onChange={(scale) => patch({ scale })} />
          )}
        </OptionBar>
        <p className="wd-text-caption max-w-prose text-ink-muted">{hints.join(' ')}</p>
      </div>

      <DropZone onFiles={add} kinds={IMAGE_FILES} multiple paste>
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <OpenFileButton onFiles={add} accept="image/*" label={t.addImages} />
            {rows.length === 0 ? (
              <span className="wd-text-pencil-note text-ink-muted">{t.dropHint}</span>
            ) : (
              <>
                <Button variant="primary" disabled={pending || done.length === 0} onClick={saveAll}>
                  {S.tools.saveAll}
                </Button>
                <PaneButton onClick={() => patch({ items: [], sources: {}, results: {} })}>{t.clearAll}</PaneButton>
              </>
            )}
          </div>
          {rows.length === 0 ? (
            <p className="wd-text-body text-ink-muted">{t.empty}</p>
          ) : (
            <>
              <p role="status" className="wd-text-body text-ink">
                {summary}
              </p>
              <ul aria-label={t.list} className="flex flex-col">
                {rows.map((r) => (
                  <ImageRow
                    key={r.item.id}
                    item={r.item}
                    source={r.source}
                    outcome={r.outcome}
                    format={format}
                    busy={busy === r.item.id}
                    onRemove={() => remove(r.item.id)}
                  />
                ))}
              </ul>
            </>
          )}
        </div>
      </DropZone>
    </div>
  );
}
