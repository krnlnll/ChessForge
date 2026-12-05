// Engine Lab matches: an SPRT test between two configurations (or against an
// installed UCI engine as an anchor), and a round-robin league. Games run in the
// Lab queue in the background; results land in the Lab history.
import { useEffect, useState } from "react";
import { Flag, Play, Plus, Swords, Trash2, Trophy } from "lucide-react";
import { api, type BookPlan, type Contender, type EngineSpec, type JobView, type LabView, type LeagueResult, type MatchSettings, type SprtResult } from "./api";
import { t } from "./i18n";
import { BookPlanPicker, choiceFrom, ConfigPicker, defaultMatch, defaultPlan, JobList, num, signed, WorkersNote, useBooks, useJobs, useProfiles, type ConfigChoice } from "./labkit";

const contender = (c: ConfigChoice, ownBook: boolean, plan: BookPlan | null): Contender => ({ name: c.name, features: c.features, book: ownBook ? plan ?? c.book : c.book });

function MatchSettingsForm({ s, onChange, books, onError, gamesLabel, cores }: { cores: number; s: MatchSettings; onChange: (s: MatchSettings) => void; books: import("./api").BookInfo[]; onError: (e: unknown) => void; gamesLabel: string }) {
  const n = (k: keyof MatchSettings, min: number, max: number) => (e: React.ChangeEvent<HTMLInputElement>) => onChange({ ...s, [k]: Math.min(max, Math.max(min, Number(e.target.value) || min)) });
  return (
    <div className="stack tight">
      <div className="row wrap">
        <label className="lab-margin"><span>{t("lab.match.ms")}</span><input type="number" min={10} max={5000} step={10} value={s.ms} onChange={n("ms", 10, 5000)} /></label>
        <label className="lab-margin" title={t("lab.match.nodesHint")}><span>{t("lab.match.nodes")}</span><input type="number" min={0} max={10000000} step={1000} value={s.nodes ?? 0} onChange={n("nodes", 0, 10000000)} /></label>
        <label className="lab-margin"><span>{gamesLabel}</span><input type="number" min={2} max={4000} step={2} value={s.maxGames} onChange={n("maxGames", 2, 4000)} /></label>
        <label className="lab-margin"><span>{t("lab.match.workers")}</span><input type="number" min={0} max={100} value={s.workers} onChange={n("workers", 0, 100)} /></label>
      </div>
      <WorkersNote workers={s.workers} cores={cores} />
      <BookPlanPicker label={t("lab.match.openings")} value={s.openings} onChange={(openings) => onChange({ ...s, openings })} books={books} onError={onError} />
      <p className="hint small">{t("lab.match.openingsHint")}</p>
    </div>
  );
}

export function MatchesView({ lab, onError }: { lab: LabView; onError: (e: unknown) => void }) {
  const jobs = useJobs();
  const [books] = useBooks(onError);
  const [profiles] = useProfiles(onError);
  const [a, setA] = useState<ConfigChoice>(() => choiceFrom("current", lab, []));
  const [b, setB] = useState<ConfigChoice>(() => choiceFrom("defaults", lab, []));
  const [aBook, setABook] = useState<BookPlan | null>(null);
  const [bBook, setBBook] = useState<BookPlan | null>(null);
  const [s, setS] = useState<MatchSettings>(defaultMatch);
  const [anchor, setAnchor] = useState<string>("");
  const [anchorElo, setAnchorElo] = useState<number | null>(null);
  const [uci, setUci] = useState<EngineSpec[]>([]);
  useEffect(() => { api.catalog().then((c) => setUci(c.engines.filter((e) => e.backend.type === "uci"))).catch(() => undefined); }, []);

  const start = async () => {
    try {
      const ca = contender(a, !!aBook, aBook);
      const cb: Contender = anchor ? { name: uci.find((e) => e.id === anchor)?.name ?? "UCI", features: lab.defaults, book: bBook, anchor, anchorElo } : contender(b, !!bBook, bBook);
      await api.labSprt(ca, cb, s);
    } catch (e) { onError(e); }
  };
  return (
    <div className="lab-note wide">
      <h2><Swords size={18} /> {t("lab.v.matches")}</h2>
      <p className="small">{t("lab.match.hint")}</p>
      <div className="lab-two">
        <div className="stack tight">
          <ConfigPicker label={t("lab.match.candidate")} value={a} onChange={setA} lab={lab} profiles={profiles} />
          <OwnBook value={aBook} onChange={setABook} books={books} onError={onError} />
        </div>
        <div className="stack tight">
          <label className="lab-check"><input type="checkbox" checked={!!anchor} disabled={!uci.length} onChange={(e) => setAnchor(e.target.checked ? uci[0]?.id ?? "" : "")} /> {t("lab.match.useAnchor")}</label>
          {!uci.length && <p className="hint small">{t("lab.match.noAnchor")}</p>}
          {anchor ? (
            <fieldset className="lab-config">
              <legend>{t("lab.match.anchor")}</legend>
              <select aria-label={t("lab.match.anchor")} value={anchor} onChange={(e) => setAnchor(e.target.value)}>{uci.map((e) => <option key={e.id} value={e.id}>{e.name}</option>)}</select>
              <label className="lab-margin"><span>{t("lab.match.anchorElo")}</span>
                <input type="number" min={0} max={3500} step={50} placeholder={t("lab.match.full")} value={anchorElo ?? ""} onChange={(e) => setAnchorElo(e.target.value ? Number(e.target.value) : null)} />
              </label>
              <p className="hint small">{t("lab.match.anchorHint")}</p>
            </fieldset>
          ) : (
            <>
              <ConfigPicker label={t("lab.match.reference")} value={b} onChange={setB} lab={lab} profiles={profiles} />
              <OwnBook value={bBook} onChange={setBBook} books={books} onError={onError} />
            </>
          )}
        </div>
      </div>
      <MatchSettingsForm s={s} onChange={setS} books={books} onError={onError} gamesLabel={t("lab.match.maxGames")} cores={lab.cores} />
      <div className="row wrap">
        <label className="lab-margin"><span>{t("lab.match.elo0")}</span><input type="number" min={-200} max={200} value={s.elo0} onChange={(e) => setS({ ...s, elo0: Number(e.target.value) || 0 })} /></label>
        <label className="lab-margin"><span>{t("lab.match.elo1")}</span><input type="number" min={-199} max={400} value={s.elo1} onChange={(e) => setS({ ...s, elo1: Number(e.target.value) || 0 })} /></label>
        <button className="btn primary" onClick={start}><Play size={15} /> {t("lab.match.start")}</button>
      </div>
      <p className="hint small">{t("lab.match.sprtHint")}</p>
      <JobList jobs={jobs} kinds={["sprt", "anchor"]} onError={onError} render={(j) => <SprtCard r={j.result as SprtResult} />} />
    </div>
  );
}

function OwnBook({ value, onChange, books, onError }: { value: BookPlan | null; onChange: (p: BookPlan | null) => void; books: import("./api").BookInfo[]; onError: (e: unknown) => void }) {
  return (
    <>
      <label className="lab-check"><input type="checkbox" checked={!!value} onChange={(e) => onChange(e.target.checked ? { ...defaultPlan(), maxPlies: 16 } : null)} /> {t("lab.match.ownBook")}</label>
      {value && <BookPlanPicker label={t("lab.match.ownBookLabel")} value={value} onChange={onChange} books={books} onError={onError} />}
    </>
  );
}

/** The SPRT's state: score, Elo, the log-likelihood ratio between its two bounds, and its path. */
export function SprtCard({ r }: { r: SprtResult }) {
  if (!r || !r.wdl) return null;
  const games = r.wdl.w + r.wdl.d + r.wdl.l;
  const pos = (v: number) => Math.max(0, Math.min(100, ((v - r.lower) / (r.upper - r.lower)) * 100));
  const W = 420, H = 110;
  const pts = r.curve.map(([g, llr]) => `${(g / Math.max(1, r.maxGames)) * W},${H / 2 - (llr / r.upper) * (H / 2 - 6)}`).join(" ");
  const anchorLine = r.anchor && r.anchorElo ? t("lab.match.anchorEstimate", { elo: Math.round(r.anchorElo - r.elo) }) : null;
  return (
    <div className="lab-sprt">
      <div className="lab-verdict">
        <div><p className="eyebrow">{t("lab.match.score")}</p><p className="lab-big mono">+{r.wdl.w} ={r.wdl.d} −{r.wdl.l}</p><p className="hint small">{t("lab.match.games", { n: games })}</p></div>
        <div><p className="eyebrow">{t("lab.match.elo")}</p><p className="lab-big mono">{signed(r.elo)} <span>± {Math.round(r.eloError)}</span></p></div>
        <div><p className="eyebrow">{t("lab.match.verdict")}</p><p className={`lab-big v-${r.verdict}`}>{t(`lab.match.v.${r.verdict}`)}</p></div>
      </div>
      <p className="small">{t(`lab.match.read.${r.verdict}`, { a: r.a, b: r.b, elo0: r.elo0, elo1: r.elo1 })}</p>
      {anchorLine && <p className="small">{anchorLine}</p>}
      {r.penta && r.penta.some((n) => n > 0) && <p className="small mono" title={t("lab.match.pentaHint")}>{t("lab.match.penta", { p: r.penta.join(" · "), err: Math.round(r.pentaError ?? 0) })}</p>}
      <div className="lab-llr" aria-label={t("lab.match.llrAria", { llr: r.llr.toFixed(2), lo: r.lower.toFixed(2), hi: r.upper.toFixed(2) })} role="img">
        <span className="lo">H0 {r.lower.toFixed(2)}</span>
        <span className="track"><span className="mark" style={{ left: `${pos(r.llr)}%` }} /></span>
        <span className="hi">H1 {r.upper.toFixed(2)}</span>
      </div>
      {r.curve.length > 1 && (
        <svg className="lab-curve" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("lab.match.curveAria")}>
          <line x1={0} x2={W} y1={6} y2={6} className="lab-bound" />
          <line x1={0} x2={W} y1={H - 6} y2={H - 6} className="lab-bound" />
          <line x1={0} x2={W} y1={H / 2} y2={H / 2} className="lab-zero" />
          <polyline points={pts} className="lab-line" />
        </svg>
      )}
    </div>
  );
}

export function LeagueView({ lab, onError }: { lab: LabView; onError: (e: unknown) => void }) {
  const jobs = useJobs();
  const [books] = useBooks(onError);
  const [profiles] = useProfiles(onError);
  const [players, setPlayers] = useState<ConfigChoice[]>(() => [choiceFrom("current", lab, []), choiceFrom("defaults", lab, []), choiceFrom("classic", lab, [])]);
  const [s, setS] = useState<MatchSettings>({ ...defaultMatch(), ms: 40 });
  const [pairs, setPairs] = useState(10);
  const start = async () => {
    try {
      // Same names would be confusing in the table: number repeats.
      const seen = new Map<string, number>();
      const list = players.map((p) => {
        const k = (seen.get(p.name) ?? 0) + 1;
        seen.set(p.name, k);
        return contender({ ...p, name: k > 1 ? `${p.name} ${k}` : p.name }, false, null);
      });
      await api.labLeague(list, s, pairs);
    } catch (e) { onError(e); }
  };
  return (
    <div className="lab-note wide">
      <h2><Trophy size={18} /> {t("lab.v.league")}</h2>
      <p className="small">{t("lab.league.hint")}</p>
      <div className="lab-league-players">
        {players.map((p, i) => (
          <div key={i} className="row">
            <div className="grow"><ConfigPicker label={t("lab.league.player", { n: i + 1 })} value={p} onChange={(c) => setPlayers(players.map((x, j) => (j === i ? c : x)))} lab={lab} profiles={profiles} /></div>
            <button className="btn icon small ghost" disabled={players.length <= 3} aria-label={t("lab.league.remove")} title={t("lab.league.remove")} onClick={() => setPlayers(players.filter((_, j) => j !== i))}><Trash2 size={14} /></button>
          </div>
        ))}
        <button className="btn small" disabled={players.length >= 8} onClick={() => setPlayers([...players, choiceFrom("defaults", lab, profiles)])}><Plus size={14} /> {t("lab.league.add")}</button>
      </div>
      <MatchSettingsForm s={s} onChange={setS} books={books} onError={onError} gamesLabel={t("lab.match.maxGames")} cores={lab.cores} />
      <div className="row wrap">
        <label className="lab-margin"><span>{t("lab.league.pairs")}</span><input type="number" min={1} max={200} value={pairs} onChange={(e) => setPairs(Math.min(200, Math.max(1, Number(e.target.value) || 1)))} /></label>
        <span className="hint small">{t("lab.league.total", { n: (players.length * (players.length - 1)) / 2 * pairs * 2 })}</span>
        <button className="btn primary" onClick={start}><Flag size={15} /> {t("lab.league.start")}</button>
      </div>
      <JobList jobs={jobs} kinds={["league"]} onError={onError} render={(j: JobView) => <LeagueTable r={j.result as LeagueResult} />} />
    </div>
  );
}

export function LeagueTable({ r }: { r: LeagueResult }) {
  if (!r || !r.players) return null;
  const order = r.players.map((p, i) => ({ ...p, i })).sort((x, y) => y.elo - x.elo);
  return (
    <div className="lab-scroll">
      <table className="lab-bench">
        <thead><tr><th>#</th><th>{t("lab.league.name")}</th><th>{t("lab.match.elo")}</th><th>{t("lab.league.points")}</th>{order.map((p) => <th key={p.i} title={p.name}>{p.i + 1}</th>)}</tr></thead>
        <tbody>
          {order.map((p, rank) => (
            <tr key={p.i}>
              <td className="mono">{rank + 1}</td>
              <th>{p.i + 1}. {p.name}</th>
              <td className="mono">{signed(p.elo)} ± {Math.round(p.eloError)}</td>
              <td className="mono">{p.points}/{num(p.games)}</td>
              {order.map((q) => <td key={q.i} className="mono">{p.i === q.i ? "—" : r.games[p.i][q.i] ? `${r.score[p.i][q.i]}/${r.games[p.i][q.i]}` : "·"}</td>)}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
