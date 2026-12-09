// Why an image a graphic tool was given would not open, in words that say what to do (D3). The decoder only says it
// failed; the file's first bytes tell a HEIC photo (which the webviews don't read) from a damaged image or no image.
import { S } from '@/lib/strings';
import { IMAGE_KINDS, ImageError, sniffImage, type ImageErrorCode, type ImageKind } from './image';

export interface ImageProblem {
  code: ImageErrorCode;
  /** What the file's first bytes say it is; `null`: no image kind. */
  sniffed: ImageKind | null;
}

/** The problem behind `error`, thrown while opening `file`. */
export async function imageProblem(file: Blob, error: unknown): Promise<ImageProblem> {
  const code = error instanceof ImageError ? error.code : 'undecodable';
  let sniffed: ImageKind | null = null;
  try {
    sniffed = sniffImage(new Uint8Array(await file.slice(0, 4096).arrayBuffer()));
  } catch {
    // Unreadable: it says nothing about its kind.
  }
  return { code, sniffed };
}

export function imageProblemText({ code, sniffed }: ImageProblem): string {
  const e = S.tools.imageErrors;
  if (code === 'tooBig') return e.tooBig;
  if (code === 'noSize') return e.noSize;
  if (sniffed === 'heic') return e.heic;
  return sniffed ? e.damaged(IMAGE_KINDS[sniffed].name) : e.notImage;
}
