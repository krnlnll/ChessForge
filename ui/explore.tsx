// Split screen: a second board beside the game where you try your own lines
// from the current position. The game itself is never touched: the core plays
// your line on a copy (explore_view) and can analyse that copy.
import { useEffect, useState } from "react";
import { RotateCcw, Sparkles, Undo2 } from "lucide-react";
import { api, scoreText, type AnalysisView, type GameView, type PieceView } from "./api";
import { Board, type Marks } from "./Board";
import { t } from "./i18n";

interface Props {
  view: GameView;
  pieces: Map<string, PieceView>;
  art: (p: PieceView | undefined) => string | null;
  rot: number;
  coords: boolean;
  width: number;
  height: number;
  engine: string | null;
  ms: number;
  power: number | null;
  style: string;
  onError: (e: unknown) => void;
}

export function ExploreBoard({ view, pieces, art, rot, coords, width, height, engine, ms, power, style, onError }: Props) {
  const [moves, setMoves] = useState<string[]>([]);
  const [ev, setEv] = useState<GameView | null>(null);
  const [ana, setAna] = useState<AnalysisView | null>(null);
  const [busy, setBusy] = useState(false);
  // A new game position starts a fresh line.
  const base = `${view.hash}:${view.cursor}`;
  useEffect(() => { setMoves([]); }, [base]);
  useEffect(() => {
    setAna(null);
    api.exploreView(moves).then(setEv).catch((e) => { setEv(null); onError(e); });
  }, [moves, base]); // eslint-disable-line react-hooks/exhaustive-deps

  const analyse = async (line: string[]) => {
    setBusy(true);
    try { setAna(await api.analyze(engine, ms, power, style === "default" ? null : style, line)); } catch (e) { onError(e); } finally { setBusy(false); }
  };
  if (!ev) return <div className="explore" style={{ width, height }} />;
  const marks: Marks = { arrows: [], blocks: [], dots: [] };
  const best = ana?.ranked[0];
  if (best) marks.arrows.push({ from: best.from, to: best.to, color: "var(--success)", width: 14, opacity: 0.85 });
  const line = ev.history.map((h) => h.san).join(" ");
  return (
    <div className="explore" style={{ width }}>
      <div className="explore-head">
        <b>{t("split.title")}</b>
        <span className="hint small" title={line}>{line || t("split.empty")}</span>
      </div>
      <div className="board-wrap" style={{ width, height }}>
        <Board view={ev} pieces={pieces} art={art} rot={rot} interactive={ev.outcome.type === "ongoing"} coords={coords} marks={marks} showLegal
          onMove={async (uci) => {
            try {
              const next = [...moves, uci];
              setEv(await api.exploreView(next));
              setMoves(next);
              return true;
            } catch (e) { onError(e); return false; }
          }} />
      </div>
      <div className="row wrap explore-bar">
        <button className="btn small icon" aria-label={t("split.back")} title={t("split.back")} disabled={!moves.length} onClick={() => setMoves(moves.slice(0, -1))}><Undo2 size={14} /></button>
        <button className="btn small icon" aria-label={t("split.reset")} title={t("split.reset")} disabled={!moves.length} onClick={() => setMoves([])}><RotateCcw size={14} /></button>
        <button className="btn small" disabled={busy || ev.outcome.type !== "ongoing"} onClick={() => analyse(moves)}><Sparkles size={14} /> {busy ? t("split.thinking") : t("split.analyse")}</button>
        {best && <button className="btn small primary" onClick={() => setMoves([...moves, best.uci])}>{t("split.playBest", { san: best.san })}</button>}
        {ana && <span className="hint small">{scoreText(ana.team0Score, ana.mate)} · {t("split.depth", { d: ana.depth })}</span>}
      </div>
    </div>
  );
}
