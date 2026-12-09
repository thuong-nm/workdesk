// Checks XML in the tool's worker (../lib/workerRunner.ts): a check that would run for ever is stopped after
// TIMEOUT_MS, and a new input stops the one still going. Where the worker won't start, xmllint-wasm is called from
// the page instead (it still runs in its own worker), without the time limit.
import { WorkerRunner, type RunEnd } from '../lib/workerRunner';
import { validateWith, type ValidateXml, type XsdInput, type XsdResult } from './logic';

export const TIMEOUT_MS = 20_000;

export type Outcome = { input: XsdInput } & ({ kind: 'done'; result: XsdResult } | { kind: 'timeout' });

export class XsdRunner {
  private readonly runner = new WorkerRunner<XsdInput, XsdResult>({
    createWorker: () => new Worker(new URL('./xsd.worker.ts', import.meta.url), { type: 'module' }),
    inline: async (input) => validateWith((await import('xmllint-wasm')).validateXML as ValidateXml, input),
    timeoutMs: TIMEOUT_MS,
  });

  /** Checks `input` and calls `done` once with how it ended, unless another check or `dispose` comes first. */
  run(input: XsdInput, done: (outcome: Outcome) => void): void {
    this.runner.run(input, (end: RunEnd<XsdResult>) => {
      if (end.kind === 'timeout') done({ input, kind: 'timeout' });
      // validateWith catches its own errors: a failed run is a worker that died in it.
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
