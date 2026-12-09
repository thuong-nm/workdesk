// Runs the expression in a Web Worker (../lib/workerRunner.ts), so a run that never ends (`(a+)+$` over "aaaa…b")
// freezes nothing: after TIMEOUT_MS the worker is terminated. A new run also stops one still going. Where there is no
// Worker (tests) or the webview won't start one, it runs inline instead, without the time limit.
import { WorkerRunner } from '../lib/workerRunner';
import { runRegex, type RegexInput, type RegexResult } from './logic';

export const TIMEOUT_MS = 2000;

/** How a run ended, with what it ran on (the view highlights that text, not one typed since). */
export type Outcome = { input: RegexInput } & ({ kind: 'done'; result: RegexResult } | { kind: 'timeout' });

export class RegexRunner {
  private readonly runner = new WorkerRunner<RegexInput, RegexResult>({
    createWorker: () => new Worker(new URL('./regex.worker.ts', import.meta.url), { type: 'module' }),
    inline: runRegex,
    timeoutMs: TIMEOUT_MS,
  });

  /** Runs `input` and calls `done` once with how it ended, unless another run or `dispose` comes first. */
  run(input: RegexInput, done: (outcome: Outcome) => void): void {
    this.runner.run(input, (end) => {
      if (end.kind === 'timeout') done({ input, kind: 'timeout' });
      // runRegex catches its own errors: a failed run is a worker that died in it (out of memory).
      else done({ input, kind: 'done', result: end.kind === 'done' ? end.result : { ok: false, error: 'failed', message: end.message } });
    });
  }

  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
