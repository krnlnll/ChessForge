import { describe, expect, it } from "vitest";
import { contrast, isHex } from "./contrast";
import { builtins, MONO, randomMono } from "./themes";

describe("theme contrast", () => {
  it("measures known pairs", () => {
    expect(contrast("#000000", "#ffffff")).toBeCloseTo(21, 0);
    expect(contrast("#777", "#777")).toBeCloseTo(1, 5);
  });

  it("every built-in background keeps body text readable (WCAG AA, 4.5:1)", () => {
    const checked: string[] = [];
    for (const th of builtins.filter((x) => x.layer === "background")) {
      const text = th.vars["--text"], panel = th.vars["--panel-bg"];
      if (!isHex(text) || !isHex(panel)) continue;
      checked.push(th.id);
      expect(contrast(text, panel), `${th.id}: text on panels`).toBeGreaterThanOrEqual(4.5);
    }
    expect(checked.length).toBeGreaterThan(3);
  });

  it("every built-in board tells light and dark squares apart", () => {
    for (const th of builtins.filter((x) => x.layer === "board")) {
      const a = th.vars["--sq-light"], b = th.vars["--sq-dark"];
      if (isHex(a) && isHex(b)) expect(contrast(a, b), th.id).toBeGreaterThan(1.2);
    }
  });

  it("the black-and-white family only names presets that exist, and the draw reaches all of them", () => {
    for (const layer of ["background", "buttons", "board"] as const) {
      for (const id of MONO[layer]) expect(builtins.some((x) => x.layer === layer && x.id === id), `${layer}.${id}`).toBe(true);
    }
    const seen = new Set<string>();
    for (let i = 0; i < 400; i++) {
      const r = randomMono(() => ((i * 7919) % 400) / 400);
      seen.add(r.theme.background).add(`b:${r.theme.buttons}`).add(`q:${r.theme.board}`).add(`p:${r.pieceSet}`);
    }
    expect(seen.size).toBe(MONO.background.length + MONO.buttons.length + MONO.board.length + MONO.pieceSet.length);
  });

  it("black-and-white text and coordinates stay readable", () => {
    for (const th of builtins.filter((x) => x.layer === "background" && (MONO.background as readonly string[]).includes(x.id))) {
      expect(contrast(th.vars["--text-dim"], th.vars["--panel-bg"]), `${th.id}: dim text`).toBeGreaterThanOrEqual(4.5);
    }
    for (const th of builtins.filter((x) => x.layer === "board" && (MONO.board as readonly string[]).includes(x.id))) {
      expect(contrast(th.vars["--coord"], th.vars["--sq-dark"]), `${th.id}: coordinates on dark squares`).toBeGreaterThanOrEqual(3);
    }
  });
});
