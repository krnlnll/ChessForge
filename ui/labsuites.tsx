// Engine Lab test batteries: EPD suites you load (solved at several think times),
// positions from your games where two configurations disagree, and the moves in
// your games after which the evaluation fell.
import { useEffect, useState } from "react";
import { FileUp, Play, Save, Trash2 } from "lucide-react";
import { api, type JobView, type LabProfile, type LabView, type Suite } from "./api";
import { choiceFrom, ConfigPicker, FenBoard, JobList, num, signed, useJobs, type ConfigChoice } from "./labkit";
import { t } from "./i18n";

const TIMES = [100, 300, 1000, 3000];
const ms = (x: number) => (x >= 1000 ? `${x / 1000} s` : `${x} ms`);
const cp = (x: number | null | undefined) => (x == null ? "—" : signed(x / 100, 2));

interface EpdRow { id: string; fen: string; bm: string[]; am: string[]; found: ([string, boolean] | null)[] }
export interface EpdResult { total: number; times: { ms: number; solved: number; tried: number }[]; positions: EpdRow[] }
interface Disagreement { game: string; move: string; fen: string; a: string; aScore: number; b: string; bScore: number; referee: string; refereeScore: number | null }
interface DisagreeResult { found: Disagreement[]; checked: number; of: number; depth: number }
interface Fall { game: string; ply: number; fen: string; played: string; before: number; after: number; better: string; betterScore: number | null }
interface FallResult { found: Fall[]; games: number; of: number; drop: number }

export function EpdCard({ r }: { r: EpdResult }) {
  const [all, setAll] = useState(false);
  const rows = all ? r.positions : r.positions.filter((p) => p.found.some((f) => f && !f[1]));
  return (
    <div className="stack tight">
      <table className="lab-bench">
        <thead><tr><th>{t("lab.epd.time")}</th><th>{t("lab.epd.solved")}</th></tr></thead>
        <tbody>
          {r.times.map((x) => (
            <tr key={x.ms}>
              <th className="mono">{ms(x.ms)}</th>
              <td><span className="lab-bar" style={{ width: `${(x.solved / Math.max(1, r.total)) * 100}%` }} /> <span className="mono">{x.solved} / {r.total}</span>{x.tried < r.total && <span className="dim small"> · {t("lab.epd.tried", { n: x.tried })}</span>}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <label className="lab-check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} /> {t("lab.epd.showAll")}</label>
      {rows.length > 0 && (
        <div className="lab-scroll">
          <table className="lab-bench">
            <thead><tr><th>{t("lab.epd.id")}</th><th>{t("lab.epd.want")}</th>{r.times.map((x) => <th key={x.ms} className="mono">{ms(x.ms)}</th>)}</tr></thead>
            <tbody>
              {rows.slice(0, 300).map((p, i) => (
                <tr key={i}>
                  <th className="small">{p.id || `#${i + 1}`}</th>
                  <td className="mono small">{p.bm.length ? p.bm.join(" ") : `≠ ${p.am.join(" ")}`}</td>
                  {p.found.map((f, k) => <td key={k} className={`mono small ${f ? (f[1] ? "ok" : "bad") : "dim"}`}>{f ? f[0] : "…"}</td>)}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function EpdSuites({ lab, profiles, jobs, onError }: { lab: LabView; profiles: LabProfile[]; jobs: JobView[]; onError: (e: unknown) => void }) {
  const [suites, setSuites] = useState<Suite[]>([]);
  const [text, setText] = useState("");
  const [name, setName] = useState("");
  const [check, setCheck] = useState<{ positions: number; problems: string[] } | null>(null);
  const [times, setTimes] = useState<number[]>([100, 1000]);
  const [cfg, setCfg] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const load = () => { api.labSuites().then(setSuites).catch(onError); };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps

  const verify = async (epd: string) => {
    try { setCheck(await api.labEpdCheck(epd)); } catch (e) { onError(e); }
  };
  const fromFile = async (f: File | undefined) => {
    if (!f) return;
    if (f.size > 4 * 1024 * 1024) { onError(t("lab.epd.tooBig")); return; }
    const s = await f.text();
    setText(s);
    if (!name) setName(f.name.replace(/\.[^.]+$/, ""));
    void verify(s);
  };
  const run = (suite: string | null, epd: string | null) => api.labEpdRun(suite, epd, cfg.features, times).catch(onError);
  return (
    <section className="lab-section">
      <h3>{t("lab.epd.title")}</h3>
      <p className="small">{t("lab.epd.intro")}</p>
      <div className="row wrap">
        <ConfigPicker label={t("lab.cfg.config")} value={cfg} onChange={setCfg} lab={lab} profiles={profiles} />
        <fieldset className="lab-config">
          <legend>{t("lab.epd.times")}</legend>
          <div className="chips">
            {TIMES.map((x) => <button key={x} className="chip" aria-pressed={times.includes(x)} onClick={() => setTimes((v) => (v.includes(x) ? (v.length > 1 ? v.filter((y) => y !== x) : v) : [...v, x].sort((a, b) => a - b)))}>{ms(x)}</button>)}
          </div>
        </fieldset>
      </div>
      {suites.length > 0 && (
        <table className="lab-bench">
          <tbody>
            {suites.map((s) => (
              <tr key={s.id}>
                <th>{s.name}</th>
                <td className="dim small">{t("lab.epd.count", { n: s.epd.split("\n").filter((l) => l.trim()).length })}</td>
                <td className="row">
                  <button className="btn small primary" onClick={() => run(s.id, null)}><Play size={13} /> {t("lab.epd.run")}</button>
                  <button className="btn icon small ghost" aria-label={t("lab.epd.delete", { name: s.name })} title={t("lab.epd.delete", { name: s.name })} onClick={() => api.labSuiteDelete(s.id).then(load, onError)}><Trash2 size={13} /></button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <label className="field"><span>{t("lab.epd.paste")}</span>
        <textarea className="mono" rows={5} value={text} onChange={(e) => { setText(e.target.value); setCheck(null); }} placeholder={'6k1/5ppp/8/8/8/8/8/R5K1 w - - bm Ra8#; id "back rank";'} spellCheck={false} />
      </label>
      <div className="row wrap">
        <label className="btn small"><FileUp size={13} /> {t("lab.epd.file")}<input type="file" accept=".epd,.txt" hidden onChange={(e) => void fromFile(e.target.files?.[0])} /></label>
        <button className="btn small" disabled={!text.trim()} onClick={() => verify(text)}>{t("lab.epd.check")}</button>
        <button className="btn small primary" disabled={!text.trim()} onClick={() => run(null, text)}><Play size={13} /> {t("lab.epd.runPasted")}</button>
        <input value={name} onChange={(e) => setName(e.target.value)} placeholder={t("lab.epd.name")} aria-label={t("lab.epd.name")} maxLength={60} />
        <button className="btn small" disabled={!text.trim() || !name.trim()} onClick={() => api.labSuiteSave({ id: "", name: name.trim(), epd: text }).then(() => { load(); setText(""); setName(""); setCheck(null); }, onError)}><Save size={13} /> {t("lab.epd.save")}</button>
      </div>
      {check && (
        <p className={`small ${check.problems.length ? "" : "ok"}`}>
          {t("lab.epd.checked", { n: check.positions, bad: check.problems.length })}
          {check.problems.length > 0 && <span className="dim"> · {check.problems.slice(0, 3).join(" · ")}</span>}
        </p>
      )}
      <p className="hint small">{t("lab.epd.hint")}</p>
      <JobList jobs={jobs} kinds={["epd"]} onError={onError} render={(j) => <EpdCard r={j.result as EpdResult} />} />
    </section>
  );
}

function Disagree({ lab, profiles, jobs, art, onError, onSaved }: { lab: LabView; profiles: LabProfile[]; jobs: JobView[]; art: (id: string) => string | null; onError: (e: unknown) => void; onSaved: () => void }) {
  const [a, setA] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const [b, setB] = useState<ConfigChoice>(() => choiceFrom("classic", lab, profiles));
  const [depth, setDepth] = useState(6);
  const [games, setGames] = useState(20);
  const [pick, setPick] = useState<Disagreement | null>(null);
  return (
    <section className="lab-section">
      <h3>{t("lab.dis.title")}</h3>
      <p className="small">{t("lab.dis.intro")}</p>
      <div className="row wrap">
        <ConfigPicker label={t("lab.dis.a")} value={a} onChange={setA} lab={lab} profiles={profiles} />
        <ConfigPicker label={t("lab.dis.b")} value={b} onChange={setB} lab={lab} profiles={profiles} />
      </div>
      <div className="row wrap">
        <label className="lab-margin"><span>{t("lab.bench.depth")}</span><input type="number" min={3} max={9} value={depth} onChange={(e) => setDepth(Math.min(9, Math.max(3, Number(e.target.value) || 3)))} /></label>
        <label className="lab-margin"><span>{t("lab.dis.games")}</span><input type="number" min={1} max={200} value={games} onChange={(e) => setGames(Math.min(200, Math.max(1, Number(e.target.value) || 1)))} /></label>
        <button className="btn small primary" onClick={() => api.labDisagree(a.features, b.features, depth, games, 60).catch(onError)}><Play size={13} /> {t("lab.dis.run")}</button>
      </div>
      <JobList jobs={jobs} kinds={["disagree"]} onError={onError} render={(j) => {
        const r = j.result as DisagreeResult;
        return (
          <div className="stack tight">
            <p className="small">{t("lab.dis.summary", { found: r.found.length, checked: r.checked, of: r.of, d: r.depth })}</p>
            {r.found.length > 0 && (
              <div className="lab-two">
                <div className="lab-scroll">
                  <table className="lab-bench">
                    <thead><tr><th>{t("lab.dis.where")}</th><th>{t("lab.dis.a")}</th><th>{t("lab.dis.b")}</th><th>{t("lab.dis.referee")}</th></tr></thead>
                    <tbody>
                      {r.found.map((f, i) => (
                        <tr key={i} className={pick === f ? "on" : ""} onClick={() => setPick(f)} tabIndex={0} onKeyDown={(e) => { if (e.key === "Enter") setPick(f); }}>
                          <th className="small">{f.game} · {f.move}</th>
                          <td className={`mono small ${f.a === f.referee ? "ok" : ""}`}>{f.a} {cp(f.aScore)}</td>
                          <td className={`mono small ${f.b === f.referee ? "ok" : ""}`}>{f.b} {cp(f.bScore)}</td>
                          <td className="mono small">{f.referee} {cp(f.refereeScore)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
                {pick && <FenBoard fen={pick.fen} art={art} size={220} label={`${pick.game} · ${pick.move}`} />}
              </div>
            )}
            {j.state === "done" && r.found.length > 0 && (
              <button className="btn small" onClick={() => api.labSuiteFromFound(t("lab.dis.suiteName", { n: r.found.length }), r.found).then(onSaved, onError)}><Save size={13} /> {t("lab.dis.save")}</button>
            )}
          </div>
        );
      }} />
    </section>
  );
}

function Falls({ lab, profiles, jobs, art, onError }: { lab: LabView; profiles: LabProfile[]; jobs: JobView[]; art: (id: string) => string | null; onError: (e: unknown) => void }) {
  const [cfg, setCfg] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const [games, setGames] = useState(10);
  const [drop, setDrop] = useState(200);
  const [recheck, setRecheck] = useState(1000);
  const [pick, setPick] = useState<Fall | null>(null);
  return (
    <section className="lab-section">
      <h3>{t("lab.fall.title")}</h3>
      <p className="small">{t("lab.fall.intro")}</p>
      <div className="row wrap">
        <ConfigPicker label={t("lab.fall.config")} value={cfg} onChange={setCfg} lab={lab} profiles={profiles} />
        <label className="lab-margin"><span>{t("lab.dis.games")}</span><input type="number" min={1} max={200} value={games} onChange={(e) => setGames(Math.min(200, Math.max(1, Number(e.target.value) || 1)))} /></label>
        <label className="lab-margin"><span>{t("lab.fall.drop")}</span><input type="number" min={80} max={2000} step={20} value={drop} onChange={(e) => setDrop(Math.min(2000, Math.max(80, Number(e.target.value) || 80)))} /></label>
        <div className="chips" role="radiogroup" aria-label={t("lab.fall.recheck")}>
          {[300, 1000, 3000].map((x) => <button key={x} className="chip" role="radio" aria-checked={recheck === x} onClick={() => setRecheck(x)}>{ms(x)}</button>)}
        </div>
        <button className="btn small primary" onClick={() => api.labBlunders(cfg.features, games, drop, recheck).catch(onError)}><Play size={13} /> {t("lab.fall.run")}</button>
      </div>
      <JobList jobs={jobs} kinds={["blunders"]} onError={onError} render={(j) => {
        const r = j.result as FallResult;
        return (
          <div className="stack tight">
            <p className="small">{t("lab.fall.summary", { n: r.found.length, games: r.games, of: r.of, drop: r.drop })}</p>
            {r.found.length > 0 && (
              <div className="lab-two">
                <div className="lab-scroll">
                  <table className="lab-bench">
                    <thead><tr><th>{t("lab.dis.where")}</th><th>{t("lab.fall.played")}</th><th>{t("lab.fall.fell")}</th><th>{t("lab.fall.better")}</th></tr></thead>
                    <tbody>
                      {r.found.map((f, i) => (
                        <tr key={i} className={pick === f ? "on" : ""} onClick={() => setPick(f)} tabIndex={0} onKeyDown={(e) => { if (e.key === "Enter") setPick(f); }}>
                          <th className="small">{f.game} · {Math.ceil(f.ply / 2)}{f.ply % 2 ? "." : "…"}</th>
                          <td className="mono small bad">{f.played}</td>
                          <td className="mono small">{cp(f.before)} → {cp(f.after)}</td>
                          <td className="mono small ok">{f.better} {cp(f.betterScore)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
                {pick && <FenBoard fen={pick.fen} art={art} size={220} label={`${pick.game} · ${pick.played}`} />}
              </div>
            )}
          </div>
        );
      }} />
      <p className="hint small">{t("lab.fall.hint")}</p>
    </section>
  );
}

export function SuitesView({ lab, profiles, art, onError }: { lab: LabView; profiles: LabProfile[]; art: (id: string) => string | null; onError: (e: unknown) => void }) {
  const jobs = useJobs();
  const [key, setKey] = useState(0);
  return (
    <div className="lab-note wide">
      <h2>{t("lab.v.suites")}</h2>
      <EpdSuites key={key} lab={lab} profiles={profiles} jobs={jobs} onError={onError} />
      <Disagree lab={lab} profiles={profiles} jobs={jobs} art={art} onError={onError} onSaved={() => setKey((k) => k + 1)} />
      <Falls lab={lab} profiles={profiles} jobs={jobs} art={art} onError={onError} />
      <p className="hint small">{num(jobs.filter((j) => j.state === "running" || j.state === "queued").length)} {t("lab.job.active")}</p>
    </div>
  );
}
