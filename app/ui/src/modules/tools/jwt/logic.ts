// JSON Web Tokens: decoding (header and payload, with precise errors) and checking the signature with WebCrypto.
// Nothing leaves the computer: the secret or key is used here and kept only in memory.
import { base64ToBytes, utf8Decode, utf8Encode } from '../lib/bytes';

export type JwtPart = 'header' | 'payload' | 'signature';

export type JwtError =
  /** Not three dot-separated parts. */
  | { code: 'parts'; count: number }
  /** Five parts: an encrypted token (JWE), unreadable without the recipient's key. */
  | { code: 'encrypted' }
  /** A character that is not base64url, at `index` in the input as given. */
  | { code: 'badChar'; part: JwtPart; index: number; found: string }
  /** `badLength`: the part's base64url stops in the middle of a byte; `notText`: its bytes are not UTF-8 text. */
  | { code: 'badLength' | 'notText'; part: JwtPart }
  /** The header is not a JSON object. */
  | { code: 'headerNotJson' };

export interface DecodedJwt {
  header: Record<string, unknown>;
  /** The header as indented JSON. */
  headerText: string;
  /** The payload as parsed JSON, or `undefined` when it is not JSON. */
  payload: unknown;
  /** The payload as indented JSON, or its text when it is not JSON. */
  payloadText: string;
  payloadIsJson: boolean;
  /** `header.payload` as in the token: what the signature covers. */
  signingInput: string;
  signature: Uint8Array;
}

export type ParseResult = { ok: true; jwt: DecodedJwt } | { ok: false; error: JwtError };

/**
 * The token in `input` without a `Bearer ` prefix, quotes around it or whitespace anywhere, and where each of its
 * characters is in `input` (for error positions).
 */
function clean(input: string): { token: string; origin: number[] } {
  const start = /^\s*(?:bearer\s+)?/i.exec(input)![0].length;
  const chars: string[] = [];
  const origin: number[] = [];
  for (let i = start; i < input.length; i++) {
    if (/\s/.test(input[i])) continue;
    chars.push(input[i]);
    origin.push(i);
  }
  if (chars.length >= 2 && chars[0] === '"' && chars[chars.length - 1] === '"') {
    chars.pop();
    chars.shift();
    origin.pop();
    origin.shift();
  }
  return { token: chars.join(''), origin };
}

const pretty = (value: unknown) => JSON.stringify(value, null, 2);

function parseJsonText(text: string): { ok: true; value: unknown } | { ok: false } {
  try {
    return { ok: true, value: JSON.parse(text) };
  } catch {
    return { ok: false };
  }
}

/** Decodes a JWT (JWS compact form). An empty input is `null`. */
export function parseJwt(input: string): ParseResult | null {
  const { token, origin } = clean(input);
  if (!token) return null;
  const parts = token.split('.');
  if (parts.length === 5) return { ok: false, error: { code: 'encrypted' } };
  if (parts.length !== 3) return { ok: false, error: { code: 'parts', count: parts.length } };

  const names: JwtPart[] = ['header', 'payload', 'signature'];
  const bytes: Uint8Array[] = [];
  let offset = 0;
  for (let p = 0; p < 3; p++) {
    const decoded = base64ToBytes(parts[p]);
    if (!decoded.ok) {
      if (decoded.error === 'badChar') {
        return { ok: false, error: { code: 'badChar', part: names[p], index: origin[offset + decoded.index], found: decoded.char } };
      }
      return { ok: false, error: { code: 'badLength', part: names[p] } };
    }
    bytes.push(decoded.bytes);
    offset += parts[p].length + 1;
  }

  const headerText = utf8Decode(bytes[0]);
  if (headerText === null) return { ok: false, error: { code: 'notText', part: 'header' } };
  const header = parseJsonText(headerText);
  if (!header.ok || typeof header.value !== 'object' || header.value === null || Array.isArray(header.value)) {
    return { ok: false, error: { code: 'headerNotJson' } };
  }
  const payloadText = utf8Decode(bytes[1]);
  if (payloadText === null) return { ok: false, error: { code: 'notText', part: 'payload' } };
  const payload = parseJsonText(payloadText);

  return {
    ok: true,
    jwt: {
      header: header.value as Record<string, unknown>,
      headerText: pretty(header.value),
      payload: payload.ok ? payload.value : undefined,
      payloadText: payload.ok ? pretty(payload.value) : payloadText,
      payloadIsJson: payload.ok,
      signingInput: `${parts[0]}.${parts[1]}`,
      signature: bytes[2],
    },
  };
}

export type TimeClaim = 'exp' | 'nbf' | 'iat';
export type TextClaim = 'iss' | 'sub' | 'aud';

export type ClaimRow =
  /** A date claim: `seconds` since 1970, or `null` when the value is not a number (then `raw` is it, as text). */
  | { name: TimeClaim; seconds: number | null; raw: string }
  | { name: TextClaim; text: string };

const asText = (value: unknown): string =>
  typeof value === 'string' ? value : Array.isArray(value) && value.every((v) => typeof v === 'string') ? value.join(', ') : JSON.stringify(value);

/** The registered claims of `payload` worth reading at a glance, in this order: iss, sub, aud, iat, nbf, exp. */
export function claimRows(payload: unknown): ClaimRow[] {
  if (typeof payload !== 'object' || payload === null || Array.isArray(payload)) return [];
  const p = payload as Record<string, unknown>;
  const rows: ClaimRow[] = [];
  for (const name of ['iss', 'sub', 'aud'] as const) {
    if (p[name] !== undefined) rows.push({ name, text: asText(p[name]) });
  }
  for (const name of ['iat', 'nbf', 'exp'] as const) {
    const v = p[name];
    if (v === undefined) continue;
    rows.push({ name, seconds: typeof v === 'number' && Number.isFinite(v) ? v : null, raw: asText(v) });
  }
  return rows;
}

/** A time difference as the value and unit Intl.RelativeTimeFormat wants: the largest unit it has at least one of. */
export function relativeUnit(ms: number): [number, Intl.RelativeTimeFormatUnit] {
  const s = ms / 1000;
  const abs = Math.abs(s);
  if (abs < 60) return [Math.round(s), 'second'];
  if (abs < 3600) return [Math.round(s / 60), 'minute'];
  if (abs < 86400) return [Math.round(s / 3600), 'hour'];
  if (abs < 86400 * 30) return [Math.round(s / 86400), 'day'];
  if (abs < 86400 * 365) return [Math.round(s / (86400 * 30.44)), 'month'];
  return [Math.round(s / (86400 * 365.25)), 'year'];
}

export type AlgFamily = 'hmac' | 'rsa' | 'pss' | 'ecdsa';
type Hash = 'SHA-256' | 'SHA-384' | 'SHA-512';

export interface AlgInfo {
  family: AlgFamily;
  hash: Hash;
  /** ECDSA: the curve, and the length of a raw r‖s signature. */
  curve?: 'P-256' | 'P-384' | 'P-521';
  signatureLength?: number;
}

const HASHES: Record<string, Hash> = { '256': 'SHA-256', '384': 'SHA-384', '512': 'SHA-512' };
const CURVES = { '256': ['P-256', 64], '384': ['P-384', 96], '512': ['P-521', 132] } as const;

/** How `alg` signs, or null when it is not one this tool checks (`none` included). */
export function algInfo(alg: string): AlgInfo | null {
  const m = /^(HS|RS|PS|ES)(256|384|512)$/.exec(alg);
  if (!m) return null;
  const hash = HASHES[m[2]];
  if (m[1] === 'HS') return { family: 'hmac', hash };
  if (m[1] === 'RS') return { family: 'rsa', hash };
  if (m[1] === 'PS') return { family: 'pss', hash };
  const [curve, signatureLength] = CURVES[m[2] as keyof typeof CURVES];
  return { family: 'ecdsa', hash, curve, signatureLength };
}

export type VerifyErrorCode =
  | 'noAlg'
  | 'unsupportedAlg'
  | 'noSignature'
  | 'badSignatureLength'
  | 'badSecretBase64'
  | 'certificate'
  | 'pkcs1'
  | 'privateKey'
  | 'notPem'
  | 'badPem'
  | 'noJwkMatch'
  | 'keyMismatch'
  | 'noCrypto'
  /** WebCrypto refused for a reason of its own. */
  | 'failed';

export type VerifyResult =
  | { status: 'valid' }
  | { status: 'invalid' }
  /** `alg: none`. */
  | { status: 'unsigned' }
  /** The secret or key is still empty. */
  | { status: 'needKey' }
  /** `badSignatureLength`: an ECDSA signature that is not `expected` bytes long (a DER one, say). */
  | { status: 'error'; code: 'badSignatureLength'; expected: number; actual: number }
  | { status: 'error'; code: Exclude<VerifyErrorCode, 'badSignatureLength'> };

export interface VerifyKey {
  /** HMAC: the shared secret, as text (UTF-8) or base64. */
  secret: string;
  secretBase64: boolean;
  /** RSA / ECDSA: the public key, PEM (SPKI) or a JWK / JWK set. */
  publicKey: string;
}

/** A copy whose buffer is a plain ArrayBuffer, as WebCrypto's types want. */
const buffer = (bytes: Uint8Array): Uint8Array<ArrayBuffer> => new Uint8Array(bytes);

type KeySource =
  | { format: 'spki'; der: Uint8Array }
  | { format: 'jwk'; jwk: JsonWebKey }
  | { status: 'error'; code: Exclude<VerifyErrorCode, 'badSignatureLength'> };

/** Reads a public key: PEM `PUBLIC KEY`, or a JWK (from a set, the one with the token's `kid`). */
function readPublicKey(text: string, kid: unknown): KeySource {
  const pem = /-----BEGIN ([A-Z0-9 ]+)-----([\s\S]*?)-----END \1-----/.exec(text);
  if (pem) {
    const label = pem[1];
    if (label === 'CERTIFICATE') return { status: 'error', code: 'certificate' };
    if (label === 'RSA PUBLIC KEY') return { status: 'error', code: 'pkcs1' };
    if (label.includes('PRIVATE KEY')) return { status: 'error', code: 'privateKey' };
    if (label !== 'PUBLIC KEY') return { status: 'error', code: 'notPem' };
    const der = base64ToBytes(pem[2]);
    return der.ok && der.bytes.length > 0 ? { format: 'spki', der: der.bytes } : { status: 'error', code: 'badPem' };
  }
  if (/-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----/.test(text)) return { status: 'error', code: 'privateKey' };
  if (/-----BEGIN CERTIFICATE-----/.test(text)) return { status: 'error', code: 'certificate' };
  if (/-----BEGIN /.test(text)) return { status: 'error', code: 'badPem' };
  const json = parseJsonText(text);
  if (!json.ok || typeof json.value !== 'object' || json.value === null) return { status: 'error', code: 'notPem' };
  const value = json.value as { keys?: unknown; kty?: unknown };
  let jwk: unknown = value;
  if (Array.isArray(value.keys)) {
    const keys = value.keys as { kid?: unknown }[];
    jwk = keys.length === 1 ? keys[0] : keys.find((k) => k && k.kid !== undefined && k.kid === kid);
    if (!jwk) return { status: 'error', code: 'noJwkMatch' };
  }
  if (typeof (jwk as { kty?: unknown }).kty !== 'string') return { status: 'error', code: 'notPem' };
  if ((jwk as { d?: unknown }).d !== undefined) return { status: 'error', code: 'privateKey' };
  return { format: 'jwk', jwk: jwk as JsonWebKey };
}

/**
 * Checks the token's signature with the header's `alg`: HS* with the secret, RS* / PS* / ES* with the public key.
 * `subtle` is WebCrypto (absent outside a secure context).
 */
export async function verifyJwt(jwt: DecodedJwt, key: VerifyKey, subtle: SubtleCrypto | null = globalThis.crypto?.subtle ?? null): Promise<VerifyResult> {
  const alg = jwt.header.alg;
  if (typeof alg !== 'string' || !alg) return { status: 'error', code: 'noAlg' };
  if (alg === 'none') return { status: 'unsigned' };
  const info = algInfo(alg);
  if (!info) return { status: 'error', code: 'unsupportedAlg' };
  if (jwt.signature.length === 0) return { status: 'error', code: 'noSignature' };
  if (info.signatureLength && jwt.signature.length !== info.signatureLength) {
    return { status: 'error', code: 'badSignatureLength', expected: info.signatureLength, actual: jwt.signature.length };
  }
  if (!subtle) return { status: 'error', code: 'noCrypto' };
  const data = buffer(utf8Encode(jwt.signingInput));
  const signature = buffer(jwt.signature);

  if (info.family === 'hmac') {
    if (!key.secret) return { status: 'needKey' };
    let secret: Uint8Array;
    if (key.secretBase64) {
      const decoded = base64ToBytes(key.secret);
      if (!decoded.ok || decoded.bytes.length === 0) return { status: 'error', code: 'badSecretBase64' };
      secret = decoded.bytes;
    } else secret = utf8Encode(key.secret);
    const hmac = await subtle.importKey('raw', buffer(secret), { name: 'HMAC', hash: info.hash }, false, ['verify']);
    return (await subtle.verify('HMAC', hmac, signature, data)) ? { status: 'valid' } : { status: 'invalid' };
  }

  const text = key.publicKey.trim();
  if (!text) return { status: 'needKey' };
  const source = readPublicKey(text, jwt.header.kid);
  if ('status' in source) return source;
  const params =
    info.family === 'ecdsa'
      ? { name: 'ECDSA', namedCurve: info.curve! }
      : { name: info.family === 'rsa' ? 'RSASSA-PKCS1-v1_5' : 'RSA-PSS', hash: info.hash };
  let publicKey: CryptoKey;
  try {
    publicKey =
      source.format === 'spki'
        ? await subtle.importKey('spki', buffer(source.der), params, false, ['verify'])
        : await subtle.importKey('jwk', source.jwk, params, false, ['verify']);
  } catch {
    return { status: 'error', code: 'keyMismatch' };
  }
  const how =
    info.family === 'ecdsa'
      ? { name: 'ECDSA', hash: info.hash }
      : info.family === 'pss'
        ? { name: 'RSA-PSS', saltLength: Number(info.hash.slice(4)) / 8 }
        : { name: 'RSASSA-PKCS1-v1_5' };
  try {
    return (await subtle.verify(how, publicKey, signature, data)) ? { status: 'valid' } : { status: 'invalid' };
  } catch {
    return { status: 'error', code: 'keyMismatch' };
  }
}
