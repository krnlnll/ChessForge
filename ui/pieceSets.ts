// Original vector piece-art sets (drawn for ChessForge, no third-party art).
// Every set uses the same colour contract as mod art: `currentColor` is the team
// colour, `--pc-outline` the contrasting ink, plus two theme tokens for accents
// (`--pc-accent`, `--pc-gold`). Art only: rules never depend on it.
import type { PieceView } from "./api";

export type PieceType = "pawn" | "knight" | "bishop" | "rook" | "queen" | "king";
export const TYPES: PieceType[] = ["king", "queen", "rook", "bishop", "knight", "pawn"];

export interface PieceSet { id: string; name: string; description: string; svgs: Partial<Record<string, string>>; source?: string }

const O = "var(--pc-outline,#15151a)";
const ACC = "var(--pc-accent,#7d8aa0)";
const GOLD = "var(--pc-gold,#c9a54a)";
const svg = (inner: string) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">${inner}</svg>`;
const rect = (x: number, y: number, w: number, h: number, r = 0) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}"/>`;
const path = (d: string) => `<path d="${d}"/>`;
const circle = (cx: number, cy: number, r: number) => `<circle cx="${cx}" cy="${cy}" r="${r}"/>`;
const poly = (pts: number[][]) => `<polygon points="${pts.map((p) => p.map((v) => +v.toFixed(2)).join(",")).join(" ")}"/>`;
const each = (types: PieceType[], f: (t: PieceType) => string) => Object.fromEntries(types.map((t) => [t, svg(f(t))]));

// ---------------------------------------------------------------- Minimal
// Smooth flat Staunton silhouettes. Shapes are reused by Line and Ornate.
const shapes: Record<PieceType, string[]> = {
  pawn: [rect(24, 78, 52, 9, 3), path("M33 78C35 67 41 59 43 53h14c2 6 8 14 10 25z"), rect(36, 48, 28, 6, 3), circle(50, 36, 12)],
  rook: [rect(22, 78, 56, 9, 3), path("M31 78l3-31h32l3 31z"), rect(29, 42, 42, 6, 2), path("M30 42V24h8v6h8v-6h8v6h8v-6h8v18z")],
  bishop: [rect(25, 78, 50, 9, 3), path("M33 78c2-10 9-16 11-21h12c2 5 9 11 11 21z"), rect(36, 52, 28, 6, 3),
    path("M50 16c-10 8-15 17-14 25 1 7 7 11 14 11s13-4 14-11c1-7-2-13-7-18z"), circle(50, 13, 4)],
  knight: [rect(24, 78, 52, 9, 3),
    path("M31 78c0-12 5-20 14-27-6 0-12 2-17 6-3 2-7 0-7-4 0-4 3-7 6-10 5-7 9-13 14-17l1-11 7 7c15 2 26 16 26 34 0 9-2 16-4 22z")],
  queen: [rect(22, 78, 56, 9, 3), path("M30 78 22 36l12 18 2-28 9 24 5-28 5 28 9-24 2 28 12-18-8 42z"), rect(29, 66, 42, 6, 3),
    circle(22, 33, 4), circle(36, 23, 4), circle(50, 19, 4), circle(64, 23, 4), circle(78, 33, 4)],
  king: [rect(22, 78, 56, 9, 3), path("M30 78 25 50c8-5 16-7 25-7s17 2 25 7l-5 28z"), rect(29, 66, 42, 6, 3),
    path("M46 9h8v9h9v8h-9v17h-8V26h-9v-8h9z")],
};
const details: Partial<Record<PieceType, string>> = {
  rook: `<path d="M35 62h30" fill="none"/>`,
  bishop: `<path d="M54 28 46 38" fill="none" stroke-width="3.2"/>`,
  knight: `<circle cx="44" cy="33" r="2.6" fill="${O}"/><circle cx="26" cy="50" r="1.5" fill="${O}"/><path d="M55 26c9 7 13 18 13 34" fill="none"/>`,
};
const minimal: PieceSet = {
  id: "minimal", name: "Minimal", description: "Clean flat Staunton outlines (default).",
  svgs: each(TYPES, (t) => `<g fill="currentColor" stroke="${O}" stroke-width="2.6" stroke-linejoin="round" stroke-linecap="round">${shapes[t].join("")}${details[t] ?? ""}</g>`),
};

// ---------------------------------------------------------------- Line
// Single-weight line art with a soft halo underlay and a small accent ring.
const rings: Record<PieceType, [number, number]> = { pawn: [51, 19], rook: [45, 25], bishop: [55, 19], knight: [62, 24], queen: [69, 26], king: [69, 26] };
const line: PieceSet = {
  id: "line", name: "Line", description: "Thin single-weight line art with a tiny accent ring.",
  svgs: each(TYPES, (t) => {
    const body = shapes[t].join("") + (details[t] ?? "").replace(/fill="[^"]*"/g, 'fill="none"');
    const [ry, rx] = rings[t];
    return `<g fill="none" stroke-linejoin="round" stroke-linecap="round">`
      + `<g stroke="${O}" stroke-width="7" opacity=".9">${body}</g><g stroke="currentColor" stroke-width="3" fill="currentColor" fill-opacity=".38">${body}</g>`
      + `<ellipse cx="50" cy="${ry}" rx="${rx}" ry="3.6" stroke="${ACC}" stroke-width="2.4"/></g>`;
  }),
};

// ---------------------------------------------------------------- Lowpoly
// Faceted silhouettes: polygons tinted by a fixed top-right light.
type Pt = [number, number];
const SHADE = [0, 0.08, 0.16, 0.26];
const shadeOf = (cx: number, cy: number, ox: number, oy: number) => {
  // Facets facing the light (up-right) stay clean; facets facing away get darker ink.
  const a = Math.atan2(cy - oy, cx - ox);
  const d = Math.cos(a - Math.atan2(-1, 1));
  return Math.max(0, Math.min(3, Math.round((1 - d) * 1.5)));
};
function tri(a: Pt, b: Pt, c: Pt, s: number) {
  const fo = SHADE[s];
  return `<polygon points="${[a, b, c].map((p) => p.map((v) => +v.toFixed(2)).join(",")).join(" ")}" fill="currentColor"/>`
    + (fo ? `<polygon points="${[a, b, c].map((p) => p.map((v) => +v.toFixed(2)).join(",")).join(" ")}" fill="${O}" fill-opacity="${fo}" stroke="none"/>` : "");
}
/** Lathe-like profile [y, halfWidth] bottom->top, split into 4 columns of 2 triangles each. */
function lathe(rows: [number, number][]) {
  let out = "";
  const cols = [-1, -0.45, 0, 0.45, 1];
  const colShade = [3, 2, 0, 1];
  for (let i = 0; i + 1 < rows.length; i++) {
    const [y0, w0] = rows[i];
    const [y1, w1] = rows[i + 1];
    if (y0 === y1) continue;
    for (let k = 0; k < 4; k++) {
      const a: Pt = [50 + cols[k] * w0, y0], b: Pt = [50 + cols[k + 1] * w0, y0];
      const c: Pt = [50 + cols[k + 1] * w1, y1], d: Pt = [50 + cols[k] * w1, y1];
      const s = colShade[k];
      out += tri(a, b, c, s) + tri(a, c, d, Math.max(0, s - 1 + (i % 2)));
    }
  }
  return out;
}
function fan(c: Pt, pts: Pt[]) {
  let out = "";
  for (let i = 0; i < pts.length; i++) {
    const a = pts[i], b = pts[(i + 1) % pts.length];
    out += tri(c, a, b, shadeOf((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, c[0], c[1]));
  }
  return out;
}
const ngon = (cx: number, cy: number, r: number, n: number, rot = 0): Pt[] =>
  Array.from({ length: n }, (_, i) => [cx + r * Math.cos(rot + (i * 2 * Math.PI) / n), cy + r * Math.sin(rot + (i * 2 * Math.PI) / n)] as Pt);
const lpBase = lathe([[87, 27], [78, 27]]);
const lowpolyParts: Record<PieceType, string> = {
  pawn: lpBase + lathe([[78, 18], [70, 14], [60, 9], [54, 8]]) + lathe([[54, 14], [48, 14]]) + fan([50, 36], ngon(50, 36, 12.5, 7, -Math.PI / 2)),
  rook: lpBase + lathe([[78, 20], [62, 17.5], [47, 16]]) + lathe([[47, 22], [41, 22]])
    + fan([50, 33], [[28, 41], [28, 23], [37, 23], [37, 29], [45, 29], [45, 23], [55, 23], [55, 29], [63, 29], [63, 23], [72, 23], [72, 41]].map(([x, y]) => [x, y] as Pt)),
  bishop: lpBase + lathe([[78, 17], [66, 11], [58, 7]]) + lathe([[58, 14], [52, 14]])
    + fan([50, 34], [[50, 13], [58, 20], [64, 30], [63, 42], [56, 50], [44, 50], [37, 42], [36, 30], [42, 20]]) + fan([50, 10], ngon(50, 10, 4, 5, -Math.PI / 2)),
  knight: lpBase + (() => {
    const A: Pt = [31, 78], B: Pt = [71, 78], C: Pt = [75, 57], D: Pt = [72, 40], E: Pt = [62, 26], F: Pt = [50, 22], G: Pt = [42, 12],
      H: Pt = [40, 26], I: Pt = [27, 41], J: Pt = [20, 51], K: Pt = [27, 57], L: Pt = [45, 50], M: Pt = [34, 62];
    const ts: Pt[][] = [[L, K, J], [L, J, I], [L, I, H], [L, H, E], [H, G, F], [H, F, E], [L, E, D], [L, D, C], [L, C, B], [L, B, A], [L, A, M]];
    return ts.map(([a, b, c]) => tri(a, b, c, shadeOf((a[0] + b[0] + c[0]) / 3, (a[1] + b[1] + c[1]) / 3, 52, 50))).join("")
      + `<polygon points="44,31 47,34 43,35" fill="${O}" stroke="none"/>`;
  })(),
  queen: lpBase + lathe([[78, 20], [66, 19]]) + lathe([[66, 22], [60, 22]])
    + (() => {
      const tips: Pt[] = [[22, 32], [35, 22], [50, 17], [65, 22], [78, 32]];
      const vall: Pt[] = [[33, 50], [44, 46], [56, 46], [67, 50]];
      let s = fan([50, 52], [[28, 60], tips[0], vall[0], tips[1], vall[1], tips[2], vall[2], tips[3], vall[3], tips[4], [72, 60]]);
      for (const t of tips) s += fan(t, ngon(t[0], t[1], 4.2, 5, -Math.PI / 2));
      return s;
    })(),
  king: lpBase + lathe([[78, 20], [66, 19]]) + lathe([[66, 22], [60, 22]])
    + fan([50, 50], [[29, 60], [25, 49], [35, 43], [50, 41], [65, 43], [75, 49], [71, 60]])
    + fan([50, 22], [[46, 8], [54, 8], [54, 17], [63, 17], [63, 25], [54, 25], [54, 41], [46, 41], [46, 25], [37, 25], [37, 17], [46, 17]]),
};
const lowpoly: PieceSet = {
  id: "lowpoly", name: "Lowpoly", description: "Faceted geometric Staunton silhouettes.",
  // Underlay with a thick ink stroke gives the silhouette a clean outer outline;
  // the facets drawn on top hide its inner edges.
  svgs: each(TYPES, (t) => `<g stroke="${O}" stroke-width="3.6" stroke-linejoin="round">${lowpolyParts[t]}</g>`
    + `<g stroke="${O}" stroke-width="0.6" stroke-opacity=".55" stroke-linejoin="round">${lowpolyParts[t]}</g>`),
};

// ---------------------------------------------------------------- Ornate
// Baroque engraving: the Minimal silhouettes plus filigree scrolls, beads and hatching.
const beads = (y: number, x0: number, x1: number) => {
  let s = "";
  for (let x = x0; x <= x1 + 0.01; x += 5.5) s += `<circle cx="${x.toFixed(1)}" cy="${y}" r="1.4" fill="${O}" stroke="none"/>`;
  return s;
};
const scroll = (cx: number, cy: number, s = 1) =>
  `<path d="M${cx} ${cy + 6 * s}c${-5 * s} 0 ${-9 * s} ${-3 * s} ${-8 * s} ${-7 * s}c1 ${-3 * s} ${5 * s} ${-3 * s} ${5 * s} 0c0 ${2 * s} ${-2 * s} ${2 * s} ${-2.5 * s} ${1 * s}`
  + `M${cx} ${cy + 6 * s}c${5 * s} 0 ${9 * s} ${-3 * s} ${8 * s} ${-7 * s}c-1 ${-3 * s} ${-5 * s} ${-3 * s} ${-5 * s} 0c0 ${2 * s} ${2 * s} ${2 * s} ${2.5 * s} ${1 * s}"/>`;
const hatch = (rows: [number, number, number][]) => rows.map(([y, x0, x1]) => `M${x0} ${y}h${x1 - x0}`).join("");
const ornateExtra: Record<PieceType, string> = {
  pawn: scroll(50, 63, 0.9) + `<path d="${hatch([[70, 35, 41], [74, 33, 40], [60, 39, 43]])}"/>` + `<path d="M44 30c2-4 7-5 10-2"/>`,
  rook: scroll(50, 60, 1.1) + `<path d="M33 36h34M38 30v6M46 30v6M54 30v6M62 30v6${hatch([[56, 34, 40], [64, 33, 39], [72, 32, 38]])}"/>`
    + `<path d="M46 50h8v6h-8z"/>`,
  bishop: scroll(50, 63, 0.95) + `<path d="M50 20c-4 5-7 10-7 16M57 33c2 4 2 8-1 12${hatch([[70, 37, 42], [74, 35, 41]])}"/>`,
  knight: `<path d="M57 30c3 1 4 4 2 6M61 38c3 1 4 4 2 6M64 46c3 1 4 4 2 6M66 55c3 1 4 4 2 6M30 46c5 0 10-3 14-7M35 40l10 4"/>`
    + `<path d="${hatch([[66, 36, 44], [71, 33, 42], [60, 40, 46]])}"/>`,
  queen: scroll(50, 67, 0.8) + `<path d="M36 56c4-4 10-4 14 0 4-4 10-4 14 0${hatch([[60, 30, 36]])}"/>`
    + [[22, 33], [36, 23], [50, 19], [64, 23], [78, 33]].map(([x, y]) => `<circle cx="${x}" cy="${y}" r="1.5" fill="${O}" stroke="none"/>`).join(""),
  king: scroll(50, 52, 0.9) + `<path d="M50 12v28M41 22h18${hatch([[60, 30, 36], [64, 30, 36]])}"/>` + `<circle cx="50" cy="22" r="2" fill="${O}" stroke="none"/>`,
};
const ornate: PieceSet = {
  id: "ornate", name: "Ornate", description: "Baroque filigree engraving, still readable at board size.",
  svgs: each(TYPES, (t) =>
    `<g fill="currentColor" stroke="${O}" stroke-width="2.8" stroke-linejoin="round" stroke-linecap="round">${shapes[t].join("")}${t === "knight" ? details.knight : ""}</g>`
    + `<g fill="none" stroke="${O}" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round">${ornateExtra[t]}${beads(82.5, t === "bishop" ? 31 : 29.5, 70.5)}</g>`),
};

// ---------------------------------------------------------------- Concrete
// Raw brutalist blocks: chipped slabs, a crack and a few pores.
const slab = (x: number, y: number, w: number, h: number, c = 2.5) =>
  poly([[x + c, y], [x + w, y], [x + w, y + h - c], [x + w - c, y + h], [x, y + h], [x, y + c]]);
const pores = (pts: number[][]) => pts.map(([x, y]) => `<circle cx="${x}" cy="${y}" r="0.9" fill="${O}" fill-opacity=".5" stroke="none"/>`).join("");
const concreteParts: Record<PieceType, [string, string]> = {
  pawn: [slab(24, 78, 52, 10) + slab(30, 70, 40, 8) + slab(38, 52, 24, 18) + slab(34, 46, 32, 6) + slab(38, 24, 24, 22, 4),
    "M44 76l3-7-2-6M52 30l3 5-1 5" + "|" + "42,60 56,64 47,82 63,84 44,40"],
  rook: [slab(22, 78, 56, 10) + slab(30, 46, 40, 32) + slab(26, 38, 48, 8) + slab(26, 24, 12, 14) + slab(44, 24, 12, 14) + slab(62, 24, 12, 14),
    "M58 48l-4 9 3 6-3 8M30 26l4 6" + "|" + "36,56 44,66 62,70 40,84 66,52"],
  bishop: [slab(24, 78, 52, 10) + slab(30, 70, 40, 8) + slab(39, 50, 22, 20) + slab(33, 44, 34, 6) + poly([[38, 44], [38, 22], [50, 10], [62, 22], [62, 44]]),
    "M44 56l4 6-2 5" + "|" + "54,60 44,74 58,84 42,36 56,40"],
  knight: [slab(24, 78, 52, 10) + poly([[30, 78], [30, 58], [38, 58], [38, 50], [24, 50], [24, 40], [34, 40], [34, 30], [42, 30], [42, 16], [50, 16], [50, 24], [60, 24], [60, 30], [70, 30], [70, 78]]),
    "M62 40l-3 8 3 7-4 9M28 44l5 2" + "|" + "40,66 50,72 64,70 46,84 56,36"],
  queen: [slab(22, 78, 56, 10) + slab(30, 56, 40, 22) + slab(28, 50, 44, 6) + poly([[28, 50], [28, 28], [36, 38], [43, 20], [50, 34], [57, 20], [64, 38], [72, 28], [72, 50]]),
    "M40 60l4 7-3 8" + "|" + "56,62 36,70 62,72 48,84 50,30"],
  king: [slab(22, 78, 56, 10) + slab(31, 52, 38, 26) + slab(28, 46, 44, 6) + slab(34, 30, 32, 16) + poly([[45, 8], [55, 8], [55, 14], [61, 14], [61, 22], [55, 22], [55, 30], [45, 30], [45, 22], [39, 22], [39, 14], [45, 14]]),
    "M58 56l-3 7 3 6M38 34l4 5" + "|" + "40,60 50,70 62,74 44,84 58,40"],
};
const concrete: PieceSet = {
  id: "concrete", name: "Concrete", description: "Raw brutalist stone blocks.",
  svgs: each(TYPES, (t) => {
    const [body, extra] = concreteParts[t];
    const [crack, pts] = extra.split("|");
    const eye = t === "knight" ? rect(44, 32, 4, 4) : t === "bishop" ? poly([[53, 20], [57, 24], [47, 34], [43, 30]]) : "";
    return `<g fill="currentColor" stroke="${O}" stroke-width="2.4" stroke-linejoin="miter">${body}</g>`
      + `<g fill="${O}" stroke="none">${eye}</g>`
      + `<path d="${crack}" fill="none" stroke="${O}" stroke-width="1.2" stroke-linejoin="round" stroke-opacity=".8"/>`
      + pores(pts.trim().split(" ").map((p) => p.split(",").map(Number)));
  }),
};

// ---------------------------------------------------------------- Deco
// Marble-and-gold art deco: stepped geometry, gold bands and chevrons, faint veins.
const decoBase = `<g fill="currentColor">${rect(24, 80, 52, 7, 1)}${rect(29, 74, 42, 6, 1)}</g><path d="M25 80h50" stroke="${GOLD}" stroke-width="2.2"/>`;
const decoParts: Record<PieceType, [string, string]> = {
  pawn: [path("M35 74 44 50h12l9 24z") + circle(50, 34, 11), rect(38, 45, 24, 5, 1) + `<path d="M40 68l10-6 10 6M42 62l8-5 8 5" fill="none" stroke-width="2.2"/>`],
  rook: [path("M32 74 35 41h30l3 33z") + path("M30 36V22h10v6h6V17h8v11h6v-6h10v14z"), rect(32, 36, 36, 5, 1) + `<path d="M38 66l12-8 12 8" fill="none" stroke-width="2.2"/>`],
  bishop: [path("M35 74 44 54h12l9 20z") + path("M50 13 63 32 50 49 37 32z"), rect(37, 49, 26, 5, 1) + circle(50, 10, 3.5) + `<path d="M50 21 57 32 50 42 43 32z" fill="none" stroke-width="2"/>`],
  knight: [path("M31 74 33 60 45 50 28 56 21 50 27 40 40 26 42 13 50 22 62 26 72 40 74 58 70 74z"),
    `<path d="M54 26l6 6M58 34l7 6M62 44l7 6M64 54l7 5" fill="none" stroke-width="2.4"/><path d="M43 31l3 3-4 1z" fill="${"var(--pc-outline,#15151a)"}"/>`],
  queen: [path("M34 74 38 50h24l4 24z") + path("M28 50a22 22 0 0 1 44 0z"),
    rect(33, 50, 34, 5, 1) + circle(50, 25, 3.2) + `<path d="M50 50V31M50 50 39 32M50 50 61 32M50 50 32 40M50 50 68 40" fill="none" stroke-width="1.8"/>`],
  king: [path("M33 74 37 44h26l4 30z") + path("M35 44v-8h5v-6h5v-6h10v6h5v6h5v8z"),
    rect(36, 44, 28, 4, 1) + path("M47 7h6v5h5v5h-5v7h-6v-7h-5v-5h5z") + `<path d="M40 66l10-7 10 7" fill="none" stroke-width="2.2"/>`],
};
const deco: PieceSet = {
  id: "deco", name: "Deco", description: "Marble and gold art deco (pairs well with a light theme).",
  svgs: each(TYPES, (t) => {
    const [body, gold] = decoParts[t];
    return decoBase
      + `<g fill="currentColor" stroke="${O}" stroke-width="2" stroke-linejoin="round">${body}</g>`
      + `<path d="M39 70c5-3 6-9 11-12M58 72c-3-4-1-8 2-11" fill="none" stroke="${O}" stroke-width="1" stroke-opacity=".28"/>`
      + `<g fill="${GOLD}" stroke="${GOLD}" stroke-linejoin="round">${gold}</g>`;
  }),
};

export const builtinSets: PieceSet[] = [minimal, line, lowpoly, ornate, concrete, deco];

export function allSets(modSets: PieceSet[]): PieceSet[] {
  return [...builtinSets, ...modSets.map((s) => ({ ...s, name: `${s.name} · mod` }))];
}

/** Art for a piece: chosen set, then the default set, then the piece's own (mod) art. */
export function artFor(sets: PieceSet[], setId: string, piece: PieceView | undefined): string | null {
  if (!piece) return null;
  const set = sets.find((s) => s.id === setId);
  // Variant pieces may borrow another piece's art (a horde pawn looks like a pawn).
  const id = piece.svg ? piece.id : piece.looksLike ?? piece.id;
  return set?.svgs[id] ?? minimal.svgs[id] ?? piece.svg;
}
