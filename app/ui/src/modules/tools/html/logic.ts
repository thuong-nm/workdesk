// HTML entities both ways. Decoding is the browser's own HTML parser, so every named entity HTML5 knows (and the
// legacy ones without `;`) reads exactly as a page would; it runs in an inert document (DOMParser: no scripts, no
// loads) and as a textarea's content, where tags are text, so nothing in the input is ever rendered or run.

/** `basic`: only what HTML needs escaped; `all`: every non-ASCII character too, as a numeric entity. */
export type HtmlScope = 'basic' | 'all';

const SPECIAL: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };

/** `text` with & < > " ' as entities (and, for `all`, every character past ASCII as `&#x…;`). */
export function encodeHtml(text: string, scope: HtmlScope): string {
  if (scope === 'basic') return text.replace(/[&<>"']/g, (c) => SPECIAL[c]);
  const out: string[] = [];
  for (const c of text) {
    const cp = c.codePointAt(0)!;
    out.push(SPECIAL[c] ?? (cp < 0x80 ? c : `&#x${cp.toString(16).toUpperCase()};`));
  }
  return out.join('');
}

let box: HTMLTextAreaElement | null = null;

/** A textarea in a document of its own that is never shown: what is put into it is parsed, never run. */
function inertTextarea(): HTMLTextAreaElement {
  box ??= new DOMParser().parseFromString('', 'text/html').createElement('textarea');
  return box;
}

function decodeLine(text: string): string {
  if (!text.includes('&')) return text;
  const area = inertTextarea();
  area.innerHTML = text;
  const decoded = area.textContent ?? '';
  area.textContent = '';
  return decoded;
}

/** `text` with its HTML entities (named and numeric) decoded; everything else, tags included, is kept as written. */
export function decodeHtml(text: string): string {
  // Between carriage returns, which the HTML parser would turn into line feeds: CR LF stays CR LF.
  return text
    .split(/(\r\n?)/)
    .map((part, i) => (i % 2 === 1 ? part : decodeLine(part)))
    .join('');
}

const ENTITY_LIKE = /&[A-Za-z][A-Za-z0-9]*;/g;

/** The `&name;` in `text` that HTML doesn't know (they were left as written), each once, in order. */
export function unknownEntities(text: string): string[] {
  const checked = new Set<string>();
  const unknown: string[] = [];
  for (const [entity] of text.matchAll(ENTITY_LIKE)) {
    if (checked.has(entity)) continue;
    checked.add(entity);
    if (decodeLine(entity) === entity) unknown.push(entity);
  }
  return unknown;
}
