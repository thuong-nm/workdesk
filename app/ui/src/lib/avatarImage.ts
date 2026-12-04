/** The side of an uploaded picture, in pixels (shown at 24 px; sharp on 2× and 3× screens). */
export const AVATAR_SIDE = 96;
/** The largest picture the server takes (bytes of its `data:` URL; DECISIONS D105). */
export const MAX_AVATAR_BYTES = 32 * 1024;

/**
 * A picture file as an avatar (D105): its centre cropped to a square, scaled to 96×96, as a WebP `data:` URL — or a
 * JPEG one on a webview that can't write WebP, on the paper colour (JPEG has no transparency) — at the highest quality
 * that stays under 32 KB. Rejects what isn't a readable image.
 */
export async function avatarFromFile(file: File): Promise<string> {
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement('canvas');
  canvas.width = AVATAR_SIDE;
  canvas.height = AVATAR_SIDE;
  const ctx = canvas.getContext('2d');
  if (!ctx || side === 0) throw new Error('unreadable');
  const paper = getComputedStyle(document.documentElement).getPropertyValue('--wd-color-surface').trim();
  const draw = (fill: boolean) => {
    ctx.clearRect(0, 0, AVATAR_SIDE, AVATAR_SIDE);
    if (fill && paper) {
      ctx.fillStyle = paper;
      ctx.fillRect(0, 0, AVATAR_SIDE, AVATAR_SIDE);
    }
    ctx.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, AVATAR_SIDE, AVATAR_SIDE);
  };
  draw(false);
  const webp = canvas.toDataURL('image/webp', 0.9);
  const type = webp.startsWith('data:image/webp') ? 'image/webp' : 'image/jpeg';
  if (type === 'image/jpeg') draw(true);
  for (const quality of [0.9, 0.8, 0.65, 0.5]) {
    const url = canvas.toDataURL(type, quality);
    if (url.length <= MAX_AVATAR_BYTES) return url;
  }
  throw new Error('too large');
}
