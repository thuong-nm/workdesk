// Runs a tool's work in a Web Worker, so a long run freezes nothing and can be stopped: a new run, `cancel` or the time
// limit terminates the worker and the next run starts a fresh one; an answer to an older run is dropped. Where there is
// no Worker (tests) or the webview won't start one, the same work runs on the UI thread instead, without a time limit.
// The worker's script answers with `serveWork` (workerHost.ts).

/** What the work may do as it runs: say how far it got, and ask whether it is no longer wanted (inline runs only). */
export interface WorkContext {
  progress: (fraction: number) => void;
  cancelled: () => boolean;
}

export type Work<I, R> = (input: I, context: WorkContext) => R | Promise<R>;

/** How a run ended. `failed`: the work threw, or its worker died (out of memory, most likely). */
export type RunEnd<R> = { kind: 'done'; result: R } | { kind: 'timeout' } | { kind: 'failed'; message: string };

/** What the runner sends its worker, and what the worker answers. */
export interface WorkRequest<I> {
  id: number;
  input: I;
}
export type WorkMessage<R> =
  | { id: number; kind: 'progress'; fraction: number }
  | { id: number; kind: 'done'; result: R }
  | { id: number; kind: 'failed'; message: string };

export interface WorkerRunnerOptions<I, R> {
  /**
   * The tool's worker, written in the tool as `new Worker(new URL('./x.worker.ts', import.meta.url), { type: 'module' })`
   * (Vite bundles a worker only from that form, as its own file served from 'self').
   */
  createWorker: () => Worker;
  /** The worker's work, run on the UI thread when there are no workers. */
  inline: Work<I, R>;
  /** A worker run still going after this long (ms) is stopped and ends as `timeout`. None: no limit. */
  timeoutMs?: number;
}

interface Pending<I, R> {
  id: number;
  input: I;
  timer: ReturnType<typeof setTimeout> | undefined;
  done: (end: RunEnd<R>) => void;
  onProgress?: (fraction: number) => void;
}

const messageOf = (e: unknown) => (e instanceof Error ? e.message : String(e));

export class WorkerRunner<I, R> {
  private worker: Worker | null = null;
  private pending: Pending<I, R> | null = null;
  private seq = 0;
  private inline = typeof Worker === 'undefined';
  /** A worker has answered once: workers load in this webview, so a later error is a run that failed. */
  private workerWorks = false;
  /** The inline run in progress: `cancelled` drops its result (and stops work that asks). */
  private inlineRun: { cancelled: boolean } | null = null;

  constructor(private readonly options: WorkerRunnerOptions<I, R>) {}

  /** Runs `input` and calls `done` once with how it ended, unless another run, `cancel` or `dispose` comes first. */
  run(input: I, done: (end: RunEnd<R>) => void, onProgress?: (fraction: number) => void): void {
    this.cancel();
    const worker = this.inline ? null : this.start();
    if (!worker) {
      this.runInline({ input, done, onProgress });
      return;
    }
    const id = ++this.seq;
    const { timeoutMs } = this.options;
    const timer =
      timeoutMs === undefined
        ? undefined
        : setTimeout(() => {
            this.cancel();
            done({ kind: 'timeout' });
          }, timeoutMs);
    this.pending = { id, input, timer, done, onProgress };
    worker.postMessage({ id, input } satisfies WorkRequest<I>);
  }

  /** Drops the run in progress; its worker may be deep in it, so it is terminated. */
  cancel(): void {
    if (this.inlineRun) this.inlineRun.cancelled = true;
    this.inlineRun = null;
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

  /** Runs on the UI thread; a run that returns at once calls `done` before `run` returns. */
  private runInline({ input, done, onProgress }: Pick<Pending<I, R>, 'input' | 'done' | 'onProgress'>): void {
    const token = { cancelled: false };
    this.inlineRun = token;
    const finish = (end: RunEnd<R>) => {
      if (token.cancelled) return;
      this.inlineRun = null;
      done(end);
    };
    const context: WorkContext = { progress: (fraction) => !token.cancelled && onProgress?.(fraction), cancelled: () => token.cancelled };
    let result: R | Promise<R>;
    try {
      result = this.options.inline(input, context);
    } catch (e) {
      finish({ kind: 'failed', message: messageOf(e) });
      return;
    }
    if (result instanceof Promise) {
      result.then(
        (value) => finish({ kind: 'done', result: value }),
        (e: unknown) => finish({ kind: 'failed', message: messageOf(e) }),
      );
    } else finish({ kind: 'done', result });
  }

  private start(): Worker | null {
    if (this.worker) return this.worker;
    try {
      const worker = this.options.createWorker();
      worker.onmessage = (event: MessageEvent<WorkMessage<R>>) => {
        this.workerWorks = true;
        const p = this.pending;
        const message = event.data;
        if (!p || p.id !== message.id) return;
        if (message.kind === 'progress') {
          p.onProgress?.(message.fraction);
          return;
        }
        clearTimeout(p.timer);
        this.pending = null;
        p.done(message.kind === 'done' ? { kind: 'done', result: message.result } : { kind: 'failed', message: message.message });
      };
      // An error before any worker has answered means workers don't load here: from then on the runs are inline, this
      // one included. After that, the worker died in a run (out of memory, most likely): that run failed.
      worker.onerror = (event) => {
        event.preventDefault();
        const p = this.pending;
        this.dispose();
        if (!this.workerWorks) this.inline = true;
        if (!p) return;
        if (this.inline) this.runInline(p);
        else p.done({ kind: 'failed', message: event.message });
      };
      this.worker = worker;
      return worker;
    } catch {
      this.inline = true;
      return null;
    }
  }
}
