import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import type { DecodedImage } from '../lib/image';

// jsdom decodes no images and has no canvas: the image functions are stand-ins, the canvas a context that records.
const decodeImage = vi.hoisted(() => vi.fn());
const imagePixels = vi.hoisted(() => vi.fn());
const canvasToBlob = vi.hoisted(() => vi.fn());
vi.mock('../lib/image', async (orig) => ({ ...(await orig<typeof import('../lib/image')>()), decodeImage, imagePixels, canvasToBlob }));
vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { ImageError } = await import('../lib/image');
const { useTools } = await import('../store');
const { default: ColorBlindTool } = await import('./View');

class FakeImageData {
  constructor(
    readonly data: Uint8ClampedArray,
    readonly width: number,
    readonly height: number,
  ) {}
}
const drawn: FakeImageData[] = [];

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  resetMockApi();
  drawn.length = 0;
  vi.stubGlobal('ImageData', FakeImageData);
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => ({ putImageData: (d: FakeImageData) => drawn.push(d) }) as unknown as CanvasRenderingContext2D,
  );
  decodeImage.mockReset();
  imagePixels.mockReset();
  canvasToBlob.mockReset();
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A 2 × 1 image, pure red then white, decoded at `width` × `height` (the pixels are what was simulated). */
function serveImage(width = 2, height = 1) {
  decodeImage.mockResolvedValue({ image: { src: 'blob:photo' }, width, height, close: vi.fn() } as unknown as DecodedImage);
  imagePixels.mockReturnValue({ data: Uint8ClampedArray.from([255, 0, 0, 255, 255, 255, 255, 255]), width: 2, height: 1 });
}

function openImage(container: HTMLElement, file = new File(['png'], 'photo.jpg', { type: 'image/jpeg' })) {
  fireEvent.change(container.querySelector('input[type="file"]') as HTMLInputElement, { target: { files: [file] } });
}

const lastDrawn = () => [...drawn[drawn.length - 1].data];

describe('the Color Blind Simulator', () => {
  it('shows the original beside the simulation, named, and says what the condition affects', async () => {
    serveImage();
    const { container } = render(<ColorBlindTool />);
    expect(screen.getByText('Deuteranopia')).toBeInTheDocument();
    expect(screen.getByText(/^Red–green, the most common kind/)).toBeInTheDocument();
    openImage(container);
    expect(await screen.findByRole('img', { name: 'The image as seen with Deuteranopia' })).toBeInTheDocument();
    expect(screen.getByRole('img', { name: 'Original' })).toHaveAttribute('src', 'blob:photo');
    // Pure red under deuteranopia; white stays white.
    expect(lastDrawn()).toEqual([163, 144, 0, 255, 255, 255, 255, 255]);
    expect(imagePixels).toHaveBeenCalledWith(expect.anything(), 4096);
    expect(screen.queryByText(/^Simulated at/)).toBeNull();
  });

  it('simulates again when the type or severity changes, and names the milder form', async () => {
    serveImage();
    const { container } = render(<ColorBlindTool />);
    openImage(container);
    await screen.findByRole('img', { name: 'The image as seen with Deuteranopia' });
    fireEvent.click(screen.getByRole('button', { name: 'Red (protan)' }));
    expect(await screen.findByRole('img', { name: 'The image as seen with Protanopia' })).toBeInTheDocument();
    expect(lastDrawn().slice(0, 3)).toEqual([109, 95, 0]);
    fireEvent.change(screen.getByLabelText('Severity'), { target: { value: '60' } });
    expect(await screen.findByRole('img', { name: 'The image as seen with Protanomaly (60%)' })).toBeInTheDocument();
    expect(screen.getAllByText('Protanomaly (60%)').length).toBeGreaterThan(0);
    // Remembered for next time.
    expect(JSON.parse(window.localStorage.getItem('workdesk.tools.options.colorBlind') ?? '{}')).toEqual({ deficiency: 'protan', severity: 60 });
  });

  it('says when a large image was simulated smaller, and saves the simulation as a PNG named after the condition', async () => {
    serveImage(6000, 3000);
    canvasToBlob.mockResolvedValue(new Blob(['png'], { type: 'image/png' }));
    mockApi.pickToolSavePath.mockResolvedValue('/home/me/photo-deuteranopia.png');
    const { container } = render(<ColorBlindTool />);
    openImage(container);
    expect(await screen.findByText('Simulated at 2 × 1 px; the original is 6000 × 3000.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save simulated image…' }));
    await vi.waitFor(() => expect(mockApi.filesSave).toHaveBeenCalled());
    expect(mockApi.pickToolSavePath).toHaveBeenCalledWith('photo-deuteranopia.png', [{ name: 'PNG', extensions: ['png'] }]);
    expect(canvasToBlob).toHaveBeenCalledWith(expect.any(HTMLCanvasElement), 'png');
  });

  it('says what to do with a file it can’t open', async () => {
    decodeImage.mockRejectedValue(new ImageError('undecodable'));
    const { container } = render(<ColorBlindTool />);
    openImage(container, new File(['just text'], 'notes.txt', { type: '' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('This file is not an image this tool can read. Open a PNG, JPEG, GIF, WebP, BMP or SVG file.');
  });
});
