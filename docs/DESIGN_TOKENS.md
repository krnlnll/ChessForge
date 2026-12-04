# Design tokens

All styling lives in `ui/styles.css` and reads CSS custom properties. Theme presets
(`ui/themes.ts`) and mod themes override the **semantic** tokens; components never
use raw colours or pixel values outside these tokens.

## Colour

Default (Grayscale) palette:

| token | value | role |
|---|---|---|
| `--ink` | `#111111` | near-black |
| `--paper` | `#ffffff` | white |
| `--g-50 … --g-900` | `#f5f5f5 #e5e5e5 #cfcfcf #9a9a9a #5c5c5c #4a4a4a #262626 #1a1a1a` | gray ramp |
| `--accent` | `#4d5b6e` | the single neutral accent (focus ring, active states) |

Semantic tokens (themeable): `--bg` app background · `--panel-bg` cards and drawers
· `--surface-2` hover/raised fill · `--panel-border` hairlines · `--text`, `--text-dim`,
`--text-inverse` · `--accent`, `--accent-2` (danger) · `--field-bg`, `--field-border`
· `--success`, `--info` · `--scrim` behind drawers and modals.

Contrast in the default theme (WCAG 2.x):

| pair | ratio |
|---|---|
| `--text` #111 on `--panel-bg` #fff | 18.9 : 1 |
| `--text-dim` #555 on #fff / on `--bg` #f5f5f5 | 7.5 : 1 / 6.8 : 1 |
| `--accent` #4d5b6e on #fff | 6.9 : 1 |
| board coordinates #262626 on dark square #a3a3a3 | 6.0 : 1 |
| primary button #fff on #111 | 18.9 : 1 |
| dark theme `--text` #f2f2f2 / `--text-dim` #a8a8a8 on #1a1a1a | 15.5 : 1 / 7.3 : 1 |

## Type

| token | value |
|---|---|
| `--font-display` | Space Grotesk Variable (headings, card titles, brand) |
| `--font` | Inter Variable (UI and body) |
| `--mono` | Cascadia Code / Consolas (FEN, scores, paths) |
| scale | `--fs-1` 12 · `--fs-2` 14 · `--fs-3` 16 · `--fs-4` 20 · `--fs-5` 28 · `--fs-6` 40 px |
| line height | `--lh-body` 1.55 · `--lh-tight` 1.1 |

## Space, radius, elevation, motion

| group | tokens |
|---|---|
| spacing (4 px base) | `--sp-1` 4 · `--sp-2` 8 · `--sp-3` 12 · `--sp-4` 16 · `--sp-5` 20 · `--sp-6` 24 · `--sp-8` 32 · `--sp-10` 40 · `--sp-12` 48 |
| radius | `--r-sm` 6 · `--radius` 10 (themeable) · `--r-lg` 16 · `--r-pill` 999 |
| elevation | `--sh-1` resting cards · `--sh-2` hover / expanded rail · `--sh-3` drawers, modals, toasts |
| motion | `--dur-fast` 120 ms · `--dur-base` 200 ms · `--dur-slow` 320 ms · `--ease` cubic-bezier(.2,.7,.2,1) · `--move-ms` piece animation (Settings → Board) |

`prefers-reduced-motion: reduce` shortens every transition to 1 ms.

## Board and overlays

`--sq-light --sq-dark --sq-border --coord --sq-line` squares · `--hl-last --hl-sel
--hl-check --hl-hover` highlights · `--target` legal-move dots/rings · `--mark-best
--mark-worst --mark-pv --mark-trail` analysis arrows · `--pc-accent --pc-gold`
piece-set accents. Each piece also gets `color` (team colour) and `--pc-outline`
(contrasting ink computed from it).

## Components (all in `ui/styles.css`)

| component | class / file |
|---|---|
| buttons | `.btn` + `.primary` `.ghost` `.icon` `.small` `.danger` |
| pill tags and toggle chips | `.tag`, `.chip[aria-pressed]` |
| cards | `.card`, `.card-head` |
| inputs, selects, sliders | native elements (styled), `Slider` in `ui/ui.tsx` |
| toggles | every `input[type=checkbox]` renders as a switch; `Toggle` in `ui/ui.tsx` |
| card-row pickers | `.cards` + `Pick` (`ui/ui.tsx`) |
| drawers, modals | `Drawer`, `Modal` (`ui/ui.tsx`) |
| accordion | `Accordion` (`ui/ui.tsx`) |
| tooltips | any element with `data-tip="…"` |
| toasts | `Toasts` (`ui/ui.tsx`) |
| tutorial spotlight | `ui/Tutorial.tsx`, `.tour-*` |

## Theme layers

The user mixes three independent layers plus optional custom colours:

- **background** — Grayscale (default), Grayscale dark, Ink, Newsprint, Carbon, Y2K maximal, Cyber-lime, Neon circuit, Vegetation · Aero, Candy, E-ink
- **buttons** — Pill (default), Square, Ink block, Soft, Hard shadow, Lime pill, Neon outline, Glossy gel, Candy, E-ink
- **board** — Graphite (default), Paper, Charcoal, Ink, Slate, Wood tones, Red & white, Marble & gold, Neon grid, Aqua & leaf, Meadow, E-ink
- **custom** — accent, light squares, dark squares (Themes → Custom colours)

**Black-and-white family** (`MONO` in `ui/themes.ts`): on first launch one combination of
these backgrounds, buttons, boards and the Minimal, Line, Lowpoly or Concrete piece set is drawn
at random and kept; Themes → "Random black and white" draws again. `ui/contrast.test.ts` checks
that dim text reaches 4.5:1 and coordinates 3:1 on dark squares for every member.

Piece sets are separate (Themes → Piece set): Minimal (default), Line, Lowpoly,
Ornate, Concrete, Deco, plus mod sets (`mods/README.md`, section e).

## Layer variables (what a mod theme or the theme editor sets)
| Layer | Variables |
|---|---|
| `background` | `--bg`, `--panel-bg`, `--surface-2`, `--panel-border`, `--panel-blur`, `--panel-shadow`, `--text`, `--text-dim`, `--text-inverse`, `--accent`, `--accent-2`, `--field-bg`, `--field-border`, `--font`, `--font-display`, `--radius`, `--sound-profile`, `--scrim` |
| `buttons` | `--btn-bg`, `--btn-text`, `--btn-border`, `--btn-radius`, `--btn-shadow`, `--btn-hover-bg`, `--btn-primary-bg`, `--btn-primary-text`, `--btn-transform` |
| `board` | `--sq-light`, `--sq-dark`, `--sq-border`, `--coord`, `--sq-line`, `--hl-last` |

More board overlays: `--hl-premove`, `--hl-box`, `--hl-key`; colour-blind marks `--cb-best`, `--cb-worst`, `--cb-pv`; move classes `--cls-brilliant` … `--cls-miss`.

## Rules

- **Contrast.** Body text on panels must reach WCAG AA (4.5:1). The test
  `ui/contrast.test.ts` checks every built-in background, and that light and
  dark squares of every built-in board can be told apart. The theme editor
  shows the ratio while you pick colours.
- **Motion.** Animations are short and finite, and all of them stop under
  `prefers-reduced-motion` and in the E-ink theme. Nothing animates in a loop
  except the opt-in "animated pieces".
- **Theme values** saved by mods are plain colours or lengths only (no `url()`),
  checked in Rust (`modkit::css_value_ok`).
- **Layout sizes**: `--rail-collapsed`, `--rail-expanded`, `--side-w`, `--top-h`.
