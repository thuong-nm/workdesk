import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeWorker } from '../lib/fakeWorker';
import { runJsonPath, type RunInput } from './logic';
import { JsonPathRunner, TIMEOUT_MS, type Outcome } from './runner';

// The runner's own behaviour (stale answers, restarts, inline fallback) is tested in lib/workerRunner.test.ts; this is
// what the JSONPath Tester makes of it.

const input = (query: string): RunInput => ({ json: '{"a": [1, 2]}', query, pretty: false, output: 'values' });
const answer = (w: FakeWorker) => w.answer(runJsonPath(w.input<RunInput>()));

beforeEach(() => {
  FakeWorker.all = [];
  vi.stubGlobal('Worker', FakeWorker);
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('JsonPathRunner', () => {
  it('gives the worker’s answer with the input it ran on', () => {
    const done = vi.fn<(o: Outcome) => void>();
    new JsonPathRunner().run(input('$.a[*]'), done);
    answer(FakeWorker.all[0]);
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done', input: input('$.a[*]'), result: expect.objectContaining({ kind: 'done', count: 2 }) }));
  });

  it(`stops a run after ${TIMEOUT_MS} ms`, () => {
    const done = vi.fn<(o: Outcome) => void>();
    new JsonPathRunner().run(input("$[?match(@, '(a+)+b')]"), done);
    vi.advanceTimersByTime(TIMEOUT_MS);
    expect(done).toHaveBeenCalledWith({ kind: 'timeout', input: input("$[?match(@, '(a+)+b')]") });
  });

  it('runs inline when workers don’t load', () => {
    const done = vi.fn<(o: Outcome) => void>();
    new JsonPathRunner().run(input('$.a'), done);
    FakeWorker.all[0].fail('could not load');
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ kind: 'done', result: expect.objectContaining({ kind: 'done', count: 1 }) }));
  });

  it('reports a worker that dies in a run as a run that failed', () => {
    const runner = new JsonPathRunner();
    runner.run(input('$.a'), vi.fn());
    answer(FakeWorker.all[0]);
    const done = vi.fn<(o: Outcome) => void>();
    runner.run(input('$..*'), done);
    FakeWorker.all[0].fail('out of memory');
    expect(done).toHaveBeenCalledWith(expect.objectContaining({ result: { kind: 'failed', message: 'out of memory' } }));
  });
});
