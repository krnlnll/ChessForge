import { describe, expect, it } from "vitest";
import { layout3d, project, type BrainNode } from "./brain";

const node = (id: number, parent: number | null, ply: number): BrainNode => ({ id, parent, san: `m${id}`, ply, visits: 1, score: 0, pv: false });

describe("brain map 3D", () => {
  const nodes = [node(0, null, 0), node(1, 0, 1), node(2, 0, 1), node(3, 1, 2), node(4, 1, 2), node(5, 2, 2)];
  const pos = layout3d(nodes);
  it("puts every node at its depth's distance from the root", () => {
    expect(pos.get(0)).toEqual([0, 0, 0]);
    const dist = (id: number) => Math.hypot(...pos.get(id)!);
    expect(dist(1)).toBeCloseTo(dist(2));
    expect(dist(3)).toBeCloseTo(2 * dist(1));
    expect(new Set(nodes.map((n) => pos.get(n.id)!.join())).size).toBe(nodes.length);
  });
  it("rotation keeps the root at the centre and turns the rest", () => {
    const [x, y] = project([0, 0, 0], 1, 0.5);
    expect([x, y]).toEqual([170, 170]);
    const a = project(pos.get(3)!, 0, 0), b = project(pos.get(3)!, Math.PI / 2, 0);
    expect(a[0]).not.toBeCloseTo(b[0]);
    // Nearer points are drawn bigger (perspective).
    expect(project([0, 0, -50], 0, 0)[3]).toBeGreaterThan(project([0, 0, 50], 0, 0)[3]);
  });
});
