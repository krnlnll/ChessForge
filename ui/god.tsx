// God Mode, in plain sight: pause the engines, force the next move for either
// side, and lock or unlock manual intervention. The core checks the admin code
// on every override; this card only asks.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { KeyRound, Lock, LockOpen, Pause, Play, Zap } from "lucide-react";
import { api, type GameView, type GodState } from "./api";
import { t, teamName } from "./i18n";

function MovePicker({ view, disabled, onForce }: { view: GameView; disabled: boolean; onForce: (uci: string) => void }) {
  const [uci, setUci] = useState("");
  useEffect(() => setUci(""), [view.hash]);
  const moves = [...view.legal].sort((a, b) => a.san.localeCompare(b.san));
  return (
    <form className="row" onSubmit={(e) => { e.preventDefault(); if (uci) onForce(uci); }}>
      <select className="grow" value={uci} onChange={(e) => setUci(e.target.value)} disabled={disabled} aria-label={t("god.pickMove", { team: teamName(view.teams[view.side]?.name ?? "") })}>
        <option value="">{t("god.pickMove", { team: teamName(view.teams[view.side]?.name ?? "") })}</option>
        {moves.map((m) => <option key={m.uci} value={m.uci}>{m.san}</option>)}
      </select>
      <button className="btn" type="submit" disabled={disabled || !uci}><Zap size={14} /> {t("god.force")}</button>
    </form>
  );
}

function Locked({ onUnlock }: { onUnlock: () => void }) {
  return (<>
    <p className="hint">{t("god.locked")}</p>
    <button className="btn small" onClick={onUnlock}><KeyRound size={14} /> {t("god.enterCode")}</button>
  </>);
}

/** God Mode for the open game (shown whenever an engine plays in it). */
export function GodCard({ view, admin, paused, onPause, onResume, onForce, onLock, onUnlock }: {
  view: GameView; admin: boolean; paused: boolean; onPause: () => void; onResume: () => void;
  onForce: (uci: string) => void; onLock: (locked: boolean) => void; onUnlock: () => void;
}) {
  const over = view.outcome.type !== "ongoing";
  const engineTurn = !over && !view.seats[view.side]?.human && !view.seats[view.side]?.remote;
  return (
    <section className="card god-card" aria-label={t("god.title")}>
      <div className="card-head"><h3><Zap size={16} /> {t("god.title")}</h3><span className={`tag ${admin ? "good" : "neutral"}`}>{admin ? t("god.on") : t("god.off")}</span></div>
      {!admin ? <Locked onUnlock={onUnlock} /> : (
        <div className="stack tight">
          <p className="hint">{t("god.hint")}</p>
          <div className="row">
            {paused
              ? <button className="btn grow" onClick={onResume} disabled={over}><Play size={14} /> {t("god.resume")}</button>
              : <button className="btn grow" onClick={onPause}><Pause size={14} /> {t("god.pause")}</button>}
            <button className="btn" aria-pressed={view.godLock} onClick={() => onLock(!view.godLock)}>
              {view.godLock ? <Lock size={14} /> : <LockOpen size={14} />} {view.godLock ? t("god.unlockManual") : t("god.lockManual")}
            </button>
          </div>
          {engineTurn
            ? <MovePicker view={view} disabled={view.godLock} onForce={onForce} />
            : <p className="hint">{over ? t("god.over") : t("god.humanTurn")}</p>}
          {view.godLock && <p className="hint">{t("god.lockedManual")}</p>}
        </div>
      )}
    </section>
  );
}

/** God Mode for a running tournament: every game at once, or the watched one. */
export function GodTourney({ admin, round, view, onUnlock, onError }: {
  admin: boolean; round: string | null; view: GameView | null; onUnlock: () => void; onError: (e: unknown) => void;
}) {
  const [g, setG] = useState<GodState | null>(null);
  useEffect(() => {
    api.tournamentGodState().then(setG).catch(() => undefined);
    const un = listen("tournament", () => { api.tournamentGodState().then(setG).catch(() => undefined); });
    return () => { un.then((f) => f()); };
  }, []);
  const send = async (x: { paused?: boolean; locked?: boolean; round?: string; uci?: string }) => {
    try { setG(await api.tournamentGod(x)); } catch (e) { onError(e); }
  };
  const pending = round ? g?.forced[round] : undefined;
  return (
    <div className="stack tight god-card">
      <h4 className="row"><Zap size={14} /> {t("god.title")}</h4>
      {!admin ? <Locked onUnlock={onUnlock} /> : (<>
        <div className="row">
          {g?.paused
            ? <button className="btn grow" onClick={() => send({ paused: false })}><Play size={14} /> {t("god.resumeAll")}</button>
            : <button className="btn grow" onClick={() => send({ paused: true })}><Pause size={14} /> {t("god.pauseAll")}</button>}
          <button className="btn" aria-pressed={!!g?.locked} onClick={() => send({ locked: !g?.locked })}>
            {g?.locked ? <Lock size={14} /> : <LockOpen size={14} />} {g?.locked ? t("god.unlockManual") : t("god.lockManual")}
          </button>
        </div>
        {round && view && view.outcome.type === "ongoing" && (
          <MovePicker view={view} disabled={!!g?.locked} onForce={(uci) => send({ round, uci })} />
        )}
        {pending && <p className="hint">{t("god.pending", { move: view?.legal.find((m) => m.uci === pending)?.san ?? pending })}</p>}
        <p className="hint">{t("god.tourneyHint")}</p>
      </>)}
    </div>
  );
}
