// Look and feel: visual settings, the Ctrl+K command palette, configurable
// shortcuts, a theme editor and a piece-set generator that save as mods, a
// printable poster, a wallpaper, and soft music for the cinematic replay.
// Everything is drawn locally; nothing is downloaded.
import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { ArrowDown, ArrowUp, Pin, PinOff } from "lucide-react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, type CatalogView, type GameView, type PieceView } from "./api";
import type { Prefs } from "./App";
import { contrast } from "./contrast";
import { draw, standalone } from "./exporter";
import { boardName, reasonText, t, teamName } from "./i18n";
import { Slider, Toggle } from "./ui";

const used = (id: string) => void api.challengeUsed(id).catch(() => undefined);

// ---------------------------------------------------------------- zoom ----

/** Interface zoom (75–200 %), applied to the whole page. */
export function applyZoom(percent: number) {
  const z = Math.min(200, Math.max(75, percent || 100));
  (document.documentElement.style as CSSStyleDeclaration & { zoom: string }).zoom = z === 100 ? "" : String(z / 100);
}

// ----------------------------------------------------------- shortcuts ----

/** Actions that can have a shortcut, with their default keys. */
export const SHORTCUTS: { id: string; def: string }[] = [
  { id: "palette", def: "Ctrl+K" },
  { id: "focus", def: "Alt+Z" },
  { id: "flip", def: "Alt+F" },
  { id: "back", def: "Alt+ArrowLeft" },
  { id: "forward", def: "Alt+ArrowRight" },
  { id: "settings", def: "Ctrl+," },
  { id: "lab", def: "Alt+L" },
  { id: "challenges", def: "Alt+C" },
  { id: "board3d", def: "Alt+3" },
];

/** "Ctrl+Shift+K" style name of a key press (modifier-only presses give ""). */
export function comboOf(e: { key: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }): string {
  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return "";
  const k = e.key.length === 1 ? e.key.toUpperCase() : e.key;
  return [e.ctrlKey || e.metaKey ? "Ctrl" : "", e.altKey ? "Alt" : "", e.shiftKey && e.key.length > 1 ? "Shift" : "", k].filter(Boolean).join("+");
}

export const keyFor = (keys: Record<string, string>, id: string) => keys[id] ?? SHORTCUTS.find((s) => s.id === id)?.def ?? "";

/** Run the action bound to a key press (ignored while typing in a field). */
export function useShortcuts(keys: Record<string, string>, run: Record<string, () => void>) {
  const live = useRef(run);
  live.current = run;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || el.isContentEditable)) return;
      const combo = comboOf(e);
      if (!combo) return;
      const hit = SHORTCUTS.find((s) => keyFor(keys, s.id) === combo);
      if (hit && live.current[hit.id]) {
        e.preventDefault();
        live.current[hit.id]();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [keys]);
}

export function ShortcutsEditor({ keys, setKeys }: { keys: Record<string, string>; setKeys: (k: Record<string, string>) => void }) {
  const [wait, setWait] = useState<string | null>(null);
  const clash = (id: string) => {
    const k = keyFor(keys, id);
    return !!k && SHORTCUTS.some((s) => s.id !== id && keyFor(keys, s.id) === k);
  };
  return (
    <div className="stack">
      <table className="kv-table">
        <tbody>
          {SHORTCUTS.map((s) => (
            <tr key={s.id}>
              <td>{t(`keys.${s.id}`)}</td>
              <td>
                <button className={`btn small mono${clash(s.id) ? " danger" : ""}`} aria-label={t("keys.change", { action: t(`keys.${s.id}`) })}
                  onClick={() => setWait(s.id)}
                  onKeyDown={(e) => {
                    if (wait !== s.id) return;
                    e.preventDefault();
                    if (e.key === "Escape") return setWait(null);
                    const c = comboOf(e);
                    if (!c) return;
                    setKeys({ ...keys, [s.id]: c });
                    setWait(null);
                    used("shortcuts");
                  }}>
                  {wait === s.id ? t("keys.press") : keyFor(keys, s.id) || t("keys.none")}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {SHORTCUTS.some((s) => clash(s.id)) && <p className="small error">{t("keys.clash")}</p>}
      <p className="hint">{t("keys.hint")}</p>
      <button className="btn small" onClick={() => setKeys({})}>{t("keys.reset")}</button>
    </div>
  );
}

// ------------------------------------------------------ command palette ----

export interface PaletteAction { id: string; label: string; group: string; run: () => void; keys?: string }

/** Ctrl+K: type to find any action, Enter to run it. */
export function CommandPalette({ actions, onClose }: { actions: PaletteAction[]; onClose: () => void }) {
  const [q, setQ] = useState("");
  const [i, setI] = useState(0);
  const list = useMemo(() => {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    return actions.filter((a) => words.every((w) => `${a.label} ${a.group}`.toLowerCase().includes(w))).slice(0, 40);
  }, [actions, q]);
  useEffect(() => setI(0), [q]);
  const go = (a: PaletteAction | undefined) => {
    if (!a) return;
    onClose();
    used("palette");
    a.run();
  };
  return (
    <div className="modal-back palette-back" onPointerDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="palette" role="dialog" aria-modal="true" aria-label={t("palette.title")}>
        <input autoFocus className="palette-input" value={q} placeholder={t("palette.placeholder")} aria-label={t("palette.placeholder")}
          role="combobox" aria-expanded="true" aria-controls="palette-list" aria-activedescendant={list[i] ? `pal-${list[i].id}` : undefined}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") { e.preventDefault(); onClose(); }
            else if (e.key === "ArrowDown") { e.preventDefault(); setI((x) => Math.min(list.length - 1, x + 1)); }
            else if (e.key === "ArrowUp") { e.preventDefault(); setI((x) => Math.max(0, x - 1)); }
            else if (e.key === "Enter") { e.preventDefault(); go(list[i]); }
          }} />
        <ul id="palette-list" role="listbox" className="palette-list">
          {list.map((a, k) => (
            <li key={a.id} id={`pal-${a.id}`} role="option" aria-selected={k === i} className={k === i ? "on" : ""}
              onPointerEnter={() => setI(k)} onClick={() => go(a)}>
              <span className="grow">{a.label}</span>
              <span className="dim small">{a.group}</span>
              {a.keys && <kbd>{a.keys}</kbd>}
            </li>
          ))}
          {!list.length && <li className="dim">{t("palette.none")}</li>}
        </ul>
      </div>
    </div>
  );
}

// -------------------------------------------------- side panel layout ----

export const PANELS = ["game", "roundtable", "annot", "analysis", "opening", "moves"];

/** The player's order of the side cards (unknown or new cards keep their default place). */
export function panelOrder(saved: string[]): string[] {
  return [...saved.filter((p) => PANELS.includes(p)), ...PANELS.filter((p) => !saved.includes(p))];
}

/** One side card the player can move up, down, or pin to the top. */
export function PanelSlot({ id, prefs, setPrefs, children }: { id: string; prefs: Prefs; setPrefs: (p: Partial<Prefs>) => void; children: ReactNode }) {
  const order = panelOrder(prefs.panelOrder);
  const i = order.indexOf(id);
  const pinned = prefs.panelPinned.includes(id);
  const move = (d: number) => {
    const o = [...order];
    const j = i + d;
    if (j < 0 || j >= o.length) return;
    [o[i], o[j]] = [o[j], o[i]];
    setPrefs({ panelOrder: o });
    used("panels");
  };
  const name = t(`panel.${id}`);
  return (
    <div className={`panel-slot${pinned ? " pinned" : ""}`} data-panel={id} style={{ order: (pinned ? -100 : 10) + i }}>
      <div className="slot-tools">
        <button className="icon-btn" onClick={() => move(-1)} disabled={i === 0} aria-label={t("panel.up", { name })} title={t("panel.up", { name })}><ArrowUp size={12} /></button>
        <button className="icon-btn" onClick={() => move(1)} disabled={i === order.length - 1} aria-label={t("panel.down", { name })} title={t("panel.down", { name })}><ArrowDown size={12} /></button>
        <button className="icon-btn" aria-pressed={pinned} onClick={() => { setPrefs({ panelPinned: pinned ? prefs.panelPinned.filter((p) => p !== id) : [...prefs.panelPinned, id] }); used("panels"); }}
          aria-label={t(pinned ? "panel.unpin" : "panel.pin", { name })} title={t(pinned ? "panel.unpin" : "panel.pin", { name })}>{pinned ? <PinOff size={12} /> : <Pin size={12} />}</button>
      </div>
      {children}
    </div>
  );
}

// ---------------------------------------------------------- settings ----

export const ENVS = ["studio", "park", "night", "cafe"] as const;
export const CAMS = ["swing", "overhead", "follow", "orbit"] as const;

export function VisualSettings({ prefs, setPrefs }: { prefs: Prefs; setPrefs: (p: Partial<Prefs>) => void }) {
  const on = (k: keyof Prefs, id: string) => (v: boolean) => { setPrefs({ [k]: v } as Partial<Prefs>); if (v) used(id); };
  return (
    <>
      <Toggle label={t("vis.animated")} checked={prefs.animatedPieces} onChange={on("animatedPieces", "animated")} hint={t("vis.animatedHint")} />
      <Toggle label={t("vis.particles")} checked={prefs.particles} onChange={on("particles", "particles")} hint={t("vis.particlesHint")} />
      <Toggle label={t("vis.focus")} checked={prefs.focus} onChange={on("focus", "focus")} hint={t("vis.focusHint")} />
      <Toggle label={t("vis.table")} checked={prefs.tableMode} onChange={on("tableMode", "table")} hint={t("vis.tableHint")} />
      <Slider label={t("vis.zoom")} min={75} max={200} step={5} value={prefs.zoom} onChange={(v) => { setPrefs({ zoom: v }); if (v !== 100) used("zoom"); }} format={(v) => `${v} %`} />
      <label>{t("vis.env")}
        <select value={prefs.env3d} onChange={(e) => { setPrefs({ env3d: e.target.value }); used("env3d"); }}>
          {ENVS.map((x) => <option key={x} value={x}>{t(`vis.env.${x}`)}</option>)}
        </select>
      </label>
      <label>{t("vis.cam")}
        <select value={prefs.cinemaCam} onChange={(e) => { setPrefs({ cinemaCam: e.target.value }); used("cameras"); }}>
          {CAMS.map((x) => <option key={x} value={x}>{t(`vis.cam.${x}`)}</option>)}
        </select>
      </label>
      <Toggle label={t("vis.music")} checked={prefs.cinemaMusic} onChange={(v) => setPrefs({ cinemaMusic: v })} hint={t("vis.musicHint")} />
      <p className="hint">{t("vis.envHint")}</p>
      <button className="btn small" onClick={() => { setPrefs({ theme: { background: "eink", buttons: "eink", board: "eink" }, animMs: 0, particles: false, animatedPieces: false }); used("eink"); }}>{t("vis.eink")}</button>
      <p className="hint">{t("vis.einkHint")}</p>
      <p className="eyebrow">{t("keys.title")}</p>
      <ShortcutsEditor keys={prefs.keys} setKeys={(k) => setPrefs({ keys: k })} />
    </>
  );
}

// ------------------------------------------------------- theme editor ----

const THEME_FIELDS: Record<string, [string, string][]> = {
  board: [["--sq-light", "#eed9b6"], ["--sq-dark", "#b07c52"], ["--sq-border", "#5a3b22"], ["--coord", "#5a3b22"]],
  background: [["--bg", "#1d2330"], ["--panel-bg", "#262d3d"], ["--surface-2", "#30384b"], ["--panel-border", "#3c4660"], ["--text", "#eef1f8"], ["--text-dim", "#a9b1c6"], ["--accent", "#6ea8ff"], ["--field-bg", "#1a2030"], ["--field-border", "#3c4660"]],
  buttons: [["--btn-bg", "#30384b"], ["--btn-text", "#eef1f8"], ["--btn-hover-bg", "#3a4459"], ["--btn-primary-bg", "#6ea8ff"], ["--btn-primary-text", "#0d1220"]],
};

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40);

export function ThemeEditorCard({ setCatalog, onError }: { setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void }) {
  const [layer, setLayer] = useState<"board" | "background" | "buttons">("board");
  const [name, setName] = useState("");
  const [vals, setVals] = useState<Record<string, string>>(() => Object.fromEntries(Object.values(THEME_FIELDS).flat()));
  const [msg, setMsg] = useState("");
  const fields = THEME_FIELDS[layer];
  const vars = Object.fromEntries(fields.map(([k]) => [k, vals[k]]));
  const textRatio = layer === "background" ? contrast(vals["--text"], vals["--panel-bg"]) : layer === "buttons" ? contrast(vals["--btn-text"], vals["--btn-bg"]) : contrast(vals["--sq-light"], vals["--sq-dark"]);
  const low = layer === "board" ? textRatio < 1.35 : textRatio < 4.5;
  return (
    <div className="stack">
      <p className="hint">{t("themeEd.hint")}</p>
      <div className="chips" role="radiogroup" aria-label={t("themeEd.layer")}>
        {(["board", "background", "buttons"] as const).map((l) => (
          <button key={l} className="chip" role="radio" aria-checked={layer === l} onClick={() => setLayer(l)}>{t(`themeEd.${l}`)}</button>
        ))}
      </div>
      <div className="theme-ed-grid">
        {fields.map(([k]) => (
          <label key={k} className="row">
            <input type="color" value={vals[k]} onChange={(e) => setVals({ ...vals, [k]: e.target.value })} aria-label={k} />
            <span className="mono small">{k}</span>
          </label>
        ))}
      </div>
      <div className="theme-ed-preview" style={vars as CSSProperties} aria-hidden>
        {layer === "board" && <div className="mini-board" style={{ gridTemplateColumns: "repeat(4, 1fr)", border: "3px solid var(--sq-border)" }}>
          {Array.from({ length: 16 }, (_, i) => <div key={i} style={{ background: (i % 4 + Math.floor(i / 4)) % 2 ? "var(--sq-dark)" : "var(--sq-light)" }} />)}
        </div>}
        {layer === "background" && <div style={{ background: "var(--bg)", padding: 10 }}><div style={{ background: "var(--panel-bg)", color: "var(--text)", border: "1px solid var(--panel-border)", padding: 8, borderRadius: 6 }}>{t("preview.sample")} <span style={{ color: "var(--accent)" }}>●</span> <span style={{ color: "var(--text-dim)" }}>{t("themeEd.dim")}</span></div></div>}
        {layer === "buttons" && <div className="row" style={{ padding: 8 }}>
          <span style={{ background: "var(--btn-bg)", color: "var(--btn-text)", padding: "4px 10px", borderRadius: 6 }}>{t("preview.sample")}</span>
          <span style={{ background: "var(--btn-primary-bg)", color: "var(--btn-primary-text)", padding: "4px 10px", borderRadius: 6 }}>{t("preview.go")}</span>
        </div>}
      </div>
      <p className={`small${low ? " error" : " dim"}`}>{t(layer === "board" ? "themeEd.squares" : "themeEd.contrast", { r: textRatio.toFixed(1) })}</p>
      <div className="row">
        <input className="grow" value={name} maxLength={40} placeholder={t("themeEd.name")} aria-label={t("themeEd.name")} onChange={(e) => setName(e.target.value)} />
        <button className="btn primary" disabled={!slug(name)} onClick={async () => {
          const id = slug(name);
          try {
            setCatalog(await api.modSave({ id: `theme-${id}`, name, author: "", description: t("themeEd.modDesc"), pieces: [], boards: [], themes: [{ id, name, layer, vars }] }));
            setMsg(t("themeEd.saved", { name }));
            used("themeEditor");
          } catch (e) { onError(e); }
        }}>{t("themeEd.save")}</button>
      </div>
      {msg && <p className="small ok">{msg}</p>}
    </div>
  );
}

// ------------------------------------------------- piece-set generator ----

const KINDS = ["pawn", "knight", "bishop", "rook", "queen", "king"] as const;
type GenStyle = "facet" | "round" | "rune";

/** One original piece drawing from a few parameters (deterministic). */
export function genPiece(kind: (typeof KINDS)[number], style: GenStyle, weight: number, seed: number): string {
  const O = "var(--pc-outline,#15151a)";
  const j = (k: number) => ((Math.sin(seed * 12.9898 + k * 78.233) * 43758.5453) % 1 + 1) % 1 * 4 - 2;
  const base = style === "round" ? '<path d="M22 88c0-6 8-10 28-10s28 4 28 10z"/>' : style === "rune" ? '<path d="M24 88l6-10h40l6 10z"/>' : '<path d="M22 88h56v-8H22z"/>';
  const neck = (w: number, top: number) => style === "round"
    ? `<path d="M${50 - w} 78Q${50 - w * 0.5} ${(78 + top) / 2} ${50 - w * 0.5} ${top}H${50 + w * 0.5}Q${50 + w * 0.5} ${(78 + top) / 2} ${50 + w} 78z"/>`
    : `<path d="M${50 - w} 78l${w * 0.5}-${78 - top}h${w}l${w * 0.5} ${78 - top}z"/>`;
  let top = "";
  switch (kind) {
    case "pawn":
      top = neck(14, 46) + (style === "rune" ? `<path d="M50 24l12 12-12 12-12-12z"/>` : `<circle cx="50" cy="${36 + j(1)}" r="${12 + j(2) / 2}"/>`);
      break;
    case "rook":
      top = neck(18, 34) + (style === "round" ? '<path d="M28 34v-14h10v6h8v-6h8v6h8v-6h10v14z"/>' : '<path d="M28 36V18h9v8h8v-8h10v8h8v-8h9v18z"/>');
      break;
    case "bishop":
      top = neck(13, 40) + (style === "rune"
        ? '<path d="M50 12l14 22-14 14-14-14z"/><path d="M44 30l12-8" fill="none"/>'
        : `<path d="M50 ${12 + j(3)}c10 8 14 16 14 22a14 12 0 0 1-28 0c0-6 4-14 14-22z"/><path d="M50 26v12M45 32h10" fill="none"/>`);
      break;
    case "knight":
      top = style === "round"
        ? '<path d="M32 78c0-20 4-34 10-42-6-2-10-8-8-14l10 2c10-6 26 0 30 14 3 12-2 24-6 40z"/><circle cx="56" cy="34" r="3" fill="' + O + '"/>'
        : style === "rune"
          ? '<path d="M32 78l4-30-8-6 8-22 16 6 18 14-4 38z"/><path d="M52 30l6 4" fill="none"/>'
          : `<path d="M32 78l2-28-8-8 10-20h14l20 18-4 38z"/><circle cx="${52 + j(4)}" cy="32" r="3" fill="${O}"/>`;
      break;
    case "queen":
      top = neck(16, 36) + (style === "round"
        ? '<circle cx="50" cy="24" r="8"/><path d="M30 38c4-8 8-10 10-8 2-6 6-8 10-8s8 2 10 8c2-2 6 0 10 8z"/>'
        : style === "rune"
          ? '<path d="M28 38l6-22 8 12 8-18 8 18 8-12 6 22z"/>'
          : '<path d="M28 38l4-20 9 10 9-16 9 16 9-10 4 20z"/><circle cx="50" cy="10" r="4"/>');
      break;
    case "king":
      top = neck(17, 38) + '<path d="M32 40c0-10 8-16 18-16s18 6 18 16z"/>' + (style === "rune"
        ? '<path d="M50 6v16M42 12l16 6M58 12l-16 6" fill="none"/>'
        : '<path d="M46 6h8v6h6v8h-6v6h-8v-6h-6v-8h6z"/>');
      break;
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><g fill="currentColor" stroke="${O}" stroke-width="${weight}" stroke-linejoin="round" stroke-linecap="round">${base}${top}</g></svg>`;
}

export function PieceGenCard({ setCatalog, onError }: { setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void }) {
  const [style, setStyle] = useState<GenStyle>("facet");
  const [weight, setWeight] = useState(3);
  const [seed, setSeed] = useState(1);
  const [name, setName] = useState("");
  const [msg, setMsg] = useState("");
  const svgs = useMemo(() => Object.fromEntries(KINDS.map((k) => [k, genPiece(k, style, weight, seed)])), [style, weight, seed]);
  return (
    <div className="stack">
      <p className="hint">{t("pgen.hint")}</p>
      <div className="chips" role="radiogroup" aria-label={t("pgen.style")}>
        {(["facet", "round", "rune"] as const).map((s) => <button key={s} className="chip" role="radio" aria-checked={style === s} onClick={() => setStyle(s)}>{t(`pgen.${s}`)}</button>)}
      </div>
      <Slider label={t("pgen.weight")} min={2} max={6} step={0.5} value={weight} onChange={setWeight} />
      <div className="piece-strip pgen-strip" aria-hidden>
        {KINDS.map((k, i) => (
          <div key={k} style={{ background: i % 2 ? "var(--sq-dark)" : "var(--sq-light)", color: i < 3 ? "#f4f1e8" : "#23232b" }}
            dangerouslySetInnerHTML={{ __html: svgs[k] }} />
        ))}
      </div>
      <div className="row">
        <button className="btn small" onClick={() => setSeed((x) => x + 1)}>{t("pgen.shuffle")}</button>
        <input className="grow" value={name} maxLength={40} placeholder={t("pgen.name")} aria-label={t("pgen.name")} onChange={(e) => setName(e.target.value)} />
        <button className="btn primary" disabled={!slug(name)} onClick={async () => {
          const id = slug(name);
          try {
            setCatalog(await api.modSave({ id: `set-${id}`, name, author: "", description: t("pgen.modDesc"), pieces: [], boards: [], pieceSets: [{ id, name, description: t("pgen.setDesc", { style: t(`pgen.${style}`) }), svgs }] }));
            setMsg(t("pgen.saved", { name }));
            used("pieceGen");
          } catch (e) { onError(e); }
        }}>{t("pgen.save")}</button>
      </div>
      {msg && <p className="small ok">{msg}</p>}
    </div>
  );
}

// ------------------------------------------------ poster and wallpaper ----

type Art = (p: PieceView | undefined) => string | null;

const css = (name: string, fallback: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

/** A printable poster (SVG): the final position, the moves and the result. */
export async function posterSvg(view: GameView, pieces: Map<string, PieceView>, art: Art, title: string): Promise<string> {
  const W = 1240, H = 1754, B = 900, x0 = (W - B) / 2, y0 = 230;
  const f = await api.gameFrames();
  const sq = B / Math.max(f.width, f.height);
  const light = css("--sq-light", "#e6e6e6"), dark = css("--sq-dark", "#a3a3a3");
  const cells: string[] = [];
  if (!f.hex) {
    f.active.forEach((on, c) => {
      if (!on) return;
      const x = x0 + (c % f.width) * sq, y = y0 + (f.height - 1 - Math.floor(c / f.width)) * sq;
      cells.push(`<rect x="${x}" y="${y}" width="${sq}" height="${sq}" fill="${(c % f.width + Math.floor(c / f.width)) % 2 ? light : dark}"/>`);
      const cell = f.frames[view.cursor]?.[c];
      if (cell) {
        const markup = art(pieces.get(cell.piece));
        const color = f.teams[cell.team]?.color ?? "#888";
        if (markup) cells.push(standalone(markup, color).replace("<svg", `<svg x="${x + sq * 0.05}" y="${y + sq * 0.05}" width="${sq * 0.9}" height="${sq * 0.9}"`).replace(/ width="100" height="100"/, ""));
      }
    });
  } else {
    // Hex boards: the same picture as the exported PNG, embedded as an image.
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = B;
    await draw(canvas.getContext("2d")!, f, view.cursor, B, art, pieces);
    cells.push(`<image x="${x0}" y="${y0}" width="${B}" height="${B}" href="${canvas.toDataURL("image/png")}"/>`);
  }
  const moves: string[] = [];
  const n = Math.max(1, view.teams.length);
  view.history.forEach((h, i) => {
    if (i % n === 0) moves.push(`${i / n + 1}. ${h.san}`);
    else moves[moves.length - 1] += ` ${h.san}`;
  });
  const cols = 3, perCol = Math.ceil(moves.length / cols) || 1, lh = Math.min(26, 520 / perCol);
  const text = moves.map((m, i) => `<text x="${120 + Math.floor(i / perCol) * 340}" y="${y0 + B + 90 + (i % perCol) * lh}" font-size="${Math.min(20, lh * 0.8)}">${esc(m)}</text>`).join("");
  const result = view.outcome.type === "ongoing" ? t("poster.ongoing") : t("poster.finished");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" font-family="Georgia, serif">
<rect width="${W}" height="${H}" fill="#fbfaf6"/>
<text x="${W / 2}" y="120" text-anchor="middle" font-size="64" fill="#1b1b1f">${esc(title)}</text>
<text x="${W / 2}" y="175" text-anchor="middle" font-size="26" fill="#666">${esc(`${boardName(view.boardId, view.boardName)} · ${new Date().toLocaleDateString()} · ${result}`)}</text>
<rect x="${x0 - 14}" y="${y0 - 14}" width="${B + 28}" height="${B + 28}" fill="#2b2b30"/>
${cells.join("\n")}
<g fill="#1b1b1f">${text}</g>
<text x="${W / 2}" y="${H - 50}" text-anchor="middle" font-size="18" fill="#999">ChessForge</text>
</svg>`;
}

const svgToPng = (svg: string, w: number, h: number) => new Promise<Uint8Array>((res, rej) => {
  const img = new Image();
  img.onload = () => {
    const c = document.createElement("canvas");
    c.width = w; c.height = h;
    c.getContext("2d")!.drawImage(img, 0, 0, w, h);
    c.toBlob((b) => (b ? b.arrayBuffer().then((a) => res(new Uint8Array(a))) : rej(new Error("the poster could not be drawn"))), "image/png");
  };
  img.onerror = () => rej(new Error("the poster could not be drawn"));
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
});

export function PosterCard({ view, pieces, art, onError, toast }: { view: GameView; pieces: Map<string, PieceView>; art: Art; onError: (e: unknown) => void; toast: (m: string) => void }) {
  const [title, setTitle] = useState("");
  const save = async (ext: "svg" | "png") => {
    const path = await saveDialog({ title: t("poster.save"), defaultPath: `chessforge-poster.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!path) return;
    try {
      const svg = await posterSvg(view, pieces, art, title.trim() || t("poster.defaultTitle"));
      await api.saveBytes(path, ext === "svg" ? new TextEncoder().encode(svg) : await svgToPng(svg, 2480, 3508));
      toast(t("export.saved", { path }));
      used("poster");
    } catch (e) { onError(e); }
  };
  return (
    <div className="stack">
      <p className="hint">{t("poster.hint")}</p>
      <input value={title} maxLength={60} placeholder={t("poster.defaultTitle")} aria-label={t("poster.titleLabel")} onChange={(e) => setTitle(e.target.value)} />
      <div className="row">
        <button className="btn small" onClick={() => void save("png")}>{t("poster.png")}</button>
        <button className="btn small" onClick={() => void save("svg")}>{t("poster.svg")}</button>
      </div>
    </div>
  );
}

/** A desktop-sized picture of the current position in the current theme. */
export async function wallpaperPng(cursor: number, pieces: Map<string, PieceView>, art: Art): Promise<Uint8Array> {
  const dpr = window.devicePixelRatio || 1;
  const W = Math.round(window.screen.width * dpr), H = Math.round(window.screen.height * dpr);
  const c = document.createElement("canvas");
  c.width = W; c.height = H;
  const ctx = c.getContext("2d")!;
  const g = ctx.createLinearGradient(0, 0, W, H);
  g.addColorStop(0, css("--surface-2", "#2a2f3a"));
  g.addColorStop(1, css("--accent", "#6ea8ff"));
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, W, H);
  const f = await api.gameFrames();
  const size = Math.round(Math.min(W, H) * 0.7);
  const board = document.createElement("canvas");
  board.width = board.height = size;
  await draw(board.getContext("2d")!, f, Math.min(cursor, f.frames.length - 1), size, art, pieces);
  ctx.shadowColor = "rgba(0,0,0,.45)";
  ctx.shadowBlur = size * 0.05;
  ctx.drawImage(board, (W - size) / 2, (H - size) / 2);
  return new Promise((res, rej) => c.toBlob((b) => (b ? b.arrayBuffer().then((a) => res(new Uint8Array(a))) : rej(new Error("the wallpaper could not be drawn"))), "image/png"));
}

export function WallpaperCard({ view, pieces, art, onError, toast }: { view: GameView; pieces: Map<string, PieceView>; art: Art; onError: (e: unknown) => void; toast: (m: string) => void }) {
  return (
    <div className="stack">
      <p className="hint">{t("wall.hint")}</p>
      <button className="btn small" onClick={async () => {
        const path = await saveDialog({ title: t("wall.save"), defaultPath: "chessforge-wallpaper.png", filters: [{ name: "PNG", extensions: ["png"] }] });
        if (!path) return;
        try { await api.saveBytes(path, await wallpaperPng(view.cursor, pieces, art)); toast(t("export.saved", { path })); used("wallpaper"); } catch (e) { onError(e); }
      }}>{t("wall.save")}</button>
    </div>
  );
}

/** Save a data: URL (from the 3D photo mode) as a PNG file. */
export async function savePhoto(url: string, toast: (m: string) => void) {
  const path = await saveDialog({ title: t("photo.save"), defaultPath: "chessforge-3d.png", filters: [{ name: "PNG", extensions: ["png"] }] });
  if (!path) return;
  const bytes = new Uint8Array(await (await fetch(url)).arrayBuffer());
  await api.saveBytes(path, bytes);
  toast(t("export.saved", { path }));
  used("photo3d");
}

// ------------------------------------------------------- ambient music ----

/**
 * Soft generated music for the cinematic replay: a slow chord progression of
 * sine tones (Web Audio, nothing downloaded). One timer per chord, no loop.
 */
export function startAmbient(): () => void {
  const ctx = new AudioContext();
  const out = ctx.createGain();
  out.gain.value = 0.0001;
  out.gain.exponentialRampToValueAtTime(0.06, ctx.currentTime + 2);
  out.connect(ctx.destination);
  const chords = [[220, 277.18, 329.63], [196, 246.94, 293.66], [174.61, 220, 261.63], [196, 246.94, 329.63]];
  let k = 0, timer = 0;
  const play = () => {
    const now = ctx.currentTime;
    for (const f of chords[k % chords.length]) {
      const o = ctx.createOscillator(), g = ctx.createGain();
      o.type = "sine";
      o.frequency.value = f;
      g.gain.setValueAtTime(0.0001, now);
      g.gain.exponentialRampToValueAtTime(0.33, now + 1.2);
      g.gain.exponentialRampToValueAtTime(0.0001, now + 4.4);
      o.connect(g).connect(out);
      o.start(now);
      o.stop(now + 4.5);
    }
    k++;
    timer = window.setTimeout(play, 4000);
  };
  play();
  return () => {
    window.clearTimeout(timer);
    out.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + 0.6);
    window.setTimeout(() => void ctx.close(), 700);
  };
}

// ------------------------------------------------------ end of game ----

/** Counts per team from the moves played: captures, checks, castles, promotions. */
export function gameNumbers(view: GameView) {
  return view.teams.map((_, ti) => {
    const mine = view.history.filter((h) => h.team === ti).map((h) => h.san);
    return {
      moves: mine.length,
      captures: mine.filter((s) => s.includes("x")).length,
      checks: mine.filter((s) => /[+#]$/.test(s)).length,
      castles: mine.filter((s) => s.startsWith("O-O")).length,
      promotions: mine.filter((s) => s.includes("=")).length,
    };
  });
}

/** A short card when a game ends: the result and what each side did. */
export function GameSummary({ view, onNew, onClose }: { view: GameView; onNew: () => void; onClose: () => void }) {
  useEffect(() => used("summary"), []);
  const o = view.outcome;
  const nums = gameNumbers(view);
  const title = o.type === "win" ? t("summary.win", { team: teamName(view.teams[o.team]?.name ?? "") }) : o.type === "draw" ? t("summary.draw") : "";
  const why = o.type === "ongoing" ? "" : reasonText(o.reason);
  return (
    <div className="modal-back" onPointerDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal summary" role="dialog" aria-modal="true" aria-labelledby="summary-title">
        <p className="eyebrow">{t("summary.eyebrow")}</p>
        <h2 id="summary-title">{title}</h2>
        {why && <p className="dim">{why}</p>}
        <table className="kv-table summary-table">
          <thead><tr><th />{view.teams.map((tm, i) => <th key={i}><span className="dot" style={{ background: tm.color }} /> {teamName(tm.name)}</th>)}</tr></thead>
          <tbody>
            {(["moves", "captures", "checks", "castles", "promotions"] as const).map((k) => (
              <tr key={k}><td>{t(`summary.${k}`)}</td>{nums.map((n, i) => <td key={i}>{n[k]}</td>)}</tr>
            ))}
          </tbody>
        </table>
        <div className="row end">
          <button className="btn" onClick={onClose} autoFocus>{t("common.close")}</button>
          <button className="btn primary" onClick={() => { onClose(); onNew(); }}>{t("summary.again")}</button>
        </div>
      </div>
    </div>
  );
}

/** A small picture of the board after `ply` moves (for hover previews). */
export async function plyPicture(ply: number, pieces: Map<string, PieceView>, art: Art, size = 168): Promise<string> {
  const f = await framesOnce();
  const c = document.createElement("canvas");
  c.width = c.height = size;
  await draw(c.getContext("2d")!, f, Math.max(0, Math.min(ply, f.frames.length - 1)), size, art, pieces);
  return c.toDataURL("image/png");
}

// The frames of the current game, fetched once per game length.
let frameCache: { key: string; p: Promise<Awaited<ReturnType<typeof api.gameFrames>>> } | null = null;
export const resetFrames = (key: string) => { if (frameCache?.key !== key) frameCache = null; currentKey = key; };
let currentKey = "";
function framesOnce() {
  if (!frameCache || frameCache.key !== currentKey) frameCache = { key: currentKey, p: api.gameFrames() };
  return frameCache.p;
}
