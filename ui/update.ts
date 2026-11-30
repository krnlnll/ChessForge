// OPT-IN updates: off until the user switches them on in Settings. When on, the
// Tauri updater reads one signed manifest (latest.json) from the Releases of
// krnlnll/ChessReleases (endpoint and public key in tauri.conf.json) — the only network
// request the app makes for updates. Every download is checked against that
// public key before it is installed; a bad signature is refused. No telemetry.
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { api } from "./api";

/** Where installers and the update manifest are published. */
export const RELEASES_REPO = "krnlnll/ChessReleases";
export const RELEASES_URL = `https://github.com/${RELEASES_REPO}/releases`;

export interface UpdateInfo {
  current: string;
  latest: string;
  newer: boolean;
  notes: string;
  /** Download, verify the signature, install and restart. `onProgress` gets 0..1 (or null when unknown). */
  install: (onProgress: (p: number | null) => void) => Promise<void>;
}

export function newerThan(a: string, b: string): boolean {
  const p = (v: string) => v.replace(/^v/i, "").split(/[.+-]/).slice(0, 3).map((x) => parseInt(x, 10) || 0);
  const [x, y] = [p(a), p(b)];
  for (let i = 0; i < 3; i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

export async function checkForUpdate(): Promise<UpdateInfo> {
  const current = await api.version();
  const u = await check();
  if (!u) return { current, latest: current, newer: false, notes: "", install: async () => undefined };
  return {
    current,
    latest: u.version,
    newer: newerThan(u.version, current),
    notes: u.body ?? "",
    install: async (onProgress) => {
      let total = 0;
      let done = 0;
      await u.downloadAndInstall((ev) => {
        if (ev.event === "Started") { total = ev.data.contentLength ?? 0; onProgress(total ? 0 : null); }
        if (ev.event === "Progress") { done += ev.data.chunkLength; onProgress(total ? Math.min(1, done / total) : null); }
      });
      await relaunch();
    },
  };
}
