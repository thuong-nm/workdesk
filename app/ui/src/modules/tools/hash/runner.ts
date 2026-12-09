// Hashes a file in a Web Worker (../lib/workerRunner.ts), so a big file freezes nothing and can be stopped: Cancel (or
// a new run) terminates the worker. Where there is no Worker (tests) or the webview won't start one, it hashes on the
// UI thread instead, a chunk at a time, still with progress and Cancel.
import { WorkerRunner } from '../lib/workerRunner';
import { hashFile, type Digests, type FileHashInput } from './logic';

export type HashOutcome = { kind: 'done'; digests: Digests } | { kind: 'failed' };

export class HashRunner {
  private readonly runner = new WorkerRunner<FileHashInput, Digests>({
    createWorker: () => new Worker(new URL('./hash.worker.ts', import.meta.url), { type: 'module' }),
    inline: hashFile,
  });

  /** Hashes `file` (HMACs with `key`), reporting progress; calls `done` once, unless cancelled first. */
  run(file: Blob, key: Uint8Array | null, onProgress: (fraction: number) => void, done: (outcome: HashOutcome) => void): void {
    // `failed`: the file could not be read, or the worker died in it (out of memory).
    this.runner.run({ file, key }, (end) => done(end.kind === 'done' ? { kind: 'done', digests: end.result } : { kind: 'failed' }), onProgress);
  }

  /** Stops the run in progress; its `done` is never called. */
  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
