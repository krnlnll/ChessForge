// OPT-IN signed update check, off by default. When on, the Rust updater plugin
// reads latest.json from the Releases of krnlnll/ChessReleases (the only host it
// contacts; see tauri.conf.json > plugins.updater). An update is installed only
// if its signature matches the public key built into the app. No telemetry.
import { check } from "@tauri-apps/plugin-updater";
import { api } from "./api";

export const UPDATE_REPO = "krnlnll/ChessReleases";

export interface UpdateInfo { current: string; latest: string; newer: boolean; open: () => Promise<void> }

export async function checkForUpdate(): Promise<UpdateInfo> {
  const current = await api.version();
  const u = await check();
  // downloadAndInstall verifies the signature before anything is installed.
  return { current, latest: u?.version ?? current, newer: u !== null, open: async () => { await u?.downloadAndInstall(); } };
}
