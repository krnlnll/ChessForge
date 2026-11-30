//! "Brain map": a sampled picture of the internal engine's search tree.
//!
//! HONEST: this is the classical alpha-beta search tree (positions explored,
//! the moves linking them, how often each was visited and the latest score),
//! not a neural network. Only the first `TRACE_PLY` plies are recorded, at most
//! `cap` nodes and `CHILDREN` children per non-root node, so the drawing stays
//! small. Recording is off (zero work) unless someone watches; when on, it only
//! touches shallow nodes, a tiny fraction of the nodes searched.
use crate::core::notation::san;
use crate::core::rules::{Move, Position, Rules};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type BrainSink = Arc<dyn Fn(BrainSnapshot) + Send + Sync>;

/// Default and allowed range of drawn nodes.
pub const DEFAULT_CAP: usize = 300;
pub const MIN_CAP: usize = 50;
pub const MAX_CAP: usize = 800;
/// Deepest ply recorded (root = 0).
pub const TRACE_PLY: usize = 4;
/// Children kept per node below the root (the first ones searched: best ordered).
const CHILDREN: usize = 6;
/// At most one live snapshot per this interval.
const EVERY: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainNode {
    pub id: u32,
    pub parent: Option<u32>,
    /// SAN of the move leading here (empty for the root).
    pub san: String,
    pub ply: u8,
    pub visits: u32,
    /// Latest score of this move for the side that played it (centipawns; a bound
    /// when the move was cut off by alpha-beta).
    pub score: i32,
    /// On the current best line.
    pub pv: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrainSnapshot {
    pub engine: String,
    /// "tree" (internal engine) or "pv" (external engine: only its reported lines).
    pub source: &'static str,
    pub depth: u32,
    pub nodes_searched: u64,
    pub nodes: Vec<BrainNode>,
    /// True when the cap stopped new nodes from being drawn.
    pub capped: bool,
    pub done: bool,
    pub cap: usize,
}

struct Node {
    parent: Option<u32>,
    mv: Move,
    ply: u8,
    visits: u32,
    score: i32,
    children: u16,
    pos: Position,
    san: Option<String>,
}

pub struct Tracer {
    rules: Arc<Rules>,
    sink: BrainSink,
    engine: String,
    cap: usize,
    nodes: Vec<Node>,
    index: HashMap<(u32, Move), u32>,
    /// Node id per ply on the current search path (None = not recorded).
    stack: [Option<u32>; TRACE_PLY + 2],
    capped: bool,
    last: Instant,
    pub depth: u32,
    /// The root move the last finished iteration ranked first.
    pub best: Option<Move>,
}

impl Tracer {
    pub fn new(rules: Arc<Rules>, root: Position, sink: BrainSink, engine: String, cap: usize) -> Tracer {
        let root_node = Node { parent: None, mv: Move::NULL, ply: 0, visits: 1, score: 0, children: 0, pos: root, san: Some(String::new()) };
        let mut stack = [None; TRACE_PLY + 2];
        stack[0] = Some(0);
        Tracer { rules, sink, engine, cap: cap.clamp(MIN_CAP, MAX_CAP), nodes: vec![root_node], index: HashMap::new(), stack, capped: false, last: Instant::now(), depth: 0, best: None }
    }

    /// The search at `ply` tries `m`: count the visit; returns the child's id if drawn.
    #[inline]
    pub fn enter(&mut self, ply: usize, m: Move) -> Option<u32> {
        if ply >= TRACE_PLY {
            return None;
        }
        let id = self.stack[ply].and_then(|pid| self.child(pid, ply, m));
        self.stack[ply + 1] = id;
        id
    }

    fn child(&mut self, pid: u32, ply: usize, m: Move) -> Option<u32> {
        if let Some(&id) = self.index.get(&(pid, m)) {
            self.nodes[id as usize].visits += 1;
            return Some(id);
        }
        let parent = &self.nodes[pid as usize];
        if self.nodes.len() >= self.cap || (ply > 0 && parent.children as usize >= CHILDREN) {
            self.capped = true;
            return None;
        }
        let mut pos = parent.pos;
        self.rules.apply(&mut pos, m, None);
        let id = self.nodes.len() as u32;
        self.nodes[pid as usize].children += 1;
        self.nodes.push(Node { parent: Some(pid), mv: m, ply: ply as u8 + 1, visits: 1, score: 0, children: 0, pos, san: None });
        self.index.insert((pid, m), id);
        Some(id)
    }

    /// The search came back from node `id` with `score` for the side that moved into it.
    #[inline]
    pub fn leave(&mut self, id: u32, score: i32) {
        self.nodes[id as usize].score = score;
    }

    /// Send a snapshot if the last one is old enough (or always when `done`).
    pub fn maybe_emit(&mut self, nodes_searched: u64, done: bool) {
        if !done && self.last.elapsed() < EVERY {
            return;
        }
        self.last = Instant::now();
        let snap = self.snapshot(nodes_searched, done);
        (self.sink)(snap);
    }

    fn snapshot(&mut self, nodes_searched: u64, done: bool) -> BrainSnapshot {
        // Best line: from the root, follow the best-scoring child for the side to move.
        let mut on_pv = vec![false; self.nodes.len()];
        let mut kids: Vec<Vec<u32>> = vec![vec![]; self.nodes.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                kids[p as usize].push(i as u32);
            }
        }
        let mut cur = 0usize;
        on_pv[0] = true;
        loop {
            // The root follows the engine's ranking; below it, the first best-scoring child.
            let at_root = (cur == 0).then_some(self.best).flatten().and_then(|m| kids[0].iter().copied().find(|&c| self.nodes[c as usize].mv == m));
            let next = at_root.or_else(|| kids[cur].iter().copied().fold(None, |acc: Option<u32>, c| match acc {
                Some(a) if self.nodes[a as usize].score >= self.nodes[c as usize].score => Some(a),
                _ => Some(c),
            }));
            let Some(b) = next else { break };
            on_pv[b as usize] = true;
            cur = b as usize;
        }
        // SAN is worked out once per node, lazily (not in the hot search path).
        for i in 1..self.nodes.len() {
            if self.nodes[i].san.is_none() {
                let p = self.nodes[i].parent.unwrap_or(0) as usize;
                let ppos = self.nodes[p].pos;
                let legal = self.rules.legal_moves(&ppos);
                let s = san(&self.rules, &ppos, self.nodes[i].mv, &legal);
                self.nodes[i].san = Some(s);
            }
        }
        BrainSnapshot {
            engine: self.engine.clone(),
            source: "tree",
            depth: self.depth,
            nodes_searched,
            nodes: self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| BrainNode { id: i as u32, parent: n.parent, san: n.san.clone().unwrap_or_default(), ply: n.ply, visits: n.visits, score: n.score, pv: on_pv[i] })
                .collect(),
            capped: self.capped,
            done,
            cap: self.cap,
        }
    }
}

/// External engines: a map of the lines they reported (principal variations).
pub fn from_lines(rules: &Rules, root: &Position, lines: &[(Vec<String>, i32)], engine: String, depth: u32, nodes_searched: u64, cap: usize) -> BrainSnapshot {
    let cap = cap.clamp(MIN_CAP, MAX_CAP);
    let mut nodes = vec![BrainNode { id: 0, parent: None, san: String::new(), ply: 0, visits: 1, score: 0, pv: true }];
    let mut index: HashMap<(u32, String), u32> = HashMap::new();
    let mut capped = false;
    for (li, (pv, score)) in lines.iter().enumerate() {
        let mut pos = *root;
        let mut parent = 0u32;
        for (k, u) in pv.iter().enumerate() {
            let legal = rules.legal_moves(&pos);
            let Some(m) = legal.iter().copied().find(|&m| rules.uci(m) == *u) else { break };
            // The line's score is for the side to move at the root; flip it for the other side.
            let sc = if k % 2 == 0 { *score } else { -*score };
            let id = match index.get(&(parent, u.clone())) {
                Some(&id) => {
                    nodes[id as usize].visits += 1;
                    id
                }
                None if nodes.len() < cap => {
                    let id = nodes.len() as u32;
                    nodes.push(BrainNode { id, parent: Some(parent), san: san(rules, &pos, m, &legal), ply: k as u8 + 1, visits: 1, score: sc, pv: li == 0 });
                    index.insert((parent, u.clone()), id);
                    id
                }
                None => {
                    capped = true;
                    break;
                }
            };
            rules.apply(&mut pos, m, None);
            parent = id;
        }
    }
    BrainSnapshot { engine, source: "pv", depth, nodes_searched, nodes, capped, done: true, cap }
}
