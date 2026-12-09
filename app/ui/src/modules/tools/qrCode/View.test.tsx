import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import type { DecodedImage } from '../lib/image';

// jsdom decodes no images and has no canvas: the image functions are stand-ins that hand over pixels made here.
const decodeImage = vi.hoisted(() => vi.fn());
const imagePixels = vi.hoisted(() => vi.fn());
vi.mock('../lib/image', async (orig) => ({ ...(await orig<typeof import('../lib/image')>()), decodeImage, imagePixels }));
vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { ImageError } = await import('../lib/image');
const { useTools } = await import('../store');
const { makeQr, qrPixels } = await import('./logic');
const { default: QrCodeTool } = await import('./View');

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  resetMockApi();
  decodeImage.mockReset();
  imagePixels.mockReset();
});

const decoded = (width = 300, height = 300) => ({ image: { src: 'blob:image' }, width, height, close: vi.fn() }) as unknown as DecodedImage;

/** The pixels of a code holding `text`, as a photo of it would give. */
function pixelsOf(text: string) {
  const made = makeQr(text, 'M');
  if (!made.ok) throw new Error('did not fit');
  const side = (made.qr.matrix.size + 8) * 4;
  return { data: qrPixels(made.qr.matrix, 4, side), width: side, height: side };
}

function openImage(container: HTMLElement, file = new File(['png'], 'shot.png', { type: 'image/png' })) {
  fireEvent.change(container.querySelector('input[type="file"]') as HTMLInputElement, { target: { files: [file] } });
}

describe('the QR Code tool: Make', () => {
  it('says what to do until there is text, then shows the code and what it is made of', () => {
    render(<QrCodeTool />);
    expect(screen.getByText('Type or paste some text: its QR code shows here.')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'hello' } });
    expect(screen.getByRole('img', { name: 'QR code' })).toBeInTheDocument();
    expect(screen.getByText('Version 1 · 21 × 21 modules · Byte mode, 5 bytes')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'H · 30%' }));
    expect(screen.getByText('Version 1 · 21 × 21 modules · Byte mode, 5 bytes')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'hello world, a longer text' } });
    expect(screen.getByText(/^Version 4 · 33 × 33 modules/)).toBeInTheDocument();
  });

  it('says how to make a text that is too long fit', () => {
    render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'H · 30%' }));
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'a'.repeat(2000) } });
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Too long for level H: the text is 2,000 bytes, and at that level a QR code holds at most 1,273 bytes. Choose level M, where it fits, or shorten the text.',
    );
    expect(screen.queryByRole('img', { name: 'QR code' })).toBeNull();
  });

  it('warns about a margin narrower than scanners expect', () => {
    render(<QrCodeTool />);
    fireEvent.change(screen.getByLabelText('Input'), { target: { value: 'hi' } });
    fireEvent.change(screen.getByLabelText('Margin (modules)'), { target: { value: '1' } });
    expect(screen.getByText(/^Scanners expect a light margin of 4 modules around the code; this one has 1\./)).toBeInTheDocument();
  });

  it('saves and copies the SVG', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    mockApi.pickToolSavePath.mockResolvedValue('/home/me/qr-code.svg');
    render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    fireEvent.click(screen.getByRole('button', { name: 'Copy SVG' }));
    expect(writeText).toHaveBeenCalledWith(expect.stringMatching(/^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" width="512" height="512" viewBox="0 0 37 37"/));
    fireEvent.click(screen.getByRole('button', { name: 'Save SVG…' }));
    await vi.waitFor(() => expect(mockApi.filesSave).toHaveBeenCalled());
    expect(mockApi.pickToolSavePath).toHaveBeenCalledWith('qr-code.svg', [{ name: 'SVG', extensions: ['svg'] }]);
    expect(new TextDecoder().decode(mockApi.filesSave.mock.calls[0][1])).toContain('shape-rendering="crispEdges"');
  });

  it('says so when the system won’t take an image on the clipboard', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText: vi.fn() }, configurable: true });
    render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    fireEvent.click(screen.getByRole('button', { name: 'Copy image' }));
    const { useToasts } = await import('@/stores/toasts');
    await vi.waitFor(() => expect(useToasts.getState().toasts.map((t) => t.title)).toContain('Could not copy the image'));
  });
});

describe('the QR Code tool: Read', () => {
  it('reads a Wi-Fi code from an opened image and outlines it', async () => {
    decodeImage.mockResolvedValue(decoded());
    imagePixels.mockReturnValue(pixelsOf('WIFI:T:WPA;S:Nhà Tôi;P:secret\\;1;;'));
    const { container } = render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Read' }));
    expect(screen.getByText(/^Open an image with a QR code in it/)).toBeInTheDocument();
    openImage(container);
    expect(await screen.findByText(/^Found a QR code \(version \d+\)\.$/)).toBeInTheDocument();
    expect(screen.getByText('Wi-Fi network')).toBeInTheDocument();
    expect(screen.getByText('Nhà Tôi')).toBeInTheDocument();
    expect(screen.getByText('secret;1')).toBeInTheDocument();
    expect((screen.getByLabelText('Content') as HTMLTextAreaElement).value).toBe('WIFI:T:WPA;S:Nhà Tôi;P:secret\\;1;;');
    expect(screen.getByRole('img', { name: 'The image, with the QR code found outlined' })).toHaveAttribute('src', 'blob:image');
    expect(container.querySelectorAll('polygon')).toHaveLength(2);
  });

  it('opens a link only when asked', async () => {
    decodeImage.mockResolvedValue(decoded());
    imagePixels.mockReturnValue(pixelsOf('https://example.com/qr'));
    const { container } = render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Read' }));
    openImage(container);
    fireEvent.click(await screen.findByRole('button', { name: 'Open link' }));
    expect(mockApi.openUrl).toHaveBeenCalledTimes(1);
    expect(mockApi.openUrl).toHaveBeenCalledWith('https://example.com/qr');
  });

  it('says how to help when no code is found', async () => {
    decodeImage.mockResolvedValue(decoded(800, 600));
    imagePixels.mockReturnValue({ data: new Uint8ClampedArray(80 * 60 * 4).fill(255), width: 80, height: 60 });
    const { container } = render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Read' }));
    openImage(container);
    expect(await screen.findByRole('alert')).toHaveTextContent(/^No QR code found in this image\. Crop closer to the code/);
  });

  it('names a HEIC photo it can’t open', async () => {
    decodeImage.mockRejectedValue(new ImageError('undecodable'));
    const heic = new Uint8Array([0, 0, 0, 24, ...new TextEncoder().encode('ftypheic'), 0, 0, 0, 0, ...new TextEncoder().encode('mif1heic')]);
    const { container } = render(<QrCodeTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Read' }));
    openImage(container, new File([heic], 'IMG_0001.HEIC', { type: 'image/heic' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('This HEIC photo can’t be opened here. Convert it to JPEG or PNG first, or take a screenshot of it.');
  });
});
