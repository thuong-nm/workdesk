import { describe, expect, it } from 'vitest';
import { bytesToHex, utf8Encode } from '../lib/bytes';
import { crc32, crc32Update } from '../lib/crc32';
import { checkExpected, formatDigest, hashBlob, hashBytes, parseExpected, type Algorithm, type Digests } from './logic';

const hexOf = (digests: Digests) => Object.fromEntries(Object.entries(digests).map(([a, d]) => [a, bytesToHex(d)]));
const fromHex = (hex: string) => new Uint8Array(hex.match(/../g)!.map((h) => parseInt(h, 16)));

const ABC: Record<Algorithm, string> = {
  md5: '900150983cd24fb0d6963f7d28e17f72',
  sha1: 'a9993e364706816aba3e25717850c26c9cd0d89d',
  sha256: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
  sha384: 'cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7',
  sha512: 'ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f',
  sha3_256: '3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532',
  sha3_512: 'b751850b1a57168a5693cd924b6b096e08f621827444f70d884f5d0240d2712e10e116e9192af3c91a7ec57647e3934057340b4cf408d5a56592f8274eec53f0',
  crc32: '352441c2',
};

const EMPTY: Record<Algorithm, string> = {
  md5: 'd41d8cd98f00b204e9800998ecf8427e',
  sha1: 'da39a3ee5e6b4b0d3255bfef95601890afd80709',
  sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
  sha384: '38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b',
  sha512: 'cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e',
  sha3_256: 'a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a',
  sha3_512: 'a69f73cca23a9ac5c8b567dc185a756e97c982164fe25859e0d1dcc1475c80a615b2123af1f5f94c11e3e9402c3ac558f500199d95b6d3e301758586281dcd26',
  crc32: '00000000',
};

describe('crc32', () => {
  it('gives the check value of "123456789"', () => {
    expect(crc32(utf8Encode('123456789')).toString(16)).toBe('cbf43926');
  });

  it('is the same fed in pieces', () => {
    const bytes = utf8Encode('The quick brown fox jumps over the lazy dog');
    expect(crc32Update(crc32Update(0, bytes.subarray(0, 10)), bytes.subarray(10))).toBe(crc32(bytes));
    expect(crc32(bytes).toString(16)).toBe('414fa339');
  });
});

describe('hashBytes', () => {
  it('matches the published "abc" vectors', () => {
    expect(hexOf(hashBytes(utf8Encode('abc')))).toEqual(ABC);
  });

  it('matches the empty-input vectors', () => {
    expect(hexOf(hashBytes(new Uint8Array(0)))).toEqual(EMPTY);
  });

  it('hashes UTF-8 bytes', () => {
    expect(bytesToHex(hashBytes(utf8Encode('Xin chào'), null).md5!)).toBe(bytesToHex(hashBytes(new Uint8Array([88, 105, 110, 32, 99, 104, 195, 160, 111])).md5!));
  });

  it('gives HMACs with a key (RFC 4231 cases 1 and 2, RFC 2104 / 2202), and no CRC32', () => {
    const case1 = hashBytes(utf8Encode('Hi There'), new Uint8Array(20).fill(0x0b));
    expect(bytesToHex(case1.sha256!)).toBe('b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7');
    expect(bytesToHex(case1.sha512!)).toBe(
      '87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854',
    );
    const case2 = hashBytes(utf8Encode('what do ya want for nothing?'), utf8Encode('Jefe'));
    expect(bytesToHex(case2.sha256!)).toBe('5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843');
    expect(bytesToHex(case2.sha384!)).toBe('af45d2e376484031617f78d2b58a6b1b9c7ef464f5a01b47e42ec3736322445e8e2240ca5e69e2c78b3239ecfab21649');
    expect(bytesToHex(case2.md5!)).toBe('750c783e6ab0b503eaa86e310a5db738');
    expect(bytesToHex(case2.sha1!)).toBe('effcdf6ae5eb2fa2d27416d5f184df9c259a7c79');
    expect(case2.crc32).toBeUndefined();
  });

  it('treats an empty key as none', () => {
    expect(hexOf(hashBytes(utf8Encode('abc'), new Uint8Array(0)))).toEqual(ABC);
  });
});

describe('formatDigest', () => {
  const digest = fromHex(ABC.sha256);
  it('writes hex in either case, or base64', () => {
    expect(formatDigest(digest, 'hex')).toBe(ABC.sha256);
    expect(formatDigest(digest, 'hexUpper')).toBe(ABC.sha256.toUpperCase());
    expect(formatDigest(digest, 'base64')).toBe('ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=');
  });
});

describe('hashBlob', () => {
  const bytes = new Uint8Array(10_000).map((_, i) => (i * 7) & 255);

  it('gives what hashBytes gives, a chunk at a time, with progress up to 1', async () => {
    const progress: number[] = [];
    const digests = await hashBlob(new Blob([bytes]), null, { onProgress: (f) => progress.push(f), chunkBytes: 4096 });
    expect(hexOf(digests!)).toEqual(hexOf(hashBytes(bytes)));
    expect(progress).toHaveLength(3);
    expect(progress.at(-1)).toBe(1);
  });

  it('gives HMACs with a key', async () => {
    const key = utf8Encode('secret');
    expect(hexOf((await hashBlob(new Blob([bytes]), key, { chunkBytes: 1000 }))!)).toEqual(hexOf(hashBytes(bytes, key)));
  });

  it('stops when cancelled', async () => {
    let reads = 0;
    const result = await hashBlob(new Blob([bytes]), null, { chunkBytes: 1000, cancelled: () => ++reads > 2 });
    expect(result).toBeNull();
  });

  it('hashes an empty file', async () => {
    expect(hexOf((await hashBlob(new Blob([]), null))!)).toEqual(EMPTY);
  });
});

describe('parseExpected', () => {
  it('reads hex, prefixes, checksum-file lines and fingerprints', () => {
    const hex = (text: string) => {
      const parsed = parseExpected(text);
      return parsed?.hex ? bytesToHex(parsed.hex) : null;
    };
    expect(hex(`  ${ABC.sha256.toUpperCase()}  `)).toBe(ABC.sha256);
    expect(hex(`${ABC.sha256}  release.zip`)).toBe(ABC.sha256);
    expect(hex(`${ABC.sha256} *release.zip`)).toBe(ABC.sha256);
    expect(hex(`SHA256 (release.zip) = ${ABC.sha256}`)).toBe(ABC.sha256);
    expect(hex(`sha256:${ABC.sha256}`)).toBe(ABC.sha256);
    expect(hex('90:01:50:98:3C:D2:4F:B0:D6:96:3F:7D:28:E1:7F:72')).toBe(ABC.md5);
    expect(hex('9001 5098 3cd2 4fb0 d696 3f7d 28e1 7f72')).toBe(ABC.md5);
    expect(hex('0xCBF43926')).toBe('cbf43926');
    expect(hex('0x4c11db7')).toBe('04c11db7');
  });

  it('is null when nothing is typed', () => {
    expect(parseExpected('   ')).toBeNull();
  });
});

describe('checkExpected', () => {
  const digests = hashBytes(utf8Encode('abc'));

  it('finds the algorithm whatever the case or form', () => {
    expect(checkExpected(ABC.sha256.toUpperCase(), digests)).toEqual({ kind: 'match', algorithm: 'sha256' });
    expect(checkExpected(ABC.sha3_256, digests)).toEqual({ kind: 'match', algorithm: 'sha3_256' });
    expect(checkExpected('ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=', digests)).toEqual({ kind: 'match', algorithm: 'sha256' });
    expect(checkExpected(`sha384-${formatDigest(fromHex(ABC.sha384), 'base64')}`, digests)).toEqual({ kind: 'match', algorithm: 'sha384' });
    expect(checkExpected('0x352441C2', digests)).toEqual({ kind: 'match', algorithm: 'crc32' });
    expect(checkExpected(`${ABC.md5}  file.txt`, digests)).toEqual({ kind: 'match', algorithm: 'md5' });
  });

  it('says which algorithms a value of that length would be when it differs', () => {
    const wrong = `0${ABC.sha256.slice(1)}`;
    expect(checkExpected(wrong, digests)).toEqual({ kind: 'differs', like: ['sha256', 'sha3_256'], hexDigits: 64, bytes: 32 });
    expect(checkExpected('aaaaaaaa', digests)).toEqual({ kind: 'differs', like: ['crc32'], hexDigits: 8, bytes: 4 });
  });

  it('leaves CRC32 out with a key', () => {
    const keyed = hashBytes(utf8Encode('abc'), utf8Encode('k'));
    expect(checkExpected(ABC.crc32, keyed)).toEqual({ kind: 'differs', like: [], hexDigits: 8, bytes: 4 });
  });

  it('measures a value that is not hex in bytes of base64', () => {
    expect(checkExpected('AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=', digests)).toEqual({ kind: 'differs', like: ['sha256', 'sha3_256'], hexDigits: null, bytes: 32 });
    expect(checkExpected(`${ABC.sha256}0`, digests)).toEqual({ kind: 'differs', like: [], hexDigits: 65, bytes: 32 });
  });

  it('says when it is neither hex nor base64', () => {
    expect(checkExpected('not a hash!', digests)).toEqual({ kind: 'invalid' });
  });

  it('is null when nothing is typed', () => {
    expect(checkExpected('', digests)).toBeNull();
  });
});
