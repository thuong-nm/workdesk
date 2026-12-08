import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { runRegex, type RegexInput, type RegexRequest } from './logic';
import { RegexRunner, TIMEOUT_MS, type Outcome } from './runner';

/** A stand-in for the browser's Worker: the test decides when (and whether) it answers. */
class FakeWorker {
  static all: FakeWorker[] = [];
  posted: RegexRequest[] = [];
  terminated = false;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onerror: ((event: { message: string; preventDefault: () => void }) => void) | null = null;
  constructor() {
    FakeWorker.all.push(this);
  }
  postMessage(message: RegexRequest) {
    this.posted.push(message);
  }
  terminate() {
    this.terminated = true;
  }
  /** Answers its last request as the real worker would. */
  answer() {
    const req = this.posted[this.posted.length - 1];
    this.onmessage?.({ data: { id: req.id, result: runRegex(req.input) } });
  }
  fail(message = '') {
    this.onerror?.({ message, preventDefault: () => {} });
  }
}

const input = (pattern: string): RegexInput => ({ pattern, flags: 'g', text: 'aaa', replacement: '' });

beforeEach(() => {
  FakeWorker.all = [];
  vi.stubGlobal('Worker', FakeWorker);
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('running in a worker', () => {
  it('gives the worker’s answer', () => {
    const done = vi.fn<(o: Outcome) => void>();
    new RegexRunner().run(input('a'), done);
    expect(done).not.toHaveBeenCalled();
    FakeWorker.all[0].answer();
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done', result: expect.objectContaining({ ok: true }) }));
  });

  it(`stops a run after ${TIMEOUT_MS} ms and starts a fresh worker for the next`, () => {
    const runner = new RegexRunner();
    const done = vi.fn<(o: Outcome) => void>();
    runner.run(input('(a+)+b'), done);
    vi.advanceTimersByTime(TIMEOUT_MS - 1);
    expect(done).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'timeout', input: input('(a+)+b') }));
    expect(FakeWorker.all[0].terminated).toBe(true);

    const next = vi.fn<(o: Outcome) => void>();
    runner.run(input('a'), next);
    expect(FakeWorker.all).toHaveLength(2);
    FakeWorker.all[1].answer();
    expect(next).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done' }));
    expect(done).toHaveBeenCalledTimes(1);
  });

  it('keeps the worker between quick runs, and stops one that is still busy', () => {
    const runner = new RegexRunner();
    const first = vi.fn<(o: Outcome) => void>();
    runner.run(input('a'), first);
    FakeWorker.all[0].answer();
    runner.run(input('aa'), vi.fn());
    expect(FakeWorker.all).toHaveLength(1);

    // 'aa' is still running when 'aaa' comes: its worker is stopped, and its answer would be dropped.
    const last = vi.fn<(o: Outcome) => void>();
    runner.run(input('aaa'), last);
    expect(FakeWorker.all[0].terminated).toBe(true);
    expect(FakeWorker.all).toHaveLength(2);
    FakeWorker.all[1].answer();
    expect(last).toHaveBeenCalledWith(expect.objectContaining({ input: input('aaa') }));
    vi.advanceTimersByTime(TIMEOUT_MS * 2);
    expect(last).toHaveBeenCalledTimes(1);
  });

  it('runs inline when the worker can’t load, and reports a worker that dies later as a failed run', () => {
    const runner = new RegexRunner();
    const done = vi.fn<(o: Outcome) => void>();
    runner.run(input('a'), done);
    FakeWorker.all[0].fail();
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done', result: expect.objectContaining({ ok: true }) }));
    runner.run(input('a'), done);
    expect(FakeWorker.all).toHaveLength(1);
    expect(done).toHaveBeenCalledTimes(2);

    const other = new RegexRunner();
    const failed = vi.fn<(o: Outcome) => void>();
    other.run(input('a'), vi.fn());
    FakeWorker.all[1].answer();
    other.run(input('a'), failed);
    FakeWorker.all[1].fail('out of memory');
    expect(failed).toHaveBeenCalledWith(expect.objectContaining({ result: { ok: false, error: 'failed', message: 'out of memory' } }));
  });

  it('stops everything when disposed', () => {
    const runner = new RegexRunner();
    const done = vi.fn<(o: Outcome) => void>();
    runner.run(input('a'), done);
    runner.dispose();
    expect(FakeWorker.all[0].terminated).toBe(true);
    vi.advanceTimersByTime(TIMEOUT_MS * 2);
    expect(done).not.toHaveBeenCalled();
  });
});
