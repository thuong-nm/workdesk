import { createRequire } from 'node:module';
import type { Config } from 'tailwindcss';

// Design tokens come from /DESIGN.md (regenerate with `pnpm tokens`, see scripts/tokens.mjs).
// The theme is REPLACED, not extended: only DESIGN.md tokens exist (no Tailwind default palette, radii or spacing).
// Colours, radii, fonts, stroke widths and shadows point at CSS variables, so a theme only swaps variable values.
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
  // Tests are not the UI: a selector-looking string in one ('$[-100:100]') must not become a CSS rule.
  content: ['./index.html', './src/**/*.{ts,tsx}', '!./src/**/*.test.{ts,tsx}'],
  theme: {
    screens: { wide: '900px', xl: '1200px' },
    colors: { transparent: 'transparent', current: 'currentColor', inherit: 'inherit', ...colors },
    spacing,
    borderRadius,
    // Stroke widths and the three elevation levels are theme values (src/styles/themes.css, DESIGN.md → Themes).
    borderWidth: { 0: '0px', DEFAULT: 'var(--wd-border)', thin: 'var(--wd-border-thin)' },
    boxShadow: {
      none: 'none',
      sketch: 'var(--wd-shadow)',
      'sketch-lift': 'var(--wd-shadow-lift)',
      'sketch-press': 'var(--wd-shadow-press)',
      // What floats over the page: menus, popovers, panels, dialogs, toasts (DESIGN.md → Elevation).
      float: 'var(--wd-shadow-float)',
    },
    // Typography is the generated `.wd-text-*` classes; no Tailwind size scale.
    fontSize: {},
    // The font roles (DESIGN.md → typography; each theme names its own families).
    fontFamily: { hand: 'var(--wd-font-hand)', body: 'var(--wd-font-body)', mono: 'var(--wd-font-mono)' },
    fontWeight: { normal: '400', semibold: '600' },
    maxWidth: ({ theme }) => ({ ...theme('spacing'), none: 'none', full: '100%' }),
    extend: {},
  },
  plugins: [],
} satisfies Config;
