import { describe, expect, it } from "vitest";
import { buildGraph, fenPieces, MAX_EDGES, MAX_NEURONS, type MindSnap } from "./mindgraph";

const labels = { pieces: "P", terms: "T", eval: "E", depth: (d: number) => `D${d}`, move: "M" };
const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

describe("mind graph", () => {
  it("reads the pieces of a FEN with a1 = 0", () => {
    const p = fenPieces(START);
    expect(p.length).toBe(32);
    expect(p.find((x) => x.square === 4)?.piece).toBe("K");
    expect(p.find((x) => x.square === 60)?.piece).toBe("k");
  });

  it("joins the piece, the depths and the move played with a glowing path", () => {
    const s: MindSnap = {
      engine: "x", fen: START, depth: 2, nodes: 100, millis: 10, evalTotal: 20, evalTerms: [["material", 0], ["pst", 20]],
      thoughts: [
        { depth: 1, top: [["e4", 30], ["d4", 25]], topUci: ["e2e4", "d2d4"] },
        { depth: 2, top: [["d4", 28], ["e4", 20]], topUci: ["d2d4", "e2e4"] },
      ],
    };
    const g = buildGraph(s, (k) => k, labels);
    expect(g.layers).toEqual(["P", "T", "E", "D1", "D2", "M"]);
    expect(g.edges.every((e) => e.a >= 0 && e.b >= 0 && e.a < g.neurons.length && e.b < g.neurons.length)).toBe(true);
    const pawn = g.neurons.findIndex((n) => n.square === 12); // e2
    const e4 = g.neurons.findIndex((n) => n.layer === 3 && n.label === "e4");
    expect(g.edges.some((e) => e.a === pawn && e.b === e4 && e.hot)).toBe(true);
    // A change of mind (e4 then d4) is a hot edge from depth 1's choice to depth 2's.
    const d4 = g.neurons.findIndex((n) => n.layer === 4 && n.label === "d4");
    expect(g.edges.some((e) => e.a === e4 && e.b === d4 && e.hot)).toBe(true);
    const out = g.neurons.findIndex((n) => n.layer === 5);
    expect(g.edges.some((e) => e.a === d4 && e.b === out && e.hot)).toBe(true);
  });

  it("stays within its caps", () => {
    const thoughts = Array.from({ length: 40 }, (_, d) => ({ depth: d + 1, top: Array.from({ length: 30 }, (_, k) => [`m${k}`, k] as [string, number]), topUci: [] }));
    const g = buildGraph({ engine: "x", fen: START, depth: 40, nodes: 1, millis: 1, evalTotal: 0, evalTerms: [], thoughts }, (k) => k, labels);
    expect(g.neurons.length).toBeLessThanOrEqual(MAX_NEURONS);
    expect(g.edges.length).toBeLessThanOrEqual(MAX_EDGES);
  });
});
