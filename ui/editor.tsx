// Position editor. The UI edits a proposal (piece per cell, side, castling, en
// passant); the Rust core validates every change and builds the real position.
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Eraser, Play, X } from "lucide-react";
import { api, errText, newSpec, type CatalogView, type GameView, type Outcome, type PieceView, type Seat, type SetupCheck, type SetupDesc, type TimeControl } from "./api";
import { outlineFor, sqName, svgInner, toScreen, screenDims } from "./geometry";
import { boardName, errorText, pieceName, reasonText, t, teamName } from "./i18n";

const S = 100;
type Tool = { piece: string; team: number } | "erase" | null;
interface Drag { from: number | null; piece: string; team: number; x: number; y: number }

function parseSq(name: string, w: number): number | null {
  const m = /^([a-z])(\d+)$/.exec(name.trim().toLowerCase());
  if (!m) return null;
  return (parseInt(m[2], 10) - 1) * w + (m[1].charCodeAt(0) - 97);
}

function outcomeText(o: Outcome): string {
  if (o.type === "win") return t("status.winsShort", { reason: reasonText(o.reason) });
  if (o.type === "draw") return t("status.draw", { reason: reasonText(o.reason) });
  return "";
}

export function PositionEditor({ catalog, view, pieces, art, rot, timeControl, onStarted, onClose, initialFen }: {
  catalog: CatalogView; view: GameView; pieces: Map<string, PieceView>; art: (p: PieceView | undefined) => string | null; rot: number;
  timeControl: TimeControl | null; onStarted: (v: GameView) => void; onClose: () => void;
  /** Start from this standard-chess FEN (from picture recognition) instead of the current game. */
  initialFen?: string;
}) {
  const [boardId, setBoardId] = useState(initialFen ? "standard" : view.boardId);
  const board = catalog.boards.find((b) => b.id === boardId) ?? catalog.boards[0];
  const [setup, setSetup] = useState<SetupDesc | null>(null);
  const [tool, setTool] = useState<Tool>(null);
  const [check, setCheck] = useState<SetupCheck | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [epText, setEpText] = useState("");
  const [fen, setFen] = useState("");
  const [drag, setDrag] = useState<Drag | null>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const w = board.width, h = board.height;

  const load = useCallback(async (which: "current" | "start" | "empty", id = boardId) => {
    try {
      const s = await api.setupOf(id, which);
      setSetup(s);
      setEpText(s.ep != null ? sqName(s.ep, catalog.boards.find((b) => b.id === id)?.width ?? 8) : "");
    } catch (e) {
      setProblem(errorText(errText(e)));
    }
  }, [boardId, catalog.boards]);
  useEffect(() => {
    if (!initialFen) return void load("current");
    api.setupFromFen("standard", initialFen).then(setSetup, (e) => { setProblem(errorText(errText(e))); void load("empty", "standard"); });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Live validation by the core.
  useEffect(() => {
    if (!setup) return;
    const h0 = window.setTimeout(() => {
      api.setupCheck(boardId, setup).then((c) => {
        setCheck(c);
        setProblem(c.error ? errorText(c.error) : null);
        if (c.fen) setFen(c.fen);
      }, (e) => { setCheck(null); setProblem(errorText(errText(e))); });
    }, 120);
    return () => window.clearTimeout(h0);
  }, [setup, boardId]);

  const [sw, sh] = screenDims(w, h, rot);
  const pos = (c: number) => toScreen(c, w, h, rot);
  const active = useMemo(() => setup?.active ?? [], [setup]);
  const cellAtSq = useMemo(() => {
    const m = new Map<string, number>();
    active.forEach((on, c) => { if (on) { const [x, y] = toScreen(c, w, h, rot); m.set(`${x},${y}`, c); } });
    return m;
  }, [active, w, h, rot]);
  const cellAtClient = (cx: number, cy: number): number | null => {
    const svg = svgRef.current;
    if (!svg) return null;
    const p = new DOMPoint(cx, cy).matrixTransform(svg.getScreenCTM()!.inverse());
    return cellAtSq.get(`${Math.floor(p.x / S)},${Math.floor(p.y / S)}`) ?? null;
  };

  const edit = (f: (s: SetupDesc) => SetupDesc) => setSetup((s) => (s ? f(s) : s));
  const place = (c: number, v: { piece: string; team: number } | null) =>
    edit((s) => ({ ...s, cells: s.cells.map((x, i) => (i === c ? v : x)), castling: s.castling.filter((q) => q !== c), ep: s.ep === c ? null : s.ep }));

  // Drag from the palette or from the board; dropping off the board removes the piece.
  useEffect(() => {
    if (!drag) return;
    const move = (e: PointerEvent) => setDrag((d) => (d ? { ...d, x: e.clientX, y: e.clientY } : d));
    const up = (e: PointerEvent) => {
      const to = cellAtClient(e.clientX, e.clientY);
      const d = drag;
      setDrag(null);
      if (d.from !== null && to === d.from) return;
      if (d.from !== null) {
        edit((s) => {
          const cells = s.cells.slice();
          cells[d.from!] = null;
          if (to !== null) cells[to] = { piece: d.piece, team: d.team };
          return { ...s, cells, castling: s.castling.filter((q) => q !== d.from && q !== to) };
        });
      } else if (to !== null) {
        place(to, { piece: d.piece, team: d.team });
      }
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, { once: true });
    return () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
  }, [drag]); // eslint-disable-line react-hooks/exhaustive-deps

  function onBoardDown(e: React.PointerEvent) {
    if (e.button !== 0 || !setup) return;
    const c = cellAtClient(e.clientX, e.clientY);
    if (c === null) return;
    const here = setup.cells[c];
    if (tool === "erase") return place(c, null);
    if (tool) {
      const same = here && here.piece === tool.piece && here.team === tool.team;
      return place(c, same ? null : tool);
    }
    if (here) {
      e.preventDefault();
      setDrag({ from: c, piece: here.piece, team: here.team, x: e.clientX, y: e.clientY });
    }
  }

  const teams = board.teams;
  // Castling candidates come from the core (partner and king on their home squares).
  const candidates = (check?.castleCandidates ?? []).flatMap((c) => {
    const x = setup?.cells[c];
    return x ? [{ cell: c, team: x.team, piece: x.piece }] : [];
  });

  const seatsFor = (): Seat[] =>
    boardId === view.boardId && view.seats.length === teams.length
      ? view.seats
      : teams.map((_, i) => (i === 0 ? { human: true, engine: null } : { human: false, engine: newSpec() }));

  async function start() {
    if (!setup) return;
    try {
      onStarted(await api.setupStart(boardId, setup, seatsFor(), teams.length === 2 ? timeControl : null));
    } catch (e) {
      setProblem(errorText(errText(e)));
    }
  }

  const piecesOnBoard = catalog.pieces.filter((p) => !setup || setup.pieces.includes(p.id));
  const ghost = drag && pieces.get(drag.piece);
  const ghostColor = drag ? teams[drag.team]?.color ?? "#888" : "#888";

  return (
    <div className="editor">
      <section className="stage" aria-label={t("editor.title")}>
        <div className="board-area">
          <div className="editor-board" style={{ aspectRatio: `${sw * S + 20} / ${sh * S + 20}` }}>
            <svg ref={svgRef} className="board" viewBox={`-10 -10 ${sw * S + 20} ${sh * S + 20}`} role="img" aria-label={t("editor.boardAria")}
              onPointerDown={onBoardDown} onContextMenu={(e) => { e.preventDefault(); const c = cellAtClient(e.clientX, e.clientY); if (c !== null) place(c, null); }}>
              <rect x={-10} y={-10} width={sw * S + 20} height={sh * S + 20} rx={12} className="board-frame" />
              {active.map((on, c) => {
                if (!on) return null;
                const [x, y] = pos(c);
                return <rect key={c} data-ecell={c} x={x * S} y={y * S} width={S} height={S} className={(c % w + Math.floor(c / w)) % 2 ? "sq light" : "sq dark"} />;
              })}
              {setup?.ep != null && (() => { const [x, y] = pos(setup.ep); return <rect x={x * S} y={y * S} width={S} height={S} className="hl-sel" />; })()}
              {setup?.cells.map((cell, c) => {
                if (!cell || (drag && drag.from === c)) return null;
                const [x, y] = pos(c);
                const pv = pieces.get(cell.piece);
                const color = teams[cell.team]?.color ?? "#888";
                const markup = art(pv);
                return (
                  <g key={c} className="piece" style={{ transform: `translate(${x * S}px, ${y * S}px)`, color, ["--pc-outline" as string]: outlineFor(color) } as CSSProperties}>
                    {markup ? <svg x={4} y={4} width={S - 8} height={S - 8} viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} /> : <text x={S / 2} y={S / 2 + 14} textAnchor="middle" className="glyph">{pv?.symbol ?? "?"}</text>}
                    <title>{t("board.pieceOn", { team: teamName(teams[cell.team]?.name ?? ""), piece: pv ? pieceName(pv.id, pv.name) : cell.piece, sq: sqName(c, w) })}</title>
                  </g>
                );
              })}
            </svg>
          </div>
        </div>
      </section>

      <aside className="side" aria-label={t("editor.controls")}>
        <section className="card">
          <div className="card-head">
            <h3>{t("editor.title")}</h3>
            <button className="btn icon small ghost" aria-label={t("editor.close")} onClick={onClose}><X size={16} /></button>
          </div>
          <label>{t("play.board")}
            <select value={boardId} onChange={(e) => { setBoardId(e.target.value); setCheck(null); load("start", e.target.value); }}>
              {catalog.boards.map((b) => <option key={b.id} value={b.id}>{boardName(b.id, b.name)}</option>)}
            </select>
          </label>
          <div className="row wrap">
            <button className="btn small" onClick={() => load("start")}>{t("editor.startPos")}</button>
            <button className="btn small" onClick={() => load("empty")}>{t("editor.clear")}</button>
            {boardId === view.boardId && <button className="btn small" onClick={() => load("current")}>{t("editor.current")}</button>}
          </div>

          <p className="eyebrow">{t("editor.palette")}</p>
          {teams.map((tm, ti) => (
            <div key={ti} className="palette" role="group" aria-label={t("editor.paletteOf", { team: teamName(tm.name) })}>
              {piecesOnBoard.map((p) => {
                const sel = tool !== null && tool !== "erase" && tool.piece === p.id && tool.team === ti;
                const markup = art(pieces.get(p.id));
                return (
                  <button key={p.id} className="pal" aria-pressed={sel} title={`${teamName(tm.name)} · ${pieceName(p.id, p.name)}`} aria-label={`${teamName(tm.name)} · ${pieceName(p.id, p.name)}`}
                    style={{ color: tm.color, ["--pc-outline" as string]: outlineFor(tm.color) } as CSSProperties}
                    onClick={() => setTool(sel ? null : { piece: p.id, team: ti })}
                    onPointerDown={(e) => { if (e.button === 0) setDrag({ from: null, piece: p.id, team: ti, x: e.clientX, y: e.clientY }); }}>
                    {markup ? <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} /> : <span className="glyph-sm">{p.symbol}</span>}
                  </button>
                );
              })}
            </div>
          ))}
          <div className="row">
            <button className="btn small" aria-pressed={tool === "erase"} onClick={() => setTool(tool === "erase" ? null : "erase")}><Eraser size={14} /> {t("editor.erase")}</button>
            <span className="hint">{t("editor.howTo")}</span>
          </div>

          <p className="eyebrow">{t("editor.sideToMove")}</p>
          <div className="chips" role="radiogroup" aria-label={t("editor.sideToMove")}>
            {teams.map((tm, ti) => (
              <button key={ti} className="chip" role="radio" aria-checked={setup?.side === ti} onClick={() => edit((s) => ({ ...s, side: ti }))}>
                <span className="swatch" style={{ background: tm.color }} /> {teamName(tm.name)}
              </button>
            ))}
          </div>

          {candidates.length > 0 && (
            <>
              <p className="eyebrow">{t("editor.castling")}</p>
              {candidates.map((cd) => (
                <label key={cd.cell} className="check">
                  <input type="checkbox" checked={!!setup?.castling.includes(cd.cell)}
                    onChange={(e) => edit((s) => ({ ...s, castling: e.target.checked ? [...s.castling, cd.cell] : s.castling.filter((q) => q !== cd.cell) }))} />
                  {t("editor.castleWith", { team: teamName(teams[cd.team]?.name ?? ""), piece: pieceName(cd.piece, pieces.get(cd.piece)?.name ?? cd.piece), sq: sqName(cd.cell, w) })}
                </label>
              ))}
            </>
          )}

          {teams.length === 2 && (
            <div className="row wrap">
              <label>{t("editor.ep")}
                <input value={epText} style={{ width: 90 }} placeholder="e3" onChange={(e) => {
                  setEpText(e.target.value);
                  const c = e.target.value.trim() ? parseSq(e.target.value, w) : null;
                  edit((s) => ({ ...s, ep: c }));
                }} />
              </label>
              <label className="grow">{t("editor.fen")}
                <input className="mono" value={fen} onChange={(e) => setFen(e.target.value)}
                  onKeyDown={async (e) => {
                    if (e.key !== "Enter") return;
                    try { const s = await api.setupFromFen(boardId, fen); setSetup(s); setEpText(s.ep != null ? sqName(s.ep, w) : ""); } catch (er) { setProblem(errorText(errText(er))); }
                  }} />
              </label>
            </div>
          )}

          <div className={`editor-status${problem ? " bad" : ""}`} role="status" aria-live="polite">
            {problem ? problem : check ? `${t("editor.valid", { n: check.legal })}${check.outcome && check.outcome.type !== "ongoing" ? ` · ${outcomeText(check.outcome)}` : ""}` : t("common.loading")}
          </div>
          <button className="btn primary block" onClick={start} disabled={!!problem || !check}><Play size={16} /> {t("editor.startHere")}</button>
          <p className="hint">{t("editor.seatsHint")}</p>
        </section>
      </aside>

      {drag && (
        <div className="drag-ghost" style={{ transform: `translate(${drag.x - 32}px, ${drag.y - 32}px)`, color: ghostColor, ["--pc-outline" as string]: outlineFor(ghostColor) } as CSSProperties} aria-hidden>
          {ghost && art(ghost) && <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(art(ghost)!) }} />}
        </div>
      )}
    </div>
  );
}
