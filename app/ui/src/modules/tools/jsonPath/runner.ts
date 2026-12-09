// Runs a query in a Web Worker (../lib/workerRunner.ts), so a run that never ends (a match() pattern such as '(a+)+b'
// over "aaaa…c") freezes nothing: after TIMEOUT_MS the worker is terminated. A new run also stops one still going.
// Where there is no Worker (tests) or the webview won't start one, it runs inline instead, without the time limit.
import { WorkerRunner } from '../lib/workerRunner';
import { runJsonPath, type RunInput, type RunResult } from './logic';

/** Longer than the regex tool's 2 s: a big document takes a while to parse and walk. */
export const TIMEOUT_MS = 5000;

/** How a run ended, with what it ran on. */
export type Outcome = { input: RunInput } & ({ kind: 'done'; result: RunResult } | { kind: 'timeout' });

export class JsonPathRunner {
  private readonly runner = new WorkerRunner<RunInput, RunResult>({
    createWorker: () => new Worker(new URL('./jsonPath.worker.ts', import.meta.url), { type: 'module' }),
    inline: runJsonPath,
    timeoutMs: TIMEOUT_MS,
  });

  /** Runs `input` and calls `done` once with how it ended, unless another run or `dispose` comes first. */
  run(input: RunInput, done: (outcome: Outcome) => void): void {
    this.runner.run(input, (end) => {
      if (end.kind === 'timeout') done({ input, kind: 'timeout' });
      // runJsonPath catches its own errors: a failed run is a worker that died in it (out of memory).
      else done({ input, kind: 'done', result: end.kind === 'done' ? end.result : { kind: 'failed', message: end.message } });
    });
  }

  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
