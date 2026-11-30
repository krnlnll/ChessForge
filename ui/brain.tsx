// Brain map: a live node-link picture of an engine's search. Nodes are positions
// the engine explored (moves from the position on the board), links are the moves,
// size = how often the search came back to it, colour = its latest score for the
// side that played it; the best line glows. The core samples and caps the tree.
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Network } from "lucide-react";
import { api, type GameView } from "./api";
import { t, teamName } from "./i18n";
import { Slider } from "./ui";

export interface BrainNode { id: number; parent: number | null; san: string; ply: number; visits: number; score: number; pv: boolean }
export interface BrainSnapshot { engine: string; source: "tree" | "pv"; depth: number; nodesSearched: number; nodes: BrainNode[]; capped: boolean; done: boolean; cap: number }

const SIZE = 340;
const C = SIZE / 2;

/** Radial layout: each node gets an angle span proportional to its number of leaves. */
function layout(nodes: BrainNode[]): Map<number, [number, number]> {
  const kids = new Map<number, number[]>();
  for (const n of nodes) if (n.parent !== null) kids.set(n.parent, [...(kids.get(n.parent) ?? []), n.id]);
  const leaves = new Map<number, number>();
  const count = (id: number): number => {
    const k = kids.get(id) ?? [];
    const v = k.length ? k.reduce((s, c) => s + count(c), 0) : 1;
    leaves.set(id, v);
    return v;
  };
  count(0);
  const maxPly = Math.max(1, ...nodes.map((n) => n.ply));
  const ring = (C - 18) / maxPly;
  const pos = new Map<number, [number, number]>([[0, [C, C]]]);
  const place = (id: number, a0: number, a1: number, ply: number) => {
    let a = a0;
    for (const c of kids.get(id) ?? []) {
      const span = ((a1 - a0) * (leaves.get(c) ?? 1)) / (leaves.get(id) ?? 1);
      const mid = a + span / 2;
      const r = ring * (ply + 1);
      pos.set(c, [C + r * Math.cos(mid), C + r * Math.sin(mid)]);
      place(c, a, a + span, ply + 1);
      a += span;
    }
  };
  place(0, -Math.PI / 2, (3 * Math.PI) / 2, 0);
  return pos;
}

/** Score for the side that played the move → mix between "bad" and "good" through a neutral grey. */
function tone(score: number): string {
  const x = Math.tanh(score / 300);
  const p = Math.round(Math.abs(x) * 100);
  return `color-mix(in oklab, ${x >= 0 ? "var(--cb-best)" : "var(--cb-worst)"} ${p}%, var(--g-400))`;
}

export function BrainCard({ view }: { view: GameView }) {
  const [watch, setWatch] = useState("off");
  const [cap, setCap] = useState(300);
  const [snap, setSnap] = useState<BrainSnapshot | null>(null);
  useEffect(() => {
    const un = listen<BrainSnapshot>("brain", (e) => setSnap(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  useEffect(() => {
    api.brainSet(watch, cap).catch(() => undefined);
  }, [watch, cap]);
  // Leaving the screen stops the recording.
  useEffect(() => () => { api.brainSet("off", 300).catch(() => undefined); }, []);
  const pos = useMemo(() => (snap ? layout(snap.nodes) : new Map<number, [number, number]>()), [snap]);
  const targets: [string, string][] = [["off", t("brain.off")]];
  view.seats.forEach((s, i) => { if (!s.human && !s.remote) targets.push([String(i), t("brain.seat", { team: teamName(view.teams[i]?.name ?? "") })]); });
  targets.push(["analysis", t("brain.analysis")]);
  const maxVisits = snap ? Math.max(1, ...snap.nodes.map((n) => n.visits)) : 1;
  // Smaller dots when many are drawn, so the rings stay readable.
  const rMax = snap ? Math.max(3, Math.min(8, 1100 / snap.nodes.length)) : 8;
  const radius = (n: BrainNode) => (n.ply === 0 ? 7 : 1.5 + (rMax - 1.5) * Math.sqrt(n.visits / maxVisits) + (n.pv ? 1.5 : 0));
  return (
    <section className="card" aria-label={t("brain.title")}>
      <div className="card-head">
        <h3><Network size={16} /> {t("brain.title")}</h3>
        <span className="hint" data-tip={t(snap?.source === "pv" ? "brain.honestUci" : "brain.honest")} tabIndex={0}>ⓘ</span>
      </div>
      <div className="chips" role="radiogroup" aria-label={t("brain.watch")}>
        {targets.map(([k, label]) => <button key={k} className="chip" role="radio" aria-checked={watch === k} onClick={() => { setWatch(k); setSnap(null); }}>{label}</button>)}
      </div>
      {watch !== "off" && <Slider label={t("brain.cap")} min={50} max={800} step={50} value={cap} onChange={setCap} />}
      {watch !== "off" && (snap ? (
        <>
          <svg className={`brain${snap.done ? "" : " live"}`} viewBox={`0 0 ${SIZE} ${SIZE}`} role="img"
            aria-label={t("brain.aria", { n: snap.nodes.length, line: snap.nodes.filter((n) => n.pv && n.ply > 0).map((n) => n.san).join(" ") })}>
            {snap.nodes.map((n) => {
              if (n.parent === null) return null;
              const a = pos.get(n.parent), b = pos.get(n.id);
              if (!a || !b) return null;
              return <line key={`e${n.id}`} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} className={n.pv ? "brain-edge pv" : "brain-edge"} />;
            })}
            {snap.nodes.map((n) => {
              const p = pos.get(n.id);
              if (!p) return null;
              return (
                <g key={`n${n.id}`} className={`brain-node${n.pv ? " pv" : ""}`} style={{ transform: `translate(${p[0]}px, ${p[1]}px)` }}>
                  <circle r={radius(n)} style={{ fill: n.ply === 0 ? "var(--text)" : tone(n.score) }} />
                  {n.pv && n.ply > 0 && <text y={-radius(n) - 3} textAnchor="middle">{n.san}</text>}
                  <title>{n.ply === 0 ? t("brain.root") : t("brain.node", { san: n.san, score: (n.score / 100).toFixed(2), visits: n.visits, ply: n.ply })}</title>
                </g>
              );
            })}
          </svg>
          <p className="hint small">{t("brain.stats", { engine: snap.engine, depth: snap.depth, searched: snap.nodesSearched.toLocaleString(), drawn: snap.nodes.length, cap: snap.cap })}{snap.capped ? ` ${t("brain.capped")}` : ""}</p>
          <p className="hint small">{t("brain.legend")}</p>
        </>
      ) : <p className="hint">{t("brain.waiting")}</p>)}
    </section>
  );
}
