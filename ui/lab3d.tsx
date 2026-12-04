// The Engine Lab's 3D view of one search (its own chunk: three.js loads only here).
import { useEffect, useMemo, useRef } from "react";
import * as THREE from "three";
import type { LastSearch } from "./api";
import { t } from "./i18n";
import { steps } from "./labthought";

/** A text sprite (canvas texture) for move names and depth labels in the 3D view. */
function label(text: string, color: string, px = 40): THREE.Sprite {
  const c = document.createElement("canvas");
  const ctx = c.getContext("2d")!;
  ctx.font = `600 ${px}px Inter, system-ui, sans-serif`;
  c.width = Math.ceil(ctx.measureText(text).width) + 16;
  c.height = px + 16;
  ctx.font = `600 ${px}px Inter, system-ui, sans-serif`;
  ctx.fillStyle = color;
  ctx.textBaseline = "middle";
  ctx.fillText(text, 8, c.height / 2);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  const s = new THREE.Sprite(new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false }));
  s.scale.set(c.width / 110, c.height / 110, 1);
  return s;
}

/**
 * The search as a space: each depth is a row going away from you, each move the
 * engine considered is a lane, the column's height is its score. The chosen move
 * of every depth is joined by a glowing path, so changes of mind show as turns.
 */
export function Thought3D({ last }: { last: LastSearch }) {
  const host = useRef<HTMLDivElement>(null);
  const st = useMemo(() => steps(last.thoughts), [last.thoughts]);
  useEffect(() => {
    const el = host.current;
    if (!el || !st.length) return;
    const css = getComputedStyle(el);
    const accent = css.getPropertyValue("--lab-accent").trim() || "#a78bfa";
    const accent2 = css.getPropertyValue("--lab-accent2").trim() || "#5eead4";
    const dim = css.getPropertyValue("--lab-dim").trim() || "#8b8d98";
    const lanes = [...new Set(st.flatMap((s) => s.th.top.map(([m]) => m)))];
    const lane = (m: string) => (lanes.indexOf(m) - (lanes.length - 1) / 2) * 1.6;
    const row = (i: number) => -i * 1.4;
    // Heights relative to this search's own range: the best idea is tall, the worst short.
    const cl = (v: number) => Math.max(-600, Math.min(600, v));
    const all = st.flatMap((s) => s.th.top.map(([, v]) => cl(v)));
    const lo = Math.min(...all), hi = Math.max(...all);
    const h = (v: number) => 0.35 + ((cl(v) - lo) / Math.max(20, hi - lo)) * 3.2;

    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(2, window.devicePixelRatio));
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    const cam = new THREE.PerspectiveCamera(42, 1, 0.1, 200);
    scene.add(new THREE.AmbientLight(0xffffff, 0.55));
    const sun = new THREE.DirectionalLight(0xffffff, 1.1);
    sun.position.set(4, 10, 6);
    scene.add(sun);

    const group = new THREE.Group();
    scene.add(group);
    const owned: { dispose: () => void }[] = [];
    const box = new THREE.BoxGeometry(0.62, 1, 0.62);
    owned.push(box);
    const matBest = new THREE.MeshStandardMaterial({ color: accent, emissive: accent, emissiveIntensity: 0.35, roughness: 0.4 });
    const matAlt = new THREE.MeshStandardMaterial({ color: dim, roughness: 0.7, transparent: true, opacity: 0.75 });
    const matFloor = new THREE.MeshStandardMaterial({ color: 0x23232c, roughness: 1 });
    owned.push(matBest, matAlt, matFloor);
    const span = Math.max(4, lanes.length * 1.6 + 1.2), depthSpan = st.length * 1.4 + 0.6;
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(span, depthSpan), matFloor);
    owned.push(floor.geometry);
    floor.rotation.x = -Math.PI / 2;
    floor.position.set(0, 0, -(depthSpan - 1.6) / 2);
    group.add(floor);
    const grid = new THREE.GridHelper(Math.max(span, depthSpan), Math.round(Math.max(span, depthSpan) / 0.7), 0x3a3a48, 0x2c2c38);
    grid.position.copy(floor.position).setY(0.005);
    group.add(grid);
    owned.push(grid.geometry, grid.material as THREE.Material);

    const path: THREE.Vector3[] = [];
    st.forEach((s, i) => {
      s.th.top.forEach(([m, v], k) => {
        const mesh = new THREE.Mesh(box, k === 0 ? matBest : matAlt);
        const hh = h(v);
        mesh.scale.y = hh;
        mesh.position.set(lane(m), hh / 2, row(i));
        group.add(mesh);
        if (k === 0) path.push(new THREE.Vector3(lane(m), hh + 0.12, row(i)));
      });
      const d = label(t("lab.th.depth", { d: s.th.depth }), "#c9cad3", 38);
      d.position.set(-span / 2 - 1.1, 0.2, row(i));
      group.add(d);
      owned.push(d.material.map!, d.material);
    });
    lanes.forEach((m) => {
      const l = label(m, "#ffffff", 44);
      l.position.set(lane(m), 0.25, 1.1);
      group.add(l);
      owned.push(l.material.map!, l.material);
    });
    if (path.length > 1) {
      // Straight segments: a smooth curve would overshoot and dip into the columns.
      const curve = new THREE.CurvePath<THREE.Vector3>();
      for (let i = 1; i < path.length; i++) curve.add(new THREE.LineCurve3(path[i - 1], path[i]));
      const tube = new THREE.Mesh(new THREE.TubeGeometry(curve, path.length * 8, 0.06, 8, false), new THREE.MeshBasicMaterial({ color: accent2 }));
      owned.push(tube.geometry, tube.material as THREE.Material);
      group.add(tube);
    }
    // A bead runs along the chosen path: the order in which the engine thought.
    const bead = new THREE.Mesh(new THREE.SphereGeometry(0.13, 16, 12), new THREE.MeshBasicMaterial({ color: accent2 }));
    owned.push(bead.geometry, bead.material as THREE.Material);
    if (path.length) group.add(bead);

    let yaw = 0.55, pitch = 0.62, drag: [number, number] | null = null, idle = 0;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const radius = Math.max(10, depthSpan * 1.05 + span * 0.45);
    const centre = new THREE.Vector3(0, 1.2, -(depthSpan - 1.6) / 2);
    const place = () => {
      cam.position.set(centre.x + Math.sin(yaw) * Math.cos(pitch) * radius, centre.y + Math.sin(pitch) * radius, centre.z + Math.cos(yaw) * Math.cos(pitch) * radius);
      cam.lookAt(centre);
    };
    const size = () => {
      const w = el.clientWidth, hh = el.clientHeight;
      renderer.setSize(w, hh, false);
      cam.aspect = w / Math.max(1, hh);
      cam.updateProjectionMatrix();
    };
    const ro = new ResizeObserver(size);
    ro.observe(el);
    size();
    const down = (e: PointerEvent) => { drag = [e.clientX, e.clientY]; renderer.domElement.setPointerCapture(e.pointerId); };
    const move = (e: PointerEvent) => {
      if (!drag) return;
      yaw -= (e.clientX - drag[0]) * 0.008;
      pitch = Math.max(0.12, Math.min(1.35, pitch + (e.clientY - drag[1]) * 0.006));
      drag = [e.clientX, e.clientY];
      idle = 0;
    };
    const up = () => { drag = null; };
    const keys = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft") yaw += 0.12;
      else if (e.key === "ArrowRight") yaw -= 0.12;
      else if (e.key === "ArrowUp") pitch = Math.min(1.35, pitch + 0.08);
      else if (e.key === "ArrowDown") pitch = Math.max(0.12, pitch - 0.08);
      else return;
      e.preventDefault();
      idle = 0;
    };
    renderer.domElement.addEventListener("pointerdown", down);
    renderer.domElement.addEventListener("pointermove", move);
    renderer.domElement.addEventListener("pointerup", up);
    el.addEventListener("keydown", keys);
    let raf = 0, t0 = performance.now();
    const frame = (now: number) => {
      const dt = Math.min(0.05, (now - t0) / 1000);
      t0 = now;
      idle += dt;
      if (!still && !drag && idle > 2.5) yaw += dt * 0.12;
      if (path.length > 1) {
        const k = still ? path.length - 1 : ((now / 900) % path.length);
        const i = Math.min(path.length - 2, Math.floor(k));
        bead.position.lerpVectors(path[i], path[i + 1], Math.min(1, k - i));
      } else if (path.length) bead.position.copy(path[0]);
      place();
      renderer.render(scene, cam);
      raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      el.removeEventListener("keydown", keys);
      owned.forEach((o) => o.dispose());
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, [st]);
  if (!st.length) return <p className="hint">{t("lab.th.none")}</p>;
  return (
    <div className="lab-3d-wrap">
      <div ref={host} className="lab-3d" tabIndex={0} role="img" aria-label={t("lab.th.aria3d", { d: st.length, m: st[st.length - 1].best })} />
      <p className="hint small">{t("lab.th.hint3d")}</p>
    </div>
  );
}

