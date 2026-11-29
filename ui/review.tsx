// End-of-game card and post-game review (classification + evaluation graph).
// The core computes everything; this renders it and asks to jump to plies.
import { useState } from "react";
import { BarChart3, RotateCcw, Sparkles, X } from "lucide-react";
import type { GameView, MoveClass, MoveReview, Review } from "./api";
import { t, teamName } from "./i18n";
import { Toggle } from "./ui";

export const CLASSES: MoveClass[] = ["brilliant", "good", "inaccuracy", "mistake", "blunder", "miss"];
/** Symbol + colour token per class (symbols keep it readable without colour). */
export const CLS: Record<MoveClass, { sym: string; color: string }> = {
  brilliant: { sym: "!!", color: "var(--cls-brilliant)" },
  good: { sym: "✓", color: "var(--cls-good)" },
  inaccuracy: { sym: "?!", color: "var(--cls-inaccuracy)" },
  mistake: { sym: "?", color: "var(--cls-mistake)" },
  blunder: { sym: "??", color: "var(--cls-blunder)" },
  miss: { sym: "×", color: "var(--cls-miss)" },
};

export function ClassBadge({ c }: { c: MoveClass }) {
  return <span className="cls" style={{ background: CLS[c].color }} title={t(`cls.${c}`)} aria-label={t(`cls.${c}`)}>{CLS[c].sym}</span>;
}

/** True when `r` was computed for exactly the moves of `view`. */
export function reviewMatches(r: Review | null, view: GameView): r is Review {
  return !!r && r.moves.length === view.history.length && r.moves.every((m, i) => m.uci === view.history[i].uci);
}

const winProb = (cp: number) => (Math.abs(cp) >= 29000 ? (cp > 0 ? 1 : 0) : 1 / (1 + Math.exp(-cp / 350)));

export function EndCard({ status, randomColors, setRandomColors, onReview, onRematch, reviewing, canReview }: {
  status: string; randomColors: boolean; setRandomColors: (v: boolean) => void; onReview: () => void; onRematch: () => void;
  reviewing: boolean; canReview: boolean;
}) {
  return (
    <section className="card end-card" aria-label={t("end.title")}>
      <p className="eyebrow">{t("end.title")}</p>
      <h3>{status}</h3>
      <div className="row wrap">
        {canReview && <button className="btn primary" onClick={onReview} disabled={reviewing}><BarChart3 size={16} /> {t("review.run")}</button>}
        <button className="btn" onClick={onRematch}><RotateCcw size={16} /> {t("end.rematch")}</button>
      </div>
      <Toggle label={t("end.random")} checked={randomColors} onChange={setRandomColors} hint={t("end.randomHint")} />
    </section>
  );
}

/** One sentence from the engine's real lines (the core picked the kind). */
export function whyText(m: MoveReview, pieceLabel: (id: string) => string): string | null {
  const w = m.why;
  if (!w) return null;
  const line = w.line.slice(0, 5).join(" ");
  const best = w.bestLine.slice(0, 5).join(" ") || m.bestSan;
  switch (w.kind) {
    case "allowsMate": return t("why.allowsMate", { san: m.san, line });
    case "missedMate": return t("why.missedMate", { best: m.bestSan, line: best });
    case "dropsPiece": return w.piece
      ? t("why.dropsPiece", { san: m.san, piece: pieceLabel(w.piece), reply: w.line[0] ?? "", line })
      : t("why.dropsMaterial", { san: m.san, reply: w.line[0] ?? "", line });
    case "missedWin": return w.piece
      ? t("why.missedWin", { best: m.bestSan, piece: pieceLabel(w.piece), line: best })
      : t("why.missedMaterial", { best: m.bestSan, line: best });
    default: return line ? t("why.better", { best: m.bestSan, san: m.san, line }) : t("review.best", { san: m.bestSan });
  }
}

const moveNo = (ply: number) => `${Math.ceil(ply / 2)}${ply % 2 ? "." : "…"}`;

export function ReviewCard({ review, view, progress, onGoto, onClose, pieceLabel }: {
  review: Review | null; view: GameView; progress: { done: number; total: number } | null; onGoto: (ply: number) => void; onClose: () => void;
  pieceLabel: (id: string) => string;
}) {
  const [hover, setHover] = useState<number | null>(null);
  if (!review) {
    const pct = progress ? Math.round((progress.done / Math.max(1, progress.total)) * 100) : 0;
    return (
      <section className="card" aria-label={t("review.title")} aria-busy>
        <div className="card-head"><h3>{t("review.title")}</h3><span className="hint">{pct}%</span></div>
        <div className="progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}><i style={{ width: `${pct}%` }} /></div>
        <p className="hint">{t("review.running")}</p>
      </section>
    );
  }
  const counts = view.teams.map((_, ti) => Object.fromEntries(CLASSES.map((c) => [c, review.moves.filter((m) => m.team === ti && m.class === c).length])) as Record<MoveClass, number>);
  const n = review.evals.length;
  const W = 300, H = 110;
  const x = (k: number) => (n <= 1 ? 0 : (k / (n - 1)) * W);
  const y = (cp: number) => H - winProb(cp) * H;
  const line = review.evals.map((e, k) => `${k ? "L" : "M"}${x(k).toFixed(1)} ${y(e).toFixed(1)}`).join(" ");
  const cur = review.moves.find((m) => m.ply === view.cursor);
  return (
    <section className="card" aria-label={t("review.title")}>
      <div className="card-head">
        <h3>{t("review.title")}</h3>
        <button className="btn icon small ghost" aria-label={t("review.close")} onClick={onClose}><X size={16} /></button>
      </div>
      <svg className="eval-graph" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={t("review.graphAria")}>
        <rect width={W} height={H} style={{ fill: view.teams[1]?.color }} />
        <path d={`${line} L${W} ${H} L0 ${H} Z`} style={{ fill: view.teams[0]?.color }} />
        <line x1={0} x2={W} y1={H / 2} y2={H / 2} className="eval-mid" />
        <path d={line} className="eval-line" />
        {view.cursor < n && <line x1={x(view.cursor)} x2={x(view.cursor)} y1={0} y2={H} className="eval-cursor" />}
        {review.moves.filter((m) => m.class !== "good").map((m) => (
          <circle key={m.ply} cx={x(m.ply)} cy={y(review.evals[m.ply])} r={3.2} style={{ fill: CLS[m.class].color }} className="eval-dot" />
        ))}
        {hover !== null && <line x1={x(hover)} x2={x(hover)} y1={0} y2={H} className="eval-hover" />}
        {review.evals.map((_, k) => (
          <rect key={k} x={x(k) - W / Math.max(2, n) / 2} y={0} width={W / Math.max(2, n)} height={H} className="eval-hit" onClick={() => onGoto(k)}
            onMouseEnter={() => setHover(k)} onMouseLeave={() => setHover(null)} />
        ))}
      </svg>
      <p className="eval-tip" aria-live="polite">{hover === null ? t("review.graphHint") : hover === 0 ? t("review.start") : (() => {
        const m = review.moves[hover - 1];
        return <><b>{moveNo(hover)} {m.san}</b> · <span className="mono">{fmt(review.evals[hover])}</span> · {t(`cls.${m.class}`)}</>;
      })()}</p>
      {cur && (
        <div className="ana-line"><ClassBadge c={cur.class} /> <b>{cur.san}</b> <span className="dim">{t(`cls.${cur.class}`)}</span>
          {cur.why && <p className="why">{whyText(cur, pieceLabel)}</p>}</div>
      )}
      {review.moves.some((m) => m.why && m.class !== "inaccuracy") && (<>
        <h4 className="sub">{t("review.keyMoments")}</h4>
        <ul className="list key-moments">
          {review.moves.filter((m) => m.why && m.class !== "inaccuracy").map((m) => (
            <li key={m.ply}>
              <button className={`btn small ghost${m.ply === view.cursor ? " on" : ""}`} onClick={() => onGoto(m.ply)}>
                <ClassBadge c={m.class} /> <span><b>{moveNo(m.ply)} {m.san}</b> — {whyText(m, pieceLabel)}</span>
              </button>
            </li>
          ))}
        </ul>
      </>)}
      <table className="tbl">
        <thead><tr><th>{t("review.class")}</th>{view.teams.map((tm, ti) => <th key={ti}>{teamName(tm.name)}</th>)}</tr></thead>
        <tbody>{CLASSES.map((c) => (
          <tr key={c}><td><ClassBadge c={c} /> {t(`cls.${c}`)}</td>{counts.map((ct, ti) => <td key={ti}>{ct[c]}</td>)}</tr>
        ))}</tbody>
      </table>
      <p className="hint"><Sparkles size={12} /> {t("review.honest", { ms: review.msPerPosition })}</p>
    </section>
  );
}

function fmt(cp: number): string {
  if (Math.abs(cp) >= 29000) return `${cp > 0 ? "" : "-"}M${Math.max(1, Math.ceil((30000 - Math.abs(cp)) / 2))}`;
  return `${cp > 0 ? "+" : ""}${(cp / 100).toFixed(2)}`;
}
