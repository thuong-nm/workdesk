import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import SqlFormatTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

/** Lets the formatting run: it waits for typing to stop, and (without workers) loads the formatter first. */
const settle = () =>
  act(async () => {
    vi.advanceTimersByTime(200);
    await vi.dynamicImportSettled();
  });

const change = async (field: HTMLElement, value: string) => {
  fireEvent.change(field, { target: { value } });
  await settle();
};

const input = () => screen.getByLabelText('Input') as HTMLTextAreaElement;
const output = () => screen.getByLabelText('Output') as HTMLTextAreaElement;

describe('the SQL Formatter tool', () => {
  it('formats in the chosen dialect and case, and says where the dialect stops reading', async () => {
    render(<SqlFormatTool />);
    await change(screen.getByLabelText('Dialect'), 'postgresql');
    await change(input(), 'select `a` from t');
    expect(screen.getByRole('alert')).toHaveTextContent('Line 1, column 8: “`” isn’t read here in PostgreSQL. Is the dialect right?');
    await change(screen.getByLabelText('Dialect'), 'mysql');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(output().value).toBe('SELECT\n  `a`\nFROM\n  t');
    fireEvent.click(screen.getByRole('button', { name: 'lower' }));
    await settle();
    expect(output().value).toBe('select\n  `a`\nfrom\n  t');
  });
});
