//! ForgeMAX's search: iterative deepening with aspiration windows, principal
//! variation search, a shared transposition table and Lazy SMP threads. Pruning:
//! reverse futility, razoring, null move (verified at depth), ProbCut, late move
//! pruning, futility, history and SEE pruning; extensions: singular (with multi-cut),
//! checks; reductions: logarithmic LMR adjusted by history. Move ordering: table
//! move, captures by victim and capture history, killers, countermove, butterfly and
//! continuation histories. Correction history fixes the static evaluation.
use super::board::*;
use super::eval::{self, Weights};
use super::nnue;
use super::tt::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub const MAX_PLY: usize = 128;
pub const INF: i32 = 32_001;
pub const MATE: i32 = 32_000;
/// Scores beyond this are mates.
pub const MATE_BOUND: i32 = MATE - MAX_PLY as i32;
const NO_EVAL: i32 = -INF;
const NONE_IDX: usize = usize::MAX;
const HIST_MAX: i32 = 16_384;
const CORR_SIZE: usize = 16_384;
const CORR_GRAIN: i32 = 256;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub depth: i32,
    pub nodes: u64,
    /// Stop starting new iterations after this (ms).
    pub soft_ms: u64,
    /// Stop at once after this (ms).
    pub hard_ms: u64,
}

impl Limits {
    pub fn infinite() -> Limits {
        Limits { depth: MAX_PLY as i32 - 1, nodes: u64::MAX, soft_ms: u64::MAX / 4, hard_ms: u64::MAX / 4 }
    }
    pub fn depth(d: i32) -> Limits {
        Limits { depth: d.clamp(1, MAX_PLY as i32 - 1), ..Limits::infinite() }
    }
    pub fn movetime(ms: u64) -> Limits {
        Limits { soft_ms: ms, hard_ms: ms, ..Limits::infinite() }
    }
    pub fn nodes(n: u64) -> Limits {
        Limits { nodes: n.max(1), ..Limits::infinite() }
    }
    /// From the side to move's clock: a soft target and a hard ceiling.
    pub fn clock(time: u64, inc: u64, moves_to_go: Option<u64>) -> Limits {
        let overhead = 30u64;
        let left = time.saturating_sub(overhead).max(1);
        let mtg = moves_to_go.unwrap_or(25).clamp(1, 50);
        let soft = (left / mtg + inc * 3 / 4).min(left * 2 / 5).max(1);
        let hard = (soft * 3).min(left * 3 / 4).max(soft);
        Limits { soft_ms: soft, hard_ms: hard, ..Limits::infinite() }
    }
}

/// One finished iteration, for the GUI and the Lab.
#[derive(Clone, Debug, Default)]
pub struct Iteration {
    pub depth: i32,
    pub seldepth: i32,
    pub score: i32,
    pub nodes: u64,
    pub ms: u64,
    pub pv: Vec<Move>,
    /// Root moves by score at this depth (only the first is exact; the others are bounds).
    pub top: Vec<(Move, i32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub best: Move,
    pub ponder: Move,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub ms: u64,
    pub pv: Vec<Move>,
    pub iters: Vec<Iteration>,
}

pub struct Shared {
    pub tt: Tt,
    pub stop: AtomicBool,
    pub nodes: AtomicU64,
}

#[derive(Clone, Copy)]
struct Frame {
    mv: Move,
    /// piece * 64 + to of the move made from this ply (NONE_IDX for none / null).
    cont: usize,
    eval: i32,
    excluded: Move,
    double_ext: u8,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { mv: Move::NULL, cont: NONE_IDX, eval: NO_EVAL, excluded: Move::NULL, double_ext: 0 }
    }
}

/// Search switches (all on by default); the Lab can turn each off to measure it.
#[derive(Clone, Copy, Debug)]
pub struct Switches {
    pub null_move: bool,
    pub lmr: bool,
    pub rfp: bool,
    pub razoring: bool,
    pub probcut: bool,
    pub singular: bool,
    pub lmp: bool,
    pub futility: bool,
    pub see_prune: bool,
    pub hist_prune: bool,
    pub correction: bool,
    pub check_ext: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Switches { null_move: true, lmr: true, rfp: true, razoring: true, probcut: true, singular: true, lmp: true, futility: true, see_prune: true, hist_prune: true, correction: true, check_ext: true }
    }
}

pub struct Searcher {
    pub sh: Arc<Shared>,
    pub w: Arc<Weights>,
    pub sw: Switches,
    pub id: usize,
    limits: Limits,
    start: Instant,
    pub nodes: u64,
    seldepth: usize,
    stopped: bool,
    hist: Box<[[[i16; 64]; 64]; 2]>,
    capt: Box<[[[i16; 6]; 64]; 12]>,
    cont: Box<[[i16; 768]; 768]>,
    counter: Box<[[Move; 64]; 12]>,
    corr: Box<[[i32; CORR_SIZE]; 2]>,
    killers: [[Move; 2]; MAX_PLY + 2],
    stack: [Frame; MAX_PLY + 4],
    pv: Box<[[Move; MAX_PLY + 1]; MAX_PLY + 1]>,
    pv_len: [usize; MAX_PLY + 1],
    keys: Vec<u64>,
    lmr: Box<[[i32; 64]; 64]>,
    nmp_min_ply: usize,
    root_scores: Vec<(Move, i32)>,
    /// Centipawns a draw is worth less than zero for the side to move at the root.
    pub contempt: i32,
    root_stm: usize,
    /// A stop request from outside (the app's own flag), besides the shared one.
    pub ext_stop: Option<Arc<AtomicBool>>,
    pub net: Option<Arc<nnue::Net>>,
    acc: Box<[nnue::Accumulator; MAX_PLY + 4]>,
    root_depth: i32,
}

#[inline(always)]
fn gravity(h: &mut i16, bonus: i32) {
    let v = *h as i32;
    *h = (v + bonus - v * bonus.abs() / HIST_MAX) as i16;
}

#[inline(always)]
fn to_tt(s: i32, ply: usize) -> i32 {
    if s >= MATE_BOUND {
        s + ply as i32
    } else if s <= -MATE_BOUND {
        s - ply as i32
    } else {
        s
    }
}

#[inline(always)]
fn from_tt(s: i32, ply: usize) -> i32 {
    if s >= MATE_BOUND {
        s - ply as i32
    } else if s <= -MATE_BOUND {
        s + ply as i32
    } else {
        s
    }
}

impl Searcher {
    pub fn new(sh: Arc<Shared>, w: Arc<Weights>, id: usize) -> Box<Searcher> {
        let mut lmr = Box::new([[0i32; 64]; 64]);
        for d in 1..64 {
            for m in 1..64 {
                lmr[d][m] = (0.75 + (d as f64).ln() * (m as f64).ln() / 2.25) as i32;
            }
        }
        Box::new(Searcher {
            sh,
            w,
            sw: Switches::default(),
            id,
            limits: Limits::infinite(),
            start: Instant::now(),
            nodes: 0,
            seldepth: 0,
            stopped: false,
            hist: Box::new([[[0; 64]; 64]; 2]),
            capt: Box::new([[[0; 6]; 64]; 12]),
            cont: vec![[0i16; 768]; 768].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!()),
            counter: Box::new([[Move::NULL; 64]; 12]),
            corr: vec![[0i32; CORR_SIZE]; 2].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!()),
            killers: [[Move::NULL; 2]; MAX_PLY + 2],
            stack: [Frame::default(); MAX_PLY + 4],
            pv: Box::new([[Move::NULL; MAX_PLY + 1]; MAX_PLY + 1]),
            pv_len: [0; MAX_PLY + 1],
            keys: Vec::with_capacity(1024),
            lmr,
            nmp_min_ply: 0,
            root_scores: vec![],
            contempt: 0,
            root_stm: WHITE,
            ext_stop: None,
            net: None,
            root_depth: 1,
            acc: vec![nnue::Accumulator { v: [[0; nnue::HIDDEN]; 2] }; MAX_PLY + 4].into_boxed_slice().try_into().unwrap_or_else(|_| unreachable!()),
        })
    }

    /// Forget what was learnt (a new game).
    pub fn clear(&mut self) {
        *self.hist = [[[0; 64]; 64]; 2];
        *self.capt = [[[0; 6]; 64]; 12];
        self.cont.iter_mut().for_each(|r| r.fill(0));
        *self.counter = [[Move::NULL; 64]; 12];
        self.corr.iter_mut().for_each(|r| r.fill(0));
    }

    /// Static evaluation for the side to move: the net when there is one (fading
    /// towards a draw as the fifty-move count grows), else the hand-written one.
    #[inline]
    pub fn evaluate(&self, b: &Board, ply: usize) -> i32 {
        match &self.net {
            Some(n) => n.evaluate(&self.acc[ply], b.stm) * (200 - b.halfmove.min(100) as i32) / 200,
            None => eval::evaluate(b, &self.w),
        }
    }

    /// The child position, keeping the net's accumulator in step.
    #[inline(always)]
    fn play(&mut self, b: &Board, m: Move, ply: usize) -> Board {
        if let Some(n) = &self.net {
            self.acc[ply + 1] = n.update(&self.acc[ply], b, m);
        }
        b.play(m)
    }

    #[inline(always)]
    fn corr_index(b: &Board) -> usize {
        (b.pawn_key as usize) & (CORR_SIZE - 1)
    }

    #[inline(always)]
    fn corrected(&self, b: &Board, raw: i32) -> i32 {
        if !self.sw.correction {
            return raw;
        }
        (raw + self.corr[b.stm][Self::corr_index(b)] / CORR_GRAIN).clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }

    fn check_stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        if self.nodes & 2047 == 0 {
            if self.sh.stop.load(Ordering::Relaxed) || self.ext_stop.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)) {
                self.sh.stop.store(true, Ordering::Relaxed);
                self.stopped = true;
            } else if self.id == 0 && (self.start.elapsed().as_millis() as u64 >= self.limits.hard_ms || self.nodes >= self.limits.nodes) {
                self.sh.stop.store(true, Ordering::Relaxed);
                self.stopped = true;
            }
        }
        self.stopped
    }

    #[inline(always)]
    fn draw_score(&self, b: &Board) -> i32 {
        if b.stm == self.root_stm {
            -self.contempt
        } else {
            self.contempt
        }
    }

    fn is_draw(&self, b: &Board) -> bool {
        if b.halfmove >= 100 && !b.in_check() {
            return true;
        }
        if b.insufficient() {
            return true;
        }
        let n = self.keys.len();
        let lim = (b.halfmove as usize).min(n.saturating_sub(1));
        let mut i = 4;
        while i <= lim {
            if self.keys[n - 1 - i] == b.key {
                return true;
            }
            i += 2;
        }
        false
    }

    #[inline(always)]
    fn quiet_score(&self, b: &Board, m: Move, ply: usize) -> i32 {
        let pc = b.mailbox[m.from()] as usize;
        let idx = pc * 64 + m.to();
        let mut s = self.hist[b.stm][m.from()][m.to()] as i32;
        for back in [1usize, 2] {
            if ply >= back {
                let c = self.stack[ply - back].cont;
                if c != NONE_IDX {
                    s += self.cont[c][idx] as i32;
                }
            }
        }
        s
    }

    #[inline(always)]
    fn capt_score(&self, b: &Board, m: Move) -> i32 {
        self.capt[b.mailbox[m.from()] as usize][m.to()][b.captured(m)] as i32
    }

    fn score_moves(&self, b: &Board, list: &MoveList, scores: &mut [i32; 256], tt_move: Move, ply: usize) {
        let counter = if ply > 0 && self.stack[ply - 1].cont != NONE_IDX {
            let c = self.stack[ply - 1].cont;
            self.counter[c / 64][c % 64]
        } else {
            Move::NULL
        };
        for i in 0..list.len {
            let m = list.moves[i];
            scores[i] = if m == tt_move {
                1 << 30
            } else if m.is_tactical() {
                let victim = if m.is_capture() { SEE_VALUE[b.captured(m)] } else { 0 };
                let promo = if m.is_promo() { SEE_VALUE[m.promo_type()] } else { 0 };
                let base = if m.is_promo() && m.promo_type() != QUEEN_T {
                    -(1 << 26)
                } else if b.see_ge(m, -50) {
                    1 << 28
                } else {
                    -(1 << 27)
                };
                base + (victim + promo) * 16 + self.capt_score(b, m)
            } else if ply < MAX_PLY && m == self.killers[ply][0] {
                (1 << 27) + 2
            } else if ply < MAX_PLY && m == self.killers[ply][1] {
                (1 << 27) + 1
            } else if m == counter {
                1 << 27
            } else {
                self.quiet_score(b, m, ply)
            };
        }
    }

    #[inline(always)]
    fn pick(list: &mut MoveList, scores: &mut [i32; 256], i: usize) -> Move {
        let mut best = i;
        for j in i + 1..list.len {
            if scores[j] > scores[best] {
                best = j;
            }
        }
        list.moves.swap(i, best);
        scores.swap(i, best);
        list.moves[i]
    }

    fn update_quiet(&mut self, b: &Board, m: Move, ply: usize, bonus: i32) {
        gravity(&mut self.hist[b.stm][m.from()][m.to()], bonus);
        let idx = b.mailbox[m.from()] as usize * 64 + m.to();
        for back in [1usize, 2] {
            if ply >= back {
                let c = self.stack[ply - back].cont;
                if c != NONE_IDX {
                    gravity(&mut self.cont[c][idx], bonus);
                }
            }
        }
    }

    fn update_capture(&mut self, b: &Board, m: Move, bonus: i32) {
        let cap = b.captured(m);
        gravity(&mut self.capt[b.mailbox[m.from()] as usize][m.to()][cap], bonus);
    }

    pub fn qsearch(&mut self, b: &Board, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        if self.check_stop() {
            return 0;
        }
        if ply > self.seldepth {
            self.seldepth = ply;
        }
        if self.is_draw(b) {
            return self.draw_score(b);
        }
        let in_check = b.in_check();
        if ply >= MAX_PLY - 1 {
            return if in_check { 0 } else { self.evaluate(b, ply) };
        }
        let pv_node = beta - alpha > 1;
        let tte = self.sh.tt.probe(b.key);
        if let Some(e) = tte {
            let s = from_tt(e.score as i32, ply);
            if !pv_node && (e.bound == BOUND_EXACT || (e.bound == BOUND_LOWER && s >= beta) || (e.bound == BOUND_UPPER && s <= alpha)) {
                return s;
            }
        }
        let tt_move = tte.map_or(Move::NULL, |e| Move(e.mv));
        let mut best;
        let mut raw = NO_EVAL;
        let eval;
        if in_check {
            best = -MATE + ply as i32;
            eval = NO_EVAL;
        } else {
            raw = match tte {
                Some(e) if e.eval as i32 != NO_EVAL as i16 as i32 => e.eval as i32,
                _ => self.evaluate(b, ply),
            };
            let mut ev = self.corrected(b, raw);
            if let Some(e) = tte {
                let s = from_tt(e.score as i32, ply);
                if (e.bound == BOUND_LOWER && s > ev) || (e.bound == BOUND_UPPER && s < ev) || e.bound == BOUND_EXACT {
                    ev = s;
                }
            }
            eval = ev;
            if eval >= beta {
                if tte.is_none() {
                    self.sh.tt.store(b.key, 0, to_tt(eval, ply), raw, 0, BOUND_LOWER);
                }
                return eval;
            }
            alpha = alpha.max(eval);
            best = eval;
        }
        let mut list = MoveList::default();
        b.generate(&mut list, !in_check);
        let mut scores = [0i32; 256];
        self.score_moves(b, &list, &mut scores, tt_move, ply);
        let pinned = b.pinned(b.stm);
        let alpha0 = alpha;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        for i in 0..list.len {
            let m = Self::pick(&mut list, &mut scores, i);
            if !b.is_legal(m, pinned) {
                continue;
            }
            legal += 1;
            if !in_check {
                if m.is_promo() && m.promo_type() != QUEEN_T {
                    continue;
                }
                // Delta: even winning this piece cannot reach alpha.
                let gain = if m.is_capture() { SEE_VALUE[b.captured(m)] } else { 0 } + if m.is_promo() { 800 } else { 0 };
                if eval + gain + 180 <= alpha && !m.is_promo() {
                    best = best.max(eval + gain + 180);
                    continue;
                }
                if !b.see_ge(m, 0) {
                    continue;
                }
            } else if best > -MATE_BOUND && !m.is_tactical() && legal > 2 {
                // In check, after a couple of evasions, quiet ones that lose material go.
                if !b.see_ge(m, 0) {
                    continue;
                }
            }
            let child = self.play(b, m, ply);
            self.keys.push(child.key);
            self.stack[ply].cont = b.mailbox[m.from()] as usize * 64 + m.to();
            let v = -self.qsearch(&child, ply + 1, -beta, -alpha);
            self.keys.pop();
            if self.stopped {
                return 0;
            }
            if v > best {
                best = v;
                if v > alpha {
                    alpha = v;
                    best_move = m;
                    if v >= beta {
                        break;
                    }
                }
            }
        }
        if in_check && legal == 0 {
            return -MATE + ply as i32;
        }
        let bound = if best >= beta {
            BOUND_LOWER
        } else if best > alpha0 {
            BOUND_EXACT
        } else {
            BOUND_UPPER
        };
        self.sh.tt.store(b.key, best_move.0, to_tt(best, ply), raw, 0, bound);
        best
    }

    #[allow(clippy::too_many_arguments)]
    pub fn search(&mut self, b: &Board, mut depth: i32, ply: usize, mut alpha: i32, mut beta: i32, cut_node: bool) -> i32 {
        let pv_node = beta - alpha > 1;
        let root = ply == 0;
        if pv_node {
            self.pv_len[ply] = ply;
        }
        let in_check = b.in_check();
        if depth <= 0 {
            return self.qsearch(b, ply, alpha, beta);
        }
        self.nodes += 1;
        if self.check_stop() {
            return 0;
        }
        if ply > self.seldepth {
            self.seldepth = ply;
        }
        if !root {
            if self.is_draw(b) {
                return self.draw_score(b);
            }
            if ply >= MAX_PLY - 1 {
                return if in_check { 0 } else { self.evaluate(b, ply) };
            }
            alpha = alpha.max(-MATE + ply as i32);
            beta = beta.min(MATE - ply as i32 - 1);
            if alpha >= beta {
                return alpha;
            }
        }
        let excluded = self.stack[ply].excluded;
        let tte = if excluded.is_null() { self.sh.tt.probe(b.key) } else { None };
        let tt_move = tte.map_or(Move::NULL, |e| Move(e.mv));
        let tt_score = tte.map(|e| from_tt(e.score as i32, ply));
        if let (Some(e), Some(s)) = (tte, tt_score) {
            if !pv_node && e.depth as i32 >= depth && (e.bound == BOUND_EXACT || (e.bound == BOUND_LOWER && s >= beta) || (e.bound == BOUND_UPPER && s <= alpha)) {
                return s;
            }
        }
        // Endgame tables: right after a capture or pawn move (Fathom's WDL needs a fresh
        // 50-move count), a known result ends the node when it settles the window.
        if !root && excluded.is_null() && b.halfmove == 0 && super::syzygy::fits(b) {
            if let Some(wdl) = super::syzygy::probe_wdl(b) {
                let v = super::syzygy::score(wdl, ply);
                if wdl == 0 || (wdl > 0 && v >= beta) || (wdl < 0 && v <= alpha) {
                    return v;
                }
            }
        }

        // Static evaluation, corrected by what the search taught about similar pawns.
        let mut raw = NO_EVAL;
        let eval;
        if in_check {
            eval = NO_EVAL;
            self.stack[ply].eval = NO_EVAL;
        } else if !excluded.is_null() {
            eval = self.stack[ply].eval;
        } else {
            raw = match tte {
                Some(e) if e.eval as i32 != NO_EVAL as i16 as i32 => e.eval as i32,
                _ => self.evaluate(b, ply),
            };
            let static_eval = self.corrected(b, raw);
            self.stack[ply].eval = static_eval;
            let mut ev = static_eval;
            if let (Some(e), Some(s)) = (tte, tt_score) {
                if (e.bound == BOUND_LOWER && s > ev) || (e.bound == BOUND_UPPER && s < ev) {
                    ev = s;
                }
            }
            eval = ev;
        }
        let improving = !in_check && ply >= 2 && {
            let before = if self.stack[ply - 2].eval != NO_EVAL { self.stack[ply - 2].eval } else if ply >= 4 { self.stack[ply - 4].eval } else { NO_EVAL };
            before == NO_EVAL || self.stack[ply].eval > before
        };
        if ply + 1 < MAX_PLY {
            self.killers[ply + 1] = [Move::NULL; 2];
        }
        self.stack[ply + 1].excluded = Move::NULL;
        self.stack[ply + 1].double_ext = self.stack[ply].double_ext;

        if !pv_node && !in_check && excluded.is_null() {
            // Reverse futility: far enough above beta that a shallow search will not fall below.
            if self.sw.rfp && depth <= 8 && eval < MATE_BOUND && eval - 80 * (depth - improving as i32) >= beta {
                return (eval + beta) / 2;
            }
            // Razoring: hopeless near the leaves unless the captures say otherwise.
            if self.sw.razoring && depth <= 3 && eval + 250 * depth < alpha {
                let v = self.qsearch(b, ply, alpha - 1, alpha);
                if v < alpha {
                    return v;
                }
            }
            // Null move: pass; if the opponent still cannot reach beta, cut.
            if self.sw.null_move && depth >= 3 && eval >= beta && ply >= self.nmp_min_ply && ply > 0 && !self.stack[ply - 1].mv.is_null() && b.has_pieces(b.stm) {
                let r = 3 + depth / 3 + ((eval - beta) / 200).min(3);
                self.stack[ply].mv = Move::NULL;
                self.stack[ply].cont = NONE_IDX;
                let nb = b.play_null();
                if self.net.is_some() {
                    self.acc[ply + 1] = self.acc[ply];
                }
                self.keys.push(nb.key);
                let v = -self.search(&nb, depth - r, ply + 1, -beta, -beta + 1, !cut_node);
                self.keys.pop();
                if self.stopped {
                    return 0;
                }
                if v >= beta {
                    let v = if v >= MATE_BOUND { beta } else { v };
                    if depth < 12 || self.nmp_min_ply > 0 {
                        return v;
                    }
                    // Deep: verify without null moves for a while (zugzwang).
                    self.nmp_min_ply = ply + (3 * (depth - r) / 4) as usize;
                    let v2 = self.search(b, depth - r, ply, beta - 1, beta, false);
                    self.nmp_min_ply = 0;
                    if v2 >= beta {
                        return v;
                    }
                }
            }
            // ProbCut: a capture that beats beta by a margin in a shallow search cuts.
            let pbeta = beta + 200 - 50 * improving as i32;
            if self.sw.probcut && depth >= 5 && beta.abs() < MATE_BOUND && !matches!((tte, tt_score), (Some(e), Some(s)) if e.depth as i32 >= depth - 3 && s < pbeta) {
                let mut list = MoveList::default();
                b.generate(&mut list, true);
                let mut scores = [0i32; 256];
                self.score_moves(b, &list, &mut scores, tt_move, ply);
                let pinned = b.pinned(b.stm);
                for i in 0..list.len {
                    let m = Self::pick(&mut list, &mut scores, i);
                    if !b.is_legal(m, pinned) || !b.see_ge(m, pbeta - eval) {
                        continue;
                    }
                    let child = self.play(b, m, ply);
                    self.keys.push(child.key);
                    self.stack[ply].mv = m;
                    self.stack[ply].cont = b.mailbox[m.from()] as usize * 64 + m.to();
                    let mut v = -self.qsearch(&child, ply + 1, -pbeta, -pbeta + 1);
                    if v >= pbeta {
                        v = -self.search(&child, depth - 4, ply + 1, -pbeta, -pbeta + 1, !cut_node);
                    }
                    self.keys.pop();
                    if self.stopped {
                        return 0;
                    }
                    if v >= pbeta {
                        self.sh.tt.store(b.key, m.0, to_tt(v, ply), raw, depth - 3, BOUND_LOWER);
                        return v;
                    }
                }
            }
        }

        // Internal iterative reduction: no remembered move, probably a poorly ordered node.
        if (pv_node || cut_node) && depth >= 4 && tt_move.is_null() {
            depth -= 1;
        }

        let mut list = MoveList::default();
        b.generate(&mut list, false);
        let mut scores = [0i32; 256];
        self.score_moves(b, &list, &mut scores, tt_move, ply);
        let pinned = b.pinned(b.stm);
        let alpha0 = alpha;
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        let mut quiets = [Move::NULL; 64];
        let mut nq = 0;
        let mut caps = [Move::NULL; 32];
        let mut nc = 0;
        let mut skip_quiets = false;
        let killer0 = if ply < MAX_PLY { self.killers[ply][0] } else { Move::NULL };
        let killer1 = if ply < MAX_PLY { self.killers[ply][1] } else { Move::NULL };
        for i in 0..list.len {
            let m = Self::pick(&mut list, &mut scores, i);
            if m == excluded || !b.is_legal(m, pinned) {
                continue;
            }
            let quiet = !m.is_tactical();
            if quiet && skip_quiets {
                continue;
            }
            legal += 1;
            let hist = if quiet { self.quiet_score(b, m, ply) } else { self.capt_score(b, m) };
            if !root && best > -MATE_BOUND && b.has_pieces(b.stm) {
                let lmr_depth = (depth - self.lmr[depth.min(63) as usize][legal.min(63)]).max(0);
                if quiet {
                    if self.sw.lmp && legal >= (3 + depth * depth) as usize / (2 - improving as usize) {
                        skip_quiets = true;
                        continue;
                    }
                    if self.sw.futility && !in_check && lmr_depth <= 8 && eval + 100 + 100 * lmr_depth <= alpha {
                        skip_quiets = true;
                        continue;
                    }
                    if self.sw.hist_prune && lmr_depth <= 3 && hist < -4000 * depth {
                        continue;
                    }
                    if self.sw.see_prune && !b.see_ge(m, -25 * lmr_depth * lmr_depth) {
                        continue;
                    }
                } else if self.sw.see_prune && depth <= 8 && !b.see_ge(m, -100 * depth) {
                    continue;
                }
            }
            // Singular: if every other move falls short of the table's score, this one
            // is the only good move and is searched deeper.
            let mut ext = 0;
            if self.sw.singular && !root && m == tt_move && excluded.is_null() && depth >= 7 && (ply as i32) < 2 * self.root_depth {
                if let (Some(e), Some(ts)) = (tte, tt_score) {
                    if e.depth as i32 >= depth - 3 && e.bound & BOUND_LOWER != 0 && ts.abs() < MATE_BOUND {
                        let sbeta = ts - 2 * depth;
                        self.stack[ply].excluded = m;
                        let v = self.search(b, (depth - 1) / 2, ply, sbeta - 1, sbeta, cut_node);
                        self.stack[ply].excluded = Move::NULL;
                        if self.stopped {
                            return 0;
                        }
                        if v < sbeta {
                            ext = 1;
                            if !pv_node && v < sbeta - 20 && self.stack[ply].double_ext < 6 {
                                ext = 2;
                                self.stack[ply + 1].double_ext = self.stack[ply].double_ext + 1;
                            }
                        } else if sbeta >= beta {
                            return sbeta; // several moves beat beta: multi-cut
                        } else if ts >= beta {
                            ext = -1;
                        }
                    }
                }
            }
            let child = self.play(b, m, ply);
            self.sh.tt.prefetch(child.key);
            if ext == 0 && self.sw.check_ext && child.in_check() && (ply as i32) < 2 * self.root_depth {
                ext = 1;
            }
            self.stack[ply].mv = m;
            self.stack[ply].cont = b.mailbox[m.from()] as usize * 64 + m.to();
            self.keys.push(child.key);
            let new_depth = depth - 1 + ext;
            let mut v;
            if legal == 1 {
                v = -self.search(&child, new_depth, ply + 1, -beta, -alpha, !pv_node && !cut_node);
            } else {
                let mut r = 0;
                if self.sw.lmr && depth >= 3 && legal > 1 + 2 * root as usize && (quiet || hist < 0) {
                    r = self.lmr[depth.min(63) as usize][legal.min(63)];
                    r += !pv_node as i32 + cut_node as i32;
                    r -= improving as i32;
                    r -= (m == killer0 || m == killer1) as i32;
                    r -= child.in_check() as i32;
                    r -= hist / 8000;
                    r = r.clamp(0, (new_depth - 1).max(0));
                }
                v = -self.search(&child, new_depth - r, ply + 1, -alpha - 1, -alpha, true);
                if v > alpha && r > 0 {
                    v = -self.search(&child, new_depth, ply + 1, -alpha - 1, -alpha, !cut_node);
                }
                if pv_node && v > alpha && v < beta {
                    v = -self.search(&child, new_depth, ply + 1, -beta, -alpha, false);
                }
            }
            self.keys.pop();
            if self.stopped {
                return 0;
            }
            if root {
                self.root_scores.push((m, v));
            }
            if v > best {
                best = v;
                if v > alpha {
                    best_move = m;
                    if pv_node {
                        self.pv[ply][ply] = m;
                        for k in ply + 1..self.pv_len[ply + 1] {
                            self.pv[ply][k] = self.pv[ply + 1][k];
                        }
                        self.pv_len[ply] = self.pv_len[ply + 1].max(ply + 1);
                    }
                    if v >= beta {
                        // The refutation: reward it, punish the moves tried before it.
                        let bonus = (16 * depth * depth + 32 * depth).min(1600);
                        if quiet {
                            if ply < MAX_PLY && self.killers[ply][0] != m {
                                self.killers[ply][1] = self.killers[ply][0];
                                self.killers[ply][0] = m;
                            }
                            self.update_quiet(b, m, ply, bonus);
                            for &q in &quiets[..nq] {
                                self.update_quiet(b, q, ply, -bonus);
                            }
                            if ply > 0 && self.stack[ply - 1].cont != NONE_IDX {
                                let c = self.stack[ply - 1].cont;
                                self.counter[c / 64][c % 64] = m;
                            }
                        } else {
                            self.update_capture(b, m, bonus);
                        }
                        for &c in &caps[..nc] {
                            self.update_capture(b, c, -bonus);
                        }
                        break;
                    }
                    alpha = v;
                }
            }
            if m != best_move {
                if quiet && nq < 64 {
                    quiets[nq] = m;
                    nq += 1;
                } else if !quiet && nc < 32 {
                    caps[nc] = m;
                    nc += 1;
                }
            }
        }
        if legal == 0 {
            return if !excluded.is_null() {
                alpha
            } else if in_check {
                -MATE + ply as i32
            } else {
                self.draw_score(b)
            };
        }
        if best == -INF {
            return alpha0;
        }
        let bound = if best >= beta {
            BOUND_LOWER
        } else if pv_node && !best_move.is_null() {
            BOUND_EXACT
        } else {
            BOUND_UPPER
        };
        if excluded.is_null() {
            // Correction: how far the static evaluation was from what the search found.
            let quiet_best = best_move.is_null() || !best_move.is_tactical();
            if self.sw.correction && !in_check && raw != NO_EVAL && quiet_best && !(bound == BOUND_LOWER && best <= self.stack[ply].eval) && !(bound == BOUND_UPPER && best >= self.stack[ply].eval) {
                let diff = (best - self.stack[ply].eval).clamp(-400, 400) * CORR_GRAIN;
                let w = (depth + 1).min(16);
                let c = &mut self.corr[b.stm][Self::corr_index(b)];
                *c = ((*c * (256 - w) + diff * w) / 256).clamp(-300 * CORR_GRAIN, 300 * CORR_GRAIN);
            }
            self.sh.tt.store(b.key, best_move.0, to_tt(best, ply), raw, depth, bound);
        }
        best
    }

    /// Iterative deepening from `root`; `history` holds the game's earlier position keys.
    pub fn iterate(&mut self, root: &Board, history: &[u64], limits: Limits, start: Instant, on_iter: &mut dyn FnMut(&Iteration)) -> Report {
        self.limits = limits;
        self.start = start;
        self.nodes = 0;
        self.stopped = false;
        self.nmp_min_ply = 0;
        self.keys.clear();
        self.keys.extend_from_slice(history);
        self.keys.push(root.key);
        self.stack = [Frame::default(); MAX_PLY + 4];
        self.root_stm = root.stm;
        if let Some(n) = &self.net {
            self.acc[0] = n.refresh(root);
        }
        let mut rep = Report::default();
        let legal = root.legal_moves();
        if legal.is_empty() {
            return rep;
        }
        rep.best = legal[0];
        let mut score = 0;
        let mut stable = 0;
        let mut prev_best = Move::NULL;
        let max_depth = limits.depth.min(MAX_PLY as i32 - 1);
        // Helpers start at different depths so the threads spread over the tree.
        let first = 1 + (self.id % 2) as i32;
        for depth in first..=max_depth {
            self.seldepth = 0;
            self.root_depth = depth;
            self.root_scores.clear();
            let mut delta = 18;
            let (mut alpha, mut beta) = if depth >= 4 { ((score - delta).max(-INF), (score + delta).min(INF)) } else { (-INF, INF) };
            let mut v;
            loop {
                v = self.search(root, depth, 0, alpha, beta, false);
                if self.stopped {
                    break;
                }
                if v <= alpha {
                    beta = (alpha + beta) / 2;
                    alpha = (v - delta).max(-INF);
                } else if v >= beta {
                    beta = (v + delta).min(INF);
                } else {
                    break;
                }
                delta += delta / 2;
            }
            // A stopped iteration still counts if it changed the best move.
            if self.stopped && (depth == first || self.pv_len[0] == 0 || self.pv[0][0] == rep.best) {
                break;
            }
            if self.pv_len[0] > 0 {
                rep.pv = self.pv[0][..self.pv_len[0]].to_vec();
                rep.best = rep.pv[0];
            }
            if !self.stopped {
                score = v;
            }
            rep.score = score;
            rep.depth = depth;
            let mut top = self.root_scores.clone();
            top.sort_by_key(|&(_, s)| -s);
            top.dedup_by_key(|x| x.0);
            let it = Iteration { depth, seldepth: self.seldepth as i32, score, nodes: self.nodes, ms: start.elapsed().as_millis() as u64, pv: rep.pv.clone(), top };
            if self.id == 0 {
                on_iter(&it);
            }
            rep.iters.push(it);
            if self.stopped {
                break;
            }
            if self.id == 0 {
                stable = if rep.best == prev_best { (stable + 1).min(4) } else { 0 };
                prev_best = rep.best;
                // Stop early when the move has been stable, later when it keeps changing.
                let factor = [2.2, 1.4, 1.0, 0.8, 0.65][stable];
                let elapsed = start.elapsed().as_millis() as f64;
                if elapsed >= limits.soft_ms as f64 * factor || self.nodes >= limits.nodes {
                    break;
                }
            }
        }
        rep.ponder = rep.pv.get(1).copied().unwrap_or(Move::NULL);
        rep.nodes = self.nodes;
        rep.ms = start.elapsed().as_millis() as u64;
        rep
    }
}

/// The engine: shared table plus one searcher per thread (kept between moves, so
/// their histories carry over within a game).
pub struct ForgeMax {
    pub sh: Arc<Shared>,
    pub workers: Vec<Box<Searcher>>,
    pub w: Arc<Weights>,
}

impl ForgeMax {
    pub fn new(hash_mb: usize, threads: usize) -> ForgeMax {
        let sh = Arc::new(Shared { tt: Tt::new(hash_mb), stop: AtomicBool::new(false), nodes: AtomicU64::new(0) });
        let w = Arc::new(eval::initial());
        let workers = (0..threads.max(1)).map(|i| Searcher::new(sh.clone(), w.clone(), i)).collect();
        let mut e = ForgeMax { sh, workers, w };
        // The built-in net when the program has one; the hand-written evaluation otherwise.
        e.set_net(nnue::embedded());
        e
    }

    pub fn set_threads(&mut self, n: usize) {
        let n = n.clamp(1, 256);
        while self.workers.len() < n {
            let id = self.workers.len();
            let mut s = Searcher::new(self.sh.clone(), self.w.clone(), id);
            // A new helper plays by the same settings as the others.
            let first = &self.workers[0];
            (s.net, s.contempt, s.sw, s.ext_stop) = (first.net.clone(), first.contempt, first.sw, first.ext_stop.clone());
            self.workers.push(s);
        }
        self.workers.truncate(n);
    }

    pub fn set_hash(&mut self, mb: usize) {
        if mb != self.sh.tt.mb() {
            let tt = Tt::new(mb);
            let sh = Arc::new(Shared { tt, stop: AtomicBool::new(false), nodes: AtomicU64::new(0) });
            self.sh = sh.clone();
            for w in &mut self.workers {
                w.sh = sh.clone();
            }
        }
    }

    /// Evaluate with this net (None = the hand-written evaluation).
    pub fn set_net(&mut self, net: Option<Arc<nnue::Net>>) {
        for w in &mut self.workers {
            w.net = net.clone();
        }
    }

    /// Also stop when this flag is raised.
    pub fn set_stop(&mut self, f: Option<Arc<AtomicBool>>) {
        for w in &mut self.workers {
            w.ext_stop = f.clone();
        }
    }

    pub fn set_contempt(&mut self, cp: i32) {
        for w in &mut self.workers {
            w.contempt = cp;
        }
    }

    pub fn set_switches(&mut self, sw: Switches) {
        for w in &mut self.workers {
            w.sw = sw;
        }
    }

    pub fn new_game(&mut self) {
        self.sh.tt.clear();
        for w in &mut self.workers {
            w.clear();
        }
    }

    pub fn stop_flag(&self) -> &AtomicBool {
        &self.sh.stop
    }

    /// Search `root` (reached through `history`) until the limits; `on_iter` sees
    /// every finished iteration of the main thread.
    pub fn go(&mut self, root: &Board, history: &[u64], limits: Limits, on_iter: &mut (dyn FnMut(&Iteration) + Send)) -> Report {
        self.sh.stop.store(false, Ordering::Relaxed);
        self.sh.tt.new_search();
        let start = Instant::now();
        // In the endgame tables: play their move (keeps the result, converts under the 50-move rule).
        if let Some((m, wdl)) = super::syzygy::probe_root(root) {
            let score = super::syzygy::score(wdl, 0);
            let it = Iteration { depth: 1, seldepth: 1, score, nodes: 1, ms: start.elapsed().as_millis() as u64, pv: vec![m], top: vec![(m, score)] };
            on_iter(&it);
            return Report { best: m, ponder: Move::NULL, score, depth: 1, nodes: 1, ms: it.ms, pv: vec![m], iters: vec![it] };
        }
        let (main, helpers) = self.workers.split_first_mut().expect("one searcher");
        let sh = self.sh.clone();
        let mut rep = std::thread::scope(|s| {
            let mut handles = vec![];
            for h in helpers.iter_mut() {
                let b = *root;
                handles.push(std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, move || {
                    h.iterate(&b, history, limits, start, &mut |_| {});
                }));
            }
            let b = *root;
            let rep = std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn_scoped(s, move || {
                    let r = main.iterate(&b, history, limits, start, on_iter);
                    sh.stop.store(true, Ordering::Relaxed);
                    r
                })
                .expect("search thread")
                .join()
                .unwrap_or_default();
            for h in handles.into_iter().flatten() {
                let _ = h.join();
            }
            rep
        });
        rep.nodes = self.workers.iter().map(|w| w.nodes).sum();
        rep
    }
}
