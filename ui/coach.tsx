// Engine-side extras: engines already installed on this PC, Forge Net (a small
// network trained here), lessons you taught the engine, and the nightly tournament.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Brain, GraduationCap, Moon, Search, Trash } from "lucide-react";
import { api, newSpec, type CatalogView, type EngineSpec, type FoundEngine, type Lesson, type NetStatus, type NightlyConfig } from "./api";
import { engineName, t } from "./i18n";
import { Slider, Toggle } from "./ui";

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

/** Find engines the user already installed (nothing is downloaded or bundled). */
export function DetectEngines({ onChange, onError }: { onChange: (e: EngineSpec[]) => void; onError: (e: unknown) => void }) {
  const [found, setFound] = useState<FoundEngine[] | null>(null);
  const [busy, setBusy] = useState(false);
  const add = async (f: FoundEngine) => {
    try {
      const probe = await api.testEngine(f.path);
      onChange(await api.saveEngine(newSpec({ id: slug(probe.name) || slug(f.name), name: probe.name || f.name, backend: { type: "uci", path: f.path } })));
      setFound((old) => old?.filter((x) => x.path !== f.path) ?? null);
    } catch (e) { onError(e); }
  };
  return (
    <div className="stack tight">
      <div className="section-title"><h3><Search size={16} /> {t("detect.title")}</h3></div>
      <p className="hint">{t("detect.hint")}</p>
      <div className="row">
        <button className="btn small" disabled={busy} onClick={async () => {
          setBusy(true);
          try { setFound(await api.detectEngines()); } catch (e) { onError(e); } finally { setBusy(false); }
        }}>{busy ? t("detect.searching") : t("detect.search")}</button>
        <button className="btn small ghost" onClick={() => openUrl("https://stockfishchess.org/download/").catch(onError)}>{t("detect.getStockfish")}</button>
      </div>
      {found && (found.length === 0 ? <p className="hint">{t("detect.none")}</p> : (
        <ul className="list">
          {found.map((f) => (
            <li key={f.path}>
              <span className="col grow"><b>{f.name}</b> <span className="hint mono">{f.path}</span></span>
              <button className="btn small primary" onClick={() => add(f)}>{t("detect.add")}</button>
            </li>
          ))}
        </ul>
      ))}
    </div>
  );
}

/** Train Forge Net from self-play and make an engine that uses it. */
export function ForgeNetCard({ catalog, onChange, onError }: { catalog: CatalogView; onChange: (e: EngineSpec[]) => void; onError: (e: unknown) => void }) {
  const [st, setSt] = useState<NetStatus | null>(null);
  const [games, setGames] = useState(200);
  const [epochs, setEpochs] = useState(12);
  useEffect(() => {
    api.netStatus().then(setSt).catch(onError);
    const un = listen<NetStatus>("net", (e) => setSt(e.payload));
    return () => { un.then((f) => f()); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const hasEngine = catalog.engines.some((e) => e.net);
  const pct = st ? (st.phase === "games" ? st.gamesDone / Math.max(1, st.gamesTotal) : st.phase === "training" ? st.epoch / Math.max(1, st.epochs) : 1) : 0;
  return (
    <div className="stack tight">
      <div className="section-title"><h3><Brain size={16} /> {t("net.title")}</h3><span className="hint" tabIndex={0} data-tip={t("net.honest")}>ⓘ</span></div>
      <p className="hint">{t("net.hint")}</p>
      {st?.running ? (
        <>
          <progress max={1} value={pct} aria-label={t("net.progress")} />
          <p className="small">{st.phase === "games" ? t("net.games", { done: st.gamesDone, total: st.gamesTotal, samples: st.samples.toLocaleString() })
            : t("net.training", { epoch: st.epoch, epochs: st.epochs, loss: st.loss.toFixed(4) })}</p>
          <button className="btn small" onClick={() => api.netStop().catch(onError)}>{t("net.stop")}</button>
        </>
      ) : (
        <>
          <Slider label={t("net.gamesLabel")} min={20} max={1000} step={20} value={games} onChange={setGames} />
          <Slider label={t("net.epochsLabel")} min={2} max={40} value={epochs} onChange={setEpochs} />
          <div className="row">
            <button className="btn small primary" onClick={async () => { try { setSt(await api.netTrain(games, epochs)); } catch (e) { onError(e); } }}>{st?.trained ? t("net.retrain") : t("net.train")}</button>
            {st?.trained && !hasEngine && (
              <button className="btn small" onClick={async () => {
                try { onChange(await api.saveEngine(newSpec({ id: "forge-net", name: "Forge Net", net: true, moveTimeMs: 1000 }))); } catch (e) { onError(e); }
              }}>{t("net.makeEngine")}</button>
            )}
            {st?.trained && <button className="btn small ghost danger" onClick={async () => { try { setSt(await api.netDelete()); } catch (e) { onError(e); } }}>{t("net.delete")}</button>}
          </div>
          {st && <p className="hint small">{st.phase === "done" ? t("net.done", { loss: st.loss.toFixed(4), samples: st.samples.toLocaleString() })
            : st.phase === "stopped" ? t("net.stopped") : st.phase === "error" ? `${t("net.failed")} ${st.error ?? ""}` : st.trained ? t("net.ready") : t("net.none")}</p>}
        </>
      )}
    </div>
  );
}

/** Moves you taught the engine (one per position). */
export function LessonsList({ onError }: { onError: (e: unknown) => void }) {
  const [list, setList] = useState<Lesson[] | null>(null);
  useEffect(() => { api.lessonsList().then(setList).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="stack tight">
      <div className="section-title"><h3><GraduationCap size={16} /> {t("lesson.title")}</h3><span className="hint">{list?.length ?? 0}</span></div>
      <p className="hint">{t("lesson.hint")}</p>
      {list && list.length > 0 && (
        <ul className="list">
          {list.slice(0, 50).map((l) => (
            <li key={`${l.boardId}:${l.pos}`}>
              <span className="col grow"><b>{l.san}</b> <span className="hint mono">{l.fen || l.pos}</span></span>
              <button className="btn icon small ghost danger" aria-label={t("lesson.forget", { san: l.san })} onClick={async () => { try { setList(await api.lessonDelete(l.boardId, l.pos)); } catch (e) { onError(e); } }}><Trash size={15} /></button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Once a day at a chosen hour, a round-robin between the chosen engines (Elo leaderboard). */
export function NightlyCard({ catalog, onError, onStarted }: { catalog: CatalogView; onError: (e: unknown) => void; onStarted: () => void }) {
  const [cfg, setCfgState] = useState<NightlyConfig | null>(null);
  const [last, setLast] = useState<number | null>(null);
  // Latest config, so quick successive clicks build on each other.
  const ref = useRef<NightlyConfig | null>(null);
  const setCfg = (c: NightlyConfig) => { ref.current = c; setCfgState(c); };
  useEffect(() => { api.nightlyGet().then((v) => { setCfg(v.config); setLast(v.lastDay); }).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!cfg) return null;
  const engines = [...catalog.engines, ...catalog.presets].filter((e) => e.backend.type === "internal" || e.backend.type === "uci");
  const save = async (patch: (c: NightlyConfig) => Partial<NightlyConfig>) => {
    const cur = ref.current ?? cfg;
    const next = { ...cur, ...patch(cur), tzOffsetMin: new Date().getTimezoneOffset() };
    // Switching on needs two engines (the core refuses otherwise): keep it off until then.
    if (next.enabled && next.engines.length < 2) next.enabled = false;
    setCfg(next);
    try { const v = await api.nightlySet(next); setLast(v.lastDay); } catch (e) { onError(e); }
  };
  const toggle = (id: string) => save((c) => ({ engines: c.engines.includes(id) ? c.engines.filter((x) => x !== id) : [...c.engines, id] }));
  const lastText = last === null ? t("nightly.never") : new Date((last * 86400 + cfg.tzOffsetMin * 60) * 1000).toLocaleDateString();
  return (
    <div className="stack tight">
      <div className="section-title"><h3><Moon size={16} /> {t("nightly.title")}</h3></div>
      <p className="hint">{t("nightly.hint")}</p>
      {cfg.engines.length < 2 && <p className="hint small">{t("nightly.needTwo")}</p>}
      <Toggle label={t("nightly.enabled")} checked={cfg.enabled} onChange={(v) => save(() => ({ enabled: v }))} />
      <Slider label={t("nightly.hour")} min={0} max={23} value={cfg.hour} onChange={(v) => save(() => ({ hour: v }))} format={(v) => `${String(v).padStart(2, "0")}:00`} />
      <Slider label={t("nightly.time")} min={100} max={3000} step={100} value={cfg.moveTimeMs} onChange={(v) => save(() => ({ moveTimeMs: v }))} format={(v) => t("unit.seconds", { v: (v / 1000).toFixed(1) })} />
      <div className="chips" role="group" aria-label={t("nightly.engines")}>
        {engines.map((e) => <button key={e.id} className="chip" aria-pressed={cfg.engines.includes(e.id)} onClick={() => toggle(e.id)}>{engineName(e)}</button>)}
      </div>
      <div className="row">
        <button className="btn small" disabled={cfg.engines.length < 2} onClick={async () => { try { await api.nightlyRunNow(); setLast(Math.floor((Date.now() / 1000 - cfg.tzOffsetMin * 60) / 86400)); onStarted(); } catch (e) { onError(e); } }}>{t("nightly.runNow")}</button>
        <span className="hint small">{t("nightly.last", { day: lastText })}</span>
      </div>
    </div>
  );
}
