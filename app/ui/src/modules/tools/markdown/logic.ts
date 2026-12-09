// Markdown to HTML the way Notes reads it: react-markdown with GFM (tables, task lists, strikethrough, autolinks),
// raw HTML dropped and unsafe link targets (javascript: …) emptied by react-markdown's own URL check. The HTML is
// rendered with react-dom/server's browser build, which needs neither eval nor workers, as plain elements: none of
// the app's classes or attributes.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';

const PLUGINS = [remarkGfm];

/** The document as an HTML fragment (no <html> or <body>). */
export function markdownToHtml(source: string): string {
  if (!source.trim()) return '';
  // Dropped raw HTML leaves the line breaks around it.
  return renderToStaticMarkup(createElement(ReactMarkdown, { remarkPlugins: PLUGINS, skipHtml: true }, source)).trim();
}

const escapeHtml = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/** The first heading's text, without its markup, or `fallback`. */
export function documentTitle(source: string, fallback: string): string {
  const heading = /^ {0,3}#{1,6}[ \t]+(.+?)[ \t#]*$/m.exec(source)?.[1];
  if (!heading) return fallback;
  // Links and images keep their text; emphasis, code and escape marks go.
  const text = heading
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/[*_`~]/g, '')
    .replace(/\\(.)/g, '$1')
    .trim();
  return text || fallback;
}

/** A whole page around `body` (an HTML fragment), for saving as a file. */
export function htmlDocument(body: string, title: string, lang: string): string {
  return [
    '<!DOCTYPE html>',
    `<html lang="${escapeHtml(lang)}">`,
    '<head>',
    '<meta charset="utf-8">',
    '<meta name="viewport" content="width=device-width, initial-scale=1">',
    `<title>${escapeHtml(title)}</title>`,
    '</head>',
    '<body>',
    body,
    '</body>',
    '</html>',
    '',
  ].join('\n');
}

// A word: letters, digits and the marks and joiners inside them; a Chinese, Japanese or Korean character counts as one.
const WORD = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]|[\p{L}\p{N}\p{M}]+(?:['’.-][\p{L}\p{N}\p{M}]+)*/gu;

/** Words in the document as it reads: link targets, code-fence markers and other syntax are not counted. */
export function countWords(source: string): number {
  const prose = source
    .replace(/^ {0,3}(?:```|~~~).*$/gm, '') // fence lines (the code inside still counts)
    .replace(/^([ \t]*(?:[-*+]|\d+[.)])[ \t]+)\[[ xX]\]/gm, '$1') // task list boxes
    .replace(/\]\([^)]*\)/g, ']') // link and image targets
    .replace(/<(?:https?|mailto):[^>]*>/gi, ''); // autolinks in angle brackets
  return prose.match(WORD)?.length ?? 0;
}

/** `title` as a file name: characters no system allows removed, at most 80 characters, or `fallback`. */
export function fileNameFor(title: string, fallback: string): string {
  // eslint-disable-next-line no-control-regex
  const name = title.replace(/[\u0000-\u001f\\/:*?"<>|]+/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 80).trim();
  return name.replace(/^\.+/, '') || fallback;
}
