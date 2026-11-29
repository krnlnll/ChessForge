// Competition views: Elo leaderboard, style duel setup, per-entrant comparison
// and the live tournament card. Ratings and results come from the core.
import { useEffect, useState } from "react";
import { Eye, Swords, Trophy, X } from "lucide-react";
import { api, type CatalogView, type EngineSpec, type RatingRow, type Style, type TournamentState } from "./api";
import { engineName, styleLabel, t } from "./i18n";
import { GodTourney } from "./god";
import { Slider } from "./ui";

function Spark({ values }: { values: number[] }) {
  if (values.length < 2) return <span className="hint">—</span>;
  const W = 90, H = 22;
  const min = Math.min(...values), max = Math.max(...values);
  const span = Math.max(1, max - min);
  const d = values.map((v, i) => `${i ? "L" : "M"}${((i / (values.length - 1)) * W).toFixed(1)} ${(H - ((v - min) / span) * H).toFixed(1)}`).join(" ");
  return <svg className="spark" viewBox={`0 0 ${W} ${H}`} width={W} height={H} aria-hidden><path d={d} /></svg>;
}

export function Leaderboard({ refreshKey, onError }: { refreshKey: unknown; onError: (e: unknown) => void }) {
  const [rows, setRows] = useState<RatingRow[] | null>(null);
  useEffect(() => { api.leaderboard().then(setRows).catch(onError); }, [refreshKey, onError]);
  return (
    <div className="stack">
      <div className="section-title"><h3><Trophy size={16} /> {t("elo.title")}</h3><span className="hint">{t("elo.count", { n: rows?.length ?? 0 })}</span></div>
      {rows && rows.length > 0 ? (
        <table className="tbl">
          <thead><tr><th>#</th><th>{t("trn.engine")}</th><th>{t("elo.rating")}</th><th>{t("elo.games")}</th><th>{t("elo.trend")}</th></tr></thead>
          <tbody>{rows.map((r, i) => (
            <tr key={r.name}><td>{i + 1}</td><td>{r.name}</td><td><b>{r.rating}</b></td><td>{r.games}</td><td><Spark values={r.history} /></td></tr>
          ))}</tbody>
        </table>
      ) : <p className="hint">{t("elo.empty")}</p>}
      <p className="hint">{t("elo.honest")}</p>
    </div>
  );
}

/** Build style-duel entrants: one engine, several personalities. */
export function StyleDuel({ catalog, onStart, disabled }: { catalog: CatalogView; onStart: (entrants: EngineSpec[], name: string) => void; disabled: boolean }) {
  const all = [...catalog.engines, ...catalog.presets];
  const [engineId, setEngineId] = useState(all[0]?.id ?? "internal");
  const [styles, setStyles] = useState<Style[]>(["aggressive", "positional", "romantic"]);
  const base = all.find((e) => e.id === engineId) ?? all[0];
  const label = (id: string) => {
    const s = catalog.styles.find((x) => x.id === id);
    return s ? styleLabel(s.id, s.label) : id;
  };
  return (
    <div className="stack">
      <div className="section-title"><h3><Swords size={16} /> {t("duel.title")}</h3></div>
      <p className="hint">{t("duel.hint")}</p>
      <label>{t("trn.engine")}
        <select value={engineId} onChange={(e) => setEngineId(e.target.value)}>
          {all.map((e) => <option key={e.id} value={e.id}>{engineName(e)}</option>)}
        </select>
      </label>
      <div className="chips" role="group" aria-label={t("duel.styles")}>
        {catalog.styles.filter((s) => s.id !== "endgame").map((s) => (
          <button key={s.id} className="chip" aria-pressed={styles.includes(s.id)}
            onClick={() => setStyles(styles.includes(s.id) ? styles.filter((x) => x !== s.id) : [...styles, s.id])}>{styleLabel(s.id, s.label)}</button>
        ))}
      </div>
      <button className="btn primary" disabled={disabled || styles.length < 2 || !base} onClick={() => {
        const entrants = styles.map((st, i) => ({ ...base, id: `${base.id}-${st}-${i}`, name: `${engineName(base)} · ${label(st)}`, style: st }));
        onStart(entrants, t("duel.name", { engine: engineName(base) }));
      }}>{t("duel.start", { n: styles.length })}</button>
    </div>
  );
}

/** Per-entrant comparison: score, decisive games, average length (from results). */
export function Comparison({ st }: { st: TournamentState }) {
  if (!st.games.length) return null;
  const rows = st.standings.map((s) => {
    const mine = st.games.filter((g) => g.white === s.name || g.black === s.name);
    const decisive = mine.filter((g) => g.result !== "1/2-1/2").length;
    const avg = mine.length ? Math.round(mine.reduce((a, g) => a + g.plies, 0) / mine.length) : 0;
    const pct = s.played ? Math.round(((s.wins + s.draws / 2) / s.played) * 100) : 0;
    return { name: s.name, pct, decisive: mine.length ? Math.round((decisive / mine.length) * 100) : 0, avg, wdl: `${s.wins}/${s.draws}/${s.losses}` };
  });
  return (
    <details open>
      <summary>{t("duel.compare")}</summary>
      <table className="tbl">
        <thead><tr><th>{t("trn.engine")}</th><th>{t("db.score")}</th><th>{t("db.wdl")}</th><th>{t("duel.decisive")}</th><th>{t("duel.avgPlies")}</th></tr></thead>
        <tbody>{rows.map((r) => <tr key={r.name}><td>{r.name}</td><td>{r.pct}%</td><td>{r.wdl}</td><td>{r.decisive}%</td><td>{r.avg}</td></tr>)}</tbody>
      </table>
    </details>
  );
}

export function SwissRounds({ value, onChange, entrants }: { value: number; onChange: (v: number) => void; entrants: number }) {
  return <Slider label={t("trn.rounds")} min={1} max={Math.max(1, entrants - 1)} value={Math.min(value, Math.max(1, entrants - 1))} onChange={onChange} />;
}

export interface LiveGame { round: string; white: string; black: string; view: import("./api").GameView; banter: import("./api").RtLine[] }

export function LiveCard({ live, st, admin, round, onUnlock, onError, onExit }: {
  live: LiveGame | null; st: TournamentState | null; admin: boolean; round: string | null; onUnlock: () => void; onError: (e: unknown) => void; onExit: () => void;
}) {
  return (
    <section className="card learn-card" aria-live="polite">
      <div className="card-head">
        <h3><Eye size={16} /> {t("live.title")}</h3>
        <button className="btn icon small ghost" aria-label={t("live.exit")} onClick={onExit}><X size={16} /></button>
      </div>
      {live ? <p><b>{live.white}</b> – <b>{live.black}</b> <span className="dim">· {live.round} · {t("moves.plies", { n: live.view.history.length })}</span></p>
        : <p className="hint">{st?.running ? t("live.waiting") : t("live.notRunning")}</p>}
      {st && st.standings.length > 0 && (
        <table className="tbl">
          <thead><tr><th>{t("trn.engine")}</th><th>{t("trn.colP")}</th><th>{t("trn.colPts")}</th></tr></thead>
          <tbody>{[...st.standings].sort((a, b) => b.points - a.points).map((s) => <tr key={s.name}><td>{s.name}</td><td>{s.played}</td><td>{s.points}</td></tr>)}</tbody>
        </table>
      )}
      {st && <p className="hint">{st.running ? t("trn.running", { done: st.games.length, total: st.totalGames }) : st.winner ? t("trn.winner", { name: st.winner }) : ""}</p>}
      {st?.running && <GodTourney admin={admin} round={round} view={live?.view ?? null} onUnlock={onUnlock} onError={onError} />}
    </section>
  );
}
