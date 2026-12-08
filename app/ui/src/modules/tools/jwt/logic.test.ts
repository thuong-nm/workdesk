import { describe, expect, it } from 'vitest';
import { bytesToBase64, utf8Encode } from '../lib/bytes';
import { algInfo, claimRows, parseJwt, relativeUnit, verifyJwt, type DecodedJwt, type VerifyKey } from './logic';

const SAMPLE =
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJzdWIiOiJ1c2VyLTQyIiwiYXVkIjoid29ya2Rlc2siLCJuYW1lIjoiTmd1eeG7hW4gVsSDbiBBbiIsImlhdCI6MTc2NTE1MjAwMCwibmJmIjoxNzY1MTUyMDAwLCJleHAiOjE4OTM0NTYwMDB9.DSVYit-j-JRvM9L57-EnQsVFmwTj6zGA0gp8Qp24GqA';
const b64u = (data: string | Uint8Array) => bytesToBase64(typeof data === 'string' ? utf8Encode(data) : data, { urlSafe: true });

describe('decoding a JWT', () => {
  it('reads the header and payload, tolerating a Bearer prefix, quotes and line breaks', () => {
    for (const input of [SAMPLE, `  Bearer ${SAMPLE}\n`, `"${SAMPLE}"`, SAMPLE.replace('.', '.\n  ')]) {
      const r = parseJwt(input);
      expect(r?.ok, input).toBe(true);
      if (!r?.ok) continue;
      expect(r.jwt.header).toEqual({ alg: 'HS256', typ: 'JWT' });
      expect(r.jwt.headerText).toBe('{\n  "alg": "HS256",\n  "typ": "JWT"\n}');
      expect(r.jwt.payload).toMatchObject({ sub: 'user-42', name: 'Nguyễn Văn An', exp: 1893456000 });
      expect(r.jwt.signingInput).toBe(SAMPLE.slice(0, SAMPLE.lastIndexOf('.')));
      expect(r.jwt.signature.length).toBe(32);
    }
    expect(parseJwt('  \n')).toBeNull();
  });

  it('shows a payload that is not JSON as text', () => {
    const r = parseJwt(`${b64u('{"alg":"none"}')}.${b64u('hello')}.`);
    expect(r).toMatchObject({ ok: true, jwt: { payloadIsJson: false, payloadText: 'hello', payload: undefined } });
  });

  it('says precisely what is wrong', () => {
    expect(parseJwt('abc.def')).toEqual({ ok: false, error: { code: 'parts', count: 2 } });
    expect(parseJwt('a.b.c.d.e')).toEqual({ ok: false, error: { code: 'encrypted' } });
    // The * is the 5th character of the payload, which starts on the next line: its offset in the input as given.
    const header = b64u('{"alg":"none"}');
    expect(parseJwt(`${header}.\nabcd*fg.`)).toEqual({
      ok: false,
      error: { code: 'badChar', part: 'payload', index: header.length + 6, found: '*' },
    });
    expect(parseJwt(`${b64u('{"alg":"none"}')}.abcde.`)).toEqual({ ok: false, error: { code: 'badLength', part: 'payload' } });
    expect(parseJwt(`${b64u('not json')}.${b64u('{}')}.`)).toEqual({ ok: false, error: { code: 'headerNotJson' } });
    expect(parseJwt(`${b64u('[1]')}.${b64u('{}')}.`)).toMatchObject({ ok: false, error: { code: 'headerNotJson' } });
    expect(parseJwt(`${b64u('{"alg":"none"}')}._w.`)).toEqual({ ok: false, error: { code: 'notText', part: 'payload' } });
  });
});

describe('claims', () => {
  it('lists the registered claims, dates as seconds', () => {
    expect(claimRows({ aud: ['a', 'b'], exp: 1893456000, iat: '2026', sub: 'u', name: 'x' })).toEqual([
      { name: 'sub', text: 'u' },
      { name: 'aud', text: 'a, b' },
      { name: 'iat', seconds: null, raw: '2026' },
      { name: 'exp', seconds: 1893456000, raw: '1893456000' },
    ]);
    expect(claimRows('text')).toEqual([]);
  });

  it('picks the unit a relative time reads best in', () => {
    expect(relativeUnit(-30_000)).toEqual([-30, 'second']);
    expect(relativeUnit(5 * 60_000)).toEqual([5, 'minute']);
    expect(relativeUnit(-3 * 3_600_000)).toEqual([-3, 'hour']);
    expect(relativeUnit(2 * 86_400_000)).toEqual([2, 'day']);
    expect(relativeUnit(90 * 86_400_000)).toEqual([3, 'month']);
    expect(relativeUnit(-800 * 86_400_000)).toEqual([-2, 'year']);
  });

  it('knows the algorithms it checks', () => {
    expect(algInfo('HS384')).toEqual({ family: 'hmac', hash: 'SHA-384' });
    expect(algInfo('PS512')).toEqual({ family: 'pss', hash: 'SHA-512' });
    expect(algInfo('ES512')).toEqual({ family: 'ecdsa', hash: 'SHA-512', curve: 'P-521', signatureLength: 132 });
    expect(algInfo('none')).toBeNull();
    expect(algInfo('EdDSA')).toBeNull();
  });
});

// WebCrypto is there under jsdom (Node's); keys are made for each test.
const subtle = globalThis.crypto.subtle;
const NO_KEY: VerifyKey = { secret: '', secretBase64: false, publicKey: '' };

async function sign(alg: string, key: CryptoKey | null, params: AlgorithmIdentifier | RsaPssParams | EcdsaParams, header: object = {}): Promise<DecodedJwt> {
  const input = `${b64u(JSON.stringify({ alg, typ: 'JWT', ...header }))}.${b64u('{"sub":"42"}')}`;
  const signature = key ? new Uint8Array(await subtle.sign(params, key, new Uint8Array(utf8Encode(input)))) : new Uint8Array();
  const r = parseJwt(`${input}.${b64u(signature)}`);
  if (!r?.ok) throw new Error('not parsed');
  return r.jwt;
}

async function pem(key: CryptoKey): Promise<string> {
  const der = new Uint8Array(await subtle.exportKey('spki', key));
  return `-----BEGIN PUBLIC KEY-----\n${bytesToBase64(der).replace(/.{64}/g, '$&\n')}\n-----END PUBLIC KEY-----\n`;
}

const RSA = { modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: 'SHA-256' };

describe('checking a signature', () => {
  it('HS256 with a text or base64 secret', async () => {
    const raw = utf8Encode('workdesk-secret');
    const key = await subtle.importKey('raw', new Uint8Array(raw), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
    const jwt = await sign('HS256', key, 'HMAC');
    expect(await verifyJwt(jwt, { ...NO_KEY, secret: 'workdesk-secret' })).toEqual({ status: 'valid' });
    expect(await verifyJwt(jwt, { ...NO_KEY, secret: bytesToBase64(raw), secretBase64: true })).toEqual({ status: 'valid' });
    expect(await verifyJwt(jwt, { ...NO_KEY, secret: 'another-secret' })).toEqual({ status: 'invalid' });
    expect(await verifyJwt(jwt, NO_KEY)).toEqual({ status: 'needKey' });
    const sample = parseJwt(SAMPLE);
    expect(sample?.ok && (await verifyJwt(sample.jwt, { ...NO_KEY, secret: 'workdesk-secret' }))).toEqual({ status: 'valid' });
    expect(await verifyJwt(jwt, { ...NO_KEY, secret: 'not*base64', secretBase64: true })).toEqual({ status: 'error', code: 'badSecretBase64' });
  });

  it('RS256 and PS384 with a PEM public key, or a JWK', async () => {
    const pair = await subtle.generateKey({ name: 'RSASSA-PKCS1-v1_5', ...RSA }, true, ['sign', 'verify']);
    const jwt = await sign('RS256', pair.privateKey, 'RSASSA-PKCS1-v1_5', { kid: 'k2' });
    const publicKey = await pem(pair.publicKey);
    expect(await verifyJwt(jwt, { ...NO_KEY, publicKey })).toEqual({ status: 'valid' });
    const jwk = await subtle.exportKey('jwk', pair.publicKey);
    const set = JSON.stringify({ keys: [{ ...jwk, kid: 'k1', n: 'AQAB' }, { ...jwk, kid: 'k2' }] });
    expect(await verifyJwt(jwt, { ...NO_KEY, publicKey: set })).toEqual({ status: 'valid' });
    expect(await verifyJwt(jwt, { ...NO_KEY, publicKey: JSON.stringify({ keys: [{ ...jwk, kid: 'a' }, { ...jwk, kid: 'b' }] }) })).toEqual({
      status: 'error',
      code: 'noJwkMatch',
    });
    const other = await subtle.generateKey({ name: 'RSASSA-PKCS1-v1_5', ...RSA }, true, ['sign', 'verify']);
    expect(await verifyJwt(jwt, { ...NO_KEY, publicKey: await pem(other.publicKey) })).toEqual({ status: 'invalid' });

    const pss = await subtle.generateKey({ name: 'RSA-PSS', ...RSA, hash: 'SHA-384' }, true, ['sign', 'verify']);
    const pssJwt = await sign('PS384', pss.privateKey, { name: 'RSA-PSS', saltLength: 48 });
    expect(await verifyJwt(pssJwt, { ...NO_KEY, publicKey: await pem(pss.publicKey) })).toEqual({ status: 'valid' });
  });

  it('ES256 and ES512 with a PEM public key', async () => {
    for (const [alg, namedCurve, hash] of [
      ['ES256', 'P-256', 'SHA-256'],
      ['ES512', 'P-521', 'SHA-512'],
    ] as const) {
      const pair = await subtle.generateKey({ name: 'ECDSA', namedCurve }, true, ['sign', 'verify']);
      const jwt = await sign(alg, pair.privateKey, { name: 'ECDSA', hash });
      expect(await verifyJwt(jwt, { ...NO_KEY, publicKey: await pem(pair.publicKey) }), alg).toEqual({ status: 'valid' });
    }
  });

  it('explains what it cannot check', async () => {
    const ec = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const rsa = await subtle.generateKey({ name: 'RSASSA-PKCS1-v1_5', ...RSA }, true, ['sign', 'verify']);
    const rsJwt = await sign('RS256', rsa.privateKey, 'RSASSA-PKCS1-v1_5');
    expect(await verifyJwt(rsJwt, { ...NO_KEY, publicKey: await pem(ec.publicKey) })).toEqual({ status: 'error', code: 'keyMismatch' });
    expect(await verifyJwt(rsJwt, NO_KEY)).toEqual({ status: 'needKey' });
    const check = (publicKey: string) => verifyJwt(rsJwt, { ...NO_KEY, publicKey });
    expect(await check('-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----')).toMatchObject({ code: 'certificate' });
    expect(await check('-----BEGIN RSA PUBLIC KEY-----\nMIIB\n-----END RSA PUBLIC KEY-----')).toMatchObject({ code: 'pkcs1' });
    expect(await check('-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----')).toMatchObject({ code: 'privateKey' });
    expect(await check('-----BEGIN PUBLIC KEY-----\nMI*B\n-----END PUBLIC KEY-----')).toMatchObject({ code: 'badPem' });
    expect(await check('ssh-rsa AAAAB3NzaC1yc2E')).toMatchObject({ code: 'notPem' });

    expect(await verifyJwt(await sign('none', null, 'HMAC'), NO_KEY)).toEqual({ status: 'unsigned' });
    expect(await verifyJwt(await sign('EdDSA', null, 'HMAC'), NO_KEY)).toMatchObject({ code: 'unsupportedAlg' });
    expect(await verifyJwt(await sign('HS256', null, 'HMAC'), { ...NO_KEY, secret: 's' })).toMatchObject({ code: 'noSignature' });
    const short = { ...(await sign('ES256', ec.privateKey, { name: 'ECDSA', hash: 'SHA-256' })) };
    short.signature = short.signature.slice(0, 60);
    expect(await verifyJwt(short, NO_KEY)).toEqual({ status: 'error', code: 'badSignatureLength', expected: 64, actual: 60 });
    expect(await verifyJwt(rsJwt, { ...NO_KEY, publicKey: await pem(rsa.publicKey) }, null)).toEqual({ status: 'error', code: 'noCrypto' });
  });
});
