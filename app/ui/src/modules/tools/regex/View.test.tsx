import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import RegexTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const result = () => screen.getByLabelText('Result') as HTMLTextAreaElement;

describe('the Regular Expression tool', () => {
  it('runs the example: highlights, lists and replaces the dates', async () => {
    render(<RegexTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(await screen.findByText('4 matches')).toBeInTheDocument();
    expect(screen.getByTitle('Match 1: line 1, column 12')).toHaveTextContent('2026-01-15');
    expect(screen.getAllByRole('row')).toHaveLength(5);
    expect(result().value).toContain('Kickoff on 15/01/2026, review on 02/03/2026.');
    expect(result().value).toContain('Not dates: 2026-1-5, 20260115, 12026-01-15.');
  });

  it('finds only the first match without g, and says so', async () => {
    render(<RegexTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    await screen.findByText('4 matches');
    fireEvent.click(screen.getByRole('switch', { name: 'g: global' }));
    expect(await screen.findByText('1 match')).toBeInTheDocument();
    expect(screen.getByText(/Without g, JavaScript stops at the first match/)).toBeInTheDocument();
    expect(result().value).toContain('Kickoff on 15/01/2026, review on 2026-03-02.');
  });

  it('explains an invalid expression', async () => {
    render(<RegexTool />);
    fireEvent.change(screen.getByLabelText('Expression'), { target: { value: '(a' } });
    expect(await screen.findByRole('alert')).toHaveTextContent(/This expression is not valid: .*regular expression/);
    expect(screen.getByLabelText('Expression')).toHaveAttribute('aria-invalid', 'true');
  });
});
