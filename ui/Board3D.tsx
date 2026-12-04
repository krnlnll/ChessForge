// Optional 3D board (three.js, MIT). The 2D board stays the default; this view
// draws the same core state and sends the same move intents. Pieces are simple
// turned shapes (original geometry); drag to orbit, click a piece then a square.
// It renders on demand (after a change or while dragging), never in a loop.
import { useEffect, useRef } from "react";
import * as THREE from "three";
import type { GameView, LegalView, PieceView } from "./api";
import { hexLayout } from "./geometry";
import { t } from "./i18n";

interface Props {
  view: GameView;
  pieces: Map<string, PieceView>;
  interactive: boolean;
  onMove: (uci: string) => Promise<boolean>;
  /** 0 = team 0 at the bottom, 2 = turned around. */
  rot: number;
  /** Cinematic replay: the camera flies to each move and the piece glides there. */
  cinema?: boolean;
}

const css = (name: string, fallback: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

/** A lathe profile per piece type: [radius, height] points from the base up. */
function profile(id: string): [number, number][] {
  const base: [number, number][] = [[0.0, 0], [0.36, 0], [0.36, 0.07], [0.3, 0.1]];
  switch (id) {
    case "pawn": return [...base, [0.17, 0.3], [0.12, 0.42], [0.18, 0.5], [0.18, 0.58], [0.1, 0.66], [0, 0.68]];
    case "rook": return [...base, [0.22, 0.2], [0.22, 0.62], [0.3, 0.66], [0.3, 0.82], [0, 0.82]];
    case "bishop": return [...base, [0.16, 0.36], [0.14, 0.56], [0.2, 0.66], [0.14, 0.84], [0.04, 0.92], [0, 0.95]];
    case "queen": return [...base, [0.17, 0.42], [0.15, 0.7], [0.26, 0.84], [0.2, 0.9], [0.08, 0.98], [0, 1.02]];
    case "king": return [...base, [0.18, 0.44], [0.16, 0.76], [0.26, 0.88], [0.22, 0.96], [0, 0.98]];
    default: return [...base, [0.18, 0.34], [0.2, 0.56], [0, 0.6]];
  }
}

function pieceMesh(kind: string, color: THREE.Color): THREE.Object3D {
  const mat = new THREE.MeshStandardMaterial({ color, roughness: 0.45, metalness: 0.05 });
  const g = new THREE.Group();
  const pts = profile(kind).map(([r, h]) => new THREE.Vector2(r, h));
  g.add(new THREE.Mesh(new THREE.LatheGeometry(pts, 28), mat));
  if (kind === "knight") {
    // A head leaning forward: a tilted box with an ear.
    const head = new THREE.Mesh(new THREE.BoxGeometry(0.2, 0.42, 0.3), mat);
    head.position.set(0, 0.68, 0.05);
    head.rotation.x = -0.45;
    g.add(head);
    const ear = new THREE.Mesh(new THREE.ConeGeometry(0.06, 0.14, 8), mat);
    ear.position.set(0, 0.93, -0.03);
    g.add(ear);
  }
  if (kind === "king") {
    const v = new THREE.Mesh(new THREE.BoxGeometry(0.06, 0.24, 0.06), mat);
    v.position.y = 1.1;
    const h = new THREE.Mesh(new THREE.BoxGeometry(0.18, 0.06, 0.06), mat);
    h.position.y = 1.12;
    g.add(v, h);
  }
  if (kind === "queen") {
    const ball = new THREE.Mesh(new THREE.SphereGeometry(0.07, 16, 12), mat);
    ball.position.y = 1.07;
    g.add(ball);
  }
  return g;
}

export default function Board3D({ view, pieces, interactive, onMove, rot, cinema = false }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const state = useRef<{ sel: number | null; view: GameView; interactive: boolean; onMove: Props["onMove"]; render: () => void; cinema: boolean; shot: (from: number, to: number) => void; reset: () => void } | null>(null);

  useEffect(() => {
    const el = host.current!;
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(window.devicePixelRatio);
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(38, 1, 0.1, 100);
    scene.add(new THREE.HemisphereLight(0xffffff, 0x444444, 1.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.6);
    sun.position.set(4, 10, 6);
    scene.add(sun);
    const boardGroup = new THREE.Group();
    const pieceGroup = new THREE.Group();
    const marks = new THREE.Group();
    scene.add(boardGroup, pieceGroup, marks);
    let az = 0, el2 = 0.95, dist = 12, zoom = 1;
    const focus = new THREE.Vector3();
    let anim = 0;
    const ray = new THREE.Raycaster();
    const squares: THREE.Mesh[] = [];

    const place = (v: GameView) => {
      if (v.hex) {
        const { pos, dims } = hexLayout(v.active, v.width, 0);
        return (c: number) => new THREE.Vector3(pos[c][0] + 0.5 - dims[0] / 2, 0, pos[c][1] + 0.5 - dims[1] / 2);
      }
      const cx = (v.width - 1) / 2, cz = (v.height - 1) / 2;
      return (c: number) => new THREE.Vector3((c % v.width) - cx, 0, cz - Math.floor(c / v.width));
    };
    const aim = () => {
      const v = state.current!.view;
      dist = Math.max(v.width, v.height) * 1.95 * zoom;
      const base = rot === 2 ? Math.PI : 0;
      camera.position.set(focus.x + Math.sin(az + base) * Math.cos(el2) * dist, Math.sin(el2) * dist, focus.z + Math.cos(az + base) * Math.cos(el2) * dist);
      camera.lookAt(focus);
    };
    const render = () => {
      const w = el.clientWidth, h = el.clientHeight;
      if (!w || !h) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      aim();
      renderer.render(scene, camera);
    };
    const rebuild = () => {
      const s = state.current!;
      const v = s.view;
      const at = place(v);
      for (const grp of [boardGroup, pieceGroup, marks]) {
        grp.traverse((o) => {
          if (o instanceof THREE.Mesh) { o.geometry.dispose(); (o.material as THREE.Material).dispose(); }
        });
        grp.clear();
      }
      squares.length = 0;
      const light = new THREE.Color(css("--sq-light", "#e8e8e8")), dark = new THREE.Color(css("--sq-dark", "#9a9a9a"));
      const mid = dark.clone().lerp(light, 0.5);
      v.active.forEach((on, c) => {
        if (!on) return;
        const x = c % v.width, y = Math.floor(c / v.width);
        const hidden = v.fog && !v.fog[c];
        const col = (v.hex ? [light, dark, mid][(((x - y) % 3) + 3) % 3] : (x + y) % 2 === 0 ? dark : light).clone();
        if (hidden) col.multiplyScalar(0.35);
        if (v.last && (v.last.from === c || v.last.to === c)) col.lerp(new THREE.Color("#d8c36a"), 0.45);
        const geo = v.hex ? new THREE.CylinderGeometry(0.565, 0.565, 0.12, 6) : new THREE.BoxGeometry(0.98, 0.12, 0.98);
        const sq = new THREE.Mesh(geo, new THREE.MeshStandardMaterial({ color: col, roughness: 0.8 }));
        sq.position.copy(at(c)).setY(-0.06);
        sq.userData.cell = c;
        boardGroup.add(sq);
        squares.push(sq);
      });
      v.cells.forEach((cell, c) => {
        if (!cell) return;
        const p = pieces.get(cell.piece);
        const kind = cell.piece === "ghost" ? "ghost" : p?.looksLike ?? cell.piece;
        const m = pieceMesh(kind, new THREE.Color(v.teams[cell.team]?.color ?? "#888"));
        m.position.copy(at(c));
        m.userData.cell = c;
        if (v.teams.length === 2 && cell.team === 1) m.rotation.y = Math.PI;
        if (s.sel === c) m.position.y += 0.18;
        pieceGroup.add(m);
      });
      if (s.sel !== null) {
        for (const mv of v.legal.filter((m) => m.from === s.sel)) {
          const dot = new THREE.Mesh(new THREE.CylinderGeometry(0.14, 0.14, 0.04, 20), new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--accent", "#2f6fd6")) }));
          dot.position.copy(at(mv.to)).setY(0.04);
          marks.add(dot);
        }
      }
      render();
    };
    // Cinematic shot: glide the moved piece in an arc while the camera swings in
    // low behind it, then hold. A finite animation (about a second), not a loop.
    const shot = (from: number, to: number) => {
      cancelAnimationFrame(anim);
      const v = state.current!.view;
      const at = place(v);
      const a = at(from), b = at(to);
      const mesh = pieceGroup.children.find((o) => o.userData.cell === to);
      const start = { az, el: el2, zoom, fx: focus.x, fz: focus.z };
      const dir = new THREE.Vector3().subVectors(b, a);
      const base = rot === 2 ? Math.PI : 0;
      const goalAz = dir.lengthSq() > 0 ? Math.atan2(-dir.x, -dir.z) - base + 0.5 : az;
      // Shortest way round.
      const dAz = ((goalAz - start.az + Math.PI * 3) % (Math.PI * 2)) - Math.PI;
      const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      const T = still ? 1 : 1100;
      const t0 = performance.now();
      const step = (now: number) => {
        const k = Math.min(1, (now - t0) / T);
        const e = k < 0.5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2;
        az = start.az + dAz * e;
        el2 = start.el + (0.55 - start.el) * e;
        zoom = start.zoom + (0.55 - start.zoom) * e;
        focus.set(start.fx + (b.x * 0.7 - start.fx) * e, 0, start.fz + (b.z * 0.7 - start.fz) * e);
        if (mesh) {
          const p = Math.min(1, k * 1.4);
          mesh.position.lerpVectors(a, b, p);
          mesh.position.y = Math.sin(p * Math.PI) * 0.6;
        }
        render();
        if (k < 1) anim = requestAnimationFrame(step);
      };
      anim = requestAnimationFrame(step);
    };
    const reset = () => {
      cancelAnimationFrame(anim);
      zoom = 1;
      el2 = 0.95;
      focus.set(0, 0, 0);
      render();
    };
    state.current = { sel: null, view, interactive, onMove, render: rebuild, cinema, shot, reset };

    // Orbit by dragging; a click without movement picks a square.
    let drag: { x: number; y: number; moved: boolean } | null = null;
    const down = (e: PointerEvent) => { drag = { x: e.clientX, y: e.clientY, moved: false }; renderer.domElement.setPointerCapture(e.pointerId); };
    const move = (e: PointerEvent) => {
      if (!drag) return;
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
      if (!drag.moved) return;
      az -= dx * 0.008;
      el2 = Math.min(1.45, Math.max(0.35, el2 + dy * 0.006));
      drag.x = e.clientX; drag.y = e.clientY;
      render();
    };
    const up = (e: PointerEvent) => {
      const was = drag;
      drag = null;
      if (!was || was.moved) return;
      const s = state.current!;
      if (!s.interactive) return;
      const r = renderer.domElement.getBoundingClientRect();
      ray.setFromCamera(new THREE.Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1), camera);
      const hit = ray.intersectObjects(squares)[0];
      const c: number | undefined = hit?.object.userData.cell;
      if (c === undefined) return;
      const legal: LegalView[] = s.view.legal;
      if (s.sel !== null) {
        const options = legal.filter((m) => m.from === s.sel && m.to === c);
        if (options.length) {
          // Promotions: the first offered piece (usually the queen).
          const mv = options.find((m) => m.promo === "queen") ?? options[0];
          s.sel = null;
          s.onMove(mv.uci);
          rebuild();
          return;
        }
      }
      s.sel = legal.some((m) => m.from === c) ? c : null;
      rebuild();
    };
    const el3 = renderer.domElement;
    el3.addEventListener("pointerdown", down);
    el3.addEventListener("pointermove", move);
    el3.addEventListener("pointerup", up);
    const ro = new ResizeObserver(() => render());
    ro.observe(el);
    rebuild();
    return () => {
      cancelAnimationFrame(anim);
      ro.disconnect();
      el3.removeEventListener("pointerdown", down);
      el3.removeEventListener("pointermove", move);
      el3.removeEventListener("pointerup", up);
      for (const grp of [boardGroup, pieceGroup, marks]) {
        grp.traverse((o) => { if (o instanceof THREE.Mesh) { o.geometry.dispose(); (o.material as THREE.Material).dispose(); } });
      }
      renderer.dispose();
      el.removeChild(el3);
    };
  }, [rot]); // eslint-disable-line react-hooks/exhaustive-deps

  // New state from the core: redraw (and film the move in cinematic replay).
  useEffect(() => {
    const s = state.current;
    if (!s) return;
    const prev = s.view;
    s.view = view;
    s.interactive = interactive;
    s.onMove = onMove;
    if (s.cinema && !cinema) s.reset();
    s.cinema = cinema;
    if (s.sel !== null && !view.legal.some((m) => m.from === s.sel)) s.sel = null;
    s.render();
    if (cinema && view.last && view.cursor === prev.cursor + 1 && view.last.from < view.cells.length) s.shot(view.last.from, view.last.to);
  }, [view, interactive, onMove, cinema]);

  return <div ref={host} className="board3d" role="img" aria-label={t("board3d.aria")} />;
}
