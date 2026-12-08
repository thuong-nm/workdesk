import { describe, expect, it } from 'vitest';
import { decodeUrl, encodeUrl, urlParts, type UrlKind } from './logic';

const decoded = (text: string, kind: UrlKind = 'component', plus = false) => {
  const r = decodeUrl(text, kind, plus);
  if (!r.ok) throw new Error(`${r.error.code} at ${r.error.index}`);
  return r.text;
};
const errorOf = (text: string) => {
  const r = decodeUrl(text, 'component', false);
  if (r.ok) throw new Error(`decoded to ${r.text}`);
  return r.error;
};

describe('percent-encoding', () => {
  it('encodes a component or a whole URL', () => {
    expect(encodeUrl('a b&c=d/é?#', 'component')).toEqual({ ok: true, text: 'a%20b%26c%3Dd%2F%C3%A9%3F%23' });
    expect(encodeUrl('https://ví.dụ/a b?q=1&r=é#top', 'whole')).toEqual({ ok: true, text: 'https://v%C3%AD.d%E1%BB%A5/a%20b?q=1&r=%C3%A9#top' });
    expect(encodeUrl('ok \ud800 x', 'component')).toEqual({ ok: false, index: 3 });
    expect(encodeUrl('\u{1F600}', 'component')).toEqual({ ok: true, text: '%F0%9F%98%80' });
  });

  it('decodes UTF-8, keeping reserved escapes for a whole URL and reading + as a space when asked', () => {
    expect(decoded('a%20b%26c%3Dd%2F%C3%A9%F0%9F%98%80')).toBe('a b&c=d/é\u{1F600}');
    expect(decoded('a%20b%26c%3Dd%2F%c3%a9', 'whole')).toBe('a b%26c%3Dd%2Fé');
    expect(decoded('a+b%2B', 'component', true)).toBe('a b+');
    expect(decoded('a+b', 'component', false)).toBe('a+b');
    for (const kind of ['component', 'whole'] as const) {
      const text = 'https://ví.dụ/a b?q=1&r=é#top 100% \u{1F600}';
      const enc = encodeUrl(text, kind);
      expect(enc.ok && decoded(enc.text, kind)).toBe(text);
    }
  });

  it('says where a sequence is malformed', () => {
    expect(errorOf('50% off')).toEqual({ code: 'badPercent', index: 2, found: '% o' });
    expect(errorOf('a%2')).toEqual({ code: 'badPercent', index: 1, found: '%2' });
    expect(errorOf('caf%E9!')).toEqual({ code: 'badUtf8', index: 3, found: '%E9' });
    expect(errorOf('x%E4%BDy')).toEqual({ code: 'badUtf8', index: 1, found: '%E4%BD' });
    expect(errorOf('%C0%AF')).toEqual({ code: 'badUtf8', index: 0, found: '%C0' });
    expect(errorOf('%ED%A0%80')).toEqual({ code: 'badUtf8', index: 0, found: '%ED%A0%80' });
  });
});

describe('URL parts', () => {
  it('takes an absolute URL apart, decoding values and keeping repeated parameters in order', () => {
    expect(urlParts(' https://an:p%40ss@example.com:8443/t%C3%A0i%20li%E1%BB%87u/a.pdf?q=hello+world&tag=a&tag=b&empty=&flag#s%C3%A9c ')).toEqual({
      scheme: 'https',
      user: 'an',
      password: 'p@ss',
      host: 'example.com',
      port: '8443',
      path: '/tài liệu/a.pdf',
      query: [
        ['q', 'hello world'],
        ['tag', 'a'],
        ['tag', 'b'],
        ['empty', ''],
        ['flag', ''],
      ],
      fragment: 'séc',
    });
    expect(urlParts('mailto:an@example.com?subject=Hi%20there')).toMatchObject({ scheme: 'mailto', path: 'an@example.com', query: [['subject', 'Hi there']] });
    expect(urlParts('https://example.com:443/')).toMatchObject({ port: '', path: '/' });
  });

  it('is null for what is not one absolute URL', () => {
    for (const text of ['', 'hello world', 'note: hello', '/relative/path', 'example.com/a', 'https://a.com\nhttps://b.com', 'http://exa mple.com']) {
      expect(urlParts(text), text).toBeNull();
    }
  });
});
