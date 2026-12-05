// Engine Lab views of one search: the thought flow (how the choice moved from
// depth to depth, in words and as a chart), the same search as a 3D space you
// can turn, and a "what each switch is worth" measurement. All drawn from the
// last search the core recorded; nothing leaves the computer.
import { useEffect, useMemo, useState } from "react";
import { Pause, Play } from "lucide-react";
import { FenBoard } from "./labkit";
import { api, scoreText, type BenchRow, type LastSearch, type SearchFeatures, type Thought } from "./api";
import { t } from "./i18n";

const num = (n: number) => n.toLocaleString();
const sc = (cp: number) => scoreText(cp, false);

export interface Step { th: Thought; best: string; score: number; changed: boolean; swing: number }

/** Per depth: the choice, whether the engine changed its mind, and how far the score moved. */
export function steps(thoughts: Thought[]): Step[] {
  return thoughts.map((th, i) => {
    const [best, score] = th.top[0] ?? ["", 0];
    const prev = i > 0 ? thoughts[i - 1].top[0] : undefined;
    return { th, best, score, changed: !!prev && prev[0] !== best, swing: prev ? score - prev[1] : 0 };
  });
}

/** One plain sentence per depth. */
function sentence(s: Step, first: boolean): string {
  if (first) return t("lab.th.first", { m: s.best, s: sc(s.score) });
  if (s.changed) return t("lab.th.changed", { m: s.best, s: sc(s.score) });
  if (s.th.aspirationFail) return t("lab.th.surprise", { m: s.best, s: sc(s.score) });
  if (Math.abs(s.swing) >= 50) return t(s.swing > 0 ? "lab.th.better" : "lab.th.worse", { m: s.best, s: sc(s.score) });
  return t("lab.th.confirm", { m: s.best, s: sc(s.score) });
}

/**
 * The thought replayed on the board: depth by depth, the line the engine believed
 * in at that depth, drawn as numbered arrows from the searched position.
 */
function ThoughtBoard({ last, art }: { last: LastSearch; art: (id: string) => string | null }) {
  const th = last.thoughts;
  const [k, setK] = useState(th.length - 1);
  const [playing, setPlaying] = useState(false);
  useEffect(() => { setK(th.length - 1); setPlaying(false); }, [last.seq, th.length]);
  useEffect(() => {
    if (!playing) return;
    const id = window.setInterval(() => setK((x) => {
      if (x + 1 >= th.length) { setPlaying(false); return x; }
      return x + 1;
    }), 900);
    return () => window.clearInterval(id);
  }, [playing, th.length]);
  const cur = th[Math.min(k, th.length - 1)];
  if (!cur || !last.fen) return null;
  const arrows = cur.pv.slice(0, 6).filter(([, u]) => u.length >= 4).map(([, u], i) => ({ from: u.slice(0, 2), to: u.slice(2, 4), tone: (i === 0 ? "main" : i % 2 ? "dim" : "alt") as "main" | "alt" | "dim", n: i + 1 }));
  return (
    <figure className="lab-thought-board">
      <FenBoard fen={last.fen} arrows={arrows} art={art} size={260} label={t("lab.th.boardAria", { d: cur.depth, line: cur.pv.map(([s]) => s).join(" ") })} />
      <figcaption>
        <div className="row">
          <button className="btn icon small" aria-label={playing ? t("lab.th.pause") : t("lab.th.play")} title={playing ? t("lab.th.pause") : t("lab.th.play")} onClick={() => { if (!playing && k >= th.length - 1) setK(0); setPlaying(!playing); }}>{playing ? <Pause size={14} /> : <Play size={14} />}</button>
          <input type="range" min={0} max={th.length - 1} value={k} onChange={(e) => { setPlaying(false); setK(Number(e.target.value)); }} aria-label={t("lab.th.depthPick")} className="grow" />
          <span className="mono small">{t("lab.th.depth", { d: cur.depth })}</span>
        </div>
        <p className="mono small">{cur.pv.map(([s], i) => `${i + 1}.${s}`).join(" ") || "—"}</p>
        <p className="hint small">{t("lab.th.boardHint")}</p>
      </figcaption>
    </figure>
  );
}

export function ThoughtFlow({ last, art }: { last: LastSearch; art?: (id: string) => string | null }) {
  const st = useMemo(() => steps(last.thoughts), [last.thoughts]);
  if (!st.length) return <p className="hint">{t("lab.th.none")}</p>;
  const changes = st.filter((s) => s.changed).length;
  const final = st[st.length - 1];
  // Score per depth for the chart, clamped so a mate does not flatten the rest.
  const clamp = (v: number) => Math.max(-600, Math.min(600, v));
  const vals = st.flatMap((s) => s.th.top.map(([, v]) => clamp(v)));
  // Pad the range so small differences still show, without hiding the zero line when it is close.
  const mid = (Math.min(...vals) + Math.max(...vals)) / 2, half = Math.max(30, (Math.max(...vals) - Math.min(...vals)) / 2 + 15);
  const lo = mid - half, hi = mid + half;
  const W = 560, H = 170, x = (i: number) => 28 + (i / Math.max(1, st.length - 1)) * (W - 56), y = (v: number) => 12 + ((hi - clamp(v)) / (hi - lo)) * (H - 30);
  return (
    <div className="lab-thought">
      <div className="lab-verdict">
        <div>
          <p className="eyebrow">{t("lab.th.choice")}</p>
          <p className="lab-big mono">{final.best} <span>{sc(final.score)}</span></p>
        </div>
        <div>
          <p className="eyebrow">{t("lab.th.line")}</p>
          <p className="mono lab-pv">{last.pv.length ? last.pv.join(" ") : "—"}</p>
        </div>
        <div>
          <p className="eyebrow">{t("lab.th.mind")}</p>
          <p className="lab-big">{changes}</p>
          <p className="hint small">{t("lab.th.mindHint", { d: final.th.depth })}</p>
        </div>
      </div>
      {art && <ThoughtBoard last={last} art={art} />}
      <figure className="lab-chart">
        <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label={t("lab.th.chartAria", { n: st.length })}>
          {lo < 0 && hi > 0 && <line x1={20} x2={W - 20} y1={y(0)} y2={y(0)} className="lab-zero" />}
          {st.map((s, i) => s.th.top.slice(1).map(([m, v]) => <circle key={`${i}${m}`} cx={x(i)} cy={y(v)} r={3} className="lab-alt"><title>{`${t("lab.th.depth", { d: s.th.depth })} · ${m} ${sc(v)}`}</title></circle>))}
          <polyline points={st.map((s, i) => `${x(i)},${y(s.score)}`).join(" ")} className="lab-line" />
          {st.map((s, i) => (
            <g key={i} transform={`translate(${x(i)},${y(s.score)})`} className={s.changed ? "lab-pt changed" : "lab-pt"}>
              <circle r={s.changed ? 6 : 4} />
              <title>{`${t("lab.th.depth", { d: s.th.depth })} · ${s.best} ${sc(s.score)}`}</title>
            </g>
          ))}
          {st.map((s, i) => <text key={`d${i}`} x={x(i)} y={H - 4} textAnchor="middle" className="lab-axis">{s.th.depth}</text>)}
        </svg>
        <figcaption className="hint small">{t("lab.th.chartHint")}</figcaption>
      </figure>
      <ol className="lab-steps">
        {st.map((s, i) => (
          <li key={i} className={s.changed ? "changed" : undefined}>
            <span className="lab-depth mono">{s.th.depth}</span>
            <div className="grow">
              <p>{sentence(s, i === 0)}</p>
              <p className="hint small mono">
                {s.th.top.map(([m, v]) => `${m} ${sc(v)}`).join(" · ")} — {t("lab.th.cost", { n: num(s.th.nodes), ms: num(s.th.millis) })}
              </p>
            </div>
            {s.changed && <span className="lab-flag">{t("lab.th.flagChange")}</span>}
            {s.th.aspirationFail && <span className="lab-flag warm">{t("lab.th.flagSurprise")}</span>}
          </li>
        ))}
      </ol>
    </div>
  );
}

/** The switches the "worth" measurement turns off one at a time. */
export const SWITCHES: (keyof SearchFeatures)[] = ["pvs", "aspiration", "lmr", "nullMove", "futility", "reverseFutility", "lateMovePruning", "iir", "historyMalus", "losingCaptures", "checkExtension",
  "countermove", "contHistory", "correction", "singular", "probcut", "hangingPrune",
  "see", "captureHistory", "razoring", "mateDistance", "recaptureExt", "pawn7Ext", "lmrLog", "nullVerify", "qChecks", "evalCache"];

export interface Worth { key: keyof SearchFeatures; millis: number; nodes: number; sameMoves: number }

/**
 * What each switch is worth: the suite searched with everything on, then with
 * each switch off in turn (same depth). A switch that saves time shows as a
 * longer bar when it is missing.
 */
export function SwitchWorth({ features, onError }: { features: SearchFeatures; onError: (e: unknown) => void }) {
  const [depth, setDepth] = useState(6);
  const [busy, setBusy] = useState(0);
  const [base, setBase] = useState<BenchRow | null>(null);
  const [rows, setRows] = useState<Worth[]>([]);
  const on = SWITCHES.filter((k) => features[k]);
  const run = async () => {
    setRows([]);
    setBase(null);
    try {
      const configs = [{ ...features, threads: 1 }, ...on.map((k) => ({ ...features, threads: 1, [k]: false }))];
      const out: BenchRow[] = [];
      for (let i = 0; i < configs.length; i += 6) {
        setBusy(Math.max(1, Math.round((i / configs.length) * 100)));
        out.push(...(await api.labBench(configs.slice(i, i + 6), depth)));
      }
      const b = out[0];
      setBase(b);
      setRows(on.map((k, i) => ({ key: k, millis: out[i + 1].millis, nodes: out[i + 1].nodes, sameMoves: out[i + 1].moves.filter((m, j) => m === b.moves[j]).length })).sort((a, z) => z.millis - a.millis));
    } catch (e) { onError(e); } finally { setBusy(0); }
  };
  const max = Math.max(1, base?.millis ?? 1, ...rows.map((r) => r.millis));
  return (
    <div className="lab-worth">
      <p className="small">{t("lab.worth.hint")}</p>
      <div className="row wrap">
        <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
          {[5, 6, 7].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
        </div>
        <button className="btn small primary" disabled={!!busy || !on.length} onClick={run}>{busy ? t("lab.worth.running", { p: busy }) : t("lab.worth.run")}</button>
      </div>
      {base && (
        <table className="lab-bench lab-worth-table">
          <thead><tr><th>{t("lab.worth.config")}</th><th>{t("lab.s.time")}</th><th>{t("lab.worth.cost")}</th><th>{t("lab.worth.same")}</th></tr></thead>
          <tbody>
            <tr className="base"><th>{t("lab.worth.all")}</th><td><span className="lab-bar" style={{ width: `${(base.millis / max) * 120}px` }} /> <span className="mono">{num(base.millis)} ms</span></td><td className="mono">—</td><td className="mono">{base.moves.length}/{base.moves.length}</td></tr>
            {rows.map((r) => {
              const x = r.millis / Math.max(1, base.millis);
              return (
                <tr key={r.key}>
                  <th>{t("lab.worth.without", { name: t(`lab.n.${r.key === "lateMovePruning" ? "lmp" : r.key}`) })}</th>
                  <td><span className={`lab-bar${x < 1 ? " neg" : ""}`} style={{ width: `${(r.millis / max) * 120}px` }} /> <span className="mono">{num(r.millis)} ms</span></td>
                  <td className="mono">{x >= 1 ? `×${x.toFixed(2)}` : `−${Math.round((1 - x) * 100)}%`}</td>
                  <td className="mono">{r.sameMoves}/{base.moves.length}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {rows.length > 0 && <p className="hint small">{t("lab.worth.read")}</p>}
    </div>
  );
}
