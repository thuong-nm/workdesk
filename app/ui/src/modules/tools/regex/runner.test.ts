import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeWorker } from '../lib/fakeWorker';
import { runRegex, type RegexInput } from './logic';
import { RegexRunner, TIMEOUT_MS, type Outcome } from './runner';

// The runner's own behaviour (stale answers, restarts, inline fallback) is tested in lib/workerRunner.test.ts; this is
// what the Regular Expression tool makes of it.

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

describe('RegexRunner', () => {
  it('gives the worker’s answer with the input it ran on', () => {
    const done = vi.fn<(o: Outcome) => void>();
    new RegexRunner().run(input('a'), done);
    FakeWorker.all[0].answer(runRegex(FakeWorker.all[0].input<RegexInput>()));
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done', input: input('a'), result: expect.objectContaining({ ok: true }) }));
  });

  it(`stops a run after ${TIMEOUT_MS} ms`, () => {
    const done = vi.fn<(o: Outcome) => void>();
    new RegexRunner().run(input('(a+)+b'), done);
    vi.advanceTimersByTime(TIMEOUT_MS);
    expect(done).toHaveBeenCalledWith({ kind: 'timeout', input: input('(a+)+b') });
  });

  it('reports a worker that dies in a run as a run that failed', () => {
    const runner = new RegexRunner();
    runner.run(input('a'), vi.fn());
    FakeWorker.all[0].answer(runRegex(FakeWorker.all[0].input<RegexInput>()));
    const failed = vi.fn<(o: Outcome) => void>();
    runner.run(input('a'), failed);
    FakeWorker.all[0].fail('out of memory');
    expect(failed).toHaveBeenCalledWith(expect.objectContaining({ result: { ok: false, error: 'failed', message: 'out of memory' } }));
  });
});
