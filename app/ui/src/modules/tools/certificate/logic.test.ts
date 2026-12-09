import { describe, expect, it } from 'vitest';
import { base64ToBytes, bytesToBase64, bytesToHex } from '../lib/bytes';
import { readElement } from './asn1';
import {
  CSR_PEM,
  CRL_PEM,
  ED25519_PEM,
  ED25519_TRUSTED_PEM,
  KITCHEN_SINK_PEM,
  LONG_LIVED_PEM,
  PFX_BASE64,
  PKCS7_DER_BASE64,
  PKCS7_PEM,
  PUBLIC_KEY_PEM,
  SPKI,
  UTF8_PEM,
} from './fixtures';
import { derKind, issuers, readDer, readFile, readText, relativeUnit, SOON_MS, toPem, validity, visible, type Entry } from './logic';
import { INTERMEDIATE_PEM, LEAF_PEM, ROOT_PEM, SAMPLE } from './sample';
import { formatIPv6, nameAttribute, readPublicKey, UPN, type Certificate, type Extension } from './x509';

// Every expected value below is what `openssl x509 -noout -text -fingerprint -sha256` (and -sha1, -serial, -subject
// -nameopt RFC2253,-esc_msb, -dateopt iso_8601) printed for the same certificate.

const bytesOf = (base64: string): Uint8Array => {
  const r = base64ToBytes(base64);
  if (!r.ok) throw new Error('bad test data');
  return r.bytes;
};

/** The DER inside a PEM text (its first block). */
const derOf = (pem: string) => bytesOf(pem.replace(/-----[^-]+-----/g, ''));

function certs(entries: Entry[] | null): Certificate[] {
  if (!entries) throw new Error('nothing read');
  return entries.map((e) => {
    if (!e.ok) throw new Error(`not a certificate: ${JSON.stringify(e.error)}`);
    return e.cert;
  });
}

const one = (pem: string): Certificate => {
  const all = certs(readText(pem));
  expect(all).toHaveLength(1);
  return all[0];
};

const ext = <K extends Extension['kind']>(cert: Certificate, kind: K) => cert.extensions.find((e) => e.kind === kind) as Extract<Extension, { kind: K }>;

describe('reading certificates as openssl does', () => {
  it('reads the example leaf: names, dates, key, SANs, usages, URLs, policies, fingerprints', () => {
    const c = one(LEAF_PEM);
    expect(c.version).toBe(3);
    expect(c.serial).toEqual({ hex: '0D:3F:6A:9C:2E:5B:7F:1A:4C:8E:0B:2D:6F:9A:3C:5E:7B:1D:4F:60', decimal: null, negative: false });
    expect(c.signature).toEqual({ oid: '1.2.840.10045.4.3.2', name: 'ecdsa-with-SHA256' });
    expect(c.signatureMismatch).toBe(false);
    expect(c.subject.text).toBe('CN=www.example.com,OU=Web,O=Workdesk Example,L=Hoàn Kiếm,ST=Hà Nội,C=VN');
    expect(c.issuer.text).toBe('CN=Workdesk Example Intermediate CA,O=Workdesk Example,C=VN');
    expect(nameAttribute(c.subject, 'CN')).toBe('www.example.com');
    expect(c.notBefore.toISOString()).toBe('2026-12-01T00:00:00.000Z');
    expect(c.notAfter.toISOString()).toBe('2031-12-01T00:00:00.000Z');
    expect(c.publicKey).toEqual({ type: 'ec', curve: 'P-256', curveOid: '1.2.840.10045.3.1.7', explicit: false, bits: 256 });
    expect(c.selfIssued).toBe(false);
    expect(ext(c, 'subjectAltName')).toMatchObject({
      critical: false,
      names: [
        { type: 'dns', value: 'www.example.com' },
        { type: 'dns', value: 'example.com' },
        { type: 'ip', value: '192.0.2.10' },
        { type: 'ip', value: '2001:db8::10' },
        { type: 'email', value: 'admin@example.com' },
        { type: 'uri', value: 'https://example.com/' },
      ],
    });
    expect(ext(c, 'keyUsage')).toMatchObject({ critical: true, usages: ['digitalSignature'] });
    expect(ext(c, 'extKeyUsage').purposes.map((p) => p.name)).toEqual(['serverAuth', 'clientAuth']);
    expect(ext(c, 'basicConstraints')).toMatchObject({ critical: true, ca: false, pathLen: null });
    expect(ext(c, 'subjectKeyIdentifier').id).toBe('C9:CA:1F:1E:6A:40:57:94:30:1C:79:C5:5B:E0:E4:44:35:C3:AA:E0');
    expect(ext(c, 'authorityKeyIdentifier')).toMatchObject({ id: '29:E6:DC:B9:14:12:08:78:79:6E:61:69:1F:1D:33:95:F9:7D:F6:0E', issuer: [], serial: null });
    expect(ext(c, 'crlDistributionPoints').names).toEqual([{ type: 'uri', value: 'http://crl.example.com/intermediate.crl' }]);
    expect(ext(c, 'authorityInfoAccess').access).toEqual([
      { method: 'ocsp', location: { type: 'uri', value: 'http://ocsp.example.com' } },
      { method: 'caIssuers', location: { type: 'uri', value: 'http://ca.example.com/intermediate.crt' } },
    ]);
    expect(ext(c, 'certificatePolicies').policies).toEqual([
      { oid: '2.23.140.1.2.2', name: 'ov', cps: [] },
      { oid: '1.3.6.1.4.1.55555.1.2', name: null, cps: [] },
    ]);
    expect(c.sha256).toBe('63:67:F5:03:4E:5B:3F:37:50:27:45:AE:2C:BB:40:1C:83:53:7E:61:68:E8:26:E4:1E:8F:3F:01:DD:67:AA:EC');
    expect(c.sha1).toBe('C4:24:65:A1:83:FF:53:47:6B:A6:6B:E9:01:18:E8:56:E9:D3:BA:0A');
  });

  it('reads the intermediate and the RSA root', () => {
    const inter = one(INTERMEDIATE_PEM);
    expect(inter.serial).toEqual({ hex: '10:00', decimal: '4096', negative: false });
    expect(inter.signature.name).toBe('sha256WithRSAEncryption');
    expect(ext(inter, 'basicConstraints')).toMatchObject({ critical: true, ca: true, pathLen: 0 });
    expect(ext(inter, 'keyUsage').usages).toEqual(['digitalSignature', 'keyCertSign', 'cRLSign']);
    expect(ext(inter, 'authorityInfoAccess').access).toEqual([{ method: 'caIssuers', location: { type: 'uri', value: 'http://ca.example.com/root.crt' } }]);
    expect(inter.sha256).toBe('10:B8:99:18:4E:DA:34:88:A5:33:DF:6C:E7:4F:2A:12:9B:B6:1C:03:43:2C:09:0A:1F:50:74:1C:6D:B3:AC:8B');

    const root = one(ROOT_PEM);
    expect(root.serial.hex).toBe('5A:1C:3E:7F:9B:2D:4C:6E:8A:0B:1C:2D:3E:4F:50:61');
    expect(root.publicKey).toEqual({ type: 'rsa', bits: 2048, exponent: '65537', pss: false });
    expect(root.selfIssued).toBe(true);
    expect(root.subject.text).toBe('CN=Workdesk Example Root CA,O=Workdesk Example,C=VN');
    expect(ext(root, 'keyUsage').usages).toEqual(['keyCertSign', 'cRLSign']);
    expect(ext(root, 'subjectKeyIdentifier').id).toBe('7E:79:FD:BB:0B:A2:FC:3F:31:62:DE:E1:CA:48:94:95:3D:71:CE:AC');
    expect(root.notAfter.toISOString()).toBe('2046-01-01T00:00:00.000Z');
    expect(root.sha1).toBe('44:89:2E:12:C5:6E:D1:D1:EA:5D:F2:FE:9A:39:64:48:8A:AE:09:7D');
  });

  it('reads Ed25519, UTF-8 names, RSASSA-PSS and a GeneralizedTime past 2049', () => {
    const ed = one(ED25519_PEM);
    expect(ed.publicKey).toEqual({ type: 'named', name: 'Ed25519' });
    expect(ed.signature).toEqual({ oid: '1.3.101.112', name: 'Ed25519' });
    expect(ed.serial).toEqual({ hex: '01', decimal: '1', negative: false });
    expect(ed.sha256).toBe('D5:A6:66:2A:3D:89:FB:1F:46:3C:6C:CF:DC:D1:05:61:6D:8A:75:E4:6A:6E:EC:35:A5:1A:74:F0:F1:EC:E8:B9');

    const utf8 = one(UTF8_PEM);
    expect(utf8.subject.text).toBe('CN=Nguyễn Văn An 证书测试,O=Công ty Ví dụ,C=VN');
    expect(utf8.publicKey).toMatchObject({ curve: 'P-384', bits: 384 });
    expect(utf8.serial.decimal).toBe('123');
    expect(utf8.notBefore.toISOString()).toBe('2026-11-15T08:30:00.000Z');
    expect(utf8.sha1).toBe('47:D8:AA:B2:25:9F:35:5F:49:5B:C4:AC:23:93:EC:40:39:5C:93:2C');

    const pss = one(LONG_LIVED_PEM);
    expect(pss.signature).toEqual({ oid: '1.2.840.113549.1.1.10', name: 'RSASSA-PSS', hash: 'SHA-384' });
    expect(pss.publicKey).toEqual({ type: 'rsa', bits: 3072, exponent: '65537', pss: false });
    expect(pss.notAfter.toISOString()).toBe('2055-03-01T12:00:00.000Z');
    expect(pss.serial).toEqual({ hex: '2A:2A:2A:2A', decimal: '707406378', negative: false });
    expect(pss.sha256).toBe('E2:59:2B:87:4F:95:15:9D:2B:2D:C3:84:05:D0:53:7B:A2:FD:FD:BB:11:F3:D9:78:0A:B4:69:22:F7:64:F8:19');
  });

  it('reads BMPString names, multi-valued RDNs and every kind of extension', () => {
    const c = one(KITCHEN_SINK_PEM);
    expect(c.subject.text).toBe('CN=Kitchen Sink BMP Ä,UID=sink-01+OU=Tests,O=Workdesk Example,C=VN');
    expect(c.publicKey).toEqual({ type: 'ec', curve: 'secp256k1', curveOid: '1.3.132.0.10', explicit: false, bits: 256 });
    expect(ext(c, 'keyUsage').usages).toEqual(['digitalSignature', 'nonRepudiation', 'keyEncipherment', 'dataEncipherment', 'keyAgreement', 'encipherOnly', 'decipherOnly']);
    expect(ext(c, 'extKeyUsage').purposes).toEqual([
      { oid: '1.3.6.1.5.5.7.3.3', name: 'codeSigning' },
      { oid: '1.3.6.1.5.5.7.3.4', name: 'emailProtection' },
      { oid: '1.3.6.1.5.5.7.3.8', name: 'timeStamping' },
      { oid: '1.3.6.1.5.5.7.3.9', name: 'OCSPSigning' },
      { oid: '1.3.6.1.4.1.311.10.3.12', name: 'msDocumentSigning' },
      { oid: '2.5.29.37.0', name: 'anyExtendedKeyUsage' },
    ]);
    expect(ext(c, 'subjectAltName').names).toEqual([
      { type: 'other', oid: UPN, value: 'user@example.com' },
      { type: 'dirName', value: 'CN=Dir Name,O=Dir Org,C=VN' },
      { type: 'rid', value: '1.2.3.4' },
      { type: 'ip', value: '::1' },
      { type: 'ip', value: '::ffff:192.0.2.1' },
      { type: 'ip', value: '2001:db8::1:0:0:1' },
      { type: 'ip', value: 'fe80::' },
      { type: 'dns', value: '*.example.com' },
    ]);
    expect(ext(c, 'sct')).toMatchObject({ count: 2, critical: false });
    expect(ext(c, 'certificatePolicies').policies.map((p) => p.name)).toEqual(['anyPolicy', 'ev', 'dv', 'iv']);
    const others = c.extensions.filter((e) => e.kind === 'other').map(({ oid, name, critical }) => ({ oid, name, critical }));
    expect(others).toEqual([
      { oid: '2.5.29.30', name: 'nameConstraints', critical: true },
      { oid: '2.5.29.36', name: 'policyConstraints', critical: false },
      { oid: '2.5.29.54', name: 'inhibitAnyPolicy', critical: false },
      { oid: '1.3.6.1.5.5.7.1.24', name: 'tlsFeature', critical: false },
      { oid: '1.2.3.4.5.6.7', name: null, critical: true },
    ]);
    expect(c.sha256).toBe('DD:24:9C:B6:5D:2D:F3:93:D1:D6:F2:18:ED:23:72:EC:08:B1:7E:2C:D8:CB:08:CA:AE:BE:6D:0E:7A:9C:72:B6');
    expect(c.sha1).toBe('74:B5:F6:0F:B3:2F:8F:DE:42:20:B3:17:21:C4:54:E8:F3:44:06:DD');
  });

  it('reads the size and curve of other public keys', () => {
    const key = (b64: string) => {
      const bytes = bytesOf(b64);
      return readPublicKey(readElement(bytes, 0, bytes.length));
    };
    expect(key(SPKI.x25519)).toEqual({ type: 'named', name: 'X25519' });
    expect(key(SPKI.x448)).toEqual({ type: 'named', name: 'X448' });
    expect(key(SPKI.ed448)).toEqual({ type: 'named', name: 'Ed448' });
    expect(key(SPKI.dsa2048)).toEqual({ type: 'dsa', bits: 2048 });
    expect(key(SPKI.brainpoolP384r1)).toMatchObject({ curve: 'brainpoolP384r1', bits: 384 });
    expect(key(SPKI.p521)).toMatchObject({ curve: 'P-521', bits: 521 });
    expect(key(SPKI.explicitP256)).toEqual({ type: 'ec', curve: null, curveOid: null, explicit: true, bits: 256 });
  });

  it('writes IPv6 addresses as RFC 5952 says', () => {
    const v6 = (...groups: number[]) => formatIPv6(Uint8Array.from(groups.flatMap((g) => [g >> 8, g & 255])));
    expect(v6(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0x10)).toBe('2001:db8::10');
    expect(v6(0, 0, 0, 0, 0, 0, 0, 0)).toBe('::');
    expect(v6(0, 0, 0, 0, 0, 0, 0, 1)).toBe('::1');
    // The longest run of zeros, the first of two equally long ones, and never a single zero.
    expect(v6(0x2001, 0, 0, 1, 0, 0, 0, 1)).toBe('2001:0:0:1::1');
    expect(v6(0x2001, 0xdb8, 0, 0, 1, 0, 0, 1)).toBe('2001:db8::1:0:0:1');
    expect(v6(0x2001, 0xdb8, 0, 1, 1, 1, 1, 1)).toBe('2001:db8:0:1:1:1:1:1');
    expect(v6(0x2001, 0xdb8, 0xaaaa, 0xbbbb, 0xcccc, 0xdddd, 0xeeee, 0)).toBe('2001:db8:aaaa:bbbb:cccc:dddd:eeee:0');
    expect(v6(0, 0, 0, 0, 0, 0xffff, 0xc000, 0x0201)).toBe('::ffff:192.0.2.1');
  });
});

describe('what the tool is given', () => {
  it('reads a chain among other text, and says how it links up', () => {
    const entries = readText(SAMPLE)!;
    const chain = certs(entries);
    expect(chain.map((c) => nameAttribute(c.subject, 'CN'))).toEqual(['www.example.com', 'Workdesk Example Intermediate CA', 'Workdesk Example Root CA']);
    expect(entries.map((e) => e.source)).toEqual([
      { block: 1, line: 5 },
      { block: 2, line: 28 },
      { block: 3, line: 50 },
    ]);
    expect(issuers(entries)).toEqual([1, 2, undefined]);
    // Out of order: root first, then leaf, then intermediate.
    expect(issuers(readText(ROOT_PEM + LEAF_PEM + INTERMEDIATE_PEM)!)).toEqual([undefined, 2, 0]);
    // The intermediate missing.
    expect(issuers(readText(LEAF_PEM + ROOT_PEM)!)).toEqual([null, undefined]);
  });

  it('reads DER as base64, as hex and as bytes, several certificates one after another too', () => {
    const leaf = derOf(LEAF_PEM);
    const inter = derOf(INTERMEDIATE_PEM);
    expect(certs(readText(bytesToBase64(leaf)))[0].sha1).toBe('C4:24:65:A1:83:FF:53:47:6B:A6:6B:E9:01:18:E8:56:E9:D3:BA:0A');
    expect(certs(readText(bytesToBase64(leaf).replace(/(.{76})/g, '$1\n')))).toHaveLength(1);
    expect(certs(readText(bytesToHex(leaf).replace(/(..)/g, '$1:')))).toHaveLength(1);
    const both = new Uint8Array([...leaf, ...inter]);
    expect(certs(readFile('chain.der', both)).map((c) => c.serial.decimal)).toEqual([null, '4096']);
    // Zero padding after the last one is ignored; other bytes are named.
    expect(certs(readFile('leaf.der', new Uint8Array([...leaf, 0, 0, 0])))).toHaveLength(1);
    expect(readFile('leaf.der', new Uint8Array([...leaf, 0x41, 0x42]))[1]).toMatchObject({ ok: false, error: { code: 'trailing', at: leaf.length, count: 2 } });
    // A PEM file, and one saved as UTF-16 with a byte-order mark.
    expect(certs(readFile('chain.pem', new TextEncoder().encode(SAMPLE)))).toHaveLength(3);
    const utf16 = new Uint8Array(2 + LEAF_PEM.length * 2);
    utf16.set([0xff, 0xfe]);
    for (let i = 0; i < LEAF_PEM.length; i++) utf16[2 + 2 * i] = LEAF_PEM.charCodeAt(i);
    expect(certs(readFile('leaf.crt', utf16))).toHaveLength(1);
  });

  it('reads a TRUSTED CERTIFICATE without its trust settings', () => {
    const c = one(ED25519_TRUSTED_PEM);
    expect(c.sha256).toBe(one(ED25519_PEM).sha256);
  });

  it('writes the PEM back in lines of 64', () => {
    const pem = toPem(derOf(ROOT_PEM));
    expect(pem).toBe(ROOT_PEM);
    expect(pem.split('\n').every((line) => line.length <= 64)).toBe(true);
  });

  it('refuses what is not a certificate, saying what it is', () => {
    const refused = (entries: Entry[] | null) => entries?.map((e) => (e.ok ? 'certificate' : e.error.code === 'refused' ? e.error.what : e.error.code));
    const fakeKey = (label: string) => `-----BEGIN ${label}-----\nMC4CAQAwBQYDK2VwBCIEIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n-----END ${label}-----\n`;
    for (const label of ['PRIVATE KEY', 'RSA PRIVATE KEY', 'EC PRIVATE KEY', 'ENCRYPTED PRIVATE KEY', 'OPENSSH PRIVATE KEY']) {
      expect(refused(readText(fakeKey(label))), label).toEqual(['privateKey']);
    }
    // The same key as DER, by its structure.
    expect(refused(readFile('key.der', bytesOf('MC4CAQAwBQYDK2VwBCIEIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA')))).toEqual(['privateKey']);
    expect(refused(readText(CSR_PEM))).toEqual(['csr']);
    expect(refused(readText(bytesToBase64(derOf(CSR_PEM))))).toEqual(['csr']);
    expect(refused(readText(PKCS7_PEM))).toEqual(['pkcs7']);
    expect(refused(readFile('chain.p7b', bytesOf(PKCS7_DER_BASE64)))).toEqual(['pkcs7']);
    expect(refused(readFile('identity.pfx', new Uint8Array([1, 2, 3])))).toEqual(['pfx']);
    expect(refused(readFile('download.bin', bytesOf(PFX_BASE64)))).toEqual(['pfx']);
    expect(refused(readText(CRL_PEM))).toEqual(['crl']);
    expect(refused(readText(PUBLIC_KEY_PEM))).toEqual(['publicKey']);
    expect(refused(readText(bytesToBase64(derOf(PUBLIC_KEY_PEM))))).toEqual(['publicKey']);
    expect(refused(readText('ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGm1 me@host'))).toEqual(['publicKey']);
    expect(readText('-----BEGIN FOO BAR-----\nAAAA\n-----END FOO BAR-----')).toMatchObject([{ ok: false, error: { code: 'refused', what: 'otherPem', label: 'FOO BAR' } }]);
    expect(derKind(derOf(LEAF_PEM))).toBe('certificate');
    // Among certificates, a key is one refused card and the certificates are still read.
    expect(refused(readText(LEAF_PEM + fakeKey('PRIVATE KEY') + ROOT_PEM))).toEqual(['certificate', 'privateKey', 'certificate']);
  });

  it('says where a PEM block or base64 is broken', () => {
    const broken = LEAF_PEM.replace('UzELMAkG', 'UzEL!AkG');
    expect(readText(`some text\n${broken}`)).toEqual([{ ok: false, error: { code: 'badChar', index: `some text\n${broken}`.indexOf('!'), char: '!' }, source: { block: 1, line: 2 } }]);
    expect(readText(LEAF_PEM.replace('-----END CERTIFICATE-----', ''))).toMatchObject([{ ok: false, error: { code: 'noEnd', label: 'CERTIFICATE' } }]);
    expect(readText('-----BEGIN CERTIFICATE-----\n-----END CERTIFICATE-----')).toMatchObject([{ ok: false, error: { code: 'empty' } }]);
    expect(readText('MIIDhDCCAymgAwIBAgIUDT9q!nC5bfx')).toMatchObject([{ ok: false, error: { code: 'badChar', index: 24, char: '!' } }]);
    expect(readText('Certificate:\n    Data:\n        Version: 3 (0x2)')).toMatchObject([{ ok: false, error: { code: 'notFound' } }]);
    expect(readText('aGVsbG8gd29ybGQsIGhlbGxvIQ==')).toMatchObject([{ ok: false, error: { code: 'notDer', first: 0x68 } }]);
    expect(readText('  \n ')).toBeNull();
  });
});

describe('damaged certificates', () => {
  const leaf = derOf(LEAF_PEM);
  const damaged = (bytes: Uint8Array) => readDer(bytes)[0];

  it('says what is wrong, where, and in which field', () => {
    expect(damaged(leaf.slice(0, 500))).toMatchObject({ ok: false, error: { code: 'damaged', problem: { code: 'truncated', at: 0, need: 904, have: 500 }, field: null } });
    // notAfter (at byte 149) said to be 14 bytes long: one more than the validity holds.
    const longer = leaf.slice();
    longer[150] = 14;
    expect(damaged(longer)).toMatchObject({ ok: false, error: { code: 'damaged', problem: { code: 'overrun', at: 149, need: 16, have: 15 }, field: 'validity' } });
    // An indefinite length (BER) for the whole certificate.
    const indefinite = leaf.slice();
    indefinite[1] = 0x80;
    expect(damaged(indefinite)).toMatchObject({ ok: false, error: { code: 'damaged', problem: { code: 'indefinite', at: 1 } } });
    // Month 13 in notBefore.
    const month = leaf.slice();
    month[139] = 0x33;
    expect(damaged(month)).toMatchObject({ ok: false, error: { code: 'damaged', problem: { code: 'badTime', at: 134, text: '261301000000Z' }, field: 'validity' } });
  });

  it('never throws, whatever byte is changed or wherever the data stops', () => {
    for (let i = 0; i < leaf.length; i++) {
      for (const value of [0x00, 0x80, 0xff, leaf[i] ^ 0x01]) {
        const bytes = leaf.slice();
        bytes[i] = value;
        expect(() => readDer(bytes)).not.toThrow();
      }
      expect(readDer(leaf.slice(0, i))[0].ok).toBe(false);
    }
  });

  it('shows an extension it can’t read as such, with the rest of the certificate', () => {
    // The SAN's GeneralNames SEQUENCE (30 5F) turned into a SET (31 5F).
    const at = bytesToHex(leaf).indexOf('305f820f') / 2;
    const bytes = leaf.slice();
    bytes[at] = 0x31;
    const entry = readDer(bytes)[0];
    expect(entry.ok).toBe(true);
    if (!entry.ok) return;
    expect(ext(entry.cert, 'unreadable')).toMatchObject({ name: 'subjectAltName', problem: { code: 'unexpected', at, expected: 'GeneralNames', found: 'SET' } });
    expect(ext(entry.cert, 'keyUsage').usages).toEqual(['digitalSignature']);
  });
});

describe('validity', () => {
  const from = new Date('2026-01-01T00:00:00Z');
  const to = new Date('2026-12-31T00:00:00Z');
  const at = (ms: number) => validity(from, to, ms);

  it('expires soon from 30 days before the end, and is valid through its last second', () => {
    expect(at(from.getTime() - 1)).toEqual({ status: 'notYet', ms: 1 });
    expect(at(from.getTime()).status).toBe('valid');
    expect(at(to.getTime() - SOON_MS - 1)).toEqual({ status: 'valid', ms: SOON_MS + 1 });
    expect(at(to.getTime() - SOON_MS)).toEqual({ status: 'expiring', ms: SOON_MS });
    expect(at(to.getTime())).toEqual({ status: 'expiring', ms: 0 });
    expect(at(to.getTime() + 1)).toEqual({ status: 'expired', ms: -1 });
  });

  it('says how long in the unit that reads best', () => {
    const day = 86_400_000;
    expect(relativeUnit(30 * day)).toEqual([30, 'day']);
    expect(relativeUnit(-3 * 3_600_000)).toEqual([-3, 'hour']);
    expect(relativeUnit(90 * day)).toEqual([3, 'month']);
    expect(relativeUnit(5 * 365.25 * day)).toEqual([5, 'year']);
  });
});

it('makes invisible characters in a name visible', () => {
  expect(visible('evil\u202Egnp.exe')).toBe('evil\\u202Egnp.exe');
  expect(visible('a\u0000b\u200Bc')).toBe('a\\u0000b\\u200Bc');
  expect(visible('Nguyễn 证书')).toBe('Nguyễn 证书');
});
