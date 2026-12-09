// An X.509 certificate read from its DER (RFC 5280): who it names, who issued it, when it is valid, its key, its
// extensions and its fingerprints. Only read and shown: no signature is checked. The structure must be right (a
// damaged certificate is a DerError with where it broke); an extension whose value can't be read is shown as such,
// with the rest of the certificate.
import { sha1 } from '@noble/hashes/legacy.js';
import { sha256 } from '@noble/hashes/sha2.js';
import {
  BIT_STRING,
  BOOLEAN,
  bigIntOf,
  bitLength,
  bitSet,
  bitStringOf,
  booleanOf,
  contentOf,
  ctx,
  Cursor,
  DerError,
  encodingOf,
  expectKind,
  INTEGER,
  integerBytes,
  integerOf,
  isKind,
  isString,
  isTime,
  kindName,
  OCTET_STRING,
  OID,
  oidOf,
  octetsOf,
  readElement,
  readOnly,
  sequence,
  SEQUENCE,
  SET,
  stringOf,
  timeOf,
  type Der,
  type DerProblem,
} from './asn1';

export interface NameAttribute {
  oid: string;
  /** OpenSSL's short name ("CN", "O", "emailAddress"), or the dotted OID when it has none. */
  name: string;
  value: string;
  /** The value is not a string but "#" and the hex of its DER, as RFC 4514 writes such values. */
  hex?: true;
}

export interface Name {
  /** The RDNs in the order the certificate has them (usually country first), each one or more attributes. */
  rdns: NameAttribute[][];
  /** RFC 4514 form, most specific first ("CN=www.example.com,O=Example,C=VN"), as `openssl -nameopt RFC2253`. */
  text: string;
  der: Uint8Array;
}

export type PublicKey =
  | { type: 'rsa'; bits: number; exponent: string; pss: boolean }
  /** `curve`: its usual name, or null for an unknown or explicitly given curve (then `curveOid` / `explicit`). */
  | { type: 'ec'; curve: string | null; curveOid: string | null; explicit: boolean; bits: number | null }
  | { type: 'dsa'; bits: number | null }
  /** A key named by its algorithm alone (Ed25519, X448, ML-DSA-65…). */
  | { type: 'named'; name: string }
  | { type: 'other'; oid: string };

export type GeneralName =
  | { type: 'dns' | 'email' | 'uri' | 'ip' | 'dirName' | 'rid'; value: string }
  /** otherName: its type OID, and its value when it is text (a Microsoft UPN). */
  | { type: 'other'; oid: string; value: string | null }
  | { type: 'x400' | 'edi' };

export type KeyUsage =
  | 'digitalSignature'
  | 'nonRepudiation'
  | 'keyEncipherment'
  | 'dataEncipherment'
  | 'keyAgreement'
  | 'keyCertSign'
  | 'cRLSign'
  | 'encipherOnly'
  | 'decipherOnly';

export const KEY_USAGES: readonly KeyUsage[] = [
  'digitalSignature',
  'nonRepudiation',
  'keyEncipherment',
  'dataEncipherment',
  'keyAgreement',
  'keyCertSign',
  'cRLSign',
  'encipherOnly',
  'decipherOnly',
];

/** An OID and its usual name, when it has one. */
export interface Named {
  oid: string;
  name: string | null;
}

export interface Policy extends Named {
  /** Where the CA's practice statement is (CPS qualifiers). */
  cps: string[];
}

export interface AccessDescription {
  /** `ocsp` and `caIssuers` are the two that matter; any other method is its OID. */
  method: 'ocsp' | 'caIssuers' | string;
  location: GeneralName;
}

export type ExtensionValue =
  | { kind: 'subjectAltName'; names: GeneralName[] }
  | { kind: 'issuerAltName'; names: GeneralName[] }
  | { kind: 'keyUsage'; usages: KeyUsage[] }
  | { kind: 'extKeyUsage'; purposes: Named[] }
  | { kind: 'basicConstraints'; ca: boolean; pathLen: number | null }
  | { kind: 'subjectKeyIdentifier'; id: string }
  | { kind: 'authorityKeyIdentifier'; id: string | null; issuer: GeneralName[]; serial: string | null }
  | { kind: 'crlDistributionPoints'; names: GeneralName[] }
  | { kind: 'authorityInfoAccess'; access: AccessDescription[] }
  | { kind: 'certificatePolicies'; policies: Policy[] }
  /** Signed certificate timestamps (Certificate Transparency): how many, or null when the list can't be counted. */
  | { kind: 'sct'; count: number | null }
  /** Any other extension: present, not read. */
  | { kind: 'other' }
  /** One of the above whose value is damaged. */
  | { kind: 'unreadable'; problem: DerProblem };

export type Extension = ExtensionValue & {
  oid: string;
  /** The extension's ASN.1 name ("nameConstraints"), or null when unknown. */
  name: string | null;
  critical: boolean;
};

export interface Certificate {
  der: Uint8Array;
  /** 1, 2 or 3. */
  version: number;
  serial: {
    /** Upper-case hex pairs separated by colons ("0D:3F:6A"): the number, without the sign byte, as OpenSSL shows it. */
    hex: string;
    /** In decimal when it fits in 64 bits (OpenSSL shows those that way too); null for longer ones. */
    decimal: string | null;
    negative: boolean;
  };
  signature: Named & { hash?: string };
  /** The algorithm inside the signed part differs from the one outside it: the certificate contradicts itself. */
  signatureMismatch: boolean;
  issuer: Name;
  subject: Name;
  notBefore: Date;
  notAfter: Date;
  publicKey: PublicKey;
  extensions: Extension[];
  sha1: string;
  sha256: string;
  /** Issuer and subject are the same name: a self-signed (root) certificate, or at least a self-issued one. */
  selfIssued: boolean;
}

/** A certificate read (and where its DER ends), or what is wrong with it: the problem, and the field it is in. */
export type CertParse = { ok: true; cert: Certificate; end: number } | { ok: false; problem: DerProblem; field: string | null };

// ---- OID tables ----

const ATTRIBUTES: Record<string, string> = {
  '2.5.4.3': 'CN',
  '2.5.4.4': 'SN',
  '2.5.4.5': 'serialNumber',
  '2.5.4.6': 'C',
  '2.5.4.7': 'L',
  '2.5.4.8': 'ST',
  '2.5.4.9': 'street',
  '2.5.4.10': 'O',
  '2.5.4.11': 'OU',
  '2.5.4.12': 'title',
  '2.5.4.13': 'description',
  '2.5.4.15': 'businessCategory',
  '2.5.4.17': 'postalCode',
  '2.5.4.42': 'GN',
  '2.5.4.43': 'initials',
  '2.5.4.44': 'generationQualifier',
  '2.5.4.46': 'dnQualifier',
  '2.5.4.65': 'pseudonym',
  '2.5.4.97': 'organizationIdentifier',
  '1.2.840.113549.1.9.1': 'emailAddress',
  '0.9.2342.19200300.100.1.1': 'UID',
  '0.9.2342.19200300.100.1.25': 'DC',
  '1.3.6.1.4.1.311.60.2.1.1': 'jurisdictionL',
  '1.3.6.1.4.1.311.60.2.1.2': 'jurisdictionST',
  '1.3.6.1.4.1.311.60.2.1.3': 'jurisdictionC',
};

const SIGNATURES: Record<string, string> = {
  '1.2.840.113549.1.1.2': 'md2WithRSAEncryption',
  '1.2.840.113549.1.1.4': 'md5WithRSAEncryption',
  '1.2.840.113549.1.1.5': 'sha1WithRSAEncryption',
  '1.2.840.113549.1.1.14': 'sha224WithRSAEncryption',
  '1.2.840.113549.1.1.11': 'sha256WithRSAEncryption',
  '1.2.840.113549.1.1.12': 'sha384WithRSAEncryption',
  '1.2.840.113549.1.1.13': 'sha512WithRSAEncryption',
  '1.2.840.113549.1.1.10': 'RSASSA-PSS',
  '1.2.840.10045.4.1': 'ecdsa-with-SHA1',
  '1.2.840.10045.4.3.1': 'ecdsa-with-SHA224',
  '1.2.840.10045.4.3.2': 'ecdsa-with-SHA256',
  '1.2.840.10045.4.3.3': 'ecdsa-with-SHA384',
  '1.2.840.10045.4.3.4': 'ecdsa-with-SHA512',
  '1.3.101.112': 'Ed25519',
  '1.3.101.113': 'Ed448',
  '1.2.840.10040.4.3': 'dsa-with-SHA1',
  '2.16.840.1.101.3.4.3.1': 'dsa-with-SHA224',
  '2.16.840.1.101.3.4.3.2': 'dsa-with-SHA256',
  '2.16.840.1.101.3.4.3.17': 'ML-DSA-44',
  '2.16.840.1.101.3.4.3.18': 'ML-DSA-65',
  '2.16.840.1.101.3.4.3.19': 'ML-DSA-87',
  '1.2.156.10197.1.501': 'SM2-with-SM3',
};

/** Signature algorithms whose hash can be forged (a certificate signed with one is not to be trusted). */
const WEAK_SIGNATURES = new Set(['1.2.840.113549.1.1.2', '1.2.840.113549.1.1.4', '1.2.840.113549.1.1.5', '1.2.840.10045.4.1', '1.2.840.10040.4.3']);
export const isWeakSignature = (oid: string): boolean => WEAK_SIGNATURES.has(oid);

const HASHES: Record<string, string> = {
  '1.3.14.3.2.26': 'SHA-1',
  '2.16.840.1.101.3.4.2.4': 'SHA-224',
  '2.16.840.1.101.3.4.2.1': 'SHA-256',
  '2.16.840.1.101.3.4.2.2': 'SHA-384',
  '2.16.840.1.101.3.4.2.3': 'SHA-512',
};

const RSA = '1.2.840.113549.1.1.1';
const RSA_PSS = '1.2.840.113549.1.1.10';
const EC = '1.2.840.10045.2.1';
const DSA = '1.2.840.10040.4.1';

const NAMED_KEYS: Record<string, string> = {
  '1.3.101.110': 'X25519',
  '1.3.101.111': 'X448',
  '1.3.101.112': 'Ed25519',
  '1.3.101.113': 'Ed448',
  '2.16.840.1.101.3.4.3.17': 'ML-DSA-44',
  '2.16.840.1.101.3.4.3.18': 'ML-DSA-65',
  '2.16.840.1.101.3.4.3.19': 'ML-DSA-87',
  '2.16.840.1.101.3.4.4.1': 'ML-KEM-512',
  '2.16.840.1.101.3.4.4.2': 'ML-KEM-768',
  '2.16.840.1.101.3.4.4.3': 'ML-KEM-1024',
};

/** Named curves: name and size in bits. */
const CURVES: Record<string, [string, number]> = {
  '1.2.840.10045.3.1.7': ['P-256', 256],
  '1.3.132.0.34': ['P-384', 384],
  '1.3.132.0.35': ['P-521', 521],
  '1.3.132.0.33': ['P-224', 224],
  '1.2.840.10045.3.1.1': ['P-192', 192],
  '1.3.132.0.10': ['secp256k1', 256],
  '1.3.36.3.3.2.8.1.1.1': ['brainpoolP160r1', 160],
  '1.3.36.3.3.2.8.1.1.3': ['brainpoolP192r1', 192],
  '1.3.36.3.3.2.8.1.1.5': ['brainpoolP224r1', 224],
  '1.3.36.3.3.2.8.1.1.7': ['brainpoolP256r1', 256],
  '1.3.36.3.3.2.8.1.1.9': ['brainpoolP320r1', 320],
  '1.3.36.3.3.2.8.1.1.11': ['brainpoolP384r1', 384],
  '1.3.36.3.3.2.8.1.1.13': ['brainpoolP512r1', 512],
  '1.2.156.10197.1.301': ['SM2', 256],
};

const EXTENSIONS: Record<string, string> = {
  '2.5.29.9': 'subjectDirectoryAttributes',
  '2.5.29.14': 'subjectKeyIdentifier',
  '2.5.29.15': 'keyUsage',
  '2.5.29.16': 'privateKeyUsagePeriod',
  '2.5.29.17': 'subjectAltName',
  '2.5.29.18': 'issuerAltName',
  '2.5.29.19': 'basicConstraints',
  '2.5.29.30': 'nameConstraints',
  '2.5.29.31': 'cRLDistributionPoints',
  '2.5.29.32': 'certificatePolicies',
  '2.5.29.33': 'policyMappings',
  '2.5.29.35': 'authorityKeyIdentifier',
  '2.5.29.36': 'policyConstraints',
  '2.5.29.37': 'extKeyUsage',
  '2.5.29.46': 'freshestCRL',
  '2.5.29.54': 'inhibitAnyPolicy',
  '1.3.6.1.5.5.7.1.1': 'authorityInfoAccess',
  '1.3.6.1.5.5.7.1.3': 'qcStatements',
  '1.3.6.1.5.5.7.1.11': 'subjectInfoAccess',
  '1.3.6.1.5.5.7.1.24': 'tlsFeature',
  '1.3.6.1.5.5.7.48.1.5': 'ocspNoCheck',
  '1.3.6.1.4.1.11129.2.4.2': 'signedCertificateTimestampList',
  '1.3.6.1.4.1.11129.2.4.3': 'precertificatePoison',
  '2.16.840.1.113730.1.1': 'netscapeCertType',
  '2.16.840.1.113730.1.13': 'netscapeComment',
  '1.3.6.1.4.1.311.20.2': 'certificateTemplateName',
  '1.3.6.1.4.1.311.21.1': 'caVersion',
  '1.3.6.1.4.1.311.21.7': 'certificateTemplate',
  '1.3.6.1.4.1.311.21.10': 'applicationPolicies',
};

const PURPOSES: Record<string, string> = {
  '1.3.6.1.5.5.7.3.1': 'serverAuth',
  '1.3.6.1.5.5.7.3.2': 'clientAuth',
  '1.3.6.1.5.5.7.3.3': 'codeSigning',
  '1.3.6.1.5.5.7.3.4': 'emailProtection',
  '1.3.6.1.5.5.7.3.5': 'ipsecEndSystem',
  '1.3.6.1.5.5.7.3.6': 'ipsecTunnel',
  '1.3.6.1.5.5.7.3.7': 'ipsecUser',
  '1.3.6.1.5.5.7.3.8': 'timeStamping',
  '1.3.6.1.5.5.7.3.9': 'OCSPSigning',
  '1.3.6.1.5.5.7.3.17': 'ipsecIKE',
  '2.5.29.37.0': 'anyExtendedKeyUsage',
  '1.3.6.1.4.1.311.20.2.2': 'msSmartcardLogin',
  '1.3.6.1.4.1.311.10.3.12': 'msDocumentSigning',
  '1.3.6.1.4.1.311.10.3.4': 'msEFS',
  '1.3.6.1.5.2.3.5': 'pkInitKDC',
};

/** CA/Browser Forum policy OIDs and anyPolicy; the view has words for them. */
export const POLICIES: Record<string, string> = {
  '2.5.29.32.0': 'anyPolicy',
  '2.23.140.1.1': 'ev',
  '2.23.140.1.2.1': 'dv',
  '2.23.140.1.2.2': 'ov',
  '2.23.140.1.2.3': 'iv',
};

const OCSP = '1.3.6.1.5.5.7.48.1';
const CA_ISSUERS = '1.3.6.1.5.5.7.48.2';
const CPS = '1.3.6.1.5.5.7.2.1';
/** A Microsoft user principal name, the otherName worth showing. */
export const UPN = '1.3.6.1.4.1.311.20.2.3';

// ---- Formatting ----

/** Bytes as upper-case hex pairs joined by colons ("0D:3F:6A"), as OpenSSL prints serials, key ids and fingerprints. */
export const colonHex = (bytes: Uint8Array): string => Array.from(bytes, (b) => b.toString(16).padStart(2, '0').toUpperCase()).join(':');

/** An IPv6 address as RFC 5952 writes it: lower case, no leading zeros, the longest run of zero groups as `::`. */
export function formatIPv6(bytes: Uint8Array): string {
  const groups: number[] = [];
  for (let i = 0; i < 16; i += 2) groups.push((bytes[i] << 8) | bytes[i + 1]);
  // An IPv4-mapped address keeps its IPv4 part dotted (RFC 5952 section 5).
  if (groups.slice(0, 5).every((g) => g === 0) && groups[5] === 0xffff) return `::ffff:${Array.from(bytes.subarray(12)).join('.')}`;
  let best = -1;
  let bestLength = 1;
  for (let i = 0; i < 8; ) {
    if (groups[i] !== 0) {
      i++;
      continue;
    }
    let j = i;
    while (j < 8 && groups[j] === 0) j++;
    // Only a run of two or more, and the first of equally long ones.
    if (j - i > bestLength) {
      best = i;
      bestLength = j - i;
    }
    i = j;
  }
  const hex = groups.map((g) => g.toString(16));
  if (best < 0) return hex.join(':');
  return `${hex.slice(0, best).join(':')}::${hex.slice(best + bestLength).join(':')}`;
}

/** An iPAddress general name: IPv4 dotted, IPv6 per RFC 5952; with a mask (name constraints) as address/mask. */
export function formatIp(bytes: Uint8Array): string {
  if (bytes.length === 4) return Array.from(bytes).join('.');
  if (bytes.length === 16) return formatIPv6(bytes);
  if (bytes.length === 8) return `${formatIp(bytes.subarray(0, 4))}/${formatIp(bytes.subarray(4))}`;
  if (bytes.length === 32) return `${formatIp(bytes.subarray(0, 16))}/${formatIp(bytes.subarray(16))}`;
  return colonHex(bytes);
}

/** A value as RFC 4514 writes it in a name: , + " \ < > ; escaped, a leading # or space and a trailing space too. */
function escapeValue(value: string): string {
  let out = value.replace(/[\\"+,;<>]/g, (c) => `\\${c}`);
  // eslint-disable-next-line no-control-regex
  out = out.replace(/[\u0000-\u001f\u007f]/g, (c) => `\\${c.charCodeAt(0).toString(16).padStart(2, '0').toUpperCase()}`);
  if (out.startsWith('#') || out.startsWith(' ')) out = `\\${out}`;
  if (out.length > 1 && out.endsWith(' ')) out = `${out.slice(0, -1)}\\ `;
  return out;
}

/** RFC 4514: the RDNs last first, and (as OpenSSL prints them) the attributes of a multi-valued one too. */
export function nameText(rdns: NameAttribute[][]): string {
  return rdns
    .slice()
    .reverse()
    .map((rdn) =>
      rdn
        .slice()
        .reverse()
        .map((a) => `${a.name}=${a.hex ? a.value : escapeValue(a.value)}`)
        .join('+'),
    )
    .join(',');
}

/** The most specific value of attribute `name` in a name (the last one), if it has one. */
export function nameAttribute(name: Name, short: string): string | null {
  for (let i = name.rdns.length - 1; i >= 0; i--) {
    const found = name.rdns[i].find((a) => a.name === short);
    if (found) return found.value;
  }
  return null;
}

// ---- Reading ----

/** Runs `read`, naming `field` as where a DerError it throws happened (unless a deeper field was named already). */
function within<T>(field: string, read: () => T): T {
  try {
    return read();
  } catch (e) {
    if (e instanceof DerError && e.field === null) e.field = field;
    throw e;
  }
}

function algorithm(d: Der): { oid: string; params: Der | undefined } {
  const s = sequence(d, 'AlgorithmIdentifier');
  const oid = oidOf(s.next(OID));
  const params = s.more ? s.any('parameters') : undefined;
  s.done();
  return { oid, params };
}

/** RSASSA-PSS parameters: the hash ([0], SHA-1 when absent). Unreadable parameters just leave the hash unsaid. */
function pssHash(params: Der | undefined): string | undefined {
  if (!params || !isKind(params, SEQUENCE)) return params ? undefined : 'SHA-1';
  try {
    const s = new Cursor(params);
    const hash = s.optional(ctx(0, true));
    if (!hash) return 'SHA-1';
    const inner = readOnly(hash.buf, hash.content, hash.end, hash.depth + 1);
    const oid = algorithm(inner).oid;
    return HASHES[oid] ?? oid;
  } catch (e) {
    if (e instanceof DerError) return undefined;
    throw e;
  }
}

function signatureAlgorithm(d: Der): Named & { hash?: string } {
  const { oid, params } = algorithm(d);
  const name = SIGNATURES[oid] ?? null;
  return oid === RSA_PSS ? { oid, name, hash: pssHash(params) } : { oid, name };
}

function attributeValue(d: Der): { value: string; hex?: true } {
  if (isString(d)) return { value: stringOf(d) };
  // Not a string: as RFC 4514 writes such a value, # and the hex of its DER.
  return { value: `#${Array.from(encodingOf(d), (b) => b.toString(16).padStart(2, '0')).join('')}`, hex: true };
}

export function readName(d: Der): Name {
  const rdns: NameAttribute[][] = [];
  for (const rdn of sequence(d, 'Name').items) {
    const set = sequence(rdn, 'RelativeDistinguishedName (SET)', SET);
    if (set.items.length === 0) throw new DerError({ code: 'missing', at: rdn.end, expected: 'AttributeTypeAndValue' });
    rdns.push(
      set.items.map((atv) => {
        const s = sequence(atv, 'AttributeTypeAndValue');
        const oid = oidOf(s.next(OID));
        const value = attributeValue(s.any('attribute value'));
        s.done();
        return { oid, name: ATTRIBUTES[oid] ?? oid, ...value };
      }),
    );
  }
  return { rdns, text: nameText(rdns), der: encodingOf(d) };
}

function rsaKey(bits: { bytes: Uint8Array; start: number }, d: Der, pss: boolean): PublicKey {
  const key = sequence(readOnly(d.buf, bits.start, d.end, d.depth + 1), 'RSAPublicKey');
  const modulus = integerBytes(key.next(INTEGER));
  const exponent = integerOf(key.next(INTEGER));
  key.done();
  return { type: 'rsa', bits: bitLength(modulus), exponent: exponent.toString(), pss };
}

/** The size of an EC key from its point (04‖X‖Y uncompressed, 02/03‖X compressed), when the curve is not known. */
function pointBits(point: Uint8Array): number | null {
  if (point[0] === 4 && point.length > 1 && (point.length - 1) % 2 === 0) return ((point.length - 1) / 2) * 8;
  if ((point[0] === 2 || point[0] === 3) && point.length > 1) return (point.length - 1) * 8;
  return null;
}

/** Explicit EC parameters: the size of the field's prime (ECParameters → fieldID → prime). */
function explicitCurveBits(params: Der): number | null {
  try {
    const s = new Cursor(params);
    s.next(INTEGER, 'version');
    const field = sequence(s.next(SEQUENCE, 'FieldID'));
    field.next(OID);
    return bitLength(integerBytes(field.next(INTEGER, 'prime')));
  } catch (e) {
    if (e instanceof DerError) return null;
    throw e;
  }
}

export function readPublicKey(d: Der): PublicKey {
  const s = sequence(d, 'SubjectPublicKeyInfo');
  const { oid, params } = algorithm(s.next(SEQUENCE, 'AlgorithmIdentifier'));
  const bitString = s.next(BIT_STRING);
  s.done();
  const bits = bitStringOf(bitString);
  if (oid === RSA || oid === RSA_PSS) return rsaKey(bits, bitString, oid === RSA_PSS);
  if (oid === EC) {
    if (params && isKind(params, OID)) {
      const curveOid = oidOf(params);
      const known = CURVES[curveOid];
      return { type: 'ec', curve: known?.[0] ?? null, curveOid, explicit: false, bits: known?.[1] ?? pointBits(bits.bytes) };
    }
    if (params && isKind(params, SEQUENCE)) return { type: 'ec', curve: null, curveOid: null, explicit: true, bits: explicitCurveBits(params) ?? pointBits(bits.bytes) };
    return { type: 'ec', curve: null, curveOid: null, explicit: false, bits: pointBits(bits.bytes) };
  }
  if (oid === DSA) {
    if (!params || !isKind(params, SEQUENCE)) return { type: 'dsa', bits: null };
    const p = new Cursor(params);
    return { type: 'dsa', bits: bitLength(integerBytes(p.next(INTEGER, 'p'))) };
  }
  if (NAMED_KEYS[oid]) return { type: 'named', name: NAMED_KEYS[oid] };
  return { type: 'other', oid };
}

const ascii = (d: Der) => stringOf(d, 22);

export function readGeneralName(d: Der): GeneralName {
  if (d.cls !== 'context') throw new DerError({ code: 'unexpected', at: d.start, expected: 'GeneralName', found: kindName(d) });
  const inner = () => readOnly(d.buf, d.content, d.end, d.depth + 1);
  switch (d.tag) {
    case 0: {
      if (!d.constructed) break;
      const s = new Cursor(d);
      const oid = oidOf(s.next(OID, 'type-id'));
      const wrapped = s.next(ctx(0, true), 'value [0]');
      s.done();
      const value = readOnly(wrapped.buf, wrapped.content, wrapped.end, wrapped.depth + 1);
      return { type: 'other', oid, value: isString(value) ? stringOf(value) : null };
    }
    case 1:
    case 2:
    case 6:
      if (d.constructed) break;
      return { type: d.tag === 1 ? 'email' : d.tag === 2 ? 'dns' : 'uri', value: ascii(d) };
    case 3:
      return { type: 'x400' };
    case 4:
      if (!d.constructed) break;
      return { type: 'dirName', value: readName(inner()).text };
    case 5:
      return { type: 'edi' };
    case 7:
      if (d.constructed) break;
      return { type: 'ip', value: formatIp(contentOf(d)) };
    case 8:
      if (d.constructed) break;
      return { type: 'rid', value: oidOf(d) };
  }
  throw new DerError({ code: 'unexpected', at: d.start, expected: 'GeneralName', found: kindName(d) });
}

const generalNames = (d: Der): GeneralName[] => sequence(d, 'GeneralNames').items.map(readGeneralName);

function readSctCount(octets: Uint8Array): number | null {
  // A TLS-encoded list (RFC 6962): a two-byte total length, then each SCT as a two-byte length and its bytes.
  if (octets.length < 2 || ((octets[0] << 8) | octets[1]) !== octets.length - 2) return null;
  let count = 0;
  for (let at = 2; at < octets.length; count++) {
    if (at + 2 > octets.length) return null;
    at += 2 + ((octets[at] << 8) | octets[at + 1]);
    if (at > octets.length) return null;
  }
  return count;
}

/** An extension's value (the DER inside its OCTET STRING), read by what the extension is. */
function readExtensionValue(oid: string, value: Der): ExtensionValue {
  const name = EXTENSIONS[oid];
  switch (name) {
    case 'subjectAltName':
      return { kind: 'subjectAltName', names: generalNames(value) };
    case 'issuerAltName':
      return { kind: 'issuerAltName', names: generalNames(value) };
    case 'keyUsage': {
      const { bytes } = bitStringOf(expectKind(value, BIT_STRING));
      return { kind: 'keyUsage', usages: KEY_USAGES.filter((_, i) => bitSet(bytes, i)) };
    }
    case 'extKeyUsage':
      return {
        kind: 'extKeyUsage',
        purposes: sequence(value, 'ExtKeyUsageSyntax').items.map((d) => {
          const purpose = oidOf(expectKind(d, OID));
          return { oid: purpose, name: PURPOSES[purpose] ?? null };
        }),
      };
    case 'basicConstraints': {
      const s = sequence(value, 'BasicConstraints');
      const ca = s.optional(BOOLEAN);
      const pathLen = s.optional(INTEGER);
      s.done();
      return { kind: 'basicConstraints', ca: ca ? booleanOf(ca) : false, pathLen: pathLen ? Number(integerOf(pathLen)) : null };
    }
    case 'subjectKeyIdentifier':
      return { kind: 'subjectKeyIdentifier', id: colonHex(octetsOf(expectKind(value, OCTET_STRING))) };
    case 'authorityKeyIdentifier': {
      const s = sequence(value, 'AuthorityKeyIdentifier');
      const id = s.optional(ctx(0, false));
      const issuer = s.optional(ctx(1, true));
      const serial = s.optional(ctx(2, false));
      s.done();
      return {
        kind: 'authorityKeyIdentifier',
        id: id ? colonHex(contentOf(id)) : null,
        issuer: issuer ? new Cursor(issuer).items.map(readGeneralName) : [],
        serial: serial ? colonHex(integerBytes(serial)) : null,
      };
    }
    case 'cRLDistributionPoints': {
      const names: GeneralName[] = [];
      for (const point of sequence(value, 'CRLDistributionPoints').items) {
        const s = sequence(point, 'DistributionPoint');
        const where = s.optional(ctx(0, true));
        if (!where) continue;
        // DistributionPointName is a CHOICE, so [0] is explicit: inside it, fullName [0] holds the general names.
        const full = readOnly(where.buf, where.content, where.end, where.depth + 1);
        if (isKind(full, ctx(0, true))) names.push(...new Cursor(full).items.map(readGeneralName));
      }
      return { kind: 'crlDistributionPoints', names };
    }
    case 'authorityInfoAccess':
      return {
        kind: 'authorityInfoAccess',
        access: sequence(value, 'AuthorityInfoAccessSyntax').items.map((d) => {
          const s = sequence(d, 'AccessDescription');
          const method = oidOf(s.next(OID));
          const location = readGeneralName(s.any('accessLocation'));
          s.done();
          return { method: method === OCSP ? 'ocsp' : method === CA_ISSUERS ? 'caIssuers' : method, location };
        }),
      };
    case 'certificatePolicies':
      return {
        kind: 'certificatePolicies',
        policies: sequence(value, 'CertificatePolicies').items.map((d) => {
          const s = sequence(d, 'PolicyInformation');
          const oid = oidOf(s.next(OID));
          const cps: string[] = [];
          const qualifiers = s.optional(SEQUENCE);
          s.done();
          for (const q of qualifiers ? new Cursor(qualifiers).items : []) {
            const qs = sequence(q, 'PolicyQualifierInfo');
            const kind = oidOf(qs.next(OID));
            const qualifier = qs.more ? qs.any('qualifier') : undefined;
            if (kind === CPS && qualifier && isString(qualifier)) cps.push(stringOf(qualifier));
          }
          return { oid, name: POLICIES[oid] ?? null, cps };
        }),
      };
    case 'signedCertificateTimestampList':
      return { kind: 'sct', count: readSctCount(octetsOf(expectKind(value, OCTET_STRING))) };
    default:
      return { kind: 'other' };
  }
}

function readExtensions(wrapper: Der): Extension[] {
  const list = readOnly(wrapper.buf, wrapper.content, wrapper.end, wrapper.depth + 1);
  return sequence(list, 'Extensions').items.map((d) => {
    const s = sequence(d, 'Extension');
    const oid = oidOf(s.next(OID, 'extnID'));
    const critical = s.optional(BOOLEAN);
    const octets = s.next(OCTET_STRING, 'extnValue');
    s.done();
    const base = { oid, name: EXTENSIONS[oid] ?? null, critical: critical ? booleanOf(critical) : false };
    // An extension's value that can't be read leaves the rest of the certificate readable.
    try {
      if (base.name === null) return { ...base, kind: 'other' };
      return { ...base, ...readExtensionValue(oid, readOnly(octets.buf, octets.content, octets.end, octets.depth + 1)) };
    } catch (e) {
      if (e instanceof DerError) return { ...base, kind: 'unreadable', problem: e.problem };
      throw e;
    }
  });
}

const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);

const TWO_64 = 1n << 64n;

/** A serial number in hex pairs: its magnitude (a negative one is flagged apart), at least one byte. */
function serialHex(value: bigint): string {
  const hex = (value < 0n ? -value : value).toString(16).toUpperCase();
  return (hex.length % 2 ? `0${hex}` : hex).match(/../g)!.join(':');
}

/**
 * Reads the certificate whose DER starts at `start` in `buf` and ends by `end`. A problem with its structure comes
 * back with the byte offset (into `buf`) and the field being read; nothing is thrown.
 */
export function parseCertificate(buf: Uint8Array, start = 0, end = buf.length): CertParse {
  try {
    const top = readElement(buf, start, end, 0);
    const outer = sequence(top, 'Certificate (SEQUENCE)');
    const tbsDer = outer.next(SEQUENCE, 'tbsCertificate');
    const tbs = within('tbsCertificate', () => new Cursor(tbsDer));
    const version = within('version', () => {
      const v = tbs.optional(ctx(0, true));
      if (!v) return 1;
      const n = integerOf(expectKind(readOnly(v.buf, v.content, v.end, v.depth + 1), INTEGER));
      if (n < 0n || n > 2n) throw new DerError({ code: 'badValue', at: v.start, type: 'version' });
      return Number(n) + 1;
    });
    const serialBytes = within('serialNumber', () => integerBytes(tbs.next(INTEGER, 'serialNumber')));
    const serialValue = bigIntOf(serialBytes);
    const innerAlgorithm = within('signature', () => {
      const d = tbs.next(SEQUENCE, 'signature (AlgorithmIdentifier)');
      algorithm(d);
      return d;
    });
    const issuer = within('issuer', () => readName(tbs.next(SEQUENCE, 'issuer (Name)')));
    const [notBefore, notAfter] = within('validity', () => {
      const v = sequence(tbs.next(SEQUENCE, 'validity'), 'Validity');
      const times = [v.any('notBefore'), v.any('notAfter')].map((t) => {
        if (!isTime(t)) throw new DerError({ code: 'unexpected', at: t.start, expected: 'UTCTime or GeneralizedTime', found: kindName(t) });
        return timeOf(t);
      });
      v.done();
      return times;
    });
    const subject = within('subject', () => readName(tbs.next(SEQUENCE, 'subject (Name)')));
    const publicKey = within('subjectPublicKeyInfo', () => readPublicKey(tbs.next(SEQUENCE, 'subjectPublicKeyInfo')));
    // The unique identifiers of version 2 are skipped; the extensions are read.
    tbs.optional(ctx(1, false));
    tbs.optional(ctx(2, false));
    const extensionsDer = tbs.optional(ctx(3, true));
    const extensions = extensionsDer ? within('extensions', () => readExtensions(extensionsDer)) : [];
    within('tbsCertificate', () => tbs.done());
    const outerAlgorithm = outer.next(SEQUENCE, 'signatureAlgorithm');
    const signature = within('signatureAlgorithm', () => signatureAlgorithm(outerAlgorithm));
    within('signatureValue', () => bitStringOf(outer.next(BIT_STRING, 'signatureValue')));
    outer.done();

    const der = encodingOf(top);
    return {
      ok: true,
      end: top.end,
      cert: {
        der,
        version,
        serial: {
          hex: serialHex(serialValue),
          decimal: serialValue >= 0n && serialValue < TWO_64 ? serialValue.toString() : null,
          negative: serialValue < 0n,
        },
        signature,
        signatureMismatch: !sameBytes(encodingOf(innerAlgorithm), encodingOf(outerAlgorithm)),
        issuer,
        subject,
        notBefore,
        notAfter,
        publicKey,
        extensions,
        sha1: colonHex(sha1(der)),
        sha256: colonHex(sha256(der)),
        selfIssued: sameBytes(issuer.der, subject.der),
      },
    };
  } catch (e) {
    if (e instanceof DerError) return { ok: false, problem: e.problem, field: e.field };
    // A bug, not bad input: still no exception out of the parser.
    return { ok: false, problem: { code: 'badValue', at: start, type: 'Certificate' }, field: null };
  }
}
