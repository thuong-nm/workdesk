// Runs comparisons in a Web Worker (../lib/workerRunner.ts), so the UI stays responsive however long one takes. The
// comparison stops itself after WORKER_LIMIT_MS (diff's own timeout); should the worker not answer even well after
// that, it is terminated and the run counts as given up. A new run stops one still going. Where there is no Worker
// (tests) or the webview won't start one, it runs inline, with a shorter limit, since the UI waits for it there.
import { WorkerRunner } from '../lib/workerRunner';
import { compareInput, INLINE_LIMIT_MS, WORKER_LIMIT_MS, type DiffInput, type DiffResult } from './logic';

export type { DiffInput } from './logic';

/** A worker silent this long after its own limit is stuck: it is terminated. */
const GRACE_MS = 3000;

/** How a run ended, with what it compared (the view shows that, not what was typed since). */
export interface Outcome {
  input: DiffInput;
  result: DiffResult;
  /** The time limit that applied, in ms. */
  limit: number;
}

const GAVE_UP: DiffResult = { ok: false, reason: 'timeout' };

export class DiffRunner {
  private readonly runner = new WorkerRunner<DiffInput, { result: DiffResult; limit: number }>({
    createWorker: () => new Worker(new URL('./diff.worker.ts', import.meta.url), { type: 'module' }),
    inline: (input) => compareInput(input, INLINE_LIMIT_MS),
    timeoutMs: WORKER_LIMIT_MS + GRACE_MS,
  });

  /** Compares `input` and calls `done` once with the outcome, unless another run or `dispose` comes first. */
  run(input: DiffInput, done: (outcome: Outcome) => void): void {
    this.runner.run(input, (end) =>
      // A worker that is stuck or died (out of memory, most likely) gave up on the comparison.
      done(end.kind === 'done' ? { input, ...end.result } : { input, result: GAVE_UP, limit: WORKER_LIMIT_MS }),
    );
  }

  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
