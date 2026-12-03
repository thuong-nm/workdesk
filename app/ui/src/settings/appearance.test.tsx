import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';

const { useTheme, initTheme, themeFor, THEME_STORAGE_KEY } = await import('@/stores/theme');
const { AppearanceSection } = await import('./AppearanceSection');

/** A controllable `prefers-color-scheme: dark` query. */
function fakeSystem(dark: boolean) {
  const listeners = new Set<() => void>();
  const query = {
    matches: dark,
    media: '(prefers-color-scheme: dark)',
    addEventListener: (_: string, fn: () => void) => listeners.add(fn),
    removeEventListener: (_: string, fn: () => void) => listeners.delete(fn),
  };
  vi.spyOn(window, 'matchMedia').mockImplementation(() => query as unknown as MediaQueryList);
  return {
    set(next: boolean) {
      query.matches = next;
      listeners.forEach((fn) => fn());
    },
  };
}

beforeEach(() => {
  localStorage.clear();
  delete document.documentElement.dataset.theme;
  useTheme.setState(useTheme.getInitialState(), true);
});
afterEach(() => vi.restoreAllMocks());

const html = () => document.documentElement.dataset.theme;

describe('theme', () => {
  it('maps the preference and the system setting to paper or night', () => {
    expect(themeFor('system', false)).toBe('paper');
    expect(themeFor('system', true)).toBe('night');
    expect(themeFor('light', true)).toBe('paper');
    expect(themeFor('dark', false)).toBe('night');
  });

  it('follows the system until you choose, then remembers the choice on this computer', () => {
    const system = fakeSystem(true);
    initTheme();
    expect(useTheme.getState().pref).toBe('system');
    expect(html()).toBe('night');
    act(() => system.set(false));
    expect(html()).toBe('paper');

    render(<AppearanceSection />);
    const group = screen.getByRole('radiogroup', { name: 'Theme' });
    const options = within(group).getAllByRole('radio');
    expect(options.map((o) => o.textContent)).toEqual(['System', 'Light', 'Dark']);
    expect(within(group).getByRole('radio', { name: 'System' })).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(within(group).getByRole('radio', { name: 'Dark' }));
    expect(html()).toBe('night');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark');
    expect(within(group).getByRole('radio', { name: 'Dark' })).toHaveAttribute('aria-checked', 'true');
    // A fixed choice ignores the system switching.
    act(() => system.set(true));
    act(() => system.set(false));
    expect(html()).toBe('night');

    fireEvent.click(within(group).getByRole('radio', { name: 'System' }));
    expect(html()).toBe('paper');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();
  });

  it('starts from the saved choice', () => {
    fakeSystem(false);
    localStorage.setItem(THEME_STORAGE_KEY, 'dark');
    initTheme();
    expect(useTheme.getState().pref).toBe('dark');
    expect(html()).toBe('night');
  });

  it('ignores an unknown saved value', () => {
    fakeSystem(false);
    localStorage.setItem(THEME_STORAGE_KEY, 'chalkboard');
    initTheme();
    expect(useTheme.getState().pref).toBe('system');
    expect(html()).toBe('paper');
  });

  it('moves the choice with the arrow keys, like any radio group', () => {
    fakeSystem(false);
    initTheme();
    render(<AppearanceSection />);
    const system = screen.getByRole('radio', { name: 'System' });
    expect(system).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('radio', { name: 'Dark' })).toHaveAttribute('tabindex', '-1');
    system.focus();
    fireEvent.keyDown(system, { key: 'ArrowRight' });
    expect(screen.getByRole('radio', { name: 'Light' })).toHaveFocus();
    expect(useTheme.getState().pref).toBe('light');
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Light' }), { key: 'End' });
    expect(screen.getByRole('radio', { name: 'Dark' })).toHaveFocus();
    expect(html()).toBe('night');
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Dark' }), { key: 'ArrowDown' });
    expect(screen.getByRole('radio', { name: 'System' })).toHaveFocus();
    expect(useTheme.getState().pref).toBe('system');
  });
});
