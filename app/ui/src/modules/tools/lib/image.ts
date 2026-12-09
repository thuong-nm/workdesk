// Images for the graphic tools: what a file holds (from its first bytes), decoding with the webview's own decoder (so
// whatever it can show, a tool can open) and encoding through a canvas. Nothing leaves the computer.

export type ImageKind = 'png' | 'jpeg' | 'gif' | 'webp' | 'bmp' | 'ico' | 'svg' | 'avif' | 'heic' | 'tiff';

export const IMAGE_KINDS: Record<ImageKind, { mime: string; ext: string; name: string }> = {
  png: { mime: 'image/png', ext: 'png', name: 'PNG' },
  jpeg: { mime: 'image/jpeg', ext: 'jpg', name: 'JPEG' },
  gif: { mime: 'image/gif', ext: 'gif', name: 'GIF' },
  webp: { mime: 'image/webp', ext: 'webp', name: 'WebP' },
  bmp: { mime: 'image/bmp', ext: 'bmp', name: 'BMP' },
  ico: { mime: 'image/x-icon', ext: 'ico', name: 'ICO' },
  svg: { mime: 'image/svg+xml', ext: 'svg', name: 'SVG' },
  avif: { mime: 'image/avif', ext: 'avif', name: 'AVIF' },
  heic: { mime: 'image/heic', ext: 'heic', name: 'HEIC' },
  tiff: { mime: 'image/tiff', ext: 'tif', name: 'TIFF' },
};

/** The kind for a MIME type ("image/jpg" and "image/vnd.microsoft.icon" too); `null` for any other. */
export function kindOfMime(mime: string): ImageKind | null {
  const m = mime.trim().toLowerCase();
  if (m === 'image/jpg' || m === 'image/pjpeg') return 'jpeg';
  if (m === 'image/vnd.microsoft.icon') return 'ico';
  if (m === 'image/heif') return 'heic';
  return (Object.keys(IMAGE_KINDS) as ImageKind[]).find((k) => IMAGE_KINDS[k].mime === m) ?? null;
}

const ascii = (bytes: Uint8Array, start: number, length: number) => String.fromCharCode(...bytes.subarray(start, start + length));
const startsWith = (bytes: Uint8Array, prefix: readonly number[]) => prefix.every((b, i) => bytes[i] === b);

const AVIF_BRANDS = new Set(['avif', 'avis']);
const HEIC_BRANDS = new Set(['heic', 'heix', 'hevc', 'hevx', 'heim', 'heis', 'mif1', 'msf1']);

/** An ISO media file's brands (its `ftyp` box): what decides AVIF from HEIC. */
function ftypBrands(bytes: Uint8Array): string[] {
  if (bytes.length < 16 || ascii(bytes, 4, 4) !== 'ftyp') return [];
  const size = ((bytes[0] << 24) | (bytes[1] << 16) | (bytes[2] << 8) | bytes[3]) >>> 0;
  const end = Math.min(size, bytes.length);
  const brands = [ascii(bytes, 8, 4)];
  // Then the minor version (4 bytes), then the compatible brands.
  for (let i = 16; i + 4 <= end; i += 4) brands.push(ascii(bytes, i, 4));
  return brands;
}

/** What image a file holds, from its first bytes; `null` when it is none of the kinds above. */
export function sniffImage(bytes: Uint8Array): ImageKind | null {
  if (startsWith(bytes, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return 'png';
  if (startsWith(bytes, [0xff, 0xd8, 0xff])) return 'jpeg';
  if (ascii(bytes, 0, 6) === 'GIF87a' || ascii(bytes, 0, 6) === 'GIF89a') return 'gif';
  if (ascii(bytes, 0, 4) === 'RIFF' && ascii(bytes, 8, 4) === 'WEBP') return 'webp';
  if (ascii(bytes, 0, 2) === 'BM' && bytes.length >= 26) return 'bmp';
  if (startsWith(bytes, [0x00, 0x00, 0x01, 0x00]) && bytes.length >= 6 && (bytes[4] | bytes[5]) !== 0) return 'ico';
  if (startsWith(bytes, [0x49, 0x49, 0x2a, 0x00]) || startsWith(bytes, [0x4d, 0x4d, 0x00, 0x2a])) return 'tiff';
  const brands = ftypBrands(bytes);
  if (brands.some((b) => AVIF_BRANDS.has(b))) return 'avif';
  if (brands.some((b) => HEIC_BRANDS.has(b))) return 'heic';
  // SVG is text: an XML declaration, comments or a doctype may come first, the <svg> element soon after. (The decoder
  // drops a byte order mark.)
  const head = new TextDecoder('utf-8', { fatal: false }).decode(bytes.subarray(0, 4096)).trimStart();
  if (head.startsWith('<') && /<svg[\s>/]/i.test(head)) return 'svg';
  return null;
}

/** Why an image could not be opened or made. */
export type ImageErrorCode =
  /** The webview can't decode it (not an image, cut short, or a kind it doesn't read, such as HEIC). */
  | 'undecodable'
  /** An SVG without a width and height: it has no size to draw at. */
  | 'noSize'
  /** More pixels than a canvas can hold. */
  | 'tooBig'
  /** The webview can't write this kind (WebP on some systems). */
  | 'unsupported';

export class ImageError extends Error {
  constructor(readonly code: ImageErrorCode) {
    super(code);
    this.name = 'ImageError';
  }
}

/** The most pixels a tool draws on one canvas; webviews refuse larger ones (or fail without a word). */
export const MAX_CANVAS_PIXELS = 100_000_000;
/** The longest side a canvas may have. */
export const MAX_CANVAS_SIDE = 16_384;

/** An image the webview decoded: draw it with `drawImage`, and `close()` it when done. */
export interface DecodedImage {
  image: HTMLImageElement;
  width: number;
  height: number;
  close: () => void;
}

/**
 * Decodes `blob` with the webview's image decoder (an `<img>`, which also turns a photo upright from its EXIF
 * orientation). A blob without a type gets one from its bytes, since an SVG only draws as image/svg+xml.
 */
export async function decodeImage(blob: Blob): Promise<DecodedImage> {
  let typed = blob;
  if (!blob.type) {
    const kind = sniffImage(new Uint8Array(await blob.slice(0, 4096).arrayBuffer()));
    if (kind) typed = new Blob([blob], { type: IMAGE_KINDS[kind].mime });
  }
  const url = URL.createObjectURL(typed);
  const image = new Image();
  image.decoding = 'async';
  image.src = url;
  try {
    await image.decode();
  } catch {
    URL.revokeObjectURL(url);
    throw new ImageError('undecodable');
  }
  if (!image.naturalWidth || !image.naturalHeight) {
    URL.revokeObjectURL(url);
    throw new ImageError(typed.type === IMAGE_KINDS.svg.mime ? 'noSize' : 'undecodable');
  }
  return { image, width: image.naturalWidth, height: image.naturalHeight, close: () => URL.revokeObjectURL(url) };
}

/** `width` × `height` shrunk (never grown) to fit in `maxSide` on its longer side, keeping its shape. */
export function fitSize(width: number, height: number, maxSide: number): { width: number; height: number } {
  const scale = Math.min(1, maxSide / Math.max(width, height));
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
}

/** Whether a canvas of this size can be made. */
export const fitsCanvas = (width: number, height: number): boolean =>
  width >= 1 && height >= 1 && width <= MAX_CANVAS_SIDE && height <= MAX_CANVAS_SIDE && width * height <= MAX_CANVAS_PIXELS;

/**
 * `image` drawn on a new canvas of `width` × `height` (scaled smoothly), over `background` when given (a CSS colour,
 * for a JPEG, which has no transparency). Throws `tooBig` past what a canvas holds.
 */
export function drawImage(image: CanvasImageSource, width: number, height: number, background?: string): HTMLCanvasElement {
  if (!fitsCanvas(width, height)) throw new ImageError('tooBig');
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext('2d');
  if (!context) throw new ImageError('tooBig');
  if (background) {
    context.fillStyle = background;
    context.fillRect(0, 0, width, height);
  }
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = 'high';
  context.drawImage(image, 0, 0, width, height);
  return canvas;
}

/** The pixels of `image`, shrunk to fit in `maxSide` when it is larger. */
export function imagePixels(decoded: DecodedImage, maxSide = MAX_CANVAS_SIDE): ImageData {
  const { width, height } = fitSize(decoded.width, decoded.height, maxSide);
  const canvas = drawImage(decoded.image, width, height);
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context) throw new ImageError('tooBig');
  return context.getImageData(0, 0, width, height);
}

/** Pixels on a canvas, to show or save them. */
export function pixelsToCanvas(pixels: ImageData): HTMLCanvasElement {
  const canvas = document.createElement('canvas');
  canvas.width = pixels.width;
  canvas.height = pixels.height;
  canvas.getContext('2d')?.putImageData(pixels, 0, 0);
  return canvas;
}

/** The kinds a canvas can write. */
export type OutputKind = 'png' | 'jpeg' | 'webp';
export const OUTPUT_KINDS: readonly OutputKind[] = ['png', 'jpeg', 'webp'];

const encodable = new Map<OutputKind, boolean>();

/** Whether this webview writes `kind` from a canvas. All write PNG and JPEG; WebP is missing on some (WebKit). */
export function canEncode(kind: OutputKind): boolean {
  if (kind !== 'webp') return true;
  let known = encodable.get(kind);
  if (known === undefined) {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 1;
    let url = '';
    try {
      url = canvas.toDataURL(IMAGE_KINDS[kind].mime);
    } catch {
      // A canvas that can't be read writes nothing.
    }
    known = url.startsWith(`data:${IMAGE_KINDS[kind].mime}`);
    encodable.set(kind, known);
  }
  return known;
}

/**
 * The canvas as an image file of `kind`; `quality` (0–1) counts for JPEG and WebP. A webview that can't write `kind`
 * would quietly write a PNG instead: that is an `unsupported` error here.
 */
export function canvasToBlob(canvas: HTMLCanvasElement, kind: OutputKind, quality?: number): Promise<Blob> {
  const mime = IMAGE_KINDS[kind].mime;
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) reject(new ImageError('tooBig'));
        else if (blob.type !== mime) reject(new ImageError('unsupported'));
        else resolve(blob);
      },
      mime,
      quality,
    );
  });
}

/** `photo.HEIC` → `photo.png`: the name with the extension of `kind` in place of its own. */
export function renameFor(name: string, kind: ImageKind): string {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name || 'image';
  return `${stem}.${IMAGE_KINDS[kind].ext}`;
}
