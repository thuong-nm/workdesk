import { describe, expect, it } from 'vitest';
import { bytesToBase64, utf8Encode } from '../lib/bytes';
import {
  dataUri,
  identifyImage,
  imageFileType,
  imageSaveAs,
  overhead,
  parseImageText,
  percentDecode,
  shownPart,
  snippet,
  textExcerpt,
  textSaveName,
  whyNotShown,
} from './logic';

const PNG_HEAD = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
const png = new Uint8Array(PNG_HEAD);
const PNG_B64 = bytesToBase64(png);
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect fill="red" width="2" height="2"/></svg>';

const bytesOf = (result: ReturnType<typeof parseImageText>) => (result?.ok ? [...result.bytes] : result);

describe('writing an image out', () => {
  it('gives a data URI, the base64 alone, or a snippet holding the data URI', () => {
    expect(dataUri('image/png', 'AAAA')).toBe('data:image/png;base64,AAAA');
    expect(snippet('dataUri', 'image/png', 'AAAA')).toBe('data:image/png;base64,AAAA');
    expect(snippet('base64', 'image/png', 'AAAA')).toBe('AAAA');
    expect(snippet('css', 'image/svg+xml', 'AAAA')).toBe('background-image: url("data:image/svg+xml;base64,AAAA");');
    expect(snippet('html', 'image/gif', 'AAAA')).toBe('<img src="data:image/gif;base64,AAAA" alt="">');
    expect(snippet('markdown', 'image/jpeg', 'AAAA')).toBe('![](data:image/jpeg;base64,AAAA)');
  });

  it('knows a file by its bytes, not its name or type', () => {
    expect(imageFileType(png, '')).toEqual({ kind: 'png', mime: 'image/png' });
    // Called a JPEG, but a PNG inside.
    expect(imageFileType(png, 'image/jpeg')).toEqual({ kind: 'png', mime: 'image/png' });
    expect(imageFileType(utf8Encode(SVG), '')).toEqual({ kind: 'svg', mime: 'image/svg+xml' });
    // Called a PNG, but not one: refused.
    expect(imageFileType(utf8Encode('hello'), 'image/png')).toBeNull();
    expect(imageFileType(utf8Encode('%PDF-1.7'), 'application/pdf')).toBeNull();
    expect(imageFileType(new Uint8Array([1, 2, 3]), '')).toBeNull();
  });

  it('trusts the file type only for image kinds the bytes cannot tell', () => {
    expect(imageFileType(new Uint8Array([0xff, 0x0a, 1]), 'image/jxl')).toEqual({ kind: null, mime: 'image/jxl' });
    expect(imageFileType(new Uint8Array([1]), 'IMAGE/X-PORTABLE-PIXMAP')).toEqual({ kind: null, mime: 'image/x-portable-pixmap' });
  });

  it('measures how much longer the text is, and shows only the beginning of a long one', () => {
    expect(overhead(4, 3)).toBeCloseTo(1 / 3);
    expect(overhead(10, 0)).toBe(0);
    expect(shownPart('abcdef', 4)).toBe('abcd');
    expect(shownPart('abc', 4)).toBe('abc');
  });

  it('names what is saved', () => {
    expect(textSaveName('logo.png')).toBe('logo.png.txt');
    expect(textSaveName('')).toBe('image.txt');
    expect(imageSaveAs('png')).toEqual({ name: 'image.png', filters: [{ name: 'PNG', extensions: ['png'] }] });
    expect(imageSaveAs('jpeg')).toEqual({ name: 'image.jpg', filters: [{ name: 'JPEG', extensions: ['jpg', 'jpeg'] }] });
    expect(imageSaveAs('svg').name).toBe('image.svg');
  });
});

describe('reading base64 and data URIs', () => {
  it('reads bare base64 in either alphabet, spaces and line breaks ignored', () => {
    expect(bytesOf(parseImageText(PNG_B64))).toEqual(PNG_HEAD);
    expect(bytesOf(parseImageText(`  ${PNG_B64.slice(0, 8)}\n${PNG_B64.slice(8)}\n`))).toEqual(PNG_HEAD);
    expect(bytesOf(parseImageText('-_8'))).toEqual([0xfb, 0xff]);
    expect(parseImageText(PNG_B64)).toMatchObject({ ok: true, declared: null });
  });

  it('reads a base64 data URI and the type it names, parameters and all', () => {
    expect(parseImageText(`data:image/png;base64,${PNG_B64}`)).toMatchObject({ ok: true, declared: 'image/png' });
    expect(bytesOf(parseImageText(`\n DATA:Image/PNG;name=a.png;BASE64,${PNG_B64}\n`))).toEqual(PNG_HEAD);
    expect(parseImageText(`data:Image/PNG;name=a.png;base64,${PNG_B64}`)).toMatchObject({ declared: 'image/png' });
    expect(parseImageText(`data:;base64,${PNG_B64}`)).toMatchObject({ ok: true, declared: null });
  });

  it('reads a percent-encoded data URI, or an SVG pasted as it is', () => {
    const encoded = `data:image/svg+xml,${encodeURIComponent(SVG)}`;
    const parsed = parseImageText(encoded);
    expect(parsed).toMatchObject({ ok: true, declared: 'image/svg+xml' });
    expect(new TextDecoder().decode(parsed?.ok ? parsed.bytes : undefined)).toBe(SVG);
    const raw = parseImageText(`data:image/svg+xml;utf8,${SVG.replace('red', '%23f00')}`);
    expect(new TextDecoder().decode(raw?.ok ? raw.bytes : undefined)).toBe(SVG.replace('red', '#f00'));
  });

  it('finds the data URI in CSS, HTML or Markdown', () => {
    const uri = `data:image/png;base64,${PNG_B64}`;
    expect(bytesOf(parseImageText(`.logo { background-image: url("${uri}"); }`))).toEqual(PNG_HEAD);
    expect(bytesOf(parseImageText(`background: url(${uri}) no-repeat;`))).toEqual(PNG_HEAD);
    expect(bytesOf(parseImageText(`<img src='${uri}' alt="logo">`))).toEqual(PNG_HEAD);
    expect(bytesOf(parseImageText(`![logo](${uri})`))).toEqual(PNG_HEAD);
    // A quote inside an SVG written out does not end it when the other quote opened it.
    const svg = parseImageText(`url("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/>")`);
    expect(new TextDecoder().decode(svg?.ok ? svg.bytes : undefined)).toBe("<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/>");
  });

  it('says where a character is not base64, in the text as given', () => {
    expect(parseImageText('iVBO!w0K')).toEqual({ ok: false, error: 'badChar', index: 4, char: '!' });
    const text = `data:image/png;base64,\n${PNG_B64.slice(0, 4)}*`;
    expect(parseImageText(text)).toEqual({ ok: false, error: 'badChar', index: text.indexOf('*'), char: '*' });
    const css = `a { background: url("data:image/png;base64,AA#A"); }`;
    expect(parseImageText(css)).toEqual({ ok: false, error: 'badChar', index: css.indexOf('#'), char: '#' });
  });

  it('says what else is wrong', () => {
    expect(parseImageText('')).toBeNull();
    expect(parseImageText(' \n ')).toBeNull();
    expect(parseImageText('iVBOR')).toEqual({ ok: false, error: 'badLength' });
    expect(parseImageText('data:image/png;base64')).toEqual({ ok: false, error: 'noComma' });
    expect(parseImageText('data:image/png;base64,')).toEqual({ ok: false, error: 'noData' });
    expect(parseImageText('==')).toEqual({ ok: false, error: 'noData' });
  });

  it('decodes percent escapes into bytes and other characters into UTF-8', () => {
    expect([...percentDecode('a%20b')]).toEqual([0x61, 0x20, 0x62]);
    expect([...percentDecode('%FF%d8')]).toEqual([0xff, 0xd8]);
    expect([...percentDecode('100%')]).toEqual([0x31, 0x30, 0x30, 0x25]);
    expect([...percentDecode('%zz')]).toEqual([0x25, 0x7a, 0x7a]);
    expect(new TextDecoder().decode(percentDecode('Chào 你好 %F0%9F%98%80'))).toBe('Chào 你好 \u{1F600}');
  });
});

describe('what decoded bytes are', () => {
  it('goes by the bytes, and says when the data URI named another type', () => {
    expect(identifyImage(png, null)).toEqual({ ok: true, kind: 'png', mismatch: null });
    expect(identifyImage(png, 'image/png')).toEqual({ ok: true, kind: 'png', mismatch: null });
    expect(identifyImage(new Uint8Array([0xff, 0xd8, 0xff, 0xe0]), 'image/jpg')).toEqual({ ok: true, kind: 'jpeg', mismatch: null });
    expect(identifyImage(png, 'image/jpeg')).toEqual({ ok: true, kind: 'png', mismatch: 'image/jpeg' });
    expect(identifyImage(png, 'application/octet-stream')).toEqual({ ok: true, kind: 'png', mismatch: 'application/octet-stream' });
  });

  it('tells text from other bytes that are no image', () => {
    expect(identifyImage(utf8Encode('Xin chào, Workdesk!'), null)).toEqual({ ok: false, error: 'text', excerpt: 'Xin chào, Workdesk!' });
    expect(identifyImage(new Uint8Array([0, 1, 2, 3, 250]), null)).toEqual({ ok: false, error: 'notImage' });
  });

  it('keeps a text excerpt short and on one line', () => {
    expect(textExcerpt(utf8Encode('one\n\ttwo   three'))).toBe('one two three');
    expect(textExcerpt(utf8Encode('x'.repeat(50)), 10)).toBe(`${'x'.repeat(10)}…`);
    expect(textExcerpt(utf8Encode('   \n'))).toBeNull();
    expect(textExcerpt(utf8Encode('a\u0000b'))).toBeNull();
    // A character cut at the end of the first kilobyte still reads as text.
    expect(textExcerpt(utf8Encode('ạ'.repeat(600)), 3)).toBe('ạạạ…');
  });

  it('tells a kind this system lacks from a damaged file', () => {
    expect(whyNotShown('heic')).toBe('cantShow');
    expect(whyNotShown('tiff')).toBe('cantShow');
    expect(whyNotShown(null)).toBe('cantShow');
    expect(whyNotShown('png')).toBe('damaged');
    expect(whyNotShown('svg')).toBe('damaged');
  });
});
