// Reads a QR code from an image in a Web Worker (../lib/workerRunner.ts), so a large photo freezes nothing; where there
// is no Worker (tests) or the webview won't start one, it reads on the UI thread instead. The image is scanned at most
// FIRST_SIDE pixels on its longer side, which is quick and finds a code that fills a fair part of it; when nothing is
// found in a larger image, once more at SECOND_SIDE, for a small code in a big photo.
import { ImageError, imagePixels, type DecodedImage, type ImageErrorCode } from '../lib/image';
import { WorkerRunner } from '../lib/workerRunner';
import { readQr, type Found, type ScanInput } from './read';

export const FIRST_SIDE = 1600;
export const SECOND_SIDE = 3200;

/** How a scan ended. `found`: with the size of the pixels it was found in (the corners are in them). */
export type ScanOutcome =
  | { kind: 'found'; found: Found; width: number; height: number }
  | { kind: 'notFound' }
  | { kind: 'imageError'; code: ImageErrorCode }
  /** The worker died in it (out of memory, most likely). */
  | { kind: 'failed' };

export class QrReader {
  private readonly runner = new WorkerRunner<ScanInput, Found | null>({
    createWorker: () => new Worker(new URL('./qr.worker.ts', import.meta.url), { type: 'module' }),
    inline: readQr,
  });

  /** Scans `image`; calls `done` once, unless cancelled first. */
  scan(image: DecodedImage, done: (outcome: ScanOutcome) => void): void {
    this.attempt(image, FIRST_SIDE, done);
  }

  private attempt(image: DecodedImage, side: number, done: (outcome: ScanOutcome) => void): void {
    let pixels: ImageData;
    try {
      pixels = imagePixels(image, side);
    } catch (e) {
      done({ kind: 'imageError', code: e instanceof ImageError ? e.code : 'tooBig' });
      return;
    }
    const { width, height } = pixels;
    this.runner.run({ data: pixels.data, width, height }, (end) => {
      if (end.kind !== 'done') done({ kind: 'failed' });
      else if (end.result) done({ kind: 'found', found: end.result, width, height });
      else if (side === FIRST_SIDE && Math.max(image.width, image.height) > FIRST_SIDE) this.attempt(image, SECOND_SIDE, done);
      else done({ kind: 'notFound' });
    });
  }

  /** Stops the scan in progress; its `done` is never called. */
  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
