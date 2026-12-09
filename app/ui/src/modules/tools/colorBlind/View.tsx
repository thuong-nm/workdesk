import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { DropZone, FileInfo, IMAGE_FILES, OpenFileButton } from '../components/FilePick';
import { Choice, OptionBar, SelectOption } from '../components/Options';
import { PaneButton } from '../components/TextPane';
import { saveFile } from '../lib/files';
import { canvasToBlob, decodeImage, ImageError, imagePixels, type DecodedImage } from '../lib/image';
import { imageProblem, imageProblemText, type ImageProblem } from '../lib/imageProblem';
import { useToolState, type ToolChoices } from '../store';
import { DEFICIENCIES, MAX_SIDE, SEVERITIES, simulatedName, type Deficiency } from './logic';
import { SimulationRunner } from './runner';

const DEFAULTS = {
  deficiency: 'deutan' as Deficiency,
  severity: 100,
  file: null as File | null,
};
const PERSIST = ['deficiency', 'severity'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { deficiency: DEFICIENCIES, severity: SEVERITIES };

/** Another type or severity is simulated this long after the last change (a quick run of clicks runs once). */
const DEBOUNCE_MS = 120;
const PNG = [{ name: 'PNG', extensions: ['png'] }];

/** The image opened: decoded (for the original on screen) and its pixels, shrunk to MAX_SIDE at most. */
interface Source {
  file: File;
  image: DecodedImage;
  pixels: ImageData;
}

/** An image that would not open, with what its first bytes say it is. */
interface Problem extends ImageProblem {
  file: File;
}

/** A simulation of `source`; `pixels` null when it failed. */
interface Result {
  source: Source;
  deficiency: Deficiency;
  severity: number;
  pixels: Uint8ClampedArray<ArrayBuffer> | null;
}

/** "Deuteranopia", "Deuteranomaly (60%)". */
function conditionName(deficiency: Deficiency, severity: number): string {
  const t = S.tool.colorBlind;
  const full = severity >= 100;
  return t.condition(full ? t.names[deficiency].full : t.names[deficiency].partial, full ? null : severity);
}

const problemOf = async (file: File, error: unknown): Promise<Problem> => ({ file, ...(await imageProblem(file, error)) });

/** The simulated pixels on a canvas, sized like the original beside it. */
function SimulatedCanvas({ pixels, width, height, label, canvasRef }: {
  pixels: Uint8ClampedArray<ArrayBuffer>;
  width: number;
  height: number;
  label: string;
  canvasRef: RefObject<HTMLCanvasElement>;
}) {
  useEffect(() => {
    canvasRef.current?.getContext('2d')?.putImageData(new ImageData(pixels, width, height), 0, 0);
  }, [canvasRef, pixels, width, height]);
  return <canvas ref={canvasRef} width={width} height={height} role="img" aria-label={label} className="block h-auto max-h-prose max-w-full" />;
}

function Figure({ caption, children }: { caption: string; children: ReactNode }) {
  return (
    <figure className="flex min-w-0 flex-col gap-1">
      <figcaption className="wd-text-pencil-note text-ink-muted">{caption}</figcaption>
      <div className="flex justify-center rounded-sketch-2 bg-surface-sunken p-2">{children}</div>
    </figure>
  );
}

/**
 * Color Blind Simulator: an image beside itself as seen with protanopia, deuteranopia, tritanopia or achromatopsia,
 * or a milder form of one; changing either option simulates again, in a worker. The result saves as a PNG.
 */
export default function ColorBlindTool() {
  const t = S.tool.colorBlind;
  const [state, patch] = useToolState('colorBlind', DEFAULTS, PERSIST, CHOICES);
  const { file, deficiency, severity } = state;
  const runner = useRef<SimulationRunner | null>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [source, setSource] = useState<Source | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    const r = new SimulationRunner();
    runner.current = r;
    return () => r.dispose();
  }, []);

  // Decode the file and take its pixels; the decoded image is closed when the file changes or the tool closes.
  useEffect(() => {
    if (!file) return;
    let live = true;
    let image: DecodedImage | null = null;
    decodeImage(file).then(
      (decoded) => {
        if (!live) return decoded.close();
        image = decoded;
        try {
          setSource({ file, image: decoded, pixels: imagePixels(decoded, MAX_SIDE) });
        } catch (e) {
          setProblem({ file, code: e instanceof ImageError ? e.code : 'tooBig', sniffed: null });
        }
      },
      (e: unknown) => void problemOf(file, e).then((p) => live && setProblem(p)),
    );
    return () => {
      live = false;
      image?.close();
    };
  }, [file]);

  const current = file && source?.file === file ? source : null;
  const failure = file && problem?.file === file ? problem : null;

  useEffect(() => {
    const r = runner.current;
    if (!r || !current) return;
    const { data, width, height } = current.pixels;
    const timer = setTimeout(
      () => r.run({ data, width, height, deficiency, severity }, (pixels) => setResult({ source: current, deficiency, severity, pixels })),
      DEBOUNCE_MS,
    );
    return () => {
      clearTimeout(timer);
      r.cancel();
    };
  }, [current, deficiency, severity, attempt]);

  const shown = current && result?.source === current ? result : null;
  const running = !!current && (!shown || shown.deficiency !== deficiency || shown.severity !== severity);
  const shrunk = current && current.pixels.width !== current.image.width ? current : null;

  const save = () => {
    const canvas = canvasRef.current;
    if (!canvas || !current || !shown) return;
    const name = simulatedName(current.file.name, shown.deficiency, shown.severity);
    canvasToBlob(canvas, 'png').then(
      (blob) => saveFile(name, blob, PNG),
      () => toast({ title: S.tools.saveFailed, variant: 'error' }),
    );
  };

  return (
    <div className="flex flex-col gap-4">
      <OptionBar>
        <Choice
          label={t.deficiency}
          value={deficiency}
          options={DEFICIENCIES.map((d) => ({ value: d, label: t.deficiencies[d] }))}
          onChange={(next) => patch({ deficiency: next })}
        />
        <SelectOption
          label={t.severity}
          value={String(severity)}
          options={SEVERITIES.map((s) => ({ value: String(s), label: t.severityOption(s) }))}
          onChange={(next) => patch({ severity: Number(next) })}
          className="w-24"
        />
      </OptionBar>
      <div className="flex max-w-prose flex-col gap-1">
        <p className="wd-text-body-strong text-ink">{conditionName(deficiency, severity)}</p>
        <p className="wd-text-body text-ink">{t.affects[deficiency]}</p>
        <p className="wd-text-caption text-ink-muted">{t.severityHint}</p>
      </div>

      <DropZone onFiles={(files) => patch({ file: files[0] })} kinds={IMAGE_FILES} paste className="flex flex-col gap-4">
        <div className="flex flex-col gap-1">
          <div className="flex flex-wrap items-center gap-3">
            <OpenFileButton onFile={(picked) => patch({ file: picked })} accept="image/*" label={t.openImage} />
            {file && <FileInfo file={file} />}
            {file && <PaneButton onClick={() => patch({ file: null })}>{S.tools.clear}</PaneButton>}
          </div>
          {!file && (
            <p className="wd-text-body text-ink-muted">
              {t.noImage} {S.tools.dropImageHint}
            </p>
          )}
        </div>

        {failure && (
          <p role="alert" className="wd-text-body text-danger">
            {imageProblemText(failure)}
          </p>
        )}

        {current && (
          <div className="grid gap-4 wide:grid-cols-2">
            <Figure caption={t.original}>
              <img src={current.image.image.src} alt={t.original} className="block h-auto max-h-prose max-w-full" />
            </Figure>
            {shown?.pixels ? (
              <Figure caption={conditionName(shown.deficiency, shown.severity)}>
                <SimulatedCanvas
                  pixels={shown.pixels}
                  width={current.pixels.width}
                  height={current.pixels.height}
                  label={t.simulatedImage(conditionName(shown.deficiency, shown.severity))}
                  canvasRef={canvasRef}
                />
              </Figure>
            ) : (
              <div />
            )}
          </div>
        )}

        {running && (
          <p role="status" className="wd-text-body text-ink-muted">
            {t.working}
          </p>
        )}
        {shown && !shown.pixels && (
          <div className="flex flex-wrap items-center gap-2">
            <p role="alert" className="wd-text-body text-danger">
              {t.failed}
            </p>
            <PaneButton onClick={() => setAttempt((n) => n + 1)}>{t.tryAgain}</PaneButton>
          </div>
        )}
        {shown?.pixels && (
          <div className="flex flex-col gap-2">
            <div>
              <Button variant="primary" onClick={save}>
                {t.save}
              </Button>
            </div>
            {shrunk && (
              <p className="wd-text-caption text-ink-muted">{t.shrunk(shrunk.pixels.width, shrunk.pixels.height, shrunk.image.width, shrunk.image.height)}</p>
            )}
            <p className="wd-text-caption text-ink-muted">{t.method}</p>
          </div>
        )}
      </DropZone>
    </div>
  );
}
