// The Engine Lab's mind view (its own chunk: three.js loads only here). The scene,
// camera and controls are made once; new searches only replace the neurons and
// connections, so the camera stays wherever you moved it, across updates, tab
// switches and the timeline.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { api, type EvalSplit, type LastSearch, type NetView } from "./api";
import { t } from "./i18n";
import { buildGraph, snapOf, type MindGraph, type MindSnap } from "./mindgraph";

/** A text sprite (canvas texture) for neuron and layer labels. */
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
  s.scale.set(c.width / 120, c.height / 120, 1);
  return s;
}

// The camera survives the component: switching Lab tabs and coming back keeps it.
const CAM_KEY = "cf.mind.camera";
type Cam = { p: [number, number, number]; t: [number, number, number] };
const LAYER_GAP = 3.2;

/** A view of the whole graph: from the front-left, a little above, far enough for every layer. */
function homeFor(layers: number): Cam {
  const span = Math.max(1, layers - 1) * LAYER_GAP;
  const t: [number, number, number] = [span / 2, 0, 0];
  const d = Math.max(9, span * 0.95);
  return { p: [t[0] - d * 0.35, d * 0.32, d * 0.85], t };
}
function loadCam(): Cam | null {
  try {
    const c = JSON.parse(localStorage.getItem(CAM_KEY) ?? "null") as Cam | null;
    if (c && c.p.length === 3 && c.t.length === 3 && [...c.p, ...c.t].every(Number.isFinite)) return c;
  } catch { /* a bad saved view falls back to the default */ }
  return null;
}

const MAX_PULSES = 260;
const REBUILD_MS = 300;

interface Scene3D {
  setGraph: (g: MindGraph) => void;
  resetView: () => void;
  dispose: () => void;
}

/** Positions: layers left to right; the board layer is an 8x8 grid, others a disc. */
function place(g: MindGraph): THREE.Vector3[] {
  const counts = g.layers.map(() => 0);
  const index = g.neurons.map((n) => counts[n.layer]++);
  return g.neurons.map((n, i) => {
    const x = n.layer * LAYER_GAP;
    if (n.square >= 0) return new THREE.Vector3(x, (Math.floor(n.square / 8) - 3.5) * 0.5, ((n.square % 8) - 3.5) * 0.5);
    const k = index[i], c = counts[n.layer];
    if (c === 1) return new THREE.Vector3(x, 0, 0);
    // Golden-angle disc: evenly spread whatever the count.
    const r = 0.55 * Math.sqrt(k + 0.5) * Math.min(1.4, 2.6 / Math.sqrt(c));
    const a = k * 2.39996;
    return new THREE.Vector3(x, Math.cos(a) * r, Math.sin(a) * r);
  });
}

function makeScene(el: HTMLDivElement): Scene3D {
  const css = getComputedStyle(el);
  const col = (v: string, d: string) => new THREE.Color(css.getPropertyValue(v).trim() || d);
  const hotC = col("--lab-accent", "#a78bfa"), posC = col("--lab-accent2", "#5eead4"), negC = new THREE.Color("#fb7185"), dimC = col("--lab-dim", "#8b8d98");
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(2, window.devicePixelRatio));
  el.appendChild(renderer.domElement);
  const scene = new THREE.Scene();
  const cam = new THREE.PerspectiveCamera(45, 1, 0.1, 400);
  scene.add(new THREE.AmbientLight(0xffffff, 0.6));
  const sun = new THREE.DirectionalLight(0xffffff, 1.0);
  sun.position.set(5, 12, 8);
  scene.add(sun);
  const controls = new OrbitControls(cam, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.screenSpacePanning = true;
  controls.minDistance = 1.5;
  controls.maxDistance = 120;
  controls.listenToKeyEvents(el);
  const apply = (c: Cam) => {
    cam.position.set(...c.p);
    controls.target.set(...c.t);
    controls.update();
  };
  // No saved view yet: frame the first graph that arrives.
  const saved = loadCam();
  let framed = saved !== null;
  let layerCount = 10;
  apply(saved ?? homeFor(layerCount));
  const save = () => localStorage.setItem(CAM_KEY, JSON.stringify({ p: cam.position.toArray(), t: controls.target.toArray() }));
  controls.addEventListener("end", save);

  const sphere = new THREE.SphereGeometry(1, 18, 14);
  const neuronMat = new THREE.MeshStandardMaterial({ roughness: 0.35, metalness: 0.1, emissive: 0xffffff, emissiveIntensity: 0.12 });
  const dot = (() => {
    const c = document.createElement("canvas");
    c.width = c.height = 64;
    const x = c.getContext("2d")!;
    const gr = x.createRadialGradient(32, 32, 0, 32, 32, 32);
    gr.addColorStop(0, "rgba(255,255,255,1)");
    gr.addColorStop(0.4, "rgba(255,255,255,0.6)");
    gr.addColorStop(1, "rgba(255,255,255,0)");
    x.fillStyle = gr;
    x.fillRect(0, 0, 64, 64);
    return new THREE.CanvasTexture(c);
  })();
  const pulseGeo = new THREE.BufferGeometry();
  const pulsePos = new Float32Array(MAX_PULSES * 3);
  pulseGeo.setAttribute("position", new THREE.BufferAttribute(pulsePos, 3));
  const pulses = new THREE.Points(pulseGeo, new THREE.PointsMaterial({ size: 0.32, map: dot, color: posC, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending }));
  pulses.frustumCulled = false;
  scene.add(pulses);

  // Only this group changes when the data changes.
  let data = new THREE.Group();
  scene.add(data);
  let owned: { dispose: () => void }[] = [];
  let ends: [THREE.Vector3, THREE.Vector3][] = [];
  let weights: number[] = [];
  let flow: { e: number; t: number; v: number }[] = [];

  const setGraph = (g: MindGraph) => {
    scene.remove(data);
    owned.forEach((o) => o.dispose());
    owned = [];
    data = new THREE.Group();
    scene.add(data);
    const at = place(g);
    layerCount = g.layers.length;
    if (!framed && g.neurons.length) {
      framed = true;
      apply(homeFor(layerCount));
    }
    const inst = new THREE.InstancedMesh(sphere, neuronMat, Math.max(1, g.neurons.length));
    const m = new THREE.Matrix4(), c = new THREE.Color();
    g.neurons.forEach((n, i) => {
      const r = n.hot ? 0.26 : 0.1 + Math.abs(n.value) * 0.14;
      m.makeScale(r, r, r).setPosition(at[i]);
      inst.setMatrixAt(i, m);
      c.copy(n.hot ? hotC : n.value > 0.05 ? posC : n.value < -0.05 ? negC : dimC);
      inst.setColorAt(i, c);
    });
    inst.count = g.neurons.length;
    data.add(inst);
    owned.push({ dispose: () => inst.dispose() });

    // Connections: cold ones faint, the chosen path bright.
    const lines = (hot: boolean) => {
      const es = g.edges.filter((e) => e.hot === hot);
      const pos = new Float32Array(es.length * 6), colr = new Float32Array(es.length * 6);
      es.forEach((e, k) => {
        at[e.a].toArray(pos, k * 6);
        at[e.b].toArray(pos, k * 6 + 3);
        const cc = hot ? hotC : e.w >= 0 ? posC : negC;
        const s = hot ? 1 : 0.25 + Math.abs(e.w) * 0.55;
        for (const o of [0, 3]) { colr[k * 6 + o] = cc.r * s; colr[k * 6 + o + 1] = cc.g * s; colr[k * 6 + o + 2] = cc.b * s; }
      });
      const geo = new THREE.BufferGeometry();
      geo.setAttribute("position", new THREE.BufferAttribute(pos, 3));
      geo.setAttribute("color", new THREE.BufferAttribute(colr, 3));
      const mat = new THREE.LineBasicMaterial({ vertexColors: true, transparent: true, opacity: hot ? 0.95 : 0.4, depthWrite: false });
      data.add(new THREE.LineSegments(geo, mat));
      owned.push(geo, mat);
    };
    lines(false);
    lines(true);

    // Labels: layer names, the chosen move of each layer, and the pieces.
    g.layers.forEach((name, l) => {
      const s = label(name, "#c9cad3", 34);
      s.position.set(l * LAYER_GAP, 2.6, 0);
      data.add(s);
      owned.push(s.material.map!, s.material);
    });
    g.neurons.forEach((n, i) => {
      if (!(n.hot || n.square >= 0)) return;
      const s = label(n.label, n.hot ? "#ffffff" : "#9a9cab", n.hot ? 40 : 30);
      s.position.copy(at[i]).add(new THREE.Vector3(0, n.hot ? 0.5 : 0.28, 0));
      data.add(s);
      owned.push(s.material.map!, s.material);
    });

    ends = g.edges.map((e) => [at[e.a], at[e.b]]);
    // Pulses favour strong connections; the chosen path always carries some.
    weights = g.edges.map((e) => (e.hot ? 4 : 0.2 + Math.abs(e.w)));
    flow = [];
  };

  const pick = () => {
    const total = weights.reduce((a, b) => a + b, 0);
    let r = Math.random() * total;
    for (let i = 0; i < weights.length; i++) if ((r -= weights[i]) <= 0) return i;
    return weights.length - 1;
  };

  const size = () => {
    const w = el.clientWidth, h = el.clientHeight;
    renderer.setSize(w, h, false);
    cam.aspect = w / Math.max(1, h);
    cam.updateProjectionMatrix();
  };
  const ro = new ResizeObserver(size);
  ro.observe(el);
  size();
  const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let raf = 0, t0 = performance.now();
  const frame = (now: number) => {
    const dt = Math.min(0.05, (now - t0) / 1000);
    t0 = now;
    controls.update();
    if (!still && ends.length) {
      while (flow.length < Math.min(MAX_PULSES, ends.length * 2)) flow.push({ e: pick(), t: Math.random(), v: 0.5 + Math.random() * 0.6 });
      flow.forEach((p, i) => {
        p.t += dt * p.v;
        if (p.t >= 1) Object.assign(p, { e: pick(), t: 0 });
        const [a, b] = ends[p.e];
        pulsePos[i * 3] = a.x + (b.x - a.x) * p.t;
        pulsePos[i * 3 + 1] = a.y + (b.y - a.y) * p.t;
        pulsePos[i * 3 + 2] = a.z + (b.z - a.z) * p.t;
      });
      pulseGeo.setDrawRange(0, flow.length);
      pulseGeo.attributes.position.needsUpdate = true;
    } else pulseGeo.setDrawRange(0, 0);
    renderer.render(scene, cam);
    raf = requestAnimationFrame(frame);
  };
  raf = requestAnimationFrame(frame);
  return {
    setGraph,
    resetView: () => { apply(homeFor(layerCount)); save(); },
    dispose: () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      save();
      controls.dispose();
      owned.forEach((o) => o.dispose());
      [sphere, neuronMat, dot, pulseGeo, pulses.material as THREE.Material].forEach((o) => o.dispose());
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}

const KEEP_EVERY_MS = 15_000;
let lastKept = 0;

/**
 * The engine's mind as a network: the pieces feed the evaluation terms, the
 * evaluation feeds the candidate moves, each search depth is a layer and the chosen
 * line glows; pulses run along the connections. A timeline replays earlier searches
 * (kept in your local database with the app version), so changes across versions show.
 */
export function Thought3D({ last }: { last: LastSearch }) {
  const host = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<Scene3D | null>(null);
  const [split, setSplit] = useState<EvalSplit | null>(null);
  const [net, setNet] = useState<NetView | null>(null);
  const [snaps, setSnaps] = useState<MindSnap[]>([]);
  const [at, setAt] = useState(-1); // -1 = live
  useEffect(() => { api.mindTimeline().then((s) => setSnaps(s as MindSnap[])).catch(() => setSnaps([])); }, []);
  useEffect(() => {
    if (!last.fen) return;
    let live = true;
    api.labEvalSplit([last.fen]).then((r) => { if (live) setSplit(r[0] ?? null); }).catch(() => { if (live) setSplit(null); });
    // The real net (ForgeMAX builds that have one); null keeps the evaluation terms.
    if (last.forgemax) api.mindNet(last.fen).then((n) => { if (live) setNet(n); }).catch(() => { if (live) setNet(null); });
    else setNet(null);
    return () => { live = false; };
  }, [last.fen, last.forgemax]);
  const liveSnap = useMemo(() => snapOf(last.engine, last.fen, last.depth, last.nodes, last.millis, last.thoughts, split, net), [last, split, net]);
  const shown = at >= 0 && at < snaps.length ? snaps[at] : liveSnap;
  const graph = useMemo(() => buildGraph(shown, (k) => t(`lab.eval.k.${k}`), {
    pieces: t("lab.mind.pieces"), terms: t("lab.mind.terms"), net: t("lab.mind.net"), eval: t("lab.mind.eval"), depth: (d) => t("lab.mind.depth", { d }), move: t("lab.mind.move"),
  }), [shown]);

  // The scene lives as long as the view; data changes never touch the camera.
  useEffect(() => {
    if (!host.current) return;
    const s = makeScene(host.current);
    sceneRef.current = s;
    return () => { s.dispose(); sceneRef.current = null; };
  }, []);
  // Live searches arrive many times a second: redraw at most every REBUILD_MS.
  const pending = useRef<MindGraph | null>(null);
  const timer = useRef(0);
  useEffect(() => {
    pending.current = graph;
    if (timer.current) return;
    sceneRef.current?.setGraph(graph);
    pending.current = null;
    timer.current = window.setTimeout(function flush() {
      timer.current = 0;
      if (pending.current) {
        sceneRef.current?.setGraph(pending.current);
        pending.current = null;
        timer.current = window.setTimeout(flush, REBUILD_MS);
      }
    }, REBUILD_MS);
  }, [graph]);
  // Reset the handle too: a remount (React StrictMode, tab switch) must draw again.
  useEffect(() => () => { window.clearTimeout(timer.current); timer.current = 0; }, []);

  const keep = useCallback(async (s: MindSnap) => {
    lastKept = Date.now();
    try {
      await api.mindTimelineAdd(s);
      setSnaps((await api.mindTimeline()) as MindSnap[]);
    } catch { /* a snapshot that cannot be kept is skipped */ }
  }, []);
  // A finished search of some depth joins the timeline on its own (at most every 15 s).
  useEffect(() => {
    if (last.thoughts.length >= 4 && split && Date.now() - lastKept > KEEP_EVERY_MS) void keep(liveSnap);
  }, [last.seq, split]); // eslint-disable-line react-hooks/exhaustive-deps

  const nps = (s: MindSnap) => (s.millis > 0 ? Math.round((s.nodes / s.millis) * 1000) : 0);
  const versions = useMemo(() => {
    const m = new Map<string, number>();
    snaps.forEach((s) => m.set(s.version ?? "?", (m.get(s.version ?? "?") ?? 0) + 1));
    return [...m].map(([v, n]) => `${v} (${n})`).join(", ");
  }, [snaps]);
  const empty = !shown.thoughts.length;
  return (
    <div className="lab-3d-wrap">
      <div ref={host} className="lab-3d" tabIndex={0} role="img" aria-label={t("lab.mind.aria", { l: graph.layers.length, n: graph.neurons.length, e: graph.edges.length })} />
      {empty && <p className="hint">{t("lab.th.none")}</p>}
      <div className="lab-mind-bar">
        <button className="btn small" onClick={() => sceneRef.current?.resetView()}>{t("lab.mind.reset")}</button>
        <label className="lab-mind-time">
          <span>{t("lab.mind.timeline")}</span>
          <input type="range" min={0} max={snaps.length} value={at < 0 ? snaps.length : at} onChange={(e) => { const v = Number(e.target.value); setAt(v >= snaps.length ? -1 : v); }} aria-valuetext={at < 0 ? t("lab.mind.live") : new Date(snaps[at]?.ts ?? 0).toLocaleString()} />
        </label>
        <span className="small mono">
          {at < 0 ? t("lab.mind.live") : new Date(shown.ts ?? 0).toLocaleString()} · {at < 0 ? "" : `v${shown.version} · `}{t("lab.mind.at", { engine: shown.engine || "-", d: shown.depth, nps: nps(shown).toLocaleString() })}
        </span>
        <button className="btn small" disabled={empty || at >= 0} onClick={() => keep(liveSnap)}>{t("lab.mind.keep")}</button>
        <button className="btn small" disabled={!snaps.length} onClick={async () => { await api.mindTimelineClear(); setSnaps([]); setAt(-1); }}>{t("lab.mind.clear")}</button>
      </div>
      {snaps.length > 0 && <p className="hint small">{t("lab.mind.versions", { list: versions })}</p>}
      <p className="hint small">{t("lab.mind.hint")}</p>
    </div>
  );
}
