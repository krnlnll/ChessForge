// Platform: view modes (presentation, streamer), fullscreen, and local profiles.
// Profiles live in the core (one database each); this file only asks for them.
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Maximize, Trash, UserPlus } from "lucide-react";
import { api, type ProfilesView } from "./api";
import { t } from "./i18n";
import { Toggle } from "./ui";

export type ViewMode = "normal" | "present" | "stream";

export async function setFullscreen(on: boolean) {
  await getCurrentWindow().setFullscreen(on);
}

export async function isFullscreen(): Promise<boolean> {
  return getCurrentWindow().isFullscreen();
}

export function ViewSettings({ mode, setMode, green, setGreen, onError }: {
  mode: ViewMode; setMode: (m: ViewMode) => void; green: boolean; setGreen: (v: boolean) => void; onError: (e: unknown) => void;
}) {
  const [full, setFull] = useState(false);
  useEffect(() => { isFullscreen().then(setFull).catch(() => undefined); }, []);
  const label = (m: ViewMode) => (m === "normal" ? t("view.normal") : m === "present" ? t("view.present") : t("view.stream"));
  return (<>
    <div className="chips" role="radiogroup" aria-label={t("view.mode")}>
      {(["normal", "present", "stream"] as ViewMode[]).map((m) => (
        <button key={m} className="chip" role="radio" aria-checked={mode === m} onClick={() => setMode(m)}>{label(m)}</button>
      ))}
    </div>
    <p className="hint">{t("view.hint")}</p>
    <Toggle label={t("view.green")} checked={green} onChange={setGreen} hint={t("view.greenHint")} />
    <Toggle label={t("view.fullscreen")} checked={full} onChange={async (v) => {
      try { await setFullscreen(v); setFull(v); } catch (e) { onError(e); }
    }} />
    <p className="hint"><Maximize size={12} /> {t("view.keys")}</p>
  </>);
}

export function ProfilesSettings({ onError }: { onError: (e: unknown) => void }) {
  const [p, setP] = useState<ProfilesView | null>(null);
  const [name, setName] = useState("");
  useEffect(() => { api.profilesList().then(setP).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!p) return null;
  const nameOf = (id: string, n: string) => (id === "main" ? t("profiles.main") : n);
  return (<>
    <p className="hint">{t("profiles.hint")}</p>
    <ul className="list profiles">
      {p.list.map((x) => (
        <li key={x.id}>
          <span className="grow"><b>{nameOf(x.id, x.name)}</b>{x.id === p.active && <span className="hint"> · {t("profiles.active")}</span>}</span>
          {x.id !== p.active && (
            <button className="btn small" onClick={async () => {
              try { await api.profileSwitch(x.id); window.location.reload(); } catch (e) { onError(e); }
            }}>{t("profiles.use")}</button>
          )}
          {x.id !== p.active && x.id !== "main" && (
            <button className="btn icon small ghost" aria-label={t("profiles.delete", { name: x.name })} onClick={async () => {
              if (!window.confirm(t("profiles.confirmDelete", { name: x.name }))) return;
              try { setP(await api.profileDelete(x.id)); } catch (e) { onError(e); }
            }}><Trash size={13} /></button>
          )}
        </li>
      ))}
    </ul>
    <form className="row" onSubmit={async (e) => {
      e.preventDefault();
      try { setP(await api.profileCreate(name)); setName(""); } catch (err) { onError(err); }
    }}>
      <input className="grow" value={name} maxLength={24} onChange={(e) => setName(e.target.value)} placeholder={t("profiles.newName")} aria-label={t("profiles.newName")} />
      <button className="btn" type="submit" disabled={!name.trim()}><UserPlus size={14} /> {t("profiles.create")}</button>
    </form>
    <p className="hint">{p.portable ? t("profiles.portable", { dir: p.dataDir }) : t("profiles.portableHow")}</p>
  </>);
}
