// Engine Lab probes: how good the move ordering is, where the search spends its time,
// what the transposition table holds, and what each part of the evaluation says.
import { useState } from "react";
import { Play } from "lucide-react";
import { api, type BenchRow, type EvalSplit, type LabProfile, type LabView, type TtView } from "./api";
import { choiceFrom, ConfigPicker, num, signed, type ConfigChoice } from "./labkit";
import { ScalingCard } from "./labtune";
import { t } from "./i18n";

const pct = (a: number, b: number) => (b > 0 ? (a / b) * 100 : 0);

function Bars({ rows, label }: { rows: { key: string; n: number }[]; label: string }) {
  const total = rows.reduce((s, r) => s + r.n, 0);
  return (
    <table className="lab-bench" aria-label={label}>
      <tbody>
        {rows.map((r) => (
          <tr key={r.key}>
            <th>{t(r.key)}</th>
            <td><span className="lab-bar" style={{ width: `${pct(r.n, total)}%` }} /> <span className="mono">{pct(r.n, total).toFixed(1)}%</span></td>
            <td className="mono dim">{num(r.n)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Where cut-offs land, by target square (White at the bottom). */
function Heat({ cells }: { cells: number[] }) {
  const max = Math.max(1, ...cells);
  const S = 26;
  const name = (i: number) => `${String.fromCharCode(97 + (i % 8))}${Math.floor(i / 8) + 1}`;
  const order = Array.from({ length: 64 }, (_, k) => (7 - Math.floor(k / 8)) * 8 + (k % 8));
  return (
    <svg className="lab-heat" viewBox={`0 0 ${8 * S} ${8 * S}`} width={8 * S} height={8 * S} role="img" aria-label={t("lab.order.heatAria", { top: order.slice().sort((a, b) => cells[b] - cells[a]).slice(0, 3).map(name).join(", ") })}>
      {order.map((sq, k) => (
        <rect key={sq} x={(k % 8) * S} y={Math.floor(k / 8) * S} width={S - 1} height={S - 1} style={{ opacity: 0.08 + 0.92 * Math.sqrt((cells[sq] ?? 0) / max) }}>
          <title>{`${name(sq)}: ${num(cells[sq] ?? 0)}`}</title>
        </rect>
      ))}
    </svg>
  );
}

function Ordering({ lab, profiles, onError }: { lab: LabView; profiles: LabProfile[]; onError: (e: unknown) => void }) {
  const [cfg, setCfg] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const [depth, setDepth] = useState(7);
  const [r, setR] = useState<BenchRow | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try { setR(await api.labProfileRun(cfg.features, depth)); } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const s = r?.stats;
  const prof = r?.profile;
  const total = r ? r.millis * 1e6 : 1;
  return (
    <section className="lab-section">
      <h3>{t("lab.order.title")}</h3>
      <p className="small">{t("lab.order.intro")}</p>
      <div className="row wrap">
        <ConfigPicker label={t("lab.cfg.config")} value={cfg} onChange={setCfg} lab={lab} profiles={profiles} />
        <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
          {[5, 6, 7, 8].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
        </div>
        <button className="btn small primary" disabled={busy} onClick={run}><Play size={14} /> {busy ? t("lab.bench.running") : t("lab.order.run")}</button>
      </div>
      {r && s && (
        <>
          <p className="small">{t("lab.order.summary", { first: pct(s.firstMoveCutoffs, s.betaCutoffs).toFixed(1), cuts: num(s.betaCutoffs), nodes: num(r.nodes), ms: num(r.millis) })}</p>
          <div className="lab-two">
            <div>
              <p className="eyebrow">{t("lab.order.sources")}</p>
              <Bars label={t("lab.order.sources")} rows={[
                { key: "lab.order.src.tt", n: s.cutTt }, { key: "lab.order.src.capture", n: s.cutCapture }, { key: "lab.order.src.killer", n: s.cutKiller },
                { key: "lab.order.src.counter", n: s.cutCounter }, { key: "lab.order.src.quiet", n: s.cutQuiet },
              ]} />
              <p className="eyebrow">{t("lab.order.position")}</p>
              <Bars label={t("lab.order.position")} rows={[
                { key: "lab.order.pos.first", n: s.firstMoveCutoffs }, { key: "lab.order.pos.second", n: s.cutSecond },
                { key: "lab.order.pos.mid", n: s.cutThirdToFifth }, { key: "lab.order.pos.late", n: s.cutLate },
              ]} />
            </div>
            <div>
              <p className="eyebrow">{t("lab.order.heat")}</p>
              <Heat cells={r.cutCells} />
              <p className="hint small">{t("lab.order.heatHint")}</p>
            </div>
          </div>
          {prof && (
            <>
              <p className="eyebrow">{t("lab.prof.title")}</p>
              <table className="lab-bench">
                <tbody>
                  {(["gen", "eval", "tt", "q"] as const).map((k, i) => (
                    <tr key={k}>
                      <th>{t(`lab.prof.${k}`)}</th>
                      <td><span className="lab-bar" style={{ width: `${Math.min(100, pct(prof[i], total))}%` }} /> <span className="mono">{pct(prof[i], total).toFixed(1)}%</span></td>
                      <td className="mono dim">{num(prof[i] / 1e6)} ms</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <p className="hint small">{t("lab.prof.hint")}</p>
            </>
          )}
        </>
      )}
    </section>
  );
}

function Tt({ lab, fen, profiles, onError }: { lab: LabView; fen: string; profiles: LabProfile[]; onError: (e: unknown) => void }) {
  const [cfg, setCfg] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const [ms, setMs] = useState(1000);
  const [r, setR] = useState<TtView | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try { setR(await api.labTt(fen, cfg.features, ms)); } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const c = r?.census;
  const maxD = c ? Math.max(1, ...c.byDepth) : 1;
  return (
    <section className="lab-section">
      <h3>{t("lab.tt.title")}</h3>
      <p className="small">{t("lab.tt.intro")}</p>
      <div className="row wrap">
        <ConfigPicker label={t("lab.cfg.config")} value={cfg} onChange={setCfg} lab={lab} profiles={profiles} />
        <div className="chips" role="radiogroup" aria-label={t("lab.tt.time")}>
          {[300, 1000, 3000, 10000].map((x) => <button key={x} className="chip" role="radio" aria-checked={ms === x} onClick={() => setMs(x)}>{x >= 1000 ? `${x / 1000} s` : `${x} ms`}</button>)}
        </div>
        <button className="btn small primary" disabled={busy} onClick={run}><Play size={14} /> {busy ? t("lab.bench.running") : t("lab.tt.run")}</button>
      </div>
      {r && r.nodes === 0 && <p className="small bad">{t("lab.noMoves")}</p>}
      {r && c && r.nodes > 0 && (
        <>
          <p className="small">{t("lab.tt.summary", { mb: c.mb, used: pct(c.used, c.slots).toFixed(1), slots: num(c.slots), stores: num(r.stores), replaced: pct(r.replaced, r.stores).toFixed(1), d: r.depth, nodes: num(r.nodes) })}</p>
          <p className="small"><b>{r.recommendMb <= c.mb ? t("lab.tt.enough", { mb: r.recommendMb, s: r.moveMs / 1000 }) : t("lab.tt.more", { mb: r.recommendMb, s: r.moveMs / 1000 })}</b></p>
          <div className="lab-two">
            <div>
              <p className="eyebrow">{t("lab.tt.byDepth")}</p>
              <svg className="lab-curve" viewBox="0 0 320 90" role="img" aria-label={t("lab.tt.byDepth")}>
                {c.byDepth.map((v, d) => <rect key={d} x={d * 10} y={88 - (v / maxD) * 84} width={8} height={(v / maxD) * 84}><title>{t("lab.tree.d", { d })}: {num(v)}</title></rect>)}
              </svg>
            </div>
            <Bars label={t("lab.tt.flags")} rows={[{ key: "lab.tt.exact", n: c.exact }, { key: "lab.tt.lower", n: c.lower }, { key: "lab.tt.upper", n: c.upper }]} />
          </div>
          <button className="btn small" disabled={r.recommendMb === lab.features.hashMb} onClick={async () => { try { await api.labSet({ ...lab.features, hashMb: r.recommendMb }); } catch (e) { onError(e); } }}>{t("lab.tt.use", { mb: r.recommendMb })}</button>
        </>
      )}
    </section>
  );
}

function EvalBreakdown({ fen, lastFen, onError }: { fen: string; lastFen: string; onError: (e: unknown) => void }) {
  const [a, setA] = useState(fen);
  const [b, setB] = useState(lastFen);
  const [r, setR] = useState<EvalSplit[] | null>(null);
  const run = async () => {
    try { setR(await api.labEvalSplit([a, b].map((x) => x.trim()).filter(Boolean))); } catch (e) { onError(e); }
  };
  const keys = r?.[0]?.terms.map((x) => x.key) ?? [];
  const max = r ? Math.max(1, ...r.flatMap((e) => e.terms.map((x) => Math.abs(x.white)))) : 1;
  return (
    <section className="lab-section">
      <h3>{t("lab.eval.title")}</h3>
      <p className="small">{t("lab.eval.intro")}</p>
      <label className="field"><span>{t("lab.eval.a")}</span><input className="mono" value={a} onChange={(e) => setA(e.target.value)} spellCheck={false} /></label>
      <label className="field"><span>{t("lab.eval.b")}</span><input className="mono" value={b} onChange={(e) => setB(e.target.value)} spellCheck={false} /></label>
      <button className="btn small primary" disabled={!a.trim()} onClick={run}><Play size={14} /> {t("lab.eval.run")}</button>
      {r && (
        <table className="lab-bench lab-eval">
          <thead><tr><th>{t("lab.eval.term")}</th>{r.map((_, i) => <th key={i}>{t(i ? "lab.eval.b" : "lab.eval.a")}</th>)}{r.length === 2 && <th>{t("lab.eval.change")}</th>}</tr></thead>
          <tbody>
            {keys.map((k, ki) => (
              <tr key={k}>
                <th>{t(`lab.eval.k.${k}`)}</th>
                {r.map((e, i) => {
                  const v = e.terms[ki]?.white ?? 0;
                  return <td key={i}><span className={`lab-diverge ${v >= 0 ? "pos" : "neg"}`} style={{ width: `${(Math.abs(v) / max) * 50}%` }} /> <span className="mono">{signed(v / 100, 2)}</span></td>;
                })}
                {r.length === 2 && <td className="mono">{signed(((r[1].terms[ki]?.white ?? 0) - (r[0].terms[ki]?.white ?? 0)) / 100, 2)}</td>}
              </tr>
            ))}
            <tr><th>{t("lab.eval.total")}</th>{r.map((e, i) => <td key={i} className="mono"><b>{signed(e.total / 100, 2)}</b></td>)}{r.length === 2 && <td className="mono"><b>{signed((r[1].total - r[0].total) / 100, 2)}</b></td>}</tr>
          </tbody>
        </table>
      )}
      <p className="hint small">{t("lab.eval.hint")}</p>
    </section>
  );
}

export function ProbeView({ lab, fen, profiles, onError }: { lab: LabView; fen: string; profiles: LabProfile[]; onError: (e: unknown) => void }) {
  return (
    <div className="lab-note wide">
      <h2>{t("lab.v.probe")}</h2>
      <Ordering lab={lab} profiles={profiles} onError={onError} />
      <Tt lab={lab} fen={fen} profiles={profiles} onError={onError} />
      <EvalBreakdown fen={fen} lastFen={lab.last.fen || fen} onError={onError} />
      <ScalingCard lab={lab} onError={onError} />
    </div>
  );
}
