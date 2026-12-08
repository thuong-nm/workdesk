import { describe, expect, it } from 'vitest';
import { decodeHtml, encodeHtml, unknownEntities } from './logic';

describe('HTML entities', () => {
  it('encodes only what HTML needs, or every non-ASCII character too', () => {
    expect(encodeHtml(`<a href="x">Tom & Jerry's café</a>`, 'basic')).toBe('&lt;a href=&quot;x&quot;&gt;Tom &amp; Jerry&#39;s café&lt;/a&gt;');
    expect(encodeHtml('café 你 \u{1F600} <', 'all')).toBe('caf&#xE9; &#x4F60; &#x1F600; &lt;');
    expect(encodeHtml('', 'all')).toBe('');
  });

  it('decodes named (HTML5 included), numeric and legacy entities, and nothing else', () => {
    expect(decodeHtml('&lt;b&gt;Tom &amp; Jerry&#39;s caf&eacute; &mdash; &nbsp;&hellip;')).toBe('<b>Tom & Jerry\'s café \u2014 \u00a0\u2026');
    expect(decodeHtml('&#x4F60;&#22909; &#x1F600; &NotGreaterFullEqual; &bigstar;')).toBe('你好 \u{1F600} ≧̸ ★');
    expect(decodeHtml('&copy 2026')).toBe('© 2026');
    expect(decodeHtml('<script>alert(1)</script> &amp; </textarea><b>x</b>')).toBe('<script>alert(1)</script> & </textarea><b>x</b>');
    expect(decodeHtml('a &unknown; b & c')).toBe('a &unknown; b & c');
  });

  it('keeps line breaks as written', () => {
    expect(decodeHtml('\n&amp;\r\n&lt;\r&gt;\n')).toBe('\n&\r\n<\r>\n');
    expect(decodeHtml('&#13;')).toBe('\r');
  });

  it('round-trips', () => {
    const text = `<p class="x">Tom & Jerry's "café" 你好 \u{1F600}</p>\r\n`;
    expect(decodeHtml(encodeHtml(text, 'basic'))).toBe(text);
    expect(decodeHtml(encodeHtml(text, 'all'))).toBe(text);
  });

  it('lists the entities HTML does not know', () => {
    expect(unknownEntities('&amp; &foo; &bar; &foo; &nbsp;')).toEqual(['&foo;', '&bar;']);
  });
});
