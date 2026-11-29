// Promo slot: a small card at the end of the side panel, never over the board.
// Default: house ads (ChessForge features and your own local ads folder) with no
// network and no tracking. Optional online mode shows an ad provider's page in a
// sandboxed frame: off by default, needs internet, and says so plainly.
import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Cpu, Megaphone, Puzzle, Trophy } from "lucide-react";
import { api, type AdsView } from "./api";
import { t } from "./i18n";

export type AdsMode = "house" | "online" | "off";
type HouseAction = "mods" | "play" | "tournaments" | "ads";
const HOUSE: { key: string; action: HouseAction; icon: typeof Cpu }[] = [
  { key: "mods", action: "mods", icon: Puzzle },
  { key: "ladder", action: "play", icon: Cpu },
  { key: "parallel", action: "tournaments", icon: Trophy },
  { key: "sponsor", action: "ads", icon: Megaphone },
];
const ROTATE_MS = 30_000;

export function AdSlot({ mode, url, onAction }: { mode: AdsMode; url: string; onAction: (a: HouseAction) => void }) {
  const [own, setOwn] = useState<AdsView | null>(null);
  const [i, setI] = useState(0);
  useEffect(() => { if (mode === "house") api.adsList().then(setOwn).catch(() => undefined); }, [mode]);
  const count = HOUSE.length + (own?.ads.length ?? 0);
  useEffect(() => {
    if (mode !== "house") return;
    const h = window.setInterval(() => setI((x) => x + 1), ROTATE_MS);
    return () => window.clearInterval(h);
  }, [mode]);
  if (mode === "off") return null;
  if (mode === "online") {
    return (
      <section className="card ad-slot" aria-label={t("ads.onlineLabel")}>
        <p className="eyebrow">{t("ads.onlineLabel")}</p>
        {url ? (
          <iframe className="ad-frame" src={url} title={t("ads.onlineLabel")} sandbox="allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox" referrerPolicy="no-referrer" loading="lazy" />
        ) : <p className="hint">{t("ads.noUrl")}</p>}
      </section>
    );
  }
  const k = i % count;
  const ownAd = k >= HOUSE.length ? own?.ads[k - HOUSE.length] : undefined;
  return (
    <section className="card ad-slot" aria-label={t("ads.houseLabel")}>
      <div className="row"><p className="eyebrow grow">{ownAd ? t("ads.sponsored") : t("ads.houseLabel")}</p>
        {count > 1 && <button className="btn small ghost" onClick={() => setI(i + 1)} aria-label={t("ads.next")}>›</button>}</div>
      {ownAd ? (
        ownAd.link
          ? <button className="ad-img" onClick={() => openUrl(ownAd.link!)} title={ownAd.link}><img src={ownAd.src} alt={ownAd.alt} /></button>
          : <img className="ad-img" src={ownAd.src} alt={ownAd.alt} />
      ) : (() => {
        const h = HOUSE[k];
        const Icon = h.icon;
        return (
          <button className="ad-house" onClick={() => onAction(h.action)}>
            <Icon size={28} strokeWidth={1.6} aria-hidden />
            <span><b>{t(`ads.house.${h.key}.title`)}</b><span className="hint">{t(`ads.house.${h.key}.text`)}</span></span>
          </button>
        );
      })()}
    </section>
  );
}

export function AdsSettings({ mode, url, setMode, setUrl, onError }: {
  mode: AdsMode; url: string; setMode: (m: AdsMode) => void; setUrl: (u: string) => void; onError: (e: unknown) => void;
}) {
  const [own, setOwn] = useState<AdsView | null>(null);
  const [draft, setDraft] = useState(url);
  useEffect(() => { api.adsList().then(setOwn).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const label = (m: AdsMode) => (m === "house" ? t("ads.modeHouse") : m === "online" ? t("ads.modeOnline") : t("ads.modeOff"));
  return (<>
    <div className="chips" role="radiogroup" aria-label={t("ads.mode")}>
      {(["house", "off", "online"] as AdsMode[]).map((m) => (
        <button key={m} className="chip" role="radio" aria-checked={mode === m} onClick={() => {
          // Online ads break the no-network default: ask first, every time it is switched on.
          if (m === "online" && mode !== "online" && !window.confirm(t("ads.privacyConfirm"))) return;
          setMode(m);
        }}>{label(m)}</button>
      ))}
    </div>
    <p className="hint">{t("ads.houseHint", { dir: own?.dir ?? "…" })}</p>
    {own && own.ads.length > 0 && <p className="ok small">{t("ads.ownCount", { n: own.ads.length })}</p>}
    {own?.errors.map(([file, code]) => <p key={file + code} className="error small">{t(`ads.err.${code}`, { file })}</p>)}
    {mode === "online" && (<>
      <p className="notice">{t("ads.privacy")}</p>
      <form className="row" onSubmit={(e) => {
        e.preventDefault();
        const u = draft.trim();
        if (u && !u.startsWith("https://")) { onError(t("ads.httpsOnly")); return; }
        setUrl(u);
      }}>
        <input className="grow mono" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder={t("ads.urlPlaceholder")} aria-label={t("ads.url")} />
        <button className="btn" type="submit">{t("ads.saveUrl")}</button>
      </form>
    </>)}
  </>);
}
