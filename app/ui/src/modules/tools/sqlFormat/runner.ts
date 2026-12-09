// Formats in a Web Worker (../lib/workerRunner.ts): sql-formatter takes about 140 ms per 50 KB, so a dump of a few
// megabytes would hold up the window for seconds. A new input stops the run still going. Where there is no Worker
// (tests) or the webview won't start one, it formats on the UI thread instead, loading the library only then.
import { WorkerRunner } from '../lib/workerRunner';
import type { FormatResult, SqlInput } from './options';

export class SqlRunner {
  private readonly runner = new WorkerRunner<SqlInput, FormatResult>({
    createWorker: () => new Worker(new URL('./sql.worker.ts', import.meta.url), { type: 'module' }),
    inline: async (input) => (await import('./logic')).formatInput(input),
  });

  /** Formats `input` and calls `done` once with the result, unless another run or `dispose` comes first. */
  run(input: SqlInput, done: (result: FormatResult) => void): void {
    // formatSql catches the library's errors: a failed run is a worker that died in it (out of memory).
    this.runner.run(input, (end) => done(end.kind === 'done' ? end.result : { ok: false, error: { code: 'failed', message: end.kind === 'failed' ? end.message : '' } }));
  }

  cancel(): void {
    this.runner.cancel();
  }

  dispose(): void {
    this.runner.dispose();
  }
}
