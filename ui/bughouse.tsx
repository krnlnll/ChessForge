// Bughouse over LAN: four players, two linked boards, teams of two. The host's
// core holds both games and both clocks and checks every move; this screen only
// shows the boards and sends intents.
import { useMemo, useState, type CSSProperties } from "react";
import { DoorOpen, Flag, LogIn, Server, Users } from "lucide-react";
import { api, type BugView, type GameView, type PieceView, type TimeControl } from "./api";
import { Board } from "./Board";
import { outlineFor, svgInner } from "./geometry";
import { ClockFace, TimeControlPicker } from "./clock";
import { pieceName, reasonText, t } from "./i18n";

export const BUG_PORT = 47810;
/** Team of a seat: 0 for seats 0 and 3 (A White + B Black), 1 for seats 1 and 2. */
export const teamOf = (seat: number) => (seat === 0 || seat === 3 ? 0 : 1);
const seatLabel = (seat: number) => t("bug.seat", { board: t(seat < 2 ? "bug.boardA" : "bug.boardB"), color: t(seat % 2 ? "bug.black" : "bug.white") });

function why(reason: string): string {
  const left = /^(.+) left the match$/.exec(reason);
  return left ? t("bug.left", { name: left[1] }) : reasonText(reason);
}

/** Drawer part (LAN drawer): host or join a Bughouse match. */
export function BughousePanel({ bug, name, timeControl, setTimeControl, onBug, onError }: {
  bug: BugView | null; name: string; timeControl: TimeControl | null; setTimeControl: (tc: TimeControl | null) => void;
  onBug: (v: BugView) => void; onError: (e: unknown) => void;
}) {
  const [port, setPort] = useState(BUG_PORT);
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const who = name.trim() || t("lan.defaultName");
  const run = async (p: Promise<BugView>) => {
    setBusy(true);
    try { onBug(await p); } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const open = bug && bug.role !== "off";
  return (
    <div className="stack">
      <div className="section-title"><h3><Users size={16} /> {t("bug.title")}</h3></div>
      <p className="hint">{t("bug.intro")}</p>
      {open ? (
        <div className="row">
          <span className="grow small">{bug.role === "host" ? t("bug.hosting") : t("bug.joined")}</span>
          <button className="btn" onClick={() => run(api.bugLeave())}><DoorOpen size={15} /> {t("bug.leave")}</button>
        </div>
      ) : (<>
        <TimeControlPicker value={timeControl} onChange={setTimeControl} twoTeams />
        <div className="row">
          <label className="field small">{t("lan.port")}
            <input className="mono" type="number" min={1024} max={65535} value={port} onChange={(e) => setPort(Number(e.target.value) || BUG_PORT)} />
          </label>
          <button className="btn primary grow" disabled={busy} onClick={() => run(api.bugHost(who, port, timeControl))}><Server size={15} /> {t("bug.host")}</button>
        </div>
        <form className="row" onSubmit={(e) => { e.preventDefault(); run(api.bugJoin(address, who)); }}>
          <input className="grow mono" value={address} onChange={(e) => setAddress(e.target.value)} placeholder={t("bug.addressPlaceholder")} aria-label={t("lan.address")} />
          <button className="btn" type="submit" disabled={busy || !address.trim()}><LogIn size={15} /> {t("lan.join")}</button>
        </form>
      </>)}
    </div>
  );
}

/** Main area while a match is open (or just ended): the waiting room, then both boards. */
export function BughouseScreen({ bug, pieces, art, coords, showLegal, width, onBug, onError }: {
  bug: BugView; pieces: Map<string, PieceView>; art: (p: PieceView | undefined) => string | null;
  coords: boolean; showLegal: boolean; width: number; onBug: (v: BugView) => void; onError: (e: unknown) => void;
}) {
  const [dropKind, setDropKind] = useState<string | null>(null);
  const receivedAt = useMemo(() => performance.now(), [bug]); // eslint-disable-line react-hooks/exhaustive-deps
  const live = bug.role !== "off" && !bug.result;
  const me = bug.you;
  const myBoard = me >> 1, myColor = me % 2;
  const act = async (p: Promise<BugView>) => {
    try { onBug(await p); return true; } catch (e) { onError(e); return false; }
  };
  const header = (
    <div className="bug-head">
      {bug.result ? (
        <b role="status">{bug.result.team === null
          ? t("bug.drawn", { why: why(bug.result.reason), board: t(bug.result.board ? "bug.boardB" : "bug.boardA") })
          : t(bug.result.team === teamOf(me) ? "bug.youWin" : "bug.youLose", { team: t(bug.result.team ? "bug.team2" : "bug.team1"), why: why(bug.result.reason), board: t(bug.result.board ? "bug.boardB" : "bug.boardA") })}</b>
      ) : bug.reason ? <b role="status">{why(bug.reason)}</b> : (
        <span>{t("bug.youAre", { seat: seatLabel(me), team: t(teamOf(me) ? "bug.team2" : "bug.team1"), partner: bug.names[3 - me] ?? "…" })}</span>
      )}
      <span className="grow" />
      {live && bug.boards.length > 0 && <button className="btn small danger" onClick={() => act(api.bugResign())}><Flag size={14} /> {t("bug.resign")}</button>}
      <button className="btn small" onClick={() => act(bug.role === "off" ? Promise.resolve({ ...bug, boards: [], reason: null }) : api.bugLeave())}><DoorOpen size={14} /> {t(bug.role === "off" ? "bug.close" : "bug.leave")}</button>
    </div>
  );
  if (bug.boards.length === 0) {
    return (
      <div className="bug-screen">
        {header}
        <section className="card bug-room" aria-label={t("bug.room")}>
          <h3>{t("bug.room")}</h3>
          {bug.role === "host" && <p className="hint">{t("bug.joinAt", { addr: (bug.addresses.length ? bug.addresses : ["127.0.0.1"]).map((a) => `${a}:${bug.port}`).join(" · ") })}</p>}
          <ul className="list">
            {[0, 3, 1, 2].map((s) => (
              <li key={s}><b>{t(teamOf(s) ? "bug.team2" : "bug.team1")}</b> · {seatLabel(s)}: {bug.names[s] ?? <span className="hint">{t("bug.free")}</span>}{s === me ? ` (${t("bug.you")})` : ""}</li>
            ))}
          </ul>
          <p className="hint">{t("bug.startsWhenFull")}</p>
        </section>
      </div>
    );
  }
  const size = Math.max(220, Math.min(520, (width - 48) / 2));
  const strip = (v: GameView, b: number, color: number) => {
    const seat = 2 * b + color;
    const mine = live && seat === me && v.side === color;
    return (
      <div className={`player${v.side === color && live ? " on" : ""}`} style={{ width: size }}>
        <span className="swatch" style={{ background: v.teams[color].color }} />
        <b>{bug.names[seat] ?? "?"}</b>
        <span className="seat-label grow">{t(teamOf(seat) ? "bug.team2" : "bug.team1")}{seat === me ? ` · ${t("bug.you")}` : seat === 3 - me ? ` · ${t("bug.partner")}` : ""}</span>
        <span className="pocket" role="group" aria-label={t("bug.pocket", { name: bug.names[seat] ?? "?" })}>
          {v.hands[color]?.length === 0 && <span className="hint">{t("variant.handEmpty")}</span>}
          {v.hands[color]?.map((h) => {
            const pv = pieces.get(h.piece);
            const markup = art(pv);
            const col = v.teams[color].color;
            return (
              <button key={h.piece} className="pocket-piece" aria-pressed={mine && dropKind === h.piece} disabled={!mine}
                aria-label={t("variant.dropAria", { piece: pv ? pieceName(pv.id, pv.name) : h.piece, n: h.count })}
                onClick={() => setDropKind(dropKind === h.piece ? null : h.piece)}
                style={{ color: col, ["--pc-outline" as string]: outlineFor(col) } as CSSProperties}>
                {markup ? <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} /> : pv?.symbol}
                {h.count > 1 && <b>{h.count}</b>}
              </button>
            );
          })}
        </span>
        {v.clock && <ClockFace clock={v.clock} team={color} receivedAt={receivedAt} onExpire={() => undefined} />}
      </div>
    );
  };
  return (
    <div className="bug-screen">
      {header}
      <div className="bug-boards">
        {[myBoard, 1 - myBoard].map((b) => {
          const v = bug.boards[b];
          // Your board from your side; your partner's from theirs (the other colour).
          const bottom = b === myBoard ? myColor : 1 - myColor;
          const interactive = live && b === myBoard && v.side === myColor;
          return (
            <section key={b} className="bug-board" aria-label={t(b ? "bug.boardB" : "bug.boardA")}>
              <p className="eyebrow">{t(b ? "bug.boardB" : "bug.boardA")}{b === myBoard ? ` · ${t("bug.yourBoard")}` : ` · ${t("bug.partnerBoard")}`}</p>
              {strip(v, b, 1 - bottom)}
              <div className="board-wrap" style={{ width: size, height: size }}>
                <Board view={v} pieces={pieces} art={art} rot={bottom === 0 ? 0 : 2} interactive={interactive} coords={coords} showLegal={showLegal}
                  marks={{ arrows: [], blocks: [], dots: [] }}
                  dropKind={interactive ? dropKind : null} onDropDone={() => setDropKind(null)}
                  onMove={(uci) => act(api.bugMove(b, uci))} />
              </div>
              {strip(v, b, bottom)}
            </section>
          );
        })}
      </div>
    </div>
  );
}
