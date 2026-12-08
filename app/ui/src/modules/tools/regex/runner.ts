// Runs the expression in a Web Worker, so a run that never ends (`(a+)+$` over "aaaa…b") freezes nothing: after
// TIMEOUT_MS the worker is terminated and the next run starts a fresh one. A new run also stops one still going, and
// an answer to an older run is dropped. Where there is no Worker (tests) or the webview won't start one, it runs
// inline instead, without the time limit.
import { runRegex, type RegexInput, type RegexRequest, type RegexResponse, type RegexResult } from './logic';

export const TIMEOUT_MS = 2000;

/** How a run ended, with what it ran on (the view highlights that text, not one typed since). */
export type Outcome = { input: RegexInput } & ({ kind: 'done'; result: RegexResult } | { kind: 'timeout' });

interface Pending {
  id: number;
  input: RegexInput;
  timer: ReturnType<typeof setTimeout>;
  done: (outcome: Outcome) => void;
}

export class RegexRunner {
  private worker: Worker | null = null;
  private pending: Pending | null = null;
  private seq = 0;
  private inline = typeof Worker === 'undefined';
  /** A worker has answered once: workers load in this webview, so a later error is a run that failed. */
  private workerWorks = false;

  /** Runs `input` and calls `done` once with how it ended, unless another run or `dispose` comes first. */
  run(input: RegexInput, done: (outcome: Outcome) => void): void {
    this.cancel();
    const worker = this.inline ? null : this.start();
    if (!worker) {
      done({ input, kind: 'done', result: runRegex(input) });
      return;
    }
    const id = ++this.seq;
    const timer = setTimeout(() => {
      this.cancel();
      done({ input, kind: 'timeout' });
    }, TIMEOUT_MS);
    this.pending = { id, input, timer, done };
    worker.postMessage({ id, input } satisfies RegexRequest);
  }

  /** Drops the run in progress; its worker may be stuck in it, so it is terminated. */
  cancel(): void {
    if (!this.pending) return;
    clearTimeout(this.pending.timer);
    this.pending = null;
    this.worker?.terminate();
    this.worker = null;
  }

  dispose(): void {
    this.cancel();
    this.worker?.terminate();
    this.worker = null;
  }

  private start(): Worker | null {
    if (this.worker) return this.worker;
    try {
      const worker = new Worker(new URL('./regex.worker.ts', import.meta.url), { type: 'module' });
      worker.onmessage = (event: MessageEvent<RegexResponse>) => {
        this.workerWorks = true;
        const p = this.pending;
        if (!p || p.id !== event.data.id) return;
        clearTimeout(p.timer);
        this.pending = null;
        p.done({ input: p.input, kind: 'done', result: event.data.result });
      };
      // runRegex catches its own errors. An error before any worker has answered means workers don't load here:
      // from then on the runs are inline. After that, the worker died in a run (out of memory): that run failed.
      worker.onerror = (event) => {
        event.preventDefault();
        const p = this.pending;
        this.dispose();
        if (!this.workerWorks) this.inline = true;
        if (!p) return;
        const result: RegexResult = this.workerWorks ? { ok: false, error: 'failed', message: event.message } : runRegex(p.input);
        p.done({ input: p.input, kind: 'done', result });
      };
      this.worker = worker;
      return worker;
    } catch {
      this.inline = true;
      return null;
    }
  }
}
