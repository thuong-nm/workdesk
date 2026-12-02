// Hand-drawn strokes with rough.js (DESIGN.md → Shapes / Do's). Every drawing uses fixed seeds and its path data is
// generated once per key and cached at module level, so re-renders never redraw or "jump" and hundreds of cards
// stay cheap. Strokes use currentColor (ink); fills use role tokens via CSS variables.
import { memo, type CSSProperties } from 'react';
import rough from 'roughjs';
import type { Options } from 'roughjs/bin/core';
import type { RoughGenerator } from 'roughjs/bin/generator';
import type { Drawable } from 'roughjs/bin/core';
import { cn } from '@/lib/cn';

const generator = rough.generator();
const cache = new Map<string, { d: string; stroke: string; strokeWidth: number; fill?: string }[]>();

/** Base stroke: ink (currentColor), 2px, gentle roughness. Pass `seed` per shape so drawings are stable. */
export const INK: Options = { stroke: 'currentColor', strokeWidth: 2, roughness: 0.9, bowing: 1, preserveVertices: false };

export function roughPaths(key: string, draw: (g: RoughGenerator) => Drawable[]) {
  let paths = cache.get(key);
  if (!paths) {
    paths = draw(generator).flatMap((d) => generator.toPaths(d));
    cache.set(key, paths);
  }
  return paths;
}

interface RoughSvgProps {
  /** Cache key; must identify the drawing (shape + size + options). */
  id: string;
  viewBox: [number, number];
  draw: (g: RoughGenerator) => Drawable[];
  className?: string;
  style?: CSSProperties;
  /** Keep the stroke width constant when the SVG is stretched (underlines). */
  stretch?: boolean;
  title?: string;
}

/** Renders a cached rough.js drawing as inline SVG (decorative unless `title` is given). */
export const RoughSvg = memo(function RoughSvg({ id, viewBox, draw, className, style, stretch, title }: RoughSvgProps) {
  const paths = roughPaths(id, draw);
  return (
    <svg
      viewBox={`0 0 ${viewBox[0]} ${viewBox[1]}`}
      className={cn('shrink-0 overflow-visible', className)}
      style={style}
      preserveAspectRatio={stretch ? 'none' : undefined}
      aria-hidden={title ? undefined : true}
      role={title ? 'img' : undefined}
      focusable="false"
    >
      {title && <title>{title}</title>}
      {paths.map((p, i) => (
        <path
          key={i}
          d={p.d}
          style={{
            stroke: p.stroke === 'none' ? 'none' : p.stroke,
            strokeWidth: p.strokeWidth,
            fill: p.fill ?? 'none',
          }}
          strokeLinecap="round"
          strokeLinejoin="round"
          vectorEffect={stretch ? 'non-scaling-stroke' : undefined}
        />
      ))}
    </svg>
  );
});

/** Hand-drawn underline under a heading (column names). Stretches to the parent width. */
export function RoughUnderline({ seed = 1, className }: { seed?: number; className?: string }) {
  return (
    <RoughSvg
      id={`underline:${seed}`}
      viewBox={[100, 6]}
      stretch
      className={cn('block h-1h w-full', className)}
      draw={(g) => [g.curve([[1, 3.5], [30, 2.2], [62, 4.2], [99, 2.6]], { ...INK, strokeWidth: 2, roughness: 0.6, seed })]}
    />
  );
}

/** Hand-drawn checkbox (GFM task lists). */
export function RoughCheckbox({ checked, className }: { checked: boolean; className?: string }) {
  return (
    <RoughSvg
      id={`checkbox:${checked}`}
      viewBox={[20, 20]}
      className={cn('size-5', className)}
      draw={(g) => [
        g.rectangle(2, 3, 15, 14, { ...INK, seed: 7, strokeWidth: 1.5 }),
        ...(checked ? [g.linearPath([[5, 10], [9, 15], [19, 1]], { ...INK, seed: 8, strokeWidth: 2 })] : []),
      ]}
    />
  );
}

/** Curvy arrow pointing up-right (empty column → "+"). */
export function RoughArrow({ className }: { className?: string }) {
  return (
    <RoughSvg
      id="arrow:up"
      viewBox={[60, 50]}
      className={cn('h-10 w-12', className)}
      draw={(g) => [
        g.curve([[6, 46], [14, 22], [34, 14], [52, 6]], { ...INK, seed: 21, strokeWidth: 1.5 }),
        g.linearPath([[42, 4], [53, 5], [47, 14]], { ...INK, seed: 22, strokeWidth: 1.5 }),
      ]}
    />
  );
}
