import { useEffect, useMemo, useRef, useState } from "react";
import { api, DROP, DUCK, type GameView, type LegalView, type PieceView } from "./api";
import { hexLayout, hexPoints, outlineFor, pieceKeys, screenDims, sqName, svgInner, toScreen } from "./geometry";
import { boardName, pieceName, t, teamName } from "./i18n";

export interface Arrow {
  from: number; to: number; color: string; width?: number; opacity?: number;
  /** Colour-blind mode: dash pattern, head shape and a contrasting halo. */
  dash?: string; head?: "arrow" | "square" | "dot"; halo?: boolean;
}
export interface Block { cell: number; color: string; dashed?: boolean }
export interface Dot { cell: number; label: string; color: string }
export interface Ring { cell: number; color: string }
export interface Marks { arrows: Arrow[]; blocks: Block[]; dots: Dot[]; rings?: Ring[] }

const S = 100;
const LIFT = 1.14;
const DRAG_PX = 4;

interface Props {
  view: GameView;
  pieces: Map<string, PieceView>;
  art: (p: PieceView | undefined) => string | null;
  rot: number;
  interactive: boolean;
  /** Ask the Rust core to play; resolves false if it was rejected. */
  onMove: (uci: string) => Promise<boolean>;
  marks: Marks;
  coords: boolean;
  showLegal: boolean;
  /** Moves offered for interaction (defaults to the legal moves; pre-move hints otherwise). */
  legal?: LegalView[];
  /** Crazyhouse: piece id selected in the hand; its drop squares become targets. */
  dropKind?: string | null;
  onDropDone?: () => void;
  /** Right-click drawing: an arrow (drag) or a circle (same square); colour from modifier keys. */
  onAnnotate?: (from: number, to: number, color: "G" | "R" | "B" | "Y") => void;
  /** Epic mode: fire where a piece is captured, a cinematic beat on check and mate. */
  epic?: boolean;
}

/** Flames of an epic capture: x offset, height scale, delay (s). */
const FLAMES: [number, number, number][] = [[-24, 0.75, 0.02], [-12, 1.05, 0.06], [0, 1.35, 0], [12, 1.1, 0.08], [24, 0.8, 0.04], [-6, 0.7, 0.14], [7, 0.8, 0.12]];
/** Embers: direction (radians) and distance. */
const EMBERS = Array.from({ length: 16 }, (_, i) => [(-Math.PI / 2) + Math.sin(i * 2.4) * 1.3, 60 + ((i * 37) % 70)] as [number, number]);
interface Fx { cursor: number; capture: number | null; check: number | null; mate: boolean }

interface Drag { cell: number; pointerId: number; x0: number; y0: number; moved: boolean; wasSelected: boolean; el: SVGGElement | null }

export function Board({ view, pieces, art, rot, interactive, onMove, marks, coords, showLegal, legal, dropKind, onDropDone, onAnnotate, epic = false }: Props) {
  const annoFrom = useRef<number | null>(null);
  const [sel, setSel] = useState<number | null>(null);
  const [promo, setPromo] = useState<LegalView[] | null>(null);
  const [dragCell, setDragCell] = useState<number | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [cursor, setCursor] = useState<number | null>(null);
  const [focused, setFocused] = useState(false);
  const [said, setSaid] = useState("");
  const svgRef = useRef<SVGSVGElement>(null);
  const fx = useRef<Fx | null>(null);
  const drag = useRef<Drag | null>(null);
  const displaced = useRef<{ el: SVGGElement; home: string } | null>(null);
  const prev = useRef<{ view: GameView | null; keys: Map<number, number> }>({ view: null, keys: new Map() });
  const keys = useMemo(() => pieceKeys(prev.current.view, prev.current.keys, view), [view]);
  useEffect(() => {
    prev.current = { view, keys };
    setSel(null);
    setPromo(null);
    displaced.current = null;
  }, [view, keys]);

  const { width: w, height: h } = view;
  const hexL = useMemo(() => (view.hex ? hexLayout(view.active, w, rot) : null), [view.hex, view.active, w, rot]);
  const [sw, sh] = hexL ? hexL.dims : screenDims(w, h, rot);
  const pos = (c: number): [number, number] => (hexL ? hexL.pos[c] : toScreen(c, w, h, rot));
  /** A cell's outline: a square, or a hexagon on hex boards. */
  const shape = (c: number, inset: number, className: string, key?: string, style?: React.CSSProperties, extra?: Record<string, unknown>) => {
    const [x, y] = pos(c);
    return hexL
      ? <polygon key={key} points={hexPoints(x * S, y * S, S, inset)} className={className} style={style} {...extra} />
      : <rect key={key} x={x * S + inset} y={y * S + inset} width={S - 2 * inset} height={S - 2 * inset} className={className} style={style} {...extra} />;
  };
  const centre = (c: number): [number, number] => {
    const [x, y] = pos(c);
    return [x * S + S / 2, y * S + S / 2];
  };
  const home = (c: number) => {
    const [x, y] = pos(c);
    return `translate(${x * S}px, ${y * S}px)`;
  };
  // Screen square -> cell (only active cells).
  const cellAtSq = useMemo(() => {
    const m = new Map<string, number>();
    view.active.forEach((on, c) => {
      if (!on) return;
      const [x, y] = toScreen(c, w, h, rot);
      m.set(`${x},${y}`, c);
    });
    return m;
  }, [view.active, w, h, rot]);

  const offered = legal ?? view.legal;
  const movesFrom = (c: number) => offered.filter((m) => m.from === c);
  const dropTargets = dropKind ? offered.filter((m) => m.from === DROP && m.promo === dropKind) : [];
  // Duck Chess, second half of the turn: any highlighted empty square takes the duck.
  const duckTargets = view.duckDue ? offered.filter((m) => m.from === DUCK) : [];
  const targets = view.duckDue ? duckTargets : dropKind ? dropTargets : sel === null ? [] : movesFrom(sel);

  function svgPoint(e: { clientX: number; clientY: number }): [number, number] {
    const svg = svgRef.current!;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(svg.getScreenCTM()!.inverse());
    return [p.x, p.y];
  }
  const cellAt = (x: number, y: number): number | null => {
    if (!hexL) return cellAtSq.get(`${Math.floor(x / S)},${Math.floor(y / S)}`) ?? null;
    let best: number | null = null, bd = S * 0.58;
    view.active.forEach((on, c) => {
      if (!on) return;
      const [cx, cy] = centre(c);
      const dd = Math.hypot(cx - x, cy - y);
      if (dd < bd) { bd = dd; best = c; }
    });
    return best;
  };
  const pieceEl = (c: number) => svgRef.current?.querySelector<SVGGElement>(`g.piece[data-cell="${c}"]`) ?? null;

  function restore() {
    const d = displaced.current;
    if (!d) return;
    d.el.style.transform = d.home;
    displaced.current = null;
  }

  /** Try a move from `from` to `to`; the Rust core still decides legality. */
  function attempt(from: number, to: number) {
    const ms = movesFrom(from).filter((m) => m.to === to);
    if (ms.length > 1) {
      setPromo(ms);
      return true;
    }
    if (ms.length === 1) {
      onMove(ms[0].uci).then((ok) => {
        if (!ok) restore();
      });
      return true;
    }
    return false;
  }

  // ---- keyboard play: arrows move a cursor, Enter/Space picks or places, Esc cancels ----
  const describe = (c: number) => {
    const cell = view.cells[c];
    if (!cell) return t("board.kbEmpty", { sq: sqName(c, w) });
    const pv = pieces.get(cell.piece);
    return t("board.pieceOn", { team: teamName(view.teams[cell.team]?.name ?? ""), piece: pv ? pieceName(pv.id, pv.name) : cell.piece, sq: sqName(c, w) });
  };
  const startCell = () => {
    const mine = view.cells.findIndex((c, i) => c && c.team === view.side && offered.some((m) => m.from === i));
    return mine >= 0 ? mine : view.active.findIndex((a) => a);
  };
  function onKey(e: React.KeyboardEvent<SVGSVGElement>) {
    const dirs: Record<string, [number, number]> = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] };
    const cur = cursor ?? startCell();
    // Hex boards: the six neighbour directions on Q E / A D / Z C.
    const r3 = Math.sqrt(3) / 2;
    const hexDirs: Record<string, [number, number]> = { q: [-0.5, -r3], e: [0.5, -r3], a: [-1, 0], d: [1, 0], z: [-0.5, r3], c: [0.5, r3] };
    const k = e.key.toLowerCase();
    if (k === "i" && !e.ctrlKey && !e.metaKey) {
      // Read the whole position: every piece, team by team.
      e.preventDefault();
      const parts = view.teams.map((tm, ti) => {
        const own = view.cells.map((cell, c) => (cell && cell.team === ti ? describe(c) : null)).filter(Boolean);
        return t("board.kbTeamList", { team: teamName(tm.name), n: own.length, list: own.join(", ") });
      });
      setSaid(parts.join(". "));
      return;
    }
    if ((dirs[e.key] || (hexDirs[k] && !e.ctrlKey && !e.metaKey)) && hexL) {
      // Hex: the nearest cell whose direction is closest to the key's.
      e.preventDefault();
      if (hexDirs[k] && !dirs[e.key]) void api.challengeUsed("hexKeys").catch(() => undefined);
      const [dx, dy] = dirs[e.key] ?? hexDirs[k];
      const [x0, y0] = centre(cur);
      let best: number | null = null, score = Infinity;
      view.active.forEach((on, c) => {
        if (!on || c === cur) return;
        const [x1, y1] = centre(c);
        const vx = x1 - x0, vy = y1 - y0, len = Math.hypot(vx, vy);
        const along = (vx * dx + vy * dy) / len;
        if (along < 0.45) return;
        const sc = len * (2 - along);
        if (sc < score) { score = sc; best = c; }
      });
      if (best !== null) {
        const c: number = best;
        setCursor(c);
        setSaid(describe(c) + (targets.some((m) => m.to === c) ? ` · ${t("board.kbTarget")}` : ""));
      }
      return;
    }
    if (dirs[e.key]) {
      e.preventDefault();
      const [dx, dy] = dirs[e.key];
      let [x, y] = pos(cur);
      for (let k = 0; k < Math.max(sw, sh); k++) {
        x += dx;
        y += dy;
        const c = cellAtSq.get(`${x},${y}`);
        if (c !== undefined) {
          setCursor(c);
          const hint = targets.some((m) => m.to === c) ? ` · ${t("board.kbTarget")}` : "";
          setSaid(describe(c) + hint);
          return;
        }
        if (x < -1 || y < -1 || x > sw || y > sh) return;
      }
      return;
    }
    if (e.key === "Escape") {
      setSel(null);
      setSaid(t("board.kbCancelled"));
      return;
    }
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    if (!interactive) return setSaid(t("board.kbNotYourTurn"));
    if (view.duckDue) {
      const m = duckTargets.find((d) => d.to === cur);
      if (m) onMove(m.uci);
      return;
    }
    if (dropKind) {
      const m = dropTargets.find((d) => d.to === cur);
      onDropDone?.();
      if (m) onMove(m.uci);
      return;
    }
    if (sel !== null && targets.some((m) => m.to === cur)) {
      attempt(sel, cur);
      return;
    }
    const n = movesFrom(cur).length;
    if (n) {
      setSel(cur);
      setSaid(t("board.kbSelected", { what: describe(cur), n }));
    } else {
      setSel(null);
      setSaid(t("board.kbNoMoves", { what: describe(cur) }));
    }
  }

  function onPointerDown(e: React.PointerEvent<SVGSVGElement>) {
    if (e.button === 2 && onAnnotate) {
      const [ax, ay] = svgPoint(e);
      annoFrom.current = cellAt(ax, ay);
      return;
    }
    if (e.button !== 0 || !interactive) return;
    if (promo) {
      setPromo(null);
      restore();
      return;
    }
    const [x, y] = svgPoint(e);
    const c = cellAt(x, y);
    if (view.duckDue) {
      const m = duckTargets.find((d) => d.to === c);
      if (m) onMove(m.uci);
      return;
    }
    if (dropKind) {
      const m = dropTargets.find((d) => d.to === c);
      onDropDone?.();
      if (m) onMove(m.uci);
      return;
    }
    if (c === null) return setSel(null);
    if (sel !== null && sel !== c && targets.some((m) => m.to === c)) {
      attempt(sel, c);
      return;
    }
    if (movesFrom(c).length) {
      drag.current = { cell: c, pointerId: e.pointerId, x0: e.clientX, y0: e.clientY, moved: false, wasSelected: sel === c, el: pieceEl(c) };
      svgRef.current!.setPointerCapture(e.pointerId);
      setSel(c);
    } else {
      setSel(null);
    }
  }

  function onPointerMove(e: React.PointerEvent<SVGSVGElement>) {
    const d = drag.current;
    if (!d || d.pointerId !== e.pointerId) return;
    if (!d.moved && Math.hypot(e.clientX - d.x0, e.clientY - d.y0) < DRAG_PX) return;
    if (!d.moved) {
      d.moved = true;
      setDragCell(d.cell);
    }
    const [x, y] = svgPoint(e);
    if (d.el) d.el.style.transform = `translate(${x - (S / 2) * LIFT}px, ${y - (S / 2) * LIFT}px) scale(${LIFT})`;
    const over = cellAt(x, y);
    setHover((h0) => (h0 === over ? h0 : over));
  }

  function endDrag(e: React.PointerEvent<SVGSVGElement>, cancelled: boolean) {
    const d = drag.current;
    if (!d || d.pointerId !== e.pointerId) return;
    drag.current = null;
    svgRef.current?.releasePointerCapture(e.pointerId);
    setDragCell(null);
    setHover(null);
    if (!d.moved) {
      // A plain click: clicking the selected piece again deselects it.
      if (d.wasSelected) setSel(null);
      return;
    }
    const [x, y] = svgPoint(e);
    const to = cancelled ? null : cellAt(x, y);
    if (d.el) {
      displaced.current = { el: d.el, home: home(d.cell) };
      if (to !== null && to !== d.cell && movesFrom(d.cell).some((m) => m.to === to)) {
        // Snap onto the target square while the core confirms the move.
        d.el.style.transform = home(to);
        if (attempt(d.cell, to)) return;
      }
      restore();
    }
  }

  const lightDark = (c: number) => (c % w + Math.floor(c / w)) % 2 === 1;
  // Hex boards use three shades so no two neighbours match.
  const hexShade = (c: number) => ["sq light", "sq dark", "sq mid"][(((c % w) - Math.floor(c / w)) % 3 + 3) % 3];
  const before = prev.current.view;
  const count = (v: GameView) => v.cells.reduce((n, c) => n + (c ? 1 : 0), 0);
  // Kept per move, so hover re-renders do not cut the effect short.
  if (epic && before && before !== view && view.last && view.cursor === before.cursor + 1) {
    const capture = view.last.to < view.cells.length && count(view) < count(before) ? view.last.to : null;
    const mate = view.outcome.type === "win" && view.outcome.reason === "checkmate";
    const check = view.check.length ? view.check[0] : null;
    fx.current = capture !== null || check !== null || mate ? { cursor: view.cursor, capture, check, mate } : null;
  }
  const shown = epic && fx.current?.cursor === view.cursor ? fx.current : null;
  // The camera part (a shake on capture, a push in on the king) moves the whole board.
  useEffect(() => {
    const el = svgRef.current, f = fx.current;
    if (!epic || !el || !f || f.cursor !== view.cursor || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const anims: Animation[] = [];
    if (f.check !== null || f.mate) {
      const [x, y] = f.check !== null ? centre(f.check) : [(sw * S) / 2, (sh * S) / 2];
      el.style.transformOrigin = `${((x + 10) / (sw * S + 20)) * 100}% ${((y + 10) / (sh * S + 20)) * 100}%`;
      const z = `scale(${f.mate ? 1.2 : 1.1})`;
      anims.push(el.animate([{ transform: "scale(1)" }, { transform: z, offset: 0.3 }, { transform: z, offset: 0.75 }, { transform: "scale(1)" }], { duration: f.mate ? 2600 : 1500, easing: "cubic-bezier(.3,.7,.2,1)" }));
    }
    if (f.capture !== null) {
      anims.push(el.animate([{ transform: "translate(0,0)" }, { transform: "translate(-7px,3px)" }, { transform: "translate(6px,-4px)" }, { transform: "translate(-4px,2px)" }, { transform: "translate(2px,-1px)" }, { transform: "translate(0,0)" }], { duration: 380, easing: "ease-out", composite: "add" }));
    }
    return () => anims.forEach((a) => a.cancel());
  }, [shown?.cursor, epic]); // eslint-disable-line react-hooks/exhaustive-deps
  // The squares only change with the board's shape or orientation: build them once
  // per shape, not on every hover, drag or move.
  const squares = useMemo(
    () => view.active.map((on, c) => (on ? shape(c, 0, hexL ? hexShade(c) : lightDark(c) ? "sq light" : "sq dark", `${c}`, undefined, { "data-cell": c }) : null)),
    [view.active, hexL, w, h, rot], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const lastCells = view.last ? [view.last.from, view.last.to].filter((c) => c < view.cells.length) : [];
  const order = view.cells.map((cell, c) => ({ cell, c })).filter((x) => x.cell);
  if (dragCell !== null) order.sort((a, b) => (a.c === dragCell ? 1 : b.c === dragCell ? -1 : 0));

  return (
    <svg
      ref={svgRef}
      className={`board${interactive ? "" : " locked"}`}
      viewBox={`-10 -10 ${sw * S + 20} ${sh * S + 20}`}
      role="img"
      aria-label={t("board.aria", { board: boardName(view.boardId, view.boardName), team: teamName(view.teams[view.side]?.name ?? "") })}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(e) => {
        if (e.button === 2 && onAnnotate && annoFrom.current !== null) {
          const [ax, ay] = svgPoint(e);
          const to = cellAt(ax, ay) ?? annoFrom.current;
          const color = e.shiftKey ? "R" : e.ctrlKey ? "B" : e.altKey ? "Y" : "G";
          onAnnotate(annoFrom.current, to, color);
          annoFrom.current = null;
          return;
        }
        endDrag(e, false);
      }}
      onContextMenu={(e) => { if (onAnnotate) e.preventDefault(); }}
      onPointerCancel={(e) => endDrag(e, true)}
      tabIndex={0}
      onKeyDown={onKey}
      onFocus={() => { setFocused(true); if (cursor === null) { const c = startCell(); setCursor(c); setSaid(describe(c)); } }}
      onBlur={() => setFocused(false)}
    >
      <defs>
        <marker id="ah-plain" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="3.2" markerHeight="3.2" orient="auto-start-reverse">
          <path d="M0 0 L10 5 L0 10 z" fill="context-stroke" />
        </marker>
        <marker id="ah-square" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="2.6" markerHeight="2.6" orient="auto">
          <rect x="1" y="1" width="8" height="8" fill="context-stroke" />
        </marker>
        <marker id="ah-dot" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="2.8" markerHeight="2.8" orient="auto">
          <circle cx="5" cy="5" r="4" fill="context-stroke" />
        </marker>
        {epic && (
          <linearGradient id="epic-flame" x1="0" y1="1" x2="0" y2="0">
            <stop offset="0" stopColor="#d50000" />
            <stop offset=".35" stopColor="#ff6d00" />
            <stop offset=".7" stopColor="#ffc400" />
            <stop offset="1" stopColor="#fff59d" stopOpacity="0" />
          </linearGradient>
        )}
      </defs>
      <rect x={-10} y={-10} width={sw * S + 20} height={sh * S + 20} rx={12} className="board-frame" />
      {squares}
      {view.goal.map((c) => shape(c, 2, "hl-goal", `g${c}`))}
      {(view.specials ?? []).map((sp, i) => {
        const [x, y] = centre(sp.cell);
        const label = t(`special.${sp.kind}`, { sq: sp.to != null ? sqName(sp.to, w) : "" });
        return (
          <g key={`sp${i}`} className={`special sp-${sp.kind}`} aria-hidden>
            {shape(sp.cell, 3, "sp-fill")}
            {sp.kind === "lava" && [[-18, 14], [10, 22], [20, -10]].map(([dx, dy], k) => <circle key={k} cx={x + dx} cy={y + dy} r={7 - k} className="sp-mark" />)}
            {sp.kind === "ice" && [-22, 0, 22].map((d) => <line key={d} x1={x - 26 + d} y1={y + 26} x2={x + 26 + d} y2={y - 26} className="sp-mark" />)}
            {sp.kind === "portal" && [34, 22, 10].map((r) => <circle key={r} cx={x} cy={y} r={r} className="sp-ring" />)}
            <title>{label}</title>
          </g>
        );
      })}
      {lastCells.map((c, i) => shape(c, 0, "hl-last", `l${i}`))}
      {marks.blocks.map((b, i) => {
        const [x, y] = pos(b.cell);
        return <rect key={`b${i}`} x={x * S + 4} y={y * S + 4} width={S - 8} height={S - 8} rx={8} style={{ fill: b.color }} className={`mark-block${b.dashed ? " dashed" : ""}`} />;
      })}
      {(marks.rings ?? []).map((r, i) => {
        const [x, y] = centre(r.cell);
        return <circle key={`ring${i}`} cx={x} cy={y} r={S * 0.44} className="ann-ring" style={{ stroke: r.color }} />;
      })}
      {view.check.map((c) => {
        const [x, y] = centre(c);
        return <circle key={`c${c}`} cx={x} cy={y} r={S * 0.48} className="hl-check" />;
      })}
      {sel !== null && shape(sel, 0, "hl-sel")}
      {focused && cursor !== null && (() => {
        const [x, y] = pos(cursor);
        return <rect x={x * S + 4} y={y * S + 4} width={S - 8} height={S - 8} rx={6} className="hl-cursor" />;
      })()}
      {hover !== null && targets.some((m) => m.to === hover) && shape(hover, 3, "hl-hover")}
      {coords && !hexL && view.active.map((on, c) => {
        if (!on) return null;
        const [x, y] = pos(c);
        const below = cellAtSq.get(`${x},${y + 1}`);
        const left = cellAtSq.get(`${x - 1},${y}`);
        return (
          <g key={`k${c}`} className="coord">
            {below === undefined && <text x={x * S + S - 6} y={y * S + S - 6} textAnchor="end">{sqName(c, w).replace(/\d+$/, "")}</text>}
            {left === undefined && <text x={x * S + 5} y={y * S + 17}>{sqName(c, w).replace(/^[a-z]+/, "")}</text>}
          </g>
        );
      })}

      {showLegal && targets.map((m, i) => {
        const [x, y] = centre(m.to);
        const capture = !!view.cells[m.to] || m.san.includes("x");
        return capture
          ? <circle key={`t${i}`} cx={x} cy={y} r={S * 0.44} className="target-cap" />
          : <circle key={`t${i}`} cx={x} cy={y} r={S * 0.15} className="target" />;
      })}

      {view.duck != null && (() => {
        const [x, y] = pos(view.duck);
        // Original duck mark: a round body, a head and a beak, in the theme's accent.
        return (
          <g className="duck" transform={`translate(${x * S} ${y * S})`} aria-hidden>
            <ellipse cx={S * 0.46} cy={S * 0.62} rx={S * 0.3} ry={S * 0.2} />
            <circle cx={S * 0.64} cy={S * 0.36} r={S * 0.14} />
            <path d={`M${S * 0.76} ${S * 0.34} l${S * 0.14} ${S * 0.04} l-${S * 0.14} ${S * 0.05}z`} className="duck-beak" />
            <circle cx={S * 0.67} cy={S * 0.32} r={S * 0.025} className="duck-eye" />
            <title>{t("board.duck", { sq: sqName(view.duck, w) })}</title>
          </g>
        );
      })()}
      {view.fog && view.fog.map((seen, c) => (seen || !view.active[c] ? null : shape(c, 0, "fog-cell", `fog${c}`, undefined, { "aria-hidden": true })))}

      {order.map(({ cell, c }) => {
        const pv = pieces.get(cell!.piece);
        const team = view.teams[cell!.team];
        const color = team?.color ?? "#888";
        const markup = art(pv);
        const style = { transform: home(c), color, ["--pc-outline" as string]: outlineFor(color) };
        return (
          <g key={keys.get(c)} data-cell={c} className={`piece${cell!.frozen ? " frozen" : ""}${dragCell === c ? " dragging" : ""}`} style={style}>
            {cell!.piece === "ghost" ? (
              <circle cx={S / 2} cy={S / 2} r={S * 0.3} className="ghost-piece" style={{ fill: color, stroke: outlineFor(color) }} />
            ) : markup ? (
              <svg x={4} y={4} width={S - 8} height={S - 8} viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} />
            ) : (
              <text x={S / 2} y={S / 2 + 14} textAnchor="middle" className="glyph">{pv?.symbol ?? "?"}</text>
            )}
            {cell!.frozen && <text x={S - 10} y={24} textAnchor="end" className="frost">❄</text>}
            <title>{t("board.pieceOn", { team: teamName(team?.name ?? ""), piece: pv ? pieceName(pv.id, pv.name) : cell!.piece, sq: sqName(c, w) })}</title>
          </g>
        );
      })}

      <g pointerEvents="none">
        {marks.arrows.map((a, i) => {
          const [x1, y1] = centre(a.from);
          const [x2, y2] = centre(a.to);
          const dx = x2 - x1;
          const dy = y2 - y1;
          const len = Math.hypot(dx, dy) || 1;
          const line = { x1: x1 + (dx / len) * 18, y1: y1 + (dy / len) * 18, x2: x2 - (dx / len) * 26, y2: y2 - (dy / len) * 26 };
          return (
            <g key={`a${i}`}>
              {a.halo && <line {...line} className="arrow-halo" strokeWidth={(a.width ?? 14) + 7} strokeDasharray={a.dash} strokeLinecap="round" />}
              <line {...line} style={{ stroke: a.color }} strokeWidth={a.width ?? 14} strokeOpacity={a.halo ? 1 : a.opacity ?? 0.8} strokeDasharray={a.dash}
                strokeLinecap="round" markerEnd={`url(#ah-${a.head === "square" ? "square" : a.head === "dot" ? "dot" : "plain"})`} />
            </g>
          );
        })}
        {marks.dots.map((d, i) => {
          const [x, y] = centre(d.cell);
          return (
            <g key={`d${i}`}>
              <circle cx={x + 30} cy={y - 30} r={14} style={{ fill: d.color }} opacity={0.92} />
              <text x={x + 30} y={y - 24} textAnchor="middle" className="dot-label">{d.label}</text>
            </g>
          );
        })}
      </g>

      {shown && (() => {
        // Re-mounted per move; CSS runs each part once (about 1 to 2.6 s) and leaves it invisible.
        const W = sw * S, H = sh * S;
        const fire = (cell: number, big: boolean) => {
          const [x, y] = centre(cell);
          return (
            <g transform={`translate(${x} ${y + S * 0.3}) scale(${big ? 1.5 : 1})`} className="epic-fire">
              <circle r={S * 0.4} className="epic-wave" />
              {FLAMES.map(([dx, k, d], i) => (
                <g key={i} transform={`translate(${dx} 0) scale(${k})`}>
                  <path d="M0,0 C-15,-12 -12,-34 0,-58 C12,-34 15,-12 0,0 Z" className="epic-flame" style={{ animationDelay: `${d}s` }} />
                </g>
              ))}
              {EMBERS.map(([a, r], i) => <circle key={`e${i}`} r={i % 3 ? 2.5 : 4} className="epic-ember" style={{ animationDelay: `${(i % 5) * 0.05}s`, ["--dx" as string]: `${Math.cos(a) * r}px`, ["--dy" as string]: `${Math.sin(a) * r - 30}px` }} />)}
            </g>
          );
        };
        return (
          <g key={`fx${shown.cursor}`} className="epic-fx" aria-hidden>
            {shown.capture !== null && fire(shown.capture, false)}
            {(shown.check !== null || shown.mate) && (
              <g className={`epic-cine${shown.mate ? " mate" : ""}`}>
                {shown.mate && shown.check !== null && fire(shown.check, true)}
                {shown.check !== null && (() => { const [x, y] = centre(shown.check); return <circle cx={x} cy={y} r={S * 0.6} className="epic-ring" />; })()}
                <rect x={-10} y={-10} width={W + 20} height={H * 0.13} className="epic-bar top" />
                <rect x={-10} y={H + 10 - H * 0.13} width={W + 20} height={H * 0.13} className="epic-bar bottom" />
                <text x={W / 2} y={H / 2} textAnchor="middle" dominantBaseline="middle" className="epic-banner" style={{ fontSize: Math.min(W, H) * (shown.mate ? 0.13 : 0.1) }}>{t(shown.mate ? "epic.mate" : "epic.check")}</text>
              </g>
            )}
          </g>
        );
      })()}

      {promo && (() => {
        const [x, y] = centre(promo[0].to);
        const n = promo.length;
        const bw = n * 86 + 14;
        const left = Math.min(Math.max(x - bw / 2, 0), sw * S - bw);
        const top = Math.min(Math.max(y - 50, 0), sh * S - 100);
        const team = view.teams[view.side];
        return (
          <g className="promo" role="group" aria-label={t("board.promoChoose")}>
            <rect x={left} y={top} width={bw} height={100} rx={14} className="promo-bg" />
            {promo.map((m, i) => {
              const pv = m.promo ? pieces.get(m.promo) : undefined;
              const markup = art(pv);
              return (
                <g key={m.uci} transform={`translate(${left + 10 + i * 86}, ${top + 8})`} className="promo-opt" tabIndex={0} role="button" aria-label={t("board.promoteTo", { piece: pv ? pieceName(pv.id, pv.name) : m.promo ?? "" })}
                  onPointerDown={(e) => { e.stopPropagation(); setPromo(null); onMove(m.uci).then((ok) => { if (!ok) restore(); }); }}
                  onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { setPromo(null); onMove(m.uci); } }}
                  style={{ color: team?.color, ["--pc-outline" as string]: outlineFor(team?.color ?? "#888") }}>
                  <rect width={84} height={84} rx={10} className="promo-cell" />
                  {markup && <svg x={4} y={4} width={76} height={76} viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} />}
                  <title>{pv ? pieceName(pv.id, pv.name) : ""}</title>
                </g>
              );
            })}
          </g>
        );
      })()}
      <foreignObject x={0} y={0} width={1} height={1}>
        <div className="sr-only" aria-live="polite">{said}</div>
      </foreignObject>
    </svg>
  );
}
