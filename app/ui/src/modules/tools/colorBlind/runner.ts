// Simulates in a Web Worker (../lib/workerRunner.ts), so a large image freezes nothing; a new run (another type or
// severity) stops the one in progress, so the last one wins. Where there is no Worker (tests) or the webview won't
// start one, it runs on the UI thread instead.
import { WorkerRunner } from '../lib/workerRunner';
import { simulate, type SimulateInput } from './logic';

export class SimulationRunner {
  private readonly runner = new WorkerRunner<SimulateInput, Uint8ClampedArray<ArrayBuffer>>({
    createWorker: () => new Worker(new URL('./simulate.worker.ts', import.meta.url), { type: 'module' }),
    inline: simulate,
  });

  /** Simulates `input`; calls `done` once with the pixels, or null when the worker died in it (out of memory). */
  run(input: SimulateInput, done: (pixels: Uint8ClampedArray<ArrayBuffer> | null) => void): void {
    this.runner.run(input, (end) => done(end.kind === 'done' ? end.result : null));
  }

  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
