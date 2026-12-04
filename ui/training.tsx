// Training: the daily plan and streak, spaced repetition, guess the move,
// calculate 3 moves, blindfold / ghost pieces, a coordinates game and your own
// repertoire. Scheduling, scoring and visibility are decided in the core.
import { useEffect, useMemo, useState } from "react";
import { BookMarked, Brain, CalendarCheck, Eye, Flame, Grid3x3, RotateCcw, Target, Trash, X } from "lucide-react";
import { api, type CalcResult, type CalcView, type DailyStatus, type DrillResult, type ExamView, type GameView, type GuessView, type RepView, type SrsCard, type Veil } from "./api";
import { t, teamName } from "./i18n";

/** Training modes shown in the side panel (the older ones live in learn.tsx). */
export type TrainMode =
  | { kind: "drill"; item: string; result: DrillResult | null }
  | { kind: "guess"; g: GuessView }
  | { kind: "calc"; c: CalcView; result: CalcResult | null }
  | { kind: "exam"; e: ExamView };

export const isTrain = (m: { kind: string } | null): m is TrainMode => !!m && (m.kind === "drill" || m.kind === "guess" || m.kind === "calc" || m.kind === "exam");

export interface TrainActions {
  puzzleById: (id: number) => void;
  drill: (item: string) => void;
  endgame: (kind: string) => void;
  trainer: (team: number, repertoire: boolean) => void;
  guess: (side: number, classic?: string) => void;
  calc: () => void;
  veil: (v: Veil) => void;
}

// ------------------------------------------------------------ drawer sections

export function DailyCard({ act, onError }: { act: TrainActions; onError: (e: unknown) => void }) {
  const [d, setD] = useState<DailyStatus | null>(null);
  const [cards, setCards] = useState<SrsCard[]>([]);
  useEffect(() => {
    api.dailyStatus().then(setD).catch(onError);
    api.srsDueList().then(setCards).catch(onError);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!d) return null;
  const row = (label: string, have: number, goal: number, onGo: (() => void) | null, go: string) => (
    <li className={have >= goal ? "done" : ""}>
      <span className="grow">{have >= goal ? "✓ " : ""}{label} <span className="hint">{Math.min(have, goal)}/{goal}</span></span>
      {have < goal && onGo && <button className="btn small" onClick={onGo}>{go}</button>}
    </li>
  );
  return (
    <div className="stack">
      <div className="section-title"><h3><CalendarCheck size={16} /> {t("train.today")}</h3>
        <span className="hint streak" title={t("train.bestStreak", { n: d.bestStreak })}><Flame size={14} /> {t("train.streak", { n: d.streak })}</span></div>
      {d.done && <p className="ok">{t("train.dayDone")}</p>}
      <ul className="list daily">
        {row(t("train.goalPuzzles"), d.today.puzzles, d.goals[0], d.puzzle !== null ? () => act.puzzleById(d.puzzle!) : null, t("train.go"))}
        {row(t("train.goalOpening"), d.today.opening, d.goals[1], () => (d.opening ? act.drill(d.opening) : act.trainer(0, false)), t("train.go"))}
        {row(t("train.goalEndgame"), d.today.endgame, d.goals[2], () => act.endgame(d.endgame), t("train.go"))}
      </ul>
      <p className="hint">{t("train.srsCount", { due: d.due, total: d.cards })}</p>
      {cards.length > 0 && (
        <ul className="list srs">
          {cards.slice(0, 6).map((c) => (
            <li key={`${c.kind}:${c.item}`}>
              <span className="grow">{c.kind === "puzzle" ? t("train.cardPuzzle", { n: c.item }) : t("train.cardOpening", { side: teamName(c.item.endsWith("|0") ? "White" : "Black") })}
                {c.lapses > 0 && <span className="hint"> · {t("train.lapses", { n: c.lapses })}</span>}</span>
              <button className="btn small" onClick={() => (c.kind === "puzzle" ? act.puzzleById(Number(c.item)) : act.drill(c.item))}>{t("train.review")}</button>
            </li>
          ))}
        </ul>
      )}
      <p className="hint">{t("train.srsHonest")}</p>
    </div>
  );
}

export function MoreTraining({ act, veil, view, onError }: { act: TrainActions; veil: Veil; view: GameView; onError: (e: unknown) => void }) {
  const [side, setSide] = useState(0);
  return (
    <div className="stack">
      <div className="section-title"><h3><Target size={16} /> {t("train.guessTitle")}</h3></div>
      <p className="hint">{t("train.guessHint")}</p>
      <div className="row wrap">
        <select value={side} onChange={(e) => setSide(Number(e.target.value))} aria-label={t("train.guessSide")}>
          <option value={0}>{teamName("White")}</option>
          <option value={1}>{teamName("Black")}</option>
        </select>
        <button className="btn" onClick={() => act.guess(side)}>{t("train.guessStart")}</button>
      </div>

      <div className="section-title"><h3><Brain size={16} /> {t("train.calcTitle")}</h3></div>
      <p className="hint">{t("train.calcHint")}</p>
      <button className="btn" onClick={act.calc}>{t("train.calcStart")}</button>

      <div className="section-title"><h3><Eye size={16} /> {t("train.visTitle")}</h3></div>
      <div className="chips" role="radiogroup" aria-label={t("train.visTitle")}>
        {(["off", "ghost", "blind"] as Veil[]).map((v) => (
          <button key={v} className="chip" role="radio" aria-checked={veil === v} onClick={() => act.veil(v)}>{t(v === "off" ? "train.veilOff" : v === "ghost" ? "train.veilGhost" : "train.veilBlind")}</button>
        ))}
      </div>
      <p className="hint">{t("train.veilHint")}</p>
      <CoordsGame />

      <Repertoire view={view} act={act} onError={onError} />
    </div>
  );
}

/** Coordinates game: click the named square; 30 seconds. Pure board geometry. */
function CoordsGame() {
  const [flip, setFlip] = useState(false);
  const [target, setTarget] = useState<string | null>(null);
  const [score, setScore] = useState({ ok: 0, bad: 0 });
  const [left, setLeft] = useState(0);
  const [best, setBest] = useState(() => Number(localStorage.getItem("chessforge.coordsBest") ?? 0));
  const files = "abcdefgh";
  const next = () => setTarget(`${files[Math.floor(Math.random() * 8)]}${1 + Math.floor(Math.random() * 8)}`);
  useEffect(() => {
    if (left <= 0) return;
    const h = window.setTimeout(() => setLeft(left - 1), 1000);
    return () => window.clearTimeout(h);
  }, [left]);
  useEffect(() => {
    if (left === 0 && target) {
      setTarget(null);
      if (score.ok > best) { setBest(score.ok); localStorage.setItem("chessforge.coordsBest", String(score.ok)); }
    }
  }, [left]); // eslint-disable-line react-hooks/exhaustive-deps
  const squares = useMemo(() => {
    const out: string[] = [];
    for (let r = 7; r >= 0; r--) for (let f = 0; f < 8; f++) out.push(flip ? `${files[7 - f]}${8 - r}` : `${files[f]}${r + 1}`);
    return out;
  }, [flip]);
  return (
    <div className="stack tight">
      <div className="section-title"><h4 className="sub"><Grid3x3 size={14} /> {t("train.coordsTitle")}</h4><span className="hint">{t("train.coordsBest", { n: best })}</span></div>
      <div className="row wrap">
        <button className="btn small" onClick={() => { setScore({ ok: 0, bad: 0 }); setLeft(30); next(); }}>{target ? t("train.coordsRestart") : t("train.coordsStart")}</button>
        <button className="btn small ghost" onClick={() => setFlip(!flip)}><RotateCcw size={13} /> {flip ? teamName("Black") : teamName("White")}</button>
        {target && <span className="coords-ask" aria-live="assertive">{t("train.coordsFind", { sq: target })} · {left}s · {score.ok}✓ {score.bad}✗</span>}
        {!target && score.ok + score.bad > 0 && <span className="hint">{t("train.coordsResult", { ok: score.ok, bad: score.bad })}</span>}
      </div>
      <div className="coords-board" role="grid" aria-label={t("train.coordsTitle")}>
        {squares.map((sq, i) => {
          const dark = (Math.floor(i / 8) + (i % 8)) % 2 === 1;
          return (
            <button key={sq} className={`coords-sq${dark ? " dark" : ""}`} aria-label={t("train.coordsSquare")} disabled={!target}
              onClick={() => { if (!target) return; if (sq === target) setScore({ ...score, ok: score.ok + 1 }); else setScore({ ...score, bad: score.bad + 1 }); next(); }} />
          );
        })}
      </div>
    </div>
  );
}

function Repertoire({ view, act, onError }: { view: GameView; act: TrainActions; onError: (e: unknown) => void }) {
  const [side, setSide] = useState(0);
  const [rep, setRep] = useState<RepView | null>(null);
  const [note, setNote] = useState("");
  useEffect(() => { api.repHere(side).then(setRep).catch(onError); }, [side, view.hash, view.cursor]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="stack tight">
      <div className="section-title"><h3><BookMarked size={16} /> {t("train.repTitle")}</h3><span className="hint">{rep ? t("train.repCount", { n: rep.total }) : ""}</span></div>
      <p className="hint">{t("train.repHint")}</p>
      <div className="row wrap">
        <select value={side} onChange={(e) => setSide(Number(e.target.value))} aria-label={t("train.repSide")}>
          <option value={0}>{t("train.repWhite")}</option>
          <option value={1}>{t("train.repBlack")}</option>
        </select>
        <button className="btn small" onClick={() => act.trainer(side, true)} disabled={!rep?.total}>{t("train.repPractice")}</button>
      </div>
      <div className="row">
        <input className="grow" value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} placeholder={t("train.repNote")} aria-label={t("train.repNote")} />
        <button className="btn small" disabled={!rep?.last || !view.standard} onClick={async () => {
          try { setRep(await api.repAdd(side, note)); setNote(""); } catch (e) { onError(e); }
        }}>{rep?.last ? t("train.repAdd", { san: rep.last }) : t("train.repAddNone")}</button>
      </div>
      {rep && rep.here.length > 0 && (
        <ul className="list">
          {rep.here.map((m) => (
            <li key={m.uci}><b>{m.san}</b>{m.note && <span className="hint"> — {m.note}</span>}
              <button className="btn icon small ghost" aria-label={t("train.repDelete", { san: m.san })} onClick={async () => { try { setRep(await api.repDelete(side, m.uci)); } catch (e) { onError(e); } }}><Trash size={13} /></button>
            </li>
          ))}
        </ul>
      )}
      {rep && rep.here.length === 0 && <p className="hint">{t("train.repNone")}</p>}
    </div>
  );
}

// ------------------------------------------------------------ side-panel card

export function TrainCard({ mode, onClose, onAgain, onAnswer }: {
  mode: TrainMode; onClose: () => void; onAgain: () => void; onAnswer: (text: string) => void;
}) {
  const [answer, setAnswer] = useState("");
  const head = (title: string) => (
    <div className="card-head"><h3>{title}</h3><button className="btn icon small ghost" aria-label={t("learn.exit")} onClick={onClose}><X size={16} /></button></div>
  );
  if (mode.kind === "drill") {
    const r = mode.result;
    return (
      <section className="card learn-card" aria-live="polite">
        {head(t("train.drillTitle"))}
        <p className="hint">{t("train.drillHint")}</p>
        {r && (r.correct ? <p className="ok">{t("train.drillOk")}</p> : <p className="error">{t("train.drillBad", { moves: r.book.join(", ") || "–" })}</p>)}
        {r && <button className="btn" onClick={onAgain}>{t("train.next")}</button>}
      </section>
    );
  }
  if (mode.kind === "guess") {
    const g = mode.g;
    const l = g.last;
    return (
      <section className="card learn-card" aria-live="polite">
        {head(t("train.guessTitle"))}
        <p className="hint">{t("train.guessGame", { white: g.white || "?", black: g.black || "?" })} · {t("train.guessAs", { side: teamName(g.side === 0 ? "White" : "Black") })}</p>
        <p><b>{t("train.guessScore", { score: g.score, max: g.max })}</b> <span className="hint">· {t("train.guessProgress", { n: g.idx, total: g.total })}</span></p>
        {l && (
          <p className={l.points === 2 ? "ok" : l.points === 1 ? "" : "error"}>
            {l.points === 2 ? t("train.guessReal", { san: l.real }) : l.points === 1 ? t("train.guessEngine", { yours: l.yours, real: l.real }) : t("train.guessMiss", { yours: l.yours, real: l.real, best: l.best ?? "–" })}
          </p>
        )}
        {g.done ? <p><b>{t("train.guessDone", { score: g.score, max: g.max })}</b></p> : <p className="hint">{t("train.guessYourTurn")}</p>}
        {g.done && <button className="btn" onClick={onAgain}>{t("train.again")}</button>}
      </section>
    );
  }
  if (mode.kind === "exam") {
    const e = mode.e;
    const l = e.last;
    return (
      <section className="card learn-card" aria-live="polite">
        {head(t("exam.title"))}
        <p className="hint">{t("exam.hint")}</p>
        <p><b>{t("exam.progress", { n: Math.min(e.idx + 1, e.total), total: e.total })}</b>{!e.done && <span className="hint"> · {t("exam.toMove", { side: teamName(e.side === 0 ? "White" : "Black") })}</span>}</p>
        {l && (
          <p className={l.credit === 1 ? "ok" : l.credit > 0 ? "" : "error"}>
            {l.credit === 1 ? t("exam.right", { san: l.played }) : l.credit > 0 ? t("exam.half", { san: l.played, best: l.best }) : t("exam.miss", { san: l.played, best: l.best, game: l.fromGame })}
          </p>
        )}
        {e.estimate != null && <p>{e.done ? <b>{t("exam.final", { n: e.estimate })}</b> : t("exam.sofar", { n: e.estimate })}</p>}
        {e.done && <p className="hint">{t("exam.rough")}</p>}
        {e.done && <button className="btn" onClick={onAgain}>{t("train.again")}</button>}
      </section>
    );
  }
  const r = mode.result;
  return (
    <section className="card learn-card" aria-live="polite">
      {head(t("train.calcTitle"))}
      <p className="hint">{t("train.calcFrozen")}</p>
      <p className="calc-line"><b>{mode.c.line.join("  ")}</b></p>
      <p>{t("train.calcAsk", { side: teamName(mode.c.toMove === 0 ? "White" : "Black") })}</p>
      {!r ? (
        <form className="row" onSubmit={(e) => { e.preventDefault(); if (answer.trim()) onAnswer(answer.trim()); }}>
          <input className="grow" value={answer} onChange={(e) => setAnswer(e.target.value)} placeholder={t("train.calcPlaceholder")} aria-label={t("train.calcPlaceholder")} autoFocus />
          <button className="btn primary" type="submit">{t("train.calcCheck")}</button>
        </form>
      ) : (<>
        <p className={r.points === 2 ? "ok" : r.points === 1 ? "" : "error"}>{t(r.points === 2 ? "train.calcBest" : r.points === 1 ? "train.calcGood" : "train.calcMiss", { yours: r.yours, best: r.best })}</p>
        {r.good.length > 1 && <p className="hint">{t("train.calcAlso", { moves: r.good.join(", ") })}</p>}
        <button className="btn" onClick={onAgain}>{t("train.again")}</button>
      </>)}
    </section>
  );
}
