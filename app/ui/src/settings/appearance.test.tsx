import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import bootScript from '../../public/theme-boot.js?raw';

const { useTheme, initTheme, themeFor, THEME_PREFS, THEME_STORAGE_KEY } = await import('@/stores/theme');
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
  it('maps the preference and the system setting to a theme', () => {
    expect(themeFor('system', false)).toBe('paper');
    expect(themeFor('system', true)).toBe('night');
    expect(themeFor('light', true)).toBe('paper');
    expect(themeFor('dark', false)).toBe('night');
    // The other themes ignore the system setting.
    for (const pref of ['indigo', 'blueprint', 'nocturne', 'whiteboard'] as const) {
      expect(themeFor(pref, false)).toBe(pref);
      expect(themeFor(pref, true)).toBe(pref);
    }
  });

  it('paints the same theme before the app loads (public/theme-boot.js)', () => {
    for (const systemDark of [false, true]) {
      fakeSystem(systemDark);
      for (const pref of THEME_PREFS) {
        if (pref === 'system') localStorage.removeItem(THEME_STORAGE_KEY);
        else localStorage.setItem(THEME_STORAGE_KEY, pref);
        delete document.documentElement.dataset.theme;
        new Function(bootScript)();
        expect(html(), `${pref}, system ${systemDark ? 'dark' : 'light'}`).toBe(themeFor(pref, systemDark));
      }
      localStorage.setItem(THEME_STORAGE_KEY, 'chalkboard');
      new Function(bootScript)();
      expect(html()).toBe(systemDark ? 'night' : 'paper');
      vi.restoreAllMocks();
    }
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
    expect(options.map((o) => o.textContent)).toEqual(['System', 'Light', 'Dark', 'Indigo', 'Blueprint', 'Nocturne', 'Whiteboard']);
    expect(within(group).getByRole('radio', { name: 'System' })).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(within(group).getByRole('radio', { name: 'Dark' }));
    expect(html()).toBe('night');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark');
    expect(within(group).getByRole('radio', { name: 'Dark' })).toHaveAttribute('aria-checked', 'true');
    // A fixed choice ignores the system switching.
    act(() => system.set(true));
    act(() => system.set(false));
    expect(html()).toBe('night');

    fireEvent.click(within(group).getByRole('radio', { name: 'Blueprint' }));
    expect(html()).toBe('blueprint');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe('blueprint');

    fireEvent.click(within(group).getByRole('radio', { name: 'System' }));
    expect(html()).toBe('paper');
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();
  });

  it('previews every theme with its own values', () => {
    fakeSystem(false);
    initTheme();
    render(<AppearanceSection />);
    const themesIn = (name: string) =>
      [...screen.getByRole('radio', { name }).querySelectorAll('[data-theme]')].map((e) => e.getAttribute('data-theme'));
    expect(themesIn('System')).toEqual(['paper', 'night']);
    expect(themesIn('Dark')).toEqual(['night']);
    expect(themesIn('Nocturne')).toEqual(['nocturne']);
    expect(themesIn('Whiteboard')).toEqual(['whiteboard']);
  });

  it('starts from the saved choice', () => {
    fakeSystem(false);
    localStorage.setItem(THEME_STORAGE_KEY, 'dark');
    initTheme();
    expect(useTheme.getState().pref).toBe('dark');
    expect(html()).toBe('night');
  });

  it('starts from a saved style theme, whatever the system says', () => {
    const system = fakeSystem(true);
    localStorage.setItem(THEME_STORAGE_KEY, 'indigo');
    initTheme();
    expect(useTheme.getState().pref).toBe('indigo');
    expect(html()).toBe('indigo');
    act(() => system.set(false));
    expect(html()).toBe('indigo');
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
    expect(screen.getByRole('radio', { name: 'Whiteboard' })).toHaveFocus();
    expect(html()).toBe('whiteboard');
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Whiteboard' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('radio', { name: 'Nocturne' })).toHaveFocus();
    expect(html()).toBe('nocturne');
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Nocturne' }), { key: 'End' });
    fireEvent.keyDown(screen.getByRole('radio', { name: 'Whiteboard' }), { key: 'ArrowDown' });
    expect(screen.getByRole('radio', { name: 'System' })).toHaveFocus();
    expect(useTheme.getState().pref).toBe('system');
  });
});
