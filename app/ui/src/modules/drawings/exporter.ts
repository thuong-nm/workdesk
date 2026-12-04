// Export a drawing as SVG or PNG (D108, D109). The elements are drawn by the same components as on screen into a
// detached SVG, the theme's colour variables are replaced by the paper values (an image keeps one look wherever it
// goes), and the fonts the text uses are embedded, because an SVG shown as an image can't load the app's fonts.
import { createElement } from 'react';
import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import handLatin from '@fontsource/patrick-hand/files/patrick-hand-latin-400-normal.woff2?url';
import handLatinExt from '@fontsource/patrick-hand/files/patrick-hand-latin-ext-400-normal.woff2?url';
import handVi from '@fontsource/patrick-hand/files/patrick-hand-vietnamese-400-normal.woff2?url';
import bodyLatin from '@fontsource/nunito/files/nunito-latin-400-normal.woff2?url';
import bodyLatinExt from '@fontsource/nunito/files/nunito-latin-ext-400-normal.woff2?url';
import bodyVi from '@fontsource/nunito/files/nunito-vietnamese-400-normal.woff2?url';
import codeLatin from '@fontsource/jetbrains-mono/files/jetbrains-mono-latin-400-normal.woff2?url';
import codeLatinExt from '@fontsource/jetbrains-mono/files/jetbrains-mono-latin-ext-400-normal.woff2?url';
import codeVi from '@fontsource/jetbrains-mono/files/jetbrains-mono-vietnamese-400-normal.woff2?url';
import { elementBox, inflate, pointsBox, rectUnion } from './geometry';
import { stacked } from './editorStore';
import { styleOf, type DrawingElement, type Font, type Point, type Rect } from './model';
import { ElementView } from './render';
import { connectorPath } from './routing';

// The subsets' ranges, as @fontsource declares them.
const VI = 'U+0102-0103,U+0110-0111,U+0128-0129,U+0168-0169,U+01A0-01A1,U+01AF-01B0,U+0300-0301,U+0303-0304,U+0308-0309,U+0323,U+0329,U+1EA0-1EF9,U+20AB';
const LATIN_EXT = 'U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+0304,U+0308,U+0329,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2020,U+20A0-20AB,U+20AD-20C0,U+2113,U+2C60-2C7F,U+A720-A7FF';
const LATIN = 'U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD';

const FONT_FILES: Record<Font, { family: string; files: [string, string][] }> = {
  hand: { family: 'Patrick Hand', files: [[handVi, VI], [handLatinExt, LATIN_EXT], [handLatin, LATIN]] },
  body: { family: 'Nunito', files: [[bodyVi, VI], [bodyLatinExt, LATIN_EXT], [bodyLatin, LATIN]] },
  code: { family: 'JetBrains Mono', files: [[codeVi, VI], [codeLatinExt, LATIN_EXT], [codeLatin, LATIN]] },
};

const PAD = 24;
/** PNG pixels per drawing px. */
const PNG_SCALE = 2;

/** The paper value of every colour variable (read from an element in the paper theme). */
function paperColours(): Map<string, string> {
  const probe = document.createElement('div');
  probe.setAttribute('data-theme', 'paper');
  probe.style.display = 'none';
  document.body.appendChild(probe);
  const style = getComputedStyle(probe);
  const out = new Map<string, string>();
  for (const sheet of Array.from(document.styleSheets)) {
    let rules: CSSRuleList;
    try {
      rules = sheet.cssRules;
    } catch {
      continue;
    }
    for (const rule of Array.from(rules)) {
      const text = rule.cssText;
      for (const m of text.matchAll(/--wd-color-[\w-]+/g)) {
        if (!out.has(m[0])) out.set(m[0], style.getPropertyValue(m[0]).trim());
      }
    }
  }
  probe.remove();
  return out;
}

async function fontFaces(fonts: Set<Font>): Promise<string> {
  const faces: string[] = [];
  for (const font of fonts) {
    const { family, files } = FONT_FILES[font];
    for (const [url, range] of files) {
      try {
        const buf = await (await fetch(url)).arrayBuffer();
        let bin = '';
        const bytes = new Uint8Array(buf);
        for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
        faces.push(`@font-face{font-family:'${family}';src:url(data:font/woff2;base64,${btoa(bin)}) format('woff2');unicode-range:${range};}`);
      } catch {
        // Without this subset the text falls back to a system font; the drawing is still exported.
      }
    }
  }
  return faces.join('');
}

/** The SVG markup of the elements, on paper, cropped to what they cover. */
export async function exportSvg(elements: DrawingElement[]): Promise<string> {
  const live = elements.filter((e) => !e.deleted);
  const byId = new Map(live.map((e) => [e.id, e]));
  const paths = new Map<string, Point[] | null>();
  const boxes: Rect[] = [];
  for (const el of live) {
    if (el.kind === 'connector') {
      const p = connectorPath(el, (id) => byId.get(id));
      paths.set(el.id, p);
      const b = p && pointsBox(p.map((q) => [q.x, q.y]));
      if (b) boxes.push(inflate(b, 16));
    } else boxes.push(elementBox(el));
  }
  const box = inflate(rectUnion(boxes) ?? { x: 0, y: 0, w: 100, h: 100 }, PAD);
  const fonts = new Set<Font>(live.filter((e) => e.text).map((e) => styleOf(e).font));

  const host = document.createElement('div');
  const root = createRoot(host);
  flushSync(() =>
    root.render(
      createElement(
        'svg',
        {
          xmlns: 'http://www.w3.org/2000/svg',
          width: Math.ceil(box.w),
          height: Math.ceil(box.h),
          viewBox: `${box.x} ${box.y} ${box.w} ${box.h}`,
        },
        createElement('rect', { x: box.x, y: box.y, width: box.w, height: box.h, style: { fill: 'var(--wd-color-canvas)' } }),
        ...stacked(Object.fromEntries(live.map((e) => [e.id, e]))).map((el) =>
          createElement(ElementView, { key: el.id, el, path: paths.get(el.id) }),
        ),
      ),
    ),
  );
  let svg = new XMLSerializer().serializeToString(host.firstElementChild!);
  root.unmount();
  const colours = paperColours();
  svg = svg.replace(/var\((--wd-color-[\w-]+)\)/g, (all, name: string) => colours.get(name) || all);
  const faces = await fontFaces(fonts);
  if (faces) svg = svg.replace(/^(<svg[^>]*>)/, `$1<style>${faces}</style>`);
  return svg;
}

/** The drawing as an image file's contents: SVG text, or PNG bytes in base64. */
export async function exportImage(elements: DrawingElement[], format: 'svg' | 'png'): Promise<string> {
  const svg = await exportSvg(elements);
  if (format === 'svg') return svg;
  const img = new Image();
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await img.decode();
  const canvas = document.createElement('canvas');
  canvas.width = Math.ceil(img.width * PNG_SCALE);
  canvas.height = Math.ceil(img.height * PNG_SCALE);
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('This computer could not draw the image.');
  ctx.scale(PNG_SCALE, PNG_SCALE);
  ctx.drawImage(img, 0, 0);
  return canvas.toDataURL('image/png').replace(/^data:image\/png;base64,/, '');
}
