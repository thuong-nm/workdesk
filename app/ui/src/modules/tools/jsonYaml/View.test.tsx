import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import JsonYamlTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const input = () => screen.getByLabelText('Input') as HTMLTextAreaElement;
const output = () => screen.getByLabelText('Output') as HTMLTextAreaElement;

describe('the JSON ⇄ YAML tool', () => {
  it('converts, then swaps the output in and the direction round', () => {
    render(<JsonYamlTool />);
    fireEvent.change(input(), { target: { value: '{"id":12345678901234567890,"price":1.50}' } });
    expect(output().value).toBe('id: 12345678901234567890\nprice: 1.50\n');
    fireEvent.click(screen.getByRole('button', { name: 'Use the output as input' }));
    expect(input().value).toBe('id: 12345678901234567890\nprice: 1.50\n');
    expect(output().value).toBe('{\n  "id": 12345678901234567890,\n  "price": 1.50\n}');
  });

  it('says where the YAML is wrong, and what a stream of documents became', () => {
    render(<JsonYamlTool />);
    fireEvent.click(screen.getByRole('button', { name: 'YAML → JSON' }));
    fireEvent.change(input(), { target: { value: 'a: 1\na: 2\n' } });
    expect(screen.getByRole('alert')).toHaveTextContent('Line 2, column 1: The key “a” is already in this map.');
    fireEvent.change(input(), { target: { value: 'a: 1\n---\nb: 2\n' } });
    expect(screen.getByText('2 YAML documents: the JSON is an array with one item for each.')).toBeInTheDocument();
  });
});
