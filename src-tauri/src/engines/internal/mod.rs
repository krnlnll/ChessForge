//! ORIGINAL internal engine, written from scratch for ChessForge.
//! Negamax alpha-beta + iterative deepening + a shared Zobrist transposition table
//! + PVS + aspiration windows + late-move reductions + null-move and futility
//! pruning + quiescence + MVV-LVA/killer/history ordering + optional extra threads
//! (Lazy SMP). Every part can be switched off in the Engine Lab (`tune`). It reads
//! the data-driven rules, so it also plays custom pieces and boards.
pub mod eval;

pub mod brain;
pub mod net;
pub mod tree;
pub mod tune;
use crate::core::descriptor::{Role, RoyalRule};
use crate::core::rules::*;
use eval::{evaluate, EvalParams, EvalTables};
use std::sync::atomic::{AtomicBool, Ordering};
use std::cell::Cell;
use std::sync::Arc;
use std::time::Instant;
pub use tune::{MultiAlgo, SearchFeatures, SearchStats, SharedTt};

pub const INF: i32 = 32_000;
pub const MATE: i32 = 30_000;
const MAX_PLY: usize = 96;
/// Slots per side in the correction-history table.
const CORR: usize = 16_384;
/// Profile slots: move generation, evaluation, transposition table, quiescence (inclusive).
pub const PROF_GEN: usize = 0;
pub const PROF_EVAL: usize = 1;
pub const PROF_TT: usize = 2;
pub const PROF_Q: usize = 3;

#[inline]
fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// History update that saturates (big values move less), kept within +-16384.
#[inline]
fn gravity(v: &mut i16, bonus: i32) {
    let b = bonus.clamp(-4000, 4000);
    let nv = *v as i32 + b - (*v as i32) * b.abs() / 16_384;
    *v = nv.clamp(-16_384, 16_384) as i16;
}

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
    pub stats: SearchStats,
    /// One entry per finished depth: how the engine's mind moved (the Lab's thought flow).
    pub iters: Vec<Iteration>,
    /// Beta cutoffs per destination cell (the Lab's move-ordering heat map).
    pub cut_cells: Vec<u32>,
    /// Nanoseconds in move generation, evaluation, the table and quiescence (profiled runs only).
    pub profile: Option<[u64; 4]>,
}

/// A finished iteration of the search.
#[derive(Debug, Clone, Default)]
pub struct Iteration {
    pub depth: u32,
    pub nodes: u64,
    pub millis: u64,
    /// The three best moves at this depth with their scores (the first is the choice).
    pub top: Vec<(Move, i32)>,
    /// The expected line at this depth (the Lab replays it on a board).
    pub pv: Vec<Move>,
    /// The first move's score fell outside the aspiration window and was searched again.
    pub aspiration_fail: bool,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct TtEntry {
    pub key: u64,
    pub mv: Move,
    pub score: i32,
    pub depth: i8,
    pub flag: u8,
}
pub const EXACT: u8 = 1;
pub const LOWER: u8 = 2;
pub const UPPER: u8 = 3;

pub struct InternalEngine {
    rules: Arc<Rules>,
    tables: Arc<EvalTables>,
    pub params: EvalParams,
    /// +- centipawns of deterministic eval noise (lower ELO).
    pub noise: i32,
    seed: u64,
    tt: Arc<SharedTt>,
    features: SearchFeatures,
    /// Null-move pruning is sound here (two teams, checkmate rules, no duck/cards/antichess/atomic).
    null_ok: bool,
    pub stats: SearchStats,
    killers: [[Move; 2]; MAX_PLY],
    history: Vec<i32>,
    path: Vec<u64>,
    nodes: u64,
    start: Instant,
    limits: Limits,
    /// Stop starting new iterations after this many ms (smart time may move it).
    soft_ms: u64,
    stopped: bool,
    ignore_stop: bool,
    stop: Option<Arc<AtomicBool>>,
    move_bufs: Vec<Vec<Move>>,
    /// Quiet moves already searched at each ply (for the history malus).
    tried_bufs: Vec<Vec<Move>>,
    /// Brain map recorder (None = nobody watching: no extra work).
    pub brain: Option<brain::Tracer>,
    /// Forge Net blended into the evaluation (plain chess only), with its kind map.
    net: Option<(Arc<net::Net>, Vec<u8>)>,
    feats: std::cell::RefCell<Vec<u16>>,
    /// Countermove per previous move ((from or drop) x to).
    counter: Vec<Move>,
    /// Continuation history: (previous piece, its cell) x (piece, target cell); empty
    /// on boards too large for it.
    cont: Vec<i16>,
    cont_dim: usize,
    /// Correction history, x256 centipawns, per side and pawn structure.
    corr: Vec<i32>,
    /// The move that led to each ply, and the move a singular search leaves out.
    stack: [Move; MAX_PLY + 1],
    excluded: [Move; MAX_PLY + 1],
    cut_cells: Vec<u32>,
    /// Tree explorer recorder, and whether this iteration is being recorded.
    pub tree: Option<tree::Recorder>,
    tree_on: bool,
    /// Record only from this depth on (the Lab records the last iteration).
    pub tree_depth: u32,
    pending: tree::Pending,
    cause: u8,
    /// Time profile (Lab only): nanoseconds per `PROF_*` slot.
    prof: Option<Box<[Cell<u64>; 4]>>,
    /// Static exchange evaluation is meaningful here (two sides, plain captures).
    see_ok: bool,
    /// Capture history: (moving kind x target cell) x captured kind.
    capt_hist: Vec<i16>,
    /// Late move reductions by [depth][move number], x1 plies.
    lmr_table: Box<[[u8; 64]; 64]>,
    lmr_div: i32,
    /// Evaluation cache: (position key ^ stamp, score); the stamp changes with the weights.
    eval_cache: std::cell::RefCell<Vec<(u64, i32)>>,
    stamp: u64,
    cache_hits: Cell<u64>,
    pawn_cache: eval::PawnCache,
    /// No null move before this ply (set while a null move is being verified).
    nmp_min_ply: usize,
}

fn lmr_table(div: i32) -> Box<[[u8; 64]; 64]> {
    let mut t = Box::new([[0u8; 64]; 64]);
    for (d, row) in t.iter_mut().enumerate().skip(1) {
        for (n, v) in row.iter_mut().enumerate().skip(1) {
            *v = (0.75 + (d as f64).ln() * (n as f64).ln() * 100.0 / div as f64).clamp(0.0, 40.0) as u8;
        }
    }
    t
}

impl InternalEngine {
    pub fn new(rules: Arc<Rules>) -> InternalEngine {
        Self::with_features(rules, tune::current())
    }

    pub fn with_features(rules: Arc<Rules>, features: SearchFeatures) -> InternalEngine {
        let features = features.sanitized();
        let tables = Arc::new(EvalTables::new(&rules));
        let tt = Arc::new(SharedTt::new(features.hash_mb));
        Self::build(rules, tables, tt, features)
    }

    fn build(rules: Arc<Rules>, tables: Arc<EvalTables>, tt: Arc<SharedTt>, features: SearchFeatures) -> InternalEngine {
        let nc = rules.n_cells();
        let b = &rules.board;
        let null_ok = rules.n_teams() == 2 && b.royal_rule == RoyalRule::Checkmate && !b.duck && !b.cards && !b.antichess && !b.atomic;
        InternalEngine {
            tables,
            params: EvalParams::default(),
            noise: 0,
            seed: 0x1234_5678,
            tt,
            features,
            null_ok,
            stats: SearchStats::default(),
            killers: [[Move::NULL; 2]; MAX_PLY],
            // One extra "from" row for drops.
            history: vec![0; (nc + 1) * nc],
            path: Vec::with_capacity(1024),
            nodes: 0,
            start: Instant::now(),
            limits: Limits::default(),
            soft_ms: u64::MAX,
            stopped: false,
            ignore_stop: false,
            stop: None,
            move_bufs: (0..MAX_PLY + 1).map(|_| Vec::with_capacity(96)).collect(),
            tried_bufs: (0..MAX_PLY + 1).map(|_| Vec::with_capacity(32)).collect(),
            brain: None,
            net: None,
            feats: std::cell::RefCell::new(Vec::with_capacity(32)),
            counter: vec![Move::NULL; (nc + 1) * nc],
            cont: if rules.kinds.len() * nc <= 1024 { vec![0; (rules.kinds.len() * nc).pow(2)] } else { vec![] },
            cont_dim: if rules.kinds.len() * nc <= 1024 { rules.kinds.len() * nc } else { 0 },
            corr: vec![0; 2 * CORR],
            stack: [Move::NULL; MAX_PLY + 1],
            excluded: [Move::NULL; MAX_PLY + 1],
            cut_cells: vec![0; nc],
            tree: None,
            tree_on: false,
            tree_depth: u32::MAX,
            pending: tree::Pending::default(),
            cause: 0,
            prof: None,
            see_ok: rules.n_teams() == 2 && !b.duck && !b.atomic && !b.antichess && !b.cards,
            capt_hist: vec![0; rules.kinds.len() * nc * rules.kinds.len()],
            lmr_table: lmr_table(features.margins.lmr_div),
            lmr_div: features.margins.lmr_div,
            eval_cache: std::cell::RefCell::new(if features.eval_cache { vec![(0, 0); 1 << 16] } else { vec![] }),
            stamp: 0,
            cache_hits: Cell::new(0),
            pawn_cache: eval::PawnCache::default(),
            nmp_min_ply: 0,
            rules,
        }
    }

    /// Measure where the time goes in the next searches (slows them down a little).
    pub fn set_profile(&mut self, on: bool) {
        self.prof = if on { Some(Box::new([Cell::new(0), Cell::new(0), Cell::new(0), Cell::new(0)])) } else { None };
    }

    /// Switch features (a new table only when its size changes).
    pub fn configure(&mut self, f: SearchFeatures) {
        let f = f.sanitized();
        if f.hash_mb != self.tt.mb {
            self.tt = Arc::new(SharedTt::new(f.hash_mb));
        }
        if f.margins.lmr_div != self.lmr_div {
            self.lmr_table = lmr_table(f.margins.lmr_div);
            self.lmr_div = f.margins.lmr_div;
        }
        let want = if f.eval_cache { 1 << 16 } else { 0 };
        if self.eval_cache.borrow().len() != want {
            *self.eval_cache.borrow_mut() = vec![(0, 0); want];
        }
        self.features = f;
    }

    pub fn features(&self) -> SearchFeatures {
        self.features
    }

    pub fn tt_fill_permille(&self) -> u32 {
        self.tt.fill_permille()
    }

    /// A helper thread's engine: same rules, weights and table, its own heuristics.
    fn helper(&self, k: u64) -> InternalEngine {
        let mut h = Self::build(self.rules.clone(), self.tables.clone(), self.tt.clone(), self.features);
        h.params = self.params;
        h.net = self.net.clone();
        h.seed = self.seed ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h
    }

    pub fn rules(&self) -> &Arc<Rules> {
        &self.rules
    }

    pub fn set_seed(&mut self, s: u64) {
        self.seed = s | 1;
    }

    pub fn clear(&mut self) {
        self.tt.clear();
        self.history.iter_mut().for_each(|h| *h = 0);
        self.cont.iter_mut().for_each(|h| *h = 0);
        self.corr.iter_mut().for_each(|h| *h = 0);
        self.capt_hist.iter_mut().for_each(|h| *h = 0);
        self.counter.iter_mut().for_each(|m| *m = Move::NULL);
        self.eval_cache.borrow_mut().iter_mut().for_each(|e| *e = (0, 0));
        self.pawn_cache.clear();
    }

    /// The transposition table's contents (the Lab's table inspector).
    pub fn tt_census(&self) -> tune::TtCensus {
        self.tt.census()
    }

    /// Use a trained Forge Net (None = classical evaluation only). Ignored on
    /// boards other than plain 8x8 chess.
    pub fn set_net(&mut self, n: Option<Arc<net::Net>>) {
        self.net = n.and_then(|n| net::kind_map(&self.rules).map(|m| (n, m)));
    }

    /// Static eval for the side to move.
    pub fn static_eval(&self, pos: &Position) -> i32 {
        self.timed(PROF_EVAL, |s| s.eval_uncached(pos))
    }

    /// Static eval inside a search (through the cache when it is on).
    fn search_eval(&self, pos: &Position) -> i32 {
        self.timed(PROF_EVAL, |s| s.static_eval_now(pos))
    }

    fn static_eval_now(&self, pos: &Position) -> i32 {
        let cache = self.eval_cache.borrow().len();
        if cache > 0 {
            let key = pos.hash ^ self.stamp;
            let slot = (key as usize) & (cache - 1);
            let e = self.eval_cache.borrow()[slot];
            if e.0 == key {
                self.cache_hits.set(self.cache_hits.get() + 1);
                return e.1;
            }
            let v = self.eval_uncached(pos);
            self.eval_cache.borrow_mut()[slot] = (key, v);
            return v;
        }
        self.eval_uncached(pos)
    }

    fn eval_uncached(&self, pos: &Position) -> i32 {
        let pc = if self.features.eval_cache { Some(&self.pawn_cache) } else { None };
        let mut v = eval::evaluate_with(&self.rules, &self.tables, &self.params, pos, pos.side as usize, pc);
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

    /// Index of a piece kind on a cell in the continuation table.
    #[inline]
    fn cont_idx(&self, kind: usize, cell: usize) -> usize {
        kind * self.rules.n_cells() + cell
    }

    /// Continuation-history row of the move that led to `pos` (None when off or unknown).
    fn cont_row(&self, pos: &Position, ply: usize) -> Option<usize> {
        if !self.features.cont_history || self.cont_dim == 0 || ply == 0 || ply > MAX_PLY {
            return None;
        }
        let prev = self.stack[ply];
        if prev.is_null() || prev.flags & M_DUCK != 0 {
            return None;
        }
        let p = pos.cells[prev.to as usize];
        if p.is_empty() {
            return None;
        }
        Some(self.cont_idx(p.k(), prev.to as usize) * self.cont_dim)
    }

    /// Column of a quiet move in the continuation table (drops and duck moves have none).
    fn cont_col(&self, pos: &Position, m: Move) -> Option<usize> {
        if m.flags & (M_DROP | M_DUCK) != 0 {
            return None;
        }
        let p = pos.cells[m.from as usize];
        if p.is_empty() {
            return None;
        }
        Some(self.cont_idx(p.k(), m.to as usize))
    }

    /// Countermove slot of the move that led to `pos`.
    fn counter_slot(&self, ply: usize) -> Option<usize> {
        if !self.features.countermove || ply == 0 || ply > MAX_PLY {
            return None;
        }
        let prev = self.stack[ply];
        if prev.is_null() || prev.flags & M_DUCK != 0 {
            return None;
        }
        let nc = self.rules.n_cells();
        Some(hist_from(prev, nc) * nc + prev.to as usize)
    }

    fn order(&self, pos: &Position, moves: &mut [Move], tt_move: Move, ply: usize) {
        let r = &*self.rules;
        let nc = r.n_cells();
        let mut keyed: [(i32, Move); 256] = [(0, Move::NULL); 256];
        let n = moves.len().min(256);
        let (row, counter) = if ply < MAX_PLY { (self.cont_row(pos, ply), self.counter_slot(ply).map(|s| self.counter[s])) } else { (None, None) };
        for (i, m) in moves.iter().enumerate().take(n) {
            let mut s = 0;
            if *m == tt_move {
                s = 2_000_000;
            } else if m.is_capture() {
                let victim = if m.flags & M_EP != 0 { 100 } else { r.kinds[pos.cells[m.to as usize].k()].value.max(50) };
                let attacker = r.kinds[pos.cells[m.from as usize].k()].value.max(1);
                let hist = self.capt_idx(pos, *m).map_or(0, |i| self.capt_hist[i] as i32 / 16);
                // Captures that lose material in the exchange go after the quiet moves.
                let bad = self.features.see && ply < MAX_PLY && victim < attacker && !self.see_ge(pos, *m, 0);
                s = if bad { -800_000 } else { 1_000_000 } + victim * 10 - attacker / 10 + hist;
            } else if m.promo != 0 {
                s = 900_000 + r.kinds[m.promo as usize - 1].value;
            } else if ply < MAX_PLY && self.killers[ply][0] == *m {
                s = 800_000;
            } else if ply < MAX_PLY && self.killers[ply][1] == *m {
                s = 790_000;
            } else if counter == Some(*m) {
                s = 780_000;
            } else {
                s += self.history[hist_from(*m, nc) * nc + m.to as usize];
                if let (Some(row), Some(col)) = (row, self.cont_col(pos, *m)) {
                    s += self.cont[row + col] as i32 * 4;
                }
                s = s.clamp(-700_000, 700_000);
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

    /// Does the side to move have something besides pawns and royals (null-move zugzwang guard)?
    fn has_pieces(&self, pos: &Position) -> bool {
        let r = &*self.rules;
        (0..r.n_cells()).any(|c| {
            let p = pos.cells[c];
            !p.is_empty() && p.team == pos.side && !r.kinds[p.k()].desc.royal && r.kinds[p.k()].desc.role != Role::Pawn
        })
    }

    /// The side to move has at most one piece besides pawns and royals (zugzwang risk).
    fn few_pieces(&self, pos: &Position) -> bool {
        let r = &*self.rules;
        (0..r.n_cells())
            .filter(|&c| {
                let p = pos.cells[c];
                !p.is_empty() && p.team == pos.side && !r.kinds[p.k()].desc.royal && r.kinds[p.k()].desc.role != Role::Pawn
            })
            .take(2)
            .count()
            <= 1
    }

    /// Slot of this position's pawn structure (and side to move) in the correction table.
    fn corr_slot(&self, pos: &Position) -> usize {
        let r = &*self.rules;
        let mut h: u64 = 0;
        for c in 0..r.n_cells() {
            let p = pos.cells[c];
            if !p.is_empty() && r.kinds[p.k()].desc.role == Role::Pawn {
                h ^= mix((c as u64) << 3 | p.team as u64);
            }
        }
        (pos.side as usize & 1) * CORR + (h >> 40) as usize % CORR
    }

    /// The piece a quiet move put on `to` is attacked and nobody defends it.
    fn hangs(&self, child: &Position, to: usize, me: usize) -> bool {
        let r = &*self.rules;
        let p = child.cells[to];
        if p.is_empty() || p.team as usize != me || r.kinds[p.k()].desc.royal || r.kinds[p.k()].value < 300 {
            return false;
        }
        r.attacked_by_enemy(child, to, me) && !r.attacked_by(child, to, me)
    }

    /// Static exchange evaluation: the material `m` wins (negative: loses) once both
    /// sides have recaptured on its target square with their cheapest piece, each side
    /// free to stop when going on would cost it. Pins are ignored, as usual.
    pub fn see(&self, pos: &Position, m: Move) -> i32 {
        let r = &*self.rules;
        if !self.see_ok || m.flags & (M_DROP | M_DUCK) != 0 {
            return 0;
        }
        let (from, to) = (m.from as usize, m.to as usize);
        let mover = pos.cells[from];
        if mover.is_empty() {
            return 0;
        }
        let val = |p: Piece| if p.is_empty() || r.kinds[p.k()].desc.royal { 0 } else { r.kinds[p.k()].value };
        let mut p = *pos;
        let mut gain = [0i32; 32];
        // A king that could be taken back stands to lose everything.
        let mut on_sq = if r.kinds[mover.k()].desc.royal { 20_000 } else { val(mover) };
        if m.flags & M_EP != 0 {
            let f = r.teams[mover.team as usize].fwd;
            let (x, y) = r.xy(to);
            if let Some(c) = r.cell(x - f.0, y - f.1) {
                gain[0] = val(p.cells[c]);
                p.cells[c] = Piece::EMPTY;
            }
        } else {
            gain[0] = val(pos.cells[to]);
        }
        p.cells[to] = mover;
        if m.promo != 0 {
            let pv = r.kinds[m.promo as usize - 1].value;
            gain[0] += pv - on_sq;
            on_sq = pv;
            p.cells[to].kind = m.promo;
        }
        p.cells[from] = Piece::EMPTY;
        let mut side = 1 - (mover.team as usize & 1);
        let mut d = 0;
        while d + 1 < gain.len() {
            let Some((c, v)) = r.least_attacker(&p, to, side) else { break };
            let royal = v >= 100_000;
            // A king may only take last: not into a square the other side still guards.
            if royal && r.least_attacker(&p, to, 1 - side).is_some() {
                break;
            }
            d += 1;
            gain[d] = on_sq - gain[d - 1];
            if (-gain[d - 1]).max(gain[d]) < 0 {
                break;
            }
            on_sq = if royal { 0 } else { v };
            p.cells[to] = p.cells[c];
            p.cells[c] = Piece::EMPTY;
            side = 1 - side;
        }
        while d > 0 {
            gain[d - 1] = -(-gain[d - 1]).max(gain[d]);
            d -= 1;
        }
        gain[0]
    }

    /// Does `m` win at least `t` in the exchange? (Cheap when the victim is worth more.)
    fn see_ge(&self, pos: &Position, m: Move, t: i32) -> bool {
        if !self.see_ok {
            return true;
        }
        let r = &*self.rules;
        if t <= 0 && m.is_capture() && m.flags & M_EP == 0 && m.promo == 0 {
            let (a, v) = (pos.cells[m.from as usize], pos.cells[m.to as usize]);
            if !a.is_empty() && !v.is_empty() && !r.kinds[a.k()].desc.royal && r.kinds[v.k()].value >= r.kinds[a.k()].value {
                return true;
            }
        }
        self.see(pos, m) >= t
    }

    /// Slot of a capture in the capture history (None for drops and empty targets).
    #[inline]
    fn capt_idx(&self, pos: &Position, m: Move) -> Option<usize> {
        if !self.features.capture_history || m.flags & (M_DROP | M_DUCK) != 0 {
            return None;
        }
        let (a, v) = (pos.cells[m.from as usize], pos.cells[m.to as usize]);
        if a.is_empty() {
            return None;
        }
        let nk = self.rules.kinds.len();
        let victim = if v.is_empty() { 0 } else { v.k() };
        Some((a.k() * self.rules.n_cells() + m.to as usize) * nk + victim)
    }

    /// Score of `child` for the side that moved into it (an extra move keeps the same side).
    #[inline]
    fn child_score(&mut self, child: &Position, me: u8, depth: i32, ply: usize, alpha: i32, beta: i32) -> i32 {
        if child.side == me {
            self.negamax(child, depth, ply, alpha, beta)
        } else {
            -self.negamax(child, depth, ply, -beta, -alpha)
        }
    }

    /// Note what the next child search is (for the tree explorer).
    #[inline]
    fn note(&mut self, reduced: i32, extended: i32, research: bool, order: usize) {
        if self.tree_on {
            self.pending = tree::Pending { reduced: reduced as i8, extended: extended as i8, research, order: order.min(u16::MAX as usize) as u16 };
        }
    }

    fn negamax(&mut self, pos: &Position, depth: i32, ply: usize, alpha: i32, beta: i32) -> i32 {
        if !self.tree_on {
            return self.node(pos, depth, ply, alpha, beta);
        }
        let p = std::mem::take(&mut self.pending);
        let mv = if ply <= MAX_PLY { self.stack[ply] } else { Move::NULL };
        if let Some(t) = self.tree.as_mut() {
            t.enter(mv, depth, alpha, beta, p);
        }
        self.cause = tree::cause::SEARCHED;
        let s = self.node(pos, depth, ply, alpha, beta);
        let why = if self.stopped { tree::cause::STOPPED } else { self.cause };
        if let Some(t) = self.tree.as_mut() {
            t.leave(s, why);
        }
        s
    }

    #[inline]
    fn timed<T>(&self, slot: usize, f: impl FnOnce(&Self) -> T) -> T {
        match &self.prof {
            None => f(self),
            Some(p) => {
                let t = Instant::now();
                let v = f(self);
                p[slot].set(p[slot].get() + t.elapsed().as_nanos() as u64);
                v
            }
        }
    }

    fn node(&mut self, pos: &Position, depth: i32, ply: usize, mut alpha: i32, mut beta: i32) -> i32 {
        use tree::cause as why;
        self.nodes += 1;
        if self.check_stop() {
            return 0;
        }
        if let Some(s) = self.terminal_score(pos, ply) {
            self.cause = why::TERMINAL;
            return s;
        }
        let r = self.rules.clone();
        if ply > 0 && (self.is_repetition(pos) || (r.board.fifty_move_rule && pos.halfmove >= r.fifty_limit()) || r.insufficient_material(pos)) {
            self.cause = why::DRAW;
            return self.draw_score();
        }
        if ply >= MAX_PLY - 1 {
            return self.search_eval(pos);
        }
        // Mate distance pruning: a mate found nearer the root cannot be beaten here.
        if self.features.mate_distance && ply > 0 {
            let (a, b) = (alpha.max(-(MATE - ply as i32)), beta.min(MATE - ply as i32 - 1));
            if a >= b {
                self.stats.mate_distance_cuts += 1;
                self.cause = why::TERMINAL;
                return a;
            }
            alpha = a;
            beta = b;
        }
        let in_check = r.board.royal_rule == RoyalRule::Checkmate && r.in_check(pos, pos.side as usize);
        if depth <= 0 && !in_check {
            let tq = self.prof.as_ref().map(|_| Instant::now());
            let s = self.quiesce(pos, ply, alpha, beta, 0);
            if let (Some(t), Some(p)) = (tq, self.prof.as_ref()) {
                p[PROF_Q].set(p[PROF_Q].get() + t.elapsed().as_nanos() as u64);
            }
            self.cause = why::QUIESCENCE;
            return s;
        }
        let mut depth = depth.max(1);
        let f = self.features;
        let mg = f.margins;
        let pv_node = beta - alpha > 1;
        let excluded = self.excluded[ply];
        let singular_search = !excluded.is_null();

        self.stats.tt_probes += 1;
        let e = self.timed(PROF_TT, |s| s.tt.probe(pos.hash));
        let mut tt_move = Move::NULL;
        if e.flag != 0 {
            self.stats.tt_hits += 1;
            tt_move = e.mv;
            if ply > 0 && !singular_search && e.depth as i32 >= depth {
                let s = from_tt(e.score, ply);
                let cut = match e.flag {
                    EXACT => true,
                    LOWER => s >= beta,
                    UPPER => s <= alpha,
                    _ => false,
                };
                if cut {
                    self.stats.tt_cutoffs += 1;
                    self.cause = why::TT_CUT;
                    return s;
                }
            }
        }

        let quiet_safe = !in_check && ply > 0 && !pv_node && !singular_search && alpha.abs() < MATE - 200 && beta.abs() < MATE - 200;
        // Raw static evaluation, and the same corrected by what similar pawn structures taught.
        let mut raw_ev = None;
        let mut corr_at = 0;
        let static_ev = if quiet_safe && (f.null_move || f.futility || f.reverse_futility || f.correction || f.razoring || f.see) {
            let raw = self.search_eval(pos);
            raw_ev = Some(raw);
            if f.correction {
                corr_at = self.corr_slot(pos);
                raw + self.corr[corr_at] / 256
            } else {
                raw
            }
        } else {
            0
        };

        // Reverse futility: so far above beta that a shallow search would not drop below it.
        if f.reverse_futility && quiet_safe && depth <= 6 && !pos.bonus && !pos.duck_due && static_ev - mg.rfp * depth >= beta && self.has_pieces(pos) {
            self.stats.reverse_futility_cuts += 1;
            self.cause = why::REVERSE_FUTILITY;
            return static_ev;
        }

        // Razoring: hopelessly below alpha near the leaves; if the captures cannot
        // lift it either, give up on this node.
        if f.razoring && quiet_safe && depth <= 3 && !pos.bonus && !pos.duck_due && static_ev + mg.razor * depth < alpha {
            let s = self.quiesce(pos, ply, alpha - 1, alpha, 0);
            if self.stopped {
                return 0;
            }
            if s < alpha {
                self.stats.razor_cuts += 1;
                self.cause = why::RAZORED;
                return s;
            }
        }

        // Null move: let the opponent move twice; if we still beat beta, prune.
        if f.null_move && self.null_ok && quiet_safe && depth >= 3 && ply >= self.nmp_min_ply && !pos.bonus && !pos.duck_due && static_ev >= beta && self.has_pieces(pos) {
            self.stats.null_tries += 1;
            let mut child = *pos;
            let next = r.next_team(pos, pos.side as usize);
            r.force_side(&mut child, next);
            self.path.push(child.hash);
            self.stack[ply + 1] = Move::NULL;
            let reduce = mg.null_base + depth / 6;
            self.note(reduce, 0, false, 0);
            let s = -self.negamax(&child, depth - 1 - reduce, ply + 1, -beta, -beta + 1);
            self.path.pop();
            if self.stopped {
                return 0;
            }
            if s >= beta {
                let s = if s >= MATE - 200 { beta } else { s };
                // In endgames (zugzwang) and at high depth, check with a normal search
                // that has no null move for the next plies.
                if f.null_verify && (depth >= 12 || self.few_pieces(pos)) && self.nmp_min_ply == 0 {
                    self.stats.null_verifications += 1;
                    self.nmp_min_ply = ply + (3 * (depth - reduce) / 4).max(1) as usize;
                    self.note(reduce, 0, true, 0);
                    let v = self.negamax(pos, depth - reduce, ply, beta - 1, beta);
                    self.nmp_min_ply = 0;
                    if self.stopped {
                        return 0;
                    }
                    if v < beta {
                        self.stats.null_refuted += 1;
                    } else {
                        self.stats.null_cutoffs += 1;
                        self.cause = why::NULL_MOVE;
                        return s;
                    }
                } else {
                    self.stats.null_cutoffs += 1;
                    self.cause = why::NULL_MOVE;
                    return s;
                }
            }
        }

        // ProbCut: a capture that beats beta by a margin even in a shallow search cuts here.
        if f.probcut && self.null_ok && quiet_safe && depth >= 5 && !pos.bonus && !pos.duck_due {
            let pbeta = beta + mg.probcut;
            let known_low = e.flag != 0 && e.depth as i32 >= depth - 3 && from_tt(e.score, ply) < pbeta;
            if !known_low {
                let mut caps = std::mem::take(&mut self.move_bufs[ply]);
                caps.clear();
                r.pseudo_moves(pos, &mut caps);
                caps.retain(|m| m.is_capture() && m.flags & M_DROP == 0);
                self.order(pos, &mut caps, tt_move, MAX_PLY);
                let me = pos.side;
                let mut hit = None;
                for &m in caps.iter() {
                    let victim = if m.flags & M_EP != 0 { 100 } else { r.kinds[pos.cells[m.to as usize].k()].value };
                    let attacker = r.kinds[pos.cells[m.from as usize].k()].value;
                    if victim + 50 < attacker {
                        continue;
                    }
                    let mut child = *pos;
                    r.apply(&mut child, m, None);
                    if r.illegal_after(&child, me as usize) || child.side == me {
                        continue;
                    }
                    self.path.push(child.hash);
                    self.stack[ply + 1] = m;
                    let mut s = -self.quiesce(&child, ply + 1, -pbeta, -pbeta + 1, 0);
                    if s >= pbeta && !self.stopped {
                        self.note(0, 0, false, 0);
                        s = -self.negamax(&child, depth - 4, ply + 1, -pbeta, -pbeta + 1);
                    }
                    self.path.pop();
                    if self.stopped {
                        break;
                    }
                    if s >= pbeta {
                        hit = Some((m, s));
                        break;
                    }
                }
                self.move_bufs[ply] = caps;
                if self.stopped {
                    return 0;
                }
                if let Some((m, s)) = hit {
                    self.stats.probcut_cuts += 1;
                    self.store(pos.hash, m, to_tt(s, ply), depth - 3, LOWER);
                    self.cause = why::PROBCUT;
                    return s;
                }
            }
        }

        // Internal iterative reduction: no remembered move means a poorly ordered node.
        if f.iir && tt_move == Move::NULL && depth >= 4 && !in_check && !singular_search {
            self.stats.iir_reductions += 1;
            depth -= 1;
        }

        // Singular extension: if every other move falls well short of the remembered
        // score, the remembered move is the only one and is searched deeper.
        let mut singular_ext = 0;
        if f.singular && ply > 0 && depth >= 8 && !tt_move.is_null() && !singular_search && e.depth as i32 >= depth - 3 && (e.flag == LOWER || e.flag == EXACT) {
            let ts = from_tt(e.score, ply);
            if ts.abs() < MATE - 200 {
                let sbeta = ts - mg.singular * depth;
                self.excluded[ply] = tt_move;
                self.note(0, 0, true, 0);
                let s = self.negamax(pos, (depth - 1) / 2, ply, sbeta - 1, sbeta);
                self.excluded[ply] = Move::NULL;
                if self.stopped {
                    return 0;
                }
                if s < sbeta {
                    self.stats.singular_extensions += 1;
                    singular_ext = 1;
                }
            }
        }

        let mut moves = std::mem::take(&mut self.move_bufs[ply]);
        moves.clear();
        self.timed(PROF_GEN, |_| r.pseudo_moves(pos, &mut moves));
        self.order(pos, &mut moves, tt_move, ply);
        let mut tried = std::mem::take(&mut self.tried_bufs[ply]);
        tried.clear();
        let counter = self.counter_slot(ply).map(|s| self.counter[s]);

        let me = pos.side;
        let alpha0 = alpha;
        let mut best = -INF;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        let mut tried_caps = [Move::NULL; 16];
        let mut n_caps = 0;
        for (idx, &m) in moves.iter().enumerate() {
            if m == excluded {
                continue;
            }
            let mut child = *pos;
            r.apply(&mut child, m, None);
            if r.illegal_after(&child, me as usize) {
                continue;
            }
            self.tt.prefetch(child.hash);
            legal += 1;
            let gives_check = r.board.royal_rule == RoyalRule::Checkmate && r.in_check(&child, child.side as usize);
            let quiet = !m.is_capture() && m.promo == 0;
            // Late move pruning: after enough quiet tries at low depth, the rest are skipped.
            if f.late_move_pruning && quiet_safe && depth <= 3 && quiet && !gives_check && legal > mg.lmp_base + 2 * depth * depth {
                self.stats.late_move_prunes += 1;
                self.prune_note(m, depth - 1, why::LATE_MOVE_PRUNED, idx + 1);
                continue;
            }
            // Futility: near the leaves a quiet move cannot lift a hopeless eval to alpha.
            if f.futility && quiet_safe && depth <= 2 && quiet && !gives_check && legal > 1 && static_ev + mg.futility * depth <= alpha {
                self.stats.futility_prunes += 1;
                self.prune_note(m, depth - 1, why::FUTILITY_PRUNED, idx + 1);
                continue;
            }
            // Hanging moves: at low depth, a quiet move that leaves its piece en prise is skipped.
            if f.hanging_prune && quiet_safe && depth <= 3 && quiet && !gives_check && legal > 1 && m.flags & M_DROP == 0 && self.hangs(&child, m.to as usize, me as usize) {
                self.stats.hanging_prunes += 1;
                self.prune_note(m, depth - 1, why::HANGING_PRUNED, idx + 1);
                continue;
            }
            // SEE: near the leaves, moves that lose material in the exchange are skipped.
            if f.see && quiet_safe && depth <= 8 && legal > 1 && best > -(MATE - 200) && !gives_check && m.flags & M_DROP == 0 {
                let t = if quiet { -20 * depth * depth } else { -100 * depth };
                if !self.see_ge(pos, m, t) {
                    self.stats.see_prunes += 1;
                    self.prune_note(m, depth - 1, why::SEE_PRUNED, idx + 1);
                    continue;
                }
            }
            let bid = match self.brain.as_mut() {
                Some(b) => b.enter(ply, m),
                None => None,
            };
            let mut ext = if f.check_extension && gives_check && ply < 24 { 1 } else { 0 };
            if m == tt_move && singular_ext > 0 && ext == 0 {
                ext = singular_ext;
            }
            if ext == 0 && ply < 32 {
                let prev = self.stack[ply];
                // Recapturing on the square just captured on (main line only).
                let recapture = f.recapture_ext && pv_node && m.is_capture() && !prev.is_null() && prev.is_capture() && prev.to == m.to;
                // A pawn one step from promotion.
                let pc = child.cells[m.to as usize];
                let push = f.pawn7_ext && m.flags & M_DROP == 0 && !pc.is_empty() && r.kinds[pc.k()].desc.role == Role::Pawn && r.promo_rank.get(me as usize).is_some_and(|&pr| r.rank(me as usize, m.to as usize) == pr - 1);
                if recapture || push {
                    ext = 1;
                    self.stats.move_extensions += 1;
                }
            }
            let nd = depth - 1 + ext;
            self.path.push(child.hash);
            self.stack[ply + 1] = m;
            let s = if legal == 1 || child.side == me {
                self.note(0, ext, false, idx + 1);
                self.child_score(&child, me, nd, ply + 1, alpha, beta)
            } else {
                // Late quiet moves are first searched shallower.
                let is_killer = ply < MAX_PLY && (self.killers[ply][0] == m || self.killers[ply][1] == m);
                let mut red = 0;
                if f.lmr && f.lmr_log && depth >= 3 && legal > 3 && quiet && !in_check && !gives_check {
                    // log(depth) x log(move number), less on the main line, for killers
                    // and for moves the continuation history likes.
                    let mut x = self.lmr_table[(depth as usize).min(63)][(legal as usize).min(63)] as i32;
                    x -= pv_node as i32;
                    x -= (is_killer || counter == Some(m)) as i32;
                    let row = self.cont_row(pos, ply);
                    if let (Some(row), Some(col)) = (row, self.cont_col(pos, m)) {
                        x -= self.cont[row + col] as i32 / 6000;
                    }
                    red = x.clamp(0, (nd - 1).max(0));
                } else if f.lmr && depth >= 3 && legal > 3 && quiet && !in_check && !gives_check && !is_killer && counter != Some(m) {
                    red = (1 + (legal > mg.lmr_late) as i32 + (depth >= 8) as i32).min(nd - 1).max(0);
                }
                let (a, b) = if f.pvs { (alpha, alpha + 1) } else { (alpha, beta) };
                let mut s = if red > 0 {
                    self.stats.lmr_reductions += 1;
                    self.note(red, ext, false, idx + 1);
                    let s = self.child_score(&child, me, nd - red, ply + 1, a, b);
                    if s > alpha && !self.stopped {
                        self.stats.lmr_researches += 1;
                        self.note(0, ext, true, idx + 1);
                        self.child_score(&child, me, nd, ply + 1, a, b)
                    } else {
                        s
                    }
                } else {
                    self.note(0, ext, false, idx + 1);
                    self.child_score(&child, me, nd, ply + 1, a, b)
                };
                if f.pvs && s > alpha && s < beta && !self.stopped {
                    self.stats.pvs_researches += 1;
                    self.note(0, ext, true, idx + 1);
                    s = self.child_score(&child, me, nd, ply + 1, alpha, beta);
                }
                s
            };
            self.path.pop();
            if self.stopped {
                self.move_bufs[ply] = moves;
                self.tried_bufs[ply] = tried;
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
                self.stats.beta_cutoffs += 1;
                match legal {
                    1 => self.stats.first_move_cutoffs += 1,
                    2 => self.stats.cut_second += 1,
                    3..=5 => self.stats.cut_third_to_fifth += 1,
                    _ => self.stats.cut_late += 1,
                }
                let is_killer = ply < MAX_PLY && (self.killers[ply][0] == m || self.killers[ply][1] == m);
                if m == tt_move {
                    self.stats.cut_tt += 1;
                } else if !quiet {
                    self.stats.cut_capture += 1;
                } else if is_killer {
                    self.stats.cut_killer += 1;
                } else if counter == Some(m) {
                    self.stats.cut_counter += 1;
                } else {
                    self.stats.cut_quiet += 1;
                }
                if let Some(c) = self.cut_cells.get_mut(m.to as usize) {
                    *c += 1;
                }
                // Capture history: this capture refuted; the captures tried before did not.
                if f.capture_history {
                    let bonus = (depth * depth * 8).min(4000);
                    if m.is_capture() {
                        if let Some(i) = self.capt_idx(pos, m) {
                            gravity(&mut self.capt_hist[i], bonus);
                        }
                    }
                    for &q in &tried_caps[..n_caps] {
                        if let Some(i) = self.capt_idx(pos, q) {
                            gravity(&mut self.capt_hist[i], -bonus);
                        }
                    }
                }
                if !m.is_capture() && ply < MAX_PLY {
                    self.killers[ply][1] = self.killers[ply][0];
                    self.killers[ply][0] = m;
                    let nc = r.n_cells();
                    let h = &mut self.history[hist_from(m, nc) * nc + m.to as usize];
                    *h += depth * depth;
                    if let Some(slot) = self.counter_slot(ply) {
                        self.counter[slot] = m;
                    }
                    let row = self.cont_row(pos, ply);
                    let bonus = (depth * depth * 8).min(4000);
                    if let (Some(row), Some(col)) = (row, self.cont_col(pos, m)) {
                        gravity(&mut self.cont[row + col], bonus);
                    }
                    if f.history_malus {
                        for &q in &tried {
                            let h = &mut self.history[hist_from(q, nc) * nc + q.to as usize];
                            *h = (*h - depth * depth).max(-700_000);
                            if let (Some(row), Some(col)) = (row, self.cont_col(pos, q)) {
                                gravity(&mut self.cont[row + col], -bonus);
                            }
                        }
                    }
                }
                break;
            }
            if quiet && f.history_malus && tried.len() < 64 {
                tried.push(m);
            }
            if m.is_capture() && n_caps < tried_caps.len() {
                tried_caps[n_caps] = m;
                n_caps += 1;
            }
        }
        self.move_bufs[ply] = moves;
        self.tried_bufs[ply] = tried;
        if legal == 0 {
            if singular_search {
                // Only the excluded move was legal: it is singular by definition.
                return alpha0;
            }
            self.cause = why::TERMINAL;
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
        if best == -INF {
            // Every legal move was pruned: the bound stands (not stored).
            self.cause = why::FAIL_LOW;
            return alpha0;
        }
        let flag = if best <= alpha0 {
            UPPER
        } else if best >= beta {
            LOWER
        } else {
            EXACT
        };
        self.cause = match flag {
            UPPER => why::FAIL_LOW,
            LOWER => why::FAIL_HIGH,
            _ => why::SEARCHED,
        };
        if singular_search {
            return best;
        }
        // Correction history learns how far the static evaluation was from the search.
        if let Some(raw) = raw_ev {
            let quiet_best = best_move.is_null() || (!best_move.is_capture() && best_move.promo == 0);
            if f.correction && quiet_best && !(flag == LOWER && best <= static_ev) && !(flag == UPPER && best >= static_ev) {
                let diff = (best - raw).clamp(-400, 400) * 256;
                let w = (depth + 1).min(16) as i64;
                let c = &mut self.corr[corr_at];
                *c = ((*c as i64 * (256 - w) + diff as i64 * w) / 256).clamp(-300 * 256, 300 * 256) as i32;
            }
        }
        if e.flag == 0 || depth >= e.depth as i32 || flag == EXACT {
            self.store(pos.hash, best_move, to_tt(best, ply), depth, flag);
        }
        best
    }

    fn store(&mut self, key: u64, mv: Move, score: i32, depth: i32, flag: u8) {
        self.stats.tt_stores += 1;
        let replaced = self.timed(PROF_TT, |s| s.tt.store(TtEntry { key, mv, score, depth: depth.clamp(-1, 120) as i8, flag }));
        if replaced {
            self.stats.tt_replaced += 1;
        }
    }

    fn prune_note(&mut self, m: Move, depth: i32, why: u8, order: usize) {
        if self.tree_on {
            if let Some(t) = self.tree.as_mut() {
                t.pruned(m, depth, why, order.min(u16::MAX as usize) as u16);
            }
        }
    }

    fn quiesce(&mut self, pos: &Position, ply: usize, mut alpha: i32, beta: i32, qply: u32) -> i32 {
        self.nodes += 1;
        self.stats.qnodes += 1;
        if self.check_stop() {
            return 0;
        }
        if let Some(s) = self.terminal_score(pos, ply) {
            return s;
        }
        let r = self.rules.clone();
        let f = self.features;
        // In check (2 sides, checkmate rules): no standing pat, every evasion is tried
        // and no evasion means mate. Only with the checks switch, as it costs nodes.
        let in_check = f.q_checks && self.see_ok && r.board.royal_rule == RoyalRule::Checkmate && qply < 6 && ply < MAX_PLY - 1 && r.in_check(pos, pos.side as usize);
        // The table: a stored bound may already decide this position.
        let e = if f.q_checks { self.tt.probe(pos.hash) } else { TtEntry::default() };
        if e.flag != 0 && e.depth >= 0 {
            let s = from_tt(e.score, ply);
            if e.flag == EXACT || (e.flag == LOWER && s >= beta) || (e.flag == UPPER && s <= alpha) {
                return s;
            }
        }
        let alpha0 = alpha;
        let stand = if in_check { -INF } else { self.search_eval(pos) };
        if !in_check {
            if stand >= beta || qply > 12 || ply >= MAX_PLY - 1 {
                return stand.max(alpha.min(stand));
            }
            if stand > alpha {
                alpha = stand;
            }
        }
        let losing = f.losing_captures;
        let mut moves = std::mem::take(&mut self.move_bufs[ply]);
        moves.clear();
        self.timed(PROF_GEN, |_| r.pseudo_moves(pos, &mut moves));
        let checks = f.q_checks && qply == 0 && !in_check && self.see_ok && r.board.royal_rule == RoyalRule::Checkmate;
        if !in_check && !checks {
            moves.retain(|m| m.is_capture() || m.promo != 0);
        }
        self.order(pos, &mut moves, e.mv, MAX_PLY);
        let me = pos.side;
        let mut best = stand;
        let mut best_move = Move::NULL;
        let mut legal = 0;
        for &m in moves.iter() {
            let tactical = m.is_capture() || m.promo != 0;
            let mut victim = 0;
            // Delta pruning: even winning the victim can't lift us to alpha.
            if !in_check && m.flags & M_CAPTURE != 0 && m.promo == 0 {
                let vk = &r.kinds[pos.cells[m.to as usize].k()];
                victim = vk.value;
                if !vk.desc.royal && stand + victim + 200 < alpha {
                    continue;
                }
            }
            // SEE: captures that lose material are not worth a look.
            if f.see && !in_check && tactical && m.promo == 0 && !self.see_ge(pos, m, 0) {
                self.stats.see_prunes += 1;
                continue;
            }
            let mut child = *pos;
            r.apply(&mut child, m, None);
            if r.illegal_after(&child, me as usize) {
                continue;
            }
            legal += 1;
            if !in_check && !tactical {
                // A quiet move here only when it gives check and does not lose the piece.
                if child.side == me || !r.in_check(&child, child.side as usize) || !self.see_ge(pos, m, 0) {
                    continue;
                }
                self.stats.q_checks += 1;
            }
            // A bigger piece taking a smaller one on a defended square loses material.
            if !f.see && losing && !in_check && m.promo == 0 && m.flags & (M_EP | M_DROP) == 0 && !child.cells[m.to as usize].is_empty() && child.cells[m.to as usize].team == me {
                let attacker = r.kinds[child.cells[m.to as usize].k()].value;
                if attacker > victim + 50 && r.attacked_by_enemy(&child, m.to as usize, me as usize) {
                    self.stats.losing_capture_prunes += 1;
                    continue;
                }
            }
            let s = if child.side == me {
                self.quiesce(&child, ply + 1, alpha, beta, qply + 1)
            } else {
                -self.quiesce(&child, ply + 1, -beta, -alpha, qply + 1)
            };
            if self.stopped {
                break;
            }
            if s > best {
                best = s;
                best_move = m;
            }
            if s >= beta {
                self.move_bufs[ply] = moves;
                if f.q_checks && (e.flag == 0 || e.depth <= 0) {
                    self.store(pos.hash, m, to_tt(s, ply), 0, LOWER);
                }
                return s;
            }
            if s > alpha {
                alpha = s;
            }
        }
        self.move_bufs[ply] = moves;
        if in_check && legal == 0 && !self.stopped {
            return -(MATE - ply as i32);
        }
        if in_check && best == -INF {
            return alpha0;
        }
        if f.q_checks && !self.stopped && (e.flag == 0 || e.depth <= 0) {
            let flag = if alpha > alpha0 { EXACT } else { UPPER };
            self.store(pos.hash, best_move, to_tt(alpha, ply), 0, flag);
        }
        alpha
    }

    fn pv_from_tt(&self, pos: &Position, first: Move, max: usize) -> Vec<Move> {
        let r = &*self.rules;
        let mut pv = vec![first];
        let mut p = *pos;
        r.apply(&mut p, first, None);
        let mut seen = vec![p.hash];
        while pv.len() < max {
            let e = self.tt.probe(p.hash);
            if e.flag == 0 || e.mv.is_null() {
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
        // Extra threads only for full-strength searches: weakened engines must stay weak,
        // and the brain map watches a single thread.
        let threads = if self.noise == 0 && limits.max_nodes == u64::MAX && self.brain.is_none() { self.features.threads.max(1) as usize } else { 1 };
        if threads <= 1 {
            return self.search_main(pos, history, limits, score_all, stop);
        }
        let quit = Arc::new(AtomicBool::new(false));
        let mut helpers: Vec<InternalEngine> = (1..threads).map(|k| self.helper(k as u64)).collect();
        let (mut res, helper_nodes) = std::thread::scope(|sc| {
            let handles: Vec<_> = helpers
                .iter_mut()
                .map(|h| {
                    h.stop = Some(quit.clone());
                    sc.spawn(move || h.helper_run(pos, history, limits))
                })
                .collect();
            let res = self.search_main(pos, history, limits, score_all, stop.clone());
            quit.store(true, Ordering::Relaxed);
            let nodes: u64 = handles.into_iter().map(|h| h.join().unwrap_or(0)).sum();
            (res, nodes)
        });
        res.stats.helper_nodes = helper_nodes;
        res.nodes += helper_nodes;
        self.stats.helper_nodes = helper_nodes;
        res
    }

    /// A helper thread's iterative deepening: it only fills the shared table.
    fn helper_run(&mut self, pos: &Position, history: &[u64], limits: Limits) -> u64 {
        self.reset_for(history, pos, limits);
        let me = pos.side;
        let r = self.rules.clone();
        let mut root = r.legal_moves(pos);
        // Odd helpers search one ply deeper so the threads spread over depths.
        let offset = (self.seed & 1) as i32;
        for depth in 1..=limits.max_depth.max(1) as i32 {
            if root.len() > 1 {
                root.rotate_left(1);
            }
            let mut alpha = -INF;
            for &m in root.iter() {
                let mut child = *pos;
                r.apply(&mut child, m, None);
                self.path.push(child.hash);
                self.stack[1] = m;
                let s = self.child_score(&child, me, depth - 1 + offset, 1, alpha, INF);
                self.path.pop();
                if self.stopped {
                    return self.nodes;
                }
                alpha = alpha.max(s);
            }
        }
        self.nodes
    }

    fn reset_for(&mut self, history: &[u64], pos: &Position, limits: Limits) {
        self.limits = limits;
        self.stopped = false;
        self.ignore_stop = false;
        self.nodes = 0;
        self.stats = SearchStats::default();
        self.start = Instant::now();
        self.killers = [[Move::NULL; 2]; MAX_PLY];
        self.history.iter_mut().for_each(|h| *h /= 8);
        self.cont.iter_mut().for_each(|h| *h /= 2);
        self.stack = [Move::NULL; MAX_PLY + 1];
        self.excluded = [Move::NULL; MAX_PLY + 1];
        self.cut_cells.iter_mut().for_each(|c| *c = 0);
        self.tree_on = false;
        if let Some(p) = &self.prof {
            p.iter().for_each(|c| c.set(0));
        }
        self.path.clear();
        self.path.extend_from_slice(history);
        if self.path.last() != Some(&pos.hash) {
            self.path.push(pos.hash);
        }
        // Normally no new iteration after half the budget (smart time moves this).
        self.soft_ms = limits.move_time_ms / 2;
        self.nmp_min_ply = 0;
        self.cache_hits.set(0);
        self.capt_hist.iter_mut().for_each(|h| *h /= 2);
        // Cached evaluations are valid only for the same weights, noise and network.
        let weights = serde_json::to_string(&self.params).unwrap_or_default();
        let net = self.net.as_ref().map(|(n, _)| Arc::as_ptr(n) as u64).unwrap_or(0);
        self.stamp = weights.bytes().fold(mix(self.seed ^ net ^ (self.noise as u64) << 32), |h, b| mix(h ^ b as u64));
    }

    fn search_main(&mut self, pos: &Position, history: &[u64], limits: Limits, score_all: bool, stop: Option<Arc<AtomicBool>>) -> SearchResult {
        let r = self.rules.clone();
        self.stop = stop;
        self.reset_for(history, pos, limits);
        self.tt.new_search();
        let f = self.features;

        let mut root: Vec<Scored> = r.legal_moves(pos).into_iter().map(|mv| Scored { mv, score: -INF, pv: vec![] }).collect();
        let mut result = SearchResult::default();
        if root.is_empty() {
            return result;
        }
        let me = pos.side;
        let mut stable = 0;
        for depth in 1..=limits.max_depth.max(1) as i32 {
            let asp_before = self.stats.aspiration_fails;
            let prev_best = root[0].mv;
            let prev_score = root[0].score;
            let mut alpha = -INF;
            let mut iter: Vec<Scored> = Vec::with_capacity(root.len());
            // Depth 1 always completes so there is always a ranked move list.
            self.ignore_stop = depth == 1;
            self.tree_on = self.tree.is_some() && depth as u32 >= self.tree_depth;
            let mut complete = true;
            for (i, sc) in root.iter().enumerate() {
                let m = sc.mv;
                let mut child = *pos;
                r.apply(&mut child, m, None);
                let bid = match self.brain.as_mut() {
                    Some(b) => b.enter(0, m),
                    None => None,
                };
                self.path.push(child.hash);
                self.stack[1] = m;
                self.note(0, 0, false, i + 1);
                let d = depth - 1;
                let s = if score_all {
                    // Every move needs an exact score, so alpha stays -INF; but beta can
                    // sit just above the best so far (re-search on fail-high).
                    let b = if iter.is_empty() { INF } else { alpha + 1 };
                    let mut s = self.child_score(&child, me, d, 1, -INF, b);
                    if s >= b && b < INF && !self.stopped {
                        self.note(0, 0, true, i + 1);
                        s = self.child_score(&child, me, d, 1, -INF, INF);
                    }
                    s
                } else if i == 0 {
                    if f.aspiration && depth >= 4 && prev_score.abs() < MATE - 200 {
                        // The window widens on the side that failed, doubling each time.
                        let mut w = f.margins.aspiration;
                        let (mut a, mut b) = (prev_score - w, prev_score + w);
                        loop {
                            let s = self.child_score(&child, me, d, 1, a, b);
                            if self.stopped || (s > a && s < b) || (a <= -INF && b >= INF) {
                                break s;
                            }
                            self.stats.aspiration_fails += 1;
                            self.note(0, 0, true, i + 1);
                            w *= 2;
                            if s <= a {
                                a = if w > 1000 { -INF } else { (s - w).max(-INF) };
                            } else {
                                b = if w > 1000 { INF } else { (s + w).min(INF) };
                            }
                        }
                    } else {
                        self.child_score(&child, me, d, 1, -INF, INF)
                    }
                } else if f.pvs {
                    let mut s = self.child_score(&child, me, d, 1, alpha, alpha + 1);
                    if s > alpha && !self.stopped {
                        self.stats.pvs_researches += 1;
                        self.note(0, 0, true, i + 1);
                        s = self.child_score(&child, me, d, 1, alpha, INF);
                    }
                    s
                } else {
                    self.child_score(&child, me, d, 1, alpha, INF)
                };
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
            self.tree_on = false;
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
            result.iters.push(Iteration {
                depth: depth as u32,
                nodes: self.nodes,
                millis: self.start.elapsed().as_millis() as u64,
                top: root.iter().take(3).map(|s| (s.mv, s.score)).collect(),
                pv: vec![],
                aspiration_fail: self.stats.aspiration_fails > asp_before,
            });
            if let Some(b) = self.brain.as_mut() {
                b.depth = depth as u32;
                b.best = Some(root[0].mv);
                b.maybe_emit(self.nodes, false);
            }
            // Store root in TT for PV extraction.
            self.tt.store(TtEntry { key: pos.hash, mv: root[0].mv, score: to_tt(root[0].score, 0), depth: depth as i8, flag: EXACT });
            let line = self.pv_from_tt(pos, root[0].mv, 10);
            if let Some(it) = result.iters.last_mut() {
                it.pv = line;
            }
            if root[0].score.abs() >= MATE - 100 && !score_all {
                break;
            }
            // Smart time: a stable best move stops sooner, a changing or falling one thinks longer.
            let soft = if f.smart_time && depth >= 5 {
                stable = if root[0].mv == prev_best { stable + 1 } else { 0 };
                if root[0].mv != prev_best || root[0].score < prev_score - 30 {
                    limits.move_time_ms.saturating_mul(7) / 10
                } else if stable >= 3 {
                    limits.move_time_ms.saturating_mul(3) / 10
                } else {
                    self.soft_ms
                }
            } else {
                self.soft_ms
            };
            if self.start.elapsed().as_millis() as u64 > soft && depth > 1 {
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
        self.stats.eval_cache_hits = self.cache_hits.get();
        result.stats = self.stats;
        result.cut_cells = self.cut_cells.clone();
        result.profile = self.prof.as_ref().map(|p| [p[0].get(), p[1].get(), p[2].get(), p[3].get()]);
        result
    }

    // ---------- Multi-player (>2 teams) ----------
    // HONEST LIMITATION: negamax assumes two sides. For 3+ teams the engine uses
    // iterative deepening with either a "paranoid" search (every opponent minimises
    // our score, in turn) or best-reply search (BRS: between two of our moves only
    // the single most harmful opponent reply is searched, which reaches deeper).
    // Both are legal and avoid obvious blunders but are weaker than the 2-player search.

    fn search_multi(&mut self, pos: &Position, limits: Limits, stop: Option<Arc<AtomicBool>>) -> SearchResult {
        self.limits = limits;
        self.stop = stop;
        self.stopped = false;
        self.nodes = 0;
        self.stats = SearchStats::default();
        self.start = Instant::now();
        let r = self.rules.clone();
        let me = pos.side as usize;
        let brs = self.features.multi == MultiAlgo::Brs;
        let mut root: Vec<Scored> = r.legal_moves(pos).into_iter().map(|mv| Scored { mv, score: -INF, pv: vec![mv] }).collect();
        let mut done = 0;
        for depth in 1..=limits.max_depth.clamp(1, 8) as i32 {
            // Depth 1 always completes.
            self.ignore_stop = depth == 1;
            let mut iter = Vec::with_capacity(root.len());
            let mut alpha = -INF;
            for sc in root.iter() {
                let mut child = *pos;
                r.apply(&mut child, sc.mv, None);
                crate::core::game::settle(&r, &mut child);
                let s = if brs { self.brs(&child, depth - 1, alpha, INF, me, 1) } else { self.paranoid(&child, depth - 1, alpha, INF, me, 1) };
                if self.stopped {
                    break;
                }
                alpha = alpha.max(s);
                iter.push(Scored { mv: sc.mv, score: s, pv: vec![sc.mv] });
            }
            self.ignore_stop = false;
            if self.stopped || iter.len() < root.len() {
                break;
            }
            iter.sort_by(|a, b| b.score.cmp(&a.score));
            root = iter;
            done = depth;
            if root[0].score.abs() >= MATE - 100 || self.start.elapsed().as_millis() as u64 * 3 > limits.move_time_ms || self.nodes >= limits.max_nodes {
                break;
            }
        }
        SearchResult { moves: root, depth: done.max(1) as u32, nodes: self.nodes, millis: self.start.elapsed().as_millis() as u64, stats: self.stats, iters: vec![], cut_cells: vec![], profile: None }
    }

    fn multi_leaf(&self, pos: &Position, me: usize, ply: usize) -> Option<i32> {
        let r = &*self.rules;
        if !r.alive(pos, me) {
            return Some(-(MATE - ply as i32));
        }
        if r.alive_count(pos) == 1 {
            return Some(MATE - ply as i32);
        }
        None
    }

    fn paranoid(&mut self, pos: &Position, depth: i32, mut alpha: i32, mut beta: i32, me: usize, ply: usize) -> i32 {
        self.nodes += 1;
        if let Some(s) = self.multi_leaf(pos, me, ply) {
            return s;
        }
        let r = self.rules.clone();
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
                self.stats.beta_cutoffs += 1;
                break;
            }
        }
        best
    }

    /// Best-reply search: after each of our moves one opponent (whichever hurts us
    /// most) replies, then it is our turn again.
    fn brs(&mut self, pos: &Position, depth: i32, mut alpha: i32, mut beta: i32, me: usize, ply: usize) -> i32 {
        self.nodes += 1;
        if let Some(s) = self.multi_leaf(pos, me, ply) {
            return s;
        }
        let r = self.rules.clone();
        if depth <= 0 || self.check_stop() {
            return evaluate(&r, &self.tables, &self.params, pos, me);
        }
        if pos.side as usize == me {
            let mut moves = r.legal_moves(pos);
            if moves.is_empty() {
                return evaluate(&r, &self.tables, &self.params, pos, me);
            }
            self.order(pos, &mut moves, Move::NULL, MAX_PLY);
            let mut best = -INF;
            for m in moves {
                let mut child = *pos;
                r.apply(&mut child, m, None);
                crate::core::game::settle(&r, &mut child);
                let s = self.brs(&child, depth - 1, alpha, beta, me, ply + 1);
                best = best.max(s);
                alpha = alpha.max(s);
                if alpha >= beta {
                    self.stats.beta_cutoffs += 1;
                    break;
                }
            }
            return best;
        }
        // Opponents' layer: every living opponent's replies; the worst one for us counts.
        let mut best = INF;
        let mut any = false;
        for t in 0..r.n_teams() {
            if t == me || !r.alive(pos, t) {
                continue;
            }
            let mut p = *pos;
            if p.side as usize != t {
                r.force_side(&mut p, t);
            }
            let mut moves = r.legal_moves(&p);
            self.order(&p, &mut moves, Move::NULL, MAX_PLY);
            for m in moves {
                any = true;
                let mut child = p;
                r.apply(&mut child, m, None);
                crate::core::game::settle(&r, &mut child);
                if r.alive(&child, me) && child.side as usize != me {
                    r.force_side(&mut child, me);
                }
                let s = self.brs(&child, depth - 1, alpha, beta, me, ply + 1);
                best = best.min(s);
                beta = beta.min(s);
                if alpha >= beta {
                    self.stats.beta_cutoffs += 1;
                    return best;
                }
            }
        }
        if !any {
            return evaluate(&r, &self.tables, &self.params, pos, me);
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
