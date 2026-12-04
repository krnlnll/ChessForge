// Optional LAN multiplayer panel. Off by default; the core enforces the opt-in,
// accepts only local-network addresses and checks every move on both computers.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Eye, Handshake, LogIn, Mic, MicOff, PhoneOff, Server, Undo2, Unplug } from "lucide-react";
import { api, type CatalogView, type GameView, type LanStatus, type TimeControl } from "./api";
import { TimeControlPicker } from "./clock";
import { boardName, errorText, t, teamName } from "./i18n";
import { Toggle } from "./ui";
import { EMOTES, VoiceLink, type VoiceState } from "./voice";

export function LanPanel({ catalog, view, timeControl, setTimeControl, name, setName, onError }: {
  catalog: CatalogView; view: GameView; timeControl: TimeControl | null; setTimeControl: (tc: TimeControl | null) => void;
  name: string; setName: (n: string) => void; onError: (e: unknown) => void;
}) {
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [st, setSt] = useState<LanStatus | null>(null);
  const [board, setBoard] = useState("standard");
  const [team, setTeam] = useState<"0" | "1" | "random">("0");
  const [port, setPort] = useState(47800);
  const [address, setAddress] = useState("");
  const [watch, setWatch] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.settingsGet().then((s) => setEnabled(s.lanEnabled === "true")).catch(() => setEnabled(false));
    api.lanStatus().then(setSt).catch(() => undefined);
    const un = listen<LanStatus>("lan", (e) => setSt(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  const boards = catalog.boards.filter((b) => b.teams.length === 2 && !b.bughouse);
  const who = name.trim() || t("lan.defaultName");
  // Your side in the current LAN game (it swaps on a rematch).
  const mine = view.seats.some((s) => s.remote) ? view.seats.findIndex((s) => s.human) : -1;
  const run = async (p: Promise<LanStatus>) => {
    setBusy(true);
    try { setSt(await p); } catch (e) { onError(e); api.lanStatus().then(setSt).catch(() => undefined); } finally { setBusy(false); }
  };
  const toggle = async (v: boolean) => {
    try {
      await api.settingsSet("lanEnabled", v ? "true" : "false");
      setEnabled(v);
      setSt(await api.lanStatus());
    } catch (e) { onError(e); }
  };

  return (
    <div className="stack">
      <p>{t("lan.intro")}</p>
      <ul className="list small">
        <li>{t("lan.point1")}</li>
        <li>{t("lan.point2")}</li>
        <li>{t("lan.point3")}</li>
      </ul>
      {enabled !== null && <Toggle label={t("lan.enable")} checked={enabled} onChange={toggle} />}
      {enabled === false && <p className="hint">{t("lan.offHint")}</p>}
      {st?.error && <div className="notice" role="alert">{errorText(st.error)}</div>}

      {enabled && st?.state === "connected" && (
        <div className="lan-card" role="status">
          <b>{st.spectator ? t("lan.watching", { players: st.peer ?? "?" }) : t("lan.connected", { peer: st.peer ?? "?" })}</b>
          {st.host && <span className="small">{t("lan.watchers", { n: st.watchers })}</span>}
          {mine >= 0 && (
            <span className="small">{t("lan.youPlay", { team: teamName(view.teams[mine].name), role: st.host ? t("lan.roleHost") : t("lan.roleGuest") })}</span>
          )}
          <button className="btn" onClick={() => run(api.lanLeave())}><Unplug size={15} /> {t("lan.leave")}</button>
        </div>
      )}

      {enabled && st?.state === "hosting" && (
        <div className="lan-card" role="status">
          <b><span className="pulse" /> {t("lan.waiting")}</b>
          {st.addresses.length > 0 ? (
            <>
              <span className="small">{t("lan.addresses")}</span>
              {st.addresses.map((a) => <code key={a} className="key">{a}:{st.port}</code>)}
            </>
          ) : <span className="small">{t("lan.noAddress", { port: st.port })}</span>}
          <button className="btn" onClick={() => run(api.lanLeave())}>{t("lan.cancel")}</button>
        </div>
      )}

      {enabled && st?.state === "joining" && <p className="hint" role="status"><span className="pulse" /> {t("lan.joining")}</p>}

      {enabled && (st?.state ?? "off") === "off" && (
        <>
          <label>{t("lan.yourName")}<input value={name} maxLength={24} onChange={(e) => setName(e.target.value)} placeholder={t("lan.defaultName")} /></label>

          <div className="section-title"><h3><Server size={16} /> {t("lan.hostTitle")}</h3></div>
          <p className="hint">{t("lan.hostSub")}</p>
          <div className="row wrap">
            <label>{t("play.board")}
              <select value={board} onChange={(e) => setBoard(e.target.value)}>
                {boards.map((b) => <option key={b.id} value={b.id}>{boardName(b.id, b.name)}</option>)}
              </select>
            </label>
            <label>{t("lan.color")}
              <select value={team} onChange={(e) => setTeam(e.target.value as typeof team)}>
                {(boards.find((b) => b.id === board)?.teams ?? []).map((tm, i) => <option key={i} value={String(i)}>{teamName(tm.name)}</option>)}
                <option value="random">{t("lan.random")}</option>
              </select>
            </label>
            <label>{t("lan.port")}<input type="number" min={1024} max={65535} value={port} onChange={(e) => setPort(Number(e.target.value) || 47800)} /></label>
          </div>
          <TimeControlPicker value={timeControl} onChange={setTimeControl} twoTeams />
          <button className="btn primary" disabled={busy} onClick={() => run(api.lanHost(board, team === "random" ? null : Number(team), who, port, timeControl))}>
            <Server size={15} /> {t("lan.host")}
          </button>

          <div className="section-title"><h3><LogIn size={16} /> {t("lan.joinTitle")}</h3></div>
          <p className="hint">{t("lan.joinSub")}</p>
          <Toggle label={t("lan.watchOnly")} checked={watch} onChange={setWatch} />
          <form className="row" onSubmit={(e) => { e.preventDefault(); run(api.lanJoin(address, who, watch)); }}>
            <input className="grow" value={address} onChange={(e) => setAddress(e.target.value)} placeholder="192.168.1.20" aria-label={t("lan.address")} />
            <button className="btn primary" type="submit" disabled={busy || !address.trim()}><LogIn size={15} /> {t("lan.join")}</button>
          </form>
        </>
      )}
    </div>
  );
}

/** In-game LAN bar: draw offers and takeback requests (both need the other
 *  player's consent; the core checks and applies them), spectator info. */
export function LanBar({ st, view, onView, onError }: { st: LanStatus; view: GameView; onView: (v: GameView) => void; onError: (e: unknown) => void }) {
  const ongoing = view.outcome.type === "ongoing";
  const peer = st.peer ?? "?";
  const lastMine = st.team !== null && view.history.length > 0 && view.history[view.history.length - 1].team === st.team;
  const act = async (p: Promise<GameView>) => { try { onView(await p); } catch (e) { onError(e); } };
  if (st.spectator) {
    return <section className="card lan-bar" aria-label={t("lan.barTitle")}><p><Eye size={15} /> {t("lan.watchingHint", { players: peer })}</p></section>;
  }
  const offer = st.offer;
  return (
    <section className="card lan-bar" aria-label={t("lan.barTitle")}>
      <LanExtras peer={peer} onError={onError} />
      {offer && !offer.mine && ongoing && (
        <div className="notice lan-offer" role="alert">
          <span className="grow">{offer.kind === "draw" ? t("lan.theyOfferDraw", { name: peer }) : t("lan.theyAskTakeback", { name: peer })}</span>
          <button className="btn small primary" onClick={() => act(api.lanAnswer(true))}>{t("lan.accept")}</button>
          <button className="btn small" onClick={() => act(api.lanAnswer(false))}>{t("lan.decline")}</button>
        </div>
      )}
      {offer && offer.mine && ongoing && <p className="hint" role="status">{offer.kind === "draw" ? t("lan.waitDraw", { name: peer }) : t("lan.waitTakeback", { name: peer })}</p>}
      <div className="row wrap">
        <button className="btn small" disabled={!ongoing || !!offer} onClick={() => act(api.lanOffer("draw"))}><Handshake size={14} /> {t("lan.offerDraw")}</button>
        <button className="btn small" disabled={!ongoing || !!offer || !lastMine} onClick={() => act(api.lanOffer("takeback"))}><Undo2 size={14} /> {t("lan.askTakeback")}</button>
        {st.host && <span className="hint"><Eye size={13} /> {t("lan.watchers", { n: st.watchers })}</span>}
      </div>
    </section>
  );
}

/** Reactions and voice chat for the two players of a LAN game. */
function LanExtras({ peer, onError }: { peer: string; onError: (e: unknown) => void }) {
  const [shown, setShown] = useState<{ code: string; mine: boolean; key: number } | null>(null);
  const [voice, setVoice] = useState<VoiceState>("off");
  const [muted, setMuted] = useState(false);
  const link = useRef<VoiceLink | null>(null);
  useEffect(() => {
    link.current = new VoiceLink(setVoice, onError);
    const un = listen<{ code: string }>("lan-emote", (e) => setShown({ code: e.payload.code, mine: false, key: Date.now() }));
    return () => { link.current?.dispose(); void un.then((f) => f()); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!shown) return;
    const id = setTimeout(() => setShown(null), 2200);
    return () => clearTimeout(id);
  }, [shown]);
  return (
    <>
      {shown && <div key={shown.key} className={`emote-pop${shown.mine ? " mine" : ""}`} role="status" aria-label={t(`emote.${shown.code}`)}>{EMOTES[shown.code]}<span>{shown.mine ? t("emote.you") : peer}</span></div>}
      <div className="row wrap emote-row" role="group" aria-label={t("emote.title")}>
        {Object.entries(EMOTES).map(([code, ch]) => (
          <button key={code} className="btn icon small ghost emote-btn" aria-label={t(`emote.${code}`)} data-tip={t(`emote.${code}`)}
            onClick={async () => { try { await api.lanEmote(code); setShown({ code, mine: true, key: Date.now() }); } catch (e) { onError(e); } }}>{ch}</button>
        ))}
      </div>
      <div className="row wrap voice-row">
        {voice === "off" && <button className="btn small" data-tip={t("voice.tip")} onClick={() => { void link.current?.call(); void api.challengeUsed("voice").catch(() => undefined); }}><Mic size={14} /> {t("voice.call")}</button>}
        {voice === "incoming" && <>
          <span className="grow">{t("voice.incoming", { name: peer })}</span>
          <button className="btn small primary" onClick={() => void link.current?.accept()}>{t("voice.accept")}</button>
          <button className="btn small" onClick={() => link.current?.close()}>{t("voice.decline")}</button>
        </>}
        {voice === "calling" && <span className="hint grow">{t("voice.connecting")}</span>}
        {voice === "on" && <span className="ok grow"><Mic size={14} /> {t("voice.on", { name: peer })}</span>}
        {(voice === "on" || voice === "calling") && <>
          <button className="btn small" aria-pressed={muted} onClick={() => { link.current?.setMuted(!muted); setMuted(!muted); }}>{muted ? <MicOff size={14} /> : <Mic size={14} />} {muted ? t("voice.unmute") : t("voice.mute")}</button>
          <button className="btn small" onClick={() => link.current?.close()}><PhoneOff size={14} /> {t("voice.hangup")}</button>
        </>}
      </div>
    </>
  );
}
