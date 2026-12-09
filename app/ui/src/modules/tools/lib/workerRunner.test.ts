import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeWorker } from './fakeWorker';
import { serveWork } from './workerHost';
import { WorkerRunner, type RunEnd, type Work, type WorkMessage, type WorkRequest } from './workerRunner';

const answer = (w: FakeWorker) => w.answer(`done ${w.input<string>()}`);

const TIMEOUT = 1000;
const upper: Work<string, string> = (input) => `inline ${input}`;
/** `timeoutMs: null`: no time limit. */
const runner = (inline: Work<string, string> = upper, timeoutMs: number | null = TIMEOUT) =>
  new WorkerRunner<string, string>({ createWorker: () => new FakeWorker() as unknown as Worker, inline, timeoutMs: timeoutMs ?? undefined });

describe('WorkerRunner', () => {
  beforeEach(() => {
    FakeWorker.all = [];
    vi.stubGlobal('Worker', FakeWorker);
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('gives the worker’s answer, with its progress on the way', () => {
    const done = vi.fn<(end: RunEnd<string>) => void>();
    const progress = vi.fn();
    runner().run('a', done, progress);
    expect(FakeWorker.all[0].posted).toEqual([{ id: 1, input: 'a' }]);
    FakeWorker.all[0].progress(0.5);
    expect(progress).toHaveBeenCalledWith(0.5);
    expect(done).not.toHaveBeenCalled();
    answer(FakeWorker.all[0]);
    expect(done).toHaveBeenCalledWith({ kind: 'done', result: 'done a' });
  });

  it('stops a run at its time limit and starts a fresh worker for the next', () => {
    const r = runner();
    const done = vi.fn<(end: RunEnd<string>) => void>();
    r.run('slow', done);
    vi.advanceTimersByTime(TIMEOUT - 1);
    expect(done).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(done).toHaveBeenCalledWith({ kind: 'timeout' });
    expect(FakeWorker.all[0].terminated).toBe(true);

    const next = vi.fn<(end: RunEnd<string>) => void>();
    r.run('b', next);
    expect(FakeWorker.all).toHaveLength(2);
    answer(FakeWorker.all[1]);
    expect(next).toHaveBeenCalledWith({ kind: 'done', result: 'done b' });
    expect(done).toHaveBeenCalledTimes(1);
  });

  it('has no time limit when none is given', () => {
    const done = vi.fn<(end: RunEnd<string>) => void>();
    runner(upper, null).run('a', done);
    vi.advanceTimersByTime(60_000);
    expect(done).not.toHaveBeenCalled();
  });

  it('keeps the worker between quick runs, stops one still busy, and drops its answer', () => {
    const r = runner();
    r.run('a', vi.fn());
    answer(FakeWorker.all[0]);
    const busy = vi.fn<(end: RunEnd<string>) => void>();
    r.run('b', busy);
    expect(FakeWorker.all).toHaveLength(1);

    const last = vi.fn<(end: RunEnd<string>) => void>();
    r.run('c', last);
    expect(FakeWorker.all[0].terminated).toBe(true);
    FakeWorker.all[0].answer('late');
    answer(FakeWorker.all[1]);
    expect(last).toHaveBeenCalledWith({ kind: 'done', result: 'done c' });
    vi.advanceTimersByTime(TIMEOUT * 2);
    expect(busy).not.toHaveBeenCalled();
    expect(last).toHaveBeenCalledTimes(1);
  });

  it('runs inline from then on when the worker can’t load, this run included', () => {
    const r = runner();
    const done = vi.fn<(end: RunEnd<string>) => void>();
    r.run('a', done);
    FakeWorker.all[0].fail();
    expect(done).toHaveBeenCalledWith({ kind: 'done', result: 'inline a' });
    r.run('b', done);
    expect(FakeWorker.all).toHaveLength(1);
    expect(done).toHaveBeenLastCalledWith({ kind: 'done', result: 'inline b' });
  });

  it('reports a worker that dies once workers are known to work as a failed run', () => {
    const r = runner();
    r.run('a', vi.fn());
    answer(FakeWorker.all[0]);
    const failed = vi.fn<(end: RunEnd<string>) => void>();
    r.run('b', failed);
    FakeWorker.all[0].fail('out of memory');
    expect(failed).toHaveBeenCalledWith({ kind: 'failed', message: 'out of memory' });
    r.run('c', vi.fn());
    expect(FakeWorker.all).toHaveLength(2);
  });

  it('stops everything when disposed', () => {
    const r = runner();
    const done = vi.fn<(end: RunEnd<string>) => void>();
    r.run('a', done);
    r.dispose();
    expect(FakeWorker.all[0].terminated).toBe(true);
    vi.advanceTimersByTime(TIMEOUT * 2);
    expect(done).not.toHaveBeenCalled();
  });
});

describe('WorkerRunner without workers', () => {
  it('runs inline at once, and says when the work throws', () => {
    const done = vi.fn<(end: RunEnd<string>) => void>();
    runner().run('a', done);
    expect(done).toHaveBeenCalledWith({ kind: 'done', result: 'inline a' });
    runner(() => {
      throw new Error('broken');
    }).run('a', done);
    expect(done).toHaveBeenLastCalledWith({ kind: 'failed', message: 'broken' });
  });

  it('never calls back a cancelled inline run, and lets the work see it was cancelled', async () => {
    let seen = false;
    const slow: Work<string, string> = async (input, { cancelled, progress }) => {
      progress(0.5);
      await new Promise((r) => setTimeout(r, 10));
      seen = cancelled();
      return input;
    };
    const r = runner(slow);
    const done = vi.fn<(end: RunEnd<string>) => void>();
    const progress = vi.fn();
    r.run('a', done, progress);
    expect(progress).toHaveBeenCalledWith(0.5);
    r.cancel();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(seen).toBe(true);
    expect(done).not.toHaveBeenCalled();

    r.run('b', done);
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(done).toHaveBeenCalledWith({ kind: 'done', result: 'b' });
  });
});

describe('serveWork', () => {
  const scope: { onmessage: ((event: { data: WorkRequest<number> }) => Promise<void>) | null; postMessage: ReturnType<typeof vi.fn> } = {
    onmessage: null,
    postMessage: vi.fn(),
  };
  beforeEach(() => {
    scope.postMessage = vi.fn();
    vi.stubGlobal('self', scope);
  });
  afterEach(() => vi.unstubAllGlobals());

  it('answers with progress (a message per percent at most), then the result', async () => {
    serveWork<number, Uint8Array>(
      (n, { progress }) => {
        for (let i = 1; i <= 1000; i++) progress(i / 1000);
        return new Uint8Array(n);
      },
      (bytes) => [bytes.buffer as ArrayBuffer],
    );
    await scope.onmessage!({ data: { id: 7, input: 4 } });
    const messages = scope.postMessage.mock.calls.map(([m]) => m as WorkMessage<Uint8Array>);
    const progress = messages.filter((m) => m.kind === 'progress');
    expect(progress.length).toBeLessThanOrEqual(101);
    expect(progress[progress.length - 1]).toEqual({ id: 7, kind: 'progress', fraction: 1 });
    const [last, transfer] = scope.postMessage.mock.calls[scope.postMessage.mock.calls.length - 1];
    expect(last).toEqual({ id: 7, kind: 'done', result: new Uint8Array(4) });
    expect(transfer).toHaveLength(1);
  });

  it('says when the work throws', async () => {
    serveWork<number, number>(() => {
      throw new Error('no');
    });
    await scope.onmessage!({ data: { id: 1, input: 0 } });
    expect(scope.postMessage).toHaveBeenCalledWith({ id: 1, kind: 'failed', message: 'no' });
  });
});
