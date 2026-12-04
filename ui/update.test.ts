import { describe, expect, it } from "vitest";
import { newerThan } from "./update";
import { CHANGELOG, newSince } from "./changelog";

describe("update", () => {
  it("compares semantic versions", () => {
    expect(newerThan("v0.2.0", "0.1.9")).toBe(true);
    expect(newerThan("0.1.0", "0.1.0")).toBe(false);
    expect(newerThan("v1.0.0-beta", "1.0.1")).toBe(false);
  });

  it("shows the notes of versions newer than the last one seen", () => {
    expect(newSince(null, CHANGELOG[0].version, newerThan)).toHaveLength(CHANGELOG.length);
    expect(newSince(CHANGELOG[0].version, CHANGELOG[0].version, newerThan)).toHaveLength(0);
    expect(newSince("0.0.1", "0.1.0", newerThan).map((r) => r.version)).toContain("0.1.0");
    for (const r of CHANGELOG) expect(r.notes.en.length).toBe(r.notes.es.length);
  });
});
