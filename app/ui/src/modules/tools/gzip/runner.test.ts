// The runner without a Worker (as in tests, or a webview that won't start one): the work runs inline.
import { describe, expect, it, vi } from 'vitest';
import { utf8Decode } from '../lib/bytes';
import { MAX_INPUT, type JobResult } from './logic';
import { GzipRunner } from './runner';

const run = (runner: GzipRunner, file: Blob, job: Parameters<GzipRunner['run']>[1]) =>
  new Promise<JobResult>((resolve) => runner.run(file, job, () => {}, resolve));

describe('GzipRunner (inline)', () => {
  it('compresses a file and decompresses it back', async () => {
    const runner = new GzipRunner();
    const packed = await run(runner, new Blob(['Xin chào, Workdesk!']), { op: 'compress', format: 'gzip', level: 6, filename: 'a.txt', mtime: 0 });
    if (!packed.ok) throw new Error('compress failed');
    const back = await run(runner, new Blob([packed.bytes as Uint8Array<ArrayBuffer>]), { op: 'decompress', format: 'gzip' });
    expect(back.ok && utf8Decode(back.bytes)).toBe('Xin chào, Workdesk!');
    expect(back.ok && back.header?.name).toBe('a.txt');
  });

  it('refuses a file over the size cap without reading it', async () => {
    const runner = new GzipRunner();
    const huge = { size: MAX_INPUT + 1, arrayBuffer: vi.fn() } as unknown as Blob;
    expect(await run(runner, huge, { op: 'decompress', format: 'gzip' })).toEqual({ ok: false, error: { code: 'tooBig', limit: MAX_INPUT, input: true } });
    expect(huge.arrayBuffer).not.toHaveBeenCalled();
  });

  it('says when the file cannot be read', async () => {
    const unreadable = { size: 10, arrayBuffer: () => Promise.reject(new Error('NotReadableError')) } as unknown as Blob;
    expect(await run(new GzipRunner(), unreadable, { op: 'decompress', format: 'gzip' })).toEqual({ ok: false, error: { code: 'read' } });
  });

  it('never calls back a cancelled run', async () => {
    const runner = new GzipRunner();
    const first = vi.fn();
    runner.run(new Blob(['first']), { op: 'compress', format: 'zlib', level: 1 }, () => {}, first);
    runner.cancel();
    const second = await run(runner, new Blob(['second']), { op: 'compress', format: 'zlib', level: 1 });
    expect(second.ok).toBe(true);
    expect(first).not.toHaveBeenCalled();
  });
});
