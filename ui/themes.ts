// Theme system: three INDEPENDENT layers (background, buttons, board) that the
// user mixes freely, plus optional custom colour overrides. Each preset is just
// CSS custom properties, so mod themes (JSON) use the exact same mechanism.
// All art here is original CSS. Token reference: docs/DESIGN_TOKENS.md.
import type { ThemeDesc } from "./api";

export type Layer = "background" | "buttons" | "board";
export interface ThemePreset { id: string; name: string; layer: Layer; vars: Record<string, string>; source?: string; dark?: boolean }

const SANS = `"Inter Variable", "Segoe UI", system-ui, sans-serif`;
const DISPLAY = `"Space Grotesk Variable", "Segoe UI", system-ui, sans-serif`;

const bg: ThemePreset[] = [
  {
    id: "mono", name: "Grayscale", layer: "background", vars: {
      "--bg": "#f5f5f5", "--panel-bg": "#ffffff", "--surface-2": "#f5f5f5", "--panel-border": "#e5e5e5", "--panel-blur": "0px",
      "--panel-shadow": "0 1px 2px rgba(0,0,0,.06), 0 1px 1px rgba(0,0,0,.04)",
      "--text": "#111111", "--text-dim": "#555555", "--text-inverse": "#ffffff", "--accent": "#4d5b6e", "--accent-2": "#b3261e",
      "--field-bg": "#ffffff", "--field-border": "#cfcfcf", "--font": SANS, "--font-display": DISPLAY, "--radius": "10px", "--sound-profile": "soft", "--scrim": "rgba(17,17,17,.32)",
    },
  },
  {
    id: "mono-dark", name: "Grayscale dark", layer: "background", dark: true, vars: {
      "--bg": "#111111", "--panel-bg": "#1a1a1a", "--surface-2": "#242424", "--panel-border": "#2c2c2c", "--panel-blur": "0px",
      "--panel-shadow": "0 1px 2px rgba(0,0,0,.5)",
      "--text": "#f2f2f2", "--text-dim": "#a8a8a8", "--text-inverse": "#111111", "--accent": "#a9b6c8", "--accent-2": "#ff8a80",
      "--field-bg": "#141414", "--field-border": "#3a3a3a", "--font": SANS, "--font-display": DISPLAY, "--radius": "10px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.5)",
    },
  },
  {
    // Pure white paper and black ink.
    id: "ink", name: "Ink", layer: "background", vars: {
      "--bg": "#ffffff", "--panel-bg": "#ffffff", "--surface-2": "#f2f2f2", "--panel-border": "#e2e2e2", "--panel-blur": "0px",
      "--panel-shadow": "0 0 0 1px rgba(0,0,0,.04)",
      "--text": "#000000", "--text-dim": "#4d4d4d", "--text-inverse": "#ffffff", "--accent": "#262626", "--accent-2": "#b3261e",
      "--field-bg": "#ffffff", "--field-border": "#bdbdbd", "--font": SANS, "--font-display": DISPLAY, "--radius": "4px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.35)",
    },
  },
  {
    // Warm grey newspaper stock.
    id: "newsprint", name: "Newsprint", layer: "background", vars: {
      "--bg": "#eceae4", "--panel-bg": "#f7f6f2", "--surface-2": "#e7e4dc", "--panel-border": "#d8d4ca", "--panel-blur": "0px",
      "--panel-shadow": "0 1px 2px rgba(40,36,28,.08)",
      "--text": "#161616", "--text-dim": "#57544e", "--text-inverse": "#f7f6f2", "--accent": "#3b3b3b", "--accent-2": "#a3271f",
      "--field-bg": "#fbfaf7", "--field-border": "#c8c3b8", "--font": SANS, "--font-display": DISPLAY, "--radius": "8px", "--sound-profile": "soft", "--scrim": "rgba(22,22,22,.3)",
    },
  },
  {
    // Near-black, with lifted panels.
    id: "carbon", name: "Carbon", layer: "background", dark: true, vars: {
      "--bg": "#0a0a0a", "--panel-bg": "#141414", "--surface-2": "#1f1f1f", "--panel-border": "#262626", "--panel-blur": "0px",
      "--panel-shadow": "0 1px 0 rgba(255,255,255,.03), 0 2px 6px rgba(0,0,0,.5)",
      "--text": "#fafafa", "--text-dim": "#a3a3a3", "--text-inverse": "#0a0a0a", "--accent": "#d4d4d4", "--accent-2": "#ff8a80",
      "--field-bg": "#0f0f0f", "--field-border": "#333333", "--font": SANS, "--font-display": DISPLAY, "--radius": "12px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.6)",
    },
  },
  {
    id: "y2k", name: "Y2K maximal", layer: "background", dark: true, vars: {
      "--bg": "radial-gradient(420px 320px at 88% 18%, #ff2e9a 0, transparent 70%), radial-gradient(520px 420px at 8% 92%, #1f3cff 0, transparent 70%), linear-gradient(rgba(255,255,255,.07) 1px, transparent 1px) 0 0/28px 28px, linear-gradient(90deg, rgba(255,255,255,.07) 1px, transparent 1px) 0 0/28px 28px, #050507",
      "--panel-bg": "rgba(8,8,12,.92)", "--surface-2": "#1a1a28", "--panel-border": "#ff2e9a", "--panel-blur": "6px",
      "--panel-shadow": "4px 4px 0 #1f3cff",
      "--text": "#ffffff", "--text-dim": "#c9c9e0", "--text-inverse": "#050507", "--accent": "#ff2e9a", "--accent-2": "#ff6b6b",
      "--field-bg": "#0d0d16", "--field-border": "#4b4bff", "--font": SANS, "--font-display": DISPLAY, "--radius": "4px", "--sound-profile": "retro", "--scrim": "rgba(5,5,7,.55)",
    },
  },
  {
    id: "lime", name: "Cyber-lime", layer: "background", dark: true, vars: {
      "--bg": "radial-gradient(700px 500px at 75% 0%, rgba(198,255,61,.22), transparent 65%), #0b0d09",
      "--panel-bg": "#13170f", "--surface-2": "#1d2416", "--panel-border": "#2b3521", "--panel-blur": "0px", "--panel-shadow": "none",
      "--text": "#f1ffe0", "--text-dim": "#a9b99a", "--text-inverse": "#0b0d09", "--accent": "#c6ff3d", "--accent-2": "#ff7a59",
      "--field-bg": "#0e110b", "--field-border": "#3a4a2a", "--font": SANS, "--font-display": DISPLAY, "--radius": "18px", "--sound-profile": "retro", "--scrim": "rgba(0,0,0,.5)",
    },
  },
  {
    id: "circuit", name: "Neon circuit", layer: "background", dark: true, vars: {
      "--bg": "linear-gradient(90deg, transparent 0 46px, rgba(57,255,136,.16) 46px 47px, transparent 47px) 0 0/120px 120px, linear-gradient(transparent 0 78px, rgba(255,79,216,.14) 78px 79px, transparent 79px) 0 0/120px 120px, radial-gradient(900px 600px at 100% 100%, rgba(255,79,216,.14), transparent 60%), #06090c",
      "--panel-bg": "rgba(8,14,18,.9)", "--surface-2": "#102028", "--panel-border": "rgba(57,255,136,.35)", "--panel-blur": "4px",
      "--panel-shadow": "0 0 0 1px rgba(57,255,136,.08), 0 0 24px rgba(57,255,136,.08)",
      "--text": "#dafff0", "--text-dim": "#8fb8a8", "--text-inverse": "#06090c", "--accent": "#39ff88", "--accent-2": "#ff4fd8",
      "--field-bg": "rgba(0,0,0,.45)", "--field-border": "rgba(57,255,136,.35)", "--font": SANS, "--font-display": DISPLAY, "--radius": "6px", "--sound-profile": "retro", "--scrim": "rgba(0,0,0,.55)",
    },
  },
  {
    id: "aero", name: "Vegetation · Aero", layer: "background", vars: {
      "--bg": "radial-gradient(160% 70% at 50% 118%, #3fae3f 0 30%, #6ed36b 31%, transparent 52%), radial-gradient(90% 50% at 12% 102%, #2f9a4a 0 40%, transparent 41%), radial-gradient(60% 30% at 82% 14%, rgba(255,255,255,.9), transparent 60%), radial-gradient(40% 22% at 24% 22%, rgba(255,255,255,.75), transparent 60%), linear-gradient(180deg, #2b8fe0 0%, #7cc8ff 45%, #d9f3ff 70%, #9fe08f 100%)",
      "--panel-bg": "rgba(255,255,255,.72)", "--surface-2": "rgba(255,255,255,.6)", "--panel-border": "rgba(255,255,255,.9)", "--panel-blur": "14px",
      "--panel-shadow": "0 8px 30px rgba(10,60,110,.25), inset 0 1px 0 rgba(255,255,255,.9)",
      "--text": "#0b2b44", "--text-dim": "#2f5870", "--text-inverse": "#ffffff", "--accent": "#0a7fc4", "--accent-2": "#b3261e",
      "--field-bg": "rgba(255,255,255,.8)", "--field-border": "rgba(10,100,170,.35)", "--font": SANS, "--font-display": DISPLAY, "--radius": "14px", "--sound-profile": "chime", "--scrim": "rgba(10,40,70,.3)",
    },
  },
  {
    id: "colorful", name: "Candy", layer: "background", vars: {
      "--bg": "radial-gradient(800px 600px at 0% 0%, #ff7ab6 0, transparent 60%), radial-gradient(700px 600px at 100% 10%, #ffb84d 0, transparent 55%), radial-gradient(900px 700px at 60% 110%, #7b5cff 0, transparent 60%), #2a1a4a",
      "--panel-bg": "rgba(255,255,255,.94)", "--surface-2": "#f4f0ff", "--panel-border": "#ffffff", "--panel-blur": "0px",
      "--panel-shadow": "0 12px 40px rgba(40,10,80,.35)",
      "--text": "#21143b", "--text-dim": "#5e4d7d", "--text-inverse": "#ffffff", "--accent": "#6a4cf0", "--accent-2": "#c8245f",
      "--field-bg": "#f9f7ff", "--field-border": "#d8cdfa", "--font": SANS, "--font-display": DISPLAY, "--radius": "18px", "--sound-profile": "chime", "--scrim": "rgba(30,10,60,.35)",
    },
  },
];


/** Backgrounds that follow the time of day (Settings → Appearance → "Follow the time of day"). */
const sky: ThemePreset[] = [
  {
    id: "sky-dawn", name: "Dawn", layer: "background", vars: {
      "--bg": "linear-gradient(180deg, #ffe3c7 0%, #fbd3d9 55%, #e9dcf5 100%)", "--panel-bg": "rgba(255,255,255,.86)", "--surface-2": "#fbf1ea", "--panel-border": "#f0d6c8", "--panel-blur": "8px",
      "--panel-shadow": "0 6px 24px rgba(160,90,60,.14)", "--text": "#2a1d18", "--text-dim": "#6c5249", "--text-inverse": "#ffffff", "--accent": "#b4532e", "--accent-2": "#8e3a9d",
      "--field-bg": "#ffffff", "--field-border": "#e2c4b5", "--font": SANS, "--font-display": DISPLAY, "--radius": "12px", "--sound-profile": "soft", "--scrim": "rgba(42,29,24,.3)",
    },
  },
  {
    id: "sky-day", name: "Day", layer: "background", vars: {
      "--bg": "linear-gradient(180deg, #d8ecff 0%, #f4f9ff 70%)", "--panel-bg": "#ffffff", "--surface-2": "#eef5fc", "--panel-border": "#d3e2f1", "--panel-blur": "0px",
      "--panel-shadow": "0 1px 3px rgba(20,60,100,.1)", "--text": "#0f1c2b", "--text-dim": "#4a5b6e", "--text-inverse": "#ffffff", "--accent": "#1f63b8", "--accent-2": "#b3261e",
      "--field-bg": "#ffffff", "--field-border": "#c3d3e4", "--font": SANS, "--font-display": DISPLAY, "--radius": "10px", "--sound-profile": "soft", "--scrim": "rgba(15,28,43,.3)",
    },
  },
  {
    id: "sky-dusk", name: "Dusk", layer: "background", dark: true, vars: {
      "--bg": "linear-gradient(180deg, #3a2350 0%, #7a3b52 55%, #c4683f 100%)", "--panel-bg": "rgba(32,20,40,.9)", "--surface-2": "#3a2a45", "--panel-border": "#5b3d5e", "--panel-blur": "8px",
      "--panel-shadow": "0 6px 24px rgba(0,0,0,.35)", "--text": "#fff1e6", "--text-dim": "#e0c3b6", "--text-inverse": "#20142a", "--accent": "#ffb26b", "--accent-2": "#ff8fa3",
      "--field-bg": "#24172e", "--field-border": "#6a4a6b", "--font": SANS, "--font-display": DISPLAY, "--radius": "12px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.5)",
    },
  },
  {
    id: "sky-night", name: "Night", layer: "background", dark: true, vars: {
      "--bg": "radial-gradient(2px 2px at 20% 30%, #ffffff 50%, transparent 51%) 0 0/180px 140px, radial-gradient(1.5px 1.5px at 70% 60%, #cfd8ff 50%, transparent 51%) 0 0/230px 170px, linear-gradient(180deg, #070b1a 0%, #111a36 100%)",
      "--panel-bg": "rgba(12,17,34,.92)", "--surface-2": "#1a2344", "--panel-border": "#26315a", "--panel-blur": "6px",
      "--panel-shadow": "0 6px 24px rgba(0,0,0,.5)", "--text": "#e8ecff", "--text-dim": "#a3acd0", "--text-inverse": "#070b1a", "--accent": "#8fb0ff", "--accent-2": "#ff9b8f",
      "--field-bg": "#0c1226", "--field-border": "#33407a", "--font": SANS, "--font-display": DISPLAY, "--radius": "12px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.55)",
    },
  },
  {
    // E-ink screens: pure paper and ink, no shades, shadows or gradients.
    id: "eink", name: "E-ink", layer: "background", vars: {
      "--bg": "#ffffff", "--panel-bg": "#ffffff", "--surface-2": "#ffffff", "--panel-border": "#000000", "--panel-blur": "0px", "--panel-shadow": "none",
      "--text": "#000000", "--text-dim": "#000000", "--text-inverse": "#ffffff", "--accent": "#000000", "--accent-2": "#000000",
      "--field-bg": "#ffffff", "--field-border": "#000000", "--font": SANS, "--font-display": SANS, "--radius": "0px", "--sound-profile": "soft", "--scrim": "rgba(255,255,255,.85)",
    },
  },
  {
    id: "contrast-max", name: "Maximum contrast", layer: "background", dark: true, vars: {
      "--bg": "#000000", "--panel-bg": "#000000", "--surface-2": "#000000", "--panel-border": "#ffffff", "--panel-blur": "0px", "--panel-shadow": "none",
      "--text": "#ffffff", "--text-dim": "#ffffff", "--text-inverse": "#000000", "--accent": "#ffff00", "--accent-2": "#00ffff",
      "--field-bg": "#000000", "--field-border": "#ffffff", "--font": SANS, "--font-display": SANS, "--radius": "0px", "--sound-profile": "soft", "--scrim": "rgba(0,0,0,.8)",
    },
  },
];

/** The time-of-day background for a local hour (0–23). */
export function timeBackground(hour: number): string {
  if (hour >= 5 && hour < 9) return "sky-dawn";
  if (hour >= 9 && hour < 17) return "sky-day";
  if (hour >= 17 && hour < 20) return "sky-dusk";
  return "sky-night";
}

const buttons: ThemePreset[] = [
  {
    id: "eink", name: "E-ink", layer: "buttons", vars: {
      "--btn-bg": "#ffffff", "--btn-text": "#000000", "--btn-border": "2px solid #000000", "--btn-radius": "0px",
      "--btn-shadow": "none", "--btn-hover-bg": "#ffffff", "--btn-primary-bg": "#000000", "--btn-primary-text": "#ffffff", "--btn-transform": "none",
    },
  },
  {
    id: "mono", name: "Pill", layer: "buttons", vars: {
      "--btn-bg": "transparent", "--btn-text": "var(--text)", "--btn-border": "1px solid var(--field-border)", "--btn-radius": "999px",
      "--btn-shadow": "none", "--btn-hover-bg": "var(--surface-2)", "--btn-primary-bg": "var(--text)", "--btn-primary-text": "var(--text-inverse)", "--btn-transform": "none",
    },
  },
  {
    id: "minimal", name: "Square", layer: "buttons", vars: {
      "--btn-bg": "transparent", "--btn-text": "var(--text)", "--btn-border": "1px solid var(--field-border)", "--btn-radius": "6px",
      "--btn-shadow": "none", "--btn-hover-bg": "var(--surface-2)", "--btn-primary-bg": "var(--text)", "--btn-primary-text": "var(--text-inverse)", "--btn-transform": "none",
    },
  },
  {
    id: "ink-block", name: "Ink block", layer: "buttons", vars: {
      "--btn-bg": "transparent", "--btn-text": "var(--text)", "--btn-border": "1.5px solid var(--text)", "--btn-radius": "0px",
      "--btn-shadow": "none", "--btn-hover-bg": "var(--surface-2)", "--btn-primary-bg": "var(--text)", "--btn-primary-text": "var(--text-inverse)", "--btn-transform": "none",
    },
  },
  {
    id: "soft", name: "Soft", layer: "buttons", vars: {
      "--btn-bg": "var(--surface-2)", "--btn-text": "var(--text)", "--btn-border": "1px solid transparent", "--btn-radius": "10px",
      "--btn-shadow": "none", "--btn-hover-bg": "var(--panel-border)", "--btn-primary-bg": "var(--text)", "--btn-primary-text": "var(--text-inverse)", "--btn-transform": "none",
    },
  },
  {
    id: "y2k", name: "Hard shadow", layer: "buttons", vars: {
      "--btn-bg": "var(--panel-bg)", "--btn-text": "var(--text)", "--btn-border": "2px solid var(--text)", "--btn-radius": "4px",
      "--btn-shadow": "3px 3px 0 var(--accent)", "--btn-hover-bg": "var(--surface-2)", "--btn-primary-bg": "#ff2e9a", "--btn-primary-text": "#050507", "--btn-transform": "uppercase",
    },
  },
  {
    id: "lime", name: "Lime pill", layer: "buttons", vars: {
      "--btn-bg": "transparent", "--btn-text": "var(--text)", "--btn-border": "1px solid var(--field-border)", "--btn-radius": "999px",
      "--btn-shadow": "none", "--btn-hover-bg": "var(--surface-2)", "--btn-primary-bg": "#c6ff3d", "--btn-primary-text": "#0b0d09", "--btn-transform": "none",
    },
  },
  {
    id: "cyber", name: "Neon outline", layer: "buttons", vars: {
      "--btn-bg": "rgba(57,255,136,.06)", "--btn-text": "#39ff88", "--btn-border": "1px solid rgba(57,255,136,.7)",
      "--btn-radius": "2px", "--btn-shadow": "0 0 10px rgba(57,255,136,.25)", "--btn-hover-bg": "rgba(57,255,136,.18)",
      "--btn-primary-bg": "linear-gradient(90deg, #39ff88, #ff4fd8)", "--btn-primary-text": "#06070d", "--btn-transform": "uppercase",
    },
  },
  {
    id: "aero", name: "Glossy gel", layer: "buttons", vars: {
      "--btn-bg": "linear-gradient(180deg, rgba(255,255,255,.95) 0%, rgba(220,240,255,.9) 48%, rgba(170,215,250,.95) 52%, rgba(205,235,255,.95) 100%)",
      "--btn-text": "#0b3b5e", "--btn-border": "1px solid rgba(40,120,190,.55)", "--btn-radius": "999px",
      "--btn-shadow": "0 2px 6px rgba(20,80,140,.25), inset 0 1px 0 #fff", "--btn-hover-bg": "linear-gradient(180deg, #fff 0%, #e3f6ff 48%, #a6e0ff 52%, #d6f2ff 100%)",
      "--btn-primary-bg": "linear-gradient(180deg, #5fb84e 0%, #2f8f22 48%, #1f7a16 52%, #3f9e30 100%)", "--btn-primary-text": "#ffffff", "--btn-transform": "none",
    },
  },
  {
    id: "colorful", name: "Candy", layer: "buttons", vars: {
      "--btn-bg": "linear-gradient(135deg, #ffe0f0, #e6dcff)", "--btn-text": "#3b1d6e", "--btn-border": "0", "--btn-radius": "14px",
      "--btn-shadow": "0 4px 0 rgba(123,92,255,.35)", "--btn-hover-bg": "linear-gradient(135deg, #ffd0e8, #d9ccff)",
      "--btn-primary-bg": "linear-gradient(135deg, #d6246a, #6a4cf0)", "--btn-primary-text": "#ffffff", "--btn-transform": "none",
    },
  },
];

const board: ThemePreset[] = [
  { id: "gray", name: "Graphite", layer: "board", vars: { "--sq-light": "#e6e6e6", "--sq-dark": "#a3a3a3", "--sq-border": "#3d3d3d", "--coord": "#262626" } },
  { id: "paper", name: "Paper", layer: "board", vars: { "--sq-light": "#fafafa", "--sq-dark": "#cfcfcf", "--sq-border": "#111111", "--coord": "#4a4a4a" } },
  { id: "charcoal", name: "Charcoal", layer: "board", vars: { "--sq-light": "#c4c4c4", "--sq-dark": "#6e6e6e", "--sq-border": "#1a1a1a", "--coord": "#111111" } },
  { id: "ink", name: "Ink", layer: "board", vars: { "--sq-light": "#ffffff", "--sq-dark": "#8c8c8c", "--sq-border": "#000000", "--coord": "#111111", "--sq-line": "rgba(0,0,0,.25)" } },
  { id: "slate", name: "Slate", layer: "board", vars: { "--sq-light": "#dcdee1", "--sq-dark": "#8a8f96", "--sq-border": "#2e3238", "--coord": "#1d2024" } },
  { id: "classic", name: "Wood tones", layer: "board", vars: { "--sq-light": "#eed9b6", "--sq-dark": "#b07c52", "--sq-border": "#5a3b22", "--coord": "#5a3b22" } },
  { id: "red-white", name: "Red & white", layer: "board", vars: { "--sq-light": "#f6f2ec", "--sq-dark": "#c8323c", "--sq-border": "#7d1820", "--coord": "#7d1820" } },
  { id: "marble", name: "Marble & gold", layer: "board", vars: { "--sq-light": "#f3f0ea", "--sq-dark": "#b9b2a6", "--sq-border": "#8a6d2b", "--coord": "#5c4a1d", "--sq-line": "rgba(138,109,43,.35)" } },
  { id: "neon", name: "Neon grid", layer: "board", vars: { "--sq-light": "#1d3556", "--sq-dark": "#0a1220", "--sq-border": "#050b14", "--coord": "#39ff88", "--sq-line": "rgba(57,255,136,.25)" } },
  { id: "aero", name: "Aqua & leaf", layer: "board", vars: { "--sq-light": "#e6f7ff", "--sq-dark": "#58b9e8", "--sq-border": "#2a7fb0", "--coord": "#0b3b5e" } },
  { id: "meadow", name: "Meadow", layer: "board", vars: { "--sq-light": "#eef5d8", "--sq-dark": "#6fa25a", "--sq-border": "#365a2a", "--coord": "#234018" } },
  { id: "eink", name: "E-ink", layer: "board", vars: { "--sq-light": "#ffffff", "--sq-dark": "#bdbdbd", "--sq-border": "#000000", "--coord": "#000000", "--sq-line": "#000000", "--hl-last": "rgba(0,0,0,.18)" } },
  { id: "contrast-max", name: "Maximum contrast", layer: "board", vars: { "--sq-light": "#ffffff", "--sq-dark": "#5c5c5c", "--sq-border": "#ffff00", "--coord": "#ffff00", "--sq-line": "#000000", "--hl-last": "rgba(0,200,255,.55)" } },
];

export const builtins: ThemePreset[] = [...bg, ...sky, ...buttons, ...board];

export interface ThemeChoice { background: string; buttons: string; board: string }
export const defaultChoice: ThemeChoice = { background: "mono", buttons: "mono", board: "gray" };

/** The black-and-white family: the default look, with one combination drawn at random on first launch. */
export const MONO = {
  background: ["mono", "mono-dark", "ink", "newsprint", "carbon"],
  buttons: ["mono", "minimal", "ink-block", "soft"],
  board: ["gray", "paper", "charcoal", "ink", "slate"],
  pieceSet: ["minimal", "line", "lowpoly", "concrete"],
} as const;

/** A random black-and-white combination (`rand` returns 0 <= x < 1). */
export function randomMono(rand: () => number = Math.random): { theme: ThemeChoice; pieceSet: string } {
  const pick = <T,>(a: readonly T[]) => a[Math.min(a.length - 1, Math.floor(rand() * a.length))];
  return { theme: { background: pick(MONO.background), buttons: pick(MONO.buttons), board: pick(MONO.board) }, pieceSet: pick(MONO.pieceSet) };
}

/** Optional user overrides applied on top of the three layers. */
export const CUSTOM_KEYS = ["--accent", "--sq-light", "--sq-dark"] as const;
export type CustomColors = Partial<Record<(typeof CUSTOM_KEYS)[number], string>>;

export function allThemes(modThemes: ThemeDesc[]): ThemePreset[] {
  return [...builtins, ...modThemes.map((t) => ({ ...t, name: `${t.name} · mod`, layer: t.layer as Layer }))];
}

export function findPreset(themes: ThemePreset[], layer: Layer, id: string): ThemePreset | undefined {
  return themes.find((x) => x.layer === layer && x.id === id) ?? themes.find((x) => x.layer === layer && x.id === defaultChoice[layer]);
}

const applied: Record<Layer, string[]> = { background: [], buttons: [], board: [] };

/** Apply the 3 chosen layers onto :root (missing ids fall back to defaults), then custom colours. */
export function applyTheme(choice: ThemeChoice, themes: ThemePreset[], custom: CustomColors = {}) {
  const root = document.documentElement;
  for (const layer of ["background", "buttons", "board"] as Layer[]) {
    const t = findPreset(themes, layer, choice[layer]);
    if (!t) continue;
    // Drop the previous preset's vars of this layer so optional ones don't leak.
    for (const k of applied[layer]) root.style.removeProperty(k);
    applied[layer] = Object.keys(t.vars);
    for (const [k, v] of Object.entries(t.vars)) root.style.setProperty(k, v);
    root.dataset[layer] = t.id;
  }
  const dark = findPreset(themes, "background", choice.background)?.dark ?? false;
  root.style.colorScheme = dark ? "dark" : "light";
  for (const k of CUSTOM_KEYS) {
    const v = custom[k];
    if (v && /^#[0-9a-f]{6}$/i.test(v)) root.style.setProperty(k, v);
  }
}

export function isDark(themes: ThemePreset[], choice: ThemeChoice): boolean {
  return findPreset(themes, "background", choice.background)?.dark ?? false;
}
