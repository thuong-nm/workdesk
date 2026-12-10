---
version: alpha
name: workdesk-sketchnote
description: >-
  A bullet-journal notebook you work in every day: cream paper, one ink colour for every stroke, highlighter
  swashes for emphasis and hand-drawn shapes — but body text stays plain, readable Nunito and the density is that
  of a real tool. Signature moves: irregular "wobbly" CSS borders picked per item, hard offset ink shadows, a
  20px dot grid behind the board, small rough.js doodles (underlines, checkboxes, icons, empty-state drawings).

# Paper theme ("paper"). Every value is a ROLE; the other themes (night, indigo, blueprint, nocturne, whiteboard)
# redefine the same roles (src/styles/themes.css, see Themes), so no component may assume a light background.
colors:
  canvas: "#fbf7ee"            # page / board paper (cream)
  surface: "#fffdf8"           # cards, panels, dialogs, inputs' paper
  surface-sunken: "#f3eee2"    # column background, sidebar (notebook spine)
  ink: "#26221f"               # all text and the small strokes (icons, dots, ticks) — never pure black
  ink-muted: "#6b635a"         # captions, counts, placeholders, input underline
  ink-faint: "#a59c8f"         # pencil: dot grid, secondary rules, Pending dot — never text
  on-ink: "#fbf7ee"            # text on an ink fill
  on-highlight: "#26221f"      # text on any highlighter swash (always ink in paper)
  line: "#26221f"              # frame strokes: cards, buttons, panels, dialogs, menus, the spine edge (= ink in paper)
  field-line: "#26221f"        # the frame of a box you type in (textareas): >= 3:1 on canvas and surface (= ink in paper)
  primary: "#26221f"           # primary button fill, a switch that is on, the focus outline (= ink in paper)
  on-primary: "#fbf7ee"        # text on a primary fill (= on-ink in paper)
  accent: "#ffe27a"            # "this one": selected nav item / tab / chip, focused field, prose headings, selection
  highlight-yellow: "#ffe27a"  # Waiting confirm, role "yellow" (paper's accent is the same yellow)
  highlight-blue: "#a9d4ff"    # Inprocess, "blue"
  highlight-green: "#b6e3b0"   # Done, "green"
  highlight-pink: "#ffb8c6"    # "pink"
  highlight-orange: "#ffc98a"  # "orange"
  highlight-pencil: "#e4ded2"  # graphite swash for the "pencil" role (badges)
  highlight-red: "#ffb3a7"     # light red swash for the "red" role (badges) — ink text stays readable
  tint-yellow: "#fff2c6"       # card wash: a task in a "yellow" column (Waiting confirm) — 40 % highlighter on surface
  tint-blue: "#ddedfb"         # card wash: "blue" column (Inprocess)
  tint-green: "#e2f3db"        # card wash: "green" column (Done)
  tint-pink: "#ffe1e4"         # card wash: "pink" column
  tint-orange: "#ffe8cc"       # card wash: "orange" column
  tint-red: "#ffdfd8"          # card wash: "red" column (Blocking); "pencil" columns keep plain surface cards
  pen-blue: "#1d5fa6"           # drawings: blue ink (stroke, text) — ≥ 4.5:1 on canvas and surface
  pen-green: "#2b7334"          # drawings: green ink
  pen-red: "#b8382c"            # drawings: red ink (status-red is too light for text)
  pen-orange: "#a8530f"         # drawings: orange ink
  status-red: "#d9483b"        # red ink: Blocking dot, destructive icon strokes — never body text
  danger: "#b3372b"            # error and destructive TEXT (darker red ink, ≥ 4.5:1)
  shadow: "#26221f"            # hard offset shadow colour (= ink in paper)
  scrim: "#26221f59"           # modal backdrop (ink at 35 %)

typography:
  module-title:  { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 28px, fontWeight: 400, lineHeight: 1.15 }
  section-title: { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 22px, fontWeight: 400, lineHeight: 1.2 }
  column-title:  { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 20px, fontWeight: 400, lineHeight: 1.2 }
  label:         { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 17px, fontWeight: 400, lineHeight: 1.2 }
  badge:         { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 15px, fontWeight: 400, lineHeight: 1.1 }
  pencil-note:   { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 16px, fontWeight: 400, lineHeight: 1.2 }
  card-title:    { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 15px, fontWeight: 600, lineHeight: 1.35 }
  body:          { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 14px, fontWeight: 400, lineHeight: 1.5 }
  body-strong:   { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 14px, fontWeight: 600, lineHeight: 1.5 }
  caption:       { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 12px, fontWeight: 400, lineHeight: 1.4 }
  initials:      { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 11px, fontWeight: 600, lineHeight: 1 }
  prose:         { fontFamily: "'Nunito', 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', sans-serif", fontSize: 16px, fontWeight: 400, lineHeight: 1.6 }
  prose-h1:      { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 28px, fontWeight: 400, lineHeight: 1.2 }
  prose-h2:      { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 23px, fontWeight: 400, lineHeight: 1.25 }
  prose-h3:      { fontFamily: "'Patrick Hand', 'Comic Sans MS', 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', cursive", fontSize: 19px, fontWeight: 400, lineHeight: 1.3 }
  code:          { fontFamily: "'JetBrains Mono', ui-monospace, 'PingFang SC', 'Microsoft YaHei', 'Noto Sans CJK SC', monospace", fontSize: 13px, fontWeight: 400, lineHeight: 1.5 }

# Hand-drawn shapes: the browser scales these radii down proportionally to the box, which is what makes the edge
# look drawn. Items pick sketch-1..4 by a hash of their id (stable per item, varied across the board).
rounded:
  none: "0px"
  sketch-1: "255px 15px 225px 15px / 15px 225px 15px 255px"
  sketch-2: "15px 255px 15px 225px / 225px 15px 255px 15px"
  sketch-3: "225px 25px 205px 15px / 25px 205px 15px 225px"
  sketch-4: "20px 225px 30px 255px / 245px 20px 225px 30px"
  swash: "6px 14px 8px 12px / 12px 6px 14px 8px"           # highlighter swash behind a word
  blob: "50% 46% 52% 48% / 48% 52% 46% 54%"               # hand-drawn circle (avatars, status dots)
  sheet: "22px 0px 0px 16px / 255px 0px 0px 225px"         # full-height side sheet: only the free (left) edge wobbles

# One 4px scale (Tailwind keys) plus named layout measures. No other lengths in components.
spacing:
  "0": "0px"
  px: "1px"
  half: "2px"
  "1": "4px"
  "1h": "6px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
  "8": "32px"
  "10": "40px"
  "12": "48px"
  "16": "64px"
  "24": "96px"
  "32": "128px"
  "40": "160px"
  "48": "192px"
  "64": "256px"
  "72": "288px"
  avatar: "24px"
  control-sm: "32px"           # icon buttons, small buttons, single-line fields
  control: "36px"              # buttons
  sidebar: "212px"
  column: "288px"
  panel: "max(640px, 50vw)"    # task detail panel: half the window, never narrower than 640px
  panel-side: "288px"          # the wide panel's side column (properties, history)
  dialog: "440px"
  prose: "720px"

components:
  task-card:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.card-title}"
    rounded: "{rounded.sketch-1} … {rounded.sketch-4} (hash of id)"
    border: 2px solid ink
    shadow: 3px 3px 0 shadow
    padding: 12px
  column:
    backgroundColor: "{colors.surface-sunken}"
    typography: "{typography.column-title}"
    rounded: "{rounded.sketch-2}"
    width: "{spacing.column}"
    padding: 12px
  button-primary:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.on-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.sketch-3}"
    padding: 6px 16px
  button-secondary:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.sketch-1}"
    padding: 6px 16px
  input:
    backgroundColor: transparent
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    border: 1.5px underline ink-muted; focus 2px ink + highlight-yellow swash
  badge:
    backgroundColor: "highlight-<role>"
    textColor: "{colors.on-highlight}"
    typography: "{typography.badge}"
    rounded: "{rounded.swash}"
  avatar:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.initials}"
    rounded: "{rounded.blob}"
    size: "{spacing.avatar}"
  sidebar-item:
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    selected: highlight-yellow swash behind the label
---

# Workdesk — sketch-note design system

## Overview

Workdesk is an offline personal workspace that should feel like opening your own bullet journal: cream paper, a
single ink pen, a few highlighters, quick doodles in the margin. It is still a tool used all day, so the hand-drawn
character lives in the **frame** (borders, shadows, headings, labels, icons, small drawings) while the **content**
(task titles, descriptions, inputs) is set in a calm, highly legible sans.

Key characteristics

- **One ink, one stroke.** Every border, icon, underline and shadow is `ink`, 2px (1.5px for small marks).
- **Wobbly but cheap borders.** Hand-drawn edges come from four asymmetric `border-radius` shapes (`sketch-1..4`)
  picked by a hash of the item id — pure CSS, so hundreds of cards stay fast and drag smoothly.
- **Hard shadows.** `3px 3px 0` ink, never blurred. Things lift (4px) on hover and press down (1px) when clicked.
- **Highlighters are for emphasis only.** A swash behind a word (type badge, selected nav item, focused field,
  prose headings) or a status dot — never a large filled area; at most one swash per card.
- **Handwriting for the frame, sans for the content.** Patrick Hand for titles, column names, buttons, badges;
  Nunito for everything people read at length; JetBrains Mono for code.
- **Real pen strokes only where they are small.** rough.js (fixed seeds, memoised path data) draws column
  underlines, checkboxes, arrows, icons and empty-state illustrations — never card borders, never filters over text.
- **Role tokens, themeable.** Components reference roles (`canvas`, `surface`, `ink`, `line`, `accent`,
  `highlight-*`), fonts, strokes and shadows wired through CSS variables, so dark mode ("night") is just another set
  of variable values, and so are whole other styles (Indigo, Blueprint, Nocturne, Whiteboard — see Themes).

## Colors

All values are paper-theme values. In code they exist only as CSS variables `--wd-color-<role>`
(`src/styles/tokens.generated.css`) and Tailwind colours (`bg-surface`, `text-ink`, `border-ink`,
`bg-highlight-yellow` …) that point at those variables. No component contains a hex/rgb value
(`pnpm lint` → `scripts/check-design.mjs`).

| Token | Value | Used for | Never for |
|---|---|---|---|
| `canvas` | `#fbf7ee` | app paper, board background under the dot grid | — |
| `surface` | `#fffdf8` | cards, detail panel, dialogs, toasts, secondary buttons | large tinted areas |
| `surface-sunken` | `#f3eee2` | columns, sidebar (notebook spine), code blocks | cards |
| `ink` | `#26221f` | all text, small strokes (icons, dots, ticks) | — (no `#000`) |
| `ink-muted` | `#6b635a` | captions, counts, placeholders, timestamps, input underline | headings |
| `ink-faint` | `#a59c8f` | dot grid, secondary rules, Pending ("pencil") dot | **any text** (2.5:1) |
| `on-ink` | `#fbf7ee` | text/icons on an ink fill | — |
| `on-highlight` | `#26221f` | text on a highlighter swash (always ink in paper) | — |
| `line` | `#26221f` | frame strokes: cards, buttons, panels, dialogs, menus, chips, avatars, the spine edge (= ink in paper) | text |
| `field-line` | `#26221f` | the frame of a box you type in (the editor's and the Updates composer's textareas); ≥ 3:1 on `canvas` and `surface`, because it is the box's only edge (= ink in paper) | decoration |
| `primary` / `on-primary` | `#26221f` / `#fbf7ee` | primary-button fill and its label, a switch that is on, the focus outline (= ink / on-ink in paper) | text on paper |
| `accent` | `#ffe27a` | "this one": the selected nav item, tab, chip or tool, a focused field, prose headings, `.mark-under`, text selection (= highlight-yellow in paper) | a palette role (columns, types keep `highlight-yellow`) |
| `highlight-yellow` | `#ffe27a` | Waiting confirm, role `yellow` | backgrounds of whole regions; "selected" (that is `accent`) |
| `highlight-blue` | `#a9d4ff` | Inprocess, role `blue` | " |
| `highlight-green` | `#b6e3b0` | Done, role `green` | " |
| `highlight-pink` | `#ffb8c6` | role `pink` | " |
| `highlight-orange` | `#ffc98a` | role `orange` | " |
| `highlight-pencil` | `#e4ded2` | badge swash for role `pencil` (graphite) | " |
| `highlight-red` | `#ffb3a7` | badge swash for role `red` | " |
| `tint-yellow / blue / green / pink / orange / red` | `#fff2c6` `#ddedfb` `#e2f3db` `#ffe1e4` `#ffe8cc` `#ffdfd8` | task card background in a column of that role (40 % of the highlighter on `surface`) | swashes, anything but cards |
| `pen-blue / green / red / orange` | `#1d5fa6` `#2b7334` `#b8382c` `#a8530f` | strokes and text drawn in a drawing in role `blue` / `green` / `red` / `orange` (Drawings) | UI chrome |
| `status-red` | `#d9483b` | Blocking dot, destructive icon strokes | text (3.98:1 on canvas) |
| `danger` | `#b3372b` | error messages, "Delete" labels | fills |
| `shadow` | `#26221f` | hard offset shadows | — |
| `scrim` | `#26221f59` | modal backdrop | — |

### Palette roles (data `Color`) → tokens

Columns and task types store a palette **role**, never a colour. The UI maps it:

| Role | Swash behind text (badge) | Status dot fill | Card wash (task in that column) | Default column |
|---|---|---|---|---|
| `pencil` | `highlight-pencil` | `ink-faint` | `surface` (uncoloured) | Pending |
| `blue` | `highlight-blue` | `highlight-blue` | `tint-blue` | Inprocess |
| `yellow` | `highlight-yellow` | `highlight-yellow` | `tint-yellow` | Waiting confirm |
| `green` | `highlight-green` | `highlight-green` | `tint-green` | Done |
| `pink` | `highlight-pink` | `highlight-pink` | `tint-pink` | — |
| `orange` | `highlight-orange` | `highlight-orange` | `tint-orange` | — |
| `red` | `highlight-red` | `status-red` | `tint-red` | Blocking |

Every dot also has a 1.5px `ink` outline, so even the pale yellow dot is visible on paper (non-text contrast
comes from the outline, ≥ 14:1).

### Palette roles in drawings

Elements of a drawing (Drawings module) store roles too, so a drawing follows the theme like the board does:

| Role | Stroke and text | Fill (shapes) |
|---|---|---|
| `ink` | `ink` | — |
| `pencil` | `ink-muted` | `highlight-pencil` |
| `blue` | `pen-blue` | `highlight-blue` |
| `green` | `pen-green` | `highlight-green` |
| `red` | `pen-red` | `highlight-red` |
| `orange` | `pen-orange` | `highlight-orange` |
| `yellow` | — | `highlight-yellow` |
| `pink` | — | `highlight-pink` |

The highlighter tool draws with the fill column (behind every other element, like a swash behind a word). A fill
is the user's choice, so text in a colour other than `ink` over a fill is not contrast-checked; the default text
colour is `ink`.

### Contrast (WCAG 2.x, computed by `scripts/check-contrast.mjs`, part of `pnpm lint`)

Minimum for every text/background pair is 4.5:1. Values from the generated tokens:

| Text | Background | Ratio |
|---|---|---|
| ink | canvas | 14.76 |
| ink | surface | 15.52 |
| ink | surface-sunken | 13.63 |
| ink-muted | canvas | 5.52 |
| ink-muted | surface | 5.81 |
| ink-muted | surface-sunken | 5.10 |
| on-ink | ink | 14.76 |
| on-primary | primary | 14.76 |
| on-highlight, ink | accent | 12.33 |
| on-highlight | highlight-yellow | 12.33 |
| on-highlight | highlight-blue | 10.18 |
| on-highlight | highlight-green | 10.97 |
| on-highlight | highlight-pink | 9.71 |
| on-highlight | highlight-orange | 10.50 |
| on-highlight | highlight-pencil | 11.78 |
| on-highlight | highlight-red | 9.21 |
| danger | canvas | 5.61 |
| danger | surface | 5.91 |
| danger | surface-sunken | 5.19 |
| pen-blue / green / red / orange | canvas | 6.06 / 5.45 / 5.40 / 5.02 |
| pen-blue / green / red / orange | surface | 6.38 / 5.73 / 5.67 / 5.28 |

Card washes (`tint-*`) carry the card's title in `ink` (≥ 12.6) and its source in `ink-muted` (≥ 4.72); the
script checks both for every wash. The focus outline (`primary`) is checked as a non-text pair (≥ 3:1) on `canvas`,
`surface` and `surface-sunken`, and a textarea's frame (`field-line`) on `canvas` and `surface`. `accent` is often the
only sign of the selected item (a nav item, a drawing tool), and hover paints `surface-sunken`; so the script also
wants `accent` to differ from `canvas`, `surface` and `surface-sunken` by ΔE (CIE76) ≥ 30 (paper: 48–52).

Consequences: placeholders use `ink-muted` (not `ink-faint`, which the brief suggested but measures 2.53:1);
`status-red` is a stroke/dot colour only and red text uses `danger`.

### Night theme (dark mode)

The same notebook on dark paper, chosen in Settings → Appearance (System / Light / Dark; System follows the
computer). Values live in `src/styles/themes.css` under `[data-theme='night']`; `<html data-theme>` is `paper` or
`night`, and any element may carry `data-theme` to show the other theme inside it (the Appearance previews do).

| Token | Night value | Note |
|---|---|---|
| `canvas` | `#23201c` | warm near-black paper |
| `surface` | `#2f2a25` | cards and dialogs sit *lighter* than the page |
| `surface-sunken` | `#191714` | columns and the spine sit darker |
| `ink` | `#ece5d8` | chalk-cream, never pure white |
| `ink-muted` | `#aaa194` | |
| `ink-faint` | `#5c554c` | dot grid, spine holes, Pending dot |
| `on-ink` | `#23201c` | the primary button is a cream fill with dark text |
| `line` / `field-line` / `primary` / `on-primary` / `accent` | `#ece5d8` / `#ece5d8` / `#ece5d8` / `#23201c` / `#7a5a0a` | = ink, ink, ink, on-ink and the deep yellow |
| `on-highlight` | `#ece5d8` | = ink: highlighters are deep tones, text on them stays light |
| `highlight-yellow / blue / green / pink / orange / pencil / red` | `#7a5a0a` `#2d5079` `#31603a` `#763a50` `#76491b` `#4a443c` `#7a352c` | deep highlighter tones |
| `tint-yellow / blue / green / pink / orange / red` | `#42361e` `#2e353e` `#303a2b` `#442f32` `#443322` `#462d27` | card washes: 30 % of the deep highlighter on night `surface` (26 % for yellow), the most that keeps `ink-muted` ≥ 4.5:1 |
| `pen-blue / green / red / orange` | `#86b8f0` `#8fd096` `#ff8f80` `#f2a75e` | light inks: ≥ 6.4:1 on canvas and surface |
| `status-red` | `#ee6b5b` | |
| `danger` | `#ff9384` | |
| `shadow` | `#050404` | hard shadows stay dark; the lifted surfaces make them visible |
| `scrim` | `#050404b3` | |

Why deep highlighters instead of bright ones with dark text: a swash often sits behind plain `ink` text that is only
partly on it (`.mark-under`, a focused field, prose headings, links), so its text colour cannot change with the swash.
With deep tones, light ink reads on the swash and on the paper around it. On night paper a focused field's swash stays
below the text (`--wd-field-mark`: 0.4em instead of 0.95em) so the grey placeholder keeps its contrast.

`scripts/check-contrast.mjs` checks every pair above in both themes, plus `ink` on each highlighter. Night minimums:
ink on canvas 12.95, ink-muted on surface 5.57, ink on highlight-yellow 5.09, danger on surface 6.60.

## Typography

Families (all bundled with the app through `@fontsource/*` — no network fonts; CSP `font-src 'self' data:`):

- **Patrick Hand** 400 — module titles, column names, button labels, badges, section headings, pencil notes.
- **Nunito** 400 / 600 — card titles, descriptions, inputs, captions, prose.
- **JetBrains Mono** 400 — inline code and code blocks.

Vietnamese check (string "Đặng Thuỳ Trâm ưỡn ẹo ở Huế", checked with fontkit against the woff2 files the app imports,
simulating the browser's `unicode-range` selection): **all three families have every glyph in NFC** — the
`vietnamese` subset file supplies ặ ỳ â ư ỡ ẹ ở ế, `latin-ext` supplies Đ. The fontsource subsets do **not** map the
combining marks U+0302, U+0306, U+031B used by decomposed (NFD) input, so the UI normalises every string to NFC at
the API boundary (`src/lib/api.ts`). No fallback font was needed.

Chinese (the UI is also in Simplified Chinese, and content can be): none of the three families has CJK glyphs, and a
CJK webfont would add megabytes per weight, so every stack falls back to the system's Simplified Chinese font —
`PingFang SC` (macOS), `Microsoft YaHei` (Windows), `Noto Sans CJK SC` (Linux, package `fonts-noto-cjk` or similar;
without a CJK font Linux shows boxes). Latin letters and digits keep the bundled family. Naming the SC fonts also
keeps Han characters from taking Japanese glyph shapes when the surrounding text is not tagged Chinese.

| Style (`wd-text-*`) | Family | Size / line-height | Weight | Use |
|---|---|---|---|---|
| `module-title` | Patrick Hand | 28 / 1.15 | 400 | module name in the header ("Board", "Settings") |
| `section-title` | Patrick Hand | 22 / 1.2 | 400 | settings sections, dialog titles, empty-state sentence |
| `column-title` | Patrick Hand | 20 / 1.2 | 400 | column names |
| `label` | Patrick Hand | 17 / 1.2 | 400 | buttons, field labels, sidebar items |
| `badge` | Patrick Hand | 15 / 1.1 | 400 | type badge |
| `pencil-note` | Patrick Hand | 16 / 1.2 | 400 | task counts, small handwritten hints (`ink-muted`) |
| `card-title` | Nunito | 15 / 1.35 | 600 | card title, detail-panel title field |
| `body` | Nunito | 14 / 1.5 | 400 | inputs, lists, settings rows |
| `body-strong` | Nunito | 14 / 1.5 | 600 | emphasis in rows |
| `caption` | Nunito | 12 / 1.4 | 400 | source line, timestamps, helper text |
| `initials` | Nunito | 11 / 1 | 600 | avatar initials |
| `prose` | Nunito | 16 / 1.6 | 400 | rendered markdown (max width `prose` = 720px) |
| `prose-h1..h3` | Patrick Hand | 28 / 23 / 19 | 400 | markdown headings, with a yellow swash under the text |
| `code` | JetBrains Mono | 13 / 1.5 | 400 | code |

Principles: handwriting never for paragraphs or anything longer than a line; only weights 400 and 600 (a theme may
set its titles' weight, `--wd-font-title-weight`); no letter-spacing tricks; no rotated text.

The three families are roles (`--wd-font-hand`, `--wd-font-body`, `--wd-font-mono`): `scripts/tokens.mjs` emits paper's
stacks above as their values and the `.wd-text-*` styles read them, multiply the `hand` role's sizes by
`--wd-font-hand-scale` (1 in paper; a theme with a plain face in that role reads larger, so it sets ≈ 0.8) and take
the titles' weight (module, section and column titles, prose headings) from `--wd-font-title-weight`. Themes →
Type lists each theme's families.

## Layout

- **App shell**: sidebar (`spacing.sidebar` = 212px, the notebook spine) + main area. The sidebar holds the app
  name with the notification bell beside it, the registered modules, then Trash and Settings at the bottom.
- **Module header**: `module-title` on the left (on the board, the board switcher), search, filters, sort; the
  single primary button ("New task") on the right. 16px gutters.
- **Board**: columns side by side, `spacing.column` = 288px wide, 16px gap, the row scrolls horizontally. Each
  column scrolls vertically on its own. The board area shows a 20px dot grid (`ink-faint`).
- **Detail panel**: right side sheet, `spacing.panel` = half the window, never narrower than 640px (wide enough for a
  description to read as prose; DECISIONS D98), full height, slides over the board (160 ms in; 150 ms out when another task takes its place).
- **Dialogs**: centred, `spacing.dialog` = 440px wide, scrim behind.
- **Prose**: max 720px.
- Spacing scale (4px base): 2, 4, 6, 8, 12, 16, 20, 24, 32, 40, 48, 64, 96, plus widths 128–288 for fields and
  controls (`control` 36px, `control-sm` 32px). Card padding 12, column padding 12,
  gaps between cards 12, between columns 16.

## Elevation & Depth

Paper has no blur. Three shadow levels, all `ink` (`shadow` token), offset down-right, no blur (the values of
`--wd-shadow`, `--wd-shadow-lift`, `--wd-shadow-press`; another theme gives its own, see Themes):

| Tailwind | Value | Use |
|---|---|---|
| `shadow-sketch` | `3px 3px 0 shadow` | cards, buttons, panel, dialogs, toasts at rest |
| `shadow-sketch-lift` | `4px 4px 0 shadow` | hover (with `translate(-1px,-1px)` … card lifts 1px) |
| `shadow-sketch-press` | `1px 1px 0 shadow` | active/pressed (element moves 2px down-right) |
| `shadow-float` | = `shadow-sketch` | what floats over the page: menus, popovers, the task panel, dialogs, toasts, the drawing toolbars (a flat theme still gives these depth) |
| `shadow-none` | — | flat items (sidebar, columns, inputs) |

Surface ladder: `canvas` (board) → `surface-sunken` (column, spine) → `surface` (cards, panel, dialogs).
Overlays (panel, dialog) add the scrim; the panel itself keeps the hard shadow on its left edge.

## Shapes

- Cards, buttons, panels, dialogs, menus, toasts: one of `sketch-1..4`, chosen by `hashString(id) % 4` for data
  items (stable for that item) and fixed per component type for chrome (primary button `sketch-3`, secondary
  `sketch-1`, dialog `sketch-2`, detail panel `sheet`).
- Tall surfaces (the full-height detail panel) use `sheet`: the sketch radii would bulge on a 900px-tall box, so
  only the free left edge wobbles and the edges touching the window stay straight. Code blocks and other boxes
  whose height grows with content use `swash`.
- Badges: `swash` — a highlighter stroke behind the word.
- Avatars and dots: `blob` — a slightly uneven circle.
- Strokes: 2px ink on cards/buttons/panels; 1.5px on avatars, dots, chips, input underlines (Tailwind
  `border` = 2px, `border-thin` = 1.5px).
- No uniform `border-radius: 8px` style rounding anywhere.

## Components

- **Task card** — the wash of its column's role (`tint-<role>`; plain `surface` in a `pencil` column such as
  Pending), so a card's colour says where it stands at a glance; while dragged it takes the wash of the column it
  is over. 2px ink border, or in its priority's colour when it has one (the pennant's colours below; DECISIONS D97),
  `sketch-N` by id hash, `shadow-sketch`, padding 12. Content, top to bottom (DECISIONS
  D95): a row of marks — on My Board the project's icon, then the **priority pennant** (a 20px rough flag, inked,
  filled with its priority's colour and no word: Urgent `status-red`, High `highlight-red`, Medium
  `highlight-yellow`, Low `highlight-blue`; its name in the tooltip and for screen readers), then the type badge (one
  swash, the card's only highlighter) — left out when the card has none of them; the title (`card-title`, up to 3
  lines, then "…"); the source (`caption`, `ink-muted`, hostname + path and a link icon when it is a URL, up to 2
  lines, then "…"); the **field chips** (custom fields marked "Show on card" that have a value, in field order,
  wrapping: `caption` text, 1.5px `ink-muted` outline, `swash` radius, no fill, so they read on every wash in both
  themes; a select / multi-select option is its status dot + name — a dot, not a swash, so the type badge stays the
  card's only highlighter; a ticked checkbox is a rough ✓ + the field name; a date reads like the due date; number /
  text / link are "Name: value" with the name in `ink-muted`, truncated; the full value in the tooltip); then a row:
  assignee avatars (max 3, then "+n") and the due date when set (a 12px rough calendar icon + the short localised
  day, "12 Dec" — with the year when it isn't this year — in `caption`, `ink-muted`; never coloured, no overdue state
  yet; the start date stays in the panel). Hover lifts 1px with `shadow-sketch-lift`; active presses to
  `shadow-sketch-press`. While dragging, the overlay copy tilts 2° and the original slot becomes a dashed `ink-faint`
  outline. At rest a card is never rotated. No description on the card.
- **Column** — `surface-sunken`, no full border, `sketch-2` corners. Header: status dot (role fill + ink outline),
  name in `column-title`, a rough.js underline under the name, the count beside it as a `pencil-note` in
  `ink-muted` ("3", or "2 / 5" when a filter hides cards), "+" and "⋯" icon buttons. Empty column: a small rough
  arrow + handwritten hint. A done column (its ⋯ menu: "Done column", whose tasks get no due-date reminders) shows
  a small rough check after its name. A column renders its first N cards in the current sort (N = "Tasks shown" in its ⋯ menu:
  1–500, default 20, kept on this computer per column); a `pencil-note` "Loading more…" at its foot renders the next
  N when it scrolls into view, and filters, search, sort or a board change start again at N. The count always covers
  every card, rendered or not.
- **Buttons** — primary: `ink` fill, `on-ink` label (`label` style), sketch border, hard shadow; exactly one per
  screen ("New task" on the board; a modal dialog counts as its own screen, so "Create task" in the quick-create
  dialog is primary while the scrim covers the board). Secondary: `surface`, ink border, hard shadow. Quiet (icon) buttons: no
  border until hover (`surface-sunken` behind; `surface` when the button sits on a `surface-sunken` panel). Destructive actions are secondary buttons with `danger` label.
  Disabled: `ink-muted` label, no shadow, `cursor-not-allowed`.
- **Inputs** — no box: a 1.5px `ink-muted` underline like a ruled line. Focus: underline becomes 2px `ink` and a
  `highlight-yellow` swash appears behind the lower half of the text. Placeholder `ink-muted`. Selects share the
  look with a hand-drawn chevron. Textareas (editor) get a full sketch border in `field-line` because they are
  multi-line.
- **Type badge** — `badge` text on a `highlight-<role>` swash.
- **Avatar** — `blob` circle, 1.5px ink outline, `surface` fill, initials (`initials`). Initials use the first
  letter of the first and last word ("Đặng Thuỳ Trâm" → "ĐT").
- **AI app mark** — where the task panel and the Report name an AI app that created a task, wrote an update or moved a
  task: a 16px mark, before the name (after a "by …" phrase, where a picture goes), decorative since the name is
  always written. Claude's and Gemini's own logos are the only marks not drawn by hand, each in one pen colour
  (`pen-orange`, `pen-blue`) so it reads on every theme, and in the text's colour on a swash (the Report's selected
  author); Codex and ChatGPT get a hand-drawn sparkle in ink. A board member is never marked (D129).
- **Chips (assignees input)** — `surface`, 1.5px ink outline, `swash` radius, × to remove; typing a new name and
  pressing Enter creates the person.
- **Detail panel** — right sheet, `surface`, `sheet` radius (wobbly left edge), `shadow-sketch`; fields stacked with `label`
  captions; autosave on blur; Delete (→ Trash) at the bottom as a destructive secondary button. Order: Title; **Status** (the
  task's column as a native select of its board's columns — choosing one moves the task to that column's top, D136);
  Type; Priority; **Start date | Due date** (side by side: native date fields in the ruled-line input look, the browser's own
  picker; empty clears; each saves alone on blur or Enter; a half-typed date keeps the saved one; the start date's
  picker stops at the due date and the other way round; a core error — e.g. the start after the due date — shows as
  the usual error toast and the field goes back to the saved day); the task's **custom fields**; Assignees;
  Description; **Source** under it (its `label` caption, the link field with its open-link button, then the "Show /
  Add source detail" button on the same line, wrapping below it when the column is narrow; D120); Updates; created /
  updated captions + Delete.
  - *Layout* (DECISIONS D98) — one column while the panel's body is narrower than 700px (a panel under about 744px).
    From there the title spans the top, the description, source and updates fill the left column, and the properties
    (each label above its control), the created / updated captions and the status history sit in a
    `spacing.panel-side` (288px) column on the right. The switch follows the panel's own width (a container query), not the window's.
  - *Custom fields* (Notion-like properties) — one row per active field, in the order set in Settings: on the left
    the kind's rough icon (16px) + the name in `body`, `ink-muted`, 160px wide; on the right the value, saved on its
    own. Text / number / link: the ruled-line input (blur or Enter saves, empty clears, "Empty" placeholder; a number
    that isn't one goes back); a link gets a quiet open-link button (system browser). Date: the same native date field
    as the task dates. Checkbox: a rough checkbox (unticked is saved as "no", not as empty). Select: the chosen option
    as a type-badge swash in a ruled-line trigger with the chevron; a popover lists the options as swashes (✓ on the
    chosen one) and **Clear**. Multi-select: every option as a small `swash` chip — chosen ones on their
    `highlight-<role>` with an ink outline, the others a dashed `ink-muted` outline — click toggles. A value that is
    not saved goes back, with the error toast. Under the rows a quiet "+ Add field" link opens Settings → Board →
    Fields.
  - *Closing.* Escape, the × button, or a press anywhere outside the sheet (board, columns, header, sidebar). A press
    on a card does not close it: a click opens that card instead, a press + move is a drag and changes nothing. Presses
    in things drawn elsewhere for the moment — dialogs, popovers, menus, toasts (`data-layer`) — keep it open, and a
    modal dialog over the board shields it entirely. The field being edited saves first (it is blurred before the
    panel closes or switches), so no edit is lost. After an outside press focus stays where the press put it; after
    Escape / × it returns to the card.
  - *Switching.* With the panel open, clicking another card slides the old sheet out to the right (150 ms, fades),
    then the new one slides in (the usual 160 ms). Clicking the open card does nothing. With
    `prefers-reduced-motion: reduce` the switch is instant (no slide either way).
  - *Updates* (below the description) — the task's timeline. On top a composer: a multi-line field with the editor's
    full sketch border ("What happened? Ctrl+Enter adds it."), under it **When** (`pencil-note` label + a
    `datetime-local` ruled-line field that shows the current time until changed) and **Add update** (small
    secondary button — the screen's primary stays "New task"; disabled while the text is empty); Ctrl/Cmd+Enter adds.
    An unsent text is kept per task while the app runs. Below, the entries newest first on a timeline: a 1.5px
    `ink-muted` rule with a `blob` dot (1.5px ink outline, `surface` fill) per entry; each entry shows its moment
    ("12 Dec 2026, 14:30", localised) and the author when there is one ("· Trâm") as a `pencil-note` in `ink-muted`,
    then the text in `body` (plain text, line breaks kept). Click (or Enter) edits in place: the When field and the
    text field; Enter or leaving both saves (only what changed), Shift+Enter is a new line, Escape cancels without
    closing the panel. A quiet trash button deletes at once; the toast "Update deleted" offers Undo. No updates: one
    `ink-muted` line, "No updates yet".
- **Dialogs** — `surface`, `sketch-2`, `shadow-sketch`, title in `section-title`; Escape closes; focus is trapped
  and returns to the opener.
- **Board switcher** — the board's `module-title` is a button: the current board's name and a hand-drawn chevron.
  Its menu (`surface`, sketch border, hard shadow) lists "My board", then the projects, each with a people icon and
  its member count as a `pencil-note` ("not synced yet" while unregistered), the current one on a
  `highlight-yellow` swash; then "New project…" and, for a project, "Share & settings…". In the local profile the
  menu holds only "My board" and a `pencil-note` that projects need sign-in, linking to Settings → Account.
- **Share & settings dialog** — the project's name (owner: editable), Members (avatar, name, email, role as a
  `pencil-note`, × for the owner to remove an editor), "Invited, not joined yet" (address, when, × to cancel), then
  for the owner "Invite by email" with an `ink-muted` note that Workdesk sends no email; at the foot "Delete
  project…" (destructive; confirmed by typing the name) for the owner, "Leave project" (destructive, warns that
  unsynced changes are lost) for an editor. Command errors are shown verbatim (D3); `offline` reads "needs a connection".
- **New project / Move to project dialogs** — one field (the name) or one choice (the target board) and a primary
  button; moving says the original goes to this board's trash.
- **Sort control** (board header, after the type / assignee filters) — "Sort by" as a `pencil-note` in `ink-muted`,
  then a select in the filters' look (ruled line, hand-drawn chevron, 128px): **Due date** (default), Title, Created,
  Updated, Manual, then a "Fields" group with the active custom fields that have one value to order by (number, date,
  text, link, select, checkbox — not multi-select): tasks with a value first, ascending (numbers, days, text like
  titles, select in option order, ticked before unticked), then the ones without, newest update first. Stored as
  `field:<id>`; while that field is deleted or unknown the board sorts by due date (the stored choice stays, so
  restoring the field brings it back). It orders the cards inside every column: due date = dated tasks soonest first, then the rest by
  last update, newest first; title = A→Z, Vietnamese-aware, ignoring case and accents; created / updated = newest
  first; ties by drag order, then id. Manual is the drag order. The choice belongs to this computer (localStorage
  `workdesk.board.sort`), not to the account. In a sorted mode cards don't make room while one is dragged inside its
  own column (a drop there changes nothing and the card returns to its sorted place); dropped in another column the
  card moves there and the sort decides where it shows. Manual drags work as always; keyboard drags follow the same
  rules. Search and filters work with every sort.
- **Sidebar** — `surface-sunken` with a 2px ink right edge and a column of punched "holes" (ink-faint rings) like a
  notebook spine. Items: rough icon + `label`; the selected item gets a `highlight-yellow` swash behind the label.
  No sync state here: it lives in Settings → Account, and a problem the user must act on comes through the bell.
- **Notification bell** — a quiet icon button beside the app name (on top when the sidebar is narrow) with a
  `highlight-red` count badge ("9+" at most). It opens a popover (≈380px, `surface`, sketch border, hard shadow):
  "Notifications" in `section-title`, "Mark all as read" (quiet, disabled when nothing is new), and tabs All /
  Invitations / Updates / Due, each with its count (current tab on a `highlight-yellow` swash). Rows: a rough
  icon, a `highlight-red` "New" mark while unread, the text in `body`, details as `pencil-note`s (time, board, the
  column as its badge, the due day). Invitations have Join / Decline (secondary; Decline confirms); Due groups
  Overdue / Today / Tomorrow and a row opens its task; Updates show "Update ready" with "Restart now" (primary) and
  the release notes as Markdown, about five lines with "Show more". Each tab has its own empty state. New
  invitations also raise one toast ("2 new invitations", with View).
- **Trash** (sidebar, above Settings) — `module-title` "Trash", chips All / Board / Notes with counts (the current
  chip on a `highlight-yellow` swash; one chip per registered trash source), a search field, and "Empty trash"
  (destructive secondary) on the right. Rows are sketch cards in a centred column: kind icon, title, a one-line
  snippet, then "‹board or Notes› · deleted ‹when›" as a `pencil-note`; Restore (secondary) and Delete forever
  (destructive secondary). A click unfolds a read-only preview under a dashed rule. Emptying confirms with the
  count and warns when shared projects' items are among them.
- **Focus** — keyboard focus is always a 2px **dashed** `ink` outline, offset 2px (`:focus-visible`).
- **Empty / error / loading states** — a small rough.js drawing (≈ 96px), one handwritten sentence
  (`section-title`), an optional `body` detail in `ink-muted`, and one action button. Never a blank area.
- **Markdown editor** (shared, `src/components/editor/`) — reads as prose; click or Enter turns it into a textarea;
  blur saves; links open in the system browser; raw HTML is never rendered; task-list checkboxes are rough.js boxes.
  Two variants: `panel` (a field among others: the task description) and `page` (a whole note: the textarea uses
  the prose size, opens as tall as the text it replaces without moving the page, and the caret lands on the word
  you clicked in the rendered text). Escape leaves the textarea.
- **Notes** — two panes. Left, the note list: a `surface-sunken` column (`sketch-2`, 256px, 288px from `xl`) that
  scrolls on its own, with the count as a `pencil-note` on top. A row is the title (`card-title`, one line), two
  lines of plain-text snippet (`caption`, `ink-muted`) and the edited time (`pencil-note`); a pin icon when pinned;
  the selected row is a `surface` card with a sketch border. Up / Down / Home / End move through the list. Right,
  the open note as a page (`max-w-prose`): the title is a borderless field in `prose-h1`, edited in place like a
  file name (Enter or leaving it saves, Escape puts it back; ruled line on hover, the focus swash while typing);
  beside it quiet icon buttons Pin (a yellow swash when pinned), Export .md, Move to trash; under it a
  `pencil-note` line ("Edited 5 min ago · Pinned", "Saving…", or "Could not save the note" in `danger`); then the
  body in the `page` editor, saved as you type (debounced) and on leaving it. Header: module title, the Notes /
  Trash switch (the board's), search, **Import .md** (secondary) and **New note** (the screen's primary; `N`).
  The trash shows the same two panes, read-only, with Restore and Delete forever on the page and Empty trash on
  the list.
- **Tools** — two panes, like Notes. Left, the tool list: the same `surface-sunken` column (`sketch-2`, 256px, 288px
  from `xl`) with the tools under their group's name (`pencil-note`, `ink-muted`; groups in the order Converters,
  Text, Encoders / Decoders, Formatters, Generators, Graphic, Testers, an empty group left out); a row is the tool's
  name in `body` (its description in the tooltip), the open one a `surface` card with a sketch border; Up / Down / Home
  / End move and open. At its foot, behind a dashed `ink-faint` rule, a `caption` saying nothing typed here is saved
  or sent. Header: module title and the search (name, description and keywords, accents ignored). Right, the open tool
  scrolls on its own: its name in `section-title`, a one-line description in `body` / `ink-muted`, a wrapping row of
  options (each named by a `pencil-note`: few choices as the Board / Trash switch's tabs, many in a ruled-line select,
  on / off as a switch with its name beside it), then the panes. A text pane: the `label` caption, its size as a
  `pencil-note` ("136 characters · 1 line"), quiet text buttons on the right (Paste, Example, Clear on an input; Copy
  on an output; a tool may add its own, an icon with a tooltip when the row is short of room), then a textarea in
  `code` (spell check off) with the editor's full border in `field-line` and `swash` corners: `surface` for an input,
  `surface-sunken` for a read-only output; long lines wrap, except for code, which scrolls. Code in a tool is drawn
  without the code font's ligatures (`>=` stays two characters), since what is shown is what gets copied. An error
  shows under the input in `danger` ("Line 1, column 8: …", saying how to fix it) and the input's border turns
  `danger`; a hint shows there in `ink-muted` otherwise. Input and output sit side by side from `xl`, one above the other below it. The one
  primary button of a tool is its main action when it has one ("Generate"); most tools update as you type and have
  none. A tool that takes files says so beside its Open button ("or drop an image here, or paste one"); while files
  are dragged over it, a `surface-sunken` panel with a dashed `primary` border and "Drop to open" covers its input.
  Images sit on `surface-sunken`, whole (`object-contain`); a QR code is always black on white, whatever the theme,
  since scanners need it.
- **Toasts** — bottom-right, `surface`, sketch border, hard shadow; errors start with a `status-red` dot and use
  `danger` for the title.
- **Update banner** — a toast-like card: "Workdesk x.y.z is ready" with "Restart now" (secondary with a yellow
  swash — the screen's primary button stays "New task") and "Later".
- **Settings** — `module-title` plus a row of tabs (Account, Appearance, one per module with settings, Claude, About)
  styled like the board's Board / Trash switch: `label` text, the selected tab on a `highlight-yellow` swash; a dashed
  `ink-faint` rule under the row. Tabs follow the ARIA tabs pattern (arrow keys, Home / End).
- **Fields** (Settings → Board, after Types) — the board's custom task fields, one row each: the kind's rough icon
  (20px), the name as a ruled-line input (rename on blur or Enter; empty puts the name back), the kind as a
  `pencil-note` (wide screens), **Options ⌄** for select kinds (a fixed slot so the names line up), a **Show on card**
  switch, quiet ↑ / ↓ to reorder, a quiet trash. Options open under the row behind a dashed `ink-faint` rule: each
  option is a status dot (click → the palette swatches), its name (rename on blur), × to remove, and "New option" +
  **Add option**; new options take the next palette role in turn. Every option change saves the whole list. Under the
  list: name + kind + **Add field** (secondary); the core's refusal (50 fields at most, a name already used) shows
  under the name in `danger`. Delete asks first ("Its values are kept"); deleted fields sit in a collapsed
  "Deleted fields (n)" list with **Restore**, which brings the field and its values back.
- **Theme picker** (Settings → Appearance) — a radio group of seven small boards drawn with the real tokens of each
  theme (System is split down the middle; then Light, Dark, Indigo, Blueprint, Nocturne, Whiteboard); the selected
  one gets an `ink` frame, the theme's shadow and the label swash. Arrow keys move through all seven.
- **Drawing canvas** (Drawings module) — an infinite sheet of `canvas` paper with the board's 20px dot grid (or
  blank), laid out like a whiteboard: the tool bar floats at the top centre (a `surface` island, 2px ink border,
  `sketch-2`, hard shadow; the active tool on a `highlight-yellow` swash), the properties of the selection or of the
  active tool in an island on the left, zoom and undo / redo at the bottom left. Elements are SVG: shapes and arrows
  drawn with rough.js from the element's stored `seed` (sloppiness 0 = clean lines, 1–2 = hand-drawn), freehand
  strokes with perfect-freehand, text in `Patrick Hand` (hand), `Nunito` (normal) or `JetBrains Mono` (code). Colours
  are palette roles (Colors → Palette roles in drawings). Selection: a dashed `ink` frame with square 8px `surface`
  handles outlined in ink; connection points are small `ink` circles shown on hover. Exports (SVG / PNG) always use
  the paper values.

## App icon

`app-icon.svg` (1024 × 1024) is the source of every icon the app ships and of the website's favicon. It is a small
kanban board on a dark warm-grey tile: three columns of hand-drawn highlighter cards (`highlight-yellow`, `-orange`, `-pink`;
`-blue`, `surface`; `-green` with an ink tick) with a 10px `ink` outline and a hard near-black shadow, on a rounded
tile (880 × 880, radius 200, a top-to-bottom gradient from `#5a5148` to `#3a342e`) with a lighter `#776b60` rim so it
stays apart from a dark taskbar or dock. A filled tile reads the same on every background; at 16px the cards are
colour blocks on dark, which is still the board.

To change it, edit `app-icon.svg`, then from `app/`: `pnpm tauri icon ../app-icon.svg` (it also writes `android/` and
`ios/` folders the app doesn't use: delete them), and copy `src-tauri/icons/icon.ico` to `site/favicon.ico`,
`32x32.png` to `site/assets/img/icon-32.png` and `128x128@2x.png` to `site/assets/img/icon-256.png`.

## Themes

A theme is a whole style, not only a palette (DECISIONS D126). It is a block of variable values under
`[data-theme='<name>']` in `src/styles/themes.css`; no component knows which theme is on. Every element that names a
theme first gets paper's values (`tokens.generated.css` and the style block at the top of `themes.css` both match
`[data-theme]`), then its own block, which lists only what differs. So a preview of one theme inside another never
inherits the outer theme.

Variables a theme may set:

| Variable | Paper | What it changes |
|---|---|---|
| `--wd-color-*` | the Colors table | every colour role |
| `--wd-radius-sketch-1..4`, `-swash`, `-blob`, `-sheet` | the wobbly shapes | corners; a clean theme sets one radius for all four sketch shapes |
| `--wd-button-radius` | `initial` (each button keeps its sketch shape) | one radius for every button (Indigo and Whiteboard: pills) |
| `--wd-font-hand` / `-body` / `-mono` | Patrick Hand / Nunito / JetBrains Mono | the three font roles |
| `--wd-font-hand-scale` | `1` | the `hand` role's sizes |
| `--wd-font-title-weight` | `400` | titles and prose headings |
| `--wd-tracking` | `normal` | letter-spacing of the page |
| `--wd-border` / `--wd-border-thin` | `2px` / `1.5px` | Tailwind `border` / `border-thin`, `.sketchy`, buttons, field lines |
| `--wd-shadow` / `-lift` / `-press` | `3px 3px 0` / `4px 4px 0` / `1px 1px 0` in `shadow` | `shadow-sketch*`, `.sketchy`, buttons |
| `--wd-shadow-float` | `= --wd-shadow` | `shadow-float`: menus, popovers, panels, dialogs, toasts (Blueprint: a soft shadow, its tiles stay flat) |
| `--wd-lift` / `--wd-press` | `-1px` / `2px` | how far a pressable item moves on hover / press |
| `--wd-mark` / `--wd-heading-mark` / `--wd-field-mark` | `0.5em` / `0.35em` / `0.95em` | how high the accent swash reaches (`.mark-under`, prose headings and title fields, a focused field) |
| `--wd-focus-style` | `dashed` | the focus outline's line (its colour is `primary`) |
| `--wd-grid-dot` / `--wd-spine-hole` | `ink-faint` | the board's dot grid and the sidebar's spine holes (`transparent` hides them) |
| `color-scheme` | `light` | the browser's own controls |

The code knows two things per theme (`THEMES` in `src/stores/theme.ts`): whether it is dark (the native window
follows) and whether it is a **sketch** theme. In a clean theme rough.js draws the same doodles as one exact stroke
at ¾ of the width (`components/sketch/rough.tsx`). Drawings keep their own sloppiness: it belongs to the drawing,
and exports always use paper.

| Theme | After | Page | Type (hand / body / mono) | Shape | Depth |
|---|---|---|---|---|---|
| **Paper** (Light) | — | cream paper, one ink | Patrick Hand / Nunito / JetBrains Mono | wobbly sketch shapes | hard 3px ink shadows |
| **Night** (Dark) | — | the notebook on dark paper | same | same | near-black hard shadows |
| **Indigo** | Stripe (`stripe` in design-md-library) | white cards on `#f6f9fc`, navy ink, one indigo (`#4f46e5`) | Inter (titles 300) / Inter / JetBrains Mono, scale 0.82 | 8px cards, pill buttons, 4px swashes, round avatars | soft blue-grey blur, a lift on hover |
| **Blueprint** | IBM Carbon (`ibm`) | white tiles on `#f4f4f4`, `#161616` ink, one blue (`#0f62fe`) | IBM Plex Sans / Plex Sans / Plex Mono, scale 0.82, tracking 0.16px | square everywhere (avatars and dots too) | flat tiles (hover draws a 1px darker rule); only what floats has a soft shadow |
| **Nocturne** | the Dracula colour scheme (MIT; not in the library) | `#282a36` slate, `#f8f8f2` ink, purple actions | JetBrains Mono / Inter / JetBrains Mono, scale 0.75 | 6px corners | soft dark shadows |
| **Whiteboard** | Miro (`miro`) | a light board with its dot grid, white cards, sticky-note pastels, near-black pill buttons, canary yellow for "this one" | Be Vietnam Pro (titles 500), scale 0.82 | 12px cards, pill buttons, round avatars | soft shadows |

All clean themes use 1px strokes, a solid focus outline, no swash on focused fields or (Indigo, Blueprint) headings,
and hide the spine holes; only Whiteboard keeps the dot grid. They are inspired by those systems, not copies: their
own names, a generic indigo instead of Stripe's, no logos or brand gradients, free fonts in place of Sohne and
Roobert. Every family is bundled through `@fontsource/*` with its Vietnamese subset (CSP `font-src 'self' data:`);
Chinese falls back to the system's SC font as in paper. Light and Dark are still what System switches between.

Each theme passes `check-contrast.mjs` (text ≥ 4.5:1, the focus outline and textarea frames ≥ 3:1, `accent` ΔE ≥ 30
from the backgrounds). A shadow a theme turns off is `0 0 #0000`, never `none`: Tailwind joins the value with its
ring shadows, and `…, none` is invalid, which would drop a ring too. The Don'ts below are the sketch
style's; a clean theme follows its source's instead — Indigo: one filled indigo button per screen, never indigo body
text; Blueprint: no rounded corners, no shadows on what lies on the page, one blue; Whiteboard: yellow only for "this one" and the app name,
never on buttons.

## Do's and Don'ts

Do

- Keep one stroke width (2px, 1.5px for small marks) and one ink colour for every border, icon and shadow.
- Use highlighters sparingly — at most one swash per card; a highlighter is behind text or in a dot, never a fill
  for a region.
- Keep text on highlighters `on-highlight` (ink).
- Pick `sketch-N` by id hash for data items so each item keeps its shape across renders.
- Draw doodles with rough.js using a fixed `seed` and memoise the generated paths.
- Respect `prefers-reduced-motion`: no lift, no press offset, no 2° tilt, no drawing animations, no panel slides.
- Give every icon button an `aria-label`; keep focus visible.
- Normalise strings to NFC (Vietnamese).

Don't

- No gradients (the board's dot grid `radial-gradient` is the one sanctioned exception), no blurred shadows (a clean
  theme's soft shadows live only in its `themes.css` block, never in a component).
- No uniform app-style rounded corners; no pill buttons (paper and night; a clean theme sets its radii in
  `themes.css`).
- No rotated text; the only rotation is the dragged card's 2° tilt.
- No handwriting font for paragraphs or long text.
- No emoji as icons; icons are rough.js strokes at the border's stroke width. (A project's icon is the user's own
  content and may be an emoji they picked — DECISIONS D88.)
- No rough.js on card borders and no SVG displacement filters over text (performance with hundreds of cards).
- No raw hex/rgb/hsl in components, no arbitrary Tailwind values for colour/radius/spacing (`bg-[#…]`, `p-[13px]`),
  no Tailwind default palette (the theme only contains tokens).
- No `ink-faint` or `status-red` text.

## Responsive Behavior

Desktop app; minimum window 900×600.

| Width | Behaviour |
|---|---|
| ≥ 1200px | sidebar 212px, panel half the window (at least 640px) overlaying the board's right side |
| 900–1199px | same; the board scrolls horizontally under the panel |
| < 900px | sidebar collapses to icons (labels hidden, still `aria-label`ed); the panel takes the full main area |

Targets: interactive controls are at least 32×32px (icon buttons) / 36px tall (buttons).

## Iteration Guide

1. Change tokens **here** (front matter), then regenerate:
   `DESIGN_MD_SKILL=<path to design-md-library skill> pnpm --dir app/ui tokens` — runs the skill's
   `scripts/tokens.py` (`--format css --prefix wd` and `--format tailwind`) and rewrites
   `app/ui/src/styles/tokens.generated.css` / `tokens.generated.cjs`. Both are checked in because the skill is not part
   of the repo. `pnpm --dir app/ui lint` re-checks contrast and the design rules.
2. A theme is a block of variable values under `[data-theme="<name>"]` in `src/styles/themes.css` (night changes
   colours only; Indigo … Whiteboard show the style variables, see Themes); no component changes.
   `check-contrast.mjs` picks it up on its own. Offering it to users also needs an entry in `THEMES` / `THEME_PREFS`
   in `src/stores/theme.ts`, the same name in `public/theme-boot.js`, its name in the strings, and its fonts imported in
   `src/main.tsx`.
3. New component: compose existing tokens; if a new role is needed add it here first with its contrast pair.
4. New module (Notes …): add an entry to `src/modules/index.ts`; reuse `components/editor`, the states, the
   panel and dialogs. Long text uses the `prose` style.
