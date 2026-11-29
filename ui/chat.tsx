// Player chat for games between people (hotseat on one PC, or over the LAN).
// The core keeps the log, checks who may speak, and syncs it with the LAN peer.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ChevronDown, MessageCircle, Send } from "lucide-react";
import { api, type ChatMsg, type GameView } from "./api";
import { outlineFor } from "./geometry";
import { t, teamName } from "./i18n";
import { Toggle } from "./ui";

const quickText = (k: string): string => {
  switch (k) {
    case "gg": return t("chat.q.gg");
    case "gl": return t("chat.q.gl");
    case "takeback": return t("chat.q.takeback");
    case "draw": return t("chat.q.draw");
    case "thanks": return t("chat.q.thanks");
    case "wow": return t("chat.q.wow");
    default: return k;
  }
};
const QUICK = ["gg", "gl", "thanks", "wow", "takeback", "draw"];

export function ChatCard({ view, onError }: { view: GameView; onError: (e: unknown) => void }) {
  const lan = view.seats.some((s) => s.remote);
  const humans = view.seats.map((s, i) => (s.human ? i : -1)).filter((i) => i >= 0);
  const mine = lan ? view.seats.findIndex((s) => s.human) : -1;
  const [log, setLog] = useState<ChatMsg[]>([]);
  const [open, setOpen] = useState(lan);
  const [text, setText] = useState("");
  const [as, setAs] = useState<number>(humans[0] ?? 0);
  const [save, setSave] = useState(false);
  const end = useRef<HTMLDivElement>(null);

  useEffect(() => { api.chatList().then(setLog).catch(() => undefined); }, [view.boardId, view.history.length === 0, lan]);
  useEffect(() => {
    api.settingsGet().then((s) => setSave(s.chatSave === "true")).catch(() => undefined);
    const un = listen<ChatMsg[]>("chat", (e) => { setLog(e.payload); setOpen(true); });
    return () => { un.then((f) => f()); };
  }, []);
  useEffect(() => { if (lan) setOpen(true); }, [lan]);
  // Hotseat: by default the player to move is the one typing.
  useEffect(() => { if (!lan && view.seats[view.side]?.human) setAs(view.side); }, [view.side, lan]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { end.current?.scrollIntoView({ block: "nearest" }); }, [log.length, open]);

  const send = async (msg: string, quick: string | null = null) => {
    if (!msg.trim()) return;
    try {
      setLog(await api.chatSend(lan ? null : as, lan ? "" : teamName(view.teams[as]?.name ?? ""), msg, quick));
      if (!quick) setText("");
    } catch (e) { onError(e); }
  };

  return (
    <section className={`card pchat${open ? " open" : ""}`} aria-label={t("chat.title")}>
      <button className="card-head chat-head" aria-expanded={open} onClick={() => setOpen(!open)}>
        <h3><MessageCircle size={16} /> {t("chat.title")}</h3>
        <span className="hint">{lan ? t("chat.lan") : t("chat.hotseat")}{log.length ? ` · ${log.length}` : ""}</span>
        <ChevronDown size={16} className="chev" />
      </button>
      {open && (<>
        <div className="chat-log" role="log" aria-live="polite">
          {log.length === 0 && <p className="hint">{t("chat.empty")}</p>}
          {log.map((m, i) => {
            const color = m.team !== null ? view.teams[m.team]?.color : undefined;
            const self = lan ? m.team === mine : false;
            return (
              <div key={i} className={`chat-msg${self ? " mine" : ""}`}>
                <span className="avatar" style={{ background: color ?? "var(--g-400)", color: color ? outlineFor(color) : undefined }} aria-hidden>{m.name.slice(0, 1).toUpperCase()}</span>
                <div>
                  <div className="chat-meta"><b>{m.name}</b> <time dateTime={new Date(m.ts * 1000).toISOString()}>{new Date(m.ts * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time></div>
                  <div className="chat-text">{m.quick ? quickText(m.quick) : m.text}</div>
                </div>
              </div>
            );
          })}
          <div ref={end} />
        </div>
        <div className="chips" role="group" aria-label={t("chat.quick")}>
          {QUICK.map((k) => <button key={k} className="chip" onClick={() => send(quickText(k), k)}>{quickText(k)}</button>)}
        </div>
        <form className="row" onSubmit={(e) => { e.preventDefault(); send(text); }}>
          {!lan && humans.length > 1 && (
            <select value={as} onChange={(e) => setAs(Number(e.target.value))} aria-label={t("chat.as")}>
              {humans.map((i) => <option key={i} value={i}>{teamName(view.teams[i].name)}</option>)}
            </select>
          )}
          <input className="grow" value={text} maxLength={280} onChange={(e) => setText(e.target.value)} placeholder={t("chat.placeholder")} aria-label={t("chat.placeholder")} />
          <button className="btn icon primary" type="submit" aria-label={t("chat.send")} disabled={!text.trim()}><Send size={15} /></button>
        </form>
        <Toggle label={t("chat.save")} checked={save} onChange={async (v) => {
          try { await api.settingsSet("chatSave", v ? "true" : "false"); setSave(v); } catch (e) { onError(e); }
        }} />
      </>)}
    </section>
  );
}
