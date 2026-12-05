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
    /// Countermove: the quiet move that last refuted the opponent's move is tried early.
    pub countermove: bool,
    /// Continuation history: credit for a quiet move given the move just played before it.
    pub cont_history: bool,
    /// Correction history: the static evaluation is corrected by how wrong it was in
    /// positions with the same pawns.
    pub correction: bool,
    /// Singular extension: when only the remembered move holds, it is searched one ply deeper.
    pub singular: bool,
    /// ProbCut: a good capture that beats beta by a margin in a shallow search cuts the node.
    pub probcut: bool,
    /// Hanging moves: at low depth, quiet moves that leave the moved piece attacked and
    /// undefended are skipped.
    pub hanging_prune: bool,
    /// Static exchange evaluation: captures that lose material go last, are skipped in
    /// quiescence, and moves to squares that lose material are pruned near the leaves.
    pub see: bool,
    /// Capture history: captures that refuted before are tried earlier.
    pub capture_history: bool,
    /// Razoring: far below alpha near the leaves, a quiescence search decides.
    pub razoring: bool,
    /// Mate distance pruning: no line can beat a mate already found nearer the root.
    pub mate_distance: bool,
    /// Recaptures on the square just captured on are searched one ply deeper (main line).
    pub recapture_ext: bool,
    /// A pawn reaching the rank before promotion is searched one ply deeper.
    pub pawn7_ext: bool,
    /// Late move reductions from a log(depth) x log(move number) table, adjusted by history.
    pub lmr_log: bool,
    /// Null move verified by a normal search in endgames and at high depth (zugzwang).
    pub null_verify: bool,
    /// Quiescence also tries quiet checking moves at its first ply.
    pub q_checks: bool,
    /// Evaluations and pawn structures are remembered (same answers, less work).
    pub eval_cache: bool,
    /// The numbers the pruning rules use (the Lab's sweep and auto-tune move them).
    pub margins: SearchMargins,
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

/// Tunable margins of the search. Centipawns unless noted.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchMargins {
    /// Reverse futility margin per ply of depth.
    pub rfp: i32,
    /// Futility margin per ply of depth.
    pub futility: i32,
    /// Half-width of the root aspiration window.
    pub aspiration: i32,
    /// Late move pruning: quiet moves kept at depth d = base + 2 d^2 (count).
    pub lmp_base: i32,
    /// Late move reductions: after this many moves the reduction grows by one (count).
    pub lmr_late: i32,
    /// Null move: base reduction in plies (plus depth / 6).
    pub null_base: i32,
    /// ProbCut: how far above beta a capture must score.
    pub probcut: i32,
    /// Singular extension: margin per ply of depth below the remembered score.
    pub singular: i32,
    /// Razoring margin per ply of depth.
    pub razor: i32,
    /// Divisor of the log x log reduction table, x100 (bigger = smaller reductions).
    pub lmr_div: i32,
}

impl Default for SearchMargins {
    fn default() -> Self {
        SearchMargins { rfp: 85, futility: 110, aspiration: 35, lmp_base: 3, lmr_late: 8, null_base: 2, probcut: 200, singular: 2, razor: 250, lmr_div: 225 }
    }
}

/// One tunable margin: its key (camelCase, as the UI sends it) and range.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarginSpec {
    pub key: &'static str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub default: i32,
}

pub const MARGIN_SPECS: [MarginSpec; 10] = [
    MarginSpec { key: "rfp", min: 20, max: 300, step: 5, default: 85 },
    MarginSpec { key: "futility", min: 20, max: 400, step: 10, default: 110 },
    MarginSpec { key: "aspiration", min: 10, max: 200, step: 5, default: 35 },
    MarginSpec { key: "lmpBase", min: 1, max: 12, step: 1, default: 3 },
    MarginSpec { key: "lmrLate", min: 4, max: 20, step: 1, default: 8 },
    MarginSpec { key: "nullBase", min: 1, max: 4, step: 1, default: 2 },
    MarginSpec { key: "probcut", min: 50, max: 500, step: 10, default: 200 },
    MarginSpec { key: "singular", min: 1, max: 8, step: 1, default: 2 },
    MarginSpec { key: "razor", min: 50, max: 600, step: 10, default: 250 },
    MarginSpec { key: "lmrDiv", min: 120, max: 400, step: 5, default: 225 },
];

impl SearchMargins {
    pub fn get(&self, key: &str) -> Option<i32> {
        Some(match key {
            "rfp" => self.rfp,
            "futility" => self.futility,
            "aspiration" => self.aspiration,
            "lmpBase" => self.lmp_base,
            "lmrLate" => self.lmr_late,
            "nullBase" => self.null_base,
            "probcut" => self.probcut,
            "singular" => self.singular,
            "razor" => self.razor,
            "lmrDiv" => self.lmr_div,
            _ => return None,
        })
    }

    /// Set one margin (clamped to its range); false for an unknown key.
    pub fn set(&mut self, key: &str, v: i32) -> bool {
        let Some(spec) = MARGIN_SPECS.iter().find(|s| s.key == key) else { return false };
        let v = v.clamp(spec.min, spec.max);
        match key {
            "rfp" => self.rfp = v,
            "futility" => self.futility = v,
            "aspiration" => self.aspiration = v,
            "lmpBase" => self.lmp_base = v,
            "lmrLate" => self.lmr_late = v,
            "nullBase" => self.null_base = v,
            "probcut" => self.probcut = v,
            "razor" => self.razor = v,
            "lmrDiv" => self.lmr_div = v,
            _ => self.singular = v,
        }
        true
    }

    pub fn sanitized(mut self) -> Self {
        for s in MARGIN_SPECS {
            let v = self.get(s.key).unwrap_or(s.default);
            self.set(s.key, v);
        }
        self
    }
}

impl Default for SearchFeatures {
    fn default() -> Self {
        SearchFeatures {
            pvs: true,
            aspiration: true,
            lmr: true,
            null_move: true,
            futility: true,
            losing_captures: true,
            check_extension: true,
            smart_time: true,
            reverse_futility: true,
            late_move_pruning: true,
            iir: true,
            history_malus: true,
            countermove: true,
            cont_history: true,
            correction: true,
            singular: true,
            probcut: true,
            hanging_prune: true,
            see: true,
            capture_history: true,
            razoring: true,
            mate_distance: true,
            recapture_ext: true,
            pawn7_ext: true,
            lmr_log: true,
            null_verify: true,
            // Off: 400 games at 60 ms scored -50 +- 36 with it on (SPRT H0).
            q_checks: false,
            eval_cache: true,
            margins: SearchMargins::default(),
            threads: 1,
            hash_mb: 16,
            multi: MultiAlgo::Brs,
        }
    }
}

impl SearchFeatures {
    /// The search as it was before the Lab (for comparisons).
    pub fn classic() -> Self {
        SearchFeatures { pvs: false, aspiration: false, lmr: false, null_move: false, futility: false, losing_captures: false, smart_time: false, reverse_futility: false, late_move_pruning: false, iir: false, history_malus: false, countermove: false, cont_history: false, correction: false, singular: false, probcut: false, hanging_prune: false, see: false, capture_history: false, razoring: false, mate_distance: false, recapture_ext: false, pawn7_ext: false, lmr_log: false, null_verify: false, q_checks: false, eval_cache: false, multi: MultiAlgo::Paranoid, ..Self::default() }
    }

    /// The Wave 10 switches off (the search as Wave 9 left it, for comparisons).
    pub fn wave9() -> Self {
        SearchFeatures { see: false, capture_history: false, razoring: false, mate_distance: false, recapture_ext: false, pawn7_ext: false, lmr_log: false, null_verify: false, q_checks: false, eval_cache: false, ..Self::default() }
    }

    /// Everything on, every core but one and a big table: the "Max" style.
    pub fn max() -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 16) as u8;
        SearchFeatures { threads: cores.saturating_sub(1).max(1), hash_mb: 256, ..Self::default() }
    }
    pub fn sanitized(mut self) -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 16) as u8;
        self.threads = self.threads.clamp(1, cores);
        self.hash_mb = self.hash_mb.clamp(1, 512);
        self.margins = self.margins.sanitized();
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
    pub probcut_cuts: u64,
    pub singular_extensions: u64,
    pub hanging_prunes: u64,
    /// Which kind of move made each beta cutoff (move-ordering quality).
    pub cut_tt: u64,
    pub cut_capture: u64,
    pub cut_killer: u64,
    pub cut_counter: u64,
    pub cut_quiet: u64,
    /// Position of the cutoff move in the ordered list: 2nd, 3rd to 5th, 6th or later
    /// (the 1st is `first_move_cutoffs`).
    pub cut_second: u64,
    pub cut_third_to_fifth: u64,
    pub cut_late: u64,
    /// Table writes, and writes that pushed out another position.
    pub tt_stores: u64,
    pub tt_replaced: u64,
    /// Moves skipped because they lose material (SEE), in the search and in quiescence.
    pub see_prunes: u64,
    pub razor_cuts: u64,
    pub mate_distance_cuts: u64,
    /// Recapture and pawn-push extensions.
    pub move_extensions: u64,
    /// Null-move cutoffs checked by a normal search, and those the check refused.
    pub null_verifications: u64,
    pub null_refuted: u64,
    /// Evaluations answered from the cache.
    pub eval_cache_hits: u64,
    /// Quiet checks tried in quiescence.
    pub q_checks: u64,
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
        self.probcut_cuts += o.probcut_cuts;
        self.singular_extensions += o.singular_extensions;
        self.hanging_prunes += o.hanging_prunes;
        self.cut_tt += o.cut_tt;
        self.cut_capture += o.cut_capture;
        self.cut_killer += o.cut_killer;
        self.cut_counter += o.cut_counter;
        self.cut_quiet += o.cut_quiet;
        self.cut_second += o.cut_second;
        self.cut_third_to_fifth += o.cut_third_to_fifth;
        self.cut_late += o.cut_late;
        self.tt_stores += o.tt_stores;
        self.tt_replaced += o.tt_replaced;
        self.see_prunes += o.see_prunes;
        self.razor_cuts += o.razor_cuts;
        self.mate_distance_cuts += o.mate_distance_cuts;
        self.move_extensions += o.move_extensions;
        self.null_verifications += o.null_verifications;
        self.null_refuted += o.null_refuted;
        self.eval_cache_hits += o.eval_cache_hits;
        self.q_checks += o.q_checks;
    }
}

/// Entries per bucket: a position may sit in any slot of its bucket.
pub const BUCKET: usize = 4;

/// A transposition table several threads can share without locks: each slot keeps
/// `key ^ data` and `data`, so a torn write simply fails the key check. Slots come in
/// buckets of four; a new position replaces the shallowest or oldest entry. The top
/// byte keeps the bound kind (2 bits) and the search generation (6 bits).
pub struct SharedTt {
    slots: Vec<[AtomicU64; 2]>,
    /// Bucket count minus one.
    mask: usize,
    generation: std::sync::atomic::AtomicU8,
    pub mb: u16,
}

#[inline]
fn unpack(key: u64, d: u64) -> TtEntry {
    TtEntry {
        key,
        mv: Move { from: d as u8, to: (d >> 8) as u8, promo: (d >> 16) as u8, flags: (d >> 24) as u8 },
        score: (d >> 32) as u16 as i16 as i32,
        depth: (d >> 48) as u8 as i8,
        flag: (d >> 56) as u8 & 3,
    }
}

impl SharedTt {
    pub fn new(mb: u16) -> SharedTt {
        let want = (mb.max(1) as usize * 1024 * 1024) / 16;
        let n = if want.is_power_of_two() { want } else { want.next_power_of_two() / 2 };
        let buckets = (n / BUCKET).max(1);
        SharedTt { slots: (0..buckets * BUCKET).map(|_| [AtomicU64::new(0), AtomicU64::new(0)]).collect(), mask: buckets - 1, generation: Default::default(), mb }
    }

    /// A new search starts: older entries become the first to go.
    pub fn new_search(&self) {
        let g = self.generation.load(Ordering::Relaxed);
        self.generation.store((g + 1) & 63, Ordering::Relaxed);
    }

    #[inline]
    fn bucket(&self, key: u64) -> usize {
        // High bits pick the bucket (low bits already vary inside other tables).
        ((key >> 20) as usize & self.mask) * BUCKET
    }

    /// Ask the processor to start loading a position's bucket (called right after a
    /// move, before the child searches it).
    #[inline]
    pub fn prefetch(&self, key: u64) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            // SAFETY: a prefetch is only a hint; the pointer is in bounds of `slots`.
            use std::arch::x86_64::{_mm_prefetch, _MM_HINT_T0};
            _mm_prefetch(self.slots.as_ptr().add(self.bucket(key)) as *const i8, _MM_HINT_T0);
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = key;
    }

    #[inline]
    pub fn probe(&self, key: u64) -> TtEntry {
        let b = self.bucket(key);
        for s in &self.slots[b..b + BUCKET] {
            let d = s[1].load(Ordering::Relaxed);
            if d != 0 && s[0].load(Ordering::Relaxed) ^ d == key {
                return unpack(key, d);
            }
        }
        TtEntry::default()
    }

    /// Write an entry; true when it replaced a different position.
    #[inline]
    pub fn store(&self, e: TtEntry) -> bool {
        let g = self.generation.load(Ordering::Relaxed);
        let d = e.mv.from as u64
            | (e.mv.to as u64) << 8
            | (e.mv.promo as u64) << 16
            | (e.mv.flags as u64) << 24
            | (e.score.clamp(i16::MIN as i32, i16::MAX as i32) as i16 as u16 as u64) << 32
            | (e.depth as u8 as u64) << 48
            | ((e.flag as u64 & 3) | (g as u64) << 2) << 56;
        let b = self.bucket(e.key);
        // Same position, else an empty slot, else the least valuable: shallow and old.
        let mut victim = b;
        let mut worst = i32::MAX;
        for i in b..b + BUCKET {
            let s = &self.slots[i];
            let old = s[1].load(Ordering::Relaxed);
            if old == 0 || s[0].load(Ordering::Relaxed) ^ old == e.key {
                if old != 0 && e.mv.is_null() {
                    // Keep the remembered move when the new result has none.
                    let keep = old & 0xFFFF_FFFF;
                    let d = (d & !0xFFFF_FFFF) | keep;
                    s[1].store(d, Ordering::Relaxed);
                    s[0].store(e.key ^ d, Ordering::Relaxed);
                    return false;
                }
                s[1].store(d, Ordering::Relaxed);
                s[0].store(e.key ^ d, Ordering::Relaxed);
                return false;
            }
            let age = ((g as i32 - ((old >> 58) as i32)) & 63) * 8;
            let value = (old >> 48) as u8 as i8 as i32 - age;
            if value < worst {
                worst = value;
                victim = i;
            }
        }
        let s = &self.slots[victim];
        s[1].store(d, Ordering::Relaxed);
        s[0].store(e.key ^ d, Ordering::Relaxed);
        true
    }

    pub fn clear(&self) {
        for s in &self.slots {
            s[0].store(0, Ordering::Relaxed);
            s[1].store(0, Ordering::Relaxed);
        }
    }

    /// The whole table: slots, used slots, entries per depth (0..=31, deeper counted
    /// in the last) and per bound kind (exact, lower, upper).
    pub fn census(&self) -> TtCensus {
        let mut c = TtCensus { slots: self.slots.len() as u64, used: 0, by_depth: vec![0; 32], exact: 0, lower: 0, upper: 0, mb: self.mb };
        for s in &self.slots {
            let d = s[1].load(Ordering::Relaxed);
            if d == 0 {
                continue;
            }
            c.used += 1;
            let depth = ((d >> 48) as u8 as i8).max(0) as usize;
            c.by_depth[depth.min(31)] += 1;
            match (d >> 56) as u8 & 3 {
                EXACT => c.exact += 1,
                LOWER => c.lower += 1,
                _ => c.upper += 1,
            }
        }
        c
    }

    /// Per mille of slots in use (a sample of the first thousand).
    pub fn fill_permille(&self) -> u32 {
        let n = self.slots.len().min(1000);
        (self.slots[..n].iter().filter(|s| s[1].load(Ordering::Relaxed) != 0).count() * 1000 / n.max(1)) as u32
    }
}

/// What the transposition table holds (the Lab's table inspector).
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TtCensus {
    pub slots: u64,
    pub used: u64,
    pub by_depth: Vec<u64>,
    pub exact: u64,
    pub lower: u64,
    pub upper: u64,
    pub mb: u16,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn margins_clamp_and_round_trip() {
        let mut m = SearchMargins::default();
        assert!(m.set("rfp", 10_000));
        assert_eq!(m.get("rfp"), Some(300));
        assert!(!m.set("nope", 1));
        for s in MARGIN_SPECS {
            assert_eq!(SearchMargins::default().get(s.key), Some(s.default), "{}", s.key);
        }
        let old: SearchFeatures = serde_json::from_str(r#"{"pvs":false}"#).unwrap();
        assert!(!old.pvs && old.singular && old.margins == SearchMargins::default(), "older saved switches load with the new defaults");
    }

    #[test]
    fn shared_table_round_trips_every_field() {
        let t = SharedTt::new(1);
        let e = TtEntry { key: 0xDEAD_BEEF_1234_5678, mv: Move { from: 200, to: 17, promo: 3, flags: 9 }, score: -29_950, depth: 42, flag: UPPER };
        assert!(!t.store(e));
        // Same bucket, other keys: they fill the bucket, then the shallowest goes.
        for k in 1..BUCKET as u64 {
            assert!(!t.store(TtEntry { key: e.key ^ (k << 40), depth: 50, ..e }), "free slots first");
        }
        assert!(t.store(TtEntry { key: e.key ^ (9 << 40), depth: 60, ..e }), "a full bucket replaces");
        assert_eq!(t.probe(e.key).flag, 0, "the shallowest entry (depth 42) was the one replaced");
        assert_eq!(t.probe(e.key ^ (1 << 40)).depth, 50);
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
    /// Searched by ForgeMAX (whose net, if any, the mind view may show).
    pub forgemax: bool,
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
    /// The same moves in uci (from and to squares), for views that draw them.
    pub top_uci: Vec<String>,
    pub aspiration_fail: bool,
    /// The expected line at this depth: (SAN, uci) per move.
    pub pv: Vec<(String, String)>,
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
        let line = |moves: &[Move]| {
            let mut p = *pos;
            let mut out = vec![];
            for &m in moves {
                let l = r.legal_moves(&p);
                if !l.contains(&m) {
                    break;
                }
                out.push((san(r, &p, m, &l), r.uci(m)));
                r.apply(&mut p, m, None);
            }
            out
        };
        let thoughts = res
            .iters
            .iter()
            .map(|it| Thought { depth: it.depth, nodes: it.nodes, millis: it.millis, top: it.top.iter().map(|&(m, s)| (san(r, pos, m, &legal), s)).collect(), top_uci: it.top.iter().map(|&(m, _)| r.uci(m)).collect(), aspiration_fail: it.aspiration_fail, pv: line(&it.pv) })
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
        LastSearch { engine: engine.to_string(), board: r.board.id.clone(), depth: res.depth, nodes: res.nodes, millis: res.millis, stats: res.stats, tt_fill_permille, thoughts, pv, fen: to_fen(r, pos).unwrap_or_default(), seq: 0, forgemax: false }
    }
}

/// One finished depth of another engine, moves in uci: (depth, nodes, ms, top, pv).
pub type UciIter = (u32, u64, u64, Vec<(String, i32)>, Vec<String>);

impl LastSearch {
    /// The Lab's record of a search by an engine that speaks uci moves (ForgeMAX).
    pub fn of_uci(engine: &str, r: &Rules, pos: &Position, iters: &[UciIter], nodes: u64, millis: u64, tt_fill_permille: u32) -> LastSearch {
        use crate::core::notation::{san, to_fen};
        let find = |p: &Position, u: &str| r.legal_moves(p).into_iter().find(|&m| r.uci(m) == u);
        let line = |moves: &[String]| {
            let mut p = *pos;
            let mut out = vec![];
            for u in moves {
                let Some(m) = find(&p, u) else { break };
                out.push((san(r, &p, m, &r.legal_moves(&p)), u.clone()));
                r.apply(&mut p, m, None);
            }
            out
        };
        let legal = r.legal_moves(pos);
        let thoughts: Vec<Thought> = iters
            .iter()
            .map(|(depth, n, ms, top, pv)| {
                let top: Vec<(Move, i32)> = top.iter().filter_map(|(u, s)| find(pos, u).map(|m| (m, *s))).collect();
                Thought { depth: *depth, nodes: *n, millis: *ms, top: top.iter().map(|&(m, s)| (san(r, pos, m, &legal), s)).collect(), top_uci: top.iter().map(|&(m, _)| r.uci(m)).collect(), aspiration_fail: false, pv: line(pv) }
            })
            .collect();
        let pv = thoughts.last().map(|t| t.pv.iter().map(|(s, _)| s.clone()).collect()).unwrap_or_default();
        LastSearch { engine: engine.to_string(), board: r.board.id.clone(), depth: thoughts.last().map_or(0, |t| t.depth), nodes, millis, stats: SearchStats::default(), tt_fill_permille, thoughts, pv, fen: to_fen(r, pos).unwrap_or_default(), seq: 0, forgemax: true }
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
