import { useCallback, useDeferredValue, useEffect, useId, useMemo, useRef, useState } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Icon, type IconName } from '@/components/sketch/Icon';
import { TextInput } from '@/components/ui/Field';
import { FileInfo, OpenFileButton } from '../components/FilePick';
import { Choice, OptionBar, Panes } from '../components/Options';
import { CopyIconButton, PaneButton, TextPane } from '../components/TextPane';
import { utf8Encode } from '../lib/bytes';
import { formatBytes } from '../lib/text';
import { useToolState, type ToolChoices } from '../store';
import { algorithmLabel, algorithmsFor, checkExpected, formatDigest, hashBytes, type Check, type Digests, type OutputFormat } from './logic';
import { Progress } from '../components/Progress';
import { HashRunner } from './runner';

type Source = 'text' | 'file';

/** A file's finished hashes, for the key they were made with: coming back to the tool shows them without a rerun. */
interface FileHash {
  file: File;
  key: string;
  digests: Digests;
}

const DEFAULTS = {
  source: 'text' as Source,
  format: 'hex' as OutputFormat,
  text: '',
  key: '',
  expected: '',
  file: null as File | null,
  fileHash: null as FileHash | null,
};
const PERSIST = ['source', 'format'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { source: ['text', 'file'], format: ['hex', 'hexUpper', 'base64'] };

const SAMPLE = 'The quick brown fox jumps over the lazy dog';
/** A file is hashed again this long after the key stops changing. */
const DEBOUNCE_MS = 250;

const noAutocorrect = { spellCheck: false, autoCapitalize: 'off', autoCorrect: 'off', autoComplete: 'off' } as const;

/** Why a file's hashing ended without a result: Cancel, or the file could not be read. */
interface Halt {
  file: File;
  key: string;
  why: 'stopped' | 'failed';
}

/**
 * Hashes `file` with `key` in a worker whenever either changes, unless `done` already holds that result or the run
 * was halted; the result goes to `onDone`. Returns the progress of the run under way and how to stop or restart it.
 */
function useFileHash(file: File | null, key: string, done: FileHash | null, onDone: (hash: FileHash) => void) {
  const runner = useRef<HashRunner | null>(null);
  const [progress, setProgress] = useState<{ file: File; key: string; fraction: number } | null>(null);
  const [halt, setHalt] = useState<Halt | null>(null);

  useEffect(() => {
    const r = new HashRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  const fresh = !!file && done?.file === file && done.key === key;
  const halted = !!file && halt?.file === file && halt.key === key ? halt.why : null;

  useEffect(() => {
    const r = runner.current;
    if (!r || !file || fresh || halted) return;
    const timer = setTimeout(
      () =>
        r.run(
          file,
          key ? utf8Encode(key) : null,
          (fraction) => setProgress({ file, key, fraction }),
          (outcome) => {
            if (outcome.kind === 'done') onDone({ file, key, digests: outcome.digests });
            else setHalt({ file, key, why: 'failed' });
          },
        ),
      DEBOUNCE_MS,
    );
    return () => {
      clearTimeout(timer);
      r.cancel();
    };
  }, [file, key, fresh, halted, onDone]);

  return {
    running: !!file && !fresh && !halted,
    fraction: progress?.file === file && progress.key === key ? progress.fraction : 0,
    halted,
    stop: () => file && setHalt({ file, key, why: 'stopped' }),
    restart: () => setHalt(null),
  };
}

/** What the comparison says, how it looks, and its icon (the non-colour cue). */
function compareMessage(check: Check, keyed: boolean): { text: string; tone: string; icon: IconName } {
  const t = S.tool.hash.compare;
  if (check.kind === 'match') return { text: t.match(algorithmLabel(check.algorithm, keyed)), tone: 'text-pen-green', icon: 'check' };
  if (check.kind === 'invalid') return { text: t.invalid, tone: 'text-danger', icon: 'close' };
  const size = check.hexDigits !== null ? t.hexDigits(check.hexDigits) : t.bytes(check.bytes);
  const names = check.like.map((a) => algorithmLabel(a, keyed)).join(t.or);
  const text = check.like.length > 0 ? t.like(size, names) : t.none(size);
  return { text: keyed ? `${text} ${t.keyed}` : text, tone: 'text-danger', icon: 'close' };
}

/** Every algorithm's value as a row with its Copy button; the one that matches the expected value is marked. */
function DigestRows({ digests, keyed, format, matched, labelledBy }: {
  digests: Digests;
  keyed: boolean;
  format: OutputFormat;
  matched: string | null;
  labelledBy: string;
}) {
  const t = S.tool.hash;
  return (
    <dl aria-labelledby={labelledBy} className="flex flex-col">
      {algorithmsFor(keyed).map((a) => {
        const digest = digests[a];
        if (!digest) return null;
        const label = algorithmLabel(a, keyed);
        const value = formatDigest(digest, format);
        return (
          <div key={a} className="flex min-h-control-sm items-center gap-x-4 border-b-thin border-ink-faint py-1">
            <dt className="wd-text-pencil-note w-32 shrink-0 text-ink-muted">{label}</dt>
            <dd className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2">
              <span className="wd-text-code min-w-0 break-all text-ink">{value}</span>
              {matched === a && (
                <span className="wd-text-label inline-flex items-center gap-1 rounded-swash bg-highlight-green px-1 text-on-highlight">
                  <Icon name="check" className="size-4" />
                  {t.matches}
                </span>
              )}
            </dd>
            <CopyIconButton text={value} label={t.copyValue(label)} />
          </div>
        );
      })}
    </dl>
  );
}

/**
 * Hash & Checksum: MD5, SHA-1, SHA-2, SHA-3 and CRC32 of text or a file (hashed in a worker, with progress), or their
 * HMACs with a key, in hex or base64; an expected value is checked against all of them.
 */
export default function HashTool() {
  const t = S.tool.hash;
  const [state, patch] = useToolState('hash', DEFAULTS, PERSIST, CHOICES);
  const text = useDeferredValue(state.text);
  const key = useDeferredValue(state.key);
  const isFile = state.source === 'file';
  const ids = { key: useId(), expected: useId(), results: useId() };

  const textHash = useMemo(() => {
    if (isFile) return null;
    const bytes = utf8Encode(text);
    return { digests: hashBytes(bytes, key ? utf8Encode(key) : null), size: bytes.length };
  }, [isFile, text, key]);
  const onFileHash = useCallback((fileHash: FileHash) => patch({ fileHash }), [patch]);
  const file = isFile ? state.file : null;
  const job = useFileHash(file, key, state.fileHash, onFileHash);

  const fileDone = file && state.fileHash?.file === file && state.fileHash.key === key ? state.fileHash : null;
  const digests = isFile ? (fileDone?.digests ?? null) : (textHash?.digests ?? null);
  const keyed = key.length > 0;
  const size = isFile ? (file?.size ?? 0) : (textHash?.size ?? 0);
  const check = useMemo(() => (digests ? checkExpected(state.expected, digests) : null), [digests, state.expected]);
  const message = check ? compareMessage(check, keyed) : null;

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.source}
          value={state.source}
          options={[
            { value: 'text', label: t.text },
            { value: 'file', label: t.file },
          ]}
          onChange={(source) => patch({ source })}
        />
        <Choice
          label={t.outputFormat}
          value={state.format}
          options={[
            { value: 'hex', label: t.hexLower },
            { value: 'hexUpper', label: t.hexUpper },
            { value: 'base64', label: t.base64 },
          ]}
          onChange={(format) => patch({ format })}
        />
      </OptionBar>

      {isFile ? (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <OpenFileButton onFile={(picked) => patch({ file: picked, fileHash: null })} />
            {file && <FileInfo file={file} />}
            {file && <PaneButton onClick={() => patch({ file: null, fileHash: null })}>{S.tools.clear}</PaneButton>}
          </div>
          {!file && <p className="wd-text-body text-ink-muted">{t.noFile}</p>}
          {job.running && <Progress label={t.progress} fraction={job.fraction} onCancel={job.stop} />}
          {job.halted && (
            <div className="flex flex-wrap items-center gap-2">
              <p role={job.halted === 'failed' ? 'alert' : 'status'} className={cn('wd-text-body', job.halted === 'failed' ? 'text-danger' : 'text-ink-muted')}>
                {job.halted === 'failed' ? t.errors.read : t.stopped}
              </p>
              <PaneButton onClick={job.restart}>{t.hashAgain}</PaneButton>
            </div>
          )}
        </div>
      ) : (
        <TextPane
          label={S.tools.input}
          value={state.text}
          onChange={(value) => patch({ text: value })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          mono={false}
          rows={6}
          hint={t.inputHint}
        />
      )}

      <Panes>
        <div className="flex min-w-0 flex-col">
          <label htmlFor={ids.key} className="field-label">
            {t.key}
          </label>
          <TextInput
            id={ids.key}
            value={state.key}
            placeholder={t.keyPlaceholder}
            onChange={(e) => patch({ key: e.target.value })}
            className="font-mono"
            {...noAutocorrect}
          />
          <p className="wd-text-caption mt-1 text-ink-muted">{t.keyHint}</p>
        </div>
        <div className="flex min-w-0 flex-col">
          <label htmlFor={ids.expected} className="field-label">
            {t.expected}
          </label>
          <TextInput
            id={ids.expected}
            value={state.expected}
            placeholder={t.expectedPlaceholder}
            onChange={(e) => patch({ expected: e.target.value })}
            aria-invalid={check && check.kind !== 'match' ? true : undefined}
            aria-describedby={`${ids.expected}-status`}
            className="font-mono"
            {...noAutocorrect}
          />
          <p id={`${ids.expected}-status`} role="status" className={cn('wd-text-body-strong mt-1 flex items-start gap-2', message?.tone)}>
            {message && <Icon name={message.icon} className="mt-half size-4 shrink-0" />}
            {message?.text}
          </p>
          {!message && <p className="wd-text-caption text-ink-muted">{t.expectedHint}</p>}
        </div>
      </Panes>

      {digests && (
        <section className="flex flex-col">
          <div className="mb-1 flex min-h-control-sm flex-wrap items-center gap-x-2">
            <h3 id={ids.results} className="field-label mb-0">
              {keyed ? t.hmacResults : t.results}
            </h3>
            <span className="wd-text-pencil-note text-ink-muted">{t.of(formatBytes(size, dateLocale()))}</span>
          </div>
          <DigestRows
            digests={digests}
            keyed={keyed}
            format={state.format}
            matched={check?.kind === 'match' ? check.algorithm : null}
            labelledBy={ids.results}
          />
        </section>
      )}
    </div>
  );
}
