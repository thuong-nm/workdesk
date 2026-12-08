// Base64 of UTF-8 text, both ways.
import { base64ToBytes, bytesToBase64, utf8Decode, utf8Encode } from '../lib/bytes';

export const encodeBase64Text = (text: string, urlSafe: boolean): string => bytesToBase64(utf8Encode(text), { urlSafe });

export type DecodeResult =
  | { ok: true; text: string }
  /** `index`: the offset of the first character that is not base64. */
  | { ok: false; error: 'badChar'; index: number; char: string }
  | { ok: false; error: 'badLength' }
  /** Valid base64, but the bytes are not UTF-8 text (a picture, a zip…). */
  | { ok: false; error: 'notText' };

/** Decodes standard or URL-safe base64, padded or not, spaces and line breaks ignored. */
export function decodeBase64Text(input: string): DecodeResult {
  const decoded = base64ToBytes(input);
  if (!decoded.ok) return decoded;
  const text = utf8Decode(decoded.bytes);
  return text === null ? { ok: false, error: 'notText' } : { ok: true, text };
}
