// Guards for the i18n layer: locales stay in sync, every key used in code exists,
// and no visible UI text is hardcoded in components.
import { describe, expect, it } from "vitest";
import en from "./locales/en.json";
import es from "./locales/es.json";

const raw = import.meta.glob(["./*.ts", "./*.tsx", "!./*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const sources = Object.entries(raw).map(([f, src]) => ({ f, src: src.replace(/\/\*[\s\S]*?\*\/|(^|[^:])\/\/.*$/gm, "$1") }));
const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(",");

describe("i18n", () => {
  it("scans the UI sources", () => expect(sources.length).toBeGreaterThan(10));
  it("en and es have the same keys, no empty strings, same placeholders", () => {
    const ek = Object.keys(en).sort();
    expect(Object.keys(es).sort()).toEqual(ek);
    for (const k of ek) {
      const a = (en as Record<string, string>)[k], b = (es as Record<string, string>)[k];
      expect(a.trim(), `en ${k}`).not.toBe("");
      expect(b.trim(), `es ${k}`).not.toBe("");
      expect(placeholders(b), `placeholders of ${k}`).toBe(placeholders(a));
    }
  });

  it("every literal key passed to t() exists", () => {
    const missing: string[] = [];
    for (const { f, src } of sources) {
      for (const m of src.matchAll(/\bt\("([^"]+)"/g)) if (!(m[1] in en)) missing.push(`${f}: ${m[1]}`);
      // Template keys like t(`tour.${step.key}.title`): check every expansion we know about.
      for (const m of src.matchAll(/\bt\(`([a-z]+)\.\$\{[^}]+\}\.([a-z]+)`/g)) {
        const found = Object.keys(en).some((k) => k.startsWith(`${m[1]}.`) && k.endsWith(`.${m[2]}`));
        if (!found) missing.push(`${f}: ${m[0]}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("components contain no hardcoded visible text", () => {
    const allowed = new Set(["ChessForge", "PGN", "UCI", "Aa", "XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"]);
    const bad: string[] = [];
    for (const { f, src } of sources.filter((s) => s.f.endsWith(".tsx"))) {
      // Text between a JSX tag and the next tag / expression.
      for (const m of src.matchAll(/<\/?[A-Za-z][\w.]*(?:\s[^<>]*?)?>([^<>{}]*[A-Za-z]{2,}[^<>{}]*)(?=[<{])/g)) {
        const text = m[1].trim();
        if (text && !allowed.has(text) && !/[=;()]/.test(text)) bad.push(`${f}: "${text}"`);
      }
      // String literals in user-facing attributes.
      for (const m of src.matchAll(/\b(aria-label|title|placeholder|data-tip|label|alt|sub)="([^"]*[A-Za-z]{2,}[^"]*)"/g)) {
        if (!allowed.has(m[2])) bad.push(`${f}: ${m[1]}="${m[2]}"`);
      }
    }
    expect(bad).toEqual([]);
  });
});
