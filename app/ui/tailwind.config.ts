import { createRequire } from 'node:module';
import type { Config } from 'tailwindcss';

// Design tokens come from /DESIGN.md (regenerate with `pnpm tokens`, see scripts/tokens.mjs).
// The theme is REPLACED, not extended: only DESIGN.md tokens exist (no Tailwind default palette, radii or spacing).
// Colours point at CSS variables (`--wd-color-*`), so a theme (e.g. "chalkboard") only swaps variable values.
const require = createRequire(import.meta.url);
const tokens = require('./src/styles/tokens.generated.cjs').theme.extend as {
  colors: Record<string, string>;
  borderRadius: Record<string, string>;
  spacing: Record<string, string>;
};

const colors = Object.fromEntries(Object.keys(tokens.colors).map((k) => [k, `var(--wd-color-${k})`]));
const borderRadius = Object.fromEntries(Object.keys(tokens.borderRadius).map((k) => [k, `var(--wd-radius-${k})`]));
const spacing = { ...tokens.spacing };

export default {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    screens: { wide: '900px', xl: '1200px' },
    colors: { transparent: 'transparent', current: 'currentColor', inherit: 'inherit', ...colors },
    spacing,
    borderRadius,
    borderWidth: { 0: '0px', DEFAULT: '2px', thin: '1.5px' },
    // Hard, unblurred ink shadows only (DESIGN.md → Elevation).
    boxShadow: {
      none: 'none',
      sketch: '3px 3px 0 0 var(--wd-color-shadow)',
      'sketch-lift': '4px 4px 0 0 var(--wd-color-shadow)',
      'sketch-press': '1px 1px 0 0 var(--wd-color-shadow)',
    },
    // Typography is the generated `.wd-text-*` classes; no Tailwind size scale.
    fontSize: {},
    // Same stacks as DESIGN.md → typography (Chinese falls back to the system's Simplified Chinese font).
    fontFamily: {
      hand: ['Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', 'cursive'],
      body: ['Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', 'sans-serif'],
      mono: ['JetBrains Mono', 'ui-monospace', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', 'monospace'],
    },
    fontWeight: { normal: '400', semibold: '600' },
    maxWidth: ({ theme }) => ({ ...theme('spacing'), none: 'none', full: '100%' }),
    extend: {},
  },
  plugins: [],
} satisfies Config;
