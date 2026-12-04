// Text on a drawing is laid out here, not by HTML (D109): wrapped with `measureText` into lines that SVG draws as
// <tspan>s, so an exported SVG or PNG looks like the screen. Measurements are cached per font.
import { FONT_FAMILY, FONT_PX, LINE_HEIGHT, type Font, type FontSize } from './model';

let ctx: CanvasRenderingContext2D | null | undefined;
const widths = new Map<string, number>();

/** Width of `text` in a font; an estimate where there is no canvas (tests). */
export function textWidth(text: string, font: Font, size: number): number {
  const key = `${font}|${size}|${text}`;
  const hit = widths.get(key);
  if (hit !== undefined) return hit;
  if (ctx === undefined) {
    try {
      ctx = typeof document === 'undefined' ? null : document.createElement('canvas').getContext('2d');
    } catch {
      ctx = null;
    }
  }
  let w: number;
  if (ctx) {
    ctx.font = `${size}px ${FONT_FAMILY[font]}`;
    w = ctx.measureText(text).width;
  } else {
    w = text.length * size * (font === 'code' ? 0.6 : 0.5);
  }
  if (widths.size > 20000) widths.clear();
  widths.set(key, w);
  return w;
}

/** Forget the measurements (a web font finished loading, so earlier widths used the fallback font). */
export function resetTextMeasurements() {
  widths.clear();
}

export interface TextLayout {
  lines: string[];
  /** Width of the widest line. */
  width: number;
  height: number;
  lineHeight: number;
  fontPx: number;
}

/**
 * Wraps `text` to `maxWidth` (Infinity = only at line breaks). Words longer than a line are broken between
 * characters; spaces at the end of a wrapped line are dropped.
 */
export function layoutText(text: string, font: Font, size: FontSize, maxWidth = Infinity): TextLayout {
  const px = FONT_PX[size];
  const lineHeight = px * LINE_HEIGHT;
  const lines: string[] = [];
  const fits = (s: string) => textWidth(s, font, px) <= maxWidth;
  for (const para of text.split('\n')) {
    if (!Number.isFinite(maxWidth)) {
      lines.push(para);
      continue;
    }
    let line = '';
    for (const token of para.split(/(\s+)/)) {
      if (token === '') continue;
      if (fits(line + token)) {
        line += token;
        continue;
      }
      if (/^\s+$/.test(token)) {
        // Spaces where the line wraps end it.
        lines.push(line.trimEnd());
        line = '';
        continue;
      }
      if (line.trim() !== '') {
        lines.push(line.trimEnd());
        line = '';
      }
      if (fits(token)) {
        line = token;
        continue;
      }
      // A word longer than a line: break it between characters.
      for (const ch of token) {
        if (line !== '' && !fits(line + ch)) {
          lines.push(line);
          line = '';
        }
        line += ch;
      }
    }
    lines.push(line.trimEnd());
  }
  const width = Math.max(0, ...lines.map((l) => textWidth(l, font, px)));
  return { lines, width, height: lines.length * lineHeight, lineHeight, fontPx: px };
}
