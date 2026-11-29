// Welcome screen: Quick Play, Continue last game, and your stats. Data from the core.
import { useEffect, useState } from "react";
import { History, Swords, X } from "lucide-react";
import { api, type WelcomeInfo } from "./api";
import { boardName, t } from "./i18n";
import { Toggle } from "./ui";

export function Welcome({ boards, onQuick, onContinue, onClose, show, setShow }: {
  boards: { id: string; name: string }[]; onQuick: () => void; onContinue: () => void; onClose: () => void;
  show: boolean; setShow: (v: boolean) => void;
}) {
  const [info, setInfo] = useState<WelcomeInfo | null>(null);
  useEffect(() => { api.welcomeInfo().then(setInfo).catch(() => setInfo(null)); }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  const last = info?.last;
  const board = last ? boards.find((b) => b.id === last.boardId) : undefined;
  const score = info && info.games ? Math.round(((info.wins + info.draws / 2) / info.games) * 100) : null;
  return (
    <div className="modal-back welcome-back">
      <div className="modal welcome" role="dialog" aria-modal="true" aria-labelledby="welcome-title">
        <div className="row between">
          <p className="eyebrow">ChessForge</p>
          <button className="btn icon small ghost" aria-label={t("welcome.close")} onClick={onClose}><X size={16} /></button>
        </div>
        <h1 id="welcome-title">{t("welcome.title")}</h1>
        <div className="welcome-actions">
          <button className="welcome-tile primary" onClick={onQuick} autoFocus>
            <Swords size={26} /><b>{t("welcome.quick")}</b><span>{t("welcome.quickSub")}</span>
          </button>
          <button className="welcome-tile" onClick={onContinue} disabled={!last}>
            <History size={26} /><b>{t("welcome.continue")}</b>
            <span>{last ? t("welcome.continueSub", { board: board ? boardName(board.id, board.name) : last.boardId, n: last.plies, date: new Date(last.ts * 1000).toLocaleString() }) : t("welcome.nothing")}</span>
          </button>
        </div>
        {info && (
          <div className="stat-grid">
            <div className="stat"><b>{info.games}</b><span>{t("welcome.games")}</span></div>
            <div className="stat"><b>{score !== null ? `${score}%` : "–"}</b><span>{t("welcome.score", { w: info.wins, d: info.draws, l: info.losses })}</span></div>
            <div className="stat"><b>{info.puzzlesSolved}/{info.puzzles}</b><span>{t("welcome.puzzles")}</span></div>
            <div className="stat"><b>{info.topEngine ? info.topEngine[1] : "–"}</b><span>{info.topEngine ? t("welcome.topEngine", { name: info.topEngine[0] }) : t("welcome.noRatings")}</span></div>
          </div>
        )}
        <Toggle label={t("welcome.showAtStart")} checked={show} onChange={setShow} />
      </div>
    </div>
  );
}
