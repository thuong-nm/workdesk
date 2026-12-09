// For tests of the tools' runners: a stand-in for the browser's Worker (stub it with `vi.stubGlobal('Worker',
// FakeWorker)`), whose test decides when, and whether, it answers.
import type { WorkMessage, WorkRequest } from './workerRunner';

export class FakeWorker {
  /** Every worker made since the test cleared this, in order. */
  static all: FakeWorker[] = [];
  posted: WorkRequest<unknown>[] = [];
  terminated = false;
  onmessage: ((event: { data: WorkMessage<unknown> }) => void) | null = null;
  onerror: ((event: { message: string; preventDefault: () => void }) => void) | null = null;

  constructor() {
    FakeWorker.all.push(this);
  }

  postMessage(message: WorkRequest<unknown>) {
    this.posted.push(message);
  }

  terminate() {
    this.terminated = true;
  }

  /** The last request's input, as the test knows its type. */
  input<I>(): I {
    return this.posted[this.posted.length - 1].input as I;
  }

  /** Answers the last request with `result`. */
  answer(result: unknown) {
    this.onmessage?.({ data: { id: this.posted[this.posted.length - 1].id, kind: 'done', result } });
  }

  progress(fraction: number) {
    this.onmessage?.({ data: { id: this.posted[this.posted.length - 1].id, kind: 'progress', fraction } });
  }

  /** The worker's error event: it didn't load, or it died. */
  fail(message = '') {
    this.onerror?.({ message, preventDefault: () => {} });
  }
}
