import { describe, expect, it } from "vitest";
import { allSets, artFor, builtinSets, TYPES } from "./pieceSets";

describe("piece sets", () => {
  it("ships six complete original sets", () => {
    expect(builtinSets.map((s) => s.id)).toEqual(["minimal", "line", "lowpoly", "ornate", "concrete", "deco"]);
    for (const s of builtinSets) for (const t of TYPES) expect(s.svgs[t], `${s.id}/${t}`).toMatch(/^<svg[^>]*viewBox="0 0 100 100">.+<\/svg>$/);
  });
  it("falls back from a partial mod set to the default set, then to the piece's own art", () => {
    const sets = allSets([{ id: "m:saucer", name: "Saucer", description: "", svgs: { pawn: "<svg>pawn</svg>" } }]);
    const piece = (id: string, svg: string | null = null) => ({ id, name: id, symbol: "X", svg, value: 1, royal: false, castlePartner: false, effect: "normalCapture", description: null });
    expect(artFor(sets, "m:saucer", piece("pawn"))).toBe("<svg>pawn</svg>");
    expect(artFor(sets, "m:saucer", piece("rook"))).toBe(builtinSets[0].svgs.rook);
    expect(artFor(sets, "lowpoly", piece("alien", "<svg>alien</svg>"))).toBe("<svg>alien</svg>");
  });
});
