// The mind view's graph: an engine's activity drawn as layers of neurons joined by
// connections. Every connection stands for something real: a piece that a candidate
// move moves, an evaluation term adding into the evaluation, a move that stays a
// candidate from one depth to the next, the chosen line. Pure data: no three.js here.
import type { EvalSplit, NetView, Thought } from "./api";

export interface MindNeuron {
  layer: number;
  label: string;
  /** Activation in -1..1 (sign: good or bad for the side to move). */
  value: number;
  /** On the chosen path. */
  hot: boolean;
  /** Board square 0..63 for the input layer (a1 = 0), else -1. */
  square: number;
}
export interface MindEdge { a: number; b: number; w: number; hot: boolean }
export interface MindGraph { layers: string[]; neurons: MindNeuron[]; edges: MindEdge[] }

/** What a timeline snapshot keeps of a search: enough to redraw its graph. */
export interface MindSnap {
  engine: string;
  fen: string;
  depth: number;
  nodes: number;
  millis: number;
  thoughts: Pick<Thought, "depth" | "top" | "topUci">[];
  evalTerms: [string, number][];
  evalTotal: number;
  /** ForgeMAX's net, when the build has one: replaces the evaluation terms. */
  net?: NetView | null;
  version?: string;
  ts?: number;
}

export const MAX_NEURONS = 400;
export const MAX_EDGES = 1500;
const CANDIDATES = 5;
const DEPTH_LAYERS = 10;

const squash = (cp: number) => Math.tanh(cp / 300);
const sq = (s: string) => (s.length >= 2 ? (s.charCodeAt(0) - 97) + (s.charCodeAt(1) - 49) * 8 : -1);

/** Occupied squares of a FEN, with the piece letter (a1 = 0). */
export function fenPieces(fen: string): { square: number; piece: string }[] {
  const out: { square: number; piece: string }[] = [];
  const rows = (fen.split(" ")[0] ?? "").split("/");
  if (rows.length !== 8) return out;
  rows.forEach((row, r) => {
    let f = 0;
    for (const c of row) {
      if (c >= "1" && c <= "8") f += Number(c);
      else {
        if (f < 8) out.push({ square: (7 - r) * 8 + f, piece: c });
        f++;
      }
    }
  });
  return out;
}

/** A compact snapshot of a search for the timeline. */
export function snapOf(engine: string, fen: string, depth: number, nodes: number, millis: number, thoughts: Thought[], split: EvalSplit | null, net: NetView | null = null): MindSnap {
  return {
    net,
    engine, fen, depth, nodes, millis,
    thoughts: thoughts.slice(-DEPTH_LAYERS).map((t) => ({ depth: t.depth, top: t.top.slice(0, CANDIDATES), topUci: (t.topUci ?? []).slice(0, CANDIDATES) })),
    evalTerms: split ? split.terms.filter((x) => x.white !== 0).map((x) => [x.key, x.white] as [string, number]) : [],
    evalTotal: split?.total ?? 0,
  };
}

/**
 * Layers, from the board to the decision: the pieces (input), the evaluation terms
 * (or, with a net, its strongest hidden neurons and their real input weights),
 * the static evaluation, one layer per search depth (its candidate moves), and the
 * move played. Activations are scores squashed to -1..1 for the side to move.
 */
export function buildGraph(s: MindSnap, termName: (key: string) => string, labels: { pieces: string; terms: string; net: string; eval: string; depth: (d: number) => string; move: string }): MindGraph {
  const neurons: MindNeuron[] = [];
  const edges: MindEdge[] = [];
  const layers: string[] = [];
  const white = (s.fen.split(" ")[1] ?? "w") === "w";
  const stm = (v: number) => (white ? v : -v);
  const add = (n: MindNeuron) => (neurons.length < MAX_NEURONS ? neurons.push(n) - 1 : -1);
  const link = (a: number, b: number, w: number, hot = false) => {
    if (a >= 0 && b >= 0 && edges.length < MAX_EDGES) edges.push({ a, b, w: Math.max(-1, Math.min(1, w)), hot });
  };

  // Input: the pieces. A piece is "for" the side to move (+) or against it (-).
  layers.push(labels.pieces);
  const bySquare = new Map<number, number>();
  for (const p of fenPieces(s.fen)) {
    const mine = (p.piece === p.piece.toUpperCase()) === white;
    bySquare.set(p.square, add({ layer: 0, label: p.piece, value: mine ? 0.8 : -0.8, hot: false, square: p.square }));
  }

  let ev: number;
  if (s.net && s.net.hidden.length) {
    // The net: its strongest hidden neurons, fed by the pieces through their real weights.
    layers.push(labels.net);
    const hid = new Map<number, number>();
    for (const [idx, act, share] of s.net.hidden) hid.set(idx, add({ layer: 1, label: `#${idx}`, value: Math.sign(share) * Math.max(act, Math.abs(share)), hot: false, square: -1 }));
    for (const [square, idx, w] of s.net.links) link(bySquare.get(square) ?? -1, hid.get(idx) ?? -1, w);
    layers.push(labels.eval);
    ev = add({ layer: 2, label: labels.eval, value: squash(s.net.eval), hot: false, square: -1 });
    for (const [idx, , share] of s.net.hidden) link(hid.get(idx) ?? -1, ev, share);
  } else {
    // Evaluation terms (White's view in the split, turned to the side to move).
    layers.push(labels.terms);
    const terms = s.evalTerms.map(([k, v]) => add({ layer: 1, label: termName(k), value: squash(stm(v)), hot: false, square: -1 }));
    const material = s.evalTerms.findIndex(([k]) => k === "material");
    if (material >= 0) for (const i of bySquare.values()) link(i, terms[material], neurons[i].value * 0.4);
    layers.push(labels.eval);
    ev = add({ layer: 2, label: labels.eval, value: squash(stm(s.evalTotal)), hot: false, square: -1 });
    s.evalTerms.forEach(([, v], k) => link(terms[k], ev, squash(stm(v))));
  }

  // One layer per depth: its candidate moves; the first is the move chosen at that depth.
  let prev: Map<string, number> = new Map();
  let prevBest = -1;
  s.thoughts.forEach((th, d) => {
    const layer = layers.push(labels.depth(th.depth)) - 1;
    const here = new Map<string, number>();
    th.top.forEach(([san, cp], k) => {
      const i = add({ layer, label: san, value: squash(cp), hot: k === 0, square: -1 });
      if (i < 0) return;
      here.set(san, i);
      if (d === 0) {
        // The piece the move moves feeds it; the evaluation feeds every candidate.
        const from = bySquare.get(sq(th.topUci?.[k] ?? ""));
        if (from !== undefined) link(from, i, 0.6, k === 0);
        link(ev, i, squash(cp) * 0.5, k === 0);
      } else {
        const same = prev.get(san);
        if (same !== undefined) link(same, i, squash(cp), k === 0 && same === prevBest);
        else if (prevBest >= 0 && k > 0) link(prevBest, i, squash(cp) * 0.3);
      }
      if (k === 0) {
        if (prevBest >= 0 && prev.get(san) !== prevBest) link(prevBest, i, squash(cp), true);
        prevBest = i;
      }
    });
    prev = here;
  });

  // Output: the move played.
  const last = s.thoughts[s.thoughts.length - 1];
  if (last?.top.length) {
    const layer = layers.push(labels.move) - 1;
    const out = add({ layer, label: last.top[0][0], value: squash(last.top[0][1]), hot: true, square: -1 });
    link(prevBest, out, 1, true);
  }
  return { layers, neurons, edges };
}
