// What the Certificate tool is given (pasted text, or a file's bytes) turned into certificates to show: PEM blocks
// found anywhere in a text (`openssl s_client` output, a CA bundle), base64 DER, or binary DER (several certificates
// one after another too). Private keys, requests, bare public keys, PKCS#7 and PFX bundles and CRLs are recognised and
// refused with what to do instead. Also how valid a certificate is now and how a list of them chains.
import { base64ToBytes, bytesToBase64, utf8Decode } from '../lib/bytes';
import { children, DerError, oidOf, readElement, type Der, type DerProblem } from './asn1';
import { parseCertificate, type Certificate, type Name } from './x509';

/** What a block or file is when it is not a certificate. */
export type Refusal = 'privateKey' | 'csr' | 'publicKey' | 'pkcs7' | 'pfx' | 'crl' | 'otherPem';

export type EntryError =
  /** A damaged certificate: what is wrong, at which byte, in which field. */
  | { code: 'damaged'; problem: DerProblem; field: string | null }
  /** Not a certificate but something else, recognised (`label`: the PEM label of an unknown block). */
  | { code: 'refused'; what: Refusal; label?: string }
  /** A character that is not base64, at `index` in the text as given. */
  | { code: 'badChar'; index: number; char: string }
  | { code: 'badLength' }
  /** A PEM block with nothing between its BEGIN and END lines. */
  | { code: 'empty' }
  /** A BEGIN line without its END line. */
  | { code: 'noEnd'; label: string }
  /** Bytes after the certificate(s), from byte `at`, that are not one. */
  | { code: 'trailing'; at: number; count: number }
  /** Binary data that isn't DER (it doesn't start with a SEQUENCE); `first` is its first byte. */
  | { code: 'notDer'; first: number }
  /** Text with no certificate in it, in any form this tool reads. */
  | { code: 'notFound' }
  /** A file far bigger than any certificate file. */
  | { code: 'tooBig'; size: number };

/** Where an entry came from: the PEM block (1-based) and the line its BEGIN is on, when it was one. */
export interface Source {
  block: number | null;
  line: number | null;
}

export type Entry = ({ ok: true; cert: Certificate } | { ok: false; error: EntryError }) & { source: Source };

/** Bigger than this, a file is not a certificate file (a whole CA bundle is a few hundred kilobytes). */
export const MAX_FILE_BYTES = 5_000_000;

const NO_SOURCE: Source = { block: null, line: null };

/** What a top-level DER structure is, from its shape (nothing is decrypted or checked). */
export type DerKind = 'certificate' | 'pfx' | 'pkcs7' | 'privateKey' | 'publicKey' | 'csr' | 'crl' | 'unknown';

const PKCS7_PREFIX = '1.2.840.113549.1.7.';

const isUniversal = (d: Der | undefined, tag: number): d is Der => !!d && d.cls === 'universal' && d.tag === tag;
const isTimeTag = (d: Der | undefined) => isUniversal(d, 23) || isUniversal(d, 24);
const smallInt = (d: Der | undefined): number | null => (isUniversal(d, 2) && d.end - d.content === 1 ? d.buf[d.content] : null);
const oidText = (d: Der | undefined): string | null => (isUniversal(d, 6) ? oidOf(d) : null);

/**
 * Tells a certificate from the other DER files people mistake for one, by their structure: PFX (PKCS#12), PKCS#7 /
 * CMS, private keys (PKCS#8, encrypted PKCS#8, PKCS#1, SEC 1), public keys (SubjectPublicKeyInfo, PKCS#1), CSRs
 * (PKCS#10) and CRLs. What it can't place is `unknown`, and is read as a certificate (whose errors then say why not).
 */
export function derKind(buf: Uint8Array, start = 0, end = buf.length): DerKind {
  try {
    const top = readElement(buf, start, end);
    if (!isUniversal(top, 16)) return 'unknown';
    const c = children(top);
    const first = c[0];
    // PFX: version 3, then a ContentInfo (data or signedData).
    if (smallInt(first) === 3 && isUniversal(c[1], 16) && oidText(children(c[1])[0])?.startsWith(PKCS7_PREFIX)) return 'pfx';
    // PKCS#7 / CMS ContentInfo.
    if (oidText(first)?.startsWith(PKCS7_PREFIX)) return 'pkcs7';
    if (isUniversal(first, 2)) {
      const v = smallInt(first);
      // PKCS#8: version, AlgorithmIdentifier, OCTET STRING.
      if ((v === 0 || v === 1) && isUniversal(c[1], 16) && isUniversal(c[2], 4)) return 'privateKey';
      // SEC 1 EC private key: version 1, OCTET STRING.
      if (v === 1 && isUniversal(c[1], 4)) return 'privateKey';
      // PKCS#1 RSA private key: version and eight more integers; public key: two.
      if (c.length >= 9 && c.every((d) => isUniversal(d, 2))) return 'privateKey';
      if (c.length === 2 && isUniversal(c[1], 2)) return 'publicKey';
      return 'unknown';
    }
    if (isUniversal(first, 16) && c.length === 2) {
      // SubjectPublicKeyInfo: AlgorithmIdentifier, BIT STRING; encrypted PKCS#8: AlgorithmIdentifier, OCTET STRING.
      if (isUniversal(c[1], 3)) return 'publicKey';
      if (isUniversal(c[1], 4)) return 'privateKey';
    }
    // Signed structures: tbs, AlgorithmIdentifier, BIT STRING.
    if (isUniversal(first, 16) && c.length === 3 && isUniversal(c[2], 3)) {
      const tbs = children(first);
      // CSR: version 0, subject Name, SubjectPublicKeyInfo, [0] attributes.
      if (tbs.length === 4 && smallInt(tbs[0]) === 0 && tbs[3].cls === 'context' && tbs[3].tag === 0) return 'csr';
      // CRL: optional version, AlgorithmIdentifier, issuer Name, thisUpdate.
      const i = isUniversal(tbs[0], 2) ? 1 : 0;
      if (isUniversal(tbs[i], 16) && isUniversal(tbs[i + 1], 16) && isTimeTag(tbs[i + 2])) return 'crl';
      return 'certificate';
    }
    return 'unknown';
  } catch (e) {
    if (e instanceof DerError) return 'unknown';
    throw e;
  }
}

const REFUSED_KINDS: Partial<Record<DerKind, Refusal>> = {
  pfx: 'pfx',
  pkcs7: 'pkcs7',
  privateKey: 'privateKey',
  publicKey: 'publicKey',
  csr: 'csr',
  crl: 'crl',
};

/** Only zeros or whitespace: what some tools pad a file with. */
const isPadding = (bytes: Uint8Array) => bytes.every((b) => b === 0 || b === 0x20 || b === 0x0a || b === 0x0d || b === 0x09);

/**
 * The certificates in DER `bytes`: one, or several one after another (a `.der` chain). With `single`, only the
 * first is read and whatever follows it is ignored (a TRUSTED CERTIFICATE's trust settings).
 */
export function readDer(bytes: Uint8Array, source: Source = NO_SOURCE, single = false): Entry[] {
  if (bytes.length === 0) return [{ ok: false, error: { code: 'empty' }, source }];
  if (bytes[0] !== 0x30) return [{ ok: false, error: { code: 'notDer', first: bytes[0] }, source }];
  const refused = REFUSED_KINDS[derKind(bytes)];
  if (refused) return [{ ok: false, error: { code: 'refused', what: refused }, source }];
  const entries: Entry[] = [];
  for (let at = 0; at < bytes.length; ) {
    if (at > 0 && isPadding(bytes.subarray(at))) break;
    // After the first, what doesn't even start like a certificate is leftover bytes, not a damaged certificate.
    if (at > 0 && (bytes[at] !== 0x30 || derKind(bytes, at) !== 'certificate')) {
      entries.push({ ok: false, error: { code: 'trailing', at, count: bytes.length - at }, source });
      break;
    }
    const parsed = parseCertificate(bytes, at);
    if (!parsed.ok) {
      entries.push({ ok: false, error: { code: 'damaged', problem: parsed.problem, field: parsed.field }, source });
      break;
    }
    entries.push({ ok: true, cert: parsed.cert, source });
    if (single) break;
    at = parsed.end;
  }
  return entries;
}

/** What a PEM label holds: a certificate (plain, or with OpenSSL's trust settings after it), or what is refused. */
function pemKind(label: string): 'certificate' | 'trusted' | Refusal {
  const l = label.trim().toUpperCase();
  if (l === 'CERTIFICATE' || l === 'X509 CERTIFICATE' || l === 'X.509 CERTIFICATE') return 'certificate';
  if (l === 'TRUSTED CERTIFICATE') return 'trusted';
  if (l.includes('PRIVATE KEY')) return 'privateKey';
  if (l.includes('CERTIFICATE REQUEST')) return 'csr';
  if (l.includes('PUBLIC KEY')) return 'publicKey';
  if (l === 'PKCS7' || l === 'PKCS #7 SIGNED DATA' || l === 'CMS') return 'pkcs7';
  if (l === 'PKCS12') return 'pfx';
  if (l.includes('CRL')) return 'crl';
  return 'otherPem';
}

/** 1-based line of offset `at` in `text`. */
function lineAt(text: string, at: number): number {
  let line = 1;
  for (let i = text.indexOf('\n'); i >= 0 && i < at; i = text.indexOf('\n', i + 1)) line++;
  return line;
}

const BEGIN = /-----BEGIN ([^\r\n-]*(?:-[^\r\n-]+)*)-----/g;

/** Headers some PEM blocks carry before their base64 ("Proc-Type: …"): skipped. Base64 has no colon. */
const HEADERS = /^\s*(?:[A-Za-z][\w-]*:[^\n]*\n\s*)+/;

/**
 * The certificates in pasted text: every PEM block in it (the text around them doesn't matter), or else the whole
 * text as DER in base64 or hex. Empty text is `null`.
 */
export function readText(input: string): Entry[] | null {
  // A byte-order mark copied along with the text is not part of it.
  const text = input.replace(/^\uFEFF/, '');
  if (!text.trim()) return null;
  const entries: Entry[] = [];
  let block = 0;
  BEGIN.lastIndex = 0;
  for (let m = BEGIN.exec(text); m; m = BEGIN.exec(text)) {
    block++;
    const label = m[1];
    const source = { block, line: lineAt(text, m.index) };
    const footer = `-----END ${label}-----`;
    const end = text.indexOf(footer, BEGIN.lastIndex);
    const kind = pemKind(label);
    if (end < 0) {
      entries.push({ ok: false, error: kind === 'certificate' || kind === 'trusted' ? { code: 'noEnd', label } : { code: 'refused', what: kind, label }, source });
      continue;
    }
    BEGIN.lastIndex = end + footer.length;
    if (kind !== 'certificate' && kind !== 'trusted') {
      entries.push({ ok: false, error: { code: 'refused', what: kind, label }, source });
      continue;
    }
    let from = m.index + m[0].length;
    let body = text.slice(from, end);
    const headers = HEADERS.exec(body);
    if (headers) {
      from += headers[0].length;
      body = body.slice(headers[0].length);
    }
    if (!body.trim()) {
      entries.push({ ok: false, error: { code: 'empty' }, source });
      continue;
    }
    const decoded = base64ToBytes(body);
    if (!decoded.ok) {
      entries.push({ ok: false, error: decoded.error === 'badChar' ? { code: 'badChar', index: from + decoded.index, char: decoded.char } : { code: 'badLength' }, source });
      continue;
    }
    entries.push(...readDer(decoded.bytes, source, kind === 'trusted'));
  }
  if (block > 0) return entries;

  // No PEM: an SSH public key, DER in hex or base64, or nothing this tool reads.
  if (/^\s*(?:(?:ssh-(?:rsa|dss|ed25519|ed448)|ecdsa-sha2-nistp\d+|sk-(?:ssh-ed25519|ecdsa-sha2-nistp256)@openssh\.com) [A-Za-z0-9+/]|---- BEGIN SSH2 PUBLIC KEY ----)/.test(text)) {
    return [{ ok: false, error: { code: 'refused', what: 'publicKey' }, source: NO_SOURCE }];
  }
  const hex = text.replace(/[\s:]+/g, '');
  if (/^30(?:[0-9a-fA-F]{2})+$/.test(hex)) return readDer(Uint8Array.from(hex.match(/../g)!, (h) => parseInt(h, 16)));
  const decoded = base64ToBytes(text);
  if (decoded.ok && decoded.bytes[0] === 0x30) return readDer(decoded.bytes);
  if (!looksLikeBase64(text)) return [{ ok: false, error: { code: 'notFound' }, source: NO_SOURCE }];
  if (decoded.ok) return [{ ok: false, error: { code: 'notDer', first: decoded.bytes[0] }, source: NO_SOURCE }];
  return [{ ok: false, error: decoded.error === 'badChar' ? { code: 'badChar', index: decoded.index, char: decoded.char } : { code: 'badLength' }, source: NO_SOURCE }];
}

/** Base64 DER with a stray character in it, rather than text that has nothing to do with base64. */
function looksLikeBase64(text: string): boolean {
  const compact = text.replace(/\s+/g, '');
  if (/^MI[I-K]/.test(compact)) return true;
  const base64 = compact.replace(/[^A-Za-z0-9+/=_-]/g, '').length;
  return compact.length >= 16 && base64 / compact.length >= 0.95;
}

function decodeUtf16(bytes: Uint8Array, bigEndian: boolean): string {
  const units: number[] = [];
  for (let i = 0; i + 1 < bytes.length; i += 2) units.push(bigEndian ? (bytes[i] << 8) | bytes[i + 1] : bytes[i] | (bytes[i + 1] << 8));
  let s = '';
  for (let i = 0; i < units.length; i += 8192) s += String.fromCharCode(...units.slice(i, i + 8192));
  return s;
}

/** A file's text, when it is text: UTF-8 (with or without a byte-order mark) or UTF-16 with one. */
export function fileText(bytes: Uint8Array): string | null {
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return decodeUtf16(bytes.subarray(2), false);
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return decodeUtf16(bytes.subarray(2), true);
  const text = utf8Decode(bytes);
  // eslint-disable-next-line no-control-regex
  return text !== null && !/\u0000/.test(text) ? text : null;
}

/**
 * Whether bytes are binary DER rather than text: a SEQUENCE whose length takes the long form (0x81–0x84), as every
 * certificate's does, being longer than 127 bytes. No text file starts like that.
 */
export const looksLikeDer = (bytes: Uint8Array): boolean => bytes[0] === 0x30 && bytes[1] >= 0x81 && bytes[1] <= 0x84;

/** Whether a file name says PFX / PKCS#12, which is refused whatever is in it. */
export const isPfxName = (name: string): boolean => /\.(?:pfx|p12)$/i.test(name);

/**
 * The certificates in a file: a PFX / PKCS#12 by its name (it needs a password), binary DER, or text (PEM, base64)
 * read like pasted text. `size` is the file's size, when its bytes were not read because there are too many.
 */
export function readFile(name: string, bytes: Uint8Array, size = bytes.length): Entry[] {
  if (isPfxName(name)) return [{ ok: false, error: { code: 'refused', what: 'pfx' }, source: NO_SOURCE }];
  if (size > MAX_FILE_BYTES) return [{ ok: false, error: { code: 'tooBig', size }, source: NO_SOURCE }];
  if (bytes.length === 0) return [{ ok: false, error: { code: 'empty' }, source: NO_SOURCE }];
  if (looksLikeDer(bytes)) return readDer(bytes);
  const text = fileText(bytes);
  if (text !== null) return readText(text) ?? [{ ok: false, error: { code: 'empty' }, source: NO_SOURCE }];
  return readDer(bytes);
}

/** The certificate as PEM: base64 in lines of 64 characters between the BEGIN and END lines. */
export function toPem(der: Uint8Array): string {
  const base64 = bytesToBase64(der);
  const lines: string[] = [];
  for (let i = 0; i < base64.length; i += 64) lines.push(base64.slice(i, i + 64));
  return `-----BEGIN CERTIFICATE-----\n${lines.join('\n')}\n-----END CERTIFICATE-----\n`;
}

/**
 * Text from a certificate as it can be shown: control characters, bidirectional overrides and zero-width characters
 * (which could make one name look like another) become visible \u escapes.
 */
export const visible = (text: string): string =>
  // eslint-disable-next-line no-control-regex
  text.replace(/[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2060-\u2064\u2066-\u2069\ufeff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0')}`);

// ---- Validity ----

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** A certificate that expires in this time or less "expires soon". */
export const SOON_MS = 30 * DAY;

export type ValidityStatus = 'notYet' | 'valid' | 'expiring' | 'expired';

/**
 * Where `now` stands in the validity period: not yet valid, valid, valid but expiring within 30 days, or expired
 * (both ends count as valid, as RFC 5280 says). `ms` is the time to the date that matters: to the start (not yet
 * valid), to the end (valid, expiring) or since the end (expired, negative).
 */
export function validity(notBefore: Date, notAfter: Date, now: number): { status: ValidityStatus; ms: number } {
  if (now < notBefore.getTime()) return { status: 'notYet', ms: notBefore.getTime() - now };
  const left = notAfter.getTime() - now;
  if (left < 0) return { status: 'expired', ms: left };
  return { status: left <= SOON_MS ? 'expiring' : 'valid', ms: left };
}

/** A time difference as the value and unit Intl.RelativeTimeFormat wants: days up to two months, then months, years. */
export function relativeUnit(ms: number): [number, Intl.RelativeTimeFormatUnit] {
  const abs = Math.abs(ms);
  if (abs < HOUR) return [Math.round(ms / MINUTE), 'minute'];
  if (abs < DAY) return [Math.round(ms / HOUR), 'hour'];
  if (abs < 60 * DAY) return [Math.round(ms / DAY), 'day'];
  if (abs < 730 * DAY) return [Math.round(ms / (30.44 * DAY)), 'month'];
  return [Math.round(ms / (365.25 * DAY)), 'year'];
}

// ---- Chains ----

const looseName = (name: Name) => name.text.toLowerCase().replace(/\s+/g, ' ');
const sameName = (a: Name, b: Name) => (a.der.length === b.der.length && a.der.every((x, i) => x === b.der[i])) || looseName(a) === looseName(b);

/**
 * For each entry, which other entry's subject is its issuer: the next one when it is (the order a server sends a
 * chain in), else the first other that is, else `null`. A self-issued certificate and an error have `undefined`.
 */
export function issuers(entries: readonly Entry[]): (number | null | undefined)[] {
  return entries.map((entry, i) => {
    if (!entry.ok || entry.cert.selfIssued) return undefined;
    const next = entries[i + 1];
    if (next?.ok && sameName(entry.cert.issuer, next.cert.subject)) return i + 1;
    const other = entries.findIndex((e, j) => j !== i && e.ok && sameName(entry.cert.issuer, e.cert.subject));
    return other >= 0 ? other : null;
  });
}
