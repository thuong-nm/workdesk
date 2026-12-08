import { describe, expect, it } from 'vitest';
import { cn } from './cn';

describe('cn', () => {
  it('joins class names and skips falsy values', () => {
    expect(cn('a', false, null, undefined, 'b')).toBe('a b');
    expect(cn()).toBe('');
  });

  it("lets a caller's size replace a component's default one", () => {
    expect(cn('shrink-0 size-5', 'mt-half size-4 text-ink')).toBe('shrink-0 mt-half size-4 text-ink');
    expect(cn('size-avatar border-thin', 'size-12')).toBe('border-thin size-12');
  });

  it('keeps sizes with different variants', () => {
    expect(cn('size-5', 'wide:size-6')).toBe('size-5 wide:size-6');
    expect(cn('size-5 wide:size-4', 'wide:size-6')).toBe('size-5 wide:size-6');
  });

  it('leaves classes that only contain "size-" alone', () => {
    expect(cn('text-size-x', 'size-4')).toBe('text-size-x size-4');
  });
});
