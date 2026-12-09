import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Button } from '@/components/ui/Button';
import { FileInfo, OpenFileButton } from '../components/FilePick';
import { Choice, NumberOption, OptionBar, Panes } from '../components/Options';
import { IconPaneButton, PaneButton, TextPane } from '../components/TextPane';
import { Progress } from '../components/Progress';
import { utf8Decode } from '../lib/bytes';
import { saveFile } from '../lib/files';
import { formatBytes, position } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import {
  clampLevel,
  compressedFilter,
  compressedName,
  compressText,
  decompressedFilter,
  decompressedName,
  decompressText,
  DEFAULT_LEVEL,
  FORMATS,
  MAX_LEVEL,
  MIN_LEVEL,
  OTHER_NAMES,
  type Format,
  type GzipError,
  type GzipHeader,
  type GzipJob,
  type JobResult,
} from './logic';
import { GzipRunner } from './runner';

type Mode = 'compress' | 'decompress';
type Source = 'text' | 'file';

/** A file's finished result for the job that made it: coming back to the tool shows it without a rerun. */
interface FileResult {
  file: File;
  key: string;
  result: JobResult;
}

const DEFAULTS = {
  mode: 'compress' as Mode,
  source: 'text' as Source,
  format: 'gzip' as Format,
  level: DEFAULT_LEVEL,
  input: '',
  file: null as File | null,
  fileResult: null as FileResult | null,
};
const PERSIST = ['mode', 'source', 'format', 'level'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['compress', 'decompress'], source: ['text', 'file'], format: FORMATS };

const SAMPLE = '{"id": 42, "name": "Workdesk", "tags": ["board", "notes", "tools"], "note": "Xin chào! 你好! Xin chào! 你好! Xin chào! 你好!"}';
/** A decompressed file is shown when it is text of at most this many bytes. */
const PREVIEW_BYTES = 1_000_000;
/** A level being typed waits this long before the file is compressed again. */
const DEBOUNCE_MS = 150;

const percent = (fraction: number) => new Intl.NumberFormat(dateLocale(), { style: 'percent', maximumFractionDigits: 1 }).format(fraction);
const size = (bytes: number) => formatBytes(bytes, dateLocale());

/** "12.3 kB → 2.1 kB · compressed size: 17% of the original": from what went in to what came out. */
function sizesText(mode: Mode, inputSize: number, outputSize: number): string {
  const t = S.tool.gzip;
  const [original, compressed] = mode === 'compress' ? [inputSize, outputSize] : [outputSize, inputSize];
  const sizes = t.sizes(size(inputSize), size(outputSize));
  return original > 0 ? `${sizes} · ${t.ratio(percent(compressed / original))}` : sizes;
}

/** An error in words; `input` is the base64 typed (text mode), for where a bad character is. */
function errorText(error: GzipError, format: Format, source: Source, input: string): string {
  const t = S.tool.gzip;
  const e = t.errors;
  switch (error.code) {
    case 'wrongFormat':
      switch (error.found) {
        case 'gzip':
        case 'zlib':
        case 'deflate':
          return e[error.found];
        case 'zip':
          return e.zip;
        case 'base64':
          return source === 'file' ? e.base64File : e.base64Text;
        case 'text':
          return source === 'file' ? e.text : e.textFromBase64;
        case 'unknown':
          return format === 'deflate' ? e.corrupt : e.unknown(t.formats[format], t.magic[format], error.start);
        default:
          return e.other(OTHER_NAMES[error.found]);
      }
    case 'tooBig':
      return error.input ? e.tooBigInput(size(error.limit)) : source === 'text' ? e.tooBigText(size(error.limit)) : e.tooBigOutput(size(error.limit));
    case 'badChar': {
      const { line, column } = position(input, error.index);
      return S.tools.errorAt(line, column, S.tool.base64Text.errors.badChar(error.char));
    }
    case 'badLength':
      return S.tool.base64Text.errors.badLength;
    default:
      return e[error.code];
  }
}

/** The error, and when the data is in another format this tool reads, a button that switches to it. */
function ErrorMessage({ error, format, source, input, onFormat }: {
  error: GzipError;
  format: Format;
  source: Source;
  input: string;
  onFormat: (format: Format) => void;
}) {
  const t = S.tool.gzip;
  const other = error.code === 'wrongFormat' && FORMATS.find((f) => f === error.found && f !== format);
  return (
    <>
      {errorText(error, format, source, input)}
      {other && (
        <>
          {' '}
          <PaneButton onClick={() => onFormat(other)}>{t.useFormat(t.formats[other])}</PaneButton>
        </>
      )}
    </>
  );
}

/** What a gzip header kept (name, time), and gzip members or ignored bytes, as one line; empty when nothing. */
function headerNotes(header: GzipHeader | null, members: number, trailing: number): string {
  const t = S.tool.gzip;
  const notes: string[] = [];
  if (header?.name) notes.push(t.originalName(header.name));
  if (header?.mtime)
    notes.push(t.modified(new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(header.mtime * 1000))));
  if (members > 1) notes.push(t.members(members));
  if (trailing > 0) notes.push(t.trailing(size(trailing)));
  return notes.join(' · ');
}

/** Why a file's run ended without a result: Cancel. */
interface Halt {
  file: File;
  key: string;
}

/**
 * Runs `job` on `file` in a worker whenever either changes, unless `done` already holds that result or the run was
 * stopped; the result goes to `onDone`. Returns the progress of the run under way and how to stop or restart it.
 */
function useFileJob(file: File | null, key: string, job: GzipJob, done: FileResult | null, onDone: (result: FileResult) => void) {
  const runner = useRef<GzipRunner | null>(null);
  const [progress, setProgress] = useState<{ file: File; key: string; fraction: number } | null>(null);
  const [halt, setHalt] = useState<Halt | null>(null);

  useEffect(() => {
    const r = new GzipRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const fresh = !!file && done?.file === file && done.key === key;
  const halted = !!file && halt?.file === file && halt.key === key;

  useEffect(() => {
    const r = runner.current;
    if (!r || !file || fresh || halted) return;
    const timer = setTimeout(
      () =>
        r.run(
          file,
          job,
          (fraction) => setProgress({ file, key, fraction }),
          (result) => onDone({ file, key, result }),
        ),
      DEBOUNCE_MS,
    );
    return () => {
      clearTimeout(timer);
      r.cancel();
    };
  }, [file, key, job, fresh, halted, onDone]);

  return {
    running: !!file && !fresh && !halted,
    fraction: progress?.file === file && progress.key === key ? progress.fraction : 0,
    halted,
    stop: () => file && setHalt({ file, key }),
    restart: () => setHalt(null),
  };
}

/** A file's result: sizes, what the gzip header kept, Save, and the content when it is short text. */
function FileOutput({ file, mode, format, result }: { file: File; mode: Mode; format: Format; result: JobResult & { ok: true } }) {
  const t = S.tool.gzip;
  const name = mode === 'compress' ? compressedName(file.name, format) : decompressedName(file.name, format, result.header);
  const filters = mode === 'compress' ? [compressedFilter(format)] : decompressedFilter(name);
  const notes = mode === 'decompress' ? headerNotes(result.header, result.members, result.trailing) : '';
  const preview = useMemo(
    () => (mode === 'decompress' && result.bytes.length <= PREVIEW_BYTES ? utf8Decode(result.bytes) : null),
    [mode, result.bytes],
  );
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <p className="wd-text-body text-ink">{sizesText(mode, result.inputSize, result.bytes.length)}</p>
        {notes && <p className="wd-text-pencil-note text-ink-muted">{notes}</p>}
      </div>
      <div>
        <Button variant="primary" onClick={() => void saveFile(name, result.bytes, filters)}>
          {t.saveAs(name)}
        </Button>
      </div>
      {mode === 'decompress' && preview !== null && <TextPane label={t.content} value={preview} rows={10} mono={false} />}
      {mode === 'decompress' && preview === null && result.bytes.length > PREVIEW_BYTES && <p className="wd-text-caption text-ink-muted">{t.notShown}</p>}
    </div>
  );
}

/**
 * GZIP: compresses text (to base64) or a file (to save) with gzip, zlib or raw deflate at levels 1–9, and decompresses
 * them back; big files work in a worker with progress. Errors say when the data is cut off, damaged or in another
 * format, and which.
 */
export default function GzipTool() {
  const t = S.tool.gzip;
  const [state, patch] = useToolState('gzip', DEFAULTS, PERSIST, CHOICES);
  const { mode, source, format } = state;
  const level = clampLevel(state.level);
  const isFile = source === 'file';
  const input = useDeferredValue(state.input);

  // Text mode: small enough to do here, as it is typed.
  const result = useMemo(() => {
    if (isFile || (mode === 'compress' ? !input : !input.trim())) return null;
    return mode === 'compress' ? compressText(input, format, level) : decompressText(input, format);
  }, [isFile, mode, input, format, level]);
  const decompressSample = useMemo(() => {
    const packed = compressText(SAMPLE, format, DEFAULT_LEVEL);
    return packed.ok ? packed.output : '';
  }, [format]);

  // File mode: in the worker.
  const file = isFile ? state.file : null;
  const key = mode === 'compress' ? `compress ${format} ${level}` : `decompress ${format}`;
  const job = useMemo<GzipJob>(
    () =>
      mode === 'compress'
        ? { op: 'compress', format, level, filename: file?.name, mtime: file?.lastModified ?? 0 }
        : { op: 'decompress', format },
    [mode, format, level, file],
  );
  const onFileResult = useCallback((fileResult: FileResult) => patch({ fileResult }), [patch]);
  const run = useFileJob(file, key, job, state.fileResult, onFileResult);
  const fileDone = file && state.fileResult?.file === file && state.fileResult.key === key ? state.fileResult.result : null;

  const setFormat = (next: Format) => patch({ format: next });
  const saveText = () => {
    if (!result?.ok) return;
    const name = mode === 'compress' ? compressedName('text', format) : result.header?.name ? decompressedName('', format, result.header) : 'data.bin';
    void saveFile(name, result.bytes, mode === 'compress' ? [compressedFilter(format)] : decompressedFilter(name));
  };

  let outputHint: ReactNode;
  if (result?.ok) outputHint = result.binary ? t.binary(size(result.bytes.length)) : sizesText(mode, result.inputSize, result.bytes.length);

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={S.tools.mode}
          value={mode}
          options={[
            { value: 'compress', label: t.compress },
            { value: 'decompress', label: t.decompress },
          ]}
          onChange={(next) => patch({ mode: next })}
        />
        <Choice
          label={t.source}
          value={source}
          options={[
            { value: 'text', label: t.text },
            { value: 'file', label: t.file },
          ]}
          onChange={(next) => patch({ source: next })}
        />
        <Choice label={t.format} value={format} options={FORMATS.map((f) => ({ value: f, label: t.formats[f] }))} onChange={setFormat} />
        {mode === 'compress' && <NumberOption label={t.level} value={state.level} min={MIN_LEVEL} max={MAX_LEVEL} onChange={(next) => patch({ level: next })} />}
      </OptionBar>

      {isFile ? (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <OpenFileButton onFile={(picked) => patch({ file: picked, fileResult: null })} />
            {file && <FileInfo file={file} />}
            {file && <PaneButton onClick={() => patch({ file: null, fileResult: null })}>{S.tools.clear}</PaneButton>}
          </div>
          {!file && <p className="wd-text-body text-ink-muted">{t.noFile[mode]}</p>}
          {run.running && <Progress label={t.working[mode]} fraction={run.fraction} onCancel={run.stop} />}
          {run.halted && (
            <div className="flex flex-wrap items-center gap-2">
              <p role="status" className="wd-text-body text-ink-muted">
                {t.stopped}
              </p>
              <PaneButton onClick={run.restart}>{t.again}</PaneButton>
            </div>
          )}
          {file && fileDone?.ok && <FileOutput file={file} mode={mode} format={format} result={fileDone} />}
          {file && fileDone && !fileDone.ok && (
            <div className="flex flex-wrap items-center gap-2">
              <p role="alert" className="wd-text-body whitespace-pre-wrap text-danger">
                <ErrorMessage error={fileDone.error} format={format} source={source} input="" onFormat={setFormat} />
              </p>
              {(fileDone.error.code === 'read' || fileDone.error.code === 'failed') && (
                <PaneButton onClick={() => patch({ fileResult: null })}>{t.again}</PaneButton>
              )}
            </div>
          )}
        </div>
      ) : (
        <Panes>
          <TextPane
            label={S.tools.input}
            value={state.input}
            onChange={(text) => patch({ input: text })}
            placeholder={mode === 'compress' ? t.compressPlaceholder : t.decompressPlaceholder}
            sample={mode === 'compress' ? SAMPLE : decompressSample}
            mono={mode === 'decompress'}
            error={result && !result.ok ? <ErrorMessage error={result.error} format={format} source={source} input={input} onFormat={setFormat} /> : undefined}
            hint={mode === 'compress' ? t.compressHint : t.decompressHint}
          />
          <TextPane
            label={S.tools.output}
            value={result?.ok ? result.output : ''}
            mono={mode === 'compress'}
            hint={outputHint}
            actions={
              <>
                {(mode === 'compress' || (result?.ok && result.binary)) && (
                  <PaneButton disabled={!result?.ok} onClick={saveText}>
                    {S.tools.save}
                  </PaneButton>
                )}
                <IconPaneButton
                  icon="undo"
                  label={S.tools.swap}
                  disabled={!result?.ok || !result.output}
                  onClick={() => result?.ok && patch({ input: result.output, mode: mode === 'compress' ? 'decompress' : 'compress' })}
                />
              </>
            }
          />
        </Panes>
      )}
    </div>
  );
}
