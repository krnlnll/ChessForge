// Mod workshop: visual piece-movement editor, visual board editor, save as a
// data mod, and .zip export/import. The UI drafts JSON; the Rust core previews,
// validates, writes and installs it.
import { useEffect, useMemo, useState, type CSSProperties } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Download, Upload } from "lucide-react";
import { RulesEditor, pickSquare, pickedSquares, type Picking, type RuleJson } from "./rules";
import { api, errText, type BoardDescJson, type CatalogView, type PieceDescJson, type Reach } from "./api";
import { outlineFor, svgInner } from "./geometry";
import { errorText, pieceName, t } from "./i18n";
import { ModsPanel } from "./managers";
import { Toggle } from "./ui";

type Kind = "leaper" | "rider";
type Mode = "both" | "move" | "capture";
interface Mark { kind: Kind; mode: Mode }
type Tool = { kind: Kind; mode: Mode } | "erase";
const R = 7; // grid radius (15 x 15)

/** Same expansion as the core's `expand` (for loading hand-written JSON). */
function expand(offs: [number, number][], sym: string | undefined): [number, number][] {
  const out: [number, number][] = [];
  for (const [a, b] of offs) {
    const c: [number, number][] = sym === "all" ? [[a, b], [-a, b], [a, -b], [-a, -b], [b, a], [-b, a], [b, -a], [-b, -a]] : sym === "mirror" ? [[a, b], [-a, b]] : [[a, b]];
    for (const p of c) if ((p[0] || p[1]) && !out.some((q) => q[0] === p[0] && q[1] === p[1])) out.push(p);
  }
  return out;
}

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

export function ModsHub({ catalog, setCatalog, onError, toast }: {
  catalog: CatalogView; setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void; toast: (s: string) => void;
}) {
  const [tab, setTab] = useState<"installed" | "piece" | "board">("installed");
  const [piece, setPiece] = useState<{ desc: PieceDescJson; svg: string | null } | null>(null);
  return (
    <>
      <div className="chips" role="tablist" aria-label={t("kit.tabs")}>
        {(["installed", "piece", "board"] as const).map((k) => (
          <button key={k} role="tab" className="chip" aria-pressed={tab === k} aria-selected={tab === k} onClick={() => setTab(k)}>{t(`kit.tab.${k}`)}</button>
        ))}
      </div>
      {tab === "installed" && <Gallery catalog={catalog} setCatalog={setCatalog} onError={onError} toast={toast} />}
      {tab === "piece" && <PieceEditor value={piece} onChange={setPiece} setCatalog={setCatalog} onError={onError} toast={toast} />}
      {tab === "board" && <BoardEditor catalog={catalog} draftPiece={piece} setCatalog={setCatalog} onError={onError} toast={toast} />}
    </>
  );
}

function Gallery({ catalog, setCatalog, onError, toast }: { catalog: CatalogView; setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void; toast: (s: string) => void }) {
  async function importZip() {
    const path = await open({ multiple: false, directory: false, title: t("kit.importTitle"), filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (typeof path !== "string") return;
    try {
      setCatalog(await api.modImport(path, false));
      toast(t("kit.imported"));
    } catch (e) {
      const msg = errText(e);
      if (msg.includes("already installed") && window.confirm(t("kit.overwrite"))) {
        try { setCatalog(await api.modImport(path, true)); toast(t("kit.imported")); } catch (e2) { onError(e2); }
      } else onError(msg);
    }
  }
  async function exportZip(modPath: string, id: string) {
    const out = await save({ title: t("kit.exportTitle"), defaultPath: `${id}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
    if (!out) return;
    try { await api.modExport(modPath, out); toast(t("kit.exported", { path: out })); } catch (e) { onError(e); }
  }
  return (
    <>
      <div className="row wrap">
        <button className="btn" onClick={importZip}><Upload size={15} /> {t("kit.import")}</button>
        <span className="hint">{t("kit.importHint")}</span>
      </div>
      <ul className="list">
        {catalog.mods.filter((m) => m.errors.length === 0).map((m) => (
          <li key={m.path}>
            <span className="col grow"><b>{m.name}</b><span className="hint">{m.id} {m.version}</span></span>
            <button className="btn small" onClick={() => exportZip(m.path, m.id)}><Download size={14} /> {t("kit.export")}</button>
          </li>
        ))}
      </ul>
      <ModsPanel catalog={catalog} onReload={async () => setCatalog(await api.reloadMods())} />
    </>
  );
}

// ------------------------------------------------------------------ piece editor

function PieceEditor({ value, onChange, setCatalog, onError, toast }: {
  value: { desc: PieceDescJson; svg: string | null } | null; onChange: (p: { desc: PieceDescJson; svg: string | null }) => void;
  setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void; toast: (s: string) => void;
}) {
  const [name, setName] = useState(value?.desc.name ?? "Wizard");
  const [symbol, setSymbol] = useState(value?.desc.symbol ?? "W");
  const [pvalue, setPvalue] = useState(value?.desc.value ?? 400);
  const [effect, setEffect] = useState(value?.desc.onCapture ?? "normalCapture");
  const [royal, setRoyal] = useState(!!value?.desc.royal);
  const [jumps, setJumps] = useState(true);
  const [svg, setSvg] = useState<string | null>(value?.svg ?? null);
  const [marks, setMarks] = useState<Map<string, Mark>>(() => {
    const m = new Map<string, Mark>();
    for (const p of value?.desc.moves ?? []) for (const [dx, dy] of expand(p.offsets, p.symmetry)) m.set(`${dx},${dy}`, { kind: p.kind ?? "leaper", mode: p.mode ?? "both" });
    return m;
  });
  const [tool, setTool] = useState<Tool>({ kind: "leaper", mode: "both" });
  const [reach, setReach] = useState<Reach[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [jsonIn, setJsonIn] = useState("");
  const [modId, setModId] = useState("my-pieces");

  const desc: PieceDescJson = useMemo(() => {
    const groups = new Map<string, [number, number][]>();
    for (const [k, m] of marks) {
      const g = `${m.kind}|${m.mode}`;
      if (!groups.has(g)) groups.set(g, []);
      groups.get(g)!.push(k.split(",").map(Number) as [number, number]);
    }
    return {
      id: slug(name) || "piece", name, symbol: symbol.toUpperCase().slice(0, 2) || "?", value: pvalue, royal, onCapture: effect,
      moves: [...groups].map(([g, offsets]) => {
        const [kind, mode] = g.split("|") as [Kind, Mode];
        return { kind, offsets, symmetry: "none", mode, jumps: kind === "leaper" ? jumps : true };
      }),
    };
  }, [marks, name, symbol, pvalue, royal, effect, jumps]);

  useEffect(() => {
    onChange({ desc, svg });
    const h = window.setTimeout(() => {
      api.piecePreview(desc).then((r) => { setReach(r); setProblem(null); }, (e) => { setReach([]); setProblem(errorText(errText(e))); });
    }, 120);
    return () => window.clearTimeout(h);
  }, [desc, svg]); // eslint-disable-line react-hooks/exhaustive-deps

  const click = (dx: number, dy: number) => {
    if (!dx && !dy) return;
    const k = `${dx},${dy}`;
    const next = new Map(marks);
    if (tool === "erase" || (marks.get(k)?.kind === (tool as Mark).kind && marks.get(k)?.mode === (tool as Mark).mode)) next.delete(k);
    else next.set(k, tool as Mark);
    setMarks(next);
  };
  const tools: { tool: Tool; key: string }[] = [
    { tool: { kind: "leaper", mode: "both" }, key: "leap" }, { tool: { kind: "leaper", mode: "move" }, key: "leapMove" }, { tool: { kind: "leaper", mode: "capture" }, key: "leapCapture" },
    { tool: { kind: "rider", mode: "both" }, key: "slide" }, { tool: { kind: "rider", mode: "move" }, key: "slideMove" }, { tool: { kind: "rider", mode: "capture" }, key: "slideCapture" },
    { tool: "erase", key: "erase" },
  ];
  const same = (a: Tool, b: Tool) => a === b || (a !== "erase" && b !== "erase" && a.kind === b.kind && a.mode === b.mode);
  const json = JSON.stringify({ ...desc, art: svg ? `art/${desc.id}.svg` : undefined }, null, 2);

  return (
    <div className="stack">
      <p className="hint">{t("kit.pieceHint")}</p>
      <div className="row wrap" style={{ gap: "var(--sp-3)" }}>
        <label>{t("engines.name")}<input value={name} onChange={(e) => setName(e.target.value)} style={{ width: 140 }} /></label>
        <label>{t("kit.symbol")}<input value={symbol} maxLength={2} onChange={(e) => setSymbol(e.target.value)} style={{ width: 60 }} /></label>
        <label>{t("kit.value")}<input type="number" value={pvalue} min={0} max={5000} step={10} onChange={(e) => setPvalue(+e.target.value || 0)} style={{ width: 90 }} /></label>
        <label>{t("kit.effect")}
          <select value={effect} onChange={(e) => setEffect(e.target.value)}>
            {["normalCapture", "cloneToMyTeam", "convert", "explode", "freeze"].map((x) => <option key={x} value={x}>{t(`kit.effect.${x}`)}</option>)}
          </select>
        </label>
      </div>
      <div className="row wrap">
        <Toggle label={t("kit.royal")} checked={royal} onChange={setRoyal} />
        <Toggle label={t("kit.jumps")} checked={jumps} onChange={setJumps} />
      </div>
      <div className="chips" role="radiogroup" aria-label={t("kit.tools")}>
        {tools.map((x) => <button key={x.key} className="chip" role="radio" aria-checked={same(tool, x.tool)} onClick={() => setTool(x.tool)}>{t(`kit.tool.${x.key}`)}</button>)}
      </div>
      <div className="move-grid" role="grid" aria-label={t("kit.gridAria")}>
        {Array.from({ length: 2 * R + 1 }, (_, row) => {
          const dy = R - row;
          return Array.from({ length: 2 * R + 1 }, (__, col) => {
            const dx = col - R;
            const m = marks.get(`${dx},${dy}`);
            const r = reach.find((q) => q.dx === dx && q.dy === dy);
            const cls = ["mg", (dx + dy) % 2 ? "l" : "d", m ? `m-${m.kind} m-${m.mode}` : "", r ? (r.moves && r.captures ? "r-both" : r.moves ? "r-move" : "r-cap") : ""].join(" ");
            return (
              <button key={`${dx},${dy}`} className={cls} onClick={() => click(dx, dy)} aria-label={`${dx},${dy}`}>
                {!dx && !dy && (svg ? <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(svg) }} style={{ color: "#f4f1e8", ["--pc-outline" as string]: outlineFor("#f4f1e8") } as CSSProperties} /> : <b>{symbol}</b>)}
              </button>
            );
          });
        })}
      </div>
      <p className="hint">{t("kit.legend")}</p>
      <div className={`editor-status${problem ? " bad" : ""}`}>{problem ?? t("kit.pieceOk", { n: reach.length })}</div>
      <div className="row wrap">
        <button className="btn" onClick={async () => {
          const p = await open({ multiple: false, directory: false, title: t("kit.pickSvg"), filters: [{ name: "SVG", extensions: ["svg"] }] });
          if (typeof p === "string") { try { setSvg(await api.readSvg(p)); } catch (e) { onError(e); } }
        }}>{t("kit.art")}</button>
        {svg && <button className="btn ghost" onClick={() => setSvg(null)}>{t("kit.noArt")}</button>}
      </div>
      <details>
        <summary>{t("kit.json")}</summary>
        <textarea className="mono small" rows={8} readOnly value={json} aria-label={t("kit.json")} />
        <textarea className="mono small" rows={4} value={jsonIn} onChange={(e) => setJsonIn(e.target.value)} placeholder={t("kit.pastePiece")} aria-label={t("kit.pastePiece")} />
        <button className="btn small" onClick={() => {
          try {
            const d = JSON.parse(jsonIn) as PieceDescJson;
            const m = new Map<string, Mark>();
            for (const p of d.moves ?? []) for (const [dx, dy] of expand(p.offsets, p.symmetry)) m.set(`${dx},${dy}`, { kind: p.kind ?? "leaper", mode: p.mode ?? "both" });
            setMarks(m); setName(d.name ?? name); setSymbol(d.symbol ?? symbol); setPvalue(d.value ?? pvalue); setRoyal(!!d.royal); setEffect(d.onCapture ?? "normalCapture");
          } catch (e) { onError(errText(e)); }
        }}>{t("kit.loadJson")}</button>
      </details>
      <div className="row drawer-foot">
        <label className="grow">{t("kit.modId")}<input value={modId} onChange={(e) => setModId(slug(e.target.value))} /></label>
        <button className="btn primary" disabled={!!problem || marks.size === 0} onClick={async () => {
          try {
            setCatalog(await api.modSave({ id: modId, name: modId, author: "", description: t("kit.autoDesc"), pieces: [{ desc, svg }], boards: [] }));
            toast(t("kit.saved", { id: modId }));
          } catch (e) { onError(e); }
        }}>{t("kit.saveMod")}</button>
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ board editor

type Brush = { kind: "empty" } | { kind: "hole" } | { kind: "piece"; piece: string; team: number };
interface TeamDraft { name: string; color: string; forward: "north" | "south" | "east" | "west" }
const TEAM_DEFAULTS: TeamDraft[] = [
  { name: "White", color: "#f4f1e8", forward: "north" }, { name: "Black", color: "#23232b", forward: "south" },
  { name: "Red", color: "#d64545", forward: "east" }, { name: "Blue", color: "#3d6fd6", forward: "west" },
];

function BoardEditor({ catalog, draftPiece, setCatalog, onError, toast }: {
  catalog: CatalogView; draftPiece: { desc: PieceDescJson; svg: string | null } | null; setCatalog: (c: CatalogView) => void; onError: (e: unknown) => void; toast: (s: string) => void;
}) {
  const pieces = useMemo(() => {
    const list = catalog.pieces.map((p) => ({ id: p.id, name: pieceName(p.id, p.name), symbol: p.symbol, royal: p.royal }));
    if (draftPiece && !list.some((p) => p.id === draftPiece.desc.id)) list.push({ id: draftPiece.desc.id, name: draftPiece.desc.name, symbol: draftPiece.desc.symbol, royal: !!draftPiece.desc.royal });
    return list;
  }, [catalog.pieces, draftPiece]);
  const [name, setName] = useState("My board");
  const [w, setW] = useState(8);
  const [h, setH] = useState(8);
  const [teams, setTeams] = useState<TeamDraft[]>(TEAM_DEFAULTS.slice(0, 2));
  const [cells, setCells] = useState<string[]>(() => Array(64).fill("."));
  const [brush, setBrush] = useState<Brush>({ kind: "piece", piece: "king", team: 0 });
  const [painting, setPainting] = useState(false);
  const [promoRank, setPromoRank] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [modId, setModId] = useState("my-boards");
  const [includePiece, setIncludePiece] = useState(!!draftPiece);
  const [rules, setRules] = useState<RuleJson[]>([]);
  const [picking, setPicking] = useState<Picking | null>(null);
  const picked = pickedSquares(rules, picking);

  const resize = (nw: number, nh: number) => {
    const next = Array(nw * nh).fill(".");
    for (let y = 0; y < Math.min(h, nh); y++) for (let x = 0; x < Math.min(w, nw); x++) next[y * nw + x] = cells[y * w + x];
    setW(nw); setH(nh); setCells(next);
  };
  // Symbols may clash between pieces, so the legend maps unique letter-only keys
  // (layout tokens are <letters><team digits>).
  const keyOf = (id: string) => {
    let n = pieces.findIndex((p) => p.id === id);
    let k = "";
    do { k = String.fromCharCode(65 + (n % 26)) + k; n = Math.floor(n / 26) - 1; } while (n >= 0);
    return `Z${k}`;
  };
  const board: BoardDescJson = useMemo(() => {
    const used = new Set(cells.filter((c) => c.includes(":")).map((c) => c.split(":")[0]));
    const legend: Record<string, string> = {};
    for (const id of used) legend[keyOf(id)] = id;
    const layout = Array.from({ length: h }, (_, r) => {
      const y = h - 1 - r;
      return Array.from({ length: w }, (__, x) => {
        const c = cells[y * w + x];
        if (c === "." || c === "#") return c;
        const [id, team] = c.split(":");
        return `${keyOf(id)}${team}`;
      }).join(" ");
    });
    const promoTo = ["queen", "rook", "bishop", "knight"].filter((p) => pieces.some((x) => x.id === p));
    return {
      id: slug(name) || "board", name, description: t("kit.autoDesc"), width: w, height: h, teams, layout, legend,
      royalRule: teams.length > 2 ? "capture" : "checkmate", promotionRank: promoRank, promotionTo: promoTo,
      ...(rules.length ? { rules } : {}),
    };
  }, [cells, w, h, teams, name, promoRank, pieces, rules]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const hdl = window.setTimeout(() => {
      api.boardValidate(board, draftPiece ? [draftPiece.desc] : []).then(() => setProblem(null), (e) => setProblem(errorText(errText(e))));
    }, 150);
    return () => window.clearTimeout(hdl);
  }, [board, draftPiece]);

  const paint = (i: number) => {
    const v = brush.kind === "empty" ? "." : brush.kind === "hole" ? "#" : `${brush.piece}:${brush.team}`;
    if (cells[i] !== v) setCells(cells.map((c, j) => (j === i ? v : c)));
  };
  const sym = (c: string) => {
    if (c === "." || c === "#") return "";
    const [id, team] = c.split(":");
    const p = pieces.find((x) => x.id === id);
    return { s: p?.symbol ?? "?", team: +team };
  };
  return (
    <div className="stack" onPointerUp={() => setPainting(false)} onPointerLeave={() => setPainting(false)}>
      <p className="hint">{t("kit.boardHint")}</p>
      <div className="row wrap" style={{ gap: "var(--sp-3)" }}>
        <label>{t("engines.name")}<input value={name} onChange={(e) => setName(e.target.value)} style={{ width: 160 }} /></label>
        <label>{t("kit.width")}<input type="number" min={3} max={16} value={w} onChange={(e) => resize(Math.min(16, Math.max(3, +e.target.value || 3)), h)} style={{ width: 70 }} /></label>
        <label>{t("kit.height")}<input type="number" min={3} max={16} value={h} onChange={(e) => resize(w, Math.min(16, Math.max(3, +e.target.value || 3)))} style={{ width: 70 }} /></label>
        <label>{t("kit.teams")}
          <select value={teams.length} onChange={(e) => setTeams(TEAM_DEFAULTS.slice(0, +e.target.value))}>
            {[2, 3, 4].map((n) => <option key={n} value={n}>{n}</option>)}
          </select>
        </label>
        <label>{t("kit.promoRank")}<input type="number" min={1} max={16} value={promoRank ?? ""} placeholder={t("kit.farEdge")} onChange={(e) => setPromoRank(e.target.value ? +e.target.value - 1 : null)} style={{ width: 90 }} /></label>
      </div>
      <div className="chips" role="radiogroup" aria-label={t("kit.brush")}>
        <button className="chip" role="radio" aria-checked={brush.kind === "empty"} onClick={() => setBrush({ kind: "empty" })}>{t("kit.brushEmpty")}</button>
        <button className="chip" role="radio" aria-checked={brush.kind === "hole"} onClick={() => setBrush({ kind: "hole" })}>{t("kit.brushHole")}</button>
      </div>
      {teams.map((tm, ti) => (
        <div key={ti} className="palette" role="group" aria-label={t("editor.paletteOf", { team: tm.name })}>
          {pieces.map((p) => (
            <button key={p.id} className="chip" role="radio" aria-checked={brush.kind === "piece" && brush.piece === p.id && brush.team === ti} title={p.name}
              onClick={() => setBrush({ kind: "piece", piece: p.id, team: ti })} style={{ borderColor: tm.color }}>
              <span className="swatch" style={{ background: tm.color }} /> {p.symbol}
            </button>
          ))}
        </div>
      ))}
      <div className="paint-grid" style={{ gridTemplateColumns: `repeat(${w}, 1fr)` }} role="grid" aria-label={t("kit.boardGrid")}>
        {Array.from({ length: h }, (_, r) => Array.from({ length: w }, (__, x) => {
          const y = h - 1 - r;
          const i = y * w + x;
          const c = cells[i];
          const s = sym(c);
          const name = `${String.fromCharCode(97 + x)}${y + 1}`;
          return (
            <button key={i} className={`pg ${c === "#" ? "hole" : (x + y) % 2 ? "l" : "d"}${picked.includes(name) ? " picked" : ""}`} aria-label={name}
              aria-pressed={picking ? picked.includes(name) : undefined}
              onPointerDown={() => {
                // While a rule is picking squares, clicks toggle squares instead of painting.
                if (picking) { setRules(pickSquare(rules, picking, name)); return; }
                setPainting(true); paint(i);
              }} onPointerEnter={() => painting && !picking && paint(i)}>
              {s && <b style={{ color: teams[s.team]?.color, ["--pc-outline" as string]: outlineFor(teams[s.team]?.color ?? "#888") } as CSSProperties}>{s.s}</b>}
            </button>
          );
        }))}
      </div>
      {picking && <p className="notice" role="status">{t("rules.picking", { n: picking.rule + 1 })}</p>}
      <div className={`editor-status${problem ? " bad" : ""}`}>{problem ?? t("kit.boardOk")}</div>
      <RulesEditor rules={rules} setRules={setRules} pieces={pieces} teams={teams} picking={picking} setPicking={setPicking} />
      <details>
        <summary>{t("kit.json")}</summary>
        <textarea className="mono small" rows={10} readOnly value={JSON.stringify(board, null, 2)} aria-label={t("kit.json")} />
      </details>
      {draftPiece && <Toggle label={t("kit.includePiece", { name: draftPiece.desc.name })} checked={includePiece} onChange={setIncludePiece} />}
      <div className="row drawer-foot">
        <label className="grow">{t("kit.modId")}<input value={modId} onChange={(e) => setModId(slug(e.target.value))} /></label>
        <button className="btn primary" disabled={!!problem} onClick={async () => {
          try {
            setCatalog(await api.modSave({ id: modId, name: modId, author: "", description: t("kit.autoDesc"), pieces: includePiece && draftPiece ? [draftPiece] : [], boards: [board] }));
            toast(t("kit.saved", { id: modId }));
          } catch (e) { onError(e); }
        }}>{t("kit.saveMod")}</button>
      </div>
    </div>
  );
}
