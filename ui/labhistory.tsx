// Engine Lab history: every finished measurement (matches, leagues, tuning, suites,
// sweeps...) kept in the local database, viewable again and exportable as a
// Markdown or HTML report.
import { useEffect, useState } from "react";
import { Download, Trash2 } from "lucide-react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, type LeagueResult, type RunView, type SpsaResult, type SprtResult } from "./api";
import { LeagueTable, SprtCard } from "./labmatch";
import { EpdCard, type EpdResult } from "./labsuites";
import { SpsaCard } from "./labtune";
import { num } from "./labkit";
import { t } from "./i18n";

interface Block { title: string; lines: string[]; head?: string[]; rows?: (string | number)[][] }
type Any = Record<string, unknown> & { rows?: Record<string, unknown>[]; found?: Record<string, unknown>[] };
const f2 = (x: unknown) => (typeof x === "number" ? (Math.round(x * 100) / 100).toString() : String(x ?? ""));
const cp = (x: unknown) => (typeof x === "number" ? (x / 100).toFixed(2) : "—");

/** One run as a report section (same content in Markdown and HTML). */
export function block(run: RunView): Block {
  const when = new Date(run.ts * 1000).toLocaleString();
  const title = `${t(`lab.job.k.${run.kind}`)} · ${run.title}`;
  const d = run.data as Any;
  switch (run.kind) {
    case "sprt": case "anchor": {
      const r = run.data as SprtResult;
      return { title, lines: [when, `${r.a} – ${r.b}: +${r.wdl.w} =${r.wdl.d} −${r.wdl.l}`, `Elo ${f2(r.elo)} ± ${f2(r.eloError)} · LLR ${f2(r.llr)} [${f2(r.lower)}, ${f2(r.upper)}] · H0 ${r.elo0} / H1 ${r.elo1}`, `${t("lab.report.verdict")}: ${t(`lab.match.v.${r.verdict}`)}`, `${r.ms} ms · ${r.openingBook}`] };
    }
    case "league": {
      const r = run.data as LeagueResult;
      return { title, lines: [when, `${r.ms} ms`], head: ["#", t("lab.league.name"), "Elo", "±", t("lab.league.points"), t("lab.league.games")], rows: r.players.map((p, i) => [i + 1, p.name, Math.round(p.elo), Math.round(p.eloError), f2(p.points), p.games]) };
    }
    case "spsa": {
      const r = run.data as SpsaResult;
      return { title, lines: [when, t("lab.tune.spsaAt", { k: r.iteration, n: r.iterations })], head: [t("lab.tune.margin"), t("lab.tune.from"), t("lab.tune.now")], rows: r.keys.map((k, i) => [t(`lab.mg.${k}`), r.start[i], r.values[i]]) };
    }
    case "epd": {
      const r = run.data as EpdResult;
      return { title, lines: [when], head: [t("lab.epd.time"), t("lab.epd.solved")], rows: r.times.map((x) => [`${x.ms} ms`, `${x.solved} / ${r.total}`]) };
    }
    case "disagree":
      return { title, lines: [when], head: [t("lab.dis.where"), "A", "B", t("lab.dis.referee"), "FEN"], rows: (d.found ?? []).map((x) => [`${x.game} · ${x.move}`, `${x.a} ${cp(x.aScore)}`, `${x.b} ${cp(x.bScore)}`, `${x.referee} ${cp(x.refereeScore)}`, String(x.fen)]) };
    case "blunders":
      return { title, lines: [when], head: [t("lab.dis.where"), t("lab.fall.played"), t("lab.fall.fell"), t("lab.fall.better"), "FEN"], rows: (d.found ?? []).map((x) => [`${x.game} · ${x.ply}`, String(x.played), `${cp(x.before)} → ${cp(x.after)}`, `${x.better} ${cp(x.betterScore)}`, String(x.fen)]) };
    case "sweep":
      return { title, lines: [when], head: [t("lab.tune.value"), t("lab.s.time"), t("lab.s.nodes"), t("lab.bench.depths")], rows: (d.rows ?? []).map((x) => [f2(x.value), `${num(Number(x.millis))} ms`, num(Number(x.nodes)), (x.depths as number[]).join(" ")]) };
    case "scaling":
      return { title, lines: [when], head: [t("lab.n.threads"), t("lab.s.time"), t("lab.s.nps"), t("lab.bench.depths")], rows: (d.rows ?? []).map((x) => [f2(x.threads), `${num(Number(x.millis))} ms`, num(Number(x.nps)), (x.depths as number[]).join(" ")]) };
    default:
      return { title, lines: [when, JSON.stringify(run.data).slice(0, 2000)] };
  }
}

const mdCell = (s: string | number) => String(s).replace(/\|/g, "\\|").replace(/\n/g, " ");
export function toMarkdown(runs: RunView[]): string {
  const out = [`# ${t("lab.report.title")}`, "", `${t("lab.report.made", { date: new Date().toLocaleString() })}`, ""];
  for (const b of runs.map(block)) {
    out.push(`## ${b.title}`, "", ...b.lines.map((l) => `- ${l}`), "");
    if (b.head && b.rows) {
      out.push(`| ${b.head.map(mdCell).join(" | ")} |`, `| ${b.head.map(() => "---").join(" | ")} |`, ...b.rows.map((r) => `| ${r.map(mdCell).join(" | ")} |`), "");
    }
  }
  return out.join("\n");
}

const REPORT_CSS = "body{font:15px/1.5 system-ui,sans-serif;max-width:960px;margin:2rem auto;padding:0 1rem;color:#1d1b19;background:#faf8f4}h1,h2{font-weight:600}table{border-collapse:collapse;margin:.5rem 0 1.5rem}th,td{border-bottom:1px solid #ddd6cc;padding:.3rem .6rem;text-align:left;font-variant-numeric:tabular-nums}section{margin-bottom:2rem}";
const esc = (s: string | number) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
export function toHtml(runs: RunView[]): string {
  const body = runs.map(block).map((b) =>
    `<section><h2>${esc(b.title)}</h2><ul>${b.lines.map((l) => `<li>${esc(l)}</li>`).join("")}</ul>` +
    (b.head && b.rows ? `<table><thead><tr>${b.head.map((h) => `<th>${esc(h)}</th>`).join("")}</tr></thead><tbody>${b.rows.map((r) => `<tr>${r.map((c) => `<td>${esc(c)}</td>`).join("")}</tr>`).join("")}</tbody></table>` : "") +
    `</section>`).join("\n");
  return `<!DOCTYPE html><html><head><meta charset="utf-8"><title>${esc(t("lab.report.title"))}</title><style>${REPORT_CSS}</style></head><body><h1>${esc(t("lab.report.title"))}</h1><p>${esc(t("lab.report.made", { date: new Date().toLocaleString() }))}</p>\n${body}\n</body></html>`;
}

function Detail({ run }: { run: RunView }) {
  switch (run.kind) {
    case "sprt": case "anchor": return <SprtCard r={run.data as SprtResult} />;
    case "league": return <LeagueTable r={run.data as LeagueResult} />;
    case "spsa": return <SpsaCard r={run.data as SpsaResult} done={false} />;
    case "epd": return <EpdCard r={run.data as EpdResult} />;
    default: {
      const b = block(run);
      return b.head && b.rows ? (
        <div className="lab-scroll">
          <table className="lab-bench"><thead><tr>{b.head.map((h) => <th key={h}>{h}</th>)}</tr></thead><tbody>{b.rows.map((r, i) => <tr key={i}>{r.map((c, k) => <td key={k} className="mono small">{c}</td>)}</tr>)}</tbody></table>
        </div>
      ) : <pre className="mono small lab-scroll">{b.lines.join("\n")}</pre>;
    }
  }
}

export function HistoryView({ onError }: { onError: (e: unknown) => void }) {
  const [runs, setRuns] = useState<RunView[]>([]);
  const [open, setOpen] = useState<number | null>(null);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [kind, setKind] = useState("");
  const [msg, setMsg] = useState("");
  const load = () => { api.labHistory(500).then(setRuns).catch(onError); };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps
  const kinds = [...new Set(runs.map((r) => r.kind))];
  const shown = runs.filter((r) => !kind || r.kind === kind);
  const chosen = () => { const c = shown.filter((r) => picked.has(r.id)); return c.length ? c : shown; };

  const exportAs = async (ext: "md" | "html") => {
    const list = chosen();
    if (!list.length) return;
    try {
      const path = await saveDialog({ defaultPath: `chessforge-lab.${ext}`, filters: [{ name: ext === "md" ? "Markdown" : "HTML", extensions: [ext] }] });
      if (!path) return;
      await api.labSaveText(path, ext === "md" ? toMarkdown(list) : toHtml(list));
      setMsg(t("lab.report.saved", { n: list.length, path }));
    } catch (e) { onError(e); }
  };
  return (
    <div className="lab-note wide">
      <h2>{t("lab.v.history")}</h2>
      <p className="small">{t("lab.hist.intro")}</p>
      <div className="row wrap">
        <select aria-label={t("lab.hist.kind")} value={kind} onChange={(e) => setKind(e.target.value)}>
          <option value="">{t("lab.hist.allKinds", { n: runs.length })}</option>
          {kinds.map((k) => <option key={k} value={k}>{t(`lab.job.k.${k}`)}</option>)}
        </select>
        <button className="btn small" disabled={!shown.length} onClick={() => exportAs("md")}><Download size={13} /> {t("lab.report.md")}</button>
        <button className="btn small" disabled={!shown.length} onClick={() => exportAs("html")}><Download size={13} /> {t("lab.report.html")}</button>
        <span className="dim small">{picked.size ? t("lab.hist.picked", { n: picked.size }) : t("lab.hist.allShown")}</span>
      </div>
      {msg && <p className="small ok">{msg}</p>}
      {!shown.length && <p className="hint">{t("lab.hist.empty")}</p>}
      <ul className="lab-hist">
        {shown.map((r) => (
          <li key={r.id} className={open === r.id ? "on" : ""}>
            <div className="row">
              <input type="checkbox" aria-label={t("lab.hist.pick", { name: r.title })} checked={picked.has(r.id)} onChange={(e) => setPicked((p) => { const x = new Set(p); if (e.target.checked) x.add(r.id); else x.delete(r.id); return x; })} />
              <button className="lab-hist-name grow" aria-expanded={open === r.id} onClick={() => setOpen(open === r.id ? null : r.id)}>
                <span className="lab-tag">{t(`lab.job.k.${r.kind}`)}</span> <b>{r.title}</b> <span className="dim small">{new Date(r.ts * 1000).toLocaleString()}</span>
              </button>
              <button className="btn icon small ghost" aria-label={t("lab.hist.delete", { name: r.title })} title={t("lab.hist.delete", { name: r.title })} onClick={() => api.labHistoryDelete(r.id).then(() => { setPicked((p) => { const x = new Set(p); x.delete(r.id); return x; }); load(); }, onError)}><Trash2 size={13} /></button>
            </div>
            {open === r.id && <Detail run={r} />}
          </li>
        ))}
      </ul>
    </div>
  );
}
