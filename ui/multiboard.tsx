// Many games at once: every game as a small tile. Clicking a tile opens it full
// size (the core swaps it in); the others stay live as tiles: engine games keep
// playing in the core, tournament games keep streaming. Read-only tiles here.
import { Plus, X } from "lucide-react";
import type { BoardsView, GameView, PieceView } from "./api";
import { Board } from "./Board";
import type { LiveGame } from "./compete";
import { engineName, reasonText, t, teamName } from "./i18n";

const NO_MARKS = { arrows: [], blocks: [], dots: [] };

function seatName(v: GameView, i: number) {
  const s = v.seats[i];
  if (!s) return teamName(v.teams[i]?.name ?? "");
  if (s.remote) return s.remote;
  return s.human ? t("seat.human") : s.engine ? engineName(s.engine) : t("seat.human");
}

function status(v: GameView) {
  if (v.outcome.type === "win") return t("multi.won", { team: teamName(v.teams[v.outcome.team]?.name ?? ""), reason: reasonText(v.outcome.reason) });
  if (v.outcome.type === "draw") return t("multi.drawn", { reason: reasonText(v.outcome.reason) });
  const s = v.seats[v.side];
  return s?.human ? t("multi.yourMove", { team: teamName(v.teams[v.side]?.name ?? "") }) : t("multi.engineMove", { team: teamName(v.teams[v.side]?.name ?? "") });
}

export function MultiBoard({ boards, openView, live, pieces, art, size, onOpen, onAdd, onClose, onWatch }: {
  boards: BoardsView | null; openView: GameView; live: LiveGame[]; pieces: Map<string, PieceView>;
  art: (p: PieceView | undefined) => string | null; size: number;
  onOpen: (id: number) => void; onAdd: () => void; onClose: (id: number) => void; onWatch: (round: string) => void;
}) {
  const tiles = boards?.tiles ?? [];
  const board = (v: GameView) => (
    <div className="tile-board" style={{ width: size, height: (size * (v.height * 100 + 20)) / (v.width * 100 + 20) }}>
      <Board view={v} pieces={pieces} art={art} rot={0} interactive={false} coords={false} marks={NO_MARKS} showLegal={false} onMove={async () => false} />
    </div>
  );
  return (
    <div className="multi" aria-label={t("multi.title")}>
      <div className="multi-head">
        <h2>{t("multi.title")}</h2>
        <span className="hint grow">{t("multi.hint")}</span>
        <button className="btn" onClick={onAdd}><Plus size={15} /> {t("multi.add")}</button>
      </div>
      <div className="multi-grid">
        {tiles.map((tile) => {
          const v = tile.active ? openView : tile.view;
          const human = v.outcome.type === "ongoing" && !!v.seats[v.side]?.human;
          return (
            <div key={tile.id} className={`tile${tile.active ? " active" : ""}${human ? " waiting" : ""}`}>
              <button className="tile-open" onClick={() => onOpen(tile.id)} aria-label={t("multi.open", { n: tile.id, a: seatName(v, 0), b: seatName(v, 1) })}>
                {board(v)}
                <span className="tile-names"><b>{seatName(v, 0)}</b> – <b>{seatName(v, 1)}</b></span>
                <span className="tile-status">{tile.active ? `${t("multi.openNow")} · ` : ""}{status(v)} · {t("moves.plies", { n: v.history.length })}</span>
              </button>
              {!tile.active && (
                <button className="btn icon small ghost tile-close" aria-label={t("multi.close", { n: tile.id })} onClick={() => onClose(tile.id)}><X size={14} /></button>
              )}
            </div>
          );
        })}
        {live.map((g) => (
          <div key={g.round} className="tile tourney">
            <button className="tile-open" onClick={() => onWatch(g.round)} aria-label={t("multi.watch", { round: g.round })}>
              {board(g.view)}
              <span className="tile-names"><b>{g.white}</b> – <b>{g.black}</b></span>
              <span className="tile-status">{t("multi.tourney", { round: g.round })} · {t("moves.plies", { n: g.view.history.length })}</span>
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}
