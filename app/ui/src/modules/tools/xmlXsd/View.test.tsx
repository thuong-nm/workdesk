import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import type { XsdInput, XsdResult } from './logic';

// The checks themselves are tested with real xmllint in logic.test.ts; here the runner answers what each test says.
const answer = vi.hoisted(() => ({ next: (_input: XsdInput): XsdResult | 'timeout' => ({ kind: 'valid', schema: true, notes: [] }) }));
vi.mock('./runner', () => ({
  TIMEOUT_MS: 20_000,
  XsdRunner: class {
    run(input: XsdInput, done: (o: unknown) => void) {
      const r = answer.next(input);
      done(r === 'timeout' ? { input, kind: 'timeout' } : { input, kind: 'done', result: r });
    }
    cancel() {}
    dispose() {}
  },
}));
vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { useTools } = await import('../store');
const { useToasts } = await import('@/stores/toasts');
const { default: XmlXsdTool } = await import('./View');

beforeEach(() => {
  vi.useFakeTimers();
  useTools.setState({ states: {} });
  useToasts.setState({ toasts: [] });
  answer.next = () => ({ kind: 'valid', schema: true, notes: [] });
});

/** Lets the debounce pass, so the check runs. */
const settle = () => act(() => vi.advanceTimersByTime(400));
const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe('the XML / XSD tool', () => {
  it('fills an order and its schema as the example, and says it is valid', async () => {
    const seen: XsdInput[] = [];
    answer.next = (input) => (seen.push(input), { kind: 'valid', schema: true, notes: [] });
    render(<XmlXsdTool />);
    expect(screen.getByText('Type, paste or open some XML to check it.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    await settle();
    expect(screen.getByRole('status')).toHaveTextContent('Valid: the XML follows the schema.');
    expect(seen.at(-1)?.xml).toContain('<order id="A-1042">');
    expect(seen.at(-1)?.schema).toContain('<xs:schema');
  });

  it('says well-formed without a schema', async () => {
    answer.next = () => ({ kind: 'valid', schema: false, notes: [] });
    render(<XmlXsdTool />);
    type('XML', '<a/>');
    await settle();
    expect(screen.getByRole('status')).toHaveTextContent('Well-formed XML. Add a schema to check it against one.');
  });

  it('lists the problems with where they are and the text around a parse error', async () => {
    answer.next = () => ({
      kind: 'notWellFormed',
      problems: [{ where: { file: 'xml' }, line: 2, kind: 'parser error', message: 'Opening and ending tag mismatch: id line 2 and ide', context: { text: '  <id>1</ide>', caret: '             ^' } }],
    });
    render(<XmlXsdTool />);
    type('XML', '<order>\n  <id>1</ide>\n</order>');
    await settle();
    expect(screen.getByRole('alert')).toHaveTextContent('Not well-formed XML: 1 problem.');
    const list = screen.getByRole('list', { name: 'Problems' });
    expect(list).toHaveTextContent('XML, line 2 · parser error');
    expect(list).toHaveTextContent('Opening and ending tag mismatch: id line 2 and ide');
    expect(list.querySelector('pre')?.textContent).toBe('  <id>1</ide>\n             ^');
  });

  it('asks for the files the schema includes, and takes them under their names', async () => {
    answer.next = () => ({ kind: 'badSchema', missing: ['types.xsd'], problems: [{ where: { file: 'schema' }, line: 2, kind: 'Schemas parser error', message: 'Failed to load the document', context: null }] });
    render(<XmlXsdTool />);
    type('XML', '<order>5</order>');
    type('XSD schema', '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:include schemaLocation="types.xsd"/></xs:schema>');
    await settle();
    expect(screen.getByText('The schema names “types.xsd”: add it here.')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('The schema has a problem');
    expect(screen.getByText(/It includes or imports “types.xsd”, which isn’t here/)).toBeInTheDocument();

    const inputs = screen.getByRole('region', { name: 'Included files' }).querySelector('input[type=file]') as HTMLInputElement;
    await act(async () => {
      fireEvent.change(inputs, { target: { files: [new File(['<xs:schema/>'], 'types.xsd'), new File(['<a/>'], 'schema.xsd')] } });
    });
    expect(screen.getByText('types.xsd', { selector: 'span' })).toBeInTheDocument();
    expect(screen.queryByText('The schema names “types.xsd”: add it here.')).toBeNull();
    expect(useToasts.getState().toasts.at(-1)?.title).toMatch(/“schema.xsd” is the name this tool gives/);
    fireEvent.click(screen.getByRole('button', { name: 'Remove types.xsd' }));
    expect(screen.getByText('The schema names “types.xsd”: add it here.')).toBeInTheDocument();
  });

  it('says when a check was stopped for taking too long', async () => {
    answer.next = () => 'timeout';
    render(<XmlXsdTool />);
    type('XML', '<a/>');
    await settle();
    expect(screen.getByRole('alert')).toHaveTextContent('The check took longer than 20 seconds and was stopped.');
  });
});
