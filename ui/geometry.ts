// Pure board helpers (tested in geometry.test.ts).
import type { GameView } from "./api";

/** Cell index -> screen grid position for a rotation in quarter turns (clockwise). */
export function toScreen(cell: number, w: number, h: number, rot: number): [number, number] {
  const x = cell % w;
  const y = Math.floor(cell / w);
  const bx = x;
  const by = h - 1 - y;
  switch (((rot % 4) + 4) % 4) {
    case 1: return [h - 1 - by, bx];
    case 2: return [w - 1 - bx, h - 1 - by];
    case 3: return [by, w - 1 - bx];
    default: return [bx, by];
  }
}

export function screenDims(w: number, h: number, rot: number): [number, number] {
  return rot % 2 === 0 ? [w, h] : [h, w];
}

export function sqName(cell: number, w: number): string {
  return String.fromCharCode(97 + (cell % w)) + (Math.floor(cell / w) + 1);
}

let nextKey = 1;

/**
 * Stable keys for pieces so moves animate: when the view advanced by exactly
 * one ply, pieces that relocated keep their key; otherwise a piece keeps its
 * key only if the same piece is still on the same cell.
 */
export function pieceKeys(prev: GameView | null, prevKeys: Map<number, number>, next: GameView): Map<number, number> {
  const keys = new Map<number, number>();
  const sameBoard = prev && prev.boardId === next.boardId && prev.cells.length === next.cells.length;
  const reloc = new Map<number, number>();
  if (sameBoard && next.last && next.cursor === prev!.cursor + 1) {
    // Drops come from the hand (a pseudo-cell), so they get a fresh key below.
    for (const [a, b] of next.last.relocations) if (a < next.cells.length) reloc.set(b, a);
  }
  const used = new Set<number>();
  next.cells.forEach((c, i) => {
    if (!c || !sameBoard) return;
    const from = reloc.get(i);
    if (from !== undefined && prevKeys.has(from)) {
      keys.set(i, prevKeys.get(from)!);
      used.add(from);
    }
  });
  next.cells.forEach((c, i) => {
    if (!c || keys.has(i)) return;
    const p = sameBoard ? prev!.cells[i] : null;
    if (p && p.piece === c.piece && p.team === c.team && prevKeys.has(i) && !used.has(i)) {
      keys.set(i, prevKeys.get(i)!);
    } else {
      keys.set(i, nextKey++);
    }
  });
  return keys;
}

/** Relative luminance-based outline colour for a team colour. */
export function outlineFor(hex: string): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return "#15151a";
  const n = parseInt(m[1], 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.18 ? "#e9e6dc" : "#15151a";
}

/** Inner markup of an <svg> element string. */
export function svgInner(svg: string): string {
  const start = svg.indexOf(">", svg.search(/<svg\b/i));
  const end = svg.lastIndexOf("</svg>");
  return start >= 0 && end > start ? svg.slice(start + 1, end) : svg;
}

/** Eval bar fill (0..1) for team 0 from centipawns. */
export function evalFill(cp: number): number {
  if (Math.abs(cp) >= 29000) return cp > 0 ? 1 : 0;
  return 1 / (1 + Math.exp(-cp / 350));
}

/**
 * Hex boards (axial x = q, y = r, pointy-top cells one unit wide): each active
 * cell's top-left corner in board units, and the board's width and height.
 * `rot` 2 turns the board around; other turns are ignored on hex boards.
 */
export function hexLayout(active: boolean[], w: number, rot: number): { pos: [number, number][]; dims: [number, number] } {
  const flip = ((rot % 4) + 4) % 4 === 2 ? -1 : 1;
  const raw: [number, number][] = active.map((_, c) => {
    const q = c % w, r = Math.floor(c / w);
    return [flip * (q + r / 2), flip * (-r * Math.sqrt(3) / 2)];
  });
  const on = raw.filter((_, c) => active[c]);
  const minX = Math.min(...on.map((p) => p[0])), minY = Math.min(...on.map((p) => p[1]));
  const maxX = Math.max(...on.map((p) => p[0])), maxY = Math.max(...on.map((p) => p[1]));
  // Centre at (x + 0.5, y + 0.5) so square-board drawing code keeps working.
  const pos = raw.map(([x, y]) => [x - minX, y - minY + 0.08] as [number, number]);
  return { pos, dims: [maxX - minX + 1, maxY - minY + 1.16] };
}

/** Polygon points of a pointy-top hex cell drawn in a `size`-wide box at (x, y). */
export function hexPoints(x: number, y: number, size: number, inset = 0): string {
  const cx = x + size / 2, cy = y + size / 2;
  const rad = size / Math.sqrt(3) - inset;
  return Array.from({ length: 6 }, (_, i) => {
    const a = Math.PI / 6 + (i * Math.PI) / 3;
    return `${(cx + rad * Math.cos(a)).toFixed(1)},${(cy + rad * Math.sin(a)).toFixed(1)}`;
  }).join(" ");
}
