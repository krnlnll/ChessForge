// Settings → Data: automatic backups on a schedule, and folder sync between
// your computers. Everything is files in folders you choose; nothing goes online.
import { useEffect, useRef, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen, RefreshCw } from "lucide-react";
import { api, type BackupConfig, type BackupState, type SyncState } from "./api";
import { t } from "./i18n";
import { Slider, Toggle } from "./ui";

const pickFolder = async (title: string) => {
  const p = await openDialog({ directory: true, multiple: false, title });
  return typeof p === "string" ? p : null;
};
const when = (secs: number | null | undefined) => (secs ? new Date(secs * 1000).toLocaleString() : t("keeper.never"));

export function AutoBackupCard({ onError }: { onError: (e: unknown) => void }) {
  const [st, setSt] = useState<BackupState | null>(null);
  const [msg, setMsg] = useState("");
  const ref = useRef<BackupConfig | null>(null);
  useEffect(() => { api.autoBackupGet().then((v) => { ref.current = v.config; setSt(v); }).catch(onError); }, [onError]);
  if (!st) return null;
  const save = async (patch: Partial<BackupConfig>) => {
    const next = { ...(ref.current ?? st.config), ...patch };
    ref.current = next;
    setSt({ ...st, config: next });
    try { const v = await api.autoBackupSet(next); ref.current = v.config; setSt(v); } catch (e) { onError(e); }
  };
  const c = st.config;
  return (
    <div className="stack tight">
      <p className="eyebrow">{t("autoBackup.title")}</p>
      <p className="hint">{t("autoBackup.hint")}</p>
      <div className="row">
        <button className="btn small" onClick={async () => { const f = await pickFolder(t("autoBackup.pick")); if (f) save({ folder: f }); }}><FolderOpen size={14} /> {t("autoBackup.pick")}</button>
        <span className="hint small mono grow">{c.folder || t("autoBackup.noFolder")}</span>
      </div>
      <Toggle label={t("autoBackup.enabled")} checked={c.enabled} onChange={(v) => (c.folder || !v ? save({ enabled: v }) : setMsg(t("autoBackup.noFolder")))} />
      <div className="chips" role="radiogroup" aria-label={t("autoBackup.every")}>
        {[1, 7].map((d) => <button key={d} className="chip" role="radio" aria-checked={c.everyDays === d} onClick={() => save({ everyDays: d })}>{d === 1 ? t("autoBackup.daily") : t("autoBackup.weekly")}</button>)}
      </div>
      <Slider label={t("autoBackup.keep")} min={1} max={30} value={c.keep} onChange={(v) => save({ keep: v })} />
      <div className="row">
        <button className="btn small" disabled={!c.folder} onClick={async () => {
          try { const p = await api.autoBackupNow(); setMsg(t("backup.done", { path: p })); setSt(await api.autoBackupGet()); } catch (e) { onError(e); }
        }}>{t("autoBackup.now")}</button>
        <span className="hint small">{t("autoBackup.last", { when: when(st.last) })}</span>
      </div>
      {msg && <p className="small">{msg}</p>}
    </div>
  );
}

export function SyncCard({ onError }: { onError: (e: unknown) => void }) {
  const [st, setSt] = useState<SyncState | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.syncGet().then(setSt).catch(onError); }, [onError]);
  if (!st) return null;
  const c = st.config;
  const r = st.last;
  return (
    <div className="stack tight">
      <p className="eyebrow">{t("sync.title")}</p>
      <p className="hint">{t("sync.hint")}</p>
      <div className="row">
        <button className="btn small" onClick={async () => {
          const f = await pickFolder(t("sync.pick"));
          if (f) try { setSt(await api.syncSet({ ...c, folder: f })); } catch (e) { onError(e); }
        }}><FolderOpen size={14} /> {t("sync.pick")}</button>
        <span className="hint small mono grow">{c.folder || t("autoBackup.noFolder")}</span>
      </div>
      <Toggle label={t("sync.auto")} checked={c.auto} onChange={async (v) => { try { setSt(await api.syncSet({ ...c, auto: v })); } catch (e) { onError(e); } }} />
      <div className="row">
        <button className="btn small" disabled={!c.folder || busy} onClick={async () => {
          setBusy(true);
          try { await api.syncNow(); setSt(await api.syncGet()); } catch (e) { onError(e); } finally { setBusy(false); }
        }}><RefreshCw size={14} /> {busy ? t("sync.working") : t("sync.now")}</button>
      </div>
      {r && <p className="small">{t("sync.report", { when: when(r.at), exported: r.exported, imported: r.imported, devices: r.devices })}{r.skipped ? ` ${t("sync.skipped", { n: r.skipped })}` : ""}</p>}
      <p className="hint small">{t("sync.device", { id: st.device.slice(0, 8) })}</p>
    </div>
  );
}
