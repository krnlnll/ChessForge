// Desktop widget: a small always-on-top window with the exercise of the day.
// It reads the puzzle without touching the game in the main window
// (puzzle_peek), and answers are checked and counted by the core like any puzzle.
import { useCallback, useEffect, useMemo, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { api, errText, type GameView, type PieceView } from "./api";
import { Board } from "./Board";
import { allThemes, applyTheme, defaultChoice } from "./themes";
import { allSets, artFor } from "./pieceSets";
import { errorText, setLang, t, teamName, type Lang } from "./i18n";

export const WIDGET_LABEL = "widget";

/** Open (or bring forward) the widget window. */
export async function openWidget() {
  const old = await WebviewWindow.getByLabel(WIDGET_LABEL);
  if (old) {
    await old.show();
    await old.setFocus();
    return;
  }
  new WebviewWindow(WIDGET_LABEL, { url: "index.html#widget", title: "ChessForge", width: 340, height: 430, resizable: true, alwaysOnTop: true, skipTaskbar: true, minimizable: false });
}

/** A random unsolved puzzle other than `skip`; when all are solved, any other one (they can be replayed). */
function pick(list: { id: number; solved: boolean }[], skip: number | null): number | null {
  const others = list.filter((p) => p.id !== skip);
  const open = others.filter((p) => !p.solved);
  const from = open.length ? open : others.length ? others : list;
  return from.length ? from[Math.floor(Math.random() * from.length)].id : null;
}

export function Widget() {
  const [view, setView] = useState<GameView | null>(null);
  const [id, setId] = useState<number | null>(null);
  const [status, setStatus] = useState<"none" | "solve" | "right" | "wrong">("solve");
  const [msg, setMsg] = useState("");
  const [pieces, setPieces] = useState(new Map<string, PieceView>());
  const [pieceSet, setPieceSet] = useState("minimal");
  const [sets, setSets] = useState(allSets([]));
  const art = useCallback((p: PieceView | undefined) => artFor(sets, pieceSet, p), [sets, pieceSet]);
  const [pinned, setPinned] = useState(true);

  const load = useCallback(async (pid: number | null) => {
    setId(pid);
    if (pid === null) { setStatus("none"); setView(null); return; }
    setStatus("solve");
    setView(await api.puzzlePeek(pid, []));
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const [c, s, daily] = await Promise.all([api.catalog(), api.settingsGet(), api.dailyStatus()]);
        const ui = s.ui ? JSON.parse(s.ui) : {};
        setLang((ui.lang ?? "en") as Lang);
        applyTheme(ui.theme ?? defaultChoice, allThemes(c.themes), ui.custom ?? {});
        setPieces(new Map(c.pieces.map((p) => [p.id, p])));
        setSets(allSets(c.pieceSets));
        setPieceSet(ui.pieceSet ?? "minimal");
        await load(daily.puzzle ?? pick(await api.puzzlesList(), null));
      } catch (e) { setMsg(errorText(errText(e))); }
    })();
  }, [load]);

  const next = useMemo(() => async () => {
    try { await load(pick(await api.puzzlesList(), id)); } catch (e) { setMsg(errorText(errText(e))); }
  }, [id, load]);

  return (
    <div className="widget">
      <div className="widget-head">
        <b>{t("widget.title")}</b>
        <button className="btn small ghost" aria-pressed={pinned} onClick={async () => { await getCurrentWindow().setAlwaysOnTop(!pinned); setPinned(!pinned); }}>{t("widget.pin")}</button>
      </div>
      {status === "none" && <p className="hint">{t("widget.none")}</p>}
      {view && id !== null && (
        <>
          <p className="small">{status === "right" ? t("widget.right") : status === "wrong" ? t("widget.wrong") : t("widget.find", { team: teamName(view.teams[view.side]?.name ?? "") })}</p>
          <div className="widget-board">
            <Board view={view} pieces={pieces} art={art} rot={view.side === 1 ? 2 : 0} interactive={status === "solve" || status === "wrong"} coords={false} showLegal
              marks={{ arrows: [], blocks: [], dots: [] }}
              onMove={async (uci) => {
                try {
                  const r = await api.puzzleAttempt(id, uci);
                  if (r.attempt.correct) {
                    setView(await api.puzzlePeek(id, [uci]));
                    setStatus("right");
                  } else {
                    setStatus("wrong");
                  }
                  return r.attempt.correct;
                } catch (e) { setMsg(errorText(errText(e))); return false; }
              }} />
          </div>
        </>
      )}
      <div className="row">
        <button className="btn small" onClick={next}>{t("widget.another")}</button>
      </div>
      {msg && <p className="hint small">{msg}</p>}
    </div>
  );
}
