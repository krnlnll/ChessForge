// Shared pieces of the Engine Lab's part-two views: the job queue hook and cards,
// the configuration and opening-plan pickers, and a small board drawn from a FEN.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, Square, X } from "lucide-react";
import { api, type BookInfo, type BookPlan, type JobView, type LabProfile, type LabView, type MarginSpec, type SearchFeatures } from "./api";
import { outlineFor, svgInner } from "./geometry";
import { t } from "./i18n";

export const num = (n: number) => Math.round(n).toLocaleString();
export const signed = (n: number, digits = 0) => `${n >= 0 ? "+" : "−"}${Math.abs(n).toFixed(digits)}`;

/** The on/off switches of the search, in the order the Lab lists them. */
export const SWITCH_KEYS = [
  "pvs", "aspiration", "lmr", "nullMove", "futility", "reverseFutility", "lateMovePruning", "iir", "historyMalus", "losingCaptures", "checkExtension", "smartTime",
  "countermove", "contHistory", "correction", "singular", "probcut", "hangingPrune",
  "see", "captureHistory", "razoring", "mateDistance", "recaptureExt", "pawn7Ext", "lmrLog", "nullVerify", "qChecks", "evalCache",
] as const satisfies readonly (keyof SearchFeatures)[];
export type SwitchKey = (typeof SWITCH_KEYS)[number];
/** Note id of a switch (the Lab's notes use "lmp" for late move pruning). */
export const noteOf = (k: string) => (k === "lateMovePruning" ? "lmp" : k);

/** Every Lab job, refreshed once a second while a view that shows them is open. */
export function useJobs(): JobView[] {
  const [jobs, setJobs] = useState<JobView[]>([]);
  useEffect(() => {
    let alive = true;
    const tick = () => api.labJobs().then((j) => { if (alive) setJobs(j); }).catch(() => undefined);
    tick();
    const id = window.setInterval(tick, 1000);
    return () => { alive = false; window.clearInterval(id); };
  }, []);
  return jobs;
}

/** Jobs of some kinds, newest first, each with its progress and a stop button. */
export function JobList({ jobs, kinds, render, onError }: { jobs: JobView[]; kinds: string[]; render: (j: JobView) => ReactNode; onError: (e: unknown) => void }) {
  const mine = jobs.filter((j) => kinds.includes(j.kind)).slice().reverse();
  if (!mine.length) return null;
  return (
    <div className="lab-jobs">
      {mine.map((j) => (
        <section key={j.id} className={`lab-job s-${j.state}`}>
          <header className="row">
            <b>{t(`lab.job.k.${j.kind}`)}</b> <span className="grow dim small">{j.title}</span>
            <span className="lab-tag">{t(`lab.job.${j.state}`)}</span>
            {(j.state === "running" || j.state === "queued") && (
              <button className="btn icon small ghost" title={t("lab.job.stop")} aria-label={t("lab.job.stop")} onClick={() => api.labJobCancel(j.id).catch(onError)}><Square size={13} /></button>
            )}
          </header>
          {(j.state === "running" || j.state === "queued") && (
            <div className="lab-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(j.progress * 100)} aria-label={j.title}>
              <span style={{ width: `${Math.max(2, j.progress * 100)}%` }} />
            </div>
          )}
          {j.error && <p className="error small">{j.error}</p>}
          {j.result != null && render(j)}
        </section>
      ))}
    </div>
  );
}

/** Where a configuration comes from in a picker. */
export type ConfigSource = "current" | "defaults" | "classic" | `profile:${string}` | "custom";

export interface ConfigChoice { source: ConfigSource; features: SearchFeatures; book: BookPlan | null; name: string }

export function choiceFrom(source: ConfigSource, lab: LabView, profiles: LabProfile[], custom?: SearchFeatures): ConfigChoice {
  const f = lab.features;
  const hw = { threads: 1, hashMb: f.hashMb };
  if (source === "defaults") return { source, features: { ...lab.defaults, ...hw }, book: null, name: t("lab.cfg.defaults") };
  if (source === "classic") return { source, features: { ...lab.classic, ...hw }, book: null, name: t("lab.cfg.classic") };
  if (source === "custom") return { source, features: { ...(custom ?? f), ...hw }, book: null, name: t("lab.cfg.custom") };
  if (source.startsWith("profile:")) {
    const p = profiles.find((x) => `profile:${x.id}` === source);
    if (p) return { source, features: { ...p.features, ...hw }, book: p.book, name: p.name };
  }
  return { source: "current", features: { ...f, ...hw }, book: null, name: t("lab.cfg.current") };
}

/** Pick a configuration: the Lab's current one, defaults, classic, a saved one, or switches set by hand. */
export function ConfigPicker({ label, value, onChange, lab, profiles }: { label: string; value: ConfigChoice; onChange: (c: ConfigChoice) => void; lab: LabView; profiles: LabProfile[] }) {
  const [open, setOpen] = useState(false);
  const set = (patch: Partial<SearchFeatures>) => onChange({ ...value, source: "custom", name: t("lab.cfg.custom"), features: { ...value.features, ...patch } });
  return (
    <fieldset className="lab-config">
      <legend>{label}</legend>
      <select value={value.source} aria-label={label} onChange={(e) => onChange(choiceFrom(e.target.value as ConfigSource, lab, profiles, value.features))}>
        <option value="current">{t("lab.cfg.current")}</option>
        <option value="defaults">{t("lab.cfg.defaults")}</option>
        <option value="classic">{t("lab.cfg.classic")}</option>
        {profiles.map((p) => <option key={p.id} value={`profile:${p.id}`}>{p.name}{p.source !== "you" ? ` · ${t("lab.cfg.fromMod")}` : ""}</option>)}
        <option value="custom">{t("lab.cfg.custom")}</option>
      </select>
      <button className="lab-disclose" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? <ChevronDown size={13} /> : <ChevronRight size={13} />} {t("lab.cfg.edit", { on: SWITCH_KEYS.filter((k) => value.features[k]).length, all: SWITCH_KEYS.length })}</button>
      {open && (
        <div className="lab-switch-grid">
          {SWITCH_KEYS.map((k) => (
            <label key={k} className="lab-check" title={t(`lab.risk.${k}`)}><input type="checkbox" checked={!!value.features[k]} onChange={(e) => set({ [k]: e.target.checked } as Partial<SearchFeatures>)} /> {t(`lab.n.${noteOf(k)}`)}</label>
          ))}
          <MarginInputs specs={lab.marginSpecs} value={value.features} onChange={(margins) => set({ margins })} />
        </div>
      )}
    </fieldset>
  );
}

export function MarginInputs({ specs, value, onChange }: { specs: MarginSpec[]; value: SearchFeatures; onChange: (m: SearchFeatures["margins"]) => void }) {
  return (
    <div className="lab-margins">
      {specs.map((s) => (
        <label key={s.key} className="lab-margin">
          <span>{t(`lab.mg.${s.key}`)}</span>
          <input type="number" min={s.min} max={s.max} step={s.step} value={value.margins[s.key]}
            onChange={(e) => { const v = Number(e.target.value); if (Number.isFinite(v)) onChange({ ...value.margins, [s.key]: Math.min(s.max, Math.max(s.min, Math.round(v))) }); }} />
        </label>
      ))}
    </div>
  );
}

/** The books, loaded once per view. */
export function useBooks(onError: (e: unknown) => void): [BookInfo[], () => void] {
  const [books, setBooks] = useState<BookInfo[]>([]);
  const load = () => { api.booksList().then(setBooks).catch(onError); };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps
  return [books, load];
}

export function useProfiles(onError: (e: unknown) => void): [LabProfile[], () => void] {
  const [p, setP] = useState<LabProfile[]>([]);
  const load = () => { api.labProfiles().then(setP).catch(onError); };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps
  return [p, load];
}

export const defaultPlan = (book = "named"): BookPlan => ({ book, pick: "any", line: null, maxPlies: 8 });

/** Choose a book, which of its lines, and for how many plies. */
export function BookPlanPicker({ value, onChange, books, label, onError }: { value: BookPlan; onChange: (p: BookPlan) => void; books: BookInfo[]; label: string; onError: (e: unknown) => void }) {
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => {
    if (value.pick !== "line") return;
    api.booksLines(value.book).then((l) => setNames(l.map((x) => x.name))).catch(onError);
  }, [value.book, value.pick, onError]);
  return (
    <fieldset className="lab-config">
      <legend>{label}</legend>
      <div className="row wrap">
        <select aria-label={t("lab.book.book")} value={value.book} onChange={(e) => onChange({ ...value, book: e.target.value, line: null, pick: value.pick === "line" ? "any" : value.pick })}>
          {books.map((b) => <option key={b.id} value={b.id}>{b.builtin ? t(`lab.book.builtin.${b.id}`) : b.name} ({num(b.lines)})</option>)}
        </select>
        <select aria-label={t("lab.book.pick")} value={value.pick} onChange={(e) => onChange({ ...value, pick: e.target.value as BookPlan["pick"], line: null })}>
          {(["any", "sound", "gambits", "credited", "creators", "line"] as const).map((p) => <option key={p} value={p}>{t(`lab.book.pick.${p}`)}</option>)}
        </select>
        <label className="lab-margin"><span>{t("lab.book.plies")}</span>
          <input type="number" min={1} max={60} value={value.maxPlies} onChange={(e) => onChange({ ...value, maxPlies: Math.min(60, Math.max(1, Number(e.target.value) || 1)) })} />
        </label>
      </div>
      {value.pick === "line" && (
        <select aria-label={t("lab.book.line")} value={value.line ?? ""} onChange={(e) => onChange({ ...value, line: e.target.value || null })}>
          <option value="">{t("lab.book.chooseLine")}</option>
          {names.map((n, i) => <option key={`${n}${i}`} value={n}>{n}</option>)}
        </select>
      )}
    </fieldset>
  );
}

const IDS: Record<string, string> = { p: "pawn", n: "knight", b: "bishop", r: "rook", q: "queen", k: "king" };
const WHITE = "#f4f1ea", BLACK = "#2a2724";

/** An 8 x 8 board from a FEN, with optional arrows (from, to as "e2"), White at the bottom. */
export function FenBoard({ fen, arrows = [], art, size = 280, label }: { fen: string; arrows?: { from: string; to: string; tone?: "main" | "alt" | "dim"; n?: number }[]; art: (id: string) => string | null; size?: number; label: string }) {
  const cells = useMemo(() => {
    const out: (string | null)[] = [];
    for (const row of (fen.split(" ")[0] ?? "").split("/")) {
      for (const ch of row) {
        if (/\d/.test(ch)) for (let i = 0; i < Number(ch); i++) out.push(null);
        else out.push(ch);
      }
    }
    return out.length === 64 ? out : Array<string | null>(64).fill(null);
  }, [fen]);
  const S = 40;
  const at = (sq: string): [number, number] => [(sq.charCodeAt(0) - 97) * S + S / 2, (8 - Number(sq[1])) * S + S / 2];
  return (
    <svg className="fen-board" viewBox={`0 0 ${8 * S} ${8 * S}`} width={size} height={size} role="img" aria-label={label}>
      <defs>
        {(["main", "alt", "dim"] as const).map((k) => <marker key={k} id={`fb-${k}`} viewBox="0 0 10 10" refX="6" refY="5" markerWidth="4" markerHeight="4" orient="auto"><path d="M0,0 L10,5 L0,10 z" className={`fb-head ${k}`} /></marker>)}
      </defs>
      {cells.map((c, i) => {
        const x = (i % 8) * S, y = Math.floor(i / 8) * S;
        const dark = ((i % 8) + Math.floor(i / 8)) % 2 === 1;
        const id = c ? IDS[c.toLowerCase()] : undefined;
        const markup = id ? art(id) : null;
        const white = !!c && c === c.toUpperCase();
        return (
          <g key={i}>
            <rect x={x} y={y} width={S} height={S} className={dark ? "sq dark" : "sq light"} />
            {c && (markup
              ? <svg x={x + 2} y={y + 2} width={S - 4} height={S - 4} viewBox="0 0 100 100" style={{ color: white ? WHITE : BLACK, ["--pc-outline" as string]: outlineFor(white ? WHITE : BLACK) }} dangerouslySetInnerHTML={{ __html: svgInner(markup) }} />
              : <text x={x + S / 2} y={y + S * 0.7} textAnchor="middle" className="fb-letter">{c}</text>)}
          </g>
        );
      })}
      {arrows.map((a, i) => {
        const [x1, y1] = at(a.from), [x2, y2] = at(a.to);
        const tone = a.tone ?? "main";
        return (
          <g key={i}>
            <line x1={x1} y1={y1} x2={x2} y2={y2} className={`fb-arrow ${tone}`} markerEnd={`url(#fb-${tone})`} />
            {a.n !== undefined && <text x={(x1 + x2) / 2} y={(y1 + y2) / 2 - 4} textAnchor="middle" className="fb-num">{a.n}</text>}
          </g>
        );
      })}
    </svg>
  );
}

/** A dismissable one-line note. */
export function Note({ text, onClose }: { text: string; onClose: () => void }) {
  return <p className="lab-note-line small">{text} <button className="btn icon small ghost" aria-label={t("common.close")} onClick={onClose}><X size={12} /></button></p>;
}

/** Fill the SPRT / league settings with sensible defaults. */
/** Guidance on games at once: a strength reading needs a core per game. */
export function WorkersNote({ workers, cores }: { workers: number; cores: number }) {
  const n = workers || Math.min(5, Math.max(1, cores - 1));
  if (n > cores) return <p className="error small" role="alert">{t("lab.match.workersOver", { n, c: cores })}</p>;
  if (n > 5) return <p className="hint small">{t("lab.match.workersMany", { n })}</p>;
  return <p className="hint small">{t("lab.match.workersAuto", { n })}</p>;
}

export const defaultMatch = (): import("./api").MatchSettings => ({ ms: 60, nodes: 0, openings: defaultPlan(), maxGames: 400, workers: 0, elo0: 0, elo1: 15, seed: 1 });
