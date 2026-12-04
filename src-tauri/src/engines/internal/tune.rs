//! Engine Lab: the switches of the internal engine's search, the shared
//! transposition table, and the counters the Lab draws. Everything is local.
use super::*;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

/// What the search may use. Every switch can be turned off in the Engine Lab to see
/// what it is worth (the benchmark there measures it on the same positions).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchFeatures {
    /// Principal variation search: later moves are first tried with a null window.
    pub pvs: bool,
    /// Root window around the last score (re-searched when it fails).
    pub aspiration: bool,
    /// Late quiet moves are searched less deep first.
    pub lmr: bool,
    /// Pass the turn: if even that holds, the position is pruned (2-team boards).
    pub null_move: bool,
    /// Near the leaves, quiet moves that cannot reach alpha are skipped.
    pub futility: bool,
    /// Captures that lose material into a defended square are skipped in quiescence.
    pub losing_captures: bool,
    /// Checks are searched one ply deeper.
    pub check_extension: bool,
    /// Stop early when the best move is stable, think longer when it is not.
    pub smart_time: bool,
    /// Reverse futility: near the leaves, a position far above beta is cut at once.
    pub reverse_futility: bool,
    /// Late move pruning: at low depth, late quiet moves are not searched at all.
    pub late_move_pruning: bool,
    /// Internal iterative reduction: with no remembered best move, search one ply less.
    pub iir: bool,
    /// History malus: quiet moves tried before the cutoff move lose ordering credit.
    pub history_malus: bool,
    /// Search threads sharing one table (full-strength searches only).
    pub threads: u8,
    /// Transposition table size, MB.
    pub hash_mb: u16,
    /// Boards with 3+ teams: "brs" (best-reply search) or "paranoid".
    pub multi: MultiAlgo,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MultiAlgo {
    Paranoid,
    Brs,
}

impl Default for SearchFeatures {
    fn default() -> Self {
        SearchFeatures { pvs: true, aspiration: true, lmr: true, null_move: true, futility: true, losing_captures: true, check_extension: true, smart_time: true, reverse_futility: true, late_move_pruning: true, iir: true, history_malus: true, threads: 1, hash_mb: 16, multi: MultiAlgo::Brs }
    }
}

impl SearchFeatures {
    /// The search as it was before the Lab (for comparisons).
    pub fn classic() -> Self {
        SearchFeatures { pvs: false, aspiration: false, lmr: false, null_move: false, futility: false, losing_captures: false, smart_time: false, reverse_futility: false, late_move_pruning: false, iir: false, history_malus: false, multi: MultiAlgo::Paranoid, ..Self::default() }
    }
    pub fn sanitized(mut self) -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 16) as u8;
        self.threads = self.threads.clamp(1, cores);
        self.hash_mb = self.hash_mb.clamp(1, 512);
        self
    }
}

fn slot() -> &'static RwLock<SearchFeatures> {
    static S: OnceLock<RwLock<SearchFeatures>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(SearchFeatures::default()))
}

/// The features every internal engine uses now.
pub fn current() -> SearchFeatures {
    *slot().read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_current(f: SearchFeatures) {
    *slot().write().unwrap_or_else(|e| e.into_inner()) = f.sanitized();
}

fn texel_slot() -> &'static RwLock<Option<super::eval::EvalParams>> {
    static S: OnceLock<RwLock<Option<super::eval::EvalParams>>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(None))
}

/// Evaluation weights tuned on your own games (Texel), used by engines in the
/// default style when set.
pub fn texel() -> Option<super::eval::EvalParams> {
    *texel_slot().read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_texel(p: Option<super::eval::EvalParams>) {
    *texel_slot().write().unwrap_or_else(|e| e.into_inner()) = p;
}

/// Texel tuning: positions labelled with the final result (1 / 0.5 / 0 for the
/// side to move); the weights that best predict the results through a logistic
/// curve of the static evaluation win. Local coordinate descent, no network.
pub mod texel {
    use super::super::eval::{evaluate, EvalParams, EvalTables};
    use crate::core::rules::{Position, Rules};

    pub fn sigmoid(cp: f64, k: f64) -> f64 {
        1.0 / (1.0 + 10f64.powf(-k * cp / 400.0))
    }

    pub fn error(r: &Rules, t: &EvalTables, p: &EvalParams, set: &[(Position, f64)], k: f64) -> f64 {
        set.iter().map(|(pos, res)| (res - sigmoid(evaluate(r, t, p, pos, pos.side as usize) as f64, k)).powi(2)).sum::<f64>() / set.len().max(1) as f64
    }

    /// Best scaling constant for the default weights (golden-ish grid).
    pub fn fit_k(r: &Rules, t: &EvalTables, set: &[(Position, f64)]) -> f64 {
        let p = EvalParams::default();
        (2..=30).map(|i| i as f64 / 10.0).min_by(|a, b| error(r, t, &p, set, *a).total_cmp(&error(r, t, &p, set, *b))).unwrap_or(1.0)
    }

    /// Up to `rounds` passes over the tunable weights (steps of 10, 50..200 %).
    pub fn tune(r: &Rules, set: &[(Position, f64)], rounds: u32) -> (EvalParams, f64, f64, f64) {
        let t = EvalTables::new(r);
        let k = fit_k(r, &t, set);
        let mut best = EvalParams::default();
        let before = error(r, &t, &best, set, k);
        let mut err = before;
        for _ in 0..rounds {
            let mut improved = false;
            for field in 0..6 {
                for step in [10, -10] {
                    let mut c = best;
                    let v = match field {
                        0 => &mut c.pst,
                        1 => &mut c.mobility,
                        2 => &mut c.king_shield,
                        3 => &mut c.king_danger,
                        4 => &mut c.king_attack,
                        _ => &mut c.pawns,
                    };
                    *v = (*v + step).clamp(50, 200);
                    let e = error(r, &t, &c, set, k);
                    if e < err {
                        best = c;
                        err = e;
                        improved = true;
                        break;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        (best, k, before, err)
    }
}

/// What the last search did (drawn live by the Engine Lab).
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchStats {
    pub tt_probes: u64,
    pub tt_hits: u64,
    pub tt_cutoffs: u64,
    pub beta_cutoffs: u64,
    /// Cutoffs by the first move tried (move-ordering quality).
    pub first_move_cutoffs: u64,
    pub null_tries: u64,
    pub null_cutoffs: u64,
    pub lmr_reductions: u64,
    pub lmr_researches: u64,
    pub pvs_researches: u64,
    pub futility_prunes: u64,
    pub losing_capture_prunes: u64,
    pub reverse_futility_cuts: u64,
    pub late_move_prunes: u64,
    pub iir_reductions: u64,
    pub aspiration_fails: u64,
    pub qnodes: u64,
    pub helper_nodes: u64,
}

impl SearchStats {
    pub fn add(&mut self, o: &SearchStats) {
        self.tt_probes += o.tt_probes;
        self.tt_hits += o.tt_hits;
        self.tt_cutoffs += o.tt_cutoffs;
        self.beta_cutoffs += o.beta_cutoffs;
        self.first_move_cutoffs += o.first_move_cutoffs;
        self.null_tries += o.null_tries;
        self.null_cutoffs += o.null_cutoffs;
        self.lmr_reductions += o.lmr_reductions;
        self.lmr_researches += o.lmr_researches;
        self.pvs_researches += o.pvs_researches;
        self.futility_prunes += o.futility_prunes;
        self.losing_capture_prunes += o.losing_capture_prunes;
        self.reverse_futility_cuts += o.reverse_futility_cuts;
        self.late_move_prunes += o.late_move_prunes;
        self.iir_reductions += o.iir_reductions;
        self.aspiration_fails += o.aspiration_fails;
        self.qnodes += o.qnodes;
    }
}

/// A transposition table several threads can share without locks: each slot keeps
/// `key ^ data` and `data`, so a torn write simply fails the key check.
pub struct SharedTt {
    slots: Vec<[AtomicU64; 2]>,
    mask: usize,
    pub mb: u16,
}

impl SharedTt {
    pub fn new(mb: u16) -> SharedTt {
        let want = (mb.max(1) as usize * 1024 * 1024) / 16;
        let n = if want.is_power_of_two() { want } else { want.next_power_of_two() / 2 };
        SharedTt { slots: (0..n).map(|_| [AtomicU64::new(0), AtomicU64::new(0)]).collect(), mask: n - 1, mb }
    }

    #[inline]
    pub fn probe(&self, key: u64) -> TtEntry {
        let s = &self.slots[key as usize & self.mask];
        let d = s[1].load(Ordering::Relaxed);
        if s[0].load(Ordering::Relaxed) ^ d != key || d == 0 {
            return TtEntry::default();
        }
        TtEntry {
            key,
            mv: Move { from: d as u8, to: (d >> 8) as u8, promo: (d >> 16) as u8, flags: (d >> 24) as u8 },
            score: (d >> 32) as u16 as i16 as i32,
            depth: (d >> 48) as u8 as i8,
            flag: (d >> 56) as u8,
        }
    }

    #[inline]
    pub fn store(&self, e: TtEntry) {
        let d = e.mv.from as u64
            | (e.mv.to as u64) << 8
            | (e.mv.promo as u64) << 16
            | (e.mv.flags as u64) << 24
            | (e.score.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16 as u64) << 32
            | (e.depth as u8 as u64) << 48
            | (e.flag as u64) << 56;
        let s = &self.slots[e.key as usize & self.mask];
        s[1].store(d, Ordering::Relaxed);
        s[0].store(e.key ^ d, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        for s in &self.slots {
            s[0].store(0, Ordering::Relaxed);
            s[1].store(0, Ordering::Relaxed);
        }
    }

    /// Per mille of slots in use (a sample of the first thousand).
    pub fn fill_permille(&self) -> u32 {
        let n = self.slots.len().min(1000);
        (self.slots[..n].iter().filter(|s| s[1].load(Ordering::Relaxed) != 0).count() * 1000 / n.max(1)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_table_round_trips_every_field() {
        let t = SharedTt::new(1);
        let e = TtEntry { key: 0xDEAD_BEEF_1234_5678, mv: Move { from: 200, to: 17, promo: 3, flags: 9 }, score: -29_950, depth: 42, flag: UPPER };
        t.store(e);
        let g = t.probe(e.key);
        assert_eq!((g.mv, g.score, g.depth, g.flag), (e.mv, e.score, e.depth, e.flag));
        assert_eq!(t.probe(e.key ^ 1).flag, 0, "another key misses");
        t.clear();
        assert_eq!(t.probe(e.key).flag, 0);
    }
}

/// The last internal search anywhere in the app (the Lab's live panel).
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LastSearch {
    pub engine: String,
    pub board: String,
    pub depth: u32,
    pub nodes: u64,
    pub millis: u64,
    pub stats: SearchStats,
    pub tt_fill_permille: u32,
    /// The thought flow: one entry per finished depth, moves in SAN.
    pub thoughts: Vec<Thought>,
    /// The final best line in SAN.
    pub pv: Vec<String>,
    /// The position searched (FEN), so the Lab can draw it.
    pub fen: String,
    /// Counter that grows with each search (the UI draws a new point when it changes).
    pub seq: u64,
}

/// One depth of the search, ready for the Lab.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Thought {
    pub depth: u32,
    pub nodes: u64,
    pub millis: u64,
    /// (move in SAN, score in centipawns for the side to move).
    pub top: Vec<(String, i32)>,
    pub aspiration_fail: bool,
}

fn last_slot() -> &'static RwLock<LastSearch> {
    static S: OnceLock<RwLock<LastSearch>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(LastSearch::default()))
}

impl LastSearch {
    /// The Lab's record of a finished search, moves written in SAN.
    pub fn of(engine: &str, r: &Rules, pos: &Position, res: &SearchResult, tt_fill_permille: u32) -> LastSearch {
        use crate::core::notation::{san, to_fen};
        let legal = r.legal_moves(pos);
        let thoughts = res
            .iters
            .iter()
            .map(|it| Thought { depth: it.depth, nodes: it.nodes, millis: it.millis, top: it.top.iter().map(|&(m, s)| (san(r, pos, m, &legal), s)).collect(), aspiration_fail: it.aspiration_fail })
            .collect();
        let mut p = *pos;
        let mut pv = vec![];
        for &m in res.moves.first().map(|s| s.pv.as_slice()).unwrap_or(&[]) {
            let l = r.legal_moves(&p);
            if !l.contains(&m) {
                break;
            }
            pv.push(san(r, &p, m, &l));
            r.apply(&mut p, m, None);
        }
        LastSearch { engine: engine.to_string(), board: r.board.id.clone(), depth: res.depth, nodes: res.nodes, millis: res.millis, stats: res.stats, tt_fill_permille, thoughts, pv, fen: to_fen(r, pos).unwrap_or_default(), seq: 0 }
    }
}

pub fn record_last(mut l: LastSearch) {
    let mut g = last_slot().write().unwrap_or_else(|e| e.into_inner());
    l.seq = g.seq + 1;
    *g = l;
}

pub fn last() -> LastSearch {
    last_slot().read().unwrap_or_else(|e| e.into_inner()).clone()
}
