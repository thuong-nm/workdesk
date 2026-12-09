import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import XmlFormatTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const output = () => screen.getByLabelText('Output') as HTMLTextAreaElement;

describe('the XML Formatter tool', () => {
  it('formats the example, keeping text and preserved space as written', () => {
    render(<XmlFormatTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(output().value).toContain('\n    <customer>Nguyễn Văn An</customer>\n');
    expect(output().value).toContain('<note xml:space="preserve">  Leave it at the door,\n  please.  </note>');
    expect(output().value).toContain("<orders xmlns:x=\"urn:example:notes\" count='2'>");
    expect(screen.getByText(/^Well-formed XML, 14 elements\./)).toBeInTheDocument();
  });

  it('minifies, dropping comments when asked to', () => {
    render(<XmlFormatTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Minify' }));
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: '<!-- c -->\n<a>\n  <b>x</b>\n</a>' } });
    expect(output().value).toBe('<!-- c --><a><b>x</b></a>');
    fireEvent.click(screen.getByRole('switch', { name: 'Keep comments' }));
    expect(output().value).toBe('<a><b>x</b></a>');
  });

  it('explains an error with its line and column', () => {
    render(<XmlFormatTool />);
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: '<list>\n  <item>a</itme>\n</list>' } });
    expect(screen.getByRole('alert')).toHaveTextContent('Line 2, column 10: <item> opened on line 2 is closed by </itme>. Make the two names the same.');
    expect(output().value).toBe('');
  });

  it('shows no error for an empty input', () => {
    render(<XmlFormatTool />);
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
