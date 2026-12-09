import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { useTools } from '../store';
import HashTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

// "The quick brown fox jumps over the lazy dog", the tool's example.
const FOX_MD5 = '9e107d9d372bb6826bd81d3542a419d6';
const FOX_SHA256 = 'd7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592';

describe('the Hash & Checksum tool', () => {
  it('hashes the example with every algorithm and marks the expected one', async () => {
    render(<HashTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(await screen.findByText(FOX_SHA256)).toBeInTheDocument();
    expect(screen.getByText('414fa339')).toBeInTheDocument();
    expect(screen.getByText('of 43 bytes')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Expected checksum'), { target: { value: `${FOX_MD5.toUpperCase()}  fox.txt` } });
    expect(await screen.findByText('Matches MD5.')).toBeInTheDocument();
    expect(screen.getByText('Matches')).toBeInTheDocument();
  });

  it('says what a wrong value of a known length looks like', async () => {
    render(<HashTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    fireEvent.change(screen.getByLabelText('Expected checksum'), { target: { value: '0'.repeat(64) } });
    expect(await screen.findByText('No match. 64 hex digits is the length of SHA-256 or SHA3-256, but the value differs.')).toBeInTheDocument();
    expect(screen.getByLabelText('Expected checksum')).toHaveAttribute('aria-invalid', 'true');
  });

  it('gives HMACs with a key, without CRC32, in the chosen format', async () => {
    render(<HashTool />);
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'what do ya want for nothing?' } });
    fireEvent.change(screen.getByLabelText('HMAC key (optional)'), { target: { value: 'Jefe' } });
    expect(await screen.findByText('HMACs with your key')).toBeInTheDocument();
    expect(screen.getByText('HMAC-SHA-256')).toBeInTheDocument();
    expect(screen.queryByText('CRC32')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'HEX' }));
    expect(screen.getByText('5BDCC146BF60754E6A042426089575C75A003F089D2739839DEC58B964EC3843')).toBeInTheDocument();
  });

  it('hashes an opened file', async () => {
    const { container } = render(<HashTool />);
    fireEvent.click(screen.getByRole('button', { name: 'File' }));
    const input = container.querySelector('input[type="file"]') as HTMLInputElement;
    fireEvent.change(input, { target: { files: [new File(['abc'], 'abc.txt')] } });
    expect(await screen.findByText('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad', {}, { timeout: 2000 })).toBeInTheDocument();
    expect(screen.getByText('abc.txt · 3 bytes')).toBeInTheDocument();
  });
});
