import { describe, expect, it } from "vitest";
import { newerThan } from "./update";

describe("update", () => {
  it("compares semantic versions", () => {
    expect(newerThan("v0.2.0", "0.1.9")).toBe(true);
    expect(newerThan("0.1.0", "0.1.0")).toBe(false);
    expect(newerThan("v1.0.0-beta", "1.0.1")).toBe(false);
  });
});
