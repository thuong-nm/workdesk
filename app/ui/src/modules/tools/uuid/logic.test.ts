import { describe, expect, it } from 'vitest';
import { generateUuids, readUuid, styleUuid, uuidV4, uuidV7Batch, type RandomFill } from './logic';

const zeros: RandomFill = (b) => b.fill(0);
const ones: RandomFill = (b) => b.fill(0xff);
const V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const V7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

const info = (text: string) => {
  const r = readUuid(text);
  if (!r?.ok) throw new Error(`not read: ${text}`);
  return r.info;
};
const errorOf = (text: string) => {
  const r = readUuid(text);
  if (!r || r.ok) throw new Error(`read: ${text}`);
  return r.error;
};

describe('making UUIDs', () => {
  it('sets the version and variant bits of a v4', () => {
    expect(uuidV4(zeros)).toBe('00000000-0000-4000-8000-000000000000');
    expect(uuidV4(ones)).toBe('ffffffff-ffff-4fff-bfff-ffffffffffff');
    const many = generateUuids(200, '4');
    for (const u of many) expect(u).toMatch(V4);
    expect(new Set(many).size).toBe(200);
  });

  it('puts the time in milliseconds first in a v7', () => {
    const [first, second] = uuidV7Batch(2, () => 0x0123456789ab, zeros);
    expect(first).toBe('01234567-89ab-7000-8000-000000000000');
    expect(second).toBe('01234567-89ab-7000-8000-000000000001');
    const later = uuidV7Batch(1, () => 0x0123456789ac, zeros)[0];
    expect(later.startsWith('01234567-89ac-7')).toBe(true);
  });

  it('keeps a v7 batch in order within one millisecond, and when the clock goes back', () => {
    const batch = uuidV7Batch(1000, () => 1_796_725_800_000);
    for (const u of batch) expect(u).toMatch(V7);
    expect([...batch].sort()).toEqual(batch);
    expect(new Set(batch).size).toBe(1000);
    let clock = 1_796_725_800_010;
    const backwards = uuidV7Batch(50, () => clock--);
    expect([...backwards].sort()).toEqual(backwards);
  });

  it('moves on a millisecond when the random part would overflow', () => {
    const [a, b] = uuidV7Batch(2, () => 0x0123456789ab, ones);
    expect(a).toBe('01234567-89ab-7fff-bfff-ffffffffffff');
    expect(b.startsWith('01234567-89ac-7')).toBe(true);
    expect(b > a).toBe(true);
  });

  it('writes them in the chosen style', () => {
    const u = '6ba7b810-9dad-11d1-80b4-00c04fd430c8';
    expect(styleUuid(u, { upper: true, hyphens: true, braces: true })).toBe('{6BA7B810-9DAD-11D1-80B4-00C04FD430C8}');
    expect(styleUuid(u, { upper: false, hyphens: false, braces: false })).toBe('6ba7b8109dad11d180b400c04fd430c8');
  });
});

describe('reading a UUID', () => {
  // RFC 9562, appendix A: the same moment, 2022-02-22 14:22:22 UTC−5, in versions 1, 6 and 7.
  const moment = Date.UTC(2022, 1, 22, 19, 22, 22);

  it('finds the time in versions 1, 6 and 7', () => {
    expect(info('C232AB00-9414-11EC-B3C8-9F6BDECED846')).toMatchObject({ version: 1, variant: 'rfc', time: moment });
    expect(info('1EC9414C-232A-6B00-B3C8-9F6BDECED846')).toMatchObject({ version: 6, variant: 'rfc', time: moment });
    expect(info('017F22E2-79B0-7CC3-98C4-DC0C0C07398F')).toMatchObject({ version: 7, variant: 'rfc', time: moment });
    expect(info('919108f7-52d1-4320-9bac-f847db4148a8')).toMatchObject({ version: 4, variant: 'rfc', time: null });
  });

  it('reads one it made back', () => {
    const [u] = uuidV7Batch(1, () => 1_796_725_800_123);
    expect(info(u)).toMatchObject({ uuid: u, version: 7, time: 1_796_725_800_123 });
  });

  it('takes braces, urn:uuid:, upper case and no hyphens', () => {
    const standard = '6ba7b810-9dad-11d1-80b4-00c04fd430c8';
    expect(info('{6BA7B810-9DAD-11D1-80B4-00C04FD430C8}').uuid).toBe(standard);
    expect(info('urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8').uuid).toBe(standard);
    expect(info(' 6ba7b8109dad11d180b400c04fd430c8 ').uuid).toBe(standard);
  });

  it('knows the nil and max UUIDs and the other variants', () => {
    expect(info('00000000-0000-0000-0000-000000000000')).toMatchObject({ special: 'nil', time: null });
    expect(info('FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF')).toMatchObject({ special: 'max', time: null });
    expect(info('00000000-0000-0000-c000-000000000046')).toMatchObject({ special: null, variant: 'microsoft' });
    expect(info('00000000-0000-1000-0000-000000000001')).toMatchObject({ variant: 'ncs', time: null });
  });

  it('says what is wrong', () => {
    expect(errorOf('6ba7b810-9dad-11d1-80b4-00c04fd430cg')).toEqual({ code: 'badChar', index: 35, char: 'g' });
    expect(errorOf('  {6ba7b810}')).toEqual({ code: 'badLength', digits: 8 });
    expect(errorOf('6ba7b810-9dad-11d1-80b4-00c04fd430c')).toEqual({ code: 'badLength', digits: 31 });
    expect(errorOf('6ba7-b8109dad-11d1-80b4-00c04fd430c8')).toEqual({ code: 'badHyphens' });
    expect(errorOf('  x')).toEqual({ code: 'badChar', index: 2, char: 'x' });
    expect(readUuid('  ')).toBeNull();
  });
});
