import { useEffect, useRef, useState } from 'react';
import { api, errorMessage } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { DropZone, FileInfo, IMAGE_FILES, OpenFileButton } from '../components/FilePick';
import { Panes } from '../components/Options';
import { ResultList } from '../components/ResultList';
import { PaneButton, TextPane } from '../components/TextPane';
import { decodeImage, type DecodedImage } from '../lib/image';
import { imageProblem, imageProblemText } from '../lib/imageProblem';
import { contentOf, type Field } from './content';
import type { Found } from './read';
import { QrReader } from './runner';
import type { Patch, ReadOutcome, State } from './state';

/** An image that would not open, with what its first bytes say it is (HEIC, or no image at all). */
const badImage = async (file: Blob, error: unknown): Promise<ReadOutcome> => ({ kind: 'badImage', ...(await imageProblem(file, error)) });

/** A field's value in words: an open network's security, a hidden network. */
function fieldValue(f: Field): string {
  const t = S.tool.qrCode;
  if (f.key === 'security' && !f.value) return t.openNetwork;
  if (f.key === 'hidden') return t.yes;
  return f.value;
}

/** What was found: what kind of content it is and what it says, the text itself (to copy), and a link to open. */
function FoundCode({ found }: { found: Found }) {
  const t = S.tool.qrCode;
  const content = contentOf(found.text);
  const link = content.link;
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p role="status" className="wd-text-body-strong text-ink">
        {t.found(found.version)}
      </p>
      {found.text ? (
        <>
          <div className="flex min-h-control-sm flex-wrap items-center gap-x-2">
            <span className="wd-text-pencil-note text-ink-muted">{t.kind}</span>
            <span className="wd-text-body-strong text-ink">{t.kinds[content.kind]}</span>
            {link && (
              <PaneButton onClick={() => api.openUrl(link).catch((e) => toast({ title: S.common.openLinkFailed, description: errorMessage(e), variant: 'error' }))}>
                {t.openLink}
              </PaneButton>
            )}
          </div>
          {content.fields.length > 0 && (
            <ResultList label={t.kinds[content.kind]} rows={content.fields.map((f) => ({ label: t.fields[f.key], value: fieldValue(f) }))} />
          )}
          <TextPane label={t.content} value={found.text} rows={5} mono={false} hint={found.encoding ? t.encoding(found.encoding) : undefined} />
        </>
      ) : (
        <p className="wd-text-body text-ink-muted">{t.emptyCode}</p>
      )}
    </div>
  );
}

/** The image, with the code found outlined: a highlighter halo under an ink line, so it shows on dark and light. */
function ImagePreview({ src, found }: { src: string; found: { found: Found; width: number; height: number } | null }) {
  const t = S.tool.qrCode;
  const points = found?.found.corners.map((p) => `${p.x},${p.y}`).join(' ');
  return (
    <div className="flex justify-center rounded-sketch-2 bg-surface-sunken p-3">
      <div className="relative inline-block max-w-full">
        <img src={src} alt={found ? t.outline : t.image} className="block h-auto max-h-prose max-w-full" />
        {found && points && (
          <svg aria-hidden viewBox={`0 0 ${found.width} ${found.height}`} preserveAspectRatio="none" className="pointer-events-none absolute inset-0 size-full">
            <polygon points={points} className="fill-none stroke-accent" strokeWidth={7} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
            <polygon points={points} className="fill-none stroke-primary" strokeWidth={3} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
          </svg>
        )}
      </div>
    </div>
  );
}

/**
 * Read: an image opened, dropped or pasted is decoded here (the webview's decoder, so whatever it shows), scanned in
 * a worker, and shown with the code outlined next to what it holds. Nothing it holds is opened unless asked.
 */
export function ReadPane({ state, patch }: { state: State; patch: Patch }) {
  const t = S.tool.qrCode;
  const { file } = state;
  const reader = useRef<QrReader | null>(null);
  const [opened, setOpened] = useState<{ file: File; image: DecodedImage } | null>(null);

  useEffect(() => {
    const r = new QrReader();
    reader.current = r;
    return () => r.dispose();
  }, []);

  // Decode the file, for the preview and the scan; the decoded image is closed when the file changes or the tool closes.
  useEffect(() => {
    if (!file) return;
    let live = true;
    let image: DecodedImage | null = null;
    decodeImage(file).then(
      (decoded) => {
        if (!live) return decoded.close();
        image = decoded;
        setOpened({ file, image: decoded });
      },
      (e: unknown) => void badImage(file, e).then((outcome) => live && patch({ scan: { file, outcome } })),
    );
    return () => {
      live = false;
      image?.close();
    };
  }, [file, patch]);

  const image = file && opened?.file === file ? opened.image : null;
  const outcome = file && state.scan?.file === file ? state.scan.outcome : null;

  useEffect(() => {
    const r = reader.current;
    if (!r || !file || !image || outcome) return;
    r.scan(image, (end) => patch({ scan: { file, outcome: end } }));
    return () => r.cancel();
  }, [file, image, outcome, patch]);

  const open = (picked: File) => patch({ file: picked, scan: null });
  const found = outcome?.kind === 'found' ? outcome : null;

  return (
    <DropZone onFiles={(files) => open(files[0])} kinds={IMAGE_FILES} paste className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <div className="flex flex-wrap items-center gap-3">
          <OpenFileButton onFile={open} accept="image/*" label={t.openImage} />
          {file && <FileInfo file={file} />}
          {file && <PaneButton onClick={() => patch({ file: null, scan: null })}>{S.tools.clear}</PaneButton>}
        </div>
        {!file && (
          <p className="wd-text-body text-ink-muted">
            {t.noImage} {S.tools.dropImageHint}
          </p>
        )}
      </div>
      {file && (
        <Panes>
          <div className="min-w-0">{image && <ImagePreview src={image.image.src} found={found} />}</div>
          <div className="flex min-w-0 flex-col gap-3">
            {!outcome && (
              <p role="status" className="wd-text-body text-ink-muted">
                {t.scanning}
              </p>
            )}
            {found && <FoundCode found={found.found} />}
            {outcome?.kind === 'notFound' && (
              <p role="alert" className="wd-text-body text-danger">
                {t.notFound}
              </p>
            )}
            {(outcome?.kind === 'badImage' || outcome?.kind === 'imageError') && (
              <p role="alert" className="wd-text-body text-danger">
                {imageProblemText({ code: outcome.code, sniffed: outcome.kind === 'badImage' ? outcome.sniffed : null })}
              </p>
            )}
            {outcome?.kind === 'failed' && (
              <div className="flex flex-wrap items-center gap-2">
                <p role="alert" className="wd-text-body text-danger">
                  {t.failed}
                </p>
                <PaneButton onClick={() => patch({ scan: null })}>{t.tryAgain}</PaneButton>
              </div>
            )}
          </div>
        </Panes>
      )}
    </DropZone>
  );
}
