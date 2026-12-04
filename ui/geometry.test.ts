import { describe, expect, it } from "vitest";
import { evalFill, hexLayout, hexPoints, outlineFor, pieceKeys, screenDims, sqName, svgInner, toScreen } from "./geometry";
import type { GameView } from "./api";

function view(cells: GameView["cells"], cursor: number, last: GameView["last"] = null): GameView {
  return { boardId: "b", cells, cursor, last } as GameView;
}

describe("geometry", () => {
  it("maps cells to screen for all rotations", () => {
    // a1 on 8x8 is bottom-left unrotated.
    expect(toScreen(0, 8, 8, 0)).toEqual([0, 7]);
    expect(toScreen(0, 8, 8, 2)).toEqual([7, 0]);
    expect(toScreen(0, 8, 8, 1)).toEqual([0, 0]);
    expect(toScreen(0, 8, 8, 3)).toEqual([7, 7]);
    expect(screenDims(10, 6, 1)).toEqual([6, 10]);
    expect(sqName(12, 8)).toBe("e2");
  });

  it("keeps piece keys across a move so it animates", () => {
    const p = { piece: "pawn", team: 0, frozen: false };
    const a = view([p, null, null], 0);
    const k1 = pieceKeys(null, new Map(), a);
    const b = view([null, null, p], 1, { from: 0, to: 2, relocations: [[0, 2]] });
    const k2 = pieceKeys(a, k1, b);
    expect(k2.get(2)).toBe(k1.get(0));
    // Navigation jump: no relocation reuse, new key.
    const c = view([null, p, null], 5);
    const k3 = pieceKeys(b, k2, c);
    expect(k3.get(1)).not.toBe(k2.get(2));
  });

  it("picks readable outlines, strips svg wrapper, eval fill", () => {
    expect(outlineFor("#23232b")).toBe("#e9e6dc");
    expect(outlineFor("#f4f1e8")).toBe("#15151a");
    expect(svgInner('<svg viewBox="0 0 1 1"><path/></svg>')).toBe("<path/>");
    expect(evalFill(0)).toBeCloseTo(0.5);
    expect(evalFill(29990)).toBe(1);
  });
  it("lays hex cells out with all six neighbours one cell apart", () => {
    // A radius-1 hexagon in a 3x3 axial grid: corners (0,0) and (2,2) are holes.
    const active = [false, true, true, true, true, true, true, true, false];
    const { pos, dims } = hexLayout(active, 3, 0);
    const d = (a: number, b: number) => Math.hypot(pos[a][0] - pos[b][0], pos[a][1] - pos[b][1]);
    for (const n of [1, 2, 3, 5, 6, 7]) expect(d(4, n)).toBeCloseTo(1, 5);
    expect(dims[0]).toBeCloseTo(3, 5);
    // Turning the board around keeps the same distances.
    const flipped = hexLayout(active, 3, 2).pos;
    expect(Math.hypot(flipped[4][0] - flipped[1][0], flipped[4][1] - flipped[1][1])).toBeCloseTo(1, 5);
    expect(hexPoints(0, 0, 100).split(" ")).toHaveLength(6);
  });
});
