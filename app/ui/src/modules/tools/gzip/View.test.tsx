import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { base64ToBytes } from '../lib/bytes';
import { useTools } from '../store';
import GzipTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const output = () => screen.getByLabelText('Output') as HTMLTextAreaElement;
/** `gzip -c tệp.txt`, the file holding "Xin chào, Workdesk!\n". */
const GNU_GZIP_FILE = 'H4sICKCaDmsAA3Thu4dwLnR4dACLyMxTSM44vCBfRyE8vyg7JbU4W5ELABj7wIEVAAAA';

describe('the GZIP tool', () => {
  it('compresses text to base64, and the output decompresses back', async () => {
    render(<GzipTool />);
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'Xin chào, Workdesk! '.repeat(20) } });
    expect(output().value.startsWith('H4sI')).toBe(true);
    expect(screen.getByText(/^420 bytes → \d+ bytes · compressed size: \d+(\.\d)?% of the original$/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Use the output as input' }));
    expect(screen.getByRole('button', { name: 'Decompress' })).toHaveAttribute('aria-pressed', 'true');
    expect(output().value).toBe('Xin chào, Workdesk! '.repeat(20));
  });

  it('names the format of data in another one, and switches to it', async () => {
    render(<GzipTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Decompress' }));
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'eJzLSM3JyQcABiwCFQ==' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('This is zlib data (it has a zlib header). Choose zlib as the format.');
    fireEvent.click(screen.getByRole('button', { name: 'Use zlib' }));
    expect(output().value).toBe('hello');
  });

  it('says where the base64 breaks', async () => {
    render(<GzipTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Decompress' }));
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'H4sI\nAA!A' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Line 2, column 3: “!” is not base64.');
  });

  it('decompresses an opened .gz file: its kept name, content and Save', async () => {
    const { container } = render(<GzipTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Decompress' }));
    fireEvent.click(screen.getByRole('button', { name: 'File' }));
    const bytes = base64ToBytes(GNU_GZIP_FILE);
    if (!bytes.ok) throw new Error('bad test data');
    const input = container.querySelector('input[type="file"]') as HTMLInputElement;
    fireEvent.change(input, { target: { files: [new File([bytes.bytes as Uint8Array<ArrayBuffer>], 'download.gz')] } });
    expect(await screen.findByRole('button', { name: 'Save tệp.txt…' }, { timeout: 2000 })).toBeInTheDocument();
    expect(screen.getByText(/^Original name: tệp\.txt · modified /)).toBeInTheDocument();
    expect((screen.getByLabelText('Content') as HTMLTextAreaElement).value).toBe('Xin chào, Workdesk!\n');
  });

  it('says what a file in the wrong format is', async () => {
    const { container } = render(<GzipTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Decompress' }));
    fireEvent.click(screen.getByRole('button', { name: 'File' }));
    const input = container.querySelector('input[type="file"]') as HTMLInputElement;
    fireEvent.change(input, { target: { files: [new File(['just some notes\n'], 'notes.txt')] } });
    expect(await screen.findByRole('alert', {}, { timeout: 2000 })).toHaveTextContent('This is plain text, not compressed data: there is nothing to decompress.');
  });
});
