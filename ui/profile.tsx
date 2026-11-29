// Your rating (an estimate from games against engines with an ELO setting) and
// your weakness map (from the post-game reviews of your games). All numbers come
// from the core; this file only draws them.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Gauge, Target } from "lucide-react";
import { api, type MyRating, type Weakness } from "./api";
import { ClassBadge } from "./review";
import { t } from "./i18n";

const phaseName = (p: string) => (p === "opening" ? t("profile.opening") : p === "middlegame" ? t("profile.middlegame") : t("profile.endgame"));
const kindName = (k: string) => (k === "missedTactic" ? t("profile.kindTactic") : k === "hung" ? t("profile.kindHung") : t("profile.kindPositional"));

/** Single-series rating line: 2px ink line, recessive grid, crosshair + tooltip on hover. */
function RatingChart({ r }: { r: MyRating }) {
  const [hover, setHover] = useState<number | null>(null);
  const ref = useRef<SVGSVGElement>(null);
  const pts = r.history;
  if (pts.length < 2) return null;
  const W = 320, H = 110, P = { l: 34, r: 8, t: 8, b: 16 };
  const vals = pts.map((p) => p.rating);
  const lo = Math.floor((Math.min(...vals) - 30) / 50) * 50, hi = Math.ceil((Math.max(...vals) + 30) / 50) * 50;
  const x = (i: number) => P.l + (i / (pts.length - 1)) * (W - P.l - P.r);
  const y = (v: number) => P.t + (1 - (v - lo) / (hi - lo)) * (H - P.t - P.b);
  const ticks = [lo, Math.round((lo + hi) / 2 / 50) * 50, hi];
  const d = pts.map((p, i) => `${i ? "L" : "M"}${x(i).toFixed(1)},${y(p.rating).toFixed(1)}`).join(" ");
  const h = hover !== null ? pts[hover] : null;
  return (
    <figure className="pf-chart">
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("profile.chartAria", { from: vals[0], to: vals[vals.length - 1], n: pts.length })}
        onMouseMove={(e) => {
          const box = ref.current!.getBoundingClientRect();
          const px = ((e.clientX - box.left) / box.width) * W;
          setHover(Math.max(0, Math.min(pts.length - 1, Math.round(((px - P.l) / (W - P.l - P.r)) * (pts.length - 1)))));
        }} onMouseLeave={() => setHover(null)}>
        {ticks.map((v) => (
          <g key={v}>
            <line x1={P.l} x2={W - P.r} y1={y(v)} y2={y(v)} className="pf-grid" />
            <text x={P.l - 4} y={y(v) + 3} className="pf-tick" textAnchor="end">{v}</text>
          </g>
        ))}
        <path d={d} className="pf-line" />
        {h && hover !== null && <>
          <line x1={x(hover)} x2={x(hover)} y1={P.t} y2={H - P.b} className="pf-cross" />
          <circle cx={x(hover)} cy={y(h.rating)} r={4} className="pf-dot" />
        </>}
      </svg>
      {h && (
        <figcaption className="pf-tip" role="status">
          <b>{h.rating}</b> · {t("profile.tipGame", { opp: h.opponent, res: h.score === 1 ? t("profile.win") : h.score === 0 ? t("profile.loss") : t("profile.draw") })} · {new Date(h.ts * 1000).toLocaleDateString()}
        </figcaption>
      )}
    </figure>
  );
}

export function ProfileCard({ onOpenGame, onError }: { onOpenGame: (id: number, ply: number) => void; onError: (e: unknown) => void }) {
  const [r, setR] = useState<MyRating | null>(null);
  const [w, setW] = useState<Weakness | null>(null);
  const [prog, setProg] = useState<{ done: number; total: number } | null>(null);
  useEffect(() => {
    api.profileRating().then(setR).catch(onError);
    api.profileWeakness().then(setW).catch(onError);
    const un = listen<{ done: number; total: number }>("profile-progress", (e) => setProg(e.payload));
    return () => { un.then((f) => f()); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const maxPer10 = Math.max(1, ...(w?.phases.map((p) => p.per10) ?? [0]));

  return (
    <div className="stack pf">
      <div className="section-title"><h3><Gauge size={16} /> {t("profile.title")}</h3>
        <span className="hint" title={t("profile.honest")}>{t("profile.estimate")}</span></div>
      {r && r.rating === null && <p className="hint">{t("profile.noRated", { n: r.unrated })}</p>}
      {r && r.rating !== null && (<>
        <div className="pf-hero">
          <b>{r.rating}</b>
          <span>{r.provisional ? t("profile.provisional", { n: r.games }) : t("profile.games", { n: r.games })}<br />
            {t("profile.wdl", { w: r.wins, d: r.draws, l: r.losses })}{r.performance20 !== null && <> · {t("profile.perf20", { p: r.performance20 })}</>}</span>
        </div>
        <RatingChart r={r} />
        {r.unrated > 0 && <p className="hint">{t("profile.unrated", { n: r.unrated })}</p>}
      </>)}

      <div className="section-title"><h3><Target size={16} /> {t("profile.weakTitle")}</h3>
        <span className="hint">{w ? t("profile.reviewed", { n: w.reviewed, p: w.pending }) : t("common.loading")}</span></div>
      {w && w.pending > 0 && (
        <button className="btn" disabled={!!prog} onClick={async () => {
          setProg({ done: 0, total: 1 });
          try { setW(await api.profileAnalyze(30)); } catch (e) { onError(e); } finally { setProg(null); }
        }}>{prog ? t("profile.analyzing", { done: prog.done, total: prog.total }) : t("profile.analyze", { n: Math.min(30, w.pending) })}</button>
      )}
      {w && w.reviewed === 0 && <p className="hint">{t("profile.noReviews")}</p>}
      {w && w.reviewed > 0 && (<>
        {w.worst && <p className="pf-headline">{t("profile.worst", { phase: phaseName(w.worst) })}</p>}
        <table className="pf-bars">
          <caption className="sr-only">{t("profile.barsCaption")}</caption>
          <thead><tr><th>{t("profile.phase")}</th><th>{t("profile.per10")}</th><th className="num">{t("profile.lost")}</th></tr></thead>
          <tbody>{w.phases.map((p) => (
            <tr key={p.phase}>
              <th scope="row">{phaseName(p.phase)}<span className="hint"> · {t("profile.moves", { n: p.moves })}</span></th>
              <td><span className="pf-bar"><span style={{ width: `${(p.per10 / maxPer10) * 100}%` }} /></span><span className="mono">{p.moves ? p.per10.toFixed(1) : "–"}</span></td>
              <td className="num mono">{p.moves ? `${p.avgLoss.toFixed(1)}%` : "–"}</td>
            </tr>
          ))}</tbody>
        </table>
        <div className="stat-grid">
          <div className="stat"><b>{w.missedTactics}</b><span>{t("profile.missedTactics")}</span></div>
          <div className="stat"><b>{w.hungPieces}</b><span>{t("profile.hung")}</span></div>
          {w.time && <div className="stat"><b>{w.time.lowMoves ? w.time.lowPer10.toFixed(1) : "–"}</b><span>{t("profile.timeLow", { normal: w.time.normalPer10.toFixed(1) })}</span></div>}
        </div>
        {!w.time && <p className="hint">{t("profile.noClocks")}</p>}
        {w.examples.length > 0 && (<>
          <p className="hint">{t("profile.examples")}</p>
          <ul className="list pf-examples">
            {w.examples.map((e) => (
              <li key={`${e.gameId}-${e.ply}`}>
                <button className="btn small ghost" onClick={() => onOpenGame(e.gameId, e.ply)}>
                  <ClassBadge c={e.class} />
                  {t("profile.example", { san: e.san, best: e.bestSan, kind: kindName(e.kind), n: Math.ceil(e.ply / 2) })}
                </button>
              </li>
            ))}
          </ul>
        </>)}
      </>)}
    </div>
  );
}
