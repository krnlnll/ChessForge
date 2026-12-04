import { useEffect, useRef, useState } from "react";
import { Bot, ChevronLeft, ChevronRight, Clapperboard, Copy, Film, Flag, ImageDown, LayoutGrid, Lightbulb, Pause, Play, RotateCw, SkipBack, SkipForward, Sparkles, User, Video } from "lucide-react";
import { newSpec, scoreText, TIERS, type AnalysisView, type BoardView, type CatalogView, type Decision, type EngineSpec, type GameView, type MoveClass, type Reason, type Seat, type Style, type TimeControl } from "./api";
import { ClassBadge } from "./review";
import { TimeControlPicker } from "./clock";
import type { Prefs } from "./App";
import { boardDesc, boardName, engineDesc, engineName, styleDesc, styleLabel, t, teamName } from "./i18n";
import { Pick, Slider, Toggle } from "./ui";
import { tourSignal } from "./Tutorial";
import { reasonText, reasonsText } from "./why";

/** Analysis power levels: an ELO cap for the search (null = full strength). */
const POWERS: (number | null)[] = [null, 2200, 1800, 1400, 1000, 600];
/** Styles that change how a position is judged (pickers like "human" do not apply to analysis). */
const ANALYSIS_STYLES = ["default", "aggressive", "defensive", "positional", "romantic", "magnus", "fischer", "kasparov", "capablanca"];

const secs = (ms: number, digits = 1) => t("unit.seconds", { v: (ms / 1000).toFixed(digits) });

// ---------------- game card (status + engine controls) ----------------

export function GameCard(p: {
  view: GameView; paused: boolean; thinking: boolean; prefs: Prefs; setPrefs: (x: Partial<Prefs>) => void;
  onPause: () => void; onResume: () => void;
  onHint: () => void; onResign: () => void; onCopyPgn: () => void; onNew: () => void; onEdit: () => void;
}) {
  const { view, prefs } = p;
  const engines = view.seats.some((s) => !s.human && !s.remote);
  const over = view.outcome.type !== "ongoing";
  const flipLabel = view.teams.length > 2 ? t("game.rotate") : t("game.flip");
  return (
    <section className="card" aria-label={t("game.title")}>
      <div className="card-head">
        <h3>{t("game.title")}</h3>
        <button className="btn small" onClick={p.onNew}>{t("game.new")}</button>
      </div>
      {engines && (
        <div className="stack tight">
          {p.paused ? (
            <button className="btn primary block" onClick={p.onResume} disabled={over}><Play size={16} /> {t("game.playEngines")}</button>
          ) : (
            <button className="btn block" onClick={p.onPause}><Pause size={16} /> {p.thinking ? t("game.stopPause") : t("game.pause")}</button>
          )}
          <Slider label={t("game.delay")} min={0} max={3000} step={100} value={prefs.delay} onChange={(v) => p.setPrefs({ delay: v })} format={(v) => secs(v)} />
        </div>
      )}
      <div className="game-actions">
        <button className="btn icon" data-tip={t("game.hint")} aria-label={t("game.hint")} onClick={p.onHint} disabled={over || p.view.variant.includes("duck")}><Lightbulb size={17} /></button>
        <button className="btn icon" data-tip={flipLabel} aria-label={flipLabel} onClick={() => p.setPrefs({ rot: (prefs.rot + (view.teams.length > 2 ? 1 : 2)) % 4 })}><RotateCw size={17} /></button>
        <button className="btn icon" data-tip={t("game.copyPgn")} aria-label={t("game.copyPgn")} onClick={p.onCopyPgn}><Copy size={17} /></button>
        <button className="btn icon" data-tip={t("editor.title")} aria-label={t("editor.title")} onClick={p.onEdit}><LayoutGrid size={17} /></button>
        <button className="btn icon danger" data-tip={t("game.resign")} aria-label={t("game.resign")} onClick={p.onResign} disabled={over}><Flag size={17} /></button>
      </div>
    </section>
  );
}

// ---------------- analysis ----------------

export function AnalysisCard({ catalog, view, analysis, analyzing, prefs, setPrefs, chat, decision, decisionWhy, onAnalyze, onTeach, onTeachCancel }: {
  catalog: CatalogView; view: GameView; analysis: AnalysisView | null; analyzing: boolean; prefs: Prefs;
  setPrefs: (p: Partial<Prefs>) => void; chat: string[]; decision: Decision | null; decisionWhy: Reason[]; onAnalyze: () => void;
  /** Take back the engine's last move to show it a better one (undefined = not available here). */
  onTeach?: () => void; onTeachCancel: () => void;
}) {
  const lastByEngine = view.history.length > 0 && view.cursor === view.history.length && (() => { const s = view.seats[view.history[view.history.length - 1].team]; return !!s && !s.human && !s.remote; })();
  const uciAnalysis = !!prefs.analysisEngine && [...catalog.engines, ...catalog.presets].find((e) => e.id === prefs.analysisEngine)?.backend.type === "uci";
  const engines = [...catalog.engines, ...catalog.presets].filter((e) => view.standard || e.backend.type === "internal");
  const best = analysis?.ranked[0];
  const worst = analysis && analysis.ranked.length > 1 ? analysis.ranked[analysis.ranked.length - 1] : null;
  const chip = (key: keyof Prefs, label: string) => (
    <button className="chip" aria-pressed={!!prefs[key]} onClick={() => setPrefs({ [key]: !prefs[key] } as Partial<Prefs>)}>{label}</button>
  );
  return (
    <section className="card" aria-label={t("ana.title")}>
      <div className="card-head">
        <h3>{t("ana.title")}</h3>
        <button className="btn small primary" data-tour="analyze" onClick={() => { onAnalyze(); tourSignal("analyze"); }} disabled={analyzing || view.outcome.type !== "ongoing" || view.variant.includes("duck")}>
          <Sparkles size={14} /> {analyzing ? t("ana.thinking") : t("ana.analyze")}
        </button>
      </div>
      <div className="chips" aria-label={t("ana.show")}>
        {chip("live", t("ana.live"))}{chip("showBest", t("ana.best"))}{chip("showWorst", t("ana.worst"))}{chip("showPv", t("ana.prediction"))}{chip("trail", t("ana.previous"))}
      </div>
      <div className="row ana-power">
        <label className="grow">{t("ana.power")}
          <select value={prefs.analysisPower ?? ""} onChange={(e) => setPrefs({ analysisPower: e.target.value ? Number(e.target.value) : null })}>
            {POWERS.map((p) => <option key={p ?? "max"} value={p ?? ""}>{p === null ? t("ana.powerMax") : t("ana.powerElo", { elo: p })}</option>)}
          </select>
        </label>
        <label className="grow">{t("ana.style")}
          <select value={prefs.analysisStyle} onChange={(e) => setPrefs({ analysisStyle: e.target.value })}>
            {ANALYSIS_STYLES.map((id) => { const st = catalog.styles.find((x) => x.id === id); return st ? <option key={id} value={id}>{id === "default" ? t("ana.styleNeutral") : styleLabel(st.id, st.label)}</option> : null; })}
          </select>
        </label>
        <span className="hint" tabIndex={0} data-tip={t("ana.powerHint")}>ⓘ</span>
      </div>
      {uciAnalysis && prefs.analysisStyle !== "default" && <p className="hint small">{t("ana.styleUci")}</p>}
      {analysis && best ? (
        <div className="stack tight">
          <div className="ana-line"><span className="tag good">{t("ana.best")}</span> <b>{best.san}</b> <span className="eval-num">{scoreText(best.score, analysis.mate)}</span></div>
          {analysis.why.length > 0 && <p className="small ana-why"><b>{t("ana.why")}</b> {reasonsText(analysis.why)}</p>}
          {analysis.plan?.length > 1 && <p className="small ana-why"><b>{t("ana.plan")}</b> {analysis.plan.map((r, i) => `${i + 1}) ${reasonText(r)}`).join(" · ")}</p>}
          {worst && <div className="ana-line"><span className="tag bad">{t("ana.worst")}</span> <b>{worst.san}</b> <span className="eval-num">{scoreText(worst.score, false)}</span></div>}
          <div className="ana-line pv"><span className="tag info">{t("ana.line")}</span> <span>{analysis.pv.map((m) => m.san).join(" ")}</span></div>
          <p className="hint">{t("ana.stats", { engine: analysis.engine, depth: analysis.depth, nodes: analysis.nodes.toLocaleString(), ms: analysis.millis })}</p>
        </div>
      ) : (
        <p className="hint">{t("ana.empty")}</p>
      )}
      <details className="small">
        <summary className="dim">{t("ana.engineMarking")}</summary>
        <div className="stack tight" style={{ paddingTop: "var(--sp-2)" }}>
          <label>{t("ana.engine")}
            <select value={prefs.analysisEngine ?? ""} onChange={(e) => setPrefs({ analysisEngine: e.target.value || null })}>
              <option value="">{t("engine.internalName")}</option>
              {engines.filter((e) => e.id !== "internal").map((e) => <option key={e.id} value={e.id}>{e.name}</option>)}
            </select>
          </label>
          <Slider label={t("ana.time")} min={200} max={5000} step={100} value={prefs.analysisMs} onChange={(v) => setPrefs({ analysisMs: v })} format={(v) => secs(v)} />
          <div className="chips" aria-label={t("ana.markWith")}>{chip("arrows", t("ana.arrows"))}{chip("blocks", t("ana.squares"))}{chip("chat", t("ana.chat"))}{chip("commentator", t("ana.commentator"))}</div>
          {prefs.commentator && <p className="hint small">{t("ana.commentatorHint")}</p>}
        </div>
      </details>
      {decision && decisionWhy.length > 0 && lastByEngine && view.teaching == null && (
        <p className="small ana-why"><b>{t("ana.engineWhy", { san: view.history[view.history.length - 1].san })}</b> {reasonsText(decisionWhy)}</p>
      )}
      {decision && decision.ranked.length > 0 && (
        <details className="small">
          <summary className="dim">{t("ana.lastEngine", { uci: decision.uci, engine: decision.engine })}</summary>
          <p className="dim">{decision.ranked.map((m) => `${m.uci} ${scoreText(m.score, false)}`).join(" · ")}</p>
        </details>
      )}
      {view.teaching != null ? (
        <div className="notice row" role="status">
          <span className="grow">{t("lesson.waiting", { team: teamName(view.teams[view.teaching]?.name ?? "") })}</span>
          <button className="btn small" onClick={onTeachCancel}>{t("lesson.cancel")}</button>
        </div>
      ) : onTeach && lastByEngine && view.outcome.type === "ongoing" && !view.clock && (
        <button className="btn small" onClick={onTeach} data-tip={t("lesson.tip")}>{t("lesson.teach")}</button>
      )}
      {prefs.chat && chat.length > 0 && (
        <div className="chat" aria-live="polite">{chat.map((l, i) => <p key={i}>{l}</p>)}</div>
      )}
    </section>
  );
}

// ---------------- moves ----------------

export function MovesCard({ view, onGoto, onType, classes, onExport, exporting, cinema, onCinema, preview }: {
  view: GameView; onGoto: (ply: number) => void; onType: (uci: string) => void; classes?: Map<number, MoveClass>; onExport?: (kind: "png" | "gif" | "video") => void; exporting?: string | null;
  /** Cinematic replay is running; toggles it. */ cinema?: boolean; onCinema?: () => void;
  /** A picture of the board after a ply, shown while hovering that move. */ preview?: (ply: number) => Promise<string>;
}) {
  const [text, setText] = useState("");
  const [tip, setTip] = useState<{ ply: number; url: string; x: number; y: number } | null>(null);
  const hoverTimer = useRef(0);
  const hoverOn = (ply: number, el: HTMLElement) => {
    if (!preview) return;
    window.clearTimeout(hoverTimer.current);
    // A short wait, so sweeping the mouse over the list does not draw every move.
    hoverTimer.current = window.setTimeout(() => {
      const r = el.getBoundingClientRect();
      preview(ply).then((url) => setTip({ ply, url, x: r.left, y: r.bottom }), () => undefined);
    }, 260);
  };
  const hoverOff = () => { window.clearTimeout(hoverTimer.current); setTip(null); };
  useEffect(() => () => window.clearTimeout(hoverTimer.current), []);
  // Duck Chess: a turn is two plies (the move, then the duck).
  const n = view.teams.length * (view.variant.includes("duck") ? 2 : 1);
  const rows: { num: number; plies: { i: number; san: string }[] }[] = [];
  view.history.forEach((m, i) => {
    if (i % n === 0) rows.push({ num: i / n + 1, plies: [] });
    rows[rows.length - 1].plies.push({ i, san: m.san });
  });
  function submit() {
    const s = text.trim();
    const m = view.legal.find((l) => l.uci === s || l.san === s || l.san.replace(/[+#]/g, "") === s.replace(/[+#]/g, ""));
    if (m) {
      onType(m.uci);
      setText("");
    }
  }
  const atStart = view.cursor === 0;
  const atEnd = view.cursor >= view.history.length;
  return (
    <section className="card" aria-label={t("moves.title")}>
      <div className="card-head"><h3>{t("moves.title")}</h3><span className="hint">{t("moves.plies", { n: view.history.length })}</span></div>
      {rows.length === 0 ? <p className="hint">{t("moves.none")}</p> : (
        <ol className={`moves${n > 2 ? " multi" : ""}`}>
          {rows.map((r) => (
            <li key={r.num} style={{ display: "contents" }}>
              <span className="num">{r.num}.</span>
              {r.plies.map((p) => (
                <button key={p.i} className={`mv${view.cursor === p.i + 1 ? " cur" : ""}`} onClick={() => onGoto(p.i + 1)}
                  onPointerEnter={(e) => hoverOn(p.i + 1, e.currentTarget)} onPointerLeave={hoverOff}>
                  {p.san}{view.notes?.[p.i + 1]?.nag ?? ""}{view.notes?.[p.i + 1]?.comment ? <span className="ann-dot" title={view.notes[p.i + 1].comment} aria-label={t("ann.hasComment")} /> : null}{classes?.get(p.i + 1) && classes.get(p.i + 1) !== "good" && <ClassBadge c={classes.get(p.i + 1)!} />}
                </button>
              ))}
              {Array.from({ length: n - r.plies.length }, (_, k) => <span key={`e${k}`} />)}
            </li>
          ))}
        </ol>
      )}
      {tip && <img className="mv-preview" src={tip.url} alt="" aria-hidden style={{ left: tip.x, top: tip.y + 6 }} />}
      <div className="navbar" aria-label={t("moves.navigate")}>
        <button className="btn icon small" aria-label={t("moves.first")} onClick={() => onGoto(0)} disabled={atStart}><SkipBack size={15} /></button>
        <button className="btn icon small" aria-label={t("moves.prev")} onClick={() => onGoto(Math.max(0, view.cursor - 1))} disabled={atStart}><ChevronLeft size={15} /></button>
        <button className="btn icon small" aria-label={t("moves.next")} onClick={() => onGoto(view.cursor + 1)} disabled={atEnd}><ChevronRight size={15} /></button>
        <button className="btn icon small" aria-label={t("moves.last")} onClick={() => onGoto(view.history.length)} disabled={atEnd}><SkipForward size={15} /></button>
        {onCinema && (
          <button className="btn small" aria-pressed={!!cinema} onClick={onCinema} disabled={!cinema && view.history.length === 0} title={t("cinema.hint")}>
            <Video size={14} /> {cinema ? t("cinema.stop") : t("cinema.start")}
          </button>
        )}
      </div>
      <form className="row" onSubmit={(e) => { e.preventDefault(); submit(); }}>
        <input className="grow" value={text} onChange={(e) => setText(e.target.value)} placeholder={t("moves.typePlaceholder")} aria-label={t("moves.type")} list="legal-moves" />
        <datalist id="legal-moves">{view.legal.map((l) => <option key={l.uci} value={l.san} />)}</datalist>
        <button className="btn" type="submit">{t("moves.play")}</button>
      </form>
      {view.fen && <p className="hint mono">{view.fen}</p>}
      {onExport && (
        <div className="row wrap">
          <button className="btn small" onClick={() => onExport("png")} disabled={!!exporting}><ImageDown size={14} /> {t("export.png")}</button>
          <button className="btn small" onClick={() => onExport("gif")} disabled={!!exporting || view.history.length === 0}><Film size={14} /> {t("export.gif")}</button>
          <button className="btn small" onClick={() => onExport("video")} disabled={!!exporting || view.history.length === 0} title={t("export.videoHint")}><Clapperboard size={14} /> {t("export.video")}</button>
          {exporting && <span className="hint">{exporting}</span>}
        </div>
      )}
    </section>
  );
}

// ---------------- new game (Play drawer) ----------------

function BoardPreview({ b }: { b: BoardView }) {
  const n = Math.min(Math.max(b.width, b.height), 14);
  return (
    <div className="mini-board" style={{ gridTemplateColumns: `repeat(${n}, 1fr)`, background: "var(--sq-border)" }} aria-hidden>
      {Array.from({ length: n * n }, (_, i) => {
        const x = i % n, y = Math.floor(i / n);
        const edge = y === 0 || y === n - 1 || x === 0 || x === n - 1;
        const team = y === n - 1 ? 0 : y === 0 ? 1 : x === n - 1 ? 2 : x === 0 ? 3 : -1;
        const tc = edge && team >= 0 && team < b.teams.length ? b.teams[team].color : null;
        return <div key={i} style={{ background: tc ?? ((x + y) % 2 ? "var(--sq-dark)" : "var(--sq-light)") }} />;
      })}
    </div>
  );
}

function EngineGlyph({ e }: { e: EngineSpec | null }) {
  return (
    <div style={{ display: "grid", placeItems: "center", width: "100%", height: "100%", background: e ? "var(--text)" : "var(--surface-2)", color: e ? "var(--text-inverse)" : "var(--text)" }}>
      {e ? <Bot size={30} strokeWidth={1.6} /> : <User size={30} strokeWidth={1.6} />}
    </div>
  );
}

function SeatEditor({ catalog, seat, team, color, standard, humansOnly, index, onChange, second }: {
  catalog: CatalogView; seat: Seat; team: string; color: string; standard: boolean; humansOnly: boolean; index: number; onChange: (s: Seat) => void;
  /** 2 v 2: this is the side's second player. */ second?: boolean;
}) {
  const all = humansOnly ? [] : [...catalog.engines, ...catalog.presets];
  const usable = all.filter((e) => standard || e.backend.type === "internal");
  const ladder = usable.filter((x) => x.tier && TIERS.includes(x.tier)).sort((a, b) => TIERS.indexOf(a.tier!) - TIERS.indexOf(b.tier!) || (a.elo ?? 9999) - (b.elo ?? 9999));
  const others = usable.filter((x) => !ladder.includes(x));
  const card = (x: EngineSpec) => {
    const st = catalog.styles.find((s) => s.id === x.style);
    const sub = x.tier
      ? `${t(`tier.${x.tier}`)}${x.tier === "random" ? "" : ` · ${x.elo ? t("seat.approxElo", { elo: x.elo }) : t("seat.fullStrength")}`}`
      : `${x.backend.type === "uci" ? "UCI · " : ""}${st ? styleLabel(st.id, st.label) : x.style}${x.elo ? ` · ${x.elo}` : ""}`;
    return (
      <span key={x.id} title={engineDesc(x) || undefined} style={{ display: "contents" }}>
        <Pick selected={!seat.human && e.id === x.id} title={engineName(x)} preview={<EngineGlyph e={x} />} sub={sub}
          onClick={() => pick({ human: false, engine: { ...x } })} />
      </span>
    );
  };
  const e = seat.engine ?? newSpec();
  const set = (x: Partial<EngineSpec>) => onChange({ human: false, engine: { ...e, ...x } });
  const style = catalog.styles.find((s) => s.id === e.style);
  const pick = (s: Seat) => {
    onChange(s);
    tourSignal("seat");
  };
  const tn = second ? t("team2.second", { team: teamName(team) }) : teamName(team);
  return (
    <div className="stack">
      <div className="section-title"><h3><span className="swatch" style={{ background: color }} /> {tn}</h3><span className="hint">{seat.human ? t("seat.human") : engineName(e)}</span></div>
      <div className="cards" data-tour={`seat-${index}`} role="group" aria-label={t("seat.player", { team: tn })}>
        <Pick selected={seat.human} title={t("seat.human")} sub={t("seat.youPlay")} preview={<EngineGlyph e={null} />} onClick={() => pick({ human: true, engine: null })} />
        {others.map(card)}
      </div>
      {ladder.length > 0 && (<>
        <p className="eyebrow">{t("seat.ladder")}</p>
        <div className="cards" role="group" aria-label={`${t("seat.ladder")} · ${tn}`}>{ladder.map(card)}</div>
        <p className="hint">{!seat.human && e.tier && engineDesc(e) ? `${engineName(e)}: ${engineDesc(e)} ` : ""}{t("seat.eloHint")}</p>
      </>)}
      {!seat.human && (
        <div className="stack tight">
          <p className="eyebrow">{t("seat.style")}</p>
          <div className="chips" role="group" aria-label={t("seat.styleOf", { team: tn })}>
            {catalog.styles.map((s) => (
              <button key={s.id} className="chip" aria-pressed={e.style === s.id} onClick={() => set({ style: s.id as Style })} title={styleDesc(s.id, s.description)}>{styleLabel(s.id, s.label)}</button>
            ))}
          </div>
          {style && <p className="hint">{styleDesc(style.id, style.description)}</p>}
          {e.style === "unpredictable" && <Slider label={t("seat.chaos")} min={0} max={1} step={0.05} value={e.chaos} onChange={(v) => set({ chaos: v })} format={(v) => `${Math.round(v * 100)}%`} />}
          {e.style === "endgame" && <Toggle label={t("seat.mayResign", { score: scoreText(e.resignBelowCp, false) })} checked={e.resign} onChange={(v) => set({ resign: v })} />}
          <Toggle label={t("seat.limitElo")} checked={e.elo != null} onChange={(v) => set({ elo: v ? 1500 : null })} />
          {e.elo != null && <Slider label={t("seat.elo")} min={400} max={3000} step={50} value={e.elo} onChange={(v) => set({ elo: v })} />}
          <Toggle label={t("seat.adaptive")} checked={!!e.adaptive} onChange={(v) => set({ adaptive: v, elo: v ? e.elo ?? 1200 : e.elo })} />
          {e.adaptive && <p className="hint">{t("seat.adaptiveHint")}</p>}
          <Slider label={t("seat.timePerMove")} min={50} max={10000} step={50} value={e.moveTimeMs} onChange={(v) => set({ moveTimeMs: v })} format={(v) => secs(v, 2)} />
          <Slider label={t("seat.maxDepth")} min={0} max={30} value={e.depth ?? 0} onChange={(v) => set({ depth: v || null })} format={(v) => (v ? String(v) : t("seat.auto"))} />
          <Toggle label={t("seat.useBook")} checked={e.useBook} onChange={(v) => set({ useBook: v })} />
        </div>
      )}
    </div>
  );
}

export function PlayPanel({ catalog, view, onApply, onNew, timeControl, setTimeControl }: {
  catalog: CatalogView; view: GameView; onApply: (s: Seat[]) => void; onNew: (board: string, s: Seat[]) => void;
  timeControl: TimeControl | null; setTimeControl: (tc: TimeControl | null) => void;
}) {
  const [boardId, setBoardId] = useState(view.boardId);
  const board = catalog.boards.find((b) => b.id === boardId) ?? catalog.boards[0];
  // 2 v 2: the view lists whoever has the turn first; put each side's first player back in front.
  const unswap = (ss: Seat[]) => ss.map((x, i) => (x.partner && view.partnerTurn?.[i] === 1 ? { ...x.partner, partner: { ...x, partner: null } } : x));
  const [seats, setSeats] = useState<Seat[]>(unswap(view.seats));
  useEffect(() => setSeats(unswap(view.seats)), [view.boardId, view.seats]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => setBoardId(view.boardId), [view.boardId]);
  const canPair = board.teams.length === 2 && !board.humansOnly;
  const [pairs, setPairs] = useState(() => view.seats.some((x) => !!x.partner));
  const usable = (s: Seat): Seat => (board.humansOnly ? { human: true, engine: null } : !board.standard && s.engine?.backend.type === "uci" ? { human: false, engine: newSpec() } : s);
  const fit = (n: number) => Array.from({ length: n }, (_, i) => seats[i] ?? { human: false, engine: newSpec() })
    .map((s) => ({ ...usable(s), partner: pairs && canPair ? usable(s.partner ?? { human: false, engine: newSpec() }) : null }));
  const shown = fit(board.teams.length);
  return (
    <>
      <div className="stack">
        <div className="section-title"><h3>{t("play.board")}</h3><span className="hint">{t("play.available", { n: catalog.boards.length })}</span></div>
        <div className="cards" role="group" aria-label={t("play.board")}>
          {catalog.boards.filter((b) => !b.bughouse).map((b) => (
            <Pick key={b.id} wide selected={b.id === boardId} title={boardName(b.id, b.name)} preview={<BoardPreview b={b} />}
              sub={t(b.standard ? "play.boardSub" : "play.boardSubVariant", { w: b.width, h: b.height, n: b.teams.length })} onClick={() => setBoardId(b.id)} />
          ))}
        </div>
        {board.description && <p className="hint">{boardDesc(board.id, board.description)}</p>}
        {board.humansOnly && <p className="notice">{t("notice.humansOnly")}</p>}
        {!board.humansOnly && !board.standard && <p className="notice">{t("notice.variant")}</p>}
      </div>
      <div className="stack">
        <div className="section-title"><h3>{t("clock.title")}</h3></div>
        <TimeControlPicker value={timeControl} onChange={setTimeControl} twoTeams={board.teams.length === 2} />
      </div>
      {canPair && (
        <div className="stack">
          <Toggle label={t("team2.toggle")} checked={pairs} onChange={setPairs} />
          <p className="hint">{t("team2.hint")}</p>
        </div>
      )}
      {shown.map((s, i) => (
        <div key={`${board.id}-${i}`} className="stack">
          <SeatEditor index={i} catalog={catalog} seat={s} team={board.teams[i].name} color={board.teams[i].color} standard={board.standard} humansOnly={!!board.humansOnly}
            onChange={(ns) => setSeats(shown.map((x, j) => (j === i ? { ...ns, partner: x.partner } : x)))} />
          {s.partner && (
            <SeatEditor second index={i + 10} catalog={catalog} seat={s.partner} team={board.teams[i].name} color={board.teams[i].color} standard={board.standard} humansOnly={!!board.humansOnly}
              onChange={(ns) => setSeats(shown.map((x, j) => (j === i ? { ...x, partner: ns } : x)))} />
          )}
        </div>
      ))}
      <div className="row drawer-foot">
        <button className="btn primary grow" onClick={() => onNew(board.id, shown)}>{t("play.start")}</button>
        {board.id === view.boardId && <button className="btn" onClick={() => onApply(shown)}>{t("play.apply")}</button>}
      </div>
    </>
  );
}
