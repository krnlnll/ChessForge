//! Engine Lab: the switches of the internal engine's search (saved in settings),
//! a benchmark on fixed positions, and an auto-tune that measures this computer.
//! Everything runs here; nothing is sent anywhere.
use crate::app::{lock, AppState, Inner};
use crate::core::notation::from_fen;
use crate::engines::internal::{tune, InternalEngine, Limits, SearchFeatures, SearchStats};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

type Res<T> = Result<T, String>;

pub const LAB_KEY: &str = "engineLab";
pub const TEXEL_KEY: &str = "texelParams";

/// Benchmark positions: opening, a busy middlegame, a tactical one, an endgame.
const SUITE: [&str; 5] = [
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP3PPP/R2QKB1R w KQ - 0 8",
    "2r3k1/5ppp/p2q4/1p1n4/3P4/P1N2Q2/1P3PPP/2R3K1 w - - 0 25",
    "8/5pk1/6p1/3P4/2K5/8/5PPP/8 w - - 0 40",
];

/// Load the saved switches at start.
pub fn load(inner: &Inner) {
    if let Some(f) = lock(&inner.db).get(LAB_KEY).and_then(|s| serde_json::from_str::<SearchFeatures>(&s).ok()) {
        tune::set_current(f);
    }
    tune::set_texel(lock(&inner.db).get(TEXEL_KEY).and_then(|s| serde_json::from_str(&s).ok()));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabView {
    pub features: SearchFeatures,
    /// The tunable margins with their ranges.
    pub margin_specs: Vec<tune::MarginSpec>,
    pub defaults: SearchFeatures,
    pub classic: SearchFeatures,
    pub cores: usize,
    pub last: tune::LastSearch,
}

fn view() -> LabView {
    LabView {
        features: tune::current(),
        margin_specs: tune::MARGIN_SPECS.to_vec(),
        defaults: SearchFeatures::default(),
        classic: SearchFeatures::classic(),
        cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        last: tune::last(),
    }
}

#[tauri::command]
pub fn lab_get() -> LabView {
    view()
}

#[tauri::command]
pub fn lab_set(state: State<'_, AppState>, features: SearchFeatures) -> Res<LabView> {
    let f = features.sanitized();
    lock(&state.0.db).set(LAB_KEY, &serde_json::to_string(&f).map_err(|e| e.to_string())?)?;
    tune::set_current(f);
    Ok(view())
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BenchRow {
    pub features: SearchFeatures,
    pub nodes: u64,
    pub millis: u64,
    pub nps: u64,
    /// Depth reached per position.
    pub depths: Vec<u32>,
    /// Best move per position (the Lab shows when a switch changes the answer).
    pub moves: Vec<String>,
    pub stats: SearchStats,
    /// Beta cutoffs per target square, summed over the positions (8x8).
    pub cut_cells: Vec<u32>,
    /// Nanoseconds in move generation, evaluation, the table and quiescence (profiled runs).
    pub profile: Option<[u64; 4]>,
}

/// Search every suite position to `depth` (capped by `ms_each`) with `f`.
pub fn bench_one(f: SearchFeatures, depth: u32, ms_each: u64) -> BenchRow {
    bench_with(f, depth, ms_each, false)
}

/// The benchmark, optionally measuring where the time goes (which slows it a little).
pub fn bench_with(f: SearchFeatures, depth: u32, ms_each: u64, profile: bool) -> BenchRow {
    let rules = Arc::new(crate::core::standard_rules());
    let mut row = BenchRow { features: f.sanitized(), nodes: 0, millis: 0, nps: 0, depths: vec![], moves: vec![], stats: SearchStats::default(), cut_cells: vec![0; 64], profile: profile.then_some([0; 4]) };
    for fen in SUITE {
        let pos = from_fen(&rules, fen).expect("suite FEN");
        let mut e = InternalEngine::with_features(rules.clone(), f);
        e.set_profile(profile);
        let res = e.search(&pos, &[pos.hash], Limits { max_depth: depth, max_nodes: u64::MAX, move_time_ms: ms_each }, false, None);
        for (c, n) in row.cut_cells.iter_mut().zip(&res.cut_cells) {
            *c += n;
        }
        if let (Some(total), Some(p)) = (row.profile.as_mut(), res.profile) {
            for (t, x) in total.iter_mut().zip(p) {
                *t += x;
            }
        }
        row.nodes += res.nodes;
        row.millis += res.millis;
        row.depths.push(res.depth);
        row.moves.push(res.moves.first().map(|m| rules.uci(m.mv)).unwrap_or_default());
        row.stats.add(&res.stats);
        row.stats.helper_nodes += res.stats.helper_nodes;
    }
    row.nps = row.nodes * 1000 / row.millis.max(1);
    row
}

/// Benchmark each configuration on the same positions (1..=6 configurations, depth 3..=10).
#[tauri::command]
pub async fn lab_bench(state: State<'_, AppState>, configs: Vec<SearchFeatures>, depth: u32) -> Res<Vec<BenchRow>> {
    crate::challenges::used(&state.0, "bench");
    if configs.is_empty() || configs.len() > 6 {
        return Err("benchmark 1 to 6 configurations".into());
    }
    let depth = depth.clamp(3, 10);
    tauri::async_runtime::spawn_blocking(move || configs.into_iter().map(|f| bench_one(f, depth, 4000)).collect())
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TuneResult {
    pub best: SearchFeatures,
    pub tried: Vec<BenchRow>,
}

/// Measure threads and table sizes on this computer; returns the fastest (not applied).
#[tauri::command]
pub async fn lab_autotune(state: State<'_, AppState>) -> Res<TuneResult> {
    crate::challenges::used(&state.0, "autotune");
    tauri::async_runtime::spawn_blocking(|| {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(16) as u8;
        let base = tune::current();
        let mut tried = Vec::new();
        for threads in [1u8, 2, 4, 8].into_iter().filter(|&t| t <= cores) {
            for hash_mb in [16u16, 64] {
                tried.push(bench_one(SearchFeatures { threads, hash_mb, ..base }, 9, 2500));
            }
        }
        // Fastest to reach the same depths; a slower one that reached deeper still wins.
        let key = |r: &BenchRow| (std::cmp::Reverse(r.depths.iter().sum::<u32>()), r.millis, r.features.threads);
        let best = tried.iter().min_by_key(|r| key(r)).map(|r| r.features).unwrap_or(base);
        TuneResult { best, tried }
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TexelView {
    positions: usize,
    games: usize,
    k: f64,
    error_before: f64,
    error_after: f64,
    params: crate::engines::internal::eval::EvalParams,
    /// The tuned weights in use now (None = the built-in ones).
    active: Option<crate::engines::internal::eval::EvalParams>,
}

/// Quiet positions (side to move not in check) from your stored standard
/// games, from move 8 on, every third ply, labelled with the game result.
fn texel_set(inner: &crate::app::Inner) -> (Vec<(crate::core::rules::Position, f64)>, usize) {
    let rules = Arc::new(crate::core::standard_rules());
    let games = lock(&inner.db).standard_games(400);
    let mut set = Vec::new();
    let mut used = 0;
    for (pgn, result) in games {
        // Stored as "White wins (...)", "Black wins (...)", "Draw (...)" (imports may keep PGN results).
        let white = match result.as_str() {
            r if r == "1-0" || r.starts_with("White wins") => 1.0,
            r if r == "0-1" || r.starts_with("Black wins") => 0.0,
            r if r == "1/2-1/2" || r.starts_with("Draw") => 0.5,
            _ => continue,
        };
        let Some(g) = crate::core::pgn::parse_pgn(&pgn).into_iter().next() else { continue };
        let Ok(game) = crate::core::pgn::replay(rules.clone(), &g) else { continue };
        used += 1;
        for pos in game.positions.iter().skip(16).step_by(3) {
            if !rules.in_check(pos, pos.side as usize) {
                set.push((*pos, if pos.side == 0 { white } else { 1.0 - white }));
            }
        }
    }
    (set, used)
}

/// Tune the evaluation weights on your games (not applied until you say so).
#[tauri::command]
pub async fn lab_texel(state: State<'_, AppState>) -> Res<TexelView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (set, games) = texel_set(&inner);
        if set.len() < 200 {
            return Err(format!("Texel tuning needs more games: {} positions from {} games (at least 200 positions)", set.len(), games));
        }
        let rules = crate::core::standard_rules();
        let (params, k, before, after) = tune::texel::tune(&rules, &set, 12);
        Ok(TexelView { positions: set.len(), games, k, error_before: before, error_after: after, params, active: tune::texel() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Use (or stop using) tuned weights for engines in the default style.
#[tauri::command]
pub fn lab_texel_apply(state: State<'_, AppState>, params: Option<crate::engines::internal::eval::EvalParams>) -> Res<()> {
    let db = lock(&state.0.db);
    match params {
        Some(p) => db.set(TEXEL_KEY, &serde_json::to_string(&p).map_err(|e| e.to_string())?)?,
        None => db.delete(TEXEL_KEY)?,
    }
    tune::set_texel(params);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_benchmark_measures_and_the_lab_switches_cut_the_tree() {
        let new = bench_one(SearchFeatures::default(), 5, 10_000);
        let old = bench_one(SearchFeatures::classic(), 5, 10_000);
        assert_eq!(new.depths, vec![5; SUITE.len()]);
        assert!(new.nodes < old.nodes, "pruning searches fewer nodes: {} vs {}", new.nodes, old.nodes);
        assert!(new.stats.null_cutoffs > 0 && new.stats.lmr_reductions > 0);
        assert_eq!(old.stats.null_tries, 0, "classic never tries a null move");
    }

    /// CI benchmark: `cargo test --release --lib bench_report -- --ignored --nocapture`
    /// prints a table (and adds it to the GitHub job summary when there is one).
    #[test]
    #[ignore]
    fn bench_report() {
        let wave8 = SearchFeatures { countermove: false, cont_history: false, correction: false, singular: false, probcut: false, hanging_prune: false, ..SearchFeatures::wave9() };
        let wave7 = SearchFeatures { reverse_futility: false, late_move_pruning: false, iir: false, history_malus: false, ..wave8 };
        let rows = [
            ("Lab (default)", bench_one(SearchFeatures::default(), 8, 15_000)),
            ("Without the Wave 10 switches", bench_one(SearchFeatures::wave9(), 8, 15_000)),
            ("Without the Wave 9 and 10 switches", bench_one(wave8, 8, 15_000)),
            ("Without the Wave 8 to 10 switches", bench_one(wave7, 8, 15_000)),
            ("Classic", bench_one(SearchFeatures::classic(), 8, 15_000)),
        ];
        let mut out = String::from("| Search | Nodes | ms | Nodes/s | Depth per position |
|---|---:|---:|---:|---|
");
        for (name, r) in &rows {
            out.push_str(&format!("| {} | {} | {} | {} | {:?} |
", name, r.nodes, r.millis, r.nps, r.depths));
        }
        println!("{}", out);
        if let Ok(path) = std::env::var("GITHUB_STEP_SUMMARY") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
                let _ = writeln!(f, "### Engine benchmark

{}", out);
            }
        }
        assert!(rows[0].1.depths.iter().all(|&d| d >= 7), "the default search reaches depth 7 everywhere");
    }

    #[test]
    fn texel_tuning_never_raises_the_error() {
        let rules = crate::core::standard_rules();
        let set: Vec<_> = SUITE.iter().enumerate().map(|(i, f)| (from_fen(&rules, f).unwrap(), (i % 3) as f64 / 2.0)).collect();
        let (_, k, before, after) = tune::texel::tune(&rules, &set, 3);
        assert!(k > 0.0 && after <= before);
    }
}
