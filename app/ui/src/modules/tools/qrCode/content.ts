// What a QR code's text is, by the conventions phones follow (ZXing's): a link, a Wi-Fi network, an email, a phone
// number, a text message, a contact card (vCard or MeCard), a place, or plain text. Only recognised, never acted on:
// the tool opens a link only when asked.

export type ContentKind = 'url' | 'wifi' | 'email' | 'phone' | 'sms' | 'contact' | 'geo' | 'text';

export type FieldKey =
  | 'ssid'
  | 'security'
  | 'password'
  | 'hidden'
  | 'to'
  | 'cc'
  | 'subject'
  | 'body'
  | 'number'
  | 'name'
  | 'organization'
  | 'phone'
  | 'email'
  | 'website'
  | 'address'
  | 'latitude'
  | 'longitude'
  | 'query';

/** One thing the text says. A Wi-Fi network with no security has `security: ''`; `hidden` is 'true' when hidden. */
export interface Field {
  key: FieldKey;
  value: string;
}

export interface Content {
  kind: ContentKind;
  fields: Field[];
  /** What "Open link" opens: an http(s) URL only. */
  link: string | null;
}

const field = (key: FieldKey, value: string | undefined): Field[] => (value ? [{ key, value }] : []);

/** `decodeURIComponent`, or the text as it is when it isn't valid percent-encoding. */
function percentDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/** A query string's values, percent-decoded; `+` stays a plus (RFC 6068 for mailto:, and phones do the same). */
function queryParams(query: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const pair of query.split('&')) {
    if (!pair) continue;
    const eq = pair.indexOf('=');
    const key = percentDecode(eq < 0 ? pair : pair.slice(0, eq)).toLowerCase();
    if (!out.has(key)) out.set(key, percentDecode(eq < 0 ? '' : pair.slice(eq + 1)));
  }
  return out;
}

/**
 * The `KEY:value;` fields of a MeCard-style text (Wi-Fi, MeCard, MATMSG) after its prefix, in order. A backslash
 * escapes the next character (`\;` `\,` `\:` `\\` `\"`); a value quoted whole loses its quotes.
 */
export function meCardFields(body: string): [string, string][] {
  const out: [string, string][] = [];
  let i = 0;
  while (i < body.length) {
    const colon = body.indexOf(':', i);
    if (colon < 0) break;
    const key = body.slice(i, colon).trim().toUpperCase();
    let value = '';
    let j = colon + 1;
    for (; j < body.length && body[j] !== ';'; j++) {
      if (body[j] === '\\' && j + 1 < body.length) j++;
      value += body[j];
    }
    const raw = body.slice(colon + 1, j);
    if (raw.length >= 2 && raw.startsWith('"') && raw.endsWith('"')) value = value.slice(1, -1);
    if (key) out.push([key, value]);
    i = j + 1;
  }
  return out;
}

const first = (fields: [string, string][], key: string) => fields.find(([k]) => k === key)?.[1];
const all = (fields: [string, string][], key: string) => fields.filter(([k]) => k === key).map(([, v]) => v);

function wifi(body: string): Content {
  const f = meCardFields(body);
  const security = first(f, 'T') ?? '';
  return {
    kind: 'wifi',
    fields: [
      { key: 'ssid', value: first(f, 'S') ?? '' },
      // No type, or "nopass": an open network.
      { key: 'security', value: security.toLowerCase() === 'nopass' ? '' : security },
      ...field('password', first(f, 'P')),
      ...field('hidden', first(f, 'H')?.toLowerCase() === 'true' ? 'true' : undefined),
    ],
    link: null,
  };
}

function mailto(rest: string): Content {
  const q = rest.indexOf('?');
  const params = queryParams(q < 0 ? '' : rest.slice(q + 1));
  return {
    kind: 'email',
    fields: [
      ...field('to', percentDecode(q < 0 ? rest : rest.slice(0, q)) || params.get('to')),
      ...field('cc', params.get('cc')),
      ...field('subject', params.get('subject')),
      ...field('body', params.get('body')),
    ],
    link: null,
  };
}

function matmsg(body: string): Content {
  const f = meCardFields(body);
  return { kind: 'email', fields: [...field('to', first(f, 'TO')), ...field('subject', first(f, 'SUB')), ...field('body', first(f, 'BODY'))], link: null };
}

/** `sms:+123?body=Hi`, `sms:+123;?body=Hi`, `SMSTO:+123:Hi`. */
function sms(rest: string, to: boolean): Content {
  if (to) {
    const colon = rest.indexOf(':');
    const number = colon < 0 ? rest : rest.slice(0, colon);
    return { kind: 'sms', fields: [...field('number', number), ...field('body', colon < 0 ? undefined : rest.slice(colon + 1))], link: null };
  }
  const q = rest.indexOf('?');
  const number = percentDecode(q < 0 ? rest : rest.slice(0, q)).replace(/;$/, '');
  return { kind: 'sms', fields: [...field('number', number), ...field('body', queryParams(q < 0 ? '' : rest.slice(q + 1)).get('body'))], link: null };
}

/** `geo:lat,lng[,alt][;crs=…][?q=…]`; null when the numbers aren't a place. */
function geo(rest: string): Content | null {
  const q = rest.indexOf('?');
  const [coords] = (q < 0 ? rest : rest.slice(0, q)).split(';');
  const [lat, lng] = coords.split(',').map((s) => s.trim());
  const la = Number(lat);
  const lo = Number(lng);
  if (!lat || !lng || !Number.isFinite(la) || !Number.isFinite(lo) || Math.abs(la) > 90 || Math.abs(lo) > 180) return null;
  return {
    kind: 'geo',
    fields: [{ key: 'latitude', value: lat }, { key: 'longitude', value: lng }, ...field('query', queryParams(q < 0 ? '' : rest.slice(q + 1)).get('q'))],
    link: null,
  };
}

/** A vCard value with its escapes undone (`\n` `\,` `\;` `\\`). */
const vcardValue = (s: string) => s.replace(/\\([nN,;\\])/g, (_, c: string) => (c === 'n' || c === 'N' ? '\n' : c));

/** vCard 2.1–4.0: the name, organisation, numbers, emails, websites and addresses. */
function vcard(text: string): Content {
  // Lines folded onto the next one start with a space or a tab.
  const lines = text.replace(/\r\n|\r/g, '\n').replace(/\n[ \t]/g, '').split('\n');
  const props: [string, string][] = [];
  for (const line of lines) {
    const colon = line.indexOf(':');
    if (colon <= 0) continue;
    // "item1.TEL;TYPE=CELL" → TEL
    const name = line.slice(0, colon).split(';')[0].split('.').pop()!.toUpperCase();
    props.push([name, line.slice(colon + 1)]);
  }
  let name = first(props, 'FN');
  if (!name) {
    // N: family;given;additional;prefix;suffix
    const [family = '', given = ''] = (first(props, 'N') ?? '').split(';');
    name = [given, family].filter(Boolean).join(' ');
  }
  return {
    kind: 'contact',
    fields: [
      ...field('name', name ? vcardValue(name) : undefined),
      ...field('organization', first(props, 'ORG')?.split(';').filter(Boolean).map(vcardValue).join(', ')),
      ...all(props, 'TEL').flatMap((v) => field('phone', vcardValue(v.replace(/^tel:/i, '')))),
      ...all(props, 'EMAIL').flatMap((v) => field('email', vcardValue(v))),
      ...all(props, 'URL').flatMap((v) => field('website', vcardValue(v))),
      ...all(props, 'ADR').flatMap((v) =>
        field(
          'address',
          v
            .split(';')
            .map((p) => vcardValue(p).trim())
            .filter(Boolean)
            .join(', '),
        ),
      ),
    ],
    link: null,
  };
}

/** MECARD:N:Doe,John;TEL:…;EMAIL:…;; ("family,given" becomes "given family"). */
function mecard(body: string): Content {
  const f = meCardFields(body);
  const n = first(f, 'N') ?? '';
  const comma = n.indexOf(',');
  const name = comma < 0 ? n : `${n.slice(comma + 1).trim()} ${n.slice(0, comma).trim()}`.trim();
  return {
    kind: 'contact',
    fields: [
      ...field('name', name),
      ...field('organization', first(f, 'ORG')),
      ...all(f, 'TEL').flatMap((v) => field('phone', v)),
      ...all(f, 'EMAIL').flatMap((v) => field('email', v)),
      ...all(f, 'URL').flatMap((v) => field('website', v)),
      ...field('address', first(f, 'ADR')),
    ],
    link: null,
  };
}

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/** What `text` is, and what it says. */
export function contentOf(text: string): Content {
  const t = text.trim();
  const lower = t.toLowerCase();
  const after = (prefix: string) => t.slice(prefix.length);
  if (lower.startsWith('wifi:')) return wifi(after('wifi:'));
  if (lower.startsWith('mailto:')) return mailto(after('mailto:'));
  if (lower.startsWith('matmsg:')) return matmsg(after('matmsg:'));
  if (lower.startsWith('tel:')) return { kind: 'phone', fields: field('number', percentDecode(after('tel:'))), link: null };
  if (lower.startsWith('smsto:')) return sms(after('smsto:'), true);
  if (lower.startsWith('sms:')) return sms(after('sms:'), false);
  if (lower.startsWith('mecard:')) return mecard(after('mecard:'));
  if (lower.startsWith('begin:vcard')) return vcard(t);
  if (lower.startsWith('geo:')) {
    const place = geo(after('geo:'));
    if (place) return place;
  }
  if (/^https?:\/\/\S+$/i.test(t)) {
    try {
      // Shown as written (a Vietnamese or Chinese path stays readable); opened in the form a browser sends.
      const url = new URL(t);
      return { kind: 'url', fields: [{ key: 'website', value: t }], link: url.href };
    } catch {
      // Not a URL after all: plain text.
    }
  }
  if (EMAIL.test(t)) return { kind: 'email', fields: [{ key: 'to', value: t }], link: null };
  return { kind: 'text', fields: [], link: null };
}
