// Engine Lab tuning: the search margins by hand, a sweep of one margin on the
// benchmark, SPSA auto-tuning with games (in the Lab queue), and how the search
// scales with threads on this computer.
import { useState } from "react";
import { Cpu, Play, SlidersHorizontal, Sparkles } from "lucide-react";
import { api, type BenchRow, type LabView, type MatchSettings, type SearchFeatures, type SearchMargins, type SpsaResult } from "./api";
import { t } from "./i18n";
import { BookPlanPicker, defaultMatch, JobList, MarginInputs, num, useBooks, useJobs, WorkersNote } from "./labkit";

export function TuneView({ lab, onSave, onError }: { lab: LabView; onSave: (f: Partial<SearchFeatures>) => void; onError: (e: unknown) => void }) {
  const f = lab.features;
  return (
    <div className="lab-note wide">
      <h2><SlidersHorizontal size={18} /> {t("lab.v.tune")}</h2>
      <p className="small">{t("lab.tune.hint")}</p>
      <section className="lab-section">
        <h3>{t("lab.tune.margins")}</h3>
        <MarginInputs specs={lab.marginSpecs} value={f} onChange={(margins) => onSave({ margins })} />
        <button className="btn small ghost" onClick={() => onSave({ margins: lab.defaults.margins })}>{t("lab.tune.resetMargins")}</button>
      </section>
      <Sweep lab={lab} onSave={onSave} onError={onError} />
      <Spsa lab={lab} onSave={onSave} onError={onError} />
    </div>
  );
}

/** One margin at several values on the benchmark: time, nodes and how often the move changes. */
function Sweep({ lab, onSave, onError }: { lab: LabView; onSave: (f: Partial<SearchFeatures>) => void; onError: (e: unknown) => void }) {
  const [key, setKey] = useState<keyof SearchMargins>("rfp");
  const [depth, setDepth] = useState(6);
  const [busy, setBusy] = useState(0);
  const [rows, setRows] = useState<{ v: number; r: BenchRow }[]>([]);
  const spec = lab.marginSpecs.find((s) => s.key === key)!;
  const values = (() => {
    const span = spec.max - spec.min;
    const out = new Set<number>([lab.features.margins[key]]);
    for (let i = 0; i <= 6; i++) out.add(Math.round((spec.min + (span * i) / 6) / spec.step) * spec.step);
    return [...out].filter((v) => v >= spec.min && v <= spec.max).sort((a, b) => a - b).slice(0, 8);
  })();
  const run = async () => {
    setRows([]);
    try {
      const configs = values.map((v) => ({ ...lab.features, threads: 1, margins: { ...lab.features.margins, [key]: v } }));
      const out: BenchRow[] = [];
      for (let i = 0; i < configs.length; i += 6) {
        setBusy(Math.max(1, Math.round((i / configs.length) * 100)));
        out.push(...(await api.labBench(configs.slice(i, i + 6), depth)));
      }
      const res = values.map((v, i) => ({ v, r: out[i] }));
      setRows(res);
      void api.labHistoryAdd("sweep", `Sweep ${key} (depth ${depth})`, { key, depth, rows: res.map(({ v, r }) => ({ value: v, millis: r.millis, nodes: r.nodes, depths: r.depths, moves: r.moves })) }).catch(() => undefined);
    } catch (e) { onError(e); } finally { setBusy(0); }
  };
  const base = rows.find((x) => x.v === lab.features.margins[key])?.r;
  const max = Math.max(1, ...rows.map((x) => x.r.millis));
  const W = 420, H = 120;
  const x = (v: number) => 20 + ((v - spec.min) / Math.max(1, spec.max - spec.min)) * (W - 40);
  const y = (ms: number) => H - 16 - (ms / max) * (H - 30);
  return (
    <section className="lab-section">
      <h3>{t("lab.tune.sweep")}</h3>
      <p className="small">{t("lab.tune.sweepHint")}</p>
      <div className="row wrap">
        <select aria-label={t("lab.tune.margin")} value={key} onChange={(e) => { setKey(e.target.value as keyof SearchMargins); setRows([]); }}>
          {lab.marginSpecs.map((s) => <option key={s.key} value={s.key}>{t(`lab.mg.${s.key}`)}</option>)}
        </select>
        <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
          {[5, 6, 7].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
        </div>
        <button className="btn small primary" disabled={!!busy} onClick={run}><Play size={14} /> {busy ? t("lab.worth.running", { p: busy }) : t("lab.tune.runSweep", { n: values.length })}</button>
      </div>
      {rows.length > 0 && (
        <>
          <svg className="lab-curve" viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("lab.tune.sweepAria", { key: t(`lab.mg.${key}`) })}>
            <polyline className="lab-line" points={rows.map(({ v, r }) => `${x(v)},${y(r.millis)}`).join(" ")} />
            {rows.map(({ v, r }) => (
              <g key={v} transform={`translate(${x(v)},${y(r.millis)})`} className={v === lab.features.margins[key] ? "lab-pt changed" : "lab-pt"}>
                <circle r={v === lab.features.margins[key] ? 6 : 4} />
                <title>{`${v}: ${num(r.millis)} ms`}</title>
              </g>
            ))}
            {rows.map(({ v }) => <text key={`t${v}`} x={x(v)} y={H - 2} textAnchor="middle" className="lab-axis">{v}</text>)}
          </svg>
          <table className="lab-bench">
            <thead><tr><th>{t(`lab.mg.${key}`)}</th><th>{t("lab.s.time")}</th><th>{t("lab.s.nodes")}</th><th>{t("lab.worth.same")}</th><th /></tr></thead>
            <tbody>
              {rows.map(({ v, r }) => (
                <tr key={v} className={v === lab.features.margins[key] ? "base" : undefined}>
                  <td className="mono">{v}</td>
                  <td className="mono">{num(r.millis)} ms</td>
                  <td className="mono">{num(r.nodes)}</td>
                  <td className="mono">{base ? `${r.moves.filter((m, i) => m === base.moves[i]).length}/${base.moves.length}` : "—"}</td>
                  <td>{v !== lab.features.margins[key] && <button className="btn small ghost" onClick={() => onSave({ margins: { ...lab.features.margins, [key]: v } })}>{t("lab.tune.use")}</button>}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="hint small">{t("lab.tune.sweepRead")}</p>
        </>
      )}
    </section>
  );
}

/** SPSA: games between nudged margins move them toward what wins. */
function Spsa({ lab, onSave, onError }: { lab: LabView; onSave: (f: Partial<SearchFeatures>) => void; onError: (e: unknown) => void }) {
  const jobs = useJobs();
  const [books] = useBooks(onError);
  const [keys, setKeys] = useState<(keyof SearchMargins)[]>(["rfp", "futility"]);
  const [iterations, setIterations] = useState(150);
  const [s, setS] = useState<MatchSettings>({ ...defaultMatch(), ms: 30 });
  const start = async () => {
    try { await api.labSpsa({ ...lab.features, threads: 1 }, s, { keys, iterations }); } catch (e) { onError(e); }
  };
  const games = iterations * Math.max(1, s.workers || Math.min(5, Math.max(1, lab.cores - 1))) * 2;
  return (
    <section className="lab-section">
      <h3><Sparkles size={15} /> {t("lab.tune.spsa")}</h3>
      <p className="small">{t("lab.tune.spsaHint")}</p>
      <div className="lab-switch-grid">
        {lab.marginSpecs.map((m) => (
          <label key={m.key} className="lab-check"><input type="checkbox" checked={keys.includes(m.key)} disabled={!keys.includes(m.key) && keys.length >= 6}
            onChange={(e) => setKeys(e.target.checked ? [...keys, m.key] : keys.filter((k) => k !== m.key))} /> {t(`lab.mg.${m.key}`)}</label>
        ))}
      </div>
      <div className="row wrap">
        <label className="lab-margin"><span>{t("lab.tune.iterations")}</span><input type="number" min={5} max={2000} value={iterations} onChange={(e) => setIterations(Math.min(2000, Math.max(5, Number(e.target.value) || 5)))} /></label>
        <label className="lab-margin"><span>{t("lab.match.ms")}</span><input type="number" min={10} max={2000} step={10} value={s.ms} onChange={(e) => setS({ ...s, ms: Math.min(2000, Math.max(10, Number(e.target.value) || 10)) })} /></label>
        <label className="lab-margin"><span>{t("lab.match.workers")}</span><input type="number" min={0} max={100} value={s.workers} onChange={(e) => setS({ ...s, workers: Math.min(100, Math.max(0, Number(e.target.value) || 0)) })} /></label>
      </div>
      <WorkersNote workers={s.workers} cores={lab.cores} />
      <BookPlanPicker label={t("lab.match.openings")} value={s.openings} onChange={(openings) => setS({ ...s, openings })} books={books} onError={onError} />
      <div className="row wrap">
        <span className="hint small">{t("lab.tune.spsaGames", { n: num(games) })}</span>
        <button className="btn primary" disabled={!keys.length} onClick={start}><Play size={15} /> {t("lab.tune.spsaStart")}</button>
      </div>
      <JobList jobs={jobs} kinds={["spsa"]} onError={onError} render={(j) => <SpsaCard r={j.result as SpsaResult} done={j.state === "done"} onUse={(m) => onSave({ margins: { ...lab.features.margins, ...m } })} />} />
    </section>
  );
}

export function SpsaCard({ r, done, onUse }: { r: SpsaResult; done: boolean; onUse?: (m: Partial<SearchMargins>) => void }) {
  if (!r || !r.keys) return null;
  return (
    <div className="stack tight">
      <table className="lab-bench">
        <thead><tr><th>{t("lab.tune.margin")}</th><th>{t("lab.tune.from")}</th><th>{t("lab.tune.now")}</th><th>{t("lab.tune.path")}</th></tr></thead>
        <tbody>
          {r.keys.map((k, i) => {
            const path = r.trail.map((row) => row[i]);
            const lo = Math.min(...path, r.start[i]), hi = Math.max(...path, r.start[i]);
            const pts = path.map((v, j) => `${(j / Math.max(1, path.length - 1)) * 160},${30 - ((v - lo) / Math.max(1, hi - lo)) * 26}`).join(" ");
            return (
              <tr key={k}>
                <th>{t(`lab.mg.${k}`)}</th>
                <td className="mono">{r.start[i]}</td>
                <td className="mono">{r.values[i]}</td>
                <td>{path.length > 1 && <svg viewBox="0 0 160 32" width={160} height={32} role="img" aria-label={t("lab.tune.pathAria", { key: t(`lab.mg.${k}`), from: r.start[i], to: r.values[i] })}><polyline points={pts} className="lab-line thin" /></svg>}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="hint small">{t("lab.tune.spsaAt", { k: r.iteration, n: r.iterations })}</p>
      {done && onUse && (
        <div className="row wrap">
          <button className="btn small primary" onClick={() => onUse(Object.fromEntries(r.keys.map((k, i) => [k, r.values[i]])) as Partial<SearchMargins>)}>{t("lab.tune.useSpsa")}</button>
          <span className="hint small">{t("lab.tune.verifyHint")}</span>
        </div>
      )}
    </div>
  );
}

/** Speed with 1, 2, 4, 8 threads on the benchmark. */
export function ScalingCard({ lab, onError }: { lab: LabView; onError: (e: unknown) => void }) {
  const [depth, setDepth] = useState(8);
  const [busy, setBusy] = useState(false);
  const [rows, setRows] = useState<BenchRow[]>([]);
  const threads = [1, 2, 4, 8, 16].filter((x) => x <= lab.cores);
  const run = async () => {
    setBusy(true);
    try {
      const out = await api.labBench(threads.map((n) => ({ ...lab.features, threads: n })), depth);
      setRows(out);
      void api.labHistoryAdd("scaling", `Threads 1-${threads[threads.length - 1]} (depth ${depth})`, { depth, rows: out.map((r) => ({ threads: r.features.threads, millis: r.millis, nodes: r.nodes, nps: r.nps, depths: r.depths })) }).catch(() => undefined);
    } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const one = rows[0];
  return (
    <section className="lab-section">
      <h3><Cpu size={15} /> {t("lab.scale.title")}</h3>
      <p className="small">{t("lab.scale.hint")}</p>
      <div className="row wrap">
        <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
          {[7, 8, 9].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
        </div>
        <button className="btn small primary" disabled={busy} onClick={run}><Play size={14} /> {busy ? t("lab.bench.running") : t("lab.scale.run")}</button>
      </div>
      {one && (
        <table className="lab-bench">
          <thead><tr><th>{t("lab.n.threads")}</th><th>{t("lab.s.time")}</th><th>{t("lab.scale.speedup")}</th><th>{t("lab.scale.efficiency")}</th><th>{t("lab.s.nps")}</th><th>{t("lab.bench.depths")}</th></tr></thead>
          <tbody>
            {rows.map((r) => {
              const sp = one.millis / Math.max(1, r.millis);
              return (
                <tr key={r.features.threads}>
                  <td className="mono">{r.features.threads}</td>
                  <td><span className="lab-bar" style={{ width: `${(r.millis / Math.max(1, one.millis)) * 120}px` }} /> <span className="mono">{num(r.millis)} ms</span></td>
                  <td className="mono">×{sp.toFixed(2)}</td>
                  <td className="mono">{Math.round((sp / r.features.threads) * 100)}%</td>
                  <td className="mono">{num(r.nps)}</td>
                  <td className="mono">{r.depths.join(" ")}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {one && <p className="hint small">{t("lab.scale.read")}</p>}
    </section>
  );
}
