// Engine Lab: the internal engine laid out like a notes vault. Every part of the
// search is a note (what it does, its switch, what it did in the last search) and
// a node in a live graph; the brain map, a benchmark and an auto-tune live here too.
// Switches change every internal engine and the analysis; the benchmark measures
// what each one is worth on fixed positions. All local.
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Activity, BarChart3, BookOpen, Box, BrainCircuit, ChevronDown, ChevronRight, Cpu, FileText, Folder, Gauge, GitBranch, History, ListChecks, ListTodo, Microscope, Network, Play, Rocket, Search, SlidersHorizontal, Swords, Trophy, Waypoints, Wand2, X } from "lucide-react";
import { api, type BenchRow, type EvalParams, type GameView, type LabView, type PerfRow, type SearchFeatures, type SearchStats, type TexelView, type TuneResult } from "./api";
import { BrainCard } from "./brain";
import { t } from "./i18n";
import { SwitchWorth, ThoughtFlow } from "./labthought";
import { useJobs, useProfiles } from "./labkit";
import { LeagueView, MatchesView } from "./labmatch";
import { TuneView } from "./labtune";
import { TreeExplorer } from "./labtree";
import { ProbeView } from "./labprobe";
import { SuitesView } from "./labsuites";
import { BooksView } from "./labbooks";
import { HistoryView } from "./labhistory";

// The 3D view pulls in three.js: loaded only when opened.
const Thought3D = lazy(() => import("./lab3d").then((m) => ({ default: m.Thought3D })));

type FolderId = "search" | "pruning" | "ordering" | "eval" | "hardware" | "monitors";
type Kind = "core" | "switch" | "resource" | "monitor";
interface LabNode { id: string; folder: FolderId; kind: Kind; links: string[]; feature?: keyof SearchFeatures }

export const NODES: LabNode[] = [
  { id: "root", folder: "search", kind: "core", links: ["negamax", "aspiration", "smartTime", "threads", "multi"] },
  { id: "negamax", folder: "search", kind: "core", links: ["pvs", "lmr", "nullMove", "futility", "reverseFutility", "lmp", "iir", "checkExtension", "singular", "probcut", "hangingPrune", "tt", "ordering", "quiescence", "see", "razoring", "mateDistance", "recaptureExt", "pawn7Ext"] },
  { id: "mateDistance", folder: "search", kind: "switch", links: [], feature: "mateDistance" },
  { id: "recaptureExt", folder: "search", kind: "switch", links: [], feature: "recaptureExt" },
  { id: "pawn7Ext", folder: "search", kind: "switch", links: [], feature: "pawn7Ext" },
  { id: "qChecks", folder: "search", kind: "switch", links: ["tt"], feature: "qChecks" },
  { id: "see", folder: "pruning", kind: "switch", links: ["ordering"], feature: "see" },
  { id: "razoring", folder: "pruning", kind: "switch", links: ["quiescence"], feature: "razoring" },
  { id: "lmrLog", folder: "pruning", kind: "switch", links: ["lmr"], feature: "lmrLog" },
  { id: "nullVerify", folder: "pruning", kind: "switch", links: ["nullMove"], feature: "nullVerify" },
  { id: "captureHistory", folder: "ordering", kind: "switch", links: [], feature: "captureHistory" },
  { id: "evalCache", folder: "eval", kind: "switch", links: [], feature: "evalCache" },
  { id: "pvs", folder: "search", kind: "switch", links: [], feature: "pvs" },
  { id: "aspiration", folder: "search", kind: "switch", links: [], feature: "aspiration" },
  { id: "checkExtension", folder: "search", kind: "switch", links: [], feature: "checkExtension" },
  { id: "iir", folder: "search", kind: "switch", links: ["tt"], feature: "iir" },
  { id: "smartTime", folder: "search", kind: "switch", links: [], feature: "smartTime" },
  { id: "singular", folder: "search", kind: "switch", links: ["tt"], feature: "singular" },
  { id: "multi", folder: "search", kind: "resource", links: ["evaluation"] },
  { id: "quiescence", folder: "search", kind: "core", links: ["losingCaptures", "evaluation", "qChecks", "see"] },
  { id: "nullMove", folder: "pruning", kind: "switch", links: [], feature: "nullMove" },
  { id: "lmr", folder: "pruning", kind: "switch", links: ["ordering"], feature: "lmr" },
  { id: "futility", folder: "pruning", kind: "switch", links: ["evaluation"], feature: "futility" },
  { id: "losingCaptures", folder: "pruning", kind: "switch", links: [], feature: "losingCaptures" },
  { id: "reverseFutility", folder: "pruning", kind: "switch", links: ["evaluation"], feature: "reverseFutility" },
  { id: "lmp", folder: "pruning", kind: "switch", links: ["ordering"], feature: "lateMovePruning" },
  { id: "probcut", folder: "pruning", kind: "switch", links: ["quiescence"], feature: "probcut" },
  { id: "hangingPrune", folder: "pruning", kind: "switch", links: ["evaluation"], feature: "hangingPrune" },
  { id: "ordering", folder: "ordering", kind: "core", links: ["tt", "historyMalus", "countermove", "contHistory", "captureHistory"] },
  { id: "historyMalus", folder: "ordering", kind: "switch", links: [], feature: "historyMalus" },
  { id: "countermove", folder: "ordering", kind: "switch", links: [], feature: "countermove" },
  { id: "contHistory", folder: "ordering", kind: "switch", links: [], feature: "contHistory" },
  { id: "tt", folder: "ordering", kind: "core", links: ["hash"] },
  { id: "evaluation", folder: "eval", kind: "core", links: ["net", "correction", "evalCache"] },
  { id: "correction", folder: "eval", kind: "switch", links: [], feature: "correction" },
  { id: "net", folder: "eval", kind: "core", links: [] },
  { id: "threads", folder: "hardware", kind: "resource", links: ["tt"], feature: "threads" },
  { id: "hash", folder: "hardware", kind: "resource", links: [], feature: "hashMb" },
  { id: "live", folder: "monitors", kind: "monitor", links: ["root"] },
  { id: "brain", folder: "monitors", kind: "monitor", links: ["negamax"] },
  { id: "bench", folder: "monitors", kind: "monitor", links: ["root"] },
];
const FOLDERS: FolderId[] = ["search", "pruning", "ordering", "eval", "hardware", "monitors"];
/** Whole-pane views (not notes): the graph, the thought flow, the 3D space, what each switch is worth. */
const VIEWS = [
  ["graph", Network], ["thought", Waypoints], ["space", Box], ["worth", BarChart3],
  ["matches", Swords], ["league", Trophy], ["tune", SlidersHorizontal], ["tree", GitBranch],
  ["probe", Microscope], ["suites", ListChecks], ["books", BookOpen], ["history", History],
] as const;
type ViewId = (typeof VIEWS)[number][0];
const isView = (id: string): id is ViewId => VIEWS.some(([v]) => v === id);
const byId = new Map(NODES.map((n) => [n.id, n]));
const EDGES: [string, string][] = NODES.flatMap((n) => n.links.map((l) => [n.id, l] as [string, string]));
const backlinks = (id: string) => NODES.filter((n) => n.links.includes(id)).map((n) => n.id);

const W = 1000;
const H = 660;

/** Deterministic force layout (springs on links, repulsion between all nodes). */
export function forceLayout(ids: string[], edges: [string, string][], w = W, h = H, steps = 360): Map<string, [number, number]> {
  const p = new Map<string, [number, number]>();
  // Start each folder in its own sector, so related notes settle near each other.
  ids.forEach((id, i) => {
    const fo = byId.get(id)?.folder;
    const k = fo ? FOLDERS.indexOf(fo) : i % FOLDERS.length;
    const a = (k / FOLDERS.length) * Math.PI * 2 + (i % 5) * 0.18;
    const rr = 0.22 + (i % 3) * 0.06;
    p.set(id, [w / 2 + Math.cos(a) * w * rr, h / 2 + Math.sin(a) * h * rr]);
  });
  for (let s = 0; s < steps; s++) {
    const f = new Map(ids.map((id) => [id, [0, 0] as [number, number]]));
    for (let i = 0; i < ids.length; i++) {
      for (let j = i + 1; j < ids.length; j++) {
        const a = p.get(ids[i])!, b = p.get(ids[j])!;
        // Labels run sideways, so horizontal neighbours need more room than vertical ones.
        const dx = a[0] - b[0], dy = (a[1] - b[1]) * 2.4;
        const d2 = Math.max(dx * dx + dy * dy, 100);
        const k = 52000 / d2;
        const d = Math.sqrt(d2);
        f.get(ids[i])![0] += (dx / d) * k; f.get(ids[i])![1] += (dy / d) * k;
        f.get(ids[j])![0] -= (dx / d) * k; f.get(ids[j])![1] -= (dy / d) * k;
      }
    }
    for (const [x, y] of edges) {
      const a = p.get(x), b = p.get(y);
      if (!a || !b) continue;
      const dx = b[0] - a[0], dy = b[1] - a[1];
      const d = Math.max(Math.sqrt(dx * dx + dy * dy), 1);
      const k = (d - 170) * 0.03;
      f.get(x)![0] += (dx / d) * k; f.get(x)![1] += (dy / d) * k;
      f.get(y)![0] -= (dx / d) * k; f.get(y)![1] -= (dy / d) * k;
    }
    const cool = 1 - s / steps;
    for (const id of ids) {
      const q = p.get(id)!, g = f.get(id)!;
      // A gentle pull to the centre keeps the graph on screen.
      g[0] += (w / 2 - q[0]) * 0.004; g[1] += (h / 2 - q[1]) * 0.006;
      q[0] = Math.min(w - 110, Math.max(110, q[0] + Math.max(-12, Math.min(12, g[0])) * cool * 2));
      q[1] = Math.min(h - 36, Math.max(30, q[1] + Math.max(-12, Math.min(12, g[1])) * cool * 2));
    }
  }
  return p;
}

const pct = (a: number, b: number) => (b > 0 ? `${((a / b) * 100).toFixed(1)}%` : "—");
const num = (n: number) => n.toLocaleString();

/** The live number each note shows (from the last search anywhere in the app). */
function metric(id: string, s: SearchStats, lab: LabView): string | null {
  const L = lab.last;
  switch (id) {
    case "root": return L.seq ? t("lab.m.root", { d: L.depth, n: num(L.nodes), nps: num(Math.round((L.nodes * 1000) / Math.max(1, L.millis))) }) : null;
    case "tt": return t("lab.m.tt", { hit: pct(s.ttHits, s.ttProbes), cut: num(s.ttCutoffs), fill: (L.ttFillPermille / 10).toFixed(1) });
    case "nullMove": return t("lab.m.null", { cut: num(s.nullCutoffs), rate: pct(s.nullCutoffs, s.nullTries) });
    case "lmr": return t("lab.m.lmr", { n: num(s.lmrReductions), re: pct(s.lmrResearches, s.lmrReductions) });
    case "pvs": return t("lab.m.pvs", { n: num(s.pvsResearches) });
    case "futility": return t("lab.m.count", { n: num(s.futilityPrunes) });
    case "losingCaptures": return t("lab.m.count", { n: num(s.losingCapturePrunes) });
    case "reverseFutility": return t("lab.m.count", { n: num(s.reverseFutilityCuts) });
    case "lmp": return t("lab.m.count", { n: num(s.lateMovePrunes) });
    case "iir": return t("lab.m.count", { n: num(s.iirReductions) });
    case "probcut": return t("lab.m.count", { n: num(s.probcutCuts) });
    case "singular": return t("lab.m.count", { n: num(s.singularExtensions) });
    case "hangingPrune": return t("lab.m.count", { n: num(s.hangingPrunes) });
    case "see": return t("lab.m.count", { n: num(s.seePrunes) });
    case "razoring": return t("lab.m.count", { n: num(s.razorCuts) });
    case "mateDistance": return t("lab.m.count", { n: num(s.mateDistanceCuts) });
    case "recaptureExt": case "pawn7Ext": return t("lab.m.ext", { n: num(s.moveExtensions) });
    case "nullVerify": return t("lab.m.verify", { n: num(s.nullVerifications), bad: num(s.nullRefuted) });
    case "qChecks": return t("lab.m.count", { n: num(s.qChecks) });
    case "evalCache": return t("lab.m.cache", { n: num(s.evalCacheHits) });
    case "countermove": return t("lab.m.cuts", { n: num(s.cutCounter), share: pct(s.cutCounter, s.betaCutoffs) });
    case "aspiration": return t("lab.m.asp", { n: num(s.aspirationFails) });
    case "ordering": return t("lab.m.order", { first: pct(s.firstMoveCutoffs, s.betaCutoffs) });
    case "quiescence": return t("lab.m.q", { share: pct(s.qnodes, L.nodes - s.helperNodes) });
    case "threads": return t("lab.m.threads", { t: lab.features.threads, cores: lab.cores, helper: num(s.helperNodes) });
    case "hash": return t("lab.m.hash", { mb: lab.features.hashMb, fill: (L.ttFillPermille / 10).toFixed(1) });
    default: return null;
  }
}

function enabled(n: LabNode, f: SearchFeatures): boolean {
  if (n.kind !== "switch" || !n.feature) return true;
  return !!f[n.feature];
}

interface Props { view: GameView; art: (id: string) => string | null; onClose: () => void; onError: (e: unknown) => void }

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

export function EngineLab({ view, art, onClose, onError }: Props) {
  const [profiles] = useProfiles(onError);
  const jobs = useJobs();
  const [lab, setLab] = useState<LabView | null>(null);
  const [open, setOpen] = useState<string[]>(["graph"]);
  const [active, setActive] = useState("graph");
  const [query, setQuery] = useState("");
  const [shut, setShut] = useState<Set<FolderId>>(new Set());
  const [hover, setHover] = useState<string | null>(null);
  const [series, setSeries] = useState<number[]>([]);
  const lastSeq = useRef(0);
  const [perf, setPerf] = useState<{ rows: PerfRow[]; now: number } | null>(null);
  useEffect(() => {
    void api.challengeUsed("lab").catch(() => undefined);
    Promise.all([api.perfReady(), api.perfNow()]).then(([rows, now]) => setPerf({ rows, now })).catch(() => undefined);
  }, []);

  // Poll the last search once a second while the Lab is open.
  useEffect(() => {
    let alive = true;
    const tick = () => api.labGet().then((v) => {
      if (!alive) return;
      setLab(v);
      if (v.last.seq && v.last.seq !== lastSeq.current) {
        lastSeq.current = v.last.seq;
        setSeries((s) => [...s.slice(-39), Math.round((v.last.nodes * 1000) / Math.max(1, v.last.millis))]);
      }
    }).catch(onError);
    tick();
    const id = window.setInterval(tick, 1000);
    return () => { alive = false; window.clearInterval(id); };
  }, [onError]);

  const pos = useMemo(() => forceLayout(NODES.map((n) => n.id), EDGES), []);
  if (!lab) return <div className="lab" />;
  const f = lab.features;
  const s = lab.last.stats;

  const save = async (patch: Partial<SearchFeatures>) => {
    try { setLab(await api.labSet({ ...f, ...patch })); } catch (e) { onError(e); }
  };
  const openNote = (id: string) => {
    setOpen((o) => (o.includes(id) ? o : [...o, id]));
    setActive(id);
  };
  const closeTab = (id: string) => {
    const next = open.filter((x) => x !== id);
    setOpen(next.length ? next : ["graph"]);
    if (active === id) setActive(next[next.length - 1] ?? "graph");
  };
  const title = (id: string) => (id === "graph" ? t("lab.graph") : isView(id) ? t(`lab.v.${id}`) : t(`lab.n.${id}`));
  const q = query.trim().toLowerCase();
  const matches = (n: LabNode) => !q || title(n.id).toLowerCase().includes(q) || t(`lab.n.${n.id}.body`).toLowerCase().includes(q);
  const near = hover ? new Set([hover, ...(byId.get(hover)?.links ?? []), ...backlinks(hover)]) : null;
  const live = lab.last.seq > 0;
  // Standard positions only: the tree, the table and the evaluation probes read a FEN.
  const fen = (view.boardId === "standard" && view.fen) || lab.last.fen || START;
  const running = jobs.filter((j) => j.state === "running" || j.state === "queued");

  return (
    <div className="lab" role="region" aria-label={t("lab.title")}>
      <aside className="lab-vault" aria-label={t("lab.vault")}>
        <div className="lab-vault-head">
          <BrainCircuit size={16} /> <b>{t("lab.title")}</b>
          <button className="btn icon small ghost" aria-label={t("lab.close")} title={t("lab.close")} onClick={onClose}><X size={15} /></button>
        </div>
        <label className="lab-search">
          <Search size={13} />
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("lab.searchNotes")} aria-label={t("lab.searchNotes")} />
        </label>
        <p className="lab-vault-label">{t("lab.views")}</p>
        {VIEWS.map(([v, Icon]) => <button key={v} className={`lab-file lab-view${active === v ? " on" : ""}`} onClick={() => openNote(v)}><Icon size={13} /> {title(v)}</button>)}
        <p className="lab-vault-label">{t("lab.notes")}</p>
        {FOLDERS.map((fo) => {
          const items = NODES.filter((n) => n.folder === fo && matches(n));
          if (!items.length) return null;
          const closed = shut.has(fo) && !q;
          return (
            <div key={fo} className="lab-folder">
              <button className="lab-folder-head" aria-expanded={!closed} onClick={() => setShut((x) => { const y = new Set(x); if (y.has(fo)) y.delete(fo); else y.add(fo); return y; })}>
                {closed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}<Folder size={13} /> {t(`lab.f.${fo}`)}
              </button>
              {!closed && items.map((n) => (
                <button key={n.id} className={`lab-file${active === n.id ? " on" : ""}`} onClick={() => openNote(n.id)}>
                  <FileText size={13} /> <span className="grow">{title(n.id)}</span>
                  {n.kind === "switch" && <span className={`lab-dot${enabled(n, f) ? " on" : ""}`} aria-label={enabled(n, f) ? t("lab.on") : t("lab.off")} />}
                </button>
              ))}
            </div>
          );
        })}
      </aside>

      <section className="lab-main">
        <div className="lab-tabs" role="tablist">
          {open.map((id) => (
            <div key={id} className={`lab-tab${active === id ? " on" : ""}`} role="tab" aria-selected={active === id}>
              <button className="lab-tab-name" onClick={() => setActive(id)}>{title(id)}</button>
              {open.length > 1 && <button className="lab-tab-x" aria-label={t("lab.closeTab", { name: title(id) })} onClick={() => closeTab(id)}><X size={12} /></button>}
            </div>
          ))}
        </div>
        <div className="lab-pane">
          {active === "graph" ? (
            <div className="lab-graph-wrap">
              <svg className={`lab-graph${live ? " live" : ""}`} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("lab.graphAria", { n: NODES.length, e: EDGES.length })}>
                <defs>
                  <filter id="lab-glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="5" result="b" /><feMerge><feMergeNode in="b" /><feMergeNode in="SourceGraphic" /></feMerge></filter>
                  <pattern id="lab-dots" width="24" height="24" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r="1" className="lab-grid-dot" /></pattern>
                </defs>
                <rect width={W} height={H} fill="url(#lab-dots)" />
                {EDGES.map(([a, b]) => {
                  const p = pos.get(a)!, q2 = pos.get(b)!;
                  const on = enabled(byId.get(a)!, f) && enabled(byId.get(b)!, f);
                  const dim = near && !(near.has(a) && near.has(b));
                  const mx = (p[0] + q2[0]) / 2 + (q2[1] - p[1]) * 0.12, my = (p[1] + q2[1]) / 2 - (q2[0] - p[0]) * 0.12;
                  return <path key={`${a}-${b}`} d={`M${p[0]},${p[1]} Q${mx},${my} ${q2[0]},${q2[1]}`} className={`lab-edge${on ? " on" : ""}${dim ? " dim" : ""}`} />;
                })}
                {NODES.map((n) => {
                  const [x, y] = pos.get(n.id)!;
                  const on = enabled(n, f);
                  const r = n.kind === "core" ? 15 : n.kind === "monitor" ? 11 : 10;
                  const dim = near && !near.has(n.id);
                  return (
                    <g key={n.id} className={`lab-node k-${n.kind}${on ? " on" : " off"}${dim ? " dim" : ""}`} transform={`translate(${x},${y})`}
                      tabIndex={0} role="button" aria-label={`${title(n.id)}${n.kind === "switch" ? ` · ${on ? t("lab.on") : t("lab.off")}` : ""}`}
                      onMouseEnter={() => setHover(n.id)} onMouseLeave={() => setHover(null)} onFocus={() => setHover(n.id)} onBlur={() => setHover(null)}
                      onClick={() => openNote(n.id)} onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openNote(n.id); } }}>
                      {on && <circle r={r + 7} className="lab-halo" />}
                      <circle r={r} filter={on ? "url(#lab-glow)" : undefined} />
                      <text y={r + 15} textAnchor="middle">{title(n.id)}</text>
                    </g>
                  );
                })}
              </svg>
              <p className="hint small">{t("lab.graphHint")}</p>
            </div>
          ) : active === "thought" ? (
            <ThoughtFlow last={lab.last} art={art} />
          ) : active === "space" ? (
            <Suspense fallback={<p className="hint">{t("common.loading")}</p>}><Thought3D last={lab.last} /></Suspense>
          ) : active === "worth" ? (
            <div className="lab-note wide"><h2>{t("lab.v.worth")}</h2><SwitchWorth features={f} onError={onError} /></div>
          ) : active === "matches" ? (
            <MatchesView lab={lab} onError={onError} />
          ) : active === "league" ? (
            <LeagueView lab={lab} onError={onError} />
          ) : active === "tune" ? (
            <TuneView lab={lab} onSave={save} onError={onError} />
          ) : active === "tree" ? (
            <TreeExplorer lab={lab} fen={fen} profiles={profiles} art={art} onError={onError} />
          ) : active === "probe" ? (
            <ProbeView lab={lab} fen={fen} profiles={profiles} onError={onError} />
          ) : active === "suites" ? (
            <SuitesView lab={lab} profiles={profiles} art={art} onError={onError} />
          ) : active === "books" ? (
            <BooksView lab={lab} onError={onError} />
          ) : active === "history" ? (
            <HistoryView onError={onError} />
          ) : (
            <Note id={active} lab={lab} view={view} onSave={save} onOpen={openNote} onApply={(nf) => save(nf)} onError={onError} />
          )}
        </div>
      </section>

      <aside className="lab-inspector" aria-label={t("lab.inspector")}>
        <p className="eyebrow"><Activity size={13} /> {t("lab.live")}</p>
        {live ? (
          <>
            <p className="small">{t("lab.lastBy", { engine: lab.last.engine, board: lab.last.board })}</p>
            <dl className="lab-stats">
              <Stat k={t("lab.s.depth")} v={String(lab.last.depth)} />
              <Stat k={t("lab.s.nodes")} v={num(lab.last.nodes)} />
              <Stat k={t("lab.s.nps")} v={num(Math.round((lab.last.nodes * 1000) / Math.max(1, lab.last.millis)))} />
              <Stat k={t("lab.s.time")} v={`${num(lab.last.millis)} ms`} />
              <Stat k={t("lab.s.ttHit")} v={pct(s.ttHits, s.ttProbes)} />
              <Stat k={t("lab.s.ttFill")} v={`${(lab.last.ttFillPermille / 10).toFixed(1)}%`} />
              <Stat k={t("lab.s.firstCut")} v={pct(s.firstMoveCutoffs, s.betaCutoffs)} />
              <Stat k={t("lab.s.nullCut")} v={pct(s.nullCutoffs, s.nullTries)} />
              <Stat k={t("lab.s.qShare")} v={pct(s.qnodes, lab.last.nodes - s.helperNodes)} />
            </dl>
            <Spark values={series} label={t("lab.s.npsTrend")} />
          </>
        ) : <p className="hint small">{t("lab.noSearch")}</p>}
        <p className="eyebrow"><ListTodo size={13} /> {t("lab.job.queue")}</p>
        {running.length ? (
          <ul className="lab-queue">
            {running.map((j) => (
              <li key={j.id}>
                <span className="small">{t(`lab.job.k.${j.kind}`)} · {t(`lab.job.${j.state}`)}</span>
                <div className="lab-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(j.progress * 100)} aria-label={j.title}><span style={{ width: `${Math.max(2, j.progress * 100)}%` }} /></div>
              </li>
            ))}
          </ul>
        ) : <p className="hint small">{t("lab.job.none")}</p>}
        <p className="eyebrow"><Cpu size={13} /> {t("lab.machine")}</p>
        <p className="small">{t("lab.machineLine", { cores: lab.cores, threads: f.threads, mb: f.hashMb })}</p>
        {perf && perf.rows.length > 0 && (
          <>
            <p className="eyebrow"><Activity size={13} /> {t("lab.perf")}</p>
            <dl className="lab-stats">
              <Stat k={t("lab.perf.core")} v={`${perf.now.toFixed(0)} MB`} />
              {perf.rows.slice(-4).reverse().map((r) => <Stat key={r.version} k={`v${r.version}`} v={`${num(r.startupMs)} ms · ${r.coreMb.toFixed(0)} MB`} />)}
            </dl>
            <p className="hint small">{t("lab.perf.hint")}</p>
          </>
        )}
        <p className="eyebrow"><Gauge size={13} /> {t("lab.profile")}</p>
        <div className="row wrap">
          <button className="btn small primary" onClick={() => save({ ...lab.defaults, threads: Math.max(1, Math.min(lab.cores - 1, 8)), hashMb: 64 })} title={t("lab.maxHint")}><Rocket size={14} /> {t("lab.useMax")}</button>
          <button className="btn small" onClick={() => save(lab.defaults)}>{t("lab.useDefaults")}</button>
          <button className="btn small ghost" onClick={() => save({ ...lab.classic, threads: f.threads, hashMb: f.hashMb })} title={t("lab.classicHint")}>{t("lab.useClassic")}</button>
        </div>
      </aside>

      <footer className="lab-status">
        <span>{t("lab.statusNotes", { n: NODES.length, links: EDGES.length })}</span>
        <span>{t("lab.statusOn", { on: NODES.filter((n) => n.kind === "switch" && enabled(n, f)).length, all: NODES.filter((n) => n.kind === "switch").length })}</span>
        <span className="grow" />
        <span>{live ? t("lab.statusLive", { engine: lab.last.engine }) : t("lab.statusIdle")}</span>
      </footer>
    </div>
  );
}

function Stat({ k, v }: { k: string; v: string }) {
  return <><dt>{k}</dt><dd className="mono">{v}</dd></>;
}

function Spark({ values, label }: { values: number[]; label: string }) {
  if (values.length < 2) return null;
  const max = Math.max(...values, 1);
  const pts = values.map((v, i) => `${(i / (values.length - 1)) * 200},${48 - (v / max) * 44}`).join(" ");
  return (
    <figure className="lab-spark">
      <svg viewBox="0 0 200 50" role="img" aria-label={`${label}: ${values.map(num).join(", ")}`}><polyline points={pts} /></svg>
      <figcaption className="hint small">{label}</figcaption>
    </figure>
  );
}

function Note({ id, lab, view, onSave, onOpen, onApply, onError }: { id: string; lab: LabView; view: GameView; onSave: (p: Partial<SearchFeatures>) => void; onOpen: (id: string) => void; onApply: (f: SearchFeatures) => void; onError: (e: unknown) => void }) {
  const n = byId.get(id);
  if (!n) return null;
  const f = lab.features;
  const m = metric(id, lab.last.stats, lab);
  let control: ReactNode = null;
  if (n.kind === "switch" && n.feature) {
    const on = !!f[n.feature];
    control = <button className={`chip${on ? "" : ""}`} aria-pressed={on} onClick={() => onSave({ [n.feature!]: !on } as Partial<SearchFeatures>)}>{on ? t("lab.on") : t("lab.off")}</button>;
  } else if (id === "threads") {
    control = (
      <div className="chips" role="radiogroup" aria-label={t("lab.n.threads")}>
        {[1, 2, 4, 8, 16].filter((x) => x <= lab.cores).map((x) => <button key={x} className="chip" role="radio" aria-checked={f.threads === x} onClick={() => onSave({ threads: x })}>{x}</button>)}
      </div>
    );
  } else if (id === "hash") {
    control = (
      <div className="chips" role="radiogroup" aria-label={t("lab.n.hash")}>
        {[8, 16, 64, 256].map((x) => <button key={x} className="chip" role="radio" aria-checked={f.hashMb === x} onClick={() => onSave({ hashMb: x })}>{x} MB</button>)}
      </div>
    );
  } else if (id === "multi") {
    control = (
      <div className="chips" role="radiogroup" aria-label={t("lab.n.multi")}>
        {(["brs", "paranoid"] as const).map((x) => <button key={x} className="chip" role="radio" aria-checked={f.multi === x} onClick={() => onSave({ multi: x })}>{t(`lab.multi.${x}`)}</button>)}
      </div>
    );
  }
  return (
    <article className="lab-note">
      <h2>{t(`lab.n.${id}`)}</h2>
      <table className="lab-props">
        <tbody>
          <tr><th>{t("lab.p.type")}</th><td><span className={`lab-tag k-${n.kind}`}>{t(`lab.k.${n.kind}`)}</span></td></tr>
          <tr><th>{t("lab.p.folder")}</th><td>{t(`lab.f.${n.folder}`)}</td></tr>
          {control && <tr><th>{t("lab.p.setting")}</th><td>{control}</td></tr>}
          {m && <tr><th>{t("lab.p.last")}</th><td className="mono">{m}</td></tr>}
        </tbody>
      </table>
      <p className="lab-body">{t(`lab.n.${id}.body`)}</p>
      {id === "brain" && <BrainCard view={view} />}
      {id === "bench" && <Bench lab={lab} onApply={onApply} onError={onError} />}
      {id === "live" && <p className="hint">{t("lab.liveNote")}</p>}
      <div className="lab-links">
        {n.links.length > 0 && <p className="eyebrow">{t("lab.links")}</p>}
        <div className="row wrap">{n.links.map((l) => <button key={l} className="lab-wikilink" onClick={() => onOpen(l)}>[[{t(`lab.n.${l}`)}]]</button>)}</div>
        {backlinks(id).length > 0 && <p className="eyebrow">{t("lab.backlinks")}</p>}
        <div className="row wrap">{backlinks(id).map((l) => <button key={l} className="lab-wikilink" onClick={() => onOpen(l)}>[[{t(`lab.n.${l}`)}]]</button>)}</div>
      </div>
    </article>
  );
}

function Bench({ lab, onApply, onError }: { lab: LabView; onApply: (f: SearchFeatures) => void; onError: (e: unknown) => void }) {
  const [depth, setDepth] = useState(7);
  const [rows, setRows] = useState<BenchRow[] | null>(null);
  const [tuned, setTuned] = useState<TuneResult | null>(null);
  const [busy, setBusy] = useState<"" | "bench" | "tune">("");
  const names = [t("lab.bench.current"), t("lab.bench.classic")];
  const run = async () => {
    setBusy("bench");
    try { setRows(await api.labBench([lab.features, { ...lab.classic, threads: 1, hashMb: lab.features.hashMb }], depth)); } catch (e) { onError(e); } finally { setBusy(""); }
  };
  const tune = async () => {
    setBusy("tune");
    try { setTuned(await api.labAutotune()); } catch (e) { onError(e); } finally { setBusy(""); }
  };
  const maxMs = rows ? Math.max(...rows.map((r) => r.millis), 1) : 1;
  return (
    <div className="stack tight">
      <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
        {[5, 6, 7, 8].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
      </div>
      <div className="row wrap">
        <button className="btn small primary" disabled={!!busy} onClick={run}><Play size={14} /> {busy === "bench" ? t("lab.bench.running") : t("lab.bench.run")}</button>
        <button className="btn small" disabled={!!busy} onClick={tune}><Wand2 size={14} /> {busy === "tune" ? t("lab.bench.tuning") : t("lab.bench.tune")}</button>
      </div>
      {rows && (
        <table className="lab-bench">
          <thead><tr><th>{t("lab.bench.config")}</th><th>{t("lab.s.time")}</th><th>{t("lab.s.nodes")}</th><th>{t("lab.s.nps")}</th><th>{t("lab.bench.depths")}</th></tr></thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i}>
                <th>{names[i]}</th>
                <td><span className="lab-bar" style={{ width: `${(r.millis / maxMs) * 100}%` }} /> <span className="mono">{num(r.millis)} ms</span></td>
                <td className="mono">{num(r.nodes)}</td>
                <td className="mono">{num(r.nps)}</td>
                <td className="mono">{r.depths.join(" ")}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {rows && rows.length === 2 && rows[0].depths.join() !== rows[1].depths.join() && <p className="small">{t("lab.bench.verdictCap")}</p>}
      {rows && rows.length === 2 && rows[0].depths.join() === rows[1].depths.join() && <p className="small">{t("lab.bench.verdict", { x: (rows[1].millis / Math.max(1, rows[0].millis)).toFixed(1), nodes: (rows[1].nodes / Math.max(1, rows[0].nodes)).toFixed(1) })}</p>}
      {tuned && (
        <>
          <p className="small">{t("lab.bench.best", { threads: tuned.best.threads, mb: tuned.best.hashMb })}</p>
          <table className="lab-bench">
            <thead><tr><th>{t("lab.n.threads")}</th><th>{t("lab.n.hash")}</th><th>{t("lab.s.time")}</th><th>{t("lab.bench.depths")}</th></tr></thead>
            <tbody>{tuned.tried.map((r, i) => <tr key={i}><td className="mono">{r.features.threads}</td><td className="mono">{r.features.hashMb} MB</td><td className="mono">{num(r.millis)} ms</td><td className="mono">{r.depths.join(" ")}</td></tr>)}</tbody>
          </table>
          <button className="btn small primary" onClick={() => onApply({ ...lab.features, threads: tuned.best.threads, hashMb: tuned.best.hashMb })}>{t("lab.bench.apply")}</button>
        </>
      )}
      <p className="hint small">{t("lab.bench.hint")}</p>
      <Texel onError={onError} />
    </div>
  );
}

/** Texel tuning: evaluation weights fitted to the results of your own games. */
function Texel({ onError }: { onError: (e: unknown) => void }) {
  const [busy, setBusy] = useState(false);
  const [r, setR] = useState<TexelView | null>(null);
  const [active, setActive] = useState<boolean | null>(null);
  const keys: (keyof EvalParams)[] = ["pst", "mobility", "kingShield", "kingDanger", "kingAttack", "pawns"];
  return (
    <div className="lab-texel">
      <p className="eyebrow">{t("lab.texel.title")}</p>
      <p className="small">{t("lab.texel.hint")}</p>
      <div className="row">
        <button className="btn small" disabled={busy} onClick={async () => {
          setBusy(true);
          try { const v = await api.labTexel(); setR(v); setActive(v.active !== null); } catch (e) { onError(e); } finally { setBusy(false); }
        }}><Wand2 size={14} /> {busy ? t("lab.texel.running") : t("lab.texel.run")}</button>
        {active && <button className="btn small ghost" onClick={async () => { try { await api.labTexelApply(null); setActive(false); } catch (e) { onError(e); } }}>{t("lab.texel.off")}</button>}
      </div>
      {r && (
        <>
          <p className="small">{t("lab.texel.result", { pos: num(r.positions), games: r.games, before: r.errorBefore.toFixed(4), after: r.errorAfter.toFixed(4) })}</p>
          <table className="lab-bench"><tbody>{keys.map((k) => <tr key={k}><td>{t(`lab.texel.k.${k}`)}</td><td className="mono">{r.params[k]}%</td></tr>)}</tbody></table>
          <button className="btn small primary" disabled={r.errorAfter >= r.errorBefore} onClick={async () => { try { await api.labTexelApply(r.params); setActive(true); } catch (e) { onError(e); } }}>{t("lab.texel.apply")}</button>
          {active && <p className="small ok">{t("lab.texel.inUse")}</p>}
        </>
      )}
    </div>
  );
}
