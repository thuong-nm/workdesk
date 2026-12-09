import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

// jsdom decodes no images: the decoder answers for the webview.
vi.mock('../lib/image', async (orig) => ({ ...(await orig<typeof import('../lib/image')>()), decodeImage: vi.fn() }));
vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { decodeImage, ImageError } = await import('../lib/image');
const { bytesToBase64, utf8Encode } = await import('../lib/bytes');
const { useTools } = await import('../store');
const { default: Base64ImageTool } = await import('./View');

const decode = vi.mocked(decodeImage);
const createUrl = vi.fn(() => 'blob:preview');
const revokeUrl = vi.fn();
const writeText = vi.fn();

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  resetMockApi();
  decode.mockReset();
  decode.mockResolvedValue({ image: new Image(), width: 48, height: 48, close: vi.fn() });
  createUrl.mockClear();
  revokeUrl.mockClear();
  writeText.mockReset().mockResolvedValue(undefined);
  URL.createObjectURL = createUrl;
  URL.revokeObjectURL = revokeUrl;
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
});

const output = () => screen.getByLabelText('Output') as HTMLTextAreaElement;
const openFile = (container: HTMLElement, file: File) =>
  fireEvent.change(container.querySelector('input[type="file"]') as HTMLInputElement, { target: { files: [file] } });

/** A PNG's first bytes, then `size` bytes in all. */
function pngFile(size: number, name = 'big.png'): File {
  const bytes = new Uint8Array(size);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return new File([bytes], name, { type: 'image/png' });
}

describe('Image → Base64', () => {
  it('turns the example into a data URI, or the base64 alone, with its preview and details', async () => {
    render(<Base64ImageTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(await screen.findByText('48 × 48 px')).toBeInTheDocument();
    expect(output().value).toMatch(/^data:image\/png;base64,iVBORw0KGgo[A-Za-z0-9+/]+=*$/);
    expect(screen.getByText('PNG · image/png')).toBeInTheDocument();
    expect(screen.getByText('example.png · 263 bytes')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: 'The image' })).toHaveAttribute('src', 'blob:preview');

    fireEvent.change(screen.getByLabelText('Write as'), { target: { value: 'base64' } });
    expect(output().value).toMatch(/^iVBORw0KGgo/);
    fireEvent.change(screen.getByLabelText('Write as'), { target: { value: 'html' } });
    expect(output().value).toMatch(/^<img src="data:image\/png;base64,iVBOR.*" alt="">$/);
  });

  it('refuses a file whose bytes are no image, whatever it is called', async () => {
    const { container } = render(<Base64ImageTool />);
    openFile(container, new File(['just some text'], 'notes.png', { type: 'image/png' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      '“notes.png” is not an image: its bytes are not a PNG, JPEG, GIF, WebP, BMP, ICO, SVG, AVIF, HEIC or TIFF image. Open one of those.',
    );
    expect(screen.queryByLabelText('Output')).toBeNull();
  });

  it('shows the beginning of a big output, and copies and saves all of it', async () => {
    const { container } = render(<Base64ImageTool />);
    openFile(container, pngFile(800_000));
    expect(await screen.findByText(/^Showing the first 1,000,000 of 1,066,690 characters/)).toBeInTheDocument();
    expect(output().value).toHaveLength(1_000_000);
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    expect(writeText).toHaveBeenCalledTimes(1);
    expect(writeText.mock.calls[0][0]).toHaveLength(1_066_690);

    mockApi.pickToolSavePath.mockResolvedValue('/home/me/big.png.txt');
    fireEvent.click(screen.getByRole('button', { name: 'Save…' }));
    await vi.waitFor(() => expect(mockApi.filesSave).toHaveBeenCalled());
    expect(mockApi.pickToolSavePath).toHaveBeenCalledWith('big.png.txt', [{ name: 'Text file', extensions: ['txt'] }]);
    expect(mockApi.filesSave.mock.calls[0][1]).toHaveLength(1_066_690);
  });

  it("says when this system can't show the image, and still gives its base64", async () => {
    decode.mockRejectedValue(new ImageError('undecodable'));
    const { container } = render(<Base64ImageTool />);
    const heic = new Uint8Array([0, 0, 0, 24, ...utf8Encode('ftypheic'), 0, 0, 0, 0, ...utf8Encode('mif1heic')]);
    openFile(container, new File([heic], 'IMG_0001.HEIC', { type: '' }));
    expect(await screen.findByText("This system can't show HEIC images, so there is no preview or pixel size; the data itself is fine.")).toBeInTheDocument();
    expect(output().value).toBe(`data:image/heic;base64,${bytesToBase64(heic)}`);
    expect(screen.queryByText('Pixel size')).toBeNull();
  });
});

describe('Base64 → Image', () => {
  const toImage = () => fireEvent.click(screen.getByRole('button', { name: 'Base64 → Image' }));
  const input = (value: string) => fireEvent.change(screen.getByLabelText('Input'), { target: { value } });

  it('shows the example and saves it as the kind its bytes are', async () => {
    decode.mockResolvedValue({ image: new Image(), width: 96, height: 64, close: vi.fn() });
    render(<Base64ImageTool />);
    toImage();
    expect(screen.getByText('The image shows here once you paste its base64.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(await screen.findByText('96 × 64 px')).toBeInTheDocument();
    expect(screen.getByText('SVG · image/svg+xml')).toBeInTheDocument();
    expect(screen.getByText('311 bytes')).toBeInTheDocument();

    mockApi.pickToolSavePath.mockResolvedValue('/home/me/image.svg');
    fireEvent.click(screen.getByRole('button', { name: 'Save image…' }));
    await vi.waitFor(() => expect(mockApi.filesSave).toHaveBeenCalled());
    expect(mockApi.pickToolSavePath).toHaveBeenCalledWith('image.svg', [{ name: 'SVG', extensions: ['svg'] }]);
    expect(new TextDecoder().decode(mockApi.filesSave.mock.calls[0][1])).toMatch(/^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" width="96"/);
  });

  it('goes by the bytes when the data URI names another type, and says so', async () => {
    render(<Base64ImageTool />);
    toImage();
    input(`data:image/jpeg;base64,${bytesToBase64(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0]))}`);
    expect(await screen.findByText('The data URI says image/jpeg, but the bytes are a PNG image: it is shown and saved as PNG.')).toBeInTheDocument();
    expect(screen.getByText('PNG · image/png')).toBeInTheDocument();
  });

  it('says where the base64 breaks, and what bytes that are no image hold', async () => {
    render(<Base64ImageTool />);
    toImage();
    input('iVBOR\nw0!K');
    expect(await screen.findByRole('alert')).toHaveTextContent('Line 2, column 3: “!” is not base64.');
    input(bytesToBase64(utf8Encode('hello world')));
    expect(await screen.findByRole('alert')).toHaveTextContent('These bytes are text (“hello world”), not an image. To decode text, use the Base64 Text tool.');
    input('data:image/png;base64');
    expect(await screen.findByRole('alert')).toHaveTextContent('A data URI needs a comma before its data');
  });

  it('says when the image is damaged', async () => {
    decode.mockRejectedValue(new ImageError('undecodable'));
    render(<Base64ImageTool />);
    toImage();
    input(bytesToBase64(new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2, 3])));
    expect(await screen.findByText("This JPEG image can't be shown: it is probably cut short or damaged.")).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save image…' })).toBeInTheDocument();
  });
});
