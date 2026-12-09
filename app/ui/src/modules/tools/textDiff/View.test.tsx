import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import TextDiffTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe('the Text Comparer tool', () => {
  it('compares the two texts side by side, marking the changed words', async () => {
    render(<TextDiffTool />);
    expect(screen.getByText('Paste the two texts above: what changed shows here.')).toBeInTheDocument();
    type('Original', 'one\nthe quick fox\nthree');
    type('Changed', 'one\nthe slow fox\nthree\nfour');
    expect(await screen.findByText('2 lines added · 1 line removed')).toBeInTheDocument();
    const removed = screen.getByText('quick');
    expect(removed.tagName).toBe('DEL');
    expect(removed).toHaveTextContent('Removed: quick');
    expect(screen.getByText('slow').tagName).toBe('INS');
    expect(screen.getAllByRole('row')).toHaveLength(1 + 4);
  });

  it('shows the changes inline, and swaps the sides', async () => {
    render(<TextDiffTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Inline' }));
    fireEvent.click(screen.getByRole('button', { name: 'Lines' }));
    type('Original', 'a\nb');
    type('Changed', 'a\nc');
    expect(await screen.findByText('1 line added · 1 line removed')).toBeInTheDocument();
    expect(screen.getByText('b').closest('del')).not.toBeNull();
    expect(screen.queryAllByRole('row')).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: 'Swap sides' }));
    expect(screen.getByLabelText('Original')).toHaveValue('a\nc');
    expect(await screen.findByText('c', { selector: 'del *, del' })).toBeInTheDocument();
  });

  it('says when the texts are the same, or differ only in what is ignored', async () => {
    render(<TextDiffTool />);
    type('Original', 'Hello');
    type('Changed', 'Hello');
    expect(await screen.findByText('The texts are identical.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('switch', { name: 'Ignore case' }));
    type('Changed', 'HELLO');
    expect(await screen.findByText(/^No differences: the texts differ only in what is ignored/)).toBeInTheDocument();
  });

  it('folds long unchanged runs, and opens them on a click', async () => {
    render(<TextDiffTool />);
    const lines = Array.from({ length: 30 }, (_, k) => `line ${k + 1}`);
    type('Original', lines.join('\n'));
    type('Changed', [...lines.slice(0, 29), 'changed'].join('\n'));
    fireEvent.click(await screen.findByRole('button', { name: 'Show 26 unchanged lines' }));
    expect(screen.getAllByText('line 1')).toHaveLength(2);
  });
});
