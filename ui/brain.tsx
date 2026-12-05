// Brain map: a live node-link picture of an engine's search. Nodes are positions
// the engine explored (moves from the position on the board), links are the moves,
// size = how often the search came back to it, colour = its latest score for the
// side that played it; the best line glows. The core samples and caps the tree.
import { useEffect, useMemo, useRef, useState } from "react";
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

/** 3D layout: angle around from the leaf share (as in 2D), height fanned out
 * around the parent's, distance from the root = depth. Returns [x, y, z]. */
export function layout3d(nodes: BrainNode[]): Map<number, [number, number, number]> {
  const kids = new Map<number, number[]>();
  for (const n of nodes) if (n.parent !== null) kids.set(n.parent, [...(kids.get(n.parent) ?? []), n.id]);
  const leaves = new Map<number, number>();
  const count = (id: number): number => {
    const k = kids.get(id) ?? [];
    const v = k.length ? k.reduce((a, c) => a + count(c), 0) : 1;
    leaves.set(id, v);
    return v;
  };
  count(0);
  const maxPly = Math.max(1, ...nodes.map((n) => n.ply));
  const ring = (C - 24) / maxPly;
  const pos = new Map<number, [number, number, number]>([[0, [0, 0, 0]]]);
  const place = (id: number, a0: number, a1: number, el: number, ply: number) => {
    const k = kids.get(id) ?? [];
    let a = a0;
    k.forEach((c, i) => {
      const span = ((a1 - a0) * (leaves.get(c) ?? 1)) / (leaves.get(id) ?? 1);
      const az = a + span / 2;
      const e = Math.max(-1.3, Math.min(1.3, el + (k.length > 1 ? (i / (k.length - 1) - 0.5) : 0) * (ply === 0 ? 0.6 : 0.9 / (ply + 1))));
      const r = ring * (ply + 1);
      pos.set(c, [r * Math.cos(e) * Math.cos(az), r * Math.sin(e), r * Math.cos(e) * Math.sin(az)]);
      place(c, a, a + span, e, ply + 1);
      a += span;
    });
  };
  place(0, 0, Math.PI * 2, 0, 0);
  return pos;
}

/** Rotate (yaw around the vertical axis, then pitch) and project with perspective: [sx, sy, depth, scale]. */
export function project([x, y, z]: [number, number, number], yaw: number, pitch: number): [number, number, number, number] {
  const x1 = x * Math.cos(yaw) + z * Math.sin(yaw);
  const z1 = -x * Math.sin(yaw) + z * Math.cos(yaw);
  const y2 = y * Math.cos(pitch) - z1 * Math.sin(pitch);
  const z2 = y * Math.sin(pitch) + z1 * Math.cos(pitch);
  const d = SIZE * 1.4;
  const f = d / (d + z2);
  return [C + x1 * f, C + y2 * f, z2, f];
}

/** Score for the side that played the move → mix between "bad" and "good" through a neutral grey. */
function tone(score: number): string {
  const x = Math.tanh(score / 300);
  const p = Math.round(Math.abs(x) * 100);
  return `color-mix(in oklab, ${x >= 0 ? "var(--cb-best)" : "var(--cb-worst)"} ${p}%, var(--g-400))`;
}

// The 3D view's camera outlives the card: it stays where you left it.
const cam3 = { rot: [0.6, -0.35] as [number, number], zoom: 1, pan: [0, 0] as [number, number] };

export function BrainCard({ view }: { view: GameView }) {
  const [watch, setWatch] = useState("off");
  const [cap, setCap] = useState(300);
  const [snap, setSnap] = useState<BrainSnapshot | null>(null);
  const [mode3d, setMode3d] = useState(false);
  const [rot, setRotState] = useState<[number, number]>(cam3.rot);
  const [zoom, setZoomState] = useState(cam3.zoom);
  const [pan, setPanState] = useState<[number, number]>(cam3.pan);
  const setRot = (f: [number, number] | ((r: [number, number]) => [number, number])) => setRotState((r) => (cam3.rot = typeof f === "function" ? f(r) : f));
  const setPan = (p: [number, number]) => setPanState((cam3.pan = p));
  const drag = useRef<{ x: number; y: number; r: [number, number]; p: [number, number]; pan: boolean } | null>(null);
  const svg3 = useRef<SVGSVGElement | null>(null);
  // The wheel zooms (a non-passive listener, so the page does not scroll instead).
  useEffect(() => {
    const el = svg3.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      setZoomState((z) => (cam3.zoom = Math.max(0.4, Math.min(5, z * Math.exp(-e.deltaY * 0.0015)))));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  });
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
  const pos3 = useMemo(() => (snap && mode3d ? layout3d(snap.nodes) : null), [snap, mode3d]);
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
      {watch !== "off" && (
        <div className="chips" role="radiogroup" aria-label={t("brain.view")}>
          <button className="chip" role="radio" aria-checked={!mode3d} onClick={() => setMode3d(false)}>2D</button>
          <button className="chip" role="radio" aria-checked={mode3d} onClick={() => setMode3d(true)}>3D</button>
        </div>
      )}
      {watch !== "off" && snap && pos3 && (() => {
        const pr = new Map<number, [number, number, number, number]>();
        pos3.forEach((p, id) => pr.set(id, project(p, rot[0], rot[1])));
        const order = [...snap.nodes].sort((a, b) => (pr.get(b.id)?.[2] ?? 0) - (pr.get(a.id)?.[2] ?? 0));
        const fade = (z: number) => Math.max(0.25, Math.min(1, 0.75 - z / SIZE));
        return (
          <>
            <svg ref={svg3} className={`brain brain3d${snap.done ? "" : " live"}`} viewBox={`0 0 ${SIZE} ${SIZE}`} role="img" tabIndex={0}
              onContextMenu={(e) => e.preventDefault()}
              aria-label={`${t("brain.aria", { n: snap.nodes.length, line: snap.nodes.filter((n) => n.pv && n.ply > 0).map((n) => n.san).join(" ") })} ${t("brain.rotate")}`}
              onPointerDown={(e) => { (e.target as Element).setPointerCapture?.(e.pointerId); drag.current = { x: e.clientX, y: e.clientY, r: rot, p: pan, pan: e.button === 2 || e.shiftKey }; }}
              onPointerMove={(e) => {
                const d = drag.current;
                if (!d) return;
                if (d.pan) setPan([d.p[0] + (e.clientX - d.x) / zoom, d.p[1] + (e.clientY - d.y) / zoom]);
                else setRot([d.r[0] + (e.clientX - d.x) * 0.01, Math.max(-1.4, Math.min(1.4, d.r[1] + (e.clientY - d.y) * 0.01))]);
              }}
              onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}
              onKeyDown={(e) => {
                const k: Record<string, [number, number]> = { ArrowLeft: [-0.15, 0], ArrowRight: [0.15, 0], ArrowUp: [0, -0.15], ArrowDown: [0, 0.15] };
                const d = k[e.key];
                if (d) { e.preventDefault(); setRot(([y, p]) => [y + d[0], Math.max(-1.4, Math.min(1.4, p + d[1]))]); }
              }}>
              <g transform={`translate(${SIZE / 2} ${SIZE / 2}) scale(${zoom}) translate(${pan[0] - SIZE / 2} ${pan[1] - SIZE / 2})`}>
              {snap.nodes.map((n) => {
                if (n.parent === null) return null;
                const a = pr.get(n.parent), b = pr.get(n.id);
                if (!a || !b) return null;
                return <line key={`e${n.id}`} x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} className={n.pv ? "brain-edge pv" : "brain-edge"} style={{ opacity: fade(b[2]) }} />;
              })}
              {order.map((n) => {
                const p = pr.get(n.id);
                if (!p) return null;
                const r = radius(n) * p[3];
                return (
                  <g key={`n${n.id}`} className={`brain-node${n.pv ? " pv" : ""}`} style={{ transform: `translate(${p[0]}px, ${p[1]}px)`, opacity: fade(p[2]) }}>
                    <circle r={r} style={{ fill: n.ply === 0 ? "var(--text)" : tone(n.score) }} />
                    {n.pv && n.ply > 0 && <text y={-r - 3} textAnchor="middle">{n.san}</text>}
                    <title>{n.ply === 0 ? t("brain.root") : t("brain.node", { san: n.san, score: (n.score / 100).toFixed(2), visits: n.visits, ply: n.ply })}</title>
                  </g>
                );
              })}
              </g>
            </svg>
            <p className="hint small">{t("brain.stats", { engine: snap.engine, depth: snap.depth, searched: snap.nodesSearched.toLocaleString(), drawn: snap.nodes.length, cap: snap.cap })}{snap.capped ? ` ${t("brain.capped")}` : ""}</p>
            <p className="hint small">{t("brain.legend")} {t("brain.rotate")}</p>
          </>
        );
      })()}
      {watch !== "off" && mode3d && !snap && <p className="hint">{t("brain.waiting")}</p>}
      {watch !== "off" && !mode3d && (snap ? (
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
