import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';

// jsdom has no image decoder and no canvas: these answer for the webview.
vi.mock('../lib/image', async (orig) => ({
  ...(await orig<typeof import('../lib/image')>()),
  decodeImage: vi.fn(),
  drawImage: vi.fn(),
  canvasToBlob: vi.fn(),
  canEncode: vi.fn(),
}));
vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const image = await import('../lib/image');
const { useTools } = await import('../store');
const { default: ImageConvertTool } = await import('./View');

const decode = vi.mocked(image.decodeImage);
const draw = vi.mocked(image.drawImage);
const toBlob = vi.mocked(image.canvasToBlob);
const canEncode = vi.mocked(image.canEncode);
const revokeUrl = vi.fn();

/** What the fake encoder writes: 300 bytes of PNG (a thumbnail too), 100 of JPEG or WebP. */
const ENCODED_SIZE = { png: 300, jpeg: 100, webp: 100 };

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  resetMockApi();
  decode.mockReset().mockImplementation(async () => ({ image: new Image(), width: 400, height: 200, close: vi.fn() }));
  draw.mockReset().mockImplementation((_image, width, height) => ({ width, height }) as HTMLCanvasElement);
  toBlob.mockReset().mockImplementation(async (_canvas, kind) => new Blob([new Uint8Array(ENCODED_SIZE[kind])], { type: image.IMAGE_KINDS[kind].mime }));
  canEncode.mockReset().mockReturnValue(true);
  revokeUrl.mockClear();
  URL.createObjectURL = vi.fn(() => 'blob:thumb');
  URL.revokeObjectURL = revokeUrl;
});

const bytes = (...parts: (number[] | string)[]) =>
  new Uint8Array(parts.flatMap((p) => (typeof p === 'string' ? [...p].map((c) => c.charCodeAt(0)) : p)));
/** A file of `size` bytes that starts like an image of `kind`. */
function imageFile(name: string, kind: 'jpeg' | 'gif' | 'png' | 'heic' | 'svg', size = 1000): File {
  const head = {
    jpeg: bytes([0xff, 0xd8, 0xff, 0xe0]),
    gif: bytes('GIF89a'),
    png: bytes([0x89], 'PNG', [0x0d, 0x0a, 0x1a, 0x0a]),
    heic: bytes([0, 0, 0, 24], 'ftypheic', [0, 0, 0, 0], 'mif1heic'),
    svg: bytes('<svg xmlns="http://www.w3.org/2000/svg">'),
  }[kind];
  const data = new Uint8Array(size);
  data.set(head);
  return new File([data], name, { type: '' });
}

const addFiles = (container: HTMLElement, files: File[]) =>
  fireEvent.change(container.querySelector('input[type="file"]') as HTMLInputElement, { target: { files } });
const row = (name: string) => within(screen.getByText(name).closest('li') as HTMLElement);

describe('the Image Converter tool', () => {
  it('converts the images added, one after another, and saves them all into a folder', async () => {
    const { container } = render(<ImageConvertTool />);
    expect(screen.getByText('Add images to convert them. They are read on this computer; nothing is uploaded.')).toBeInTheDocument();
    addFiles(container, [imageFile('a.jpg', 'jpeg'), imageFile('b.gif', 'gif')]);
    expect(await screen.findByText('2 images converted: 2 kB → 600 bytes (-70%)', {}, { timeout: 2000 })).toBeInTheDocument();
    expect(row('a.jpg').getByText('JPEG · 400 × 200 px · 1 kB')).toBeInTheDocument();
    expect(row('a.jpg').getByText('→ PNG · 400 × 200 px · 300 bytes (-70%)')).toBeInTheDocument();
    expect(screen.getByText(/A GIF keeps only the first frame of its animation\./)).toBeInTheDocument();
    // Each was drawn at its size, with no background, and encoded as PNG.
    expect(draw).toHaveBeenCalledWith(expect.anything(), 400, 200, undefined);
    expect(toBlob).toHaveBeenCalledWith(expect.anything(), 'png', undefined);

    mockApi.pickFolder.mockResolvedValue('/home/me/Ảnh');
    fireEvent.click(screen.getByRole('button', { name: 'Save all…' }));
    await vi.waitFor(() => expect(mockApi.filesSaveToFolder).toHaveBeenCalledTimes(2));
    expect(mockApi.filesSaveToFolder).toHaveBeenNthCalledWith(1, '/home/me/Ảnh', 'a.png', new Uint8Array(300));
    expect(mockApi.filesSaveToFolder).toHaveBeenNthCalledWith(2, '/home/me/Ảnh', 'b.png', new Uint8Array(300));
  });

  it('converts again when the options change: JPEG at a quality, fitted within a box', async () => {
    const { container } = render(<ImageConvertTool />);
    addFiles(container, [imageFile('a.png', 'png')]);
    expect(await row('a.png').findByText('→ PNG · 400 × 200 px · 300 bytes (-70%)', {}, { timeout: 2000 })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'JPEG' }));
    fireEvent.change(screen.getByLabelText('Quality'), { target: { value: '70' } });
    fireEvent.click(screen.getByRole('button', { name: 'Fit within' }));
    fireEvent.change(screen.getByLabelText('Width (px)'), { target: { value: '100' } });
    fireEvent.change(screen.getByLabelText('Height (px)'), { target: { value: '100' } });
    expect(screen.getByText(/JPEG has no transparency: transparent parts become white\./)).toBeInTheDocument();
    expect(await row('a.png').findByText('→ JPEG · 100 × 50 px · 100 bytes (-90%)', {}, { timeout: 2000 })).toBeInTheDocument();
    expect(draw).toHaveBeenLastCalledWith(expect.anything(), 100, 50, 'white');
    expect(toBlob).toHaveBeenLastCalledWith(expect.anything(), 'jpeg', 0.7);
    // The image was decoded twice, its thumbnail made once.
    expect(decode).toHaveBeenCalledTimes(2);
    expect(draw.mock.calls.filter(([, width]) => width === 96)).toHaveLength(1);

    mockApi.pickToolSavePath.mockResolvedValue('/home/me/a.jpg');
    fireEvent.click(row('a.png').getByRole('button', { name: 'Save a.jpg…' }));
    await vi.waitFor(() => expect(mockApi.filesSave).toHaveBeenCalled());
    expect(mockApi.pickToolSavePath).toHaveBeenCalledWith('a.jpg', [{ name: 'JPEG', extensions: ['jpg', 'jpeg'] }]);
  });

  it('says why an image could not be converted, and what to do', async () => {
    decode.mockImplementation(async (blob) => {
      const name = (blob as File).name;
      if (name.endsWith('.HEIC')) throw new image.ImageError('undecodable');
      if (name.endsWith('.svg')) throw new image.ImageError('noSize');
      if (name === 'broken.jpg') throw new image.ImageError('undecodable');
      return { image: new Image(), width: 20_000, height: 20_000, close: vi.fn() };
    });
    const { container } = render(<ImageConvertTool />);
    addFiles(container, [imageFile('IMG_1.HEIC', 'heic'), imageFile('icon.svg', 'svg'), imageFile('broken.jpg', 'jpeg'), imageFile('huge.png', 'png')]);
    expect(await screen.findByText('4 could not be converted.', {}, { timeout: 2000 })).toBeInTheDocument();
    expect(row('IMG_1.HEIC').getByText("This system can't read HEIC images. Export it as JPEG or PNG from an app that opens it, then add that.")).toBeInTheDocument();
    expect(row('icon.svg').getByText(/^This SVG has no width and height, so it has no size to draw at\./)).toBeInTheDocument();
    expect(row('broken.jpg').getByText("This JPEG file is damaged or cut short, so it can't be read.")).toBeInTheDocument();
    expect(row('huge.png').getByText(/^20000 × 20000 px is more than a canvas holds/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save all…' })).toBeDisabled();

    // A file that can't be decoded is not tried again for other options; one too big is.
    decode.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'Fit within' }));
    expect(await row('huge.png').findByText('→ PNG · 1920 × 1920 px · 300 bytes (-70%)', {}, { timeout: 2000 })).toBeInTheDocument();
    expect(decode).toHaveBeenCalledTimes(1);
  });

  it('offers WebP only where the system writes it', () => {
    canEncode.mockReturnValue(false);
    const { unmount } = render(<ImageConvertTool />);
    expect(screen.queryByRole('button', { name: 'WebP' })).toBeNull();
    expect(screen.getByText(/WebP isn't offered: this system can't write it\./)).toBeInTheDocument();
    unmount();
    canEncode.mockReturnValue(true);
    render(<ImageConvertTool />);
    expect(screen.getByRole('button', { name: 'WebP' })).toBeInTheDocument();
  });

  it('removes an image, letting go of its thumbnail, and clears the list', async () => {
    const { container } = render(<ImageConvertTool />);
    addFiles(container, [imageFile('a.png', 'png'), imageFile('b.png', 'png')]);
    expect(await screen.findByText(/^2 images converted/, {}, { timeout: 2000 })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Remove a.png' }));
    expect(screen.queryByText('a.png')).toBeNull();
    expect(revokeUrl).toHaveBeenCalledWith('blob:thumb');
    expect(screen.getByText('1 image converted: 1 kB → 300 bytes (-70%)')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear all' }));
    expect(screen.getByText('Add images to convert them. They are read on this computer; nothing is uploaded.')).toBeInTheDocument();
  });

  it('holds at most 1 GiB of converted images, and converts the rest once some are removed', async () => {
    // Each converted image (drawn at 400 px; a thumbnail is smaller) says it is 400 MiB.
    const MIB = 1024 * 1024;
    toBlob.mockImplementation(async (canvas, kind) => {
      const blob = new Blob([new Uint8Array(ENCODED_SIZE[kind])], { type: image.IMAGE_KINDS[kind].mime });
      if (canvas.width === 400) Object.defineProperty(blob, 'size', { value: 400 * MIB });
      return blob;
    });
    const { container } = render(<ImageConvertTool />);
    addFiles(container, ['a', 'b', 'c', 'd'].map((n) => imageFile(`${n}.jpg`, 'jpeg')));
    expect(await screen.findByText(/^2 images converted: .* 2 could not be converted\.$/, {}, { timeout: 2000 })).toBeInTheDocument();
    const full = 'Not converted yet: the converted images above already take 1.1 GB of memory. Save them, then remove some, and this one is converted.';
    expect(row('c.jpg').getByText(full)).toBeInTheDocument();
    expect(row('d.jpg').getByText(full)).toBeInTheDocument();
    // c was converted and its result dropped; d, after it, was not even decoded.
    expect(decode).toHaveBeenCalledTimes(3);

    fireEvent.click(screen.getByRole('button', { name: 'Remove b.jpg' }));
    await vi.waitFor(() => expect(row('c.jpg').getByText(/^→ PNG · 400 × 200 px/)).toBeInTheDocument(), { timeout: 2000 });
    await vi.waitFor(() => expect(row('d.jpg').getByText(full)).toBeInTheDocument(), { timeout: 2000 });
    expect(decode).toHaveBeenCalledTimes(5);
  });
});
