//! ORIGINAL internal engine, written from scratch for ChessForge.
//! Negamax alpha-beta + iterative deepening + Zobrist transposition table +
//! quiescence + MVV-LVA/killer/history ordering. It reads the data-driven rules,
//! so it also plays custom pieces and boards (where external UCI engines can't).
pub mod eval;

pub mod brain;
pub mod net;
use crate::core::descriptor::RoyalRule;
use crate::core::rules::*;
use eval::{evaluate, EvalParams, EvalTables};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub const INF: i32 = 32_000;
pub const MATE: i32 = 30_000;
const MAX_PLY: usize = 96;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_depth: u32,
    pub max_nodes: u64,
    pub move_time_ms: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: 8, max_nodes: u64::MAX, move_time_ms: 2000 }
    }
}

#[derive(Debug, Clone)]
pub struct Scored {
    pub mv: Move,
    /// From the mover's perspective, centipawns (mate = +-MATE-ish).
    pub score: i32,
    pub pv: Vec<Move>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResult {
    /// Ranked best -> worst. In `best_only` mode only the first entry is exact.
    pub moves: Vec<Scored>,
    pub depth: u32,
    pub nodes: u64,
    pub millis: u64,
}

#[derive(Clone, Copy, Default)]
struct TtEntry {
    key: u64,
    mv: Move,
    score: i32,
    depth: i8,
    flag: u8,
}
const EXACT: u8 = 1;
const LOWER: u8 = 2;
const UPPER: u8 = 3;

pub struct InternalEngine {
    rules: Arc<Rules>,
    tables: EvalTables,
    pub params: EvalParams,
    /// +- centipawns of deterministic eval noise (lower ELO).
    pub noise: i32,
    seed: u64,
    tt: Vec<TtEntry>,
    killers: [[Move; 2]; MAX_PLY],
    history: Vec<i32>,
    path: Vec<u64>,
    nodes: u64,
    start: Instant,
    limits: Limits,
    stopped: bool,
    ignore_stop: bool,
    stop: Option<Arc<AtomicBool>>,
    move_bufs: Vec<Vec<Move>>,
    /// Brain map recorder (None = nobody watching: no extra work).
    pub brain: Option<brain::Tracer>,
    /// Forge Net blended into the evaluation (plain chess only), with its kind map.
    net: Option<(Arc<net::Net>, Vec<u8>)>,
    feats: std::cell::RefCell<Vec<u16>>,
}

impl InternalEngine {
    pub fn new(rules: Arc<Rules>) -> InternalEngine {
        let tables = EvalTables::new(&rules);
        let nc = rules.n_cells();
        InternalEngine {
            tables,
            params: EvalParams::default(),
            noise: 0,
            seed: 0x1234_5678,
            tt: vec![TtEntry::default(); 1 << 19],
            killers: [[Move::NULL; 2]; MAX_PLY],
            // One extra "from" row for drops.
            history: vec![0; (nc + 1) * nc],
            path: Vec::with_capacity(1024),
            nodes: 0,
            start: Instant::now(),
            limits: Limits::default(),
            stopped: false,
            ignore_stop: false,
            stop: None,
            move_bufs: (0..MAX_PLY + 1).map(|_| Vec::with_capacity(96)).collect(),
            brain: None,
            net: None,
            feats: std::cell::RefCell::new(Vec::with_capacity(32)),
            rules,
        }
    }

    pub fn rules(&self) -> &Arc<Rules> {
        &self.rules
    }

    pub fn set_seed(&mut self, s: u64) {
        self.seed = s | 1;
    }

    pub fn clear(&mut self) {
        self.tt.iter_mut().for_each(|e| *e = TtEntry::default());
        self.history.iter_mut().for_each(|h| *h = 0);
    }

    /// Use a trained Forge Net (None = classical evaluation only). Ignored on
    /// boards other than plain 8x8 chess.
    pub fn set_net(&mut self, n: Option<Arc<net::Net>>) {
        self.net = n.and_then(|n| net::kind_map(&self.rules).map(|m| (n, m)));
    }

    /// Static eval for the side to move.
    pub fn static_eval(&self, pos: &Position) -> i32 {
        let mut v = evaluate(&self.rules, &self.tables, &self.params, pos, pos.side as usize);
        if let Some((n, map)) = &self.net {
            let mut f = self.feats.borrow_mut();
            net::features(map, pos, &mut f);
            // Half classical, half network.
            v = (v + n.eval_cp(&f)) / 2;
        }
        if self.noise > 0 {
            let h = (pos.hash ^ self.seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
            v += (h % (2 * self.noise as u64 + 1)) as i32 - self.noise;
        }
        v
    }

    fn check_stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        if self.nodes & 1023 == 0 {
            if let Some(b) = self.brain.as_mut() {
                b.maybe_emit(self.nodes, false);
            }
        }
        if self.ignore_stop {
            return false;
        }
        if self.nodes >= self.limits.max_nodes
            || (self.nodes & 1023 == 0 && self.start.elapsed().as_millis() as u64 >= self.limits.move_time_ms)
            || self.stop.as_ref().map(|s| s.load(Ordering::Relaxed)) == Some(true)
        {
            self.stopped = true;
        }
        self.stopped
    }

    fn is_repetition(&self, pos: &Position) -> bool {
        // Positions since the last irreversible move, skipping the current one.
        let n = self.path.len();
        let back = (pos.halfmove as usize).min(n.saturating_sub(1));
        self.path[n - 1 - back..n - 1].iter().any(|&h| h == pos.hash)
    }

    fn order(&self, pos: &Position, moves: &mut [Move], tt_move: Move, ply: usize) {
        let r = &*self.rules;
        let nc = r.n_cells();
        let mut keyed: [(i32, Move); 256] = [(0, Move::NULL); 256];
        let n = moves.len().min(256);
        for (i, m) in moves.iter().enumerate().take(n) {
            let mut s = 0;
            if *m == tt_move {
                s = 2_000_000;
            } else if m.is_capture() {
                let victim = if m.flags & M_EP != 0 { 100 } else { r.kinds[pos.cells[m.to as usize].k()].value.max(50) };
                let attacker = r.kinds[pos.cells[m.from as usize].k()].value.max(1);
                s = 1_000_000 + victim * 10 - attacker / 10;
            } else if m.promo != 0 {
                s = 900_000 + r.kinds[m.promo as usize - 1].value;
            } else if ply < MAX_PLY && self.killers[ply][0] == *m {
                s = 800_000;
            } else if ply < MAX_PLY && self.killers[ply][1] == *m {
                s = 790_000;
            } else {
                s += self.history[hist_from(*m, nc) * nc + m.to as usize].min(700_000);
            }
            keyed[i] = (s, *m);
        }
        keyed[..n].sort_unstable_by(|a, b| b.0.cmp(&a.0));
        for (j, &(_, m)) in keyed[..n].iter().enumerate() {
            moves[j] = m;
        }
    }

    fn terminal_score(&self, pos: &Position, ply: usize) -> Option<i32> {
        let r = &*self.rules;
        if r.alive_count(pos) == 1 {
            // Side to move is the sole survivor.
            return Some(MATE - ply as i32);
        }
        if !r.alive(pos, pos.side as usize) {
            return Some(-(MATE - ply as i32));
        }
        if let Some((t, _)) = r.variant_winner(pos) {
            return Some(if t == pos.side as usize { MATE - ply as i32 } else { -(MATE - ply as i32) });
        }
        if r.goal_race_draw(pos) {
            return Some(self.draw_score());
        }
        None
    }

    fn draw_score(&self) -> i32 {
        -self.params.contempt
    }

    fn negamax(&mut self, pos: &Position, depth: i32, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        if self.check_stop() {
            return 0;
        }
        if let Some(s) = self.terminal_score(pos, ply) {
            return s;
        }
        let r = self.rules.clone();
        if ply > 0 {
            if self.is_repetition(pos) || (r.board.fifty_move_rule && pos.halfmove >= r.fifty_limit()) || r.insufficient_material(pos) {
                return self.draw_score();
            }
        }
        if ply >= MAX_PLY - 1 {
            return self.static_eval(pos);
        }
        let in_check = r.board.royal_rule == RoyalRule::Checkmate && r.in_check(pos, pos.side as usize);
        if depth <= 0 && !in_check {
            return self.quiesce(pos, ply, alpha, beta, 0);
        }
        let depth = depth.max(1);

        let slot = (pos.hash as usize) & (self.tt.len() - 1);
        let e = self.tt[slot];
        let mut tt_move = Move::NULL;
        if e.key == pos.hash {
            tt_move = e.mv;
            if ply > 0 && e.depth as i32 >= depth {
                let s = from_tt(e.score, ply);
                match e.flag {
                    EXACT => return s,
                    LOWER if s >= beta => return s,
                    UPPER if s <= alpha => return s,
                    _ => {}
                }
            }
        }

        let mut moves = std::mem::take(&mut self.move_bufs[ply]);
        moves.clear();
        r.pseudo_moves(pos, &mut moves);
        self.order(pos, &mut moves, tt_move, ply);

        let me = pos.side;
        let alpha0 = alpha;
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        for &m in moves.iter() {
            let mut child = *pos;
            r.apply(&mut child, m, None);
            if r.illegal_after(&child, me as usize) {
                continue;
            }
            legal += 1;
            let bid = match self.brain.as_mut() {
                Some(b) => b.enter(ply, m),
                None => None,
            };
            let gives_check = r.board.royal_rule == RoyalRule::Checkmate && r.in_check(&child, child.side as usize);
            let ext = if gives_check && ply < 24 { 1 } else { 0 };
            self.path.push(child.hash);
            let s = if child.side == me {
                self.negamax(&child, depth - 1 + ext, ply + 1, alpha, beta)
            } else {
                -self.negamax(&child, depth - 1 + ext, ply + 1, -beta, -alpha)
            };
            self.path.pop();
            if self.stopped {
                self.move_bufs[ply] = moves;
                return 0;
            }
            if let (Some(id), Some(b)) = (bid, self.brain.as_mut()) {
                b.leave(id, s);
            }
            if s > best {
                best = s;
                best_move = m;
            }
            if s > alpha {
                alpha = s;
            }
            if alpha >= beta {
                if !m.is_capture() && ply < MAX_PLY {
                    self.killers[ply][1] = self.killers[ply][0];
                    self.killers[ply][0] = m;
                    let nc = r.n_cells();
                    let h = &mut self.history[hist_from(m, nc) * nc + m.to as usize];
                    *h += depth * depth;
                }
                break;
            }
        }
        self.move_bufs[ply] = moves;
        if legal == 0 {
            if r.board.antichess {
                return MATE - ply as i32; // no move left: the side to move wins
            }
            return match r.board.royal_rule {
                RoyalRule::Checkmate if in_check => -(MATE - ply as i32),
                RoyalRule::Checkmate => self.draw_score(),
                // Capture rules: a stuck team is eliminated.
                RoyalRule::Capture => -(MATE - ply as i32),
            };
        }
        let flag = if best <= alpha0 {
            UPPER
        } else if best >= beta {
            LOWER
        } else {
            EXACT
        };
        if e.key != pos.hash || depth >= e.depth as i32 || flag == EXACT {
            self.tt[slot] = TtEntry { key: pos.hash, mv: best_move, score: to_tt(best, ply), depth: depth as i8, flag };
        }
        best
    }

    fn quiesce(&mut self, pos: &Position, ply: usize, mut alpha: i32, beta: i32, qply: u32) -> i32 {
        self.nodes += 1;
        if self.check_stop() {
            return 0;
        }
        if let Some(s) = self.terminal_score(pos, ply) {
            return s;
        }
        let stand = self.static_eval(pos);
        if stand >= beta || qply > 12 || ply >= MAX_PLY - 1 {
            return stand.max(alpha.min(stand));
        }
        if stand > alpha {
            alpha = stand;
        }
        let r = self.rules.clone();
        let mut moves = std::mem::take(&mut self.move_bufs[ply]);
        moves.clear();
        r.pseudo_moves(pos, &mut moves);
        moves.retain(|m| m.is_capture() || m.promo != 0);
        self.order(pos, &mut moves, Move::NULL, MAX_PLY);
        let me = pos.side;
        for &m in moves.iter() {
            // Delta pruning: even winning the victim can't lift us to alpha.
            if m.flags & M_CAPTURE != 0 && m.promo == 0 {
                let v = r.kinds[pos.cells[m.to as usize].k()].value;
                if !r.kinds[pos.cells[m.to as usize].k()].desc.royal && stand + v + 200 < alpha {
                    continue;
                }
            }
            let mut child = *pos;
            r.apply(&mut child, m, None);
            if r.illegal_after(&child, me as usize) {
                continue;
            }
            let s = if child.side == me {
                self.quiesce(&child, ply + 1, alpha, beta, qply + 1)
            } else {
                -self.quiesce(&child, ply + 1, -beta, -alpha, qply + 1)
            };
            if self.stopped {
                break;
            }
            if s >= beta {
                self.move_bufs[ply] = moves;
                return s;
            }
            if s > alpha {
                alpha = s;
            }
        }
        self.move_bufs[ply] = moves;
        alpha
    }

    fn pv_from_tt(&self, pos: &Position, first: Move, max: usize) -> Vec<Move> {
        let r = &*self.rules;
        let mut pv = vec![first];
        let mut p = *pos;
        r.apply(&mut p, first, None);
        let mut seen = vec![p.hash];
        while pv.len() < max {
            let e = self.tt[(p.hash as usize) & (self.tt.len() - 1)];
            if e.key != p.hash || e.mv.is_null() {
                break;
            }
            if !r.legal_moves(&p).contains(&e.mv) {
                break;
            }
            r.apply(&mut p, e.mv, None);
            if seen.contains(&p.hash) {
                break;
            }
            seen.push(p.hash);
            pv.push(e.mv);
        }
        pv
    }

    /// Search. `score_all`: every root move gets an exact score (for
    /// best+worst display and style policies); otherwise normal alpha-beta.
    /// `history`: hashes of earlier game positions (repetition detection).
    pub fn search(&mut self, pos: &Position, history: &[u64], limits: Limits, score_all: bool, stop: Option<Arc<AtomicBool>>) -> SearchResult {
        let r = self.rules.clone();
        if r.n_teams() > 2 && r.alive_count(pos) > 2 {
            return self.search_multi(pos, limits, stop);
        }
        self.limits = limits;
        self.stop = stop;
        self.stopped = false;
        self.nodes = 0;
        self.start = Instant::now();
        self.killers = [[Move::NULL; 2]; MAX_PLY];
        self.history.iter_mut().for_each(|h| *h /= 8);
        self.path.clear();
        self.path.extend_from_slice(history);
        if self.path.last() != Some(&pos.hash) {
            self.path.push(pos.hash);
        }

        let mut root: Vec<Scored> = r.legal_moves(pos).into_iter().map(|mv| Scored { mv, score: -INF, pv: vec![] }).collect();
        let mut result = SearchResult::default();
        if root.is_empty() {
            return result;
        }
        let me = pos.side;
        for depth in 1..=limits.max_depth.max(1) as i32 {
            let mut alpha = -INF;
            let mut iter: Vec<Scored> = Vec::with_capacity(root.len());
            // Depth 1 always completes so there is always a ranked move list.
            self.ignore_stop = depth == 1;
            let mut complete = true;
            for sc in root.iter() {
                let m = sc.mv;
                let mut child = *pos;
                r.apply(&mut child, m, None);
                let bid = match self.brain.as_mut() {
                    Some(b) => b.enter(0, m),
                    None => None,
                };
                self.path.push(child.hash);
                // score_all: every move needs an exact score, so alpha stays -INF; but
                // beta can sit just above the best so far (re-search on fail-high).
                let (a, b) = if score_all { (-INF, if iter.is_empty() { INF } else { alpha + 1 }) } else { (alpha, INF) };
                let mut s = if child.side == me { self.negamax(&child, depth - 1, 1, a, b) } else { -self.negamax(&child, depth - 1, 1, -b, -a) };
                if score_all && s >= b && b < INF && !self.stopped {
                    s = if child.side == me { self.negamax(&child, depth - 1, 1, -INF, INF) } else { -self.negamax(&child, depth - 1, 1, -INF, INF) };
                }
                self.path.pop();
                if self.stopped {
                    complete = false;
                    break;
                }
                if let (Some(id), Some(b)) = (bid, self.brain.as_mut()) {
                    b.leave(id, s);
                }
                // Fail-low moves (s <= alpha) carry an upper bound: fine for ranking.
                alpha = alpha.max(s);
                iter.push(Scored { mv: m, score: s, pv: vec![] });
            }
            self.ignore_stop = false;
            if !complete {
                // A move that fully beat the previous best at this depth wins.
                if let Some(b) = iter.iter().skip(1).max_by_key(|s| s.score).cloned() {
                    if b.score > iter[0].score && !score_all {
                        root.retain(|x| x.mv != b.mv);
                        root.insert(0, b);
                    }
                }
                break;
            }
            iter.sort_by(|a, b| b.score.cmp(&a.score));
            root = iter;
            result.depth = depth as u32;
            if let Some(b) = self.brain.as_mut() {
                b.depth = depth as u32;
                b.best = Some(root[0].mv);
                b.maybe_emit(self.nodes, false);
            }
            // Store root in TT for PV extraction.
            let slot = (pos.hash as usize) & (self.tt.len() - 1);
            self.tt[slot] = TtEntry { key: pos.hash, mv: root[0].mv, score: to_tt(root[0].score, 0), depth: depth as i8, flag: EXACT };
            if root[0].score.abs() >= MATE - 100 && !score_all {
                break;
            }
            if self.start.elapsed().as_millis() as u64 * 2 > limits.move_time_ms && depth > 1 {
                // Next iteration would very likely not finish.
                break;
            }
            if self.nodes >= limits.max_nodes {
                break;
            }
        }
        for (i, sc) in root.iter_mut().enumerate() {
            if i < 3 || score_all {
                sc.pv = self.pv_from_tt(pos, sc.mv, 12);
            }
        }
        if let Some(b) = self.brain.as_mut() {
            b.maybe_emit(self.nodes, true);
        }
        result.moves = root;
        result.nodes = self.nodes;
        result.millis = self.start.elapsed().as_millis() as u64;
        result
    }

    // ---------- Multi-player (>2 teams) ----------
    // HONEST LIMITATION: negamax assumes two sides. For 3+ teams we use a shallow
    // "paranoid" search (every opponent minimises our score). It is legal and
    // avoids obvious blunders but is much weaker than the 2-player search.

    fn search_multi(&mut self, pos: &Position, limits: Limits, stop: Option<Arc<AtomicBool>>) -> SearchResult {
        self.limits = limits;
        self.stop = stop;
        self.stopped = false;
        self.nodes = 0;
        self.start = Instant::now();
        let r = self.rules.clone();
        let me = pos.side as usize;
        let depth = limits.max_depth.clamp(1, 3) as i32;
        let mut root: Vec<Scored> = Vec::new();
        for m in r.legal_moves(pos) {
            let mut child = *pos;
            r.apply(&mut child, m, None);
            crate::core::game::settle(&r, &mut child);
            let s = self.paranoid(&child, depth - 1, -INF, INF, me, 1);
            root.push(Scored { mv: m, score: s, pv: vec![m] });
            if self.stopped && !root.is_empty() {
                break;
            }
        }
        root.sort_by(|a, b| b.score.cmp(&a.score));
        SearchResult { moves: root, depth: depth as u32, nodes: self.nodes, millis: self.start.elapsed().as_millis() as u64 }
    }

    fn paranoid(&mut self, pos: &Position, depth: i32, mut alpha: i32, mut beta: i32, me: usize, ply: usize) -> i32 {
        self.nodes += 1;
        let r = self.rules.clone();
        if !r.alive(pos, me) {
            return -(MATE - ply as i32);
        }
        if r.alive_count(pos) == 1 {
            return MATE - ply as i32;
        }
        if depth <= 0 || self.check_stop() {
            return evaluate(&r, &self.tables, &self.params, pos, me);
        }
        let mut moves = r.legal_moves(pos);
        if moves.is_empty() {
            return evaluate(&r, &self.tables, &self.params, pos, me);
        }
        self.order(pos, &mut moves, Move::NULL, MAX_PLY);
        let maximize = pos.side as usize == me;
        let mut best = if maximize { -INF } else { INF };
        for m in moves {
            let mut child = *pos;
            r.apply(&mut child, m, None);
            crate::core::game::settle(&r, &mut child);
            let s = self.paranoid(&child, depth - 1, alpha, beta, me, ply + 1);
            if maximize {
                best = best.max(s);
                alpha = alpha.max(s);
            } else {
                best = best.min(s);
                beta = beta.min(s);
            }
            if alpha >= beta {
                break;
            }
        }
        best
    }
}

#[inline]
fn hist_from(m: Move, nc: usize) -> usize {
    if m.flags & M_DROP != 0 { nc } else { m.from as usize }
}

fn to_tt(s: i32, ply: usize) -> i32 {
    if s >= MATE - 200 {
        s + ply as i32
    } else if s <= -(MATE - 200) {
        s - ply as i32
    } else {
        s
    }
}
fn from_tt(s: i32, ply: usize) -> i32 {
    if s >= MATE - 200 {
        s - ply as i32
    } else if s <= -(MATE - 200) {
        s + ply as i32
    } else {
        s
    }
}

#[cfg(test)]
mod tests;
