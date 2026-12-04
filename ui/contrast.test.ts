import { describe, expect, it } from "vitest";
import { contrast, isHex } from "./contrast";
import { builtins } from "./themes";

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
});
