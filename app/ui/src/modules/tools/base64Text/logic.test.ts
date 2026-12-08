import { describe, expect, it } from 'vitest';
import { decodeBase64Text, encodeBase64Text } from './logic';
import { base64ToBytes, bytesToBase64 } from '../lib/bytes';

describe('base64 text', () => {
  it('encodes UTF-8, standard or URL-safe', () => {
    expect(encodeBase64Text('Xin chào, Workdesk! 你好', false)).toBe('WGluIGNow6BvLCBXb3JrZGVzayEg5L2g5aW9');
    expect(encodeBase64Text('a', false)).toBe('YQ==');
    expect(encodeBase64Text('ab', false)).toBe('YWI=');
    expect(encodeBase64Text('\u{fb}\u{ff}', false)).toBe('w7vDvw==');
    expect(encodeBase64Text('\u{fb}\u{ff}', true)).toBe('w7vDvw');
    expect(encodeBase64Text('', false)).toBe('');
  });

  it('decodes either alphabet, with or without padding, across lines', () => {
    expect(decodeBase64Text('WGluIGNow6Bv\nLCBXb3JrZGVzayEg5L2g5aW9')).toEqual({ ok: true, text: 'Xin chào, Workdesk! 你好' });
    expect(decodeBase64Text('w7vDvw')).toEqual({ ok: true, text: '\u{fb}\u{ff}' });
    expect(decodeBase64Text('w7vDvw==')).toEqual({ ok: true, text: '\u{fb}\u{ff}' });
    expect(decodeBase64Text('data:text/plain;base64,YQ==')).toEqual({ ok: true, text: 'a' });
  });

  it('says what is wrong', () => {
    expect(decodeBase64Text('YW*I=')).toEqual({ ok: false, error: 'badChar', index: 2, char: '*' });
    expect(decodeBase64Text('YQ=x')).toMatchObject({ ok: false, error: 'badChar', index: 3 });
    expect(decodeBase64Text('YWJjZ')).toEqual({ ok: false, error: 'badLength' });
    expect(decodeBase64Text('/w==')).toEqual({ ok: false, error: 'notText' });
  });

  it('round-trips every byte value', () => {
    const bytes = Uint8Array.from({ length: 256 }, (_, i) => i);
    for (const urlSafe of [false, true]) {
      const back = base64ToBytes(bytesToBase64(bytes, { urlSafe }));
      expect(back.ok && Array.from(back.bytes)).toEqual(Array.from(bytes));
    }
  });
});
