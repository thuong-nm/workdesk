import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import JsonPathTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const output = () => screen.getByRole('textbox', { name: 'Output' }) as HTMLTextAreaElement;
const query = () => screen.getByLabelText('Query') as HTMLInputElement;

describe('the JSONPath Tester', () => {
  it('runs an example on the bookstore: the matches with their paths, and the values', async () => {
    render(<JsonPathTool />);
    expect(screen.getByText(/Paste JSON or click Example/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '$..author' }));
    expect(query().value).toBe('$..author');
    expect(await screen.findAllByText('4 matches')).not.toHaveLength(0);
    expect(screen.getByText("$['store']['book'][3]['author']")).toBeInTheDocument();
    expect(JSON.parse(output().value)).toEqual(['Nigel Rees', 'Evelyn Waugh', 'Herman Melville', 'J. R. R. Tolkien']);
  });

  it('shows the paths in the output when asked', async () => {
    render(<JsonPathTool />);
    fireEvent.click(screen.getByRole('button', { name: '$..book[-1]' }));
    await screen.findAllByText('1 match');
    fireEvent.click(screen.getByRole('button', { name: 'Paths' }));
    await screen.findByDisplayValue(/\$\['store'\]\['book'\]\[3\]/);
    expect(JSON.parse(output().value)).toEqual(["$['store']['book'][3]"]);
  });

  it('explains a query error and where it is', async () => {
    render(<JsonPathTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    fireEvent.change(query(), { target: { value: '$.store.first-name' } });
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent("Column 9: “first-name” can’t follow a dot because of its “-”: write ['first-name'].");
    expect(query()).toHaveAttribute('aria-invalid', 'true');
  });

  it('says when the query selects nothing', async () => {
    render(<JsonPathTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    fireEvent.change(query(), { target: { value: '$.store.toys' } });
    expect(await screen.findByText('The query selects nothing in this JSON.')).toBeInTheDocument();
    expect(output().value).toBe('[]');
  });

  it('shows the JSON error under the JSON', async () => {
    render(<JsonPathTool />);
    fireEvent.change(screen.getByRole('textbox', { name: 'JSON' }), { target: { value: '{"a": 1,}' } });
    fireEvent.change(query(), { target: { value: '$.a' } });
    expect(await screen.findByText(/Line 1, column 9/)).toBeInTheDocument();
  });
});
