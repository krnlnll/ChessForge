//! Study tools: a library of 19th-century games with our own comments, a level
//! exam built from them, a variant balancer that plays the internal engine
//! against itself (and writes a self-made opening book per variant), engines
//! side by side, "human or engine?", clock statistics, a weekly study plan and
//! startup / memory measurements. Everything is computed locally.
use crate::app::{game_view, interrupt, load_into_session, lock, my_games, search_input, with_notes, AppState, GameView, Inner, Seat, Training};
use crate::core::game::{Game, Outcome};
use crate::core::notation::san;
use crate::core::pgn::{parse_pgn, replay, PgnGame};
use crate::engines::{Decision, EngineHost, EngineSpec, RankedMove, SearchInput};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::State;

type Res<T> = Result<T, String>;

const CLASSICS: &str = include_str!("classics.pgn");

fn classics() -> Vec<PgnGame> {
    parse_pgn(CLASSICS)
}

fn classic(nick: &str) -> Res<PgnGame> {
    classics().into_iter().find(|g| g.tag("Nick") == Some(nick)).ok_or_else(|| format!("no classic game '{}'", nick))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassicInfo {
    nick: String,
    white: String,
    black: String,
    date: String,
    site: String,
    result: String,
    moves: usize,
}

/// The library (public-domain game scores; the comments are ours).
#[tauri::command]
pub fn classics_list() -> Vec<ClassicInfo> {
    classics()
        .iter()
        .map(|g| {
            let tag = |k: &str| g.tag(k).unwrap_or_default().to_string();
            ClassicInfo { nick: tag("Nick"), white: tag("White"), black: tag("Black"), date: tag("Date"), site: tag("Site"), result: g.result.clone(), moves: g.sans.len().div_ceil(2) }
        })
        .collect()
}

/// A classic game replayed on the standard board, with its players.
pub(crate) fn classic_game(inner: &Inner, nick: &str) -> Res<(Game, String, String)> {
    let g = classic(nick)?;
    let game = replay(inner.rules_for("standard")?, &g)?;
    Ok((game, g.tag("White").unwrap_or_default().into(), g.tag("Black").unwrap_or_default().into()))
}

/// Open a classic with its comments (to replay and analyse).
#[tauri::command]
pub fn classics_open(state: State<'_, AppState>, nick: String) -> Res<GameView> {
    let inner = &state.0;
    let g = classic(&nick)?;
    let game = replay(inner.rules_for("standard")?, &g)?;
    let v = load_into_session(inner, game);
    crate::challenges::used(inner, "classics");
    Ok(with_notes(inner, g.notes.clone(), v))
}

// ------------------------------------------------------------------ level exam

/// (classic, ply before the move to find, level it stands for).
const EXAM: [(&str, usize, u32); 11] = [
    ("opera", 32, 800),
    ("immortal", 44, 900),
    ("evergreen", 46, 900),
    ("schulten", 45, 1000),
    ("opera", 30, 1400),
    ("opera", 24, 1600),
    ("schulten", 33, 1700),
    ("immortal", 42, 1800),
    ("hastings", 42, 1900),
    ("evergreen", 40, 2000),
    ("paulsen", 33, 2100),
];
const EXAM_MS: u64 = 1500;

#[derive(Default)]
pub struct ExamState {
    idx: usize,
    /// (level, credit 0 / 0.5 / 1) per answered position.
    marks: Vec<(u32, f32)>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ExamLast {
    played: String,
    best: String,
    from_game: String,
    credit: f32,
    level: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamView {
    view: GameView,
    idx: usize,
    total: usize,
    side: u8,
    last: Option<ExamLast>,
    done: bool,
    /// Rough level from the answers so far (None before the first answer).
    estimate: Option<u32>,
}

/// Rough level: each answer "performs" at its level (full credit), 300 below
/// (half) or 600 below (missed); the estimate is their average.
pub fn estimate(marks: &[(u32, f32)]) -> Option<u32> {
    if marks.is_empty() {
        return None;
    }
    let sum: f32 = marks.iter().map(|&(l, c)| l as f32 - (1.0 - c) * 600.0).sum();
    let avg = (sum / marks.len() as f32).max(400.0);
    Some(((avg / 50.0).round() * 50.0) as u32)
}

fn exam_position(inner: &Inner, idx: usize) -> Res<(Game, String)> {
    let (nick, ply, _) = EXAM[idx];
    let (full, _, _) = classic_game(inner, nick)?;
    let real = full.moves.get(ply).map(|m| m.uci.clone()).ok_or("exam position out of range")?;
    Ok((Game::from_position(full.rules.clone(), full.positions[ply]), real))
}

fn exam_view(s: &crate::app::Session, last: Option<ExamLast>) -> ExamView {
    let e = s.training.exam.as_ref();
    let idx = e.map(|e| e.idx).unwrap_or(0);
    ExamView { view: game_view(s), idx, total: EXAM.len(), side: s.game.current().side, last, done: idx >= EXAM.len(), estimate: e.and_then(|e| estimate(&e.marks)) }
}

fn load_exam(inner: &Inner, s: &mut crate::app::Session, idx: usize) -> Res<()> {
    let (g, _) = exam_position(inner, idx)?;
    s.game = g;
    s.recorded = true;
    Ok(())
}

#[tauri::command]
pub fn exam_start(state: State<'_, AppState>) -> Res<ExamView> {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    load_exam(inner, &mut s, 0)?;
    s.training.exam = Some(ExamState::default());
    Ok(exam_view(&s, None))
}

#[tauri::command]
pub async fn exam_move(state: State<'_, AppState>, uci: String) -> Res<ExamView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (input, idx) = {
            let s = lock(&inner.session);
            let e = s.training.exam.as_ref().ok_or("the exam is not running")?;
            if e.idx >= EXAM.len() {
                return Err("the exam is over".to_string());
            }
            (search_input(&s.game), e.idx)
        };
        let r = input.rules.clone();
        let legal = r.legal_moves(&input.pos);
        let mv = legal.iter().copied().find(|&m| r.uci(m) == uci).ok_or("illegal move")?;
        let (_, real) = exam_position(&inner, idx)?;
        let d = {
            let mut host = lock(&inner.ana_host);
            crate::learn::search(&mut host, &r, &input.pos, input.history.clone(), EXAM_MS)?
        };
        let score_of = |u: &str| d.ranked.iter().find(|m| m.uci == u).map(|m| m.score);
        let best = d.ranked.first().map(|m| m.score).unwrap_or(0);
        let loss = score_of(&uci).map(|s| best - s).unwrap_or(i32::MAX);
        // The move of the game counts as right even when a deeper search would differ.
        let credit = if uci == real || loss <= 30 { 1.0 } else if loss <= 120 { 0.5 } else { 0.0 };
        let name = |u: &str| legal.iter().copied().find(|&m| r.uci(m) == u).map(|m| san(&r, &input.pos, m, &legal)).unwrap_or_default();
        let last = ExamLast { played: san(&r, &input.pos, mv, &legal), best: name(&d.uci), from_game: name(&real), credit, level: EXAM[idx].2 };
        let mut s = lock(&inner.session);
        let e = s.training.exam.as_mut().ok_or("the exam is not running")?;
        e.marks.push((EXAM[idx].2, credit));
        e.idx += 1;
        let next = e.idx;
        if next < EXAM.len() {
            load_exam(&inner, &mut s, next)?;
        } else {
            let est = estimate(&s.training.exam.as_ref().map(|e| e.marks.clone()).unwrap_or_default()).unwrap_or(0);
            let db = lock(&inner.db);
            db.max_counter("best:exam", est as i64)?;
            db.max_counter(&format!("wk:{}:exam", crate::challenges::week_now()), est as i64)?;
            drop(db);
            crate::challenges::used(&inner, "exam");
        }
        Ok(exam_view(&s, Some(last)))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ variant balancer + self book

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceView {
    board: String,
    games: u32,
    /// Wins of the first and second team.
    wins: [u32; 2],
    draws: u32,
    avg_moves: f32,
    /// First team's score, 0..1 (0.5 = balanced).
    first_score: f32,
    /// Positions now in this board's self-made opening book.
    book_positions: i64,
}

fn self_play_spec(ms: u64) -> EngineSpec {
    // A strong but not perfect level: the small randomness gives varied games.
    EngineSpec { elo: Some(2200), move_time_ms: ms, ..crate::learn::internal_spec(ms) }
}

/// Self-play on a 2-team board: who wins how often, and a self-made opening book.
#[tauri::command]
pub async fn studio_balance(state: State<'_, AppState>, board_id: String, games: u32, ms: u64) -> Res<BalanceView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let rules = inner.rules_for(&board_id)?;
        if rules.n_teams() != 2 || rules.board.humans_only() || rules.board.bughouse {
            return Err("the balancer plays 2-team boards an engine can play".to_string());
        }
        let games = games.clamp(2, 40);
        let ms = ms.clamp(20, 400);
        let spec = self_play_spec(ms);
        let stop = Arc::new(AtomicBool::new(false));
        let mut host = EngineHost::default();
        let (mut wins, mut draws, mut plies) = ([0u32; 2], 0u32, 0usize);
        for _ in 0..games {
            let g = crate::tournament::play_game(&mut host, &spec, &spec, rules.clone(), 300, &stop)?;
            let winner = match g.outcome() {
                Outcome::Win { team, .. } => {
                    wins[team as usize % 2] += 1;
                    Some(team)
                }
                _ => {
                    draws += 1;
                    None
                }
            };
            plies += g.moves.len();
            let hashes: Vec<u64> = g.positions.iter().map(|p| p.hash).collect();
            let movers: Vec<u8> = g.positions.iter().map(|p| p.side).collect();
            let moves: Vec<String> = g.moves.iter().map(|m| m.uci.clone()).collect();
            lock(&inner.db).selfbook_add(&board_id, &hashes, &moves, &movers, winner)?;
        }
        crate::challenges::used(&inner, "balance");
        let first_score = (wins[0] as f32 + draws as f32 * 0.5) / games as f32;
        Ok(BalanceView { book_positions: lock(&inner.db).selfbook_size(&board_id), board: board_id, games, wins, draws, avg_moves: plies as f32 / games as f32 / 2.0, first_score })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn studio_selfbook_clear(state: State<'_, AppState>, board_id: String) -> Res<()> {
    lock(&state.0.db).selfbook_clear(&board_id)
}

/// A move from the self-made book of a variant (weighted by its results), for
/// engines with "use book" on boards without named opening lines.
pub(crate) fn selfbook_pick(inner: &Inner, input: &SearchInput) -> Option<Decision> {
    if input.rules.standard || input.moves.len() >= crate::data::BOOK_PLIES {
        return None;
    }
    let r = &input.rules;
    let legal: Vec<String> = r.legal_moves(&input.pos).into_iter().map(|m| r.uci(m)).collect();
    let moves: Vec<_> = lock(&inner.db).selfbook_moves(&r.board.id, input.pos.hash).into_iter().filter(|m| legal.contains(&m.uci) && m.games >= 2).collect();
    let weight = |m: &crate::data::BookMove| ((m.wins * 2 + m.draws + 1) as u64).max(1);
    let total: u64 = moves.iter().map(weight).sum();
    if total == 0 {
        return None;
    }
    let mut roll = crate::engines::styles::Rng::from_time().below(total as usize) as u64;
    let m = moves.iter().find(|m| {
        let w = weight(m);
        if roll < w {
            true
        } else {
            roll -= w;
            false
        }
    })?;
    Some(Decision {
        uci: m.uci.clone(),
        score: 0,
        best_score: 0,
        mate: false,
        ranked: vec![RankedMove { uci: m.uci.clone(), score: 0 }],
        pv: vec![m.uci.clone()],
        depth: 0,
        nodes: 0,
        millis: 0,
        resign: false,
        engine: "Self-made book".into(),
        note: format!("Self-made book: {} games, {} won", m.games, m.wins),
        stats: None,
    })
}

// ------------------------------------------------------------------ engines side by side

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareSide {
    name: String,
    best: String,
    score: i32,
    mate: bool,
    depth: u32,
    nodes: u64,
    millis: u64,
    line: Vec<String>,
    error: Option<String>,
}

fn side_of(input: &SearchInput, d: Result<Decision, String>, name: &str) -> CompareSide {
    let r = &input.rules;
    match d {
        Ok(d) => {
            let mut p = input.pos;
            let mut line = Vec::new();
            for u in &d.pv {
                let l = r.legal_moves(&p);
                let Some(mv) = l.iter().copied().find(|&m| r.uci(m) == *u) else { break };
                line.push(san(r, &p, mv, &l));
                r.apply(&mut p, mv, None);
            }
            CompareSide { name: d.engine.clone(), best: line.first().cloned().unwrap_or(d.uci.clone()), score: d.best_score, mate: d.mate, depth: d.depth, nodes: d.nodes, millis: d.millis, line, error: None }
        }
        Err(e) => CompareSide { name: name.to_string(), best: String::new(), score: 0, mate: false, depth: 0, nodes: 0, millis: 0, line: vec![], error: Some(e) },
    }
}

/// Two engines think about the current position at the same time.
#[tauri::command]
pub async fn studio_compare(state: State<'_, AppState>, a: String, b: String, ms: u64) -> Res<[CompareSide; 2]> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let input = {
            let s = lock(&inner.session);
            if crate::app::lan_live(&s) {
                return Err("analysis is off during a LAN game".to_string());
            }
            search_input(&s.game)
        };
        if input.rules.legal_moves(&input.pos).is_empty() {
            return Err("game is over".to_string());
        }
        let all: Vec<EngineSpec> = inner.saved_engines().into_iter().chain(lock(&inner.catalog).engines.clone()).collect();
        let find = |id: &str| all.iter().find(|e| e.id == id).cloned().ok_or_else(|| format!("unknown engine '{}'", id));
        let ms = ms.clamp(200, 20_000);
        let (sa, sb) = (EngineSpec { move_time_ms: ms, elo: None, ..find(&a)? }, EngineSpec { move_time_ms: ms, elo: None, ..find(&b)? });
        let (ra, rb) = std::thread::scope(|sc| {
            let ta = sc.spawn(|| EngineHost::default().think(&sa, &input, true, None));
            let tb = sc.spawn(|| EngineHost::default().think(&sb, &input, true, None));
            (ta.join().unwrap_or_else(|_| Err("engine thread failed".into())), tb.join().unwrap_or_else(|_| Err("engine thread failed".into())))
        });
        crate::challenges::used(&inner, "compare");
        Ok([side_of(&input, ra, &sa.name), side_of(&input, rb, &sb.name)])
    })
    .await
    .map_err(|e| e.to_string())?
}

// ------------------------------------------------------------------ human or engine?

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoeGame {
    id: i64,
    sans: Vec<String>,
    result: String,
}

#[tauri::command]
pub fn hoe_pick(state: State<'_, AppState>) -> Res<HoeGame> {
    let (id, pgn) = lock(&state.0.db).random_game(16).ok_or("there is no stored game long enough")?;
    let g = parse_pgn(&pgn).into_iter().next().ok_or("the stored game could not be read")?;
    Ok(HoeGame { id, sans: g.sans, result: g.result })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoeResult {
    correct: u8,
    white: String,
    black: String,
    white_human: bool,
    black_human: bool,
}

/// Your guesses (is White human? is Black human?) against the stored seats.
#[tauri::command]
pub fn hoe_answer(state: State<'_, AppState>, id: i64, white_human: bool, black_human: bool) -> Res<HoeResult> {
    let db = lock(&state.0.db);
    let seats = db.game_seats(id).ok_or("game not found")?;
    drop(db);
    let parts: Vec<&str> = seats.split(" vs ").collect();
    if parts.len() != 2 {
        return Err("this game is not a 2-player game".into());
    }
    let is_h = |s: &str| s == "Human" || s.starts_with("LAN:");
    let (wh, bh) = (is_h(parts[0]), is_h(parts[1]));
    let correct = (wh == white_human) as u8 + (bh == black_human) as u8;
    if correct == 2 {
        crate::challenges::used(&state.0, "hoe");
    }
    Ok(HoeResult { correct, white: parts[0].into(), black: parts[1].into(), white_human: wh, black_human: bh })
}

// ------------------------------------------------------------------ clock statistics

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClockStats {
    games: usize,
    moves: usize,
    /// Average seconds per move: opening (moves 1-10), middlegame (11-30), endgame (31+).
    avg_secs: [f32; 3],
    /// Your moves made with less than a tenth of the starting time left.
    low_moves: usize,
    /// Longest think: seconds, game id, move number, move.
    longest: Option<(f32, i64, usize, String)>,
    /// Games you lost on time.
    flagged: usize,
}

/// Seconds spent per move of yours from the stored clocks (increments make the
/// numbers slightly low; moves where the clock went up count as zero).
pub fn clock_stats(games: &[(i64, Game, u8, Option<Vec<Option<i64>>>)]) -> ClockStats {
    let mut st = ClockStats::default();
    let mut sum = [0f64; 3];
    let mut n = [0usize; 3];
    for (id, g, me, clocks) in games {
        let Some(c) = clocks else { continue };
        st.games += 1;
        if matches!(g.outcome(), Outcome::Win { team, ref reason } if team != *me && reason.contains("time")) {
            st.flagged += 1;
        }
        let start = c.iter().flatten().copied().max().unwrap_or(0).max(1);
        for (ply, left) in c.iter().enumerate() {
            if g.positions.get(ply).map(|p| p.side) != Some(*me) {
                continue;
            }
            let (Some(left), Some(before)) = (*left, if ply >= 2 { c[ply - 2] } else { Some(start) }) else { continue };
            let secs = ((before - left).max(0) as f32) / 1000.0;
            let mv = ply / 2 + 1;
            let phase = if mv <= 10 { 0 } else if mv <= 30 { 1 } else { 2 };
            sum[phase] += secs as f64;
            n[phase] += 1;
            st.moves += 1;
            if left * 10 < start {
                st.low_moves += 1;
            }
            if st.longest.as_ref().map(|l| secs > l.0).unwrap_or(true) {
                st.longest = Some((secs, *id, mv, g.moves[ply].san.clone()));
            }
        }
    }
    for i in 0..3 {
        st.avg_secs[i] = if n[i] > 0 { (sum[i] / n[i] as f64) as f32 } else { 0.0 };
    }
    st
}

#[tauri::command]
pub fn studio_clock_stats(state: State<'_, AppState>) -> Res<ClockStats> {
    Ok(clock_stats(&my_games(&state.0)?))
}

// ------------------------------------------------------------------ weekly study plan

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PlanDay {
    /// puzzles, endgame, opening, classic, exam, review, guess, calc
    kind: String,
    done: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StudyPlan {
    week: i64,
    /// Why this plan: the phase where most of your mistakes are (if known).
    focus: Option<String>,
    days: Vec<PlanDay>,
}

const PLAN_KEY: &str = "studyPlan";

/// Seven days of practice weighted toward the weakest phase.
pub fn make_plan(week: i64, worst: Option<&str>, missed_tactics: usize) -> StudyPlan {
    let mut kinds: Vec<&str> = match worst {
        Some("opening") => vec!["opening", "puzzles", "opening", "classic", "review", "guess", "exam"],
        Some("endgame") => vec!["endgame", "puzzles", "endgame", "calc", "review", "classic", "exam"],
        _ => vec!["puzzles", "calc", "classic", "endgame", "review", "guess", "exam"],
    };
    if missed_tactics > 5 {
        kinds[3] = "puzzles";
    }
    // Rotate by week so two weeks are not identical.
    kinds.rotate_left((week.rem_euclid(3)) as usize);
    StudyPlan { week, focus: worst.map(str::to_string), days: kinds.into_iter().map(|k| PlanDay { kind: k.into(), done: false }).collect() }
}

#[tauri::command]
pub fn studio_plan(state: State<'_, AppState>) -> Res<StudyPlan> {
    let inner = &state.0;
    let week = crate::challenges::week_now();
    if let Some(p) = lock(&inner.db).get(PLAN_KEY).and_then(|s| serde_json::from_str::<StudyPlan>(&s).ok()).filter(|p| p.week == week) {
        return Ok(p);
    }
    let w = crate::app::profile_weakness_now(inner).unwrap_or_default();
    let p = make_plan(week, w.worst, w.missed_tactics);
    lock(&inner.db).set(PLAN_KEY, &serde_json::to_string(&p).map_err(|e| e.to_string())?)?;
    Ok(p)
}

#[tauri::command]
pub fn studio_plan_mark(state: State<'_, AppState>, day: usize, done: bool) -> Res<StudyPlan> {
    let mut p = studio_plan(state.clone())?;
    let d = p.days.get_mut(day).ok_or("no such day")?;
    d.done = done;
    lock(&state.0.db).set(PLAN_KEY, &serde_json::to_string(&p).map_err(|e| e.to_string())?)?;
    if p.days.iter().all(|d| d.done) {
        crate::challenges::used(&state.0, "plan");
    }
    Ok(p)
}

// ------------------------------------------------------------------ startup time and memory

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PerfRow {
    version: String,
    startup_ms: u64,
    /// Working set of the app core process, MB (the web view runs in its own processes).
    core_mb: f32,
    ts: i64,
}

const PERF_KEY: &str = "perfHistory";

#[cfg(windows)]
fn working_set() -> Option<u64> {
    #[repr(C)]
    #[derive(Default)]
    struct Pmc {
        cb: u32,
        page_faults: u32,
        peak_ws: usize,
        ws: usize,
        a: usize,
        b: usize,
        c: usize,
        d: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, pmc: *mut Pmc, cb: u32) -> i32;
    }
    let mut p = Pmc { cb: std::mem::size_of::<Pmc>() as u32, ..Default::default() };
    // SAFETY: a pseudo-handle for this process and a correctly sized, writable struct.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut p, p.cb) };
    (ok != 0).then_some(p.ws as u64)
}

#[cfg(target_os = "linux")]
fn working_set() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = s.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn working_set() -> Option<u64> {
    None
}

/// The UI calls this once after its first render: records the startup time of
/// this version (kept per version, newest 20).
#[tauri::command]
pub fn perf_ready(state: State<'_, AppState>) -> Res<Vec<PerfRow>> {
    // Only the first call of a run is the startup time; later calls just read the history.
    static RECORDED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if RECORDED.set(()).is_err() {
        return Ok(lock(&state.0.db).get(PERF_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    }
    let startup_ms = crate::STARTED.get().map(|t| t.elapsed().as_millis() as u64).unwrap_or(0);
    let row = PerfRow { version: env!("CARGO_PKG_VERSION").into(), startup_ms, core_mb: working_set().map(|b| b as f32 / 1_048_576.0).unwrap_or(0.0), ts: crate::data::now() };
    let db = lock(&state.0.db);
    let mut rows: Vec<PerfRow> = db.get(PERF_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    rows.retain(|r| r.version != row.version);
    rows.push(row);
    let skip = rows.len().saturating_sub(20);
    rows.drain(..skip);
    db.set(PERF_KEY, &serde_json::to_string(&rows).map_err(|e| e.to_string())?)?;
    Ok(rows)
}

#[tauri::command]
pub fn perf_now() -> f32 {
    working_set().map(|b| b as f32 / 1_048_576.0).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classics_replay_and_exam_positions_are_sound() {
        let rules = Arc::new(crate::core::standard_rules());
        let all = classics();
        assert_eq!(all.len(), 6);
        for g in &all {
            let game = replay(rules.clone(), g).unwrap_or_else(|e| panic!("{}: {}", g.tag("Nick").unwrap_or("?"), e));
            assert_eq!(game.moves.len(), g.sans.len());
            assert!(!g.notes.is_empty(), "every classic has our comments");
        }
        for (nick, ply, _) in EXAM {
            let g = all.iter().find(|g| g.tag("Nick") == Some(nick)).unwrap();
            let game = replay(rules.clone(), g).unwrap();
            assert!(ply < game.moves.len(), "{nick} {ply}");
        }
        // The mate-in-one items really mate.
        for (nick, ply) in [("opera", 32), ("immortal", 44), ("evergreen", 46), ("schulten", 45)] {
            let game = replay(rules.clone(), all.iter().find(|g| g.tag("Nick") == Some(nick)).unwrap()).unwrap();
            assert_eq!(ply + 1, game.moves.len(), "{nick}: the last move mates");
            assert!(matches!(game.outcome(), Outcome::Win { .. }), "{nick}");
        }
    }

    #[test]
    fn exam_estimate_and_plan() {
        assert_eq!(estimate(&[]), None);
        assert_eq!(estimate(&[(800, 1.0), (1600, 1.0)]), Some(1200));
        assert_eq!(estimate(&[(800, 0.0)]), Some(400));
        let p = make_plan(10, Some("endgame"), 0);
        assert_eq!(p.days.len(), 7);
        assert!(p.days.iter().filter(|d| d.kind == "endgame").count() >= 2);
    }

    #[test]
    fn clock_stats_count_your_moves_only() {
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules);
        for u in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            g.play_uci(u).unwrap();
        }
        // White's clock: 59 s at the start (the largest value seen), then 4 s and 50 s spent.
        let clocks = vec![Some(55_000), Some(59_000), Some(5_000), Some(58_000)];
        let st = clock_stats(&[(1, g, 0, Some(clocks))]);
        assert_eq!((st.games, st.moves, st.low_moves), (1, 2, 1));
        assert!((st.avg_secs[0] - 27.0).abs() < 0.01, "{:?}", st.avg_secs);
        assert_eq!(st.longest.as_ref().map(|l| l.2), Some(2));
    }
}
