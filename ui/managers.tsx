import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { CopyPlus, Eye, FolderOpen, FlaskConical, Pencil, RefreshCw, Trash } from "lucide-react";
import { Comparison, Leaderboard, StyleDuel, SwissRounds } from "./compete";
import { api, newSpec, type Format, type BookMove, type CatalogView, type EngineProbe, type EngineSpec, type Stats, type Style, type TournamentState } from "./api";
import { boardName, engineDesc, engineName, pieceName, reasonText, styleLabel, t } from "./i18n";
import { Slider, Toggle } from "./ui";
import { BookEditor } from "./data";
import { DetectEngines, ForgeNetCard, LessonsList, NightlyCard } from "./coach";

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-");

// ---------------- engines ----------------

export function EnginesPanel({ catalog, onChange, onError }: { catalog: CatalogView; onChange: (e: EngineSpec[]) => void; onError: (e: unknown) => void }) {
  const [draft, setDraft] = useState<EngineSpec>(newSpec({ id: "", name: "" }));
  const [probe, setProbe] = useState<EngineProbe | null>(null);
  const [testing, setTesting] = useState(false);
  // External engine (UCI or XBoard): the path is the user's own binary.
  const uci = draft.backend.type !== "internal";
  const set = (x: Partial<EngineSpec>) => setDraft({ ...draft, ...x });
  const label = (id: string) => {
    const s = catalog.styles.find((x) => x.id === id);
    return s ? styleLabel(s.id, s.label) : id;
  };

  async function browse() {
    const p = await open({ multiple: false, directory: false, title: t("engines.chooseBinary") });
    if (typeof p === "string") {
      set({ backend: { type: draft.backend.type === "xboard" ? "xboard" : "uci", path: p } });
      setProbe(null);
    }
  }
  async function test() {
    if (draft.backend.type === "internal") return;
    setTesting(true);
    try {
      const r = await api.testEngine(draft.backend.path);
      setProbe(r);
      // The probe found the protocol: keep the path, switch the backend if needed.
      if (r.protocol !== draft.backend.type) set({ backend: { type: r.protocol, path: draft.backend.path } });
      if (!draft.name) set({ name: r.name, id: slug(r.name) });
    } catch (e) {
      onError(e);
    } finally {
      setTesting(false);
    }
  }
  async function save() {
    try {
      onChange(await api.saveEngine({ ...draft, id: draft.id || slug(draft.name) }));
      setDraft(newSpec({ id: "", name: "" }));
      setProbe(null);
    } catch (e) {
      onError(e);
    }
  }
  const limit = probe ? (probe.supportsElo ? "UCI_Elo" : probe.supportsSkill ? "Skill Level" : t("engines.noLimit")) : "";
  // Copy any engine (yours or a mod preset) into the form as a new one, to tweak and save.
  const clone = (e: EngineSpec) => {
    setDraft({ ...e, id: "", name: t("engines.copyOf", { name: engineName(e) }), description: engineDesc(e) || null, persona: null });
    setProbe(null);
  };
  const cloneBtn = (e: EngineSpec) => (
    <button className="btn icon small ghost" data-tip={t("engines.clone")} aria-label={t("engines.cloneX", { name: engineName(e) })} onClick={() => clone(e)}><CopyPlus size={15} /></button>
  );
  return (
    <div className="stack">
      <div className="section-title"><h3>{t("engines.configured")}</h3><span className="hint">{catalog.engines.length + catalog.presets.length}</span></div>
      <ul className="list">
        {catalog.engines.map((e) => (
          <li key={e.id} className="engine-li">
            <EngineBadge e={e} />
            <span className="col grow"><b>{engineName(e)}</b> <span className="hint mono">{e.backend.type === "uci" ? e.backend.path : t("engines.internal")} · {label(e.style)}{e.elo ? ` · ${e.elo}` : ""}{e.net ? " · Forge Net" : ""}{e.adaptive ? ` · ${t("seat.adaptiveShort")}` : ""}</span></span>
            <span className="row">
              {cloneBtn(e)}
              <button className="btn icon small ghost" aria-label={t("engines.edit", { name: e.name })} onClick={() => setDraft({ ...e })}><Pencil size={15} /></button>
              <button className="btn icon small ghost danger" aria-label={t("engines.remove", { name: e.name })} onClick={async () => onChange(await api.deleteEngine(e.id))}><Trash size={15} /></button>
            </span>
          </li>
        ))}
        {catalog.presets.map((e) => <li key={e.id} className="engine-li"><EngineBadge e={e} /><span className="col grow"><b>{engineName(e)}</b> <span className="hint">{t("engines.modPreset")} · {e.tier ? `${t(`tier.${e.tier}`)} · ` : ""}{label(e.style)}{e.elo ? ` · ${e.elo}` : ""}</span></span><span className="row">{cloneBtn(e)}<span className="tag neutral">{t("engines.mod")}</span></span></li>)}
      </ul>
      <div className="section-title"><h3>{draft.id ? t("engines.editing", { name: draft.name }) : t("engines.add")}</h3></div>
      <p className="hint">{t("engines.howTo")}</p>
      <label>{t("engines.name")} <input value={draft.name} onChange={(e) => set({ name: e.target.value })} placeholder={t("engines.namePlaceholder")} /></label>
      <label>{t("engines.description")} <input value={draft.description ?? ""} maxLength={160} onChange={(e) => set({ description: e.target.value || null })} placeholder={t("engines.descriptionPlaceholder")} /></label>
      <label>{t("engines.backend")}
        <select value={draft.backend.type} onChange={(e) => {
          const v = e.target.value;
          const path = draft.backend.type === "internal" ? "" : draft.backend.path;
          set({ backend: v === "uci" ? { type: "uci", path } : v === "xboard" ? { type: "xboard", path } : { type: "internal" } });
        }}>
          <option value="internal">{t("engines.backendInternal")}</option>
          <option value="uci">{t("engines.backendUci")}</option>
          <option value="xboard">{t("engines.backendXboard")}</option>
        </select>
      </label>
      {draft.backend.type !== "internal" && (
        <>
          <div className="row">
            <input className="grow mono" value={draft.backend.path} onChange={(e) => set({ backend: { type: draft.backend.type === "xboard" ? "xboard" : "uci", path: e.target.value } })} placeholder={t("engines.pathPlaceholder")} aria-label={t("engines.path")} />
            <button className="btn icon" data-tip={t("engines.browse")} aria-label={t("engines.browse")} onClick={browse}><FolderOpen size={16} /></button>
            <button className="btn" onClick={test} disabled={testing || !draft.backend.path}><FlaskConical size={16} /> {testing ? t("engines.testing") : t("engines.test")}</button>
          </div>
          <p className="hint">{t("engines.neverBundled")} {t(draft.backend.type === "xboard" ? "engines.xboardNote" : "engines.fairyNote")}</p>
          {probe && <p className="ok small">✔ {t("engines.probe", { name: probe.name, n: probe.options.length, limit })}</p>}
        </>
      )}
      <label>{t("seat.style")}
        <select value={draft.style} onChange={(e) => set({ style: e.target.value as Style })}>
          {catalog.styles.map((s) => <option key={s.id} value={s.id}>{styleLabel(s.id, s.label)}</option>)}
        </select>
      </label>
      {uci && ["aggressive", "defensive", "magnus", "fischer", "kasparov", "capablanca", "romantic", "positional"].includes(draft.style) && <p className="hint">{t("engines.uciStyleNote")}</p>}
      {draft.style === "unpredictable" && <Slider label={t("seat.chaos")} min={0} max={1} step={0.05} value={draft.chaos} onChange={(v) => set({ chaos: v })} format={(v) => `${Math.round(v * 100)}%`} />}
      <Toggle label={t("engines.limitElo")} checked={draft.elo != null} onChange={(v) => set({ elo: v ? 1500 : null })} />
      {draft.elo != null && <Slider label={t("seat.elo")} min={400} max={3000} step={50} value={draft.elo} onChange={(v) => set({ elo: v })} />}
      <Slider label={t("seat.timePerMove")} min={50} max={10000} step={50} value={draft.moveTimeMs} onChange={(v) => set({ moveTimeMs: v })} format={(v) => t("unit.seconds", { v: (v / 1000).toFixed(2) })} />
      <Slider label={t("seat.maxDepth")} min={0} max={30} value={draft.depth ?? 0} onChange={(v) => set({ depth: v || null })} format={(v) => (v ? String(v) : t("seat.auto"))} />
      <Toggle label={t("engines.useBook")} checked={draft.useBook} onChange={(v) => set({ useBook: v })} />
      <Toggle label={t("seat.adaptive")} checked={!!draft.adaptive} onChange={(v) => set({ adaptive: v, elo: v ? draft.elo ?? 1200 : draft.elo })} />
      {!uci && <Toggle label={t("engines.useNet")} checked={!!draft.net} onChange={(v) => set({ net: v })} />}
      {!uci && <Toggle label={t("engines.humanClock")} hint={t("engines.humanClockHint")} checked={!!draft.humanClock} onChange={(v) => set({ humanClock: v })} />}
      <Toggle label={t("engines.styleShift")} hint={t("engines.styleShiftHint")} checked={!!draft.styleShift} onChange={(v) => set({ styleShift: v })} />
      {!uci && <Toggle label={t("engines.ponder")} hint={t("engines.ponderHint")} checked={!!draft.ponder} onChange={(v) => set({ ponder: v })} />}
      <button className="btn primary" onClick={save} disabled={!draft.name || (draft.backend.type !== "internal" && !draft.backend.path)}>{t("engines.save")}</button>
      <hr className="divider" />
      <DetectEngines onChange={onChange} onError={onError} />
      <hr className="divider" />
      <SyzygyCard onError={onError} />
      <hr className="divider" />
      <ForgeNetCard catalog={catalog} onChange={onChange} onError={onError} />
      <hr className="divider" />
      <LessonsList onError={onError} />
    </div>
  );
}

/** Folder of Syzygy endgame tables for ForgeMAX. Only the path is stored; the tables
 *  are the user's own download (never bundled). */
function SyzygyCard({ onError }: { onError: (e: unknown) => void }) {
  const [path, setPath] = useState("");
  const [saved, setSaved] = useState<string | null>(null);
  useEffect(() => {
    api.settingsGet().then((s) => setPath(s.syzygyPath ?? "")).catch(onError);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  async function apply(p: string) {
    try {
      await api.settingsSet("syzygyPath", p.trim());
      setPath(p.trim());
      setSaved(p.trim() ? t("syzygy.loaded") : t("syzygy.off"));
    } catch (e) {
      setSaved(null);
      onError(e);
    }
  }
  async function browse() {
    const p = await open({ multiple: false, directory: true, title: t("syzygy.pick") });
    if (typeof p === "string") await apply(p);
  }
  return (
    <div className="stack tight">
      <div className="section-title"><h3>{t("syzygy.title")}</h3></div>
      <p className="hint">{t("syzygy.hint")}</p>
      <div className="row">
        <input className="grow mono" value={path} onChange={(e) => { setPath(e.target.value); setSaved(null); }} placeholder={t("syzygy.placeholder")} aria-label={t("syzygy.path")} />
        <button className="btn icon" data-tip={t("engines.browse")} aria-label={t("syzygy.pick")} onClick={browse}><FolderOpen size={16} /></button>
        <button className="btn" onClick={() => apply(path)}>{t("syzygy.apply")}</button>
      </div>
      {saved && <p className="ok small">✔ {saved}</p>}
    </div>
  );
}

// ---------------- tournament ----------------

export function TournamentPanel({ catalog, onError, onWatch }: { catalog: CatalogView; onError: (e: unknown) => void; onWatch: () => void }) {
  const [st, setSt] = useState<TournamentState | null>(null);
  const [boardId, setBoardId] = useState("standard");
  const [format, setFormat] = useState<Format>("roundRobin");
  const [rounds, setRounds] = useState(3);
  const [picked, setPicked] = useState<string[]>([]);
  const [gpp, setGpp] = useState(2);
  const [ms, setMs] = useState(300);
  const [maxPlies, setMaxPlies] = useState(300);
  // Games at once: off by default; when on, half the CPU threads (2..4) to start with.
  const [cpus, setCpus] = useState(2);
  const [parallel, setParallel] = useState(false);
  const [conc, setConc] = useState(2);
  useEffect(() => {
    api.tournamentMaxConcurrency().then((n) => { setCpus(n); setConc(Math.max(2, Math.min(4, Math.floor(n / 2)))); }).catch(() => undefined);
  }, []);
  useEffect(() => {
    api.tournamentStatus().then(setSt).catch(onError);
    const un = listen<TournamentState>("tournament", (e) => setSt(e.payload));
    return () => { un.then((f) => f()); };
  }, [onError]);
  const board = catalog.boards.find((b) => b.id === boardId);
  const all = [...catalog.engines, ...catalog.presets].filter((e) => board?.standard || e.backend.type === "internal");
  const twoTeam = catalog.boards.filter((b) => b.teams.length === 2 && !b.humansOnly && !b.bughouse);
  const label = (id: string) => {
    const s = catalog.styles.find((x) => x.id === id);
    return s ? styleLabel(s.id, s.label) : id;
  };
  async function start() {
    const entrants = picked.map((id, i) => {
      const e = all.find((x) => x.id === id)!;
      return { ...e, id: `${e.id}#${i}`, name: engineName(e), moveTimeMs: ms };
    });
    try {
      setSt(await api.tournamentStart({ name: t("trn.defaultName", { date: new Date().toLocaleString() }), boardId, format, entrants, gamesPerPair: gpp, maxPlies, rounds: format === "swiss" ? rounds : null, concurrency: parallel ? conc : 1 }));
    } catch (e) {
      onError(e);
    }
  }
  async function startDuel(entrants: typeof all, name: string) {
    try {
      setSt(await api.tournamentStart({ name, boardId, format: "roundRobin", entrants: entrants.map((e) => ({ ...e, moveTimeMs: ms })), gamesPerPair: gpp, maxPlies, rounds: null }));
    } catch (e) {
      onError(e);
    }
  }
  const status = st ? (st.running ? t("trn.running", { done: st.games.length, total: st.totalGames }) : st.winner ? t("trn.winner", { name: st.winner }) : t("trn.finished")) : "";
  return (
    <div className="stack">
      <Leaderboard refreshKey={st?.games.length ?? 0} onError={onError} />
      <hr className="divider" />
      <NightlyCard catalog={catalog} onError={onError} onStarted={() => api.tournamentStatus().then(setSt).catch(onError)} />
      <hr className="divider" />
      <label>{t("play.board")} <select value={boardId} onChange={(e) => { setBoardId(e.target.value); setPicked([]); }}>{twoTeam.map((b) => <option key={b.id} value={b.id}>{boardName(b.id, b.name)}</option>)}</select></label>
      <label>{t("trn.format")} <select value={format} onChange={(e) => setFormat(e.target.value as Format)}>
        <option value="roundRobin">{t("trn.roundRobin")}</option>
        <option value="knockout">{t("trn.knockout")}</option>
        <option value="swiss">{t("trn.swiss")}</option>
        <option value="gauntlet">{t("trn.gauntlet")}</option>
      </select></label>
      {format === "swiss" && <SwissRounds value={rounds} onChange={setRounds} entrants={picked.length} />}
      {format === "gauntlet" && <p className="hint">{t("trn.gauntletHint")}</p>}
      <fieldset className="fieldset">
        <legend>{t("trn.entrants")}</legend>
        {all.map((e) => (
          <label key={e.id} className="check">
            <input type="checkbox" checked={picked.includes(e.id)} onChange={(ev) => setPicked(ev.target.checked ? [...picked, e.id] : picked.filter((x) => x !== e.id))} />
            <span className="grow">{engineName(e)} <span className="hint">{label(e.style)}{e.elo ? ` · ${e.elo}` : ""}</span></span>
            {picked.includes(e.id) && <span className="tag neutral">{t("trn.seed", { n: picked.indexOf(e.id) + 1 })}</span>}
          </label>
        ))}
        <p className="hint">{t("trn.tip")}</p>
      </fieldset>
      {(format === "roundRobin" || format === "gauntlet") && <Slider label={t("trn.gamesPerPair")} min={1} max={6} value={gpp} onChange={setGpp} />}
      <Slider label={t("seat.timePerMove")} min={50} max={3000} step={50} value={ms} onChange={setMs} format={(v) => t("unit.ms", { v })} />
      <Slider label={t("trn.drawAfter")} min={60} max={600} step={20} value={maxPlies} onChange={setMaxPlies} />
      <Toggle label={t("trn.parallel")} checked={parallel} onChange={setParallel} hint={t("trn.parallelHint", { n: cpus })} />
      {parallel && <Slider label={t("trn.atOnce")} min={2} max={Math.max(2, cpus)} value={conc} onChange={setConc} />}
      <div className="row">
        <button className="btn primary" onClick={start} disabled={picked.length < 2 || !!st?.running}>{t("trn.start")}</button>
        <button className="btn danger" onClick={() => api.tournamentStop()} disabled={!st?.running}>{t("trn.stop")}</button>
        <button className="btn" onClick={onWatch} disabled={!st?.running}><Eye size={15} /> {t("live.watch")}</button>
      </div>
      {st && st.name && (
        <div className="stack">
          <div className="section-title"><h3>{st.name}</h3><span className="tag neutral">{status}</span></div>
          {(st.playing?.length ?? 0) > 1 && <p className="dim">{t("trn.playingNow", { n: st.playing.length, list: st.playing.join(" · ") })}</p>}
          {(st.playing?.length ?? 0) <= 1 && st.current && <p className="dim">{st.current}</p>}
          {st.error && <p className="error">{st.error}</p>}
          <table className="tbl">
            <thead><tr><th>{t("trn.engine")}</th><th>{t("trn.colP")}</th><th>{t("trn.colW")}</th><th>{t("trn.colD")}</th><th>{t("trn.colL")}</th><th>{t("trn.colPts")}</th></tr></thead>
            <tbody>{[...st.standings].sort((a, b) => b.points - a.points).map((s) => (
              <tr key={s.name}><td>{s.name}</td><td>{s.played}</td><td>{s.wins}</td><td>{s.draws}</td><td>{s.losses}</td><td>{s.points}</td></tr>
            ))}</tbody>
          </table>
          <Comparison st={st} />
          {st.byes.length > 0 && <p className="hint">{t("trn.byes", { list: st.byes.join(", ") })}</p>}
          <details><summary>{t("trn.games", { n: st.games.length })}</summary>
            <ul className="list small">{st.games.map((g, i) => <li key={i}>{g.round}: {g.white} – {g.black} <b>{g.result}</b> <span className="dim">{t("trn.gameLine", { reason: reasonText(g.reason), plies: g.plies })}</span></li>)}</ul>
          </details>
          {st.outDir && <p className="dim small mono">{t("trn.pgns", { dir: st.outDir })}</p>}
        </div>
      )}
      <hr className="divider" />
      <StyleDuel catalog={catalog} onStart={startDuel} disabled={!!st?.running} />
    </div>
  );
}

// ---------------- stats ----------------

export function StatsPanel({ admin, onError }: { admin: boolean; onError: (e: unknown) => void }) {
  const [s, setS] = useState<Stats | null>(null);
  const [book, setBook] = useState<BookMove[]>([]);
  const [pgn, setPgn] = useState<string | null>(null);
  const refresh = () => {
    api.stats().then(setS).catch(onError);
    api.bookHere().then(setBook).catch(onError);
  };
  useEffect(refresh, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!s) return <p className="dim">{t("common.loading")}</p>;
  const pct = (r: { games: number; wins: number; draws: number }) => r.games ? `${Math.round(((r.wins + r.draws / 2) / r.games) * 100)}%` : "–";
  return (
    <div className="stack">
      <div className="section-title"><h3>{t("db.learning")}</h3><button className="btn small" onClick={refresh}><RefreshCw size={14} /> {t("common.refresh")}</button></div>
      <div className="stat-grid">
        <div className="stat"><b>{s.totalGames}</b><span>{t("db.gamesLearned")}</span></div>
        <div className="stat"><b>{s.storedGames}</b><span>{t("db.rawKept", { cap: s.pruneCap })}</span></div>
        <div className="stat"><b>{s.bookEntries}</b><span>{t("db.bookEntries")}</span></div>
        <div className="stat"><b>{(s.dbBytes / 1024).toFixed(0)}</b><span>{t("db.kb")}</span></div>
      </div>
      <p className="hint">{t("db.honest")}</p>
      <h3>{t("db.bookHere")}</h3>
      {book.length === 0 ? <p className="dim small">{t("db.noBook")}</p> : (
        <table className="tbl"><thead><tr><th>{t("db.move")}</th><th>{t("db.games")}</th><th>{t("db.wdlMover")}</th><th>{t("db.score")}</th></tr></thead>
          <tbody>{book.map((b) => <tr key={b.uci}><td className="mono">{b.uci}</td><td>{b.games}</td><td>{b.wins}/{b.draws}/{b.losses}</td><td>{pct(b)}</td></tr>)}</tbody></table>
      )}
      <h3>{t("db.byPlayer")}</h3>
      <table className="tbl"><thead><tr><th>{t("db.seat")}</th><th>{t("play.board")}</th><th>{t("db.colG")}</th><th>{t("db.wdl")}</th><th>{t("db.score")}</th></tr></thead>
        <tbody>{s.engines.map((r) => <tr key={r.key + r.boardId}><td>{r.key}</td><td>{r.boardId}</td><td>{r.games}</td><td>{r.wins}/{r.draws}/{r.losses}</td><td>{pct(r)}</td></tr>)}</tbody></table>
      <h3>{t("db.byOpening")}</h3>
      <table className="tbl"><thead><tr><th>{t("db.opening")}</th><th>{t("db.colG")}</th><th>{t("db.wdl")}</th></tr></thead>
        <tbody>{s.openings.map((r) => <tr key={r.key + r.boardId}><td className="mono small">{r.key}</td><td>{r.games}</td><td>{r.wins}/{r.draws}/{r.losses}</td></tr>)}</tbody></table>
      <h3>{t("db.recent")}</h3>
      <ul className="list small">{s.recent.map((g) => (
        <li key={g.id}>{new Date(g.ts * 1000).toLocaleString()} · {g.boardId} · {g.seats} · <b>{g.result}</b> ({g.plies})
          <button className="btn small" onClick={async () => setPgn(await api.storedPgn(g.id))}>{t("common.pgn")}</button></li>
      ))}</ul>
      {pgn && <textarea className="mono small" readOnly rows={8} value={pgn} aria-label={t("db.storedPgn")} />}
      <PruneCap cap={s.pruneCap} onSaved={refresh} onError={onError} />
      <BookEditor onError={onError} />
      {admin && (
        <button className="btn danger" onClick={async () => {
          if (window.confirm(t("db.resetConfirm"))) setS(await api.adminResetLearning());
        }}>{t("db.reset")}</button>
      )}
    </div>
  );
}

function PruneCap({ cap, onSaved, onError }: { cap: number; onSaved: () => void; onError: (e: unknown) => void }) {
  const [v, setV] = useState(String(cap));
  return (
    <form className="row" onSubmit={async (e) => {
      e.preventDefault();
      try { await api.settingsSet("pruneCap", v); onSaved(); } catch (err) { onError(err); }
    }}>
      <label>{t("db.keepRaw")} <input type="number" min={10} value={v} onChange={(e) => setV(e.target.value)} /></label>
      <button className="btn small" type="submit">{t("common.save")}</button>
    </form>
  );
}

// ---------------- mods ----------------

export function ModsPanel({ catalog, onReload }: { catalog: CatalogView; onReload: () => void }) {
  return (
    <div className="stack">
      <div className="section-title"><h3>{t("mods.installed")}</h3><button className="btn small" onClick={onReload}><RefreshCw size={14} /> {t("mods.reload")}</button></div>
      <p className="hint">{t("mods.howTo", { dir: catalog.userModsDir })}</p>
      <ul className="list">
        {catalog.mods.map((m) => (
          <li key={m.id + m.path} className="col">
            <b>{m.name}</b> <span className="dim small">{m.id} {m.version} {m.author && `· ${m.author}`}</span>
            {m.description && <span className="small">{m.description}</span>}
            <span className="small dim">{m.content.join(" · ")}</span>
            {m.errors.map((e, i) => <span key={i} className="error small">⚠ {e}</span>)}
          </li>
        ))}
        {catalog.mods.length === 0 && <li className="dim">{t("mods.none")}</li>}
      </ul>
      <h3>{t("mods.pieces")}</h3>
      <ul className="list small">{catalog.pieces.map((p) => (
        <li key={p.id}><b>{pieceName(p.id, p.name)}</b> ({p.symbol}) · {t("mods.value", { v: p.value })}{p.royal ? ` · ${t("mods.royal")}` : ""}{p.effect !== "normalCapture" ? ` · ${p.effect}` : ""}{p.description ? ` — ${p.description}` : ""}</li>
      ))}</ul>
    </div>
  );
}

/** A small avatar for an engine: its initial on a colour from its style, with a strength bar. */
function EngineBadge({ e }: { e: EngineSpec }) {
  const hue: Record<string, number> = { default: 215, aggressive: 0, defensive: 140, human: 35, unpredictable: 285 };
  const h = hue[e.style] ?? 215;
  const strength = e.elo ? Math.min(1, Math.max(0.05, (e.elo - 400) / 2600)) : 1;
  return (
    <span className="engine-badge" style={{ ["--eh" as string]: String(h) }} aria-hidden>
      <span className="engine-initial">{(e.name.trim()[0] ?? "?").toUpperCase()}</span>
      <span className="engine-bar"><span style={{ width: `${Math.round(strength * 100)}%` }} /></span>
    </span>
  );
}
