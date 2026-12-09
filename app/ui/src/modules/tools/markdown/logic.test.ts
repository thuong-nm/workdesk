import { describe, expect, it } from 'vitest';
import { countWords, documentTitle, fileNameFor, htmlDocument, markdownToHtml } from './logic';

describe('Markdown to HTML', () => {
  it('renders headings, emphasis and lists as plain elements', () => {
    expect(markdownToHtml('# Title\n\nSome *soft* and **bold** text.\n\n- one\n- two')).toBe(
      '<h1>Title</h1>\n<p>Some <em>soft</em> and <strong>bold</strong> text.</p>\n<ul>\n<li>one</li>\n<li>two</li>\n</ul>',
    );
  });

  it('renders GFM tables, task lists, strikethrough and autolinks', () => {
    const html = markdownToHtml('| A | B |\n|---|--:|\n| 1 | 2 |\n\n- [x] done\n- [ ] to do\n\n~~old~~ www.example.com');
    expect(html).toContain('<table>');
    expect(html).toContain('<th>A</th>');
    expect(html).toContain('<td style="text-align:right">2</td>');
    expect(html).toContain('<li class="task-list-item"><input type="checkbox" disabled="" checked=""/> done</li>');
    expect(html).toContain('<input type="checkbox" disabled=""/> to do');
    expect(html).toContain('<del>old</del>');
    expect(html).toContain('<a href="http://www.example.com">www.example.com</a>');
  });

  it('keeps code as text, escaped', () => {
    expect(markdownToHtml('```ts\nconst a = "<b>" && 1;\n```')).toBe(
      '<pre><code class="language-ts">const a = &quot;&lt;b&gt;&quot; &amp;&amp; 1;\n</code></pre>',
    );
    expect(markdownToHtml('Use `a < b`.')).toBe('<p>Use <code>a &lt; b</code>.</p>');
  });

  it('drops raw HTML and unsafe links', () => {
    expect(markdownToHtml('<script>alert(1)</script>\n\nHi <b>there</b>')).toBe('<p>Hi there</p>');
    expect(markdownToHtml('[x](javascript:alert(1)) [y](https://example.com "Site")')).toBe(
      '<p><a href="">x</a> <a href="https://example.com" title="Site">y</a></p>',
    );
  });

  it('gives nothing for an empty document', () => {
    expect(markdownToHtml('')).toBe('');
    expect(markdownToHtml('  \n ')).toBe('');
  });
});

describe('the saved page', () => {
  it('wraps the HTML in a page with its language and an escaped title', () => {
    const page = htmlDocument('<p>x</p>', 'Fish & "chips"', 'vi');
    expect(page.startsWith('<!DOCTYPE html>\n<html lang="vi">\n<head>\n<meta charset="utf-8">')).toBe(true);
    expect(page).toContain('<title>Fish &amp; &quot;chips&quot;</title>');
    expect(page).toContain('<body>\n<p>x</p>\n</body>');
  });

  it('takes the title from the first heading, without its markup', () => {
    expect(documentTitle('Intro\n\n## The *big* [plan](https://x.y) ##\n# Later', 'Untitled')).toBe('The big plan');
    expect(documentTitle('No heading here', 'Untitled')).toBe('Untitled');
    expect(documentTitle('#hashtag only', 'Untitled')).toBe('Untitled');
  });
});

describe('counting words', () => {
  it('counts the words a reader sees', () => {
    expect(countWords('# Hello world\n\nIt’s a [link](https://example.com/a-b-c) and `code`.')).toBe(7);
    expect(countWords('- [x] done\n- [ ] to do')).toBe(3);
    expect(countWords('```js\nlet x = 1\n```')).toBe(3);
  });

  it('counts accented words whole and each Chinese character', () => {
    expect(countWords('Tiếng Việt có dấu')).toBe(4);
    expect(countWords('Hue\u0301 và Hà Nội')).toBe(4);
    expect(countWords('你好世界')).toBe(4);
    expect(countWords('')).toBe(0);
  });
});

describe('the file name', () => {
  it('is the title without characters a file name can’t hold', () => {
    expect(fileNameFor('Plan: Q1/Q2 <draft>?', 'document')).toBe('Plan Q1 Q2 draft');
    expect(fileNameFor('  ...  ', 'document')).toBe('document');
    expect(fileNameFor('x'.repeat(100), 'document')).toHaveLength(80);
  });
});
