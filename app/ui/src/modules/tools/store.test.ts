import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { useTools, useToolState, type ToolChoices } from './store';

const DEFAULTS = { input: '', mode: 'format' as 'format' | 'minify', size: 2, sorted: false };
const PERSIST = ['mode', 'size', 'sorted'] as const;
const CHOICES: ToolChoices<typeof DEFAULTS> = { mode: ['format', 'minify'] };
const KEY = 'workdesk.tools.options.jsonFormat';

afterEach(() => {
  localStorage.clear();
  useTools.setState({ states: {} });
});

describe('a tool’s state', () => {
  it('remembers only its options, and keeps the input in memory', () => {
    const { result } = renderHook(() => useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES));
    act(() => result.current[1]({ input: 'secret token', mode: 'minify' }));
    expect(result.current[0]).toMatchObject({ input: 'secret token', mode: 'minify' });
    expect(JSON.parse(localStorage.getItem(KEY)!)).toEqual({ mode: 'minify', size: 2, sorted: false });

    // Another view of the same tool (coming back to it) finds the input while the app runs.
    const again = renderHook(() => useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES));
    expect(again.result.current[0].input).toBe('secret token');
  });

  it('starts from the remembered options that are still valid', () => {
    localStorage.setItem(KEY, JSON.stringify({ mode: 'minify', size: 4, sorted: true, input: 'never read' }));
    const { result } = renderHook(() => useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES));
    expect(result.current[0]).toEqual({ input: '', mode: 'minify', size: 4, sorted: true });
  });

  it('forgets a remembered value a later version no longer has', () => {
    localStorage.setItem(KEY, JSON.stringify({ mode: 'pretty', size: null, sorted: 'yes' }));
    const { result } = renderHook(() => useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES));
    expect(result.current[0]).toEqual(DEFAULTS);
    localStorage.setItem(KEY, '{not json');
    expect(renderHook(() => useToolState('jsonFormat', DEFAULTS, PERSIST, CHOICES)).result.current[0]).toEqual(DEFAULTS);
  });
});
