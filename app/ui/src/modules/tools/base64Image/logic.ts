// Base64 Image: an image's bytes as a data URI (or base64, or a snippet that holds one), and such text back into
// bytes. Pure functions; the view reads the files and shows the pictures.
import { base64ToBytes, utf8Decode } from '../lib/bytes';
import { IMAGE_KINDS, kindOfMime, sniffImage, type ImageKind } from '../lib/image';

/** How the base64 of an image is written out. */
export type SnippetFormat = 'dataUri' | 'base64' | 'css' | 'html' | 'markdown';
export const SNIPPET_FORMATS: readonly SnippetFormat[] = ['dataUri', 'base64', 'css', 'html', 'markdown'];

export const dataUri = (mime: string, base64: string): string => `data:${mime};base64,${base64}`;

/** The base64 of an image as `format` asks: a data URI, the bare base64, or CSS, HTML or Markdown around a data URI. */
export function snippet(format: SnippetFormat, mime: string, base64: string): string {
  switch (format) {
    case 'base64':
      return base64;
    case 'css':
      return `background-image: url("${dataUri(mime, base64)}");`;
    case 'html':
      return `<img src="${dataUri(mime, base64)}" alt="">`;
    case 'markdown':
      return `![](${dataUri(mime, base64)})`;
    default:
      return dataUri(mime, base64);
  }
}

/** What a file to encode is: its MIME type and, when the bytes say, its kind. */
export interface ImageFileType {
  mime: string;
  /** `null`: a kind the bytes can't tell (the file's own type is trusted). */
  kind: ImageKind | null;
}

/**
 * What an image file is, from its first bytes; when they name no kind this tool knows, the file's own type, but only
 * if that is an image type the bytes could not have confirmed (image/jxl…): a file called a PNG whose bytes are not
 * one is not taken on its word. `null`: not an image.
 */
export function imageFileType(head: Uint8Array, fileType: string): ImageFileType | null {
  const kind = sniffImage(head);
  if (kind) return { kind, mime: IMAGE_KINDS[kind].mime };
  const type = fileType.trim().toLowerCase();
  if (/^image\/[\w.+-]+$/.test(type) && kindOfMime(type) === null) return { kind: null, mime: type };
  return null;
}

/** How much longer `chars` of text are than the `bytes` they hold, as a fraction (base64 alone: about 0.33). */
export const overhead = (chars: number, bytes: number): number => (bytes > 0 ? (chars - bytes) / bytes : 0);

/** The most characters the output pane shows: past this it shows the beginning, and Copy and Save take it all. */
export const SHOWN_CHARS = 1_000_000;

export const shownPart = (text: string, limit = SHOWN_CHARS): string => (text.length > limit ? text.slice(0, limit) : text);

/** What base64, or a data URI, decodes to. */
export type ParsedImageText =
  /** `declared`: the MIME type a data URI names (lower case), `null` for bare base64 or a data URI without one. */
  | { ok: true; bytes: Uint8Array; declared: string | null }
  /** `index`: the first character that is not base64, in the text as given. */
  | { ok: false; error: 'badChar'; index: number; char: string }
  | { ok: false; error: 'badLength' }
  /** `data:` without the comma that ends its header. */
  | { ok: false; error: 'noComma' }
  /** Nothing to decode. */
  | { ok: false; error: 'noData' };

/**
 * Where the data URI in `text` starts and ends: the whole text when it starts with one; otherwise the first one in
 * it (inside CSS `url("…")`, an HTML attribute or Markdown `![](…)`), up to the quote or bracket before it. `null`
 * when there is none.
 */
function findDataUri(text: string): { start: number; end: number } | null {
  const at = text.search(/data:/i);
  if (at < 0) return null;
  const trimmedEnd = text.trimEnd().length;
  if (text.slice(0, at).trim() === '') return { start: at, end: trimmedEnd };
  const before = text[at - 1];
  const close = before === '"' || before === "'" ? before : before === '(' ? ')' : null;
  const stop = close ? text.indexOf(close, at) : -1;
  return { start: at, end: stop >= 0 ? stop : trimmedEnd };
}

/**
 * Decodes a data URI (`data:<mime>[;param=…][;base64],<data>`, its data in base64 or percent-encoded) or bare base64
 * (standard or URL-safe, padded or not; spaces and line breaks are ignored). A data URI may sit in a CSS, HTML or
 * Markdown snippet. `null` when the text is blank.
 */
export function parseImageText(text: string): ParsedImageText | null {
  if (text.trim() === '') return null;
  const uri = findDataUri(text);
  if (!uri) {
    const decoded = base64ToBytes(text);
    if (!decoded.ok) return decoded;
    return decoded.bytes.length > 0 ? { ok: true, bytes: decoded.bytes, declared: null } : { ok: false, error: 'noData' };
  }
  const comma = text.indexOf(',', uri.start);
  if (comma < 0 || comma >= uri.end) return { ok: false, error: 'noComma' };
  const params = text.slice(uri.start + 'data:'.length, comma).split(';').map((p) => p.trim().toLowerCase());
  const declared = params[0] || null;
  const data = text.slice(comma + 1, uri.end);
  let bytes: Uint8Array;
  if (params.slice(1).includes('base64')) {
    const decoded = base64ToBytes(data);
    if (!decoded.ok) return decoded.error === 'badChar' ? { ...decoded, index: decoded.index + comma + 1 } : decoded;
    bytes = decoded.bytes;
  } else {
    bytes = percentDecode(data.trim());
  }
  return bytes.length > 0 ? { ok: true, bytes, declared } : { ok: false, error: 'noData' };
}

const ENCODER = new TextEncoder();
const isHex = (c: number) => (c >= 48 && c <= 57) || (c >= 65 && c <= 70) || (c >= 97 && c <= 102);

/**
 * The bytes of a data URI's percent-encoded data: `%XX` is that byte, any other character its UTF-8 (an SVG pasted
 * as it is: `data:image/svg+xml;utf8,<svg …>`). A `%` without two hex digits after it stays as it is, as browsers do.
 */
export function percentDecode(text: string): Uint8Array {
  // A UTF-16 unit is at most 3 bytes of UTF-8 (a surrogate pair, two units, is 4).
  const out = new Uint8Array(text.length * 3);
  let o = 0;
  let i = 0;
  while (i < text.length) {
    const c = text.charCodeAt(i);
    if (c === 37 && isHex(text.charCodeAt(i + 1)) && isHex(text.charCodeAt(i + 2))) {
      out[o++] = parseInt(text.slice(i + 1, i + 3), 16);
      i += 3;
    } else if (c < 0x80) {
      out[o++] = c;
      i++;
    } else {
      // A run of other characters, encoded in one go.
      let j = i + 1;
      while (j < text.length && text.charCodeAt(j) >= 0x80) j++;
      o += ENCODER.encodeInto(text.slice(i, j), out.subarray(o)).written;
      i = j;
    }
  }
  return out.slice(0, o);
}

/** The beginning of `bytes` as one line of text (`length` characters at most), or `null` when they are not text. */
export function textExcerpt(bytes: Uint8Array, length = 40): string | null {
  const head = bytes.subarray(0, 1024);
  let text = utf8Decode(head);
  // A character cut in two at the end of the head is not a reason to call the bytes binary.
  for (let cut = 1; text === null && cut <= 3 && head.length < bytes.length; cut++) text = utf8Decode(head.subarray(0, head.length - cut));
  // eslint-disable-next-line no-control-regex
  if (text === null || /[\u0000-\u0008\u000e-\u001f\u007f]/.test(text)) return null;
  const chars = [...text.replace(/\s+/g, ' ').trim()];
  if (chars.length === 0) return null;
  return chars.length > length ? `${chars.slice(0, length).join('')}…` : chars.join('');
}

/** What decoded bytes hold. */
export type IdentifiedImage =
  /** `mismatch`: the MIME type the data URI named, when it is not the kind the bytes are. */
  | { ok: true; kind: ImageKind; mismatch: string | null }
  | { ok: false; error: 'notImage' }
  /** Text, not an image: `excerpt` is how it starts. */
  | { ok: false; error: 'text'; excerpt: string };

/** The kind of image `bytes` are, from the bytes (a data URI's MIME type only says what it claims). */
export function identifyImage(bytes: Uint8Array, declared: string | null): IdentifiedImage {
  const kind = sniffImage(bytes);
  if (kind) return { ok: true, kind, mismatch: declared !== null && kindOfMime(declared) !== kind ? declared : null };
  const excerpt = textExcerpt(bytes);
  return excerpt === null ? { ok: false, error: 'notImage' } : { ok: false, error: 'text', excerpt };
}

/** The kinds every webview shows; another kind that won't show is one this system lacks, not a damaged file. */
const SHOWN_KINDS: ReadonlySet<ImageKind> = new Set(['png', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'svg']);

/** Why an image of `kind` didn't show: the system can't show that kind, or the file is damaged. */
export const whyNotShown = (kind: ImageKind | null): 'cantShow' | 'damaged' => (kind && SHOWN_KINDS.has(kind) ? 'damaged' : 'cantShow');

/** The name the save dialog suggests for a decoded image, and what it offers to save it as. */
export function imageSaveAs(kind: ImageKind): { name: string; filters: { name: string; extensions: string[] }[] } {
  const { ext, name } = IMAGE_KINDS[kind];
  const extensions = kind === 'jpeg' ? [ext, 'jpeg'] : kind === 'tiff' ? [ext, 'tiff'] : [ext];
  return { name: `image.${ext}`, filters: [{ name, extensions }] };
}

/** The name the save dialog suggests for the text made from `fileName` ("logo.png" → "logo.png.txt"). */
export const textSaveName = (fileName: string): string => `${fileName || 'image'}.txt`;
