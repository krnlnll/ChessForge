// Engine roundtable: several engine personalities analyse the position and talk.
// Lines are built in the core from real engine data + phrase banks (not a language
// model); an optional local model may rephrase them (off by default).
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Info, MessagesSquare, Square, Users } from "lucide-react";
import { api, type CatalogView, type GameView, type Persona, type RtLine } from "./api";
import { getLang, t } from "./i18n";
import { Toggle } from "./ui";

export const personaName = (p: Persona) => p.name[getLang()] ?? p.name.en ?? p.id;

export function Avatar({ p, size = 26 }: { p: Persona | undefined; size?: number }) {
  if (!p) return <span className="rt-avatar" style={{ width: size, height: size }} aria-hidden />;
  return <span className="rt-avatar" style={{ width: size, height: size }} aria-hidden dangerouslySetInnerHTML={{ __html: p.avatar }} />;
}

export function RoundtableCard({ catalog, view, feed, setFeed, focus, setFocus, onError }: {
  catalog: CatalogView; view: GameView; feed: RtLine[]; setFeed: (f: (old: RtLine[]) => RtLine[]) => void;
  focus: string | null; setFocus: (uci: string | null) => void; onError: (e: unknown) => void;
}) {
  const ps = catalog.personalities;
  const [voices, setVoices] = useState<string[]>(() => ps.slice(0, 3).map((p) => p.id));
  const [busy, setBusy] = useState(false);
  const [banter, setBanter] = useState(false);
  const [llmUrl, setLlmUrl] = useState("");
  const [llmModel, setLlmModel] = useState("");
  const [saved, setSaved] = useState("");
  useEffect(() => {
    api.settingsGet().then((s) => { setBanter(s.banter === "true"); setLlmUrl(s.llmEndpoint ?? ""); setLlmModel(s.llmModel ?? ""); }).catch(() => undefined);
  }, []);
  const byId = new Map(ps.map((p) => [p.id, p]));
  const toggleVoice = (id: string) => setVoices((v) => (v.includes(id) ? v.filter((x) => x !== id) : [...v, id].slice(-6)));
  const convene = async () => {
    setBusy(true);
    setFeed((f) => [...f, { persona: "", name: "", kind: "divider", text: t("rt.councilOn", { n: view.fullmove }), uci: null, san: null, eval: null, llm: false }]);
    try { await api.roundtableCouncil(voices, 600); } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const ongoing = view.outcome.type === "ongoing" && !view.variant.includes("duck");

  return (
    <section className="card rt" aria-label={t("rt.title")}>
      <div className="card-head">
        <h3><MessagesSquare size={16} /> {t("rt.title")}</h3>
        <span className="hint rt-honest" title={t("rt.honest")}><Info size={14} /> {t("rt.honestShort")}</span>
      </div>
      <div className="rt-voices" role="group" aria-label={t("rt.voices")}>
        {ps.map((p) => (
          <button key={p.id} className="rt-voice" aria-pressed={voices.includes(p.id)} onClick={() => toggleVoice(p.id)} title={p.elo ? t("rt.voiceTip", { elo: p.elo }) : undefined}>
            <Avatar p={p} size={22} /> {personaName(p)}
          </button>
        ))}
      </div>
      <div className="row wrap">
        <button className="btn primary" disabled={busy || voices.length < 2 || !ongoing} onClick={convene}><Users size={15} /> {busy ? t("rt.debating") : t("rt.convene")}</button>
        {busy && <button className="btn" onClick={() => api.roundtableStop()}><Square size={14} /> {t("rt.stop")}</button>}
        {feed.length > 0 && <button className="btn ghost" onClick={() => { setFeed(() => []); setFocus(null); }}>{t("rt.clear")}</button>}
      </div>
      {voices.length < 2 && <p className="hint">{t("rt.pickTwo")}</p>}
      <Toggle label={t("rt.banter")} checked={banter} onChange={async (v) => {
        try { await api.settingsSet("banter", v ? "true" : "false"); setBanter(v); } catch (e) { onError(e); }
      }} />
      {feed.length > 0 && (
        <ol className="rt-feed" aria-live="polite">
          {feed.map((l, i) => l.kind === "divider" ? (
            <li key={i} className="rt-divider">{l.text}</li>
          ) : (
            <li key={i} className={`rt-line${focus && focus === l.uci ? " on" : ""}`} onMouseEnter={() => setFocus(l.uci)} onMouseLeave={() => setFocus(null)}
              onFocus={() => setFocus(l.uci)} onBlur={() => setFocus(null)} tabIndex={l.uci ? 0 : -1}>
              <Avatar p={byId.get(l.persona)} />
              <div>
                <div className="rt-meta"><b>{l.name}</b>{l.eval !== null && <span className="mono">{fmtEval(l.eval)}</span>}{l.llm && <span className="rt-llm" title={t("rt.llmTip")}>{t("rt.llm")}</span>}</div>
                <div>{l.text}</div>
              </div>
            </li>
          ))}
        </ol>
      )}
      <details className="rt-llm-box">
        <summary>{t("rt.llmTitle")}</summary>
        <p className="hint">{t("rt.llmHint")}</p>
        <label>{t("rt.llmUrl")}<input value={llmUrl} onChange={(e) => setLlmUrl(e.target.value)} placeholder={t("rt.llmUrlEx")} /></label>
        <label>{t("rt.llmModel")}<input value={llmModel} onChange={(e) => setLlmModel(e.target.value)} placeholder={t("rt.llmModelEx")} /></label>
        <div className="row">
          <button className="btn" onClick={async () => {
            try { await api.settingsSet("llmEndpoint", llmUrl.trim()); await api.settingsSet("llmModel", llmModel.trim()); setSaved(llmUrl.trim() ? t("rt.llmOn") : t("rt.llmOff")); } catch (e) { onError(e); }
          }}>{t("rt.llmSave")}</button>
          {saved && <span className="hint">{saved}</span>}
        </div>
      </details>
    </section>
  );
}

function fmtEval(cp: number): string {
  if (Math.abs(cp) >= 29000) return `${cp > 0 ? "" : "-"}M${Math.max(1, Math.ceil((30000 - Math.abs(cp)) / 2))}`;
  return `${cp > 0 ? "+" : ""}${(cp / 100).toFixed(2)}`;
}

/** Live council lines arrive as "roundtable" events. */
export function useRoundtableEvents(add: (l: RtLine) => void) {
  useEffect(() => {
    const un = listen<RtLine>("roundtable", (e) => add(e.payload));
    return () => { un.then((f) => f()); };
  }, [add]);
}
