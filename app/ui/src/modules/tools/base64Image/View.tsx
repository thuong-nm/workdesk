import { useDeferredValue, useEffect, useId, useMemo, useState, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Button } from '@/components/ui/Button';
import { BlobImage } from '../components/BlobImage';
import { DropZone, FileInfo, IMAGE_FILES, OpenFileButton } from '../components/FilePick';
import { Choice, OptionBar, Panes, SelectOption } from '../components/Options';
import { CopyButton, PaneButton, TextPane } from '../components/TextPane';
import { base64ToBytes, bytesToBase64 } from '../lib/bytes';
import { saveFile } from '../lib/files';
import { decodeImage, IMAGE_KINDS, ImageError, type ImageErrorCode } from '../lib/image';
import { formatBytes, position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import {
  identifyImage,
  imageFileType,
  imageSaveAs,
  overhead,
  parseImageText,
  shownPart,
  SNIPPET_FORMATS,
  snippet,
  textSaveName,
  whyNotShown,
  type ImageFileType,
  type SnippetFormat,
} from './logic';

type Direction = 'toBase64' | 'toImage';

const DEFAULTS = { direction: 'toBase64' as Direction, format: 'dataUri' as SnippetFormat, file: null as File | null, input: '' };
const PERSIST = ['direction', 'format'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { direction: ['toBase64', 'toImage'], format: SNIPPET_FORMATS };

// The examples: a 48 × 48 PNG (a tick on a highlighter square, transparent around it) to encode, and a small SVG as a
// data URI to decode.
const SAMPLE_PNG =
  'iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAMAAABg3Am1AAAACVBMVEUAAAD/4nomIh8nS+fMAAAAA3RSTlMA//9EUNYhAAAAqklEQVR42t2V0QqAMAhF0///6CBaNXev8wYR5VPUOWObpsvys3ASGk2c7a2RAEpCH04QzGaGxgfjcWHC758vRi60C68K3lJUFFwUTl4S6oe+8CXBRaHjC0LPI6EXAw+E8A8FfhSGBYcFoOBkQ2xLDp6zQ591M3YFdK2NQzzOQ9eLrCAY51mmZcEYz2uJ8EnxkTabVCuuXqExvdAq9XavDxR5ZOlD8cbY/W6sXKUHuWuVXGwAAAAASUVORK5CYII=';
const SAMPLE_URI =
  'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI5NiIgaGVpZ2h0PSI2NCIgdmlld0JveD0iMCAwIDk2IDY0Ij48cmVjdCB4PSI0IiB5PSI0IiB3aWR0aD0iODgiIGhlaWdodD0iNTYiIHJ4PSIxMCIgZmlsbD0iI2E5ZDRmZiIgc3Ryb2tlPSIjMjYyMjFmIiBzdHJva2Utd2lkdGg9IjMiLz48cGF0aCBkPSJNMzAgMzNsMTIgMTIgMjQtMjYiIGZpbGw9Im5vbmUiIHN0cm9rZT0iIzI2MjIxZiIgc3Ryb2tlLXdpZHRoPSI2IiBzdHJva2UtbGluZWNhcD0icm91bmQiIHN0cm9rZS1saW5lam9pbj0icm91bmQiLz48L3N2Zz4=';

function sampleFile(): File {
  const decoded = base64ToBytes(SAMPLE_PNG);
  return new File(decoded.ok ? [new Uint8Array(decoded.bytes)] : [], 'example.png', { type: 'image/png' });
}

const percent = (fraction: number) => new Intl.NumberFormat(dateLocale(), { style: 'percent', maximumFractionDigits: 0 }).format(fraction);

/** What the webview made of an image: its pixel size, or why it has none. */
interface ImageInfo {
  blob: Blob;
  size: { width: number; height: number } | null;
  problem: ImageErrorCode | null;
}

/** Decodes `blob` once to learn its pixel size (the decoded image is let go at once); `null` until it is known. */
function useImageInfo(blob: Blob): ImageInfo | null {
  const [info, setInfo] = useState<ImageInfo | null>(null);
  useEffect(() => {
    let stale = false;
    decodeImage(blob).then(
      (decoded) => {
        decoded.close();
        if (!stale) setInfo({ blob, size: { width: decoded.width, height: decoded.height }, problem: null });
      },
      (e: unknown) => {
        if (!stale) setInfo({ blob, size: null, problem: e instanceof ImageError ? e.code : 'undecodable' });
      },
    );
    return () => {
      stale = true;
    };
  }, [blob]);
  return info?.blob === blob ? info : null;
}

/** The image on the sunken paper (or why it can't be shown), then its format, pixel size and size. */
function ImagePanel({ blob, type, bytes, note, action }: { blob: Blob; type: ImageFileType; bytes: number; note?: string | null; action?: ReactNode }) {
  const t = S.tool.base64Image;
  const info = useImageInfo(blob);
  const name = type.kind ? IMAGE_KINDS[type.kind].name : type.mime;
  const hidden = info?.problem === 'undecodable';
  let pixels: string | null = t.measuring;
  if (info?.size) pixels = t.pixels(info.size.width, info.size.height);
  else if (info?.problem === 'noSize') pixels = t.noFixedSize;
  else if (info) pixels = null;
  const rows = [
    { label: t.kind, value: type.kind ? `${name} · ${type.mime}` : type.mime },
    ...(pixels === null ? [] : [{ label: t.pixelSize, value: pixels }]),
    { label: t.size, value: formatBytes(bytes, dateLocale()) },
  ];
  return (
    <section aria-label={t.preview} className="flex min-w-0 flex-col gap-3">
      <div className="flex min-h-24 items-center justify-center rounded-sketch-2 border-thin border-ink-faint bg-surface-sunken p-3">
        {hidden ? (
          <p className="wd-text-body max-w-prose text-ink-muted">{whyNotShown(type.kind) === 'cantShow' ? t.cantShow(name) : t.damaged(name)}</p>
        ) : (
          info && <BlobImage blob={blob} alt={t.previewAlt} className="max-h-72 max-w-full object-contain" />
        )}
      </div>
      <dl aria-label={t.details} className="flex flex-col">
        {rows.map((r) => (
          <div key={r.label} className="flex flex-wrap items-baseline gap-x-4 border-b-thin border-ink-faint py-1">
            <dt className="wd-text-pencil-note w-32 shrink-0 text-ink-muted">{r.label}</dt>
            <dd className="wd-text-body min-w-0 break-words text-ink">{r.value}</dd>
          </div>
        ))}
      </dl>
      {note && <p className="wd-text-caption text-ink-muted">{note}</p>}
      {action && <div>{action}</div>}
    </section>
  );
}

/**
 * The text made from an image. A big one shows only its beginning (a textarea with megabytes in it would hang the
 * window); Copy and Save… always take all of it.
 */
function OutputPane({ text, bytes, saveName }: { text: string; bytes: number; saveName: string }) {
  const t = S.tool.base64Image;
  const id = useId();
  const shown = shownPart(text);
  return (
    <div className="flex min-w-0 flex-col">
      <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
        <label htmlFor={id} className="field-label mb-0">
          {S.tools.output}
        </label>
        <span className="wd-text-pencil-note text-ink-muted">{`${t.chars(text.length)} · ${t.overhead(percent(overhead(text.length, bytes)))}`}</span>
        <div className="ml-auto flex flex-wrap items-center">
          <PaneButton onClick={() => void saveFile(saveName, text, [{ name: t.textFile, extensions: ['txt'] }])}>{S.tools.save}</PaneButton>
          <CopyButton text={text} />
        </div>
      </div>
      <textarea
        id={id}
        value={shown}
        readOnly
        rows={12}
        spellCheck={false}
        className="wd-text-code block w-full resize-y break-all rounded-swash border border-field-line bg-surface-sunken p-3 text-ink focus:shadow-sketch"
      />
      {shown.length < text.length && <p className="wd-text-caption mt-1 text-ink-muted">{t.shownPart(shown.length, text.length)}</p>}
    </div>
  );
}

type Encoded = { ok: true; type: ImageFileType; base64: string; blob: Blob } | { ok: false; error: 'read' | 'notImage' };

/** A file's base64, after checking by its bytes that it is an image. */
async function encodeFile(file: File): Promise<Encoded> {
  let bytes: Uint8Array;
  try {
    bytes = new Uint8Array(await file.arrayBuffer());
  } catch {
    return { ok: false, error: 'read' };
  }
  const type = imageFileType(bytes.subarray(0, 4096), file.type);
  if (!type) return { ok: false, error: 'notImage' };
  // The preview needs the type the bytes say: an SVG only draws as image/svg+xml.
  const blob = file.type === type.mime ? file : new Blob([file], { type: type.mime });
  return { ok: true, type, base64: bytesToBase64(bytes), blob };
}

/** `file` encoded (in the background); `null` while it is read. */
function useEncoded(file: File | null): Encoded | null {
  const [done, setDone] = useState<{ file: File; result: Encoded } | null>(null);
  useEffect(() => {
    if (!file) return;
    let stale = false;
    void encodeFile(file).then((result) => {
      if (!stale) setDone({ file, result });
    });
    return () => {
      stale = true;
    };
  }, [file]);
  return file && done?.file === file ? done.result : null;
}

/** Image → Base64: an image opened, dropped or pasted becomes a data URI (or base64, or a snippet holding one). */
function ToBase64({ file, format, onFile }: { file: File | null; format: SnippetFormat; onFile: (file: File | null) => void }) {
  const t = S.tool.base64Image;
  const encoded = useEncoded(file);
  const text = useMemo(() => (encoded?.ok ? snippet(format, encoded.type.mime, encoded.base64) : ''), [encoded, format]);
  return (
    <DropZone onFiles={(files) => onFile(files[0])} kinds={IMAGE_FILES} paste>
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center gap-3">
          <OpenFileButton onFile={onFile} accept="image/*" />
          <PaneButton onClick={() => onFile(sampleFile())}>{S.tools.sample}</PaneButton>
          {file ? <FileInfo file={file} /> : <span className="wd-text-pencil-note text-ink-muted">{S.tools.dropImageHint}</span>}
          {file && <PaneButton onClick={() => onFile(null)}>{S.tools.clear}</PaneButton>}
        </div>
        {!file && <p className="wd-text-body text-ink-muted">{t.noFile}</p>}
        {file && !encoded && (
          <p role="status" className="wd-text-body text-ink-muted">
            {t.reading}
          </p>
        )}
        {file && encoded && !encoded.ok && (
          <p role="alert" className="wd-text-body text-danger">
            {encoded.error === 'read' ? t.errors.readFile(file.name) : t.errors.notImageFile(file.name)}
          </p>
        )}
        {file && encoded?.ok && (
          <Panes>
            <ImagePanel blob={encoded.blob} type={encoded.type} bytes={file.size} />
            <OutputPane text={text} bytes={file.size} saveName={textSaveName(file.name)} />
          </Panes>
        )}
      </div>
    </DropZone>
  );
}

/** Base64 → Image: a data URI or base64 pasted becomes the image, previewed and saved as the kind its bytes are. */
function ToImage({ input, onInput }: { input: string; onInput: (input: string) => void }) {
  const t = S.tool.base64Image;
  const text = useDeferredValue(input);
  const parsed = useMemo(() => parseImageText(text), [text]);
  const image = useMemo(() => {
    if (!parsed?.ok) return null;
    const identified = identifyImage(parsed.bytes, parsed.declared);
    if (!identified.ok) return identified;
    const { mime } = IMAGE_KINDS[identified.kind];
    // The decoder made the bytes in an ArrayBuffer of their own: no copy is needed to wrap them.
    const blob = new Blob([parsed.bytes as Uint8Array<ArrayBuffer>], { type: mime });
    return { ...identified, bytes: parsed.bytes, type: { kind: identified.kind, mime }, blob };
  }, [parsed]);

  let error: string | undefined;
  if (parsed && !parsed.ok) {
    if (parsed.error === 'badChar') {
      const { line, column } = position(text, parsed.index);
      error = S.tools.errorAt(line, column, S.tool.base64Text.errors.badChar(parsed.char));
    } else if (parsed.error === 'badLength') error = S.tool.base64Text.errors.badLength;
    else error = t.errors[parsed.error];
  } else if (image && !image.ok) {
    error = image.error === 'text' ? t.errors.text(image.excerpt) : t.errors.notImage;
  }

  const save = () => {
    if (!image?.ok) return;
    const { name, filters } = imageSaveAs(image.kind);
    void saveFile(name, image.bytes, filters);
  };

  return (
    <Panes>
      <TextPane
        label={S.tools.input}
        value={input}
        onChange={onInput}
        placeholder={t.placeholder}
        sample={SAMPLE_URI}
        error={error}
        hint={t.decodeHint}
      />
      {image?.ok ? (
        <ImagePanel
          blob={image.blob}
          type={image.type}
          bytes={image.bytes.length}
          note={image.mismatch && t.mismatch(image.mismatch, IMAGE_KINDS[image.kind].name)}
          action={
            <Button variant="primary" onClick={save}>
              {t.saveImage}
            </Button>
          }
        />
      ) : (
        <div className="flex min-h-24 items-center justify-center rounded-sketch-2 border-thin border-ink-faint bg-surface-sunken p-3">
          <p className="wd-text-body text-ink-muted">{t.empty}</p>
        </div>
      )}
    </Panes>
  );
}

/**
 * Base64 Image: an image (opened, dropped or pasted) as a data URI, bare base64 or a CSS / HTML / Markdown snippet;
 * and base64 or a data URI back into the image, to see and save. What the bytes are decides the type, whatever a file
 * name or a data URI says.
 */
export default function Base64ImageTool() {
  const t = S.tool.base64Image;
  const [state, patch] = useToolState('base64Image', DEFAULTS, PERSIST, CHOICES);
  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={state.direction}
          options={[
            { value: 'toBase64', label: t.toBase64 },
            { value: 'toImage', label: t.toImage },
          ]}
          onChange={(direction) => patch({ direction })}
        />
        {state.direction === 'toBase64' && (
          <SelectOption
            label={t.format}
            value={state.format}
            options={SNIPPET_FORMATS.map((f) => ({ value: f, label: t.formats[f] }))}
            onChange={(format) => patch({ format })}
          />
        )}
      </OptionBar>
      {state.direction === 'toBase64' ? (
        <ToBase64 file={state.file} format={state.format} onFile={(file) => patch({ file })} />
      ) : (
        <ToImage input={state.input} onInput={(input) => patch({ input })} />
      )}
    </div>
  );
}
