// Compresses or decompresses a file in a Web Worker (../lib/workerRunner.ts), so a big file freezes nothing and can be
// stopped: Cancel (or a new run) terminates the worker. Where there is no Worker (tests) or the webview won't start
// one, the work runs on the UI thread instead.
import { WorkerRunner } from '../lib/workerRunner';
import { MAX_INPUT, runFileJob, type FileJob, type GzipJob, type JobResult } from './logic';

export class GzipRunner {
  private readonly runner = new WorkerRunner<FileJob, JobResult>({
    createWorker: () => new Worker(new URL('./gzip.worker.ts', import.meta.url), { type: 'module' }),
    inline: runFileJob,
  });

  /** Runs `job` on `file`, reporting progress; calls `done` once, unless cancelled first. */
  run(file: Blob, job: GzipJob, onProgress: (fraction: number) => void, done: (result: JobResult) => void): void {
    this.runner.cancel();
    if (file.size > MAX_INPUT) {
      done({ ok: false, error: { code: 'tooBig', limit: MAX_INPUT, input: true } });
      return;
    }
    // A failed run is a worker that died in it (out of memory, most likely).
    this.runner.run({ file, job }, (end) => done(end.kind === 'done' ? end.result : { ok: false, error: { code: 'failed' } }), onProgress);
  }

  /** Stops the run in progress; its `done` is never called. */
  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
