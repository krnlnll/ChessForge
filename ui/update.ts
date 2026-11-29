// OPT-IN update check: the only network call the app ever makes, and only when
// the user enabled it and set a GitHub "owner/repo". No telemetry is sent.
import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "./api";
import { t } from "./i18n";

export interface UpdateInfo { current: string; latest: string; newer: boolean; open: () => Promise<void> }

export function newerThan(a: string, b: string): boolean {
  const p = (v: string) => v.replace(/^v/i, "").split(/[.+-]/).slice(0, 3).map((x) => parseInt(x, 10) || 0);
  const [x, y] = [p(a), p(b)];
  for (let i = 0; i < 3; i++) {
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  }
  return false;
}

export async function checkForUpdate(repo: string): Promise<UpdateInfo> {
  if (!/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error(t("update.badRepo"));
  const current = await api.version();
  const r = await fetch(`https://api.github.com/repos/${repo}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } });
  if (!r.ok) throw new Error(t("update.http", { status: r.status }));
  const j = (await r.json()) as { tag_name?: string; html_url?: string };
  const latest = j.tag_name ?? "0.0.0";
  const url = j.html_url && j.html_url.startsWith("https://github.com/") ? j.html_url : `https://github.com/${repo}/releases`;
  return { current, latest, newer: newerThan(latest, current), open: () => openUrl(url) };
}
