//! Your own rating and weakness map, from your stored games (standard chess,
//! Human seat).
//!
//! RATING (an estimate, said so in the UI): only games against engines that have
//! an ELO setting count, and that setting is taken as the opponent's rating (the
//! engine's ELO limiter is itself an approximation). The first games give a
//! performance rating; after that, standard Elo updates (K = 40 while
//! provisional, then 20).
//!
//! WEAKNESS MAP: reuses the post-game review (internal engine, fixed time per
//! position) of each of your games. Moves are grouped by phase (opening = first
//! 12 moves, endgame = at most a rook and a minor piece each, or less), tactical
//! misses (the best move was a capture or check and you played something that
//! lost ≥ a mistake's worth), pieces left hanging (after your mistake the
//! engine's best reply captures), and time trouble (games with clocks: moves
//! made with little time left).
use crate::core::game::Game;
use crate::review::{Class, Review};
use serde::Serialize;

pub const OPENING_PLIES: usize = 24;

#[derive(Debug, Clone)]
pub struct RatedGame {
    pub ts: i64,
    pub opponent: String,
    pub opponent_elo: u32,
    /// 1, 0.5 or 0 for you.
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingPoint {
    pub ts: i64,
    pub rating: i32,
    pub opponent: String,
    pub opponent_elo: u32,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MyRating {
    pub rating: Option<i32>,
    pub games: usize,
    pub provisional: bool,
    /// Performance over your last 20 rated games.
    pub performance20: Option<i32>,
    pub history: Vec<RatingPoint>,
    /// Your games against engines without an ELO setting (not rated).
    pub unrated: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
}

/// Performance rating: average opponent + 400 × (wins − losses) / games, within ±800.
pub fn performance(games: &[RatedGame]) -> Option<f64> {
    if games.is_empty() {
        return None;
    }
    let n = games.len() as f64;
    let avg = games.iter().map(|g| g.opponent_elo as f64).sum::<f64>() / n;
    let net: f64 = games.iter().map(|g| if g.score >= 1.0 { 1.0 } else if g.score <= 0.0 { -1.0 } else { 0.0 }).sum();
    Some(avg + (400.0 * net / n).clamp(-800.0, 800.0))
}

pub fn rate(games: &[RatedGame], unrated: usize) -> MyRating {
    const SEED: usize = 5;
    let mut out = MyRating { games: games.len(), unrated, provisional: games.len() < 10, ..Default::default() };
    for g in games {
        match g.score {
            s if s >= 1.0 => out.wins += 1,
            s if s <= 0.0 => out.losses += 1,
            _ => out.draws += 1,
        }
    }
    let mut r = 0.0;
    for (i, g) in games.iter().enumerate() {
        if i < SEED {
            r = performance(&games[..=i]).unwrap_or(1200.0);
        } else {
            let k = if i < 20 { 40.0 } else { 20.0 };
            let expected = 1.0 / (1.0 + 10f64.powf((g.opponent_elo as f64 - r) / 400.0));
            r += k * (g.score - expected);
        }
        out.history.push(RatingPoint { ts: g.ts, rating: r.round() as i32, opponent: g.opponent.clone(), opponent_elo: g.opponent_elo, score: g.score });
    }
    out.rating = (!games.is_empty()).then(|| r.round() as i32);
    out.performance20 = performance(&games[games.len().saturating_sub(20)..]).map(|p| p.round() as i32);
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseStat {
    pub phase: &'static str,
    pub moves: usize,
    /// Average winning chance given away per move, in % points.
    pub avg_loss: f64,
    /// Mistakes + blunders + missed wins.
    pub errors: usize,
    pub per10: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Example {
    pub game_id: i64,
    pub ply: usize,
    pub kind: &'static str,
    pub san: String,
    pub best_san: String,
    pub class: Class,
    pub loss: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimeStat {
    pub games: usize,
    pub low_moves: usize,
    pub low_per10: f64,
    pub normal_moves: usize,
    pub normal_per10: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Weakness {
    pub reviewed: usize,
    pub pending: usize,
    pub phases: Vec<PhaseStat>,
    pub missed_tactics: usize,
    pub hung_pieces: usize,
    pub examples: Vec<Example>,
    pub time: Option<TimeStat>,
    /// Phase with the most errors per 10 moves (when there is enough data).
    pub worst: Option<&'static str>,
}

/// One reviewed game of yours: the game, the review, which team you played and
/// your remaining time after each ply (games with clocks).
pub struct Reviewed {
    pub id: i64,
    pub game: Game,
    pub review: Review,
    pub me: u8,
    pub clocks: Option<Vec<Option<i64>>>,
}

/// Material per side without kings or pawns, in pawn units (N=B=3, R=5, Q=9).
fn heavy_material(g: &Game, ply: usize) -> [i32; 2] {
    let r = &g.rules;
    let pos = &g.positions[ply];
    let mut m = [0; 2];
    for c in 0..r.n_cells() {
        let p = pos.cells[c];
        if p.is_empty() || (p.team as usize) > 1 {
            continue;
        }
        let v = match r.kinds[p.k()].desc.id.as_str() {
            "knight" | "bishop" => 3,
            "rook" => 5,
            "queen" => 9,
            _ => 0,
        };
        m[p.team as usize] += v;
    }
    m
}

pub fn phase_of(g: &Game, ply_before: usize) -> &'static str {
    let m = heavy_material(g, ply_before);
    if m[0] <= 8 && m[1] <= 8 {
        "endgame"
    } else if ply_before < OPENING_PLIES {
        "opening"
    } else {
        "middlegame"
    }
}

fn is_error(c: Class) -> bool {
    matches!(c, Class::Mistake | Class::Blunder | Class::Miss)
}

pub fn weakness(games: &[Reviewed], pending: usize) -> Weakness {
    let mut w = Weakness { reviewed: games.len(), pending, ..Default::default() };
    let mut acc: Vec<(&'static str, usize, f64, usize)> = vec![("opening", 0, 0.0, 0), ("middlegame", 0, 0.0, 0), ("endgame", 0, 0.0, 0)];
    let mut examples: Vec<Example> = Vec::new();
    let mut time = TimeStat::default();
    let (mut low_err, mut normal_err) = (0usize, 0usize);
    for rg in games {
        // Low-time threshold for this game: 10% of your largest recorded time, at least 15 s.
        let mine: Vec<i64> = rg.clocks.as_ref().map(|c| c.iter().enumerate().filter(|(i, _)| rg.review.moves.get(*i).is_some_and(|m| m.team == rg.me)).filter_map(|(_, v)| *v).collect()).unwrap_or_default();
        let low_at = mine.iter().max().map(|&mx| (mx / 10).max(15_000));
        if low_at.is_some() {
            time.games += 1;
        }
        for (i, m) in rg.review.moves.iter().enumerate() {
            if m.team != rg.me {
                continue;
            }
            let phase = phase_of(&rg.game, m.ply - 1);
            let e = acc.iter_mut().find(|a| a.0 == phase).expect("phase");
            e.1 += 1;
            e.2 += m.loss;
            let err = is_error(m.class);
            if err {
                e.3 += 1;
            }
            if let (Some(t), Some(Some(left))) = (low_at, rg.clocks.as_ref().and_then(|c| c.get(i).copied())) {
                if left <= t {
                    time.low_moves += 1;
                    low_err += err as usize;
                } else {
                    time.normal_moves += 1;
                    normal_err += err as usize;
                }
            }
            if !err || m.best_uci.is_empty() || m.best_uci == m.uci {
                continue;
            }
            let tactic = m.best_san.contains('x') || m.best_san.contains('+') || m.best_san.contains('#');
            let reply_captures = rg.review.moves.get(i + 1).is_some_and(|n| n.best_san.contains('x'));
            let kind = if tactic {
                w.missed_tactics += 1;
                "missedTactic"
            } else if reply_captures {
                w.hung_pieces += 1;
                "hung"
            } else {
                "positional"
            };
            examples.push(Example { game_id: rg.id, ply: m.ply, kind, san: m.san.clone(), best_san: m.best_san.clone(), class: m.class, loss: m.loss });
        }
    }
    w.phases = acc
        .into_iter()
        .map(|(phase, moves, loss, errors)| PhaseStat { phase, moves, avg_loss: if moves > 0 { 100.0 * loss / moves as f64 } else { 0.0 }, errors, per10: if moves > 0 { 10.0 * errors as f64 / moves as f64 } else { 0.0 } })
        .collect();
    w.worst = w.phases.iter().filter(|p| p.moves >= 10).max_by(|a, b| a.per10.total_cmp(&b.per10)).filter(|p| p.errors > 0).map(|p| p.phase);
    examples.sort_by(|a, b| b.loss.total_cmp(&a.loss));
    examples.truncate(8);
    w.examples = examples;
    if time.games > 0 {
        time.low_per10 = if time.low_moves > 0 { 10.0 * low_err as f64 / time.low_moves as f64 } else { 0.0 };
        time.normal_per10 = if time.normal_moves > 0 { 10.0 * normal_err as f64 / time.normal_moves as f64 } else { 0.0 };
        w.time = Some(time);
    }
    w
}

/// Your score in a stored game: the result text names the winning team.
pub fn score_for(result: &str, my_team_name: &str) -> f64 {
    if result.starts_with("Draw") {
        0.5
    } else if result.starts_with(&format!("{} wins", my_team_name)) {
        1.0
    } else {
        0.0
    }
}

// ------------------------------------------------------------ visual stats

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OpeningRow {
    pub eco: String,
    pub name: String,
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonthRow {
    /// "2026-11"
    pub month: String,
    pub games: u32,
    /// Your score in %, 0..100.
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VisualStats {
    pub games: u32,
    /// How often you moved a piece to each square (index = cell, a1 = 0), standard boards.
    pub heat: Vec<u32>,
    pub openings: Vec<OpeningRow>,
    pub months: Vec<MonthRow>,
}

/// Year-month of a local timestamp (days since 1970 → civil date).
pub fn month_of(ts: i64, tz_offset_min: i64) -> String {
    let days = (ts - tz_offset_min * 60).div_euclid(86_400);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}", y, m)
}

/// Stats from your games: (game, your team, timestamp, your score 1 / 0.5 / 0
/// from the stored result, which also knows resignations and timeouts).
/// Opening names come from the bundled ECO list.
pub fn visual(games: &[(Game, u8, i64, f64)], tz_offset_min: i64) -> VisualStats {
    let mut v = VisualStats { heat: vec![0; 64], ..Default::default() };
    let mut openings: Vec<OpeningRow> = Vec::new();
    let mut months: Vec<(String, u32, f64)> = Vec::new();
    for (g, me, ts, score) in games {
        let score = *score;
        if g.rules.n_cells() != 64 {
            continue;
        }
        v.games += 1;
        for m in g.moves.iter().filter(|m| m.team == *me) {
            v.heat[m.mv.to as usize] += 1;
        }
        if let Some(o) = crate::core::eco::opening_of(g) {
            let row = match openings.iter_mut().find(|r| r.name == o.name) {
                Some(r) => r,
                None => {
                    openings.push(OpeningRow { eco: o.eco.clone(), name: o.name.clone(), ..Default::default() });
                    openings.last_mut().expect("just pushed")
                }
            };
            row.games += 1;
            match score {
                s if s >= 1.0 => row.wins += 1,
                s if s <= 0.0 => row.losses += 1,
                _ => row.draws += 1,
            }
        }
        let month = month_of(*ts, tz_offset_min);
        match months.iter_mut().find(|m| m.0 == month) {
            Some(m) => {
                m.1 += 1;
                m.2 += score;
            }
            None => months.push((month, 1, score)),
        }
    }
    openings.sort_by(|a, b| b.games.cmp(&a.games).then(a.name.cmp(&b.name)));
    openings.truncate(12);
    v.openings = openings;
    months.sort_by(|a, b| a.0.cmp(&b.0));
    v.months = months.into_iter().map(|(month, games, pts)| MonthRow { month, games, score: 100.0 * pts / games as f64 }).collect();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::MoveReview;
    use std::sync::Arc;

    fn g(elo: u32, score: f64) -> RatedGame {
        RatedGame { ts: 0, opponent: "bot".into(), opponent_elo: elo, score }
    }

    #[test]
    fn visual_stats_count_squares_openings_and_months() {
        assert_eq!(month_of(1_795_917_600, 0), "2026-11");
        assert_eq!(month_of(1_793_491_200, 0), "2026-11", "Nov 1st 00:00 UTC");
        assert_eq!(month_of(1_793_491_200, 180), "2026-10", "still October in UTC-3");
        let rules = Arc::new(crate::core::standard_rules());
        let mk = |moves: &[&str]| {
            let mut g = Game::new(rules.clone());
            for m in moves {
                g.play_uci(m).unwrap();
            }
            g
        };
        let ruy = mk(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]);
        let mate = mk(&["f2f3", "e7e5", "g2g4", "d8h4"]);
        let v = visual(&[(ruy.clone(), 0, 1_795_917_600, 0.5), (ruy, 1, 1_795_917_600, 0.0), (mate, 1, 1_793_000_000, 1.0)], 0);
        assert_eq!(v.games, 3);
        let e4 = rules.parse_sq("e4").unwrap();
        let e5 = rules.parse_sq("e5").unwrap();
        assert_eq!((v.heat[e4], v.heat[e5]), (1, 2), "e4 once as White; e5 in both games as Black");
        assert!(v.openings.iter().any(|o| o.eco == "C60" && (o.games, o.wins, o.draws, o.losses) == (2, 0, 1, 1)), "{:?}", v.openings);
        assert_eq!(v.months.len(), 2);
        assert_eq!(v.months[0].score, 100.0, "the fool's mate month: you were Black and won");
    }

    #[test]
    fn rating_follows_results() {
        assert!(rate(&[], 3).rating.is_none());
        let even: Vec<_> = (0..30).map(|i| g(1500, if i % 2 == 0 { 1.0 } else { 0.0 })).collect();
        let r = rate(&even, 0);
        assert!((r.rating.unwrap() - 1500).abs() <= 40, "{:?}", r.rating);
        assert!(!r.provisional && r.wins == 15 && r.losses == 15);
        let wins: Vec<_> = (0..12).map(|_| g(1500, 1.0)).collect();
        assert!(rate(&wins, 0).rating.unwrap() >= 1800);
        let losses: Vec<_> = (0..12).map(|_| g(1500, 0.0)).collect();
        assert!(rate(&losses, 0).rating.unwrap() <= 1200);
        let few = rate(&[g(1600, 0.5), g(1400, 0.5)], 0);
        assert!(few.provisional && few.rating == Some(1500));
        assert_eq!(few.history.len(), 2);
        assert_eq!(performance(&[g(1500, 1.0), g(1500, 0.0)]).unwrap() as i32, 1500);
        assert_eq!(score_for("White wins (checkmate)", "White"), 1.0);
        assert_eq!(score_for("Black wins (time)", "White"), 0.0);
        assert_eq!(score_for("Draw (stalemate)", "Black"), 0.5);
    }

    #[test]
    fn weakness_groups_errors_by_phase_tactics_and_time() {
        let rules = Arc::new(crate::core::standard_rules());
        let mut game = Game::new(rules);
        let ucis = ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "f3g5", "d7d5"];
        for u in ucis {
            game.play_uci(u).unwrap();
        }
        let mv = |ply: usize, team: u8, san: &str, best: &str, class: Class, loss: f64| MoveReview {
            ply, uci: ucis[ply - 1].into(), san: san.into(), team, best_uci: if best.is_empty() { String::new() } else { "x".into() }, best_san: best.into(), class, loss, why: None,
        };
        // You are Black: ...Nc6 fine, ...Nf6 a mistake that misses a capture, ...d5 a blunder hanging a piece.
        let moves = vec![
            mv(1, 0, "e4", "e4", Class::Good, 0.0),
            mv(2, 1, "e5", "e5", Class::Good, 0.0),
            mv(3, 0, "Nf3", "Nf3", Class::Good, 0.0),
            mv(4, 1, "Nc6", "Nc6", Class::Good, 0.01),
            mv(5, 0, "Bc4", "Bc4", Class::Good, 0.0),
            mv(6, 1, "Nf6", "Qxd2+", Class::Mistake, 0.12),
            mv(7, 0, "Ng5", "Bxf7+", Class::Good, 0.0),
            mv(8, 1, "d5", "Nf6", Class::Blunder, 0.3),
        ];
        let mut moves = moves;
        moves.push(MoveReview { ply: 9, uci: "e4d5".into(), san: "exd5".into(), team: 0, best_uci: "x".into(), best_san: "exd5".into(), class: Class::Good, loss: 0.0, why: None });
        let review = Review { key: "k".into(), evals: vec![0; 10], moves, ms_per_position: 1 };
        let clocks = Some(vec![Some(60_000), Some(60_000), Some(59_000), Some(50_000), Some(58_000), Some(40_000), Some(57_000), Some(9_000), Some(56_000)]);
        let w = weakness(&[Reviewed { id: 7, game, review, me: 1, clocks }], 2);
        assert_eq!((w.reviewed, w.pending), (1, 2));
        let opening = w.phases.iter().find(|p| p.phase == "opening").unwrap();
        assert_eq!((opening.moves, opening.errors), (4, 2));
        assert_eq!((w.missed_tactics, w.hung_pieces), (1, 1));
        assert_eq!(w.examples[0].kind, "hung");
        assert_eq!((w.examples[0].game_id, w.examples[0].ply), (7, 8));
        let t = w.time.unwrap();
        assert_eq!((t.low_moves, t.normal_moves), (1, 3), "only ...d5 was played with under 15 s");
        assert_eq!(t.low_per10, 10.0);
    }
}
