import { describe, expect, it } from 'vitest';
import { formatXml, parseXml, type FormatOptions, type XmlError } from './logic';

const FORMAT: FormatOptions = { mode: 'format', indent: '2' };
const MINIFY: FormatOptions = { mode: 'minify', keepComments: true };

const format = (xml: string, options: FormatOptions = FORMAT) => {
  const r = formatXml(xml, options);
  if (!r.ok) throw new Error(`unexpected error ${JSON.stringify(r.error)}`);
  return r.text;
};

const error = (xml: string): XmlError => {
  const r = parseXml(xml);
  if (r.ok) throw new Error('expected an error');
  return r.error;
};

describe('formatting XML', () => {
  it('indents nested elements and keeps short text on the line of its element', () => {
    expect(format('<a><b><c>text</c></b><d/></a>')).toBe('<a>\n  <b>\n    <c>text</c>\n  </b>\n  <d/>\n</a>');
  });

  it('indents with 4 spaces or a tab', () => {
    expect(format('<a><b/></a>', { mode: 'format', indent: '4' })).toBe('<a>\n    <b/>\n</a>');
    expect(format('<a><b><c/></b></a>', { mode: 'format', indent: 'tab' })).toBe('<a>\n\t<b>\n\t\t<c/>\n\t</b>\n</a>');
  });

  it('re-indents a document that was already indented differently', () => {
    expect(format('<a>\n      <b>1</b>\n\t<c>\n\n<d></d></c>\n</a>\n')).toBe('<a>\n  <b>1</b>\n  <c>\n    <d></d>\n  </c>\n</a>');
  });

  it('keeps whitespace that is all an element holds: it may be its value', () => {
    expect(format('<a><sep> </sep><t>\n</t></a>')).toBe('<a>\n  <sep> </sep>\n  <t>\n</t>\n</a>');
  });

  it('keeps attributes in order, with their quotes and entities, one space apart', () => {
    expect(format('<a  z="1"\n   b=\'it&apos;s\'   c = "&lt;&#169;&#x1F600;"  />')).toBe(`<a z="1" b='it&apos;s' c="&lt;&#169;&#x1F600;"/>`);
  });

  it('keeps text exactly as written, entities included', () => {
    expect(format('<a><b>  Fish &amp; chips  </b></a>')).toBe('<a>\n  <b>  Fish &amp; chips  </b>\n</a>');
    expect(format('<a><b>line 1\nline 2</b></a>')).toBe('<a>\n  <b>line 1\nline 2</b>\n</a>');
  });

  it('leaves mixed content as it is', () => {
    const p = '<p>Hello <b>big</b>   <i>world</i>\n  !</p>';
    expect(format(`<doc><title>T</title>${p}</doc>`)).toBe(`<doc>\n  <title>T</title>\n  ${p}\n</doc>`);
  });

  it('leaves xml:space="preserve" content as it is', () => {
    const pre = '<code xml:space="preserve">\n  <line>  x </line>\n    <line/>\n</code>';
    expect(format(`<a>${pre}</a>`)).toBe(`<a>\n  ${pre}\n</a>`);
  });

  it('puts the declaration, DOCTYPE, comments and processing instructions on their own lines', () => {
    const xml =
      '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE note [\n  <!ENTITY who "Ana">\n  <!-- a ] and a > -->\n]>' +
      '<?xml-stylesheet href="s.css"?><!-- top --><note><!-- inside --><to>&who;</to><body><![CDATA[<b>&</b>]]></body></note><!-- end -->';
    expect(format(xml)).toBe(
      [
        '<?xml version="1.0" encoding="UTF-8"?>',
        '<!DOCTYPE note [\n  <!ENTITY who "Ana">\n  <!-- a ] and a > -->\n]>',
        '<?xml-stylesheet href="s.css"?>',
        '<!-- top -->',
        '<note>',
        '  <!-- inside -->',
        '  <to>&who;</to>',
        '  <body><![CDATA[<b>&</b>]]></body>',
        '</note>',
        '<!-- end -->',
      ].join('\n'),
    );
  });

  it('reads a DOCTYPE with a public id, and ignores a byte order mark and a blank line before the declaration', () => {
    const xml = '\uFEFF\n<?xml version="1.0"?>\n<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd">\n<html/>';
    expect(format(xml).split('\n')).toEqual([
      '<?xml version="1.0"?>',
      '<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Strict//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd">',
      '<html/>',
    ]);
  });

  it('accepts names with namespaces, dots, hyphens and letters beyond ASCII', () => {
    expect(format('<ns:root xmlns:ns="urn:x"><ns:item-1.a/><tên/><名前>値</名前></ns:root>')).toBe(
      '<ns:root xmlns:ns="urn:x">\n  <ns:item-1.a/>\n  <tên/>\n  <名前>値</名前>\n</ns:root>',
    );
  });

  it('counts the elements', () => {
    const r = formatXml('<a><b/><c>x</c></a>', FORMAT);
    expect(r.ok && r.elements).toBe(3);
  });
});

describe('minifying XML', () => {
  it('drops whitespace between tags, keeps text and comments', () => {
    expect(format('<?xml version="1.0"?>\n<!-- c -->\n<a>\n  <b> x </b>\n  <!-- d -->\n  <c/>\n</a>\n', MINIFY)).toBe(
      '<?xml version="1.0"?><!-- c --><a><b> x </b><!-- d --><c/></a>',
    );
  });

  it('drops comments when asked to', () => {
    expect(format('<!-- c --><a>\n  <!-- d -->\n  <b>1<!-- e -->2</b>\n</a>', { mode: 'minify', keepComments: false })).toBe('<a><b>12</b></a>');
  });

  it('keeps whitespace in mixed content, under xml:space="preserve", and in text', () => {
    expect(format('<a>\n  <p>Hello <b>big</b> <i>world</i></p>\n  <pre xml:space="preserve">\n  <x/>\n</pre>\n  <t>  </t>\n</a>', MINIFY)).toBe(
      '<a><p>Hello <b>big</b> <i>world</i></p><pre xml:space="preserve">\n  <x/>\n</pre><t>  </t></a>',
    );
  });

  it('lets xml:space="default" end the preserving', () => {
    expect(format('<a xml:space="preserve"> <b xml:space="default">\n <c/>\n</b> </a>', MINIFY)).toBe(
      '<a xml:space="preserve"> <b xml:space="default"><c/></b> </a>',
    );
  });

  it('formats its own output back to the same document', () => {
    const xml = '<a>\n  <b c="1">text</b>\n  <d>\n    <e/>\n  </d>\n</a>';
    expect(format(format(xml, MINIFY))).toBe(xml);
  });
});

describe('errors in XML', () => {
  it('says where a closing tag does not match, and where the element opened', () => {
    expect(error('<list>\n  <item>\n    a\n  </itme>\n</list>')).toEqual({ code: 'mismatch', line: 4, column: 3, name: 'item', other: 'itme', openLine: 2 });
  });

  it('tells an element left open from a misspelt name', () => {
    expect(error('<a>\n<b>\n</a>')).toMatchObject({ code: 'notClosedBefore', line: 3, name: 'b', other: 'a', openLine: 2 });
  });

  it('finds an element never closed, at its start tag', () => {
    expect(error('<a>\n  <b>x</b>\n  <c>\n</a>')).toMatchObject({ code: 'notClosedBefore', name: 'c' });
    expect(error('<a>\n  <b>')).toMatchObject({ code: 'unclosedElement', line: 2, column: 3, name: 'b' });
  });

  it('finds a closing tag with nothing to close', () => {
    expect(error('<a/></a>')).toMatchObject({ code: 'closeWithoutOpen', name: 'a', line: 1, column: 5 });
  });

  it('wants one root element', () => {
    expect(error('')).toMatchObject({ code: 'empty' });
    expect(error('  \n ')).toMatchObject({ code: 'empty' });
    expect(error('<!-- only a comment -->')).toMatchObject({ code: 'noRoot' });
    expect(error('<a/>\n<b/>')).toMatchObject({ code: 'secondRoot', name: 'b', line: 2, column: 1 });
    expect(error('<a/>\ntrailing')).toMatchObject({ code: 'textAfterRoot', line: 2, column: 1 });
    expect(error('hello <a/>')).toMatchObject({ code: 'textBeforeRoot', line: 1, column: 1 });
  });

  it('checks attributes', () => {
    expect(error('<a id=1/>')).toMatchObject({ code: 'unquotedAttr', name: 'id', column: 7 });
    expect(error('<input disabled/>')).toMatchObject({ code: 'attrNoValue', name: 'disabled', column: 8 });
    expect(error('<a x="1" x="2"/>')).toMatchObject({ code: 'duplicateAttr', name: 'x', column: 10 });
    expect(error('<a x="1"y="2"/>')).toMatchObject({ code: 'attrNeedsSpace', name: 'y' });
    expect(error('<a x="1 />\n<b/>')).toMatchObject({ code: 'unclosedAttrValue', name: 'x' });
    expect(error('<a x="1><b y="2"/>')).toMatchObject({ code: 'ltInAttr', name: 'x', column: 9 });
    expect(error('<a x="a & b"/>')).toMatchObject({ code: 'badEntity', column: 9 });
    expect(error('<a 1x="2"/>')).toMatchObject({ code: 'badAttrName', other: '1' });
    expect(error('<a / >')).toMatchObject({ code: 'badSlash' });
  });

  it('finds duplicates in a long list of attributes too', () => {
    const attrs = Array.from({ length: 30 }, (_, k) => `a${k}="${k}"`).join(' ');
    expect(formatXml(`<x ${attrs}/>`, FORMAT).ok).toBe(true);
    expect(error(`<x ${attrs} a7="again"/>`)).toMatchObject({ code: 'duplicateAttr', name: 'a7' });
  });

  it('checks tags', () => {
    expect(error('<a>1 < 2</a>')).toMatchObject({ code: 'badTagStart', column: 6, other: ' ' });
    expect(error('<a><b</a>')).toMatchObject({ code: 'unclosedTag', name: '<b' });
    expect(error('<a>')).toMatchObject({ code: 'unclosedElement' });
    expect(error('<a></a')).toMatchObject({ code: 'unclosedTag', name: '</a' });
    expect(error('<a></a b>')).toMatchObject({ code: 'closeTagJunk', name: 'a' });
    expect(error('<a></ >')).toMatchObject({ code: 'badCloseTag' });
  });

  it('checks entities and character references in text', () => {
    expect(error('<a>Fish & chips</a>')).toMatchObject({ code: 'badEntity', column: 9 });
    expect(error('<a>&amp</a>')).toMatchObject({ code: 'badEntity' });
    expect(error('<a>&#0;</a>')).toMatchObject({ code: 'badCharRef', other: '&#0;' });
    expect(error('<a>&#xD800;</a>')).toMatchObject({ code: 'badCharRef' });
    expect(formatXml('<a>&nbsp;&#10;&#x10FFFF;</a>', FORMAT).ok).toBe(true);
    expect(error('<a>x ]]> y</a>')).toMatchObject({ code: 'cdataEndInText', column: 6 });
  });

  it('checks comments, CDATA, processing instructions and the DOCTYPE', () => {
    expect(error('<a><!-- x </a>')).toMatchObject({ code: 'unclosedComment', column: 4 });
    expect(error('<a><!-- a -- b --></a>')).toMatchObject({ code: 'doubleHyphen', column: 11 });
    expect(error('<a><!-- a ---></a>')).toMatchObject({ code: 'doubleHyphen' });
    expect(error('<a><![CDATA[ x </a>')).toMatchObject({ code: 'unclosedCdata' });
    expect(error('<![CDATA[x]]><a/>')).toMatchObject({ code: 'cdataOutsideRoot' });
    expect(error('<a><?pi x</a>')).toMatchObject({ code: 'unclosedPi' });
    expect(error('<a><? x?></a>')).toMatchObject({ code: 'badPi' });
    expect(error('<a/>\n<?xml version="1.0"?>')).toMatchObject({ code: 'declNotFirst', line: 2 });
    expect(error('<!-- c --><?xml version="1.0"?><a/>')).toMatchObject({ code: 'declNotFirst' });
    expect(error('<a><!foo></a>')).toMatchObject({ code: 'badMarkup' });
    expect(error('<!doctype html><html/>')).toMatchObject({ code: 'badMarkup' });
    expect(error('<!DOCTYPE a [ <!ENTITY x "y"> <a/>')).toMatchObject({ code: 'unclosedDoctype' });
    expect(error('<a/><!DOCTYPE a>')).toMatchObject({ code: 'doctypePlace' });
    expect(error('<!DOCTYPE a><!DOCTYPE a><a/>')).toMatchObject({ code: 'doctypePlace' });
  });

  it('refuses nesting deeper than it prints', () => {
    const deep = '<a>'.repeat(1500) + '</a>'.repeat(1500);
    expect(error(deep)).toMatchObject({ code: 'tooDeep' });
  });
});

describe('a big document', () => {
  it('is read in one linear pass', () => {
    const item = '<item id="42" name="Widget &amp; co">\n    <price currency=\'EUR\'>12.50</price>\n    <tags><tag>a</tag><tag>b</tag></tags>\n  </item>\n  ';
    const xml = `<?xml version="1.0"?>\n<catalog>\n  ${item.repeat(20000)}</catalog>`;
    expect(xml.length).toBeGreaterThan(2_000_000);
    const start = Date.now();
    const r = formatXml(xml, FORMAT);
    const m = formatXml(xml, MINIFY);
    expect(Date.now() - start).toBeLessThan(3000);
    expect(r.ok && r.elements).toBe(1 + 20000 * 5);
    expect(m.ok && m.text.startsWith('<?xml version="1.0"?><catalog><item id="42" name="Widget &amp; co"><price')).toBe(true);
  });
});
