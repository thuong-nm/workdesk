// The runner without a Worker (as in tests, or a webview that won't start one): it hashes inline, chunk by chunk.
import { describe, expect, it, vi } from 'vitest';
import { bytesToHex, utf8Encode } from '../lib/bytes';
import { HashRunner, type HashOutcome } from './runner';

describe('HashRunner (inline)', () => {
  it('hashes a file and reports progress', async () => {
    const runner = new HashRunner();
    const onProgress = vi.fn();
    const outcome = await new Promise<HashOutcome>((resolve) => runner.run(new Blob(['abc']), null, onProgress, resolve));
    expect(outcome.kind).toBe('done');
    if (outcome.kind === 'done') expect(bytesToHex(outcome.digests.sha256!)).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(onProgress).toHaveBeenLastCalledWith(1);
  });

  it('never calls back a cancelled run, and the next run still works', async () => {
    const runner = new HashRunner();
    const first = vi.fn();
    runner.run(new Blob(['first']), null, () => {}, first);
    runner.cancel();
    const outcome = await new Promise<HashOutcome>((resolve) => runner.run(new Blob(['abc']), utf8Encode('Jefe'), () => {}, resolve));
    expect(first).not.toHaveBeenCalled();
    expect(outcome.kind === 'done' && outcome.digests.crc32).toBeUndefined();
  });

  it('says when the file cannot be read', async () => {
    const runner = new HashRunner();
    const unreadable = { size: 10, slice: () => ({ arrayBuffer: () => Promise.reject(new Error('NotReadableError')) }) } as unknown as Blob;
    const outcome = await new Promise<HashOutcome>((resolve) => runner.run(unreadable, null, () => {}, resolve));
    expect(outcome).toEqual({ kind: 'failed' });
  });
});
