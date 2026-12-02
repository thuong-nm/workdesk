import { describe, expect, it } from 'vitest';
import { asUrl, initials, isTypingTarget, sketchRadius } from './sketch';
import { nfc } from './api';

describe('sketch helpers', () => {
  it('makes Vietnamese initials from the first and last word', () => {
    expect(initials('Đặng Thuỳ Trâm')).toBe('ĐT');
    expect(initials('ân')).toBe('Â');
    expect(initials('  ')).toBe('?');
    // Decomposed input (NFD) still gives one precomposed letter.
    expect(initials('Ấn Độ'.normalize('NFD'))).toBe('ẤĐ');
  });

  it('picks a stable sketch shape per id', () => {
    expect(sketchRadius('task-1')).toBe(sketchRadius('task-1'));
    const shapes = new Set(Array.from({ length: 40 }, (_, i) => sketchRadius(`task-${i}`)));
    expect(shapes.size).toBe(4);
  });

  it('recognises http(s) sources only', () => {
    expect(asUrl('https://example.com/a')?.hostname).toBe('example.com');
    expect(asUrl('Họp tuần')).toBeNull();
    expect(asUrl('javascript:alert(1)')).toBeNull();
  });

  it('detects text fields', () => {
    expect(isTypingTarget(document.createElement('input'))).toBe(true);
    expect(isTypingTarget(document.createElement('textarea'))).toBe(true);
    const cb = document.createElement('input');
    cb.type = 'checkbox';
    expect(isTypingTarget(cb)).toBe(false);
    expect(isTypingTarget(document.body)).toBe(false);
  });

  it('normalises API strings to NFC (bundled font subsets cover precomposed Vietnamese only)', () => {
    const nfd = 'Đặng Thuỳ Trâm ưỡn ẹo ở Huế'.normalize('NFD');
    const out = nfc({ title: nfd, list: [nfd], n: 1, empty: null });
    expect(out.title).toBe('Đặng Thuỳ Trâm ưỡn ẹo ở Huế'.normalize('NFC'));
    expect(out.list[0]).toBe(out.title);
    expect(out.n).toBe(1);
    expect(out.empty).toBeNull();
  });
});
