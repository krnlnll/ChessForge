import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { Archive, ArchiveRestore, GraduationCap, Shuffle } from "lucide-react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { api, errText, type LicenseStatus } from "./api";
import type { Prefs } from "./App";
import { outlineFor, svgInner } from "./geometry";
import { LANGS, t, tx, type Lang, errorText } from "./i18n";
import type { PieceSet } from "./pieceSets";
import { CUSTOM_KEYS, randomMono, type CustomColors, type Layer, type ThemePreset } from "./themes";
import { Accordion, Pick, Slider, Toggle } from "./ui";
import { ProfilesSettings, ViewSettings } from "./platform";
import { DeveloperSettings } from "./guide";
import { AdsSettings } from "./ads";
import { tourSignal } from "./Tutorial";
import { RELEASES_REPO, checkForUpdate, type UpdateInfo } from "./update";
import { CHANGELOG } from "./changelog";
import { AutoBackupCard, SyncCard } from "./keeper";
import { openWidget } from "./widget";
import { playMoveSound, SOUND_PROFILES, type SoundProfile } from "./sound";
import { VisualSettings } from "./visual";

const WHITE = "#f4f1e8";
const BLACK = "#23232b";

export const themeName = (th: ThemePreset) => (th.source ? `${th.name}` : tx(`theme.${th.layer}.${th.id}`, th.name));
export const setName = (s: PieceSet) => (s.source ? s.name : tx(`pset.${s.id}.name`, s.name));
const setDesc = (s: PieceSet) => (s.source ? s.description : tx(`pset.${s.id}.desc`, s.description));

function SetPreview({ set, fallback }: { set: PieceSet; fallback: PieceSet }) {
  const cells: [string, string][] = [["king", WHITE], ["knight", WHITE], ["queen", BLACK], ["pawn", BLACK]];
  return (
    <div className="piece-strip" aria-hidden>
      {cells.map(([p, c], k) => (
        <div key={p} style={{ background: k % 2 ? "var(--sq-dark)" : "var(--sq-light)", color: c, ["--pc-outline" as string]: outlineFor(c) } as CSSProperties}>
          <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(set.svgs[p] ?? fallback.svgs[p] ?? "") }} />
        </div>
      ))}
    </div>
  );
}

function ThemePreview({ th }: { th: ThemePreset }) {
  const v = th.vars as CSSProperties;
  if (th.layer === "board") {
    return (
      <div className="mini-board" style={{ ...v, gridTemplateColumns: "repeat(4, 1fr)", border: "3px solid var(--sq-border)" } as CSSProperties} aria-hidden>
        {Array.from({ length: 16 }, (_, i) => <div key={i} style={{ background: (i % 4 + Math.floor(i / 4)) % 2 ? "var(--sq-dark)" : "var(--sq-light)" }} />)}
      </div>
    );
  }
  if (th.layer === "buttons") {
    return (
      <div style={{ ...v, display: "flex", gap: 6, padding: 8 } as CSSProperties} aria-hidden>
        <span className="btn small" tabIndex={-1}>{t("preview.sample")}</span><span className="btn small primary" tabIndex={-1}>{t("preview.go")}</span>
      </div>
    );
  }
  return (
    <div style={{ ...v, width: "100%", height: "100%", background: "var(--bg)", padding: 10, display: "flex", alignItems: "flex-end" } as CSSProperties} aria-hidden>
      <div style={{ background: "var(--panel-bg)", border: "1px solid var(--panel-border)", borderRadius: 6, padding: "4px 8px", font: "600 12px var(--font-display)", color: "var(--text)" }}>
        {t("preview.sample")} <span style={{ color: "var(--accent)" }}>●</span>
      </div>
    </div>
  );
}

/** Theme layers, piece sets and custom colours. Used by the Themes drawer and Settings → Appearance. */
export function Appearance({ themes, sets, prefs, setPrefs }: { themes: ThemePreset[]; sets: PieceSet[]; prefs: Prefs; setPrefs: (p: Partial<Prefs>) => void }) {
  const row = (layer: Layer, title: string) => (
    <div className="stack">
      <div className="section-title"><h3>{title}</h3></div>
      <div className="cards" role="group" aria-label={title}>
        {themes.filter((th) => th.layer === layer).map((th) => (
          <Pick key={th.id} selected={prefs.theme[layer] === th.id} title={themeName(th)} sub={th.source ? t("appear.fromMod") : undefined} preview={<ThemePreview th={th} />}
            onClick={() => setPrefs({ theme: { ...prefs.theme, [layer]: th.id } })} />
        ))}
      </div>
    </div>
  );
  const custom = prefs.custom;
  const setCustom = (k: keyof CustomColors, v: string | undefined) => {
    const next = { ...custom };
    if (v) next[k] = v; else delete next[k];
    setPrefs({ custom: next });
  };
  const current = (k: string) => getComputedStyle(document.documentElement).getPropertyValue(k).trim();
  const labels: Record<(typeof CUSTOM_KEYS)[number], string> = { "--accent": t("appear.accent"), "--sq-light": t("appear.lightSquares"), "--sq-dark": t("appear.darkSquares") };
  return (
    <>
      <div className="row wrap appear-shuffle">
        <button className="btn small" onClick={() => setPrefs({ ...randomMono(), custom: {} })} data-tip={t("appear.shuffleHint")}><Shuffle size={14} /> {t("appear.shuffle")}</button>
        <span className="hint small">{t("appear.shuffleNote")}</span>
      </div>
      <div className="stack">
        <div className="section-title"><h3>{t("appear.pieceSet")}</h3><span className="hint">{t("appear.setsCount", { n: sets.length })}</span></div>
        <div className="cards" data-tour="piece-sets" role="group" aria-label={t("appear.pieceSet")}>
          {sets.map((s) => (
            <Pick key={s.id} wide selected={prefs.pieceSet === s.id} title={s.source ? t("appear.modName", { name: s.name }) : setName(s)} sub={setDesc(s)} preview={<SetPreview set={s} fallback={sets[0]} />}
              onClick={() => { setPrefs({ pieceSet: s.id }); tourSignal("pieceset"); }} />
          ))}
        </div>
      </div>
      {row("background", t("appear.background"))}
      {row("board", t("appear.board"))}
      {row("buttons", t("appear.buttons"))}
      <div className="stack">
        <div className="section-title"><h3>{t("appear.custom")}</h3>
          {Object.keys(custom).length > 0 && <button className="btn small ghost" onClick={() => setPrefs({ custom: {} })}>{t("common.reset")}</button>}
        </div>
        <div className="row wrap" style={{ gap: "var(--sp-5)" }}>
          {CUSTOM_KEYS.map((k) => {
            const v = custom[k] ?? (/^#[0-9a-f]{6}$/i.test(current(k)) ? current(k) : "#808080");
            return (
              <label key={k} style={{ alignItems: "flex-start" }}>{labels[k]}
                <input type="color" value={v} onChange={(e) => setCustom(k, e.target.value)} />
              </label>
            );
          })}
        </div>
        <p className="hint">{t("appear.customHint")}</p>
      </div>
    </>
  );
}

type Section = "language" | "appearance" | "visual" | "board" | "gameplay" | "view" | "profiles" | "data" | "dev" | "ads" | "tutorial" | "about";

// Words each section is found by in the settings search (besides its title).
const FIND: Record<string, string[]> = {
  language: ["set.languageHint"],
  appearance: ["set.timeTheme", "appear.pieceSet", "appear.custom"],
  visual: ["vis.animated", "vis.particles", "vis.focus", "vis.table", "vis.zoom", "vis.env", "vis.cam", "vis.music", "vis.eink", "keys.title", "keys.palette"],
  board: ["set.board3d", "set.split", "set.animation", "set.showLegal", "set.coords", "set.colorblind", "set.speakMoves", "set.maxContrast", "set.sounds", "set.soundProfile", "set.markWith", "set.bestMove"],
  gameplay: ["set.engineDelay", "set.analysisTime", "set.liveAnalysis", "set.reviewTime"],
  view: ["widget.title"],
  profiles: [],
  data: ["set.checkUpdates", "backup.title"],
  dev: [],
  ads: [],
  tutorial: ["set.replay"],
  about: ["whatsNew.title", "set.adminKey"],
};

export function SettingsPanel({ themes, sets, prefs, setPrefs, license, setLicense, onError, onUpdate, onReplayTour, focus, onResetPrefs }: {
  themes: ThemePreset[]; sets: PieceSet[]; prefs: Prefs; setPrefs: (p: Partial<Prefs>) => void; license: LicenseStatus | null;
  setLicense: (l: LicenseStatus) => void; onError: (e: unknown) => void; onUpdate: (u: UpdateInfo) => void; onReplayTour: () => void; focus?: Section;
  /** Put every display setting back to its default (games and data stay). */ onResetPrefs: () => void;
}) {
  const [q, setQ] = useState("");
  const [s, setS] = useState<Record<string, string>>({});
  const [key, setKey] = useState("");
  const [msg, setMsg] = useState("");
  const [version, setVersion] = useState("");
  const [open, setOpen] = useState<Section | null>(focus ?? "appearance");
  useEffect(() => { if (focus) setOpen(focus); }, [focus]);
  useEffect(() => {
    api.settingsGet().then(setS).catch(onError);
    api.version().then(setVersion).catch(() => undefined);
  }, [onError]);
  const save = async (k: string, v: string) => {
    try { await api.settingsSet(k, v); setS((o) => ({ ...o, [k]: v })); } catch (e) { onError(e); }
  };
  const words = q.trim().toLowerCase();
  const sec = (id: Section, title: string, body: ReactNode) => {
    if (words && ![title, ...FIND[id].map((k) => t(k))].join(" ").toLowerCase().includes(words)) return null;
    return (
      <Accordion id={`set-${id}`} title={title} open={!!words || open === id} onToggle={() => setOpen(open === id ? null : id)}>
        <div className="stack">{body}</div>
      </Accordion>
    );
  };
  const chip = (k: keyof Prefs, label: string) => (
    <button className="chip" aria-pressed={!!prefs[k]} onClick={() => setPrefs({ [k]: !prefs[k] } as Partial<Prefs>)}>{label}</button>
  );
  const secs = (v: number) => t("unit.seconds", { v: (v / 1000).toFixed(1) });
  return (
    <div>
      <div className="row settings-find">
        <input type="search" className="grow" value={q} placeholder={t("set.search")} aria-label={t("set.search")}
          onChange={(e) => { setQ(e.target.value); if (e.target.value) void api.challengeUsed("settingsSearch").catch(() => undefined); }} />
        <button className="btn small" onClick={() => { if (window.confirm(t("set.resetConfirm"))) onResetPrefs(); }}>{t("set.reset")}</button>
      </div>
      {sec("language", t("set.language"), <>
        <div className="chips" role="radiogroup" aria-label={t("set.language")}>
          {LANGS.map((l) => (
            <button key={l.id} className="chip" role="radio" aria-checked={prefs.lang === l.id} lang={l.id}
              onClick={() => setPrefs({ lang: l.id as Lang })}>{l.name}</button>
          ))}
        </div>
        <p className="hint">{t("set.languageHint")}</p>
      </>)}
      {sec("appearance", t("set.appearance"), <>
        <Toggle label={t("set.timeTheme")} checked={prefs.timeTheme} onChange={(v) => setPrefs({ timeTheme: v })} hint={t("set.timeThemeHint")} />
        <Appearance themes={themes} sets={sets} prefs={prefs} setPrefs={setPrefs} />
      </>)}
      {sec("visual", t("set.visual"), <VisualSettings prefs={prefs} setPrefs={setPrefs} />)}
      {sec("board", t("set.board"), <>
        <Toggle label={t("set.board3d")} checked={prefs.board3d} onChange={(v) => setPrefs({ board3d: v })} hint={t("set.board3dHint")} />
        <Toggle label={t("set.split")} checked={prefs.split} onChange={(v) => setPrefs({ split: v })} hint={t("set.splitHint")} />
        <Slider label={t("set.animation")} min={0} max={600} step={20} value={prefs.animMs} onChange={(v) => setPrefs({ animMs: v })} format={(v) => (v ? t("unit.ms", { v }) : t("common.off"))} />
        <Toggle label={t("set.showLegal")} checked={prefs.showLegal} onChange={(v) => setPrefs({ showLegal: v })} />
        <Toggle label={t("set.coords")} checked={prefs.coords} onChange={(v) => setPrefs({ coords: v })} />
        <Toggle label={t("set.colorblind")} checked={prefs.colorblind} onChange={(v) => setPrefs({ colorblind: v })} />
        <p className="hint">{t("set.colorblindHint")}</p>
        <Toggle label={t("set.speakMoves")} checked={prefs.speakMoves} onChange={(v) => setPrefs({ speakMoves: v })} hint={t("set.speakHint")} />
        <button className="btn small" onClick={() => setPrefs({ theme: { background: "contrast-max", buttons: prefs.theme.buttons, board: "contrast-max" }, pieceSet: prefs.pieceSet })}>{t("set.maxContrast")}</button>
        <Toggle label={t("set.sounds")} checked={prefs.sound} onChange={(v) => setPrefs({ sound: v })} />
        {prefs.sound && (
          <label>{t("set.soundProfile")}
            <select value={prefs.soundProfile} onChange={(e) => {
              const v = e.target.value as SoundProfile | "theme";
              setPrefs({ soundProfile: v });
              playMoveSound(false, v === "theme" ? undefined : v);
            }}>
              <option value="theme">{t("set.soundTheme")}</option>
              {SOUND_PROFILES.map((p) => <option key={p} value={p}>{t(`sound.${p}`)}</option>)}
            </select>
          </label>
        )}
        <p className="eyebrow">{t("set.markWith")}</p>
        <div className="chips">{chip("arrows", t("ana.arrows"))}{chip("blocks", t("set.highlighted"))}{chip("chat", t("ana.chat"))}</div>
        <p className="eyebrow">{t("ana.show")}</p>
        <div className="chips">{chip("showBest", t("set.bestMove"))}{chip("showWorst", t("set.worstMove"))}{chip("showPv", t("set.predicted"))}{chip("trail", t("set.previousMoves"))}</div>
      </>)}
      {sec("gameplay", t("set.gameplay"), <>
        <Slider label={t("set.engineDelay")} min={0} max={3000} step={100} value={prefs.delay} onChange={(v) => setPrefs({ delay: v })} format={secs} />
        <Slider label={t("set.analysisTime")} min={200} max={5000} step={100} value={prefs.analysisMs} onChange={(v) => setPrefs({ analysisMs: v })} format={secs} />
        <Toggle label={t("set.liveAnalysis")} checked={prefs.live} onChange={(v) => setPrefs({ live: v })} />
        <Toggle label={t("welcome.showAtStart")} checked={prefs.welcome} onChange={(v) => setPrefs({ welcome: v })} />
        <Slider label={t("set.reviewTime")} min={100} max={2000} step={50} value={prefs.reviewMs} onChange={(v) => setPrefs({ reviewMs: v })} format={(v) => t("unit.ms", { v })} />
        <p className="hint">{t("set.gameplayHint")}</p>
      </>)}
      {sec("view", t("set.view"), <>
        <ViewSettings mode={prefs.viewMode} setMode={(m) => setPrefs({ viewMode: m })} green={prefs.streamGreen} setGreen={(v) => setPrefs({ streamGreen: v })} onError={onError} />
        <p className="eyebrow">{t("widget.title")}</p>
        <p className="hint">{t("widget.hint")}</p>
        <button className="btn small" onClick={() => openWidget().catch(onError)}>{t("widget.open")}</button>
      </>)}
      {sec("profiles", t("set.profiles"), <ProfilesSettings onError={onError} />)}
      {sec("data", t("set.data"), <>
        <p className="hint">{t("set.updatesHint")}</p>
        <Toggle label={t("set.checkUpdates")} checked={s.updateEnabled === "true"} onChange={(v) => save("updateEnabled", String(v))} />
        <p className="small">{t("set.updateSource", { repo: RELEASES_REPO })}</p>
        <div className="row">
          <button className="btn" disabled={s.updateEnabled !== "true"} onClick={async () => {
            try {
              const u = await checkForUpdate();
              setMsg(u.newer ? t("set.updateAvailable", { v: u.latest }) : t("set.upToDate", { v: u.current }));
              if (u.newer) onUpdate(u);
            } catch (e) { setMsg(errorText(errText(e))); }
          }}>{t("set.checkNow")}</button>
          {msg && <span className="small">{msg}</span>}
        </div>
        <p className="hint">{t("set.dataHint")}</p>
        <p className="eyebrow">{t("backup.title")}</p>
        <p className="hint">{t("backup.hint")}</p>
        <div className="row wrap">
          <button className="btn" onClick={async () => {
            const path = await saveDialog({ title: t("backup.saveTitle"), defaultPath: `chessforge-backup-${new Date().toISOString().slice(0, 10)}.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] });
            if (!path) return;
            try { await api.backupCreate(path); setMsg(t("backup.done", { path })); } catch (e) { onError(e); }
          }}><Archive size={15} /> {t("backup.create")}</button>
          <button className="btn danger" onClick={async () => {
            const path = await openDialog({ multiple: false, directory: false, title: t("backup.openTitle"), filters: [{ name: "Zip", extensions: ["zip"] }] });
            if (typeof path !== "string" || !window.confirm(t("backup.confirm"))) return;
            try { await api.backupRestore(path); window.location.reload(); } catch (e) { onError(e); }
          }}><ArchiveRestore size={15} /> {t("backup.restore")}</button>
        </div>
        <AutoBackupCard onError={onError} />
        <SyncCard onError={onError} />
      </>)}
      {sec("dev", t("set.dev"), <DeveloperSettings onError={onError} />)}
      {sec("ads", t("set.ads"), <AdsSettings mode={prefs.ads} url={prefs.adsUrl} setMode={(m) => setPrefs({ ads: m })} setUrl={(u) => setPrefs({ adsUrl: u })} onError={onError} />)}
      {sec("tutorial", t("set.tutorial"), <>
        <p className="dim">{t("set.tutorialDesc")}</p>
        <button className="btn" onClick={onReplayTour}><GraduationCap size={16} /> {t("set.replay")}</button>
        <p className="hint">{t("set.replayHint")}</p>
      </>)}
      {sec("about", t("set.about"), <>
        <p><b>ChessForge</b> {version && <span className="dim">v{version}</span>}</p>
        <p className="hint">{t("set.aboutText")}</p>
        <details>
          <summary>{t("whatsNew.title")}</summary>
          {CHANGELOG.map((r) => (
            <div key={r.version}>
              <span className="hint small">{t("whatsNew.version", { v: r.version })}</span>
              <ul className="small">{r.notes[prefs.lang].map((n, i) => <li key={i}>{n}</li>)}</ul>
            </div>
          ))}
        </details>
        {license?.admin ? (
          <div className="row">
            <p className="ok small grow">{t("set.adminUnlocked")}</p>
            <button className="btn small" onClick={async () => {
              try { await api.adminLogout(); if (license) setLicense({ ...license, admin: false }); setMsg(t("set.adminLocked")); } catch (e) { onError(e); }
            }}>{t("set.adminLock")}</button>
          </div>
        ) : (
          <form className="row" onSubmit={async (e) => {
            e.preventDefault();
            const ok = await api.adminLogin(key);
            setMsg(ok ? t("set.adminOk") : t("set.adminWrong"));
            if (license) setLicense({ ...license, admin: ok });
            setKey("");
          }}>
            <input className="grow mono" type="password" value={key} onChange={(e) => setKey(e.target.value)} placeholder="XXXX-XXXX-XXXX-XXXX-XXXX-XXXX" aria-label={t("set.adminKey")} autoComplete="off" />
            <button className="btn" type="submit">{t("set.unlock")}</button>
          </form>
        )}
        {msg && <p className="small">{msg}</p>}
        <p className="hint">{t("set.adminHint")}</p>
      </>)}
    </div>
  );
}
