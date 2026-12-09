// CRC-32 as gzip, zip and PNG use it (IEEE 802.3, reflected polynomial 0xEDB88320), from a 256-entry table.
// The Hash tool shows it; the GZIP tool checks gzip trailers with it.

const TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

/** Continues a CRC-32 over `bytes`: start from 0 and pass each result back in. */
export function crc32Update(crc: number, bytes: Uint8Array): number {
  let c = ~crc;
  for (let i = 0; i < bytes.length; i++) c = TABLE[(c ^ bytes[i]) & 255] ^ (c >>> 8);
  return ~c >>> 0;
}

/** The CRC-32 of `bytes`, as an unsigned 32-bit number. */
export const crc32 = (bytes: Uint8Array): number => crc32Update(0, bytes);

/** A CRC-32 fed piece by piece, shaped like the other hashers: `update`, then `digest` (4 bytes, big-endian). */
export function createCrc32(): { update: (bytes: Uint8Array) => void; digest: () => Uint8Array } {
  let crc = 0;
  return {
    update: (bytes) => {
      crc = crc32Update(crc, bytes);
    },
    digest: () => new Uint8Array([crc >>> 24, (crc >>> 16) & 255, (crc >>> 8) & 255, crc & 255]),
  };
}
