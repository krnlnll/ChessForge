//! Engine Lab matches: engine-vs-engine games between Lab configurations (search
//! switches + margins + an opening book plan), or against an installed UCI engine
//! as an anchor. On top of them: a sequential test (SPRT) that stops as soon as the
//! result is clear, a round-robin league, and SPSA auto-tuning of the margins.
//! Openings come from a book and each one is played twice with colours swapped.
use super::jobs::Ctx;
use crate::book::BookLine;
use crate::books::{self, BookPlan, Pick};
use crate::core::game::{Game, Outcome};
use crate::core::rules::Rules;
use crate::engines::internal::{InternalEngine, Limits, SearchFeatures};
use crate::engines::styles::Rng;
use crate::engines::uci::UciEngine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// One side of a match.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contender {
    pub name: String,
    #[serde(default)]
    pub features: SearchFeatures,
    /// Its own opening book (after the shared starting moves), if any.
    #[serde(default)]
    pub book: Option<BookPlan>,
    /// Id of an installed UCI engine to play instead of the internal one (the anchor).
    #[serde(default)]
    pub anchor: Option<String>,
    /// Ask the anchor to play at this Elo (UCI_LimitStrength / Skill Level).
    #[serde(default)]
    pub anchor_elo: Option<u32>,
    /// The anchor's program, filled in from your installed engines (never from the UI).
    #[serde(skip)]
    pub anchor_path: Option<String>,
    /// Evaluation weights for the internal engine (None = the built-in ones).
    #[serde(default)]
    pub params: Option<crate::engines::internal::eval::EvalParams>,
    /// Extra UCI options for the anchor (name, value), from the command-line runner only.
    #[serde(skip)]
    pub uci_options: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchSettings {
    /// Thinking time per move.
    pub ms: u64,
    /// Nodes per move instead of time (0 = use the time). Results then do not depend
    /// on how busy the machine is.
    pub nodes: u64,
    /// Where the starting moves come from (each played twice, colours swapped).
    pub openings: BookPlan,
    pub max_games: u32,
    /// Games played at the same time (0 = one per core but one).
    pub workers: u32,
    /// SPRT hypotheses: Elo difference H0 and H1.
    pub elo0: f64,
    pub elo1: f64,
    pub seed: u64,
}

impl Default for MatchSettings {
    fn default() -> Self {
        MatchSettings { ms: 60, nodes: 0, openings: BookPlan { book: books::NAMED_ID.into(), pick: Pick::Any, line: None, max_plies: 8 }, max_games: 400, workers: 0, elo0: 0.0, elo1: 15.0, seed: 1 }
    }
}

impl MatchSettings {
    pub fn sanitized(mut self) -> Self {
        self.ms = self.ms.clamp(10, 5000);
        self.nodes = self.nodes.min(10_000_000);
        self.max_games = (self.max_games.clamp(2, 4000) / 2) * 2;
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) as u32;
        // Auto: one core free and at most 5 (a strength reading needs a core per game);
        // up to 100 when asked (the UI warns that the Elo is then unreliable).
        self.workers = if self.workers == 0 { cores.saturating_sub(1).clamp(1, 5) } else { self.workers }.clamp(1, 100);
        self.elo0 = self.elo0.clamp(-200.0, 200.0);
        self.elo1 = self.elo1.clamp(self.elo0 + 1.0, 400.0);
        self
    }
}

/// Wins, draws and losses of the first side.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Wdl {
    pub w: u32,
    pub d: u32,
    pub l: u32,
}

impl Wdl {
    pub fn add(&mut self, score: f64) {
        if score > 0.75 {
            self.w += 1;
        } else if score < 0.25 {
            self.l += 1;
        } else {
            self.d += 1;
        }
    }
    pub fn games(&self) -> u32 {
        self.w + self.d + self.l
    }
    pub fn score(&self) -> f64 {
        (self.w as f64 + self.d as f64 / 2.0) / self.games().max(1) as f64
    }
}

fn expected(elo: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-elo / 400.0))
}

/// Elo difference from a score fraction (clamped away from 0 and 1).
pub fn elo_of(score: f64) -> f64 {
    let s = score.clamp(0.001, 0.999);
    -400.0 * (1.0 / s - 1.0).log10()
}

/// Elo estimate and its 95 % margin.
pub fn elo(r: &Wdl) -> (f64, f64) {
    let n = r.games() as f64;
    if n == 0.0 {
        return (0.0, 0.0);
    }
    let s = r.score();
    let (w, d, l) = (r.w as f64 / n, r.d as f64 / n, r.l as f64 / n);
    let var = w * (1.0 - s).powi(2) + d * (0.5 - s).powi(2) + l * s.powi(2);
    let se = (var / n).sqrt();
    let lo = elo_of(s - 1.96 * se);
    let hi = elo_of(s + 1.96 * se);
    (elo_of(s), ((hi - lo) / 2.0).min(999.0))
}

/// Log-likelihood ratio of H1 (elo1) against H0 (elo0), normal approximation of the
/// game results; and the bounds for alpha = beta = 5 %.
/// Games an SPRT plays before it may stop (a handful of decisive games has almost no
/// variance, which would make the likelihood ratio explode).
pub const MIN_SPRT_GAMES: u32 = 32;

/// The SPRT verdict after another pair. A verdict is final: pairs still being played
/// when it was reached only add games. Before MIN_SPRT_GAMES nothing is decided.
pub fn decide(current: &'static str, games: u32, llr: f64, lo: f64, hi: f64) -> &'static str {
    if current != "running" || games < MIN_SPRT_GAMES {
        current
    } else if llr >= hi {
        "h1"
    } else if llr <= lo {
        "h0"
    } else {
        "running"
    }
}

/// Elo margin (95 %) from pair results: penta[k] = pairs where the first side scored
/// k/2 points over the two games of the pair. Pairs share an opening, so this margin
/// is the honest one; the per-game margin assumes games are independent.
pub fn penta_error(penta: &[u32; 5]) -> f64 {
    let n: u32 = penta.iter().sum();
    if n < 2 {
        return 0.0;
    }
    let n = n as f64;
    let mean = penta.iter().enumerate().map(|(k, c)| k as f64 / 4.0 * *c as f64).sum::<f64>() / n;
    let var = penta.iter().enumerate().map(|(k, c)| (k as f64 / 4.0 - mean).powi(2) * *c as f64).sum::<f64>() / n;
    let se = (var / n).sqrt();
    ((elo_of(mean + 1.96 * se) - elo_of(mean - 1.96 * se)) / 2.0).min(999.0)
}

pub fn sprt(r: &Wdl, elo0: f64, elo1: f64) -> (f64, f64, f64) {
    let (lower, upper) = ((0.05f64 / 0.95).ln(), (0.95f64 / 0.05).ln());
    let n = r.games() as f64;
    if n < 2.0 {
        return (0.0, lower, upper);
    }
    let s = r.score();
    let (w, d, l) = (r.w as f64 / n, r.d as f64 / n, r.l as f64 / n);
    let var = (w * (1.0 - s).powi(2) + d * (0.5 - s).powi(2) + l * s.powi(2)).max(1e-4);
    let (s0, s1) = (expected(elo0), expected(elo1));
    (n * (s1 - s0) * (2.0 * s - s0 - s1) / (2.0 * var), lower, upper)
}

/// The same test on pair results (pentanomial): each pair shares an opening, so its
/// two games are not independent; the per-pair variance is the honest one.
pub fn sprt_penta(penta: &[u32; 5], elo0: f64, elo1: f64) -> (f64, f64, f64) {
    let (lower, upper) = ((0.05f64 / 0.95).ln(), (0.95f64 / 0.05).ln());
    let n: u32 = penta.iter().sum();
    if n < 2 {
        return (0.0, lower, upper);
    }
    let n = n as f64;
    let mean = penta.iter().enumerate().map(|(k, c)| k as f64 / 4.0 * *c as f64).sum::<f64>() / n;
    let var = (penta.iter().enumerate().map(|(k, c)| (k as f64 / 4.0 - mean).powi(2) * *c as f64).sum::<f64>() / n).max(1e-4);
    let (s0, s1) = (expected(elo0), expected(elo1));
    (n * (s1 - s0) * (2.0 * mean - s0 - s1) / (2.0 * var), lower, upper)
}

enum Player {
    Internal(Box<InternalEngine>),
    Uci(Box<UciEngine>),
}

fn player(c: &Contender, rules: &Arc<Rules>) -> Result<Player, String> {
    match &c.anchor_path {
        Some(path) => {
            let mut e = UciEngine::start(path)?;
            e.limit_strength(c.anchor_elo)?;
            for (n, v) in &c.uci_options {
                e.set_option(n, v)?;
            }
            Ok(Player::Uci(Box::new(e)))
        }
        None => {
            let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..c.features });
            if let Some(p) = c.params {
                e.params = p;
            }
            Ok(Player::Internal(Box::new(e)))
        }
    }
}

/// How a game ended.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOut {
    /// 1 = White won, 0.5 = draw, 0 = Black won.
    pub white: f64,
    pub plies: u32,
    pub reason: String,
}

struct Side<'a> {
    p: &'a mut Player,
    c: &'a Contender,
    lines: &'a [BookLine],
}

/// How long each move may take: a fixed time, a fixed node count, or game clocks.
#[derive(Debug, Clone, Copy)]
pub struct Tc {
    pub ms: u64,
    /// Nodes per move instead of the time (0 = use the time).
    pub nodes: u64,
    /// Clocks: (base ms, increment ms) per side. A side that overruns its clock loses.
    pub clock: Option<(u64, u64)>,
}

/// Time a clock may overrun before the side loses on time (process and pipe latency).
const CLOCK_MARGIN_MS: u64 = 50;

/// One game from `opening` (uci moves), with adjudication: a side that sees itself
/// 10 pawns up (or down) for 4 moves in a row wins (loses); a long quiet equal game is a draw.
fn play(rules: &Arc<Rules>, white: Side, black: Side, opening: &[String], tc: Tc, seed: u64, stop: &AtomicBool) -> Result<GameOut, String> {
    let Tc { ms, nodes, clock } = tc;
    let mut left = [clock.map_or(0, |c| c.0); 2];
    let mut g = Game::new(rules.clone());
    let mut moves: Vec<String> = vec![];
    for u in opening {
        g.play_uci(u).map_err(|e| format!("opening move {}: {}", u, e))?;
        moves.push(u.clone());
    }
    let mut sides = [white, black];
    for s in sides.iter_mut() {
        match s.p {
            Player::Internal(e) => e.clear(),
            Player::Uci(e) => e.new_game()?,
        }
    }
    let mut rng = Rng::new(seed);
    let (mut high, mut low, mut quiet) = ([0u32; 2], [0u32; 2], 0u32);
    let end = |white: f64, g: &Game, reason: &str| Ok(GameOut { white, plies: g.moves.len() as u32, reason: reason.into() });
    while g.moves.len() < 300 {
        match g.outcome() {
            Outcome::Ongoing => {}
            Outcome::Win { team, reason } => return end(if team == 0 { 1.0 } else { 0.0 }, &g, &reason),
            Outcome::Draw { reason } => return end(0.5, &g, &reason),
        }
        if stop.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let side = g.current().side as usize & 1;
        let s = &mut sides[side];
        let ply = g.moves.len();
        let from_book = s.c.book.as_ref().and_then(|plan| books::pick(s.lines, plan, rules, g.current(), ply, &mut rng));
        let started = std::time::Instant::now();
        let (uci, score) = match from_book {
            Some((u, _)) => (u, None),
            None => match s.p {
                Player::Internal(e) => {
                    let limits = match clock {
                        Some((_, inc)) => Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: (left[side] / 25 + inc * 3 / 4).min(left[side].saturating_sub(30)).max(5) },
                        None if nodes > 0 => Limits { max_depth: 64, max_nodes: nodes, move_time_ms: u64::MAX / 4 },
                        None => Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: ms },
                    };
                    let res = e.search(g.current(), &g.history_hashes(), limits, false, None);
                    let best = res.moves.first().ok_or("no move")?;
                    (rules.uci(best.mv), Some(best.score))
                }
                Player::Uci(e) => {
                    let res = match clock {
                        Some((_, inc)) => e.go_clock(&moves, left[0], left[1], inc, stop)?,
                        None => e.go(None, &moves, None, (nodes > 0).then_some(nodes), if nodes > 0 { 60_000 } else { ms }, 1, stop)?,
                    };
                    (res.bestmove.clone(), res.lines.first().map(|l| l.score))
                }
            },
        };
        if let Some((_, inc)) = clock {
            let used = started.elapsed().as_millis() as u64;
            if used > left[side] + CLOCK_MARGIN_MS {
                return end(if side == 0 { 0.0 } else { 1.0 }, &g, "lost on time");
            }
            left[side] = left[side].saturating_sub(used) + inc;
        }
        if g.play_uci(&uci).is_err() {
            // An engine that plays an illegal move loses.
            return end(if side == 0 { 0.0 } else { 1.0 }, &g, "illegal move");
        }
        moves.push(uci);
        if let Some(sc) = score {
            high[side] = if sc >= 1000 { high[side] + 1 } else { 0 };
            low[side] = if sc <= -1000 { low[side] + 1 } else { 0 };
            quiet = if ply > 80 && sc.abs() <= 8 { quiet + 1 } else { 0 };
            if high[side] >= 4 {
                return end(if side == 0 { 1.0 } else { 0.0 }, &g, "adjudicated win");
            }
            if low[side] >= 4 {
                return end(if side == 0 { 0.0 } else { 1.0 }, &g, "adjudicated loss");
            }
            if quiet >= 10 {
                return end(0.5, &g, "adjudicated draw");
            }
        }
    }
    end(0.5, &g, "move limit")
}

/// Book lines a contender's plan needs (empty without a plan).
pub fn book_lines(db: &crate::data::Db, c: &Contender) -> Result<Vec<BookLine>, String> {
    match &c.book {
        Some(plan) => {
            books::sanitize(db, plan.clone())?;
            books::lines(db, &plan.book).ok_or_else(|| "no such book".into())
        }
        None => Ok(vec![]),
    }
}

/// The starting moves for a match (at least one line is required).
pub fn match_openings(db: &crate::data::Db, s: &MatchSettings) -> Result<Vec<(String, Vec<String>)>, String> {
    let plan = books::sanitize(db, s.openings.clone())?;
    let lines = books::lines(db, &plan.book).ok_or("no such book")?;
    let o = books::openings(&lines, &plan, (s.max_games as usize / 2).max(1), s.seed);
    if o.is_empty() {
        return Err("the opening book has no line for these settings".into());
    }
    Ok(o)
}

/// Everything a set of workers needs to play pairs of games between two contenders.
pub struct Pairing<'a> {
    pub rules: &'a Arc<Rules>,
    pub a: &'a Contender,
    pub b: &'a Contender,
    pub a_lines: &'a [BookLine],
    pub b_lines: &'a [BookLine],
    pub openings: &'a [(String, Vec<String>)],
    pub ms: u64,
    pub nodes: u64,
    pub seed: u64,
    /// Game clocks (base ms, increment ms) instead of a time per move.
    pub clock: Option<(u64, u64)>,
}

/// Play pairs `0..pairs` on `workers` threads (pair i uses opening i, A white then
/// black). `on_pair(i, a_score_as_white, a_score_as_black)` returns false to stop.
pub fn run_pairs(p: &Pairing, pairs: usize, workers: usize, stop: &AtomicBool, on_pair: &(dyn Fn(usize, f64, f64, [&str; 2]) -> bool + Sync)) -> Result<(), String> {
    let next = AtomicUsize::new(0);
    let halt = AtomicBool::new(false);
    let first_err: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|sc| {
        for _ in 0..workers.max(1).min(pairs.max(1)) {
            sc.spawn(|| {
                let (mut pa, mut pb) = match (player(p.a, p.rules), player(p.b, p.rules)) {
                    (Ok(a), Ok(b)) => (a, b),
                    (Err(e), _) | (_, Err(e)) => {
                        first_err.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(e);
                        halt.store(true, Ordering::Relaxed);
                        return;
                    }
                };
                loop {
                    if halt.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= pairs {
                        return;
                    }
                    let (_, opening) = &p.openings[i % p.openings.len()];
                    let seed = p.seed ^ (i as u64).wrapping_mul(0x9E37_79B9);
                    let g1 = play(p.rules, Side { p: &mut pa, c: p.a, lines: p.a_lines }, Side { p: &mut pb, c: p.b, lines: p.b_lines }, opening, Tc { ms: p.ms, nodes: p.nodes, clock: p.clock }, seed, stop);
                    let g2 = g1.as_ref().ok().map(|_| play(p.rules, Side { p: &mut pb, c: p.b, lines: p.b_lines }, Side { p: &mut pa, c: p.a, lines: p.a_lines }, opening, Tc { ms: p.ms, nodes: p.nodes, clock: p.clock }, seed ^ 1, stop));
                    match (g1, g2) {
                        (Ok(x), Some(Ok(y))) => {
                            if !on_pair(i, x.white, 1.0 - y.white, [&x.reason, &y.reason]) {
                                halt.store(true, Ordering::Relaxed);
                            }
                        }
                        (Err(e), _) | (_, Some(Err(e))) => {
                            if e != "cancelled" {
                                first_err.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(e);
                            }
                            halt.store(true, Ordering::Relaxed);
                        }
                        _ => {}
                    }
                }
            });
        }
    });
    match first_err.into_inner().unwrap_or_else(|e| e.into_inner()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// SPRT match: A (the candidate) against B (the reference), stopping when the test
/// accepts H1 ("A is at least elo1 better"), accepts H0 ("not better than elo0"),
/// or the game limit is reached.
pub fn sprt_match(ctx: &Ctx, rules: &Arc<Rules>, a: &Contender, b: &Contender, a_lines: &[BookLine], b_lines: &[BookLine], openings: &[(String, Vec<String>)], s: &MatchSettings) -> Result<serde_json::Value, String> {
    let wdl = Mutex::new(Wdl::default());
    let penta = Mutex::new([0u32; 5]);
    let curve: Mutex<Vec<(u32, f64, f64)>> = Mutex::new(vec![]);
    let verdict: Mutex<&'static str> = Mutex::new("running");
    let pairing = Pairing { rules, a, b, a_lines, b_lines, openings, ms: s.ms, nodes: s.nodes, seed: s.seed, clock: None };
    let report = |r: &Wdl, p: &[u32; 5], curve: &[(u32, f64, f64)], verdict: &str| {
        let (e, err) = elo(r);
        let (llr, lo, hi) = sprt(r, s.elo0, s.elo1);
        json!({ "a": a.name, "b": b.name, "wdl": r, "elo": e, "eloError": err, "llr": llr, "lower": lo, "upper": hi, "elo0": s.elo0, "elo1": s.elo1,
                "verdict": verdict, "penta": p, "pentaError": penta_error(p), "curve": curve, "ms": s.ms, "nodes": s.nodes, "openingBook": s.openings.book, "maxGames": s.max_games,
                "anchor": a.anchor.is_some() || b.anchor.is_some(), "anchorElo": b.anchor_elo.or(a.anchor_elo) })
    };
    let stop = ctx.stop_flag();
    run_pairs(&pairing, s.max_games as usize / 2, s.workers as usize, &stop, &|_, x, y, _| {
        let mut r = wdl.lock().unwrap_or_else(|e| e.into_inner());
        r.add(x);
        r.add(y);
        let mut p = penta.lock().unwrap_or_else(|e| e.into_inner());
        p[((x + y) * 2.0).round().clamp(0.0, 4.0) as usize] += 1;
        let (llr, lo, hi) = sprt(&r, s.elo0, s.elo1);
        let mut c = curve.lock().unwrap_or_else(|e| e.into_inner());
        c.push((r.games(), llr, elo(&r).0));
        let mut verdict = verdict.lock().unwrap_or_else(|e| e.into_inner());
        *verdict = decide(*verdict, r.games(), llr, lo, hi);
        let v = *verdict;
        ctx.progress(r.games() as f32 / s.max_games as f32, report(&r, &p, &c, v));
        v == "running"
    })?;
    let r = *wdl.lock().unwrap_or_else(|e| e.into_inner());
    let v = match *verdict.lock().unwrap_or_else(|e| e.into_inner()) {
        "running" => "inconclusive",
        v => v,
    };
    let c = curve.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let p = *penta.lock().unwrap_or_else(|e| e.into_inner());
    Ok(report(&r, &p, &c, v))
}

/// Ratings from a results table (score[i][j] = points of i against j, games[i][j]):
/// a logistic fit with the average at 0.
pub fn fit_ratings(score: &[Vec<f64>], games: &[Vec<u32>]) -> Vec<f64> {
    let n = score.len();
    let mut r = vec![0.0f64; n];
    for _ in 0..3000 {
        let mut next = r.clone();
        for i in 0..n {
            let (mut s, mut e, mut g) = (0.0, 0.0, 0.0);
            for j in 0..n {
                if i == j || games[i][j] == 0 {
                    continue;
                }
                let gij = games[i][j] as f64;
                s += score[i][j];
                e += gij * expected(r[i] - r[j]);
                g += gij;
            }
            if g > 0.0 {
                next[i] = (r[i] + 0.5 * 400.0 / std::f64::consts::LN_10 * (s - e) / g * 4.0).clamp(-1000.0, 1000.0);
            }
        }
        let mean = next.iter().sum::<f64>() / n.max(1) as f64;
        r = next.into_iter().map(|x| x - mean).collect();
    }
    r
}

/// Round-robin league: every pair plays `pairs_each` pairs of games.
pub fn league(ctx: &Ctx, rules: &Arc<Rules>, players: &[Contender], lines: &[Vec<BookLine>], openings: &[(String, Vec<String>)], s: &MatchSettings, pairs_each: usize) -> Result<serde_json::Value, String> {
    let n = players.len();
    let score = Mutex::new(vec![vec![0.0f64; n]; n]);
    let games = Mutex::new(vec![vec![0u32; n]; n]);
    let matchups: Vec<(usize, usize)> = (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))).collect();
    let total = (matchups.len() * pairs_each * 2) as f32;
    let report = |score: &[Vec<f64>], games: &[Vec<u32>], done: bool| {
        let ratings = fit_ratings(score, games);
        let rows: Vec<_> = (0..n)
            .map(|i| {
                let g: u32 = games[i].iter().sum();
                let pts: f64 = score[i].iter().sum();
                let p = pts / g.max(1) as f64;
                let err = if g > 0 { (1.96 * (p.clamp(0.02, 0.98) * (1.0 - p.clamp(0.02, 0.98)) / g as f64).sqrt() * 400.0 / (std::f64::consts::LN_10 * p.clamp(0.02, 0.98) * (1.0 - p.clamp(0.02, 0.98)))).min(999.0) } else { 0.0 };
                json!({ "name": players[i].name, "games": g, "points": pts, "elo": ratings[i], "eloError": err })
            })
            .collect();
        json!({ "players": rows, "score": score, "games": games, "ms": s.ms, "done": done })
    };
    let stop = ctx.stop_flag();
    let mut played = 0usize;
    for &(i, j) in &matchups {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let pairing = Pairing { rules, a: &players[i], b: &players[j], a_lines: &lines[i], b_lines: &lines[j], openings, ms: s.ms, nodes: s.nodes, seed: s.seed ^ (i * 31 + j) as u64, clock: None };
        run_pairs(&pairing, pairs_each, s.workers as usize, &stop, &|_, x, y, _| {
            let (mut sc, mut gm) = (score.lock().unwrap_or_else(|e| e.into_inner()), games.lock().unwrap_or_else(|e| e.into_inner()));
            sc[i][j] += x + y;
            sc[j][i] += 2.0 - x - y;
            gm[i][j] += 2;
            gm[j][i] += 2;
            let done_games: u32 = gm.iter().flatten().sum::<u32>() / 2;
            ctx.progress(done_games as f32 / total, report(&sc, &gm, false));
            true
        })?;
        played += 1;
    }
    let (sc, gm) = (score.into_inner().unwrap_or_else(|e| e.into_inner()), games.into_inner().unwrap_or_else(|e| e.into_inner()));
    Ok(report(&sc, &gm, played == matchups.len()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpsaSettings {
    /// Margin keys to tune (see `MARGIN_SPECS`).
    pub keys: Vec<String>,
    pub iterations: u32,
}

impl Default for SpsaSettings {
    fn default() -> Self {
        SpsaSettings { keys: vec!["rfp".into(), "futility".into()], iterations: 100 }
    }
}

/// SPSA: each iteration plays the margins nudged up against the same margins nudged
/// down (random sign per margin) and moves every margin toward the side that scored
/// better. Steps shrink over time. Values are tracked in units of each margin's step.
pub fn spsa(ctx: &Ctx, rules: &Arc<Rules>, base: &SearchFeatures, openings: &[(String, Vec<String>)], s: &MatchSettings, sp: &SpsaSettings) -> Result<serde_json::Value, String> {
    use crate::engines::internal::tune::MARGIN_SPECS;
    let specs: Vec<_> = sp.keys.iter().filter_map(|k| MARGIN_SPECS.iter().find(|m| m.key == k)).copied().collect();
    if specs.is_empty() || specs.len() > 6 {
        return Err("choose 1 to 6 margins to tune".into());
    }
    let iters = sp.iterations.clamp(5, 2000) as usize;
    let mut theta: Vec<f64> = specs.iter().map(|m| base.margins.get(m.key).unwrap_or(m.default) as f64 / m.step as f64).collect();
    let start = theta.clone();
    let big_a = iters as f64 / 10.0;
    let (a0, c0) = (8.0 * (1.0 + big_a).powf(0.602), 2.0);
    let mut rng = Rng::new(s.seed.max(1));
    let mut trail: Vec<Vec<f64>> = vec![];
    let stop = ctx.stop_flag();
    let config = |t: &[f64]| {
        let mut f = *base;
        for (m, v) in specs.iter().zip(t) {
            f.margins.set(m.key, (v * m.step as f64).round() as i32);
        }
        f
    };
    let report = |theta: &[f64], trail: &[Vec<f64>], k: usize| {
        let best = config(theta);
        json!({ "keys": specs.iter().map(|m| m.key).collect::<Vec<_>>(), "start": start.iter().zip(&specs).map(|(v, m)| (v * m.step as f64).round()).collect::<Vec<_>>(),
                "values": specs.iter().map(|m| best.margins.get(m.key)).collect::<Vec<_>>(), "trail": trail, "iteration": k, "iterations": iters, "margins": best.margins })
    };
    for k in 0..iters {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let ck = c0 / ((k + 1) as f64).powf(0.101);
        let ak = a0 / ((k + 1) as f64 + big_a).powf(0.602);
        let delta: Vec<f64> = specs.iter().map(|_| if rng.below(2) == 0 { -1.0 } else { 1.0 }).collect();
        let plus: Vec<f64> = theta.iter().zip(&delta).map(|(t, d)| t + ck * d).collect();
        let minus: Vec<f64> = theta.iter().zip(&delta).map(|(t, d)| t - ck * d).collect();
        let a = Contender { name: "+".into(), features: config(&plus), book: None, anchor: None, anchor_elo: None, anchor_path: None, params: None, uci_options: vec![] };
        let b = Contender { name: "-".into(), features: config(&minus), ..a.clone() };
        let pts = Mutex::new((0.0f64, 0u32));
        let pairing = Pairing { rules, a: &a, b: &b, a_lines: &[], b_lines: &[], openings, ms: s.ms, nodes: s.nodes, seed: s.seed ^ (k as u64).wrapping_mul(0x5851_F42D), clock: None };
        let offset = (k * s.workers as usize) % openings.len().max(1);
        let rotated: Vec<_> = openings.iter().cycle().skip(offset).take(openings.len()).cloned().collect();
        run_pairs(&Pairing { openings: &rotated, ..pairing }, s.workers as usize, s.workers as usize, &stop, &|_, x, y, _| {
            let mut p = pts.lock().unwrap_or_else(|e| e.into_inner());
            p.0 += x + y;
            p.1 += 2;
            true
        })?;
        let (points, games) = pts.into_inner().unwrap_or_else(|e| e.into_inner());
        if games == 0 {
            break;
        }
        // Score of "+" minus score of "-", per game, in -1..1.
        let r = (2.0 * points - games as f64) / games as f64;
        for (i, m) in specs.iter().enumerate() {
            let lo = m.min as f64 / m.step as f64;
            let hi = m.max as f64 / m.step as f64;
            theta[i] = (theta[i] + ak * r / (2.0 * ck) * delta[i]).clamp(lo, hi);
        }
        trail.push(theta.iter().zip(&specs).map(|(v, m)| v * m.step as f64).collect());
        ctx.progress((k + 1) as f32 / iters as f32, report(&theta, &trail, k + 1));
    }
    Ok(report(&theta, &trail, trail.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprt_and_elo_math() {
        let even = Wdl { w: 100, d: 100, l: 100 };
        assert!(elo(&even).0.abs() < 1e-9 && elo(&even).1 > 10.0);
        let (llr, lo, hi) = sprt(&even, 0.0, 15.0);
        assert!(llr < 0.0 && lo < 0.0 && hi > 0.0, "an even score leans to H0");
        // Pairs that always split 1-1 have no spread; mixed pairs do.
        assert_eq!(penta_error(&[0, 0, 50, 0, 0]), 0.0);
        let wide = penta_error(&[10, 0, 0, 0, 10]);
        assert!(wide > 100.0 && penta_error(&[0, 10, 0, 10, 0]) < wide);
        let strong = Wdl { w: 300, d: 100, l: 100 };
        assert!(sprt(&strong, 0.0, 15.0).0 > hi, "a big plus accepts H1");
        assert!((elo_of(0.75) - 190.85).abs() < 0.1);
        // Two straight wins would give a huge ratio: too few games to stop on.
        let two = Wdl { w: 2, d: 0, l: 0 };
        assert!(sprt(&two, 0.0, 15.0).0 > hi);
        assert_eq!(decide("running", 2, sprt(&two, 0.0, 15.0).0, lo, hi), "running");
        assert_eq!(decide("running", 40, 9.0, lo, hi), "h1");
        assert_eq!(decide("h1", 42, 0.0, lo, hi), "h1", "a verdict stays");
        let mut r = Wdl::default();
        r.add(1.0);
        r.add(0.5);
        r.add(0.0);
        assert_eq!(r, Wdl { w: 1, d: 1, l: 1 });
        let s = MatchSettings { max_games: 3, elo0: 5.0, elo1: 0.0, ms: 1, workers: 999, ..MatchSettings::default() }.sanitized();
        assert_eq!((s.max_games, s.elo1, s.ms, s.workers), (2, 6.0, 10, 100));
        assert!((1..=5).contains(&MatchSettings::default().sanitized().workers));
    }

    #[test]
    fn league_ratings_order_by_results() {
        // A beats B 3-1, B beats C 3-1, A beats C 4-0.
        let score = vec![vec![0.0, 3.0, 4.0], vec![1.0, 0.0, 3.0], vec![0.0, 1.0, 0.0]];
        let games = vec![vec![0, 4, 4], vec![4, 0, 4], vec![4, 4, 0]];
        let r = fit_ratings(&score, &games);
        assert!(r[0] > r[1] && r[1] > r[2], "{:?}", r);
        assert!(r.iter().sum::<f64>().abs() < 1e-6);
    }

    #[test]
    fn a_short_match_plays_both_colours_and_counts_every_game() {
        let rules = Arc::new(crate::core::standard_rules());
        let a = Contender { name: "A".into(), features: SearchFeatures::default(), book: None, anchor: None, anchor_elo: None, anchor_path: None, params: None, uci_options: vec![] };
        let b = Contender { name: "B".into(), features: SearchFeatures::classic(), ..a.clone() };
        let openings = crate::books::openings(crate::books::named(), &BookPlan { book: books::NAMED_ID.into(), pick: Pick::Any, line: None, max_plies: 6 }, 2, 9);
        let s = MatchSettings { ms: 15, max_games: 4, workers: 2, ..MatchSettings::default() }.sanitized();
        let v = sprt_match(&super::super::jobs::detached(), &rules, &a, &b, &[], &[], &openings, &s).unwrap();
        let wdl: Wdl = serde_json::from_value(v["wdl"].clone()).unwrap();
        assert_eq!(wdl.games(), 4);
        assert!(["h0", "h1", "inconclusive"].contains(&v["verdict"].as_str().unwrap()));
        // A book plan forces its line's moves for its side.
        let alien = Contender { book: Some(BookPlan { book: books::NAMED_ID.into(), pick: Pick::Line, line: Some("Caro-Kann Defense: Alien Gambit".into()), max_plies: 11 }), ..a.clone() };
        let mut pa = player(&alien, &rules).unwrap();
        let mut pb = player(&b, &rules).unwrap();
        let out = play(&rules, Side { p: &mut pa, c: &alien, lines: crate::books::named() }, Side { p: &mut pb, c: &b, lines: &[] }, &[], Tc { ms: 15, nodes: 0, clock: None }, 3, &AtomicBool::new(false)).unwrap();
        assert!(out.plies >= 1);
    }

    #[test]
    fn spsa_moves_margins_within_their_ranges() {
        let rules = Arc::new(crate::core::standard_rules());
        let openings = crate::books::openings(crate::books::named(), &BookPlan { book: books::NAMED_ID.into(), pick: Pick::Any, line: None, max_plies: 6 }, 4, 2);
        let s = MatchSettings { ms: 10, workers: 2, ..MatchSettings::default() }.sanitized();
        let v = spsa(&super::super::jobs::detached(), &rules, &SearchFeatures::default(), &openings, &s, &SpsaSettings { keys: vec!["rfp".into()], iterations: 5 }).unwrap();
        let rfp = v["values"][0].as_i64().unwrap();
        assert!((20..=300).contains(&rfp));
        assert_eq!(v["trail"].as_array().unwrap().len(), 5);
        assert!(spsa(&super::super::jobs::detached(), &rules, &SearchFeatures::default(), &openings, &s, &SpsaSettings { keys: vec![], iterations: 5 }).is_err());
    }
}

/// Strength checks of the Wave 9 switches with the parallel match runner:
/// `cargo test --release --lib wave9_switch_matches -- --ignored --nocapture`
/// (WAVE9_ONLY=<name> runs one row; WAVE9_GAMES sets the games per row).
#[cfg(test)]
mod strength {
    use super::*;

    #[test]
    #[ignore]
    fn wave9_switch_matches() {
        let rules = Arc::new(crate::core::standard_rules());
        let games: u32 = std::env::var("WAVE9_GAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
        let only = std::env::var("WAVE9_ONLY").ok();
        let s = MatchSettings { ms: 60, max_games: games, workers: 0, elo0: -10.0, elo1: 10.0, ..MatchSettings::default() }.sanitized();
        let openings = crate::books::openings(crate::books::named(), &s.openings, games as usize / 2, 11);
        let d = SearchFeatures::default();
        let rows: Vec<(&str, SearchFeatures)> = vec![
            ("all new off", SearchFeatures { countermove: false, cont_history: false, correction: false, singular: false, probcut: false, hanging_prune: false, ..d }),
            ("countermove off", SearchFeatures { countermove: false, ..d }),
            ("cont_history off", SearchFeatures { cont_history: false, ..d }),
            ("correction off", SearchFeatures { correction: false, ..d }),
            ("singular off", SearchFeatures { singular: false, ..d }),
            ("probcut off", SearchFeatures { probcut: false, ..d }),
            ("hanging_prune off", SearchFeatures { hanging_prune: false, ..d }),
        ];
        for (name, other) in rows {
            if only.as_deref().is_some_and(|o| o != name) {
                continue;
            }
            let a = Contender { name: "default".into(), features: d, book: None, anchor: None, anchor_elo: None, anchor_path: None, params: None, uci_options: vec![] };
            let b = Contender { name: name.into(), features: other, ..a.clone() };
            let v = sprt_match(&super::super::jobs::detached(), &rules, &a, &b, &[], &[], &openings, &s).unwrap();
            println!("default vs {:<18} {} elo {:+.0} +- {:.0} llr {:.2} {}", name, v["wdl"], v["elo"].as_f64().unwrap(), v["eloError"].as_f64().unwrap(), v["llr"].as_f64().unwrap(), v["verdict"]);
        }
    }
}


/// Strength of Wave 10 against the search and evaluation Wave 9 left:
/// `cargo test --release --lib wave10_matches -- --ignored --nocapture`
/// (W10_ONLY=<name> runs one row; W10_GAMES sets the games per row; W10_MS the time).
#[cfg(test)]
mod strength10 {
    use super::*;
    use crate::engines::internal::eval::EvalParams;

    #[test]
    #[ignore]
    fn wave10_matches() {
        let rules = Arc::new(crate::core::standard_rules());
        let games: u32 = std::env::var("W10_GAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
        let ms: u64 = std::env::var("W10_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
        let only = std::env::var("W10_ONLY").ok();
        let s = MatchSettings { ms, max_games: games, workers: 0, elo0: -10.0, elo1: 10.0, ..MatchSettings::default() }.sanitized();
        let openings = crate::books::openings(crate::books::named(), &s.openings, games as usize / 2, 13);
        let d = SearchFeatures::default();
        let old_eval = EvalParams { threats: 0, tempo: 0, ..EvalParams::default() };
        let rows: Vec<(&str, SearchFeatures, Option<EvalParams>)> = vec![
            ("wave 9", SearchFeatures::wave9(), Some(old_eval)),
            ("wave 9 search", SearchFeatures::wave9(), None),
            ("old eval terms", d, Some(old_eval)),
            ("see off", SearchFeatures { see: false, ..d }, None),
            ("capture_history off", SearchFeatures { capture_history: false, ..d }, None),
            ("razoring off", SearchFeatures { razoring: false, ..d }, None),
            ("recapture_ext off", SearchFeatures { recapture_ext: false, ..d }, None),
            ("pawn7_ext off", SearchFeatures { pawn7_ext: false, ..d }, None),
            ("lmr_log off", SearchFeatures { lmr_log: false, ..d }, None),
            ("null_verify off", SearchFeatures { null_verify: false, ..d }, None),
            ("q_checks on", SearchFeatures { q_checks: true, ..d }, None),
            ("eval_cache off", SearchFeatures { eval_cache: false, ..d }, None),
        ];
        for (name, other, params) in rows {
            if only.as_deref().is_some_and(|o| !o.split(',').any(|x| x == name)) {
                continue;
            }
            let a = Contender { name: "default".into(), features: d, book: None, anchor: None, anchor_elo: None, anchor_path: None, params: None, uci_options: vec![] };
            let b = Contender { name: name.into(), features: other, params, ..a.clone() };
            let t = std::time::Instant::now();
            let v = sprt_match(&super::super::jobs::detached(), &rules, &a, &b, &[], &[], &openings, &s).unwrap();
            println!("default vs {:<20} {} elo {:+.0} +- {:.0} llr {:.2} {} ({} s)", name, v["wdl"], v["elo"].as_f64().unwrap(), v["eloError"].as_f64().unwrap(), v["llr"].as_f64().unwrap(), v["verdict"], t.elapsed().as_secs());
        }
    }
}