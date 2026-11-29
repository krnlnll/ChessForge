// Learning hub (drawer) and the side cards for each learning mode. The core
// generates puzzles, checks answers, reads the book and computes hints.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BookOpen, Crown, GraduationCap, Lightbulb, Puzzle as PuzzleIcon, RotateCcw, SkipForward, X } from "lucide-react";
import { ProfileCard } from "./profile";
import { DailyCard, MoreTraining, type TrainActions } from "./training";
import { type GameView, type Veil, api, type EndgameHint, type Note, type PieceView, type Puzzle, type PuzzleAttempt, type TrainerMove } from "./api";
import { pieceName, t, teamName } from "./i18n";
import { ClassBadge } from "./review";
import { Toggle } from "./ui";

export type LearnMode =
  | { kind: "puzzle"; puzzle: Puzzle; result: PuzzleAttempt | null; reveal: boolean }
  | { kind: "trainer"; team: number; last: TrainerMove | null; outOfBook: boolean; deviations: number; inBook: number }
  | { kind: "endgame"; eg: string; hint: EndgameHint | null };

export const ENDGAME_KINDS = ["kqk", "krk", "kpk"] as const;

/** Render a template note from the core in the current language. */
export function noteText(n: Note, pieces: Map<string, PieceView>): string {
  const p: Record<string, string> = { ...n.params };
  if (p.piece) {
    const pv = pieces.get(p.piece);
    p.piece = pv ? pieceName(pv.id, pv.name) : p.piece;
  }
  return t(n.key, p);
}

export function LearnPanel({ onPuzzle, onTrainer, onEndgame, teacher, setTeacher, onError, onOpenGame, act, veil, view }: {
  onPuzzle: (p: Puzzle) => void; onTrainer: (team: number) => void; onEndgame: (kind: string, index: number) => void;
  teacher: boolean; setTeacher: (v: boolean) => void; onError: (e: unknown) => void; onOpenGame: (id: number, ply: number) => void;
  act: TrainActions; veil: Veil; view: GameView;
}) {
  const [puzzles, setPuzzles] = useState<Puzzle[] | null>(null);
  const [scan, setScan] = useState<{ done: number; total: number } | null>(null);
  const [msg, setMsg] = useState("");
  const refresh = () => api.puzzlesList().then(setPuzzles).catch(onError);
  useEffect(() => {
    refresh();
    const un = listen<{ done: number; total: number }>("puzzles", (e) => setScan(e.payload));
    return () => { un.then((f) => f()); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const solved = puzzles?.filter((p) => p.solved).length ?? 0;
  const next = puzzles?.find((p) => !p.solved);
  return (
    <>
      <DailyCard act={act} onError={onError} />
      <hr className="divider" />
      <ProfileCard onOpenGame={onOpenGame} onError={onError} />
      <hr className="divider" />
      <div className="stack">
        <div className="section-title"><h3><PuzzleIcon size={16} /> {t("learn.puzzles")}</h3>
          <span className="hint">{puzzles ? t("learn.puzzleCount", { n: puzzles.length, solved }) : t("common.loading")}</span></div>
        <p className="hint">{t("learn.puzzlesHint")}</p>
        <div className="row wrap">
          <button className="btn" disabled={!!scan} onClick={async () => {
            setScan({ done: 0, total: 1 });
            try {
              const r = await api.puzzlesScan();
              setMsg(t("learn.scanDone", { scanned: r.scanned, added: r.added }));
              refresh();
            } catch (e) { onError(e); } finally { setScan(null); }
          }}>{scan ? t("learn.scanning", { done: scan.done, total: scan.total }) : t("learn.scan")}</button>
          {next && <button className="btn primary" onClick={() => onPuzzle(next)}>{t("learn.nextPuzzle")}</button>}
        </div>
        {msg && <p className="small">{msg}</p>}
        {puzzles && puzzles.length > 0 && (
          <ul className="list small">
            {puzzles.slice(0, 8).map((p) => (
              <li key={p.id}>
                <span className="grow"><ClassBadge c={p.class as never} /> {t("learn.puzzleRow", { side: teamName(p.side === 0 ? "White" : "Black"), played: p.playedSan })}</span>
                {p.solved && <span className="tag good">{t("learn.solved")}</span>}
                <button className="btn small" onClick={() => onPuzzle(p)}>{t("learn.play")}</button>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="stack">
        <div className="section-title"><h3><BookOpen size={16} /> {t("learn.trainer")}</h3></div>
        <p className="hint">{t("learn.trainerHint")}</p>
        <div className="row">
          <button className="btn" onClick={() => onTrainer(0)}>{t("learn.drillWhite")}</button>
          <button className="btn" onClick={() => onTrainer(1)}>{t("learn.drillBlack")}</button>
        </div>
      </div>

      <div className="stack">
        <div className="section-title"><h3><Crown size={16} /> {t("learn.endgames")}</h3></div>
        <p className="hint">{t("learn.endgamesHint")}</p>
        <div className="cards">
          {ENDGAME_KINDS.map((k) => (
            <button key={k} className="pick" onClick={() => onEndgame(k, Math.floor(Math.random() * 3))}>
              <span className="pick-title">{t(`eg.name.${k}`)}</span>
              <span className="pick-sub">{t(`eg.desc.${k}`)}</span>
            </button>
          ))}
        </div>
      </div>

      <div className="stack">
        <div className="section-title"><h3><GraduationCap size={16} /> {t("learn.teacher")}</h3></div>
        <Toggle label={t("learn.teacherToggle")} checked={teacher} onChange={setTeacher} />
        <p className="hint">{t("learn.teacherHint")}</p>
      </div>
      <hr className="divider" />
      <MoreTraining act={act} veil={veil} view={view} onError={onError} />
    </>
  );
}

export function LearnCard({ mode, onClose, onNextPuzzle, onRetry, onShowSolution, onHint, onRestart, hinting }: {
  mode: LearnMode; onClose: () => void; onNextPuzzle: () => void; onRetry: () => void; onShowSolution: () => void;
  onHint: () => void; onRestart: () => void; hinting: boolean;
}) {
  const head = (title: string) => (
    <div className="card-head">
      <h3>{title}</h3>
      <button className="btn icon small ghost" aria-label={t("learn.exit")} onClick={onClose}><X size={16} /></button>
    </div>
  );
  if (mode.kind === "puzzle") {
    const r = mode.result;
    return (
      <section className="card learn-card" aria-live="polite">
        {head(t("learn.puzzle"))}
        <p><b>{t("learn.findMove", { side: teamName(mode.puzzle.side === 0 ? "White" : "Black") })}</b></p>
        <p className="hint">{t("learn.puzzleFrom", { played: mode.puzzle.playedSan })}</p>
        {r && (r.correct
          ? <p className="ok"><b>{t("learn.correct")}</b> {t("learn.engineMove", { san: r.solutionSan })}</p>
          : <p className="error"><b>{t("learn.wrong")}</b></p>)}
        <div className="row wrap">
          {r && !r.correct && <button className="btn" onClick={onRetry}><RotateCcw size={14} /> {t("learn.retry")}</button>}
          {r && !r.correct && <button className="btn" onClick={onShowSolution}>{t("learn.showSolution")}</button>}
          <button className="btn primary" onClick={onNextPuzzle}><SkipForward size={14} /> {t("learn.nextPuzzle")}</button>
        </div>
      </section>
    );
  }
  if (mode.kind === "trainer") {
    const l = mode.last;
    return (
      <section className="card learn-card" aria-live="polite">
        {head(t("learn.trainer"))}
        <p className="hint">{t("learn.trainerAs", { side: teamName(mode.team === 0 ? "White" : "Black") })} · {t("learn.trainerScore", { ok: mode.inBook, dev: mode.deviations })}</p>
        {l && (l.inBook
          ? <p className="ok">{t("learn.inBook")}</p>
          : l.known.length > 0
            ? <p className="error">{t("learn.deviation", { moves: l.known.slice(0, 3).map(([san, g, pct]) => t("learn.bookMove", { san, g, pct })).join(", ") })}</p>
            : <p className="dim">{t("learn.noBookHere")}</p>)}
        {mode.outOfBook && <p><b>{t("learn.outOfBook")}</b></p>}
        <div className="row"><button className="btn" onClick={onRestart}><RotateCcw size={14} /> {t("learn.restart")}</button></div>
      </section>
    );
  }
  const h = mode.hint;
  return (
    <section className="card learn-card" aria-live="polite">
      {head(t(`eg.name.${mode.eg}`))}
      <p className="hint">{t(`eg.desc.${mode.eg}`)}</p>
      {h && <p>{t(h.tip.key, h.tip.params)}</p>}
      {h?.mateIn != null && <p className="small dim">{t("eg.mateIn", { n: h.mateIn })}</p>}
      <div className="row wrap">
        <button className="btn primary" onClick={onHint} disabled={hinting}><Lightbulb size={14} /> {hinting ? t("ana.thinking") : t("eg.hint")}</button>
        <button className="btn" onClick={onRestart}><RotateCcw size={14} /> {t("learn.restart")}</button>
      </div>
      <p className="hint">{t("eg.honest")}</p>
    </section>
  );
}

export function TeacherCard({ notes, pieces, busy }: { notes: Note[] | null; pieces: Map<string, PieceView>; busy: boolean }) {
  return (
    <section className="card" aria-live="polite" aria-label={t("learn.teacher")}>
      <div className="card-head"><h3><GraduationCap size={16} /> {t("learn.teacher")}</h3>{busy && <span className="pulse" />}</div>
      {notes && notes.length > 0 ? (
        <ul className="teacher-notes">{notes.map((n, i) => <li key={i}>{noteText(n, pieces)}</li>)}</ul>
      ) : <p className="hint">{t("learn.teacherEmpty")}</p>}
      <p className="hint">{t("learn.teacherHonest")}</p>
    </section>
  );
}
