// The Lab report export: a run becomes a Markdown table / an HTML table, with
// table cells and HTML escaped.
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const { toHtml, toMarkdown } = await import("./labhistory");

const run = { id: 1, ts: 1_700_000_000, kind: "disagree", title: "depth 6, 40 positions", data: { found: [{ game: "A | B", move: "12", a: "Nf3", aScore: 20, b: "e4", bScore: -5, referee: "Nf3", refereeScore: 31, fen: "8/8/8/8/8/8/8/K6k w - - 0 1" }] } };

describe("lab report", () => {
  it("writes a Markdown table and escapes pipes", () => {
    const md = toMarkdown([run]);
    expect(md).toContain("| --- |");
    expect(md).toContain("A \\| B · 12");
    expect(md).toContain("Nf3 0.31");
  });
  it("writes HTML with the text escaped", () => {
    const html = toHtml([{ ...run, data: { found: [{ ...run.data.found[0], game: "<script>" }] } }]);
    expect(html).toContain("&lt;script&gt;");
    expect(html).not.toContain("<script>");
    expect(html.startsWith("<!DOCTYPE html>")).toBe(true);
  });
});
