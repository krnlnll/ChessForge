//! Post-game review: evaluate every position with the internal engine and
//! classify each move by how much winning probability it gave away compared
//! with the engine's best move.
//!
//! HEURISTIC, documented in the UI: the internal engine at a fixed time per
//! position is the reference, and the thresholds below are rules of thumb
//! (similar in spirit to common online tools), not ground truth.
use crate::core::game::{outcome_of, Game, Outcome};
use crate::core::rules::{Position, Rules};
use crate::engines::internal::MATE;
use crate::engines::{EngineHost, EngineSpec, SearchInput};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Class {
    Brilliant,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
    Miss,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveReview {
    pub ply: usize,
    pub uci: String,
    pub san: String,
    pub team: u8,
    pub best_uci: String,
    pub best_san: String,
    pub class: Class,
    /// Winning probability given away, 0..1 (mover's perspective).
    pub loss: f64,
    /// Why an imperfect move was imperfect, from the engine's real lines.
    #[serde(default)]
    pub why: Option<Explanation>,
}

/// A concrete explanation built from the engine's principal variations.
/// `kind`: "allowsMate" (the refutation mates), "dropsPiece" (within four plies
/// of the refutation the mover is down at least 2.5 pawns more), "missedMate" /
/// "missedWin" (the best line mated / won material), or "better" (otherwise).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Explanation {
    pub kind: String,
    /// Piece id lost (dropsPiece) or won (missedWin).
    pub piece: Option<String>,
    /// The engine's line after the move played (SAN), starting with the reply.
    pub line: Vec<String>,
    /// The engine's line instead (SAN), starting with the best move.
    pub best_line: Vec<String>,
}

/// Play `pv` (UCI) from `pos`: SAN of each move, the material balance for
/// `team` after each ply, and the pieces captured from each side (by team).
fn walk(r: &Arc<Rules>, pos: Position, pv: &[String], team: u8, plies: usize) -> (Vec<String>, Vec<i32>, Vec<(u8, String, i32)>) {
    let mut g = Game::from_position(r.clone(), pos);
    let (mut sans, mut bal, mut taken) = (Vec::new(), Vec::new(), Vec::new());
    for u in pv.iter().take(plies) {
        let before = *g.current();
        let legal = g.legal();
        let Some(&mv) = legal.iter().find(|&&m| r.uci(m) == *u) else { break };
        let victim = before.cells[mv.to as usize];
        if !victim.is_empty() && victim.team != before.side && !r.kinds[victim.k()].desc.royal {
            taken.push((victim.team, r.kinds[victim.k()].desc.id.clone(), r.kinds[victim.k()].value));
        }
        sans.push(crate::core::notation::san(r, &before, mv, &legal));
        if g.play(mv).is_err() {
            break;
        }
        bal.push(material(r, g.current(), team));
    }
    (sans, bal, taken)
}

fn top_piece(taken: &[(u8, String, i32)], team: u8) -> Option<String> {
    taken.iter().filter(|t| t.0 == team).max_by_key(|t| t.2).map(|t| t.1.clone())
}

/// Explain an imperfect move. `best_score` / `after` are mover-perspective
/// centipawns with the best move and with the move played.
fn explain(r: &Arc<Rules>, before: Position, next: Position, best_pv: &[String], reply_pv: &[String], best_score: i32, after: i32) -> Explanation {
    let mover = before.side;
    let (line, bal, taken) = walk(r, next, reply_pv, mover, 6);
    let (best_line, best_bal, best_taken) = walk(r, before, best_pv, mover, 6);
    let start_after = material(r, &next, mover);
    let start_before = material(r, &before, mover);
    // Material change within four plies (the last even ply, so recaptures count).
    let settle = |b: &[i32], start: i32| -> i32 { b.iter().take(4).enumerate().filter(|(i, _)| i % 2 == 1).map(|(_, v)| *v).last().or(b.first().copied()).unwrap_or(start) - start };
    let mate = MATE - 1000;
    let (kind, piece) = if after <= -mate {
        ("allowsMate", None)
    } else if best_score >= mate {
        ("missedMate", None)
    } else if settle(&bal, start_after) <= -250 {
        ("dropsPiece", top_piece(&taken, mover))
    } else if settle(&best_bal, start_before) >= 250 {
        ("missedWin", top_piece(&best_taken, 1 - mover))
    } else {
        ("better", None)
    };
    Explanation { kind: kind.into(), piece, line, best_line }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub key: String,
    /// Evaluation of every position (index = ply), centipawns from team 0's view.
    pub evals: Vec<i32>,
    pub moves: Vec<MoveReview>,
    pub ms_per_position: u64,
}

/// Expected score (0..1) for a centipawn evaluation; mates are certain.
pub fn win_prob(cp: i32) -> f64 {
    if cp.abs() >= MATE - 1000 {
        return if cp > 0 { 1.0 } else { 0.0 };
    }
    1.0 / (1.0 + (-(cp as f64) / 350.0).exp())
}

/// Classify a move. `best` and `after` are mover-perspective centipawns of the
/// position with the best move and with the move played.
pub fn classify(best: i32, after: i32, played_is_best: bool, sacrifice: bool) -> (Class, f64) {
    let (wb, wa) = (win_prob(best), win_prob(after));
    let loss = (wb - wa).max(0.0);
    // Had a clear win (>= 75%) and let it slip without falling into a loss.
    let missed = wb >= 0.75 && wa >= 0.35;
    let class = if sacrifice && (played_is_best || loss <= 0.02) && wa >= 0.45 && wb < 0.95 {
        Class::Brilliant
    } else if loss >= 0.15 {
        if missed { Class::Miss } else { Class::Blunder }
    } else if loss >= 0.10 {
        if missed { Class::Miss } else { Class::Mistake }
    } else if loss >= 0.05 {
        Class::Inaccuracy
    } else {
        Class::Good
    };
    (class, loss)
}

/// Material of `team` minus everyone else's (centipawns, piece values).
fn material(r: &Rules, pos: &Position, team: u8) -> i32 {
    (0..r.n_cells())
        .map(|c| pos.cells[c])
        .filter(|p| !p.is_empty() && !r.kinds[p.k()].desc.royal)
        .map(|p| if p.team == team { r.kinds[p.k()].value } else { -r.kinds[p.k()].value })
        .sum()
}

/// Stable cache key for a game (board, start, moves, quality).
pub fn review_key(g: &Game, ms: u64) -> String {
    let mut h = Sha256::new();
    // v2: reviews carry explanations; older cached reviews are recomputed.
    h.update(b"v2");
    h.update(g.rules.board.id.as_bytes());
    h.update(format!("{:x}", g.positions[0].hash).as_bytes());
    for m in &g.moves {
        h.update(m.uci.as_bytes());
        h.update(b" ");
    }
    h.update(ms.to_le_bytes());
    h.finalize().iter().map(|b| format!("{:02x}", b)).collect()
}

/// Review every move of `g` (2-team boards). `progress(done, total)` is called
/// after each position; `stop` aborts with an error.
pub fn review(g: &Game, ms: u64, stop: &AtomicBool, mut progress: impl FnMut(usize, usize)) -> Result<Review, String> {
    let r = g.rules.clone();
    if r.n_teams() != 2 {
        return Err("review is available on 2-player boards only".into());
    }
    if g.moves.is_empty() {
        return Err("there are no moves to review".into());
    }
    let mut spec: EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "ChessForge Internal", "backend": { "type": "internal" } })).map_err(|e| e.to_string())?;
    spec.move_time_ms = ms;
    let mut host = EngineHost::default();
    let n = g.moves.len();
    // Side-to-move evaluation, best move and principal variation per position.
    let mut stm: Vec<i32> = Vec::with_capacity(n + 1);
    let mut best: Vec<(String, Vec<String>)> = Vec::with_capacity(n + 1);
    for k in 0..=n {
        if stop.load(Ordering::Relaxed) {
            return Err("review cancelled".into());
        }
        let pos = g.positions[k];
        match outcome_of(&r, &pos, &g.positions[..=k]) {
            Outcome::Win { team, .. } => {
                stm.push(if team == pos.side { MATE } else { -MATE });
                best.push((String::new(), vec![]));
            }
            Outcome::Draw { .. } => {
                stm.push(0);
                best.push((String::new(), vec![]));
            }
            Outcome::Ongoing => {
                let input = SearchInput {
                    rules: r.clone(),
                    pos,
                    history: g.positions[..=k].iter().map(|p| p.hash).collect(),
                    start_fen: g.start_fen.clone(),
                    moves: g.moves[..k].iter().map(|m| m.uci.clone()).collect(),
                };
                let d = host.think(&spec, &input, true, Some(Arc::new(AtomicBool::new(false))))?;
                stm.push(d.best_score);
                best.push((d.ranked.first().map(|m| m.uci.clone()).unwrap_or(d.uci), d.pv));
            }
        }
        progress(k + 1, n + 1);
    }
    let evals = (0..=n).map(|k| if g.positions[k].side == 0 { stm[k] } else { -stm[k] }).collect();
    let mut moves = Vec::with_capacity(n);
    for i in 0..n {
        let (before, next) = (g.positions[i], g.positions[i + 1]);
        let mover = before.side;
        let m = &g.moves[i];
        let best_score = stm[i];
        let after = if next.side == mover { stm[i + 1] } else { -stm[i + 1] };
        let (best_uci, _) = &best[i];
        // Sacrifice: material is down after the opponent's best reply.
        let mut reply = next;
        if let Some(u) = best[i + 1].1.first() {
            if let Some(mv) = r.legal_moves(&reply).into_iter().find(|&mv| r.uci(mv) == *u) {
                r.apply(&mut reply, mv, None);
            }
        }
        let sacrifice = material(&r, &before, mover) - material(&r, &reply, mover) >= 150;
        let (class, loss) = classify(best_score, after, m.uci == *best_uci, sacrifice);
        let legal = r.legal_moves(&before);
        let best_san = legal
            .iter()
            .find(|&&mv| r.uci(mv) == *best_uci)
            .map(|&mv| crate::core::notation::san(&r, &before, mv, &legal))
            .unwrap_or_default();
        let why = matches!(class, Class::Inaccuracy | Class::Mistake | Class::Blunder | Class::Miss)
            .then(|| explain(&r, before, next, &best[i].1, &best[i + 1].1, best_score, after));
        moves.push(MoveReview { ply: i + 1, uci: m.uci.clone(), san: m.san.clone(), team: mover, best_uci: best_uci.clone(), best_san, class, loss, why });
    }
    Ok(Review { key: review_key(g, ms), evals, moves, ms_per_position: ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn thresholds() {
        assert_eq!(classify(30, 20, true, false).0, Class::Good);
        assert_eq!(classify(0, -80, false, false).0, Class::Inaccuracy);
        assert_eq!(classify(0, -160, false, false).0, Class::Mistake);
        assert_eq!(classify(0, -400, false, false).0, Class::Blunder);
        assert_eq!(classify(600, 100, false, false).0, Class::Miss);
        assert_eq!(classify(50, 40, true, true).0, Class::Brilliant);
        assert_eq!(classify(50, -300, false, true).0, Class::Blunder, "an unsound sacrifice is not brilliant");
        assert_eq!(classify(1500, 1500, true, true).0, Class::Good, "already totally winning: not brilliant");
    }

    #[test]
    fn explanations_name_the_lost_piece_and_the_real_line() {
        let rules = Arc::new(crate::core::standard_rules());
        // 1.e4 e5 2.Nf3 Qh4?? (the queen walks into ...Nxh4).
        let mut g = Game::new(rules.clone());
        for m in ["e2e4", "e7e5", "g1f3", "d8h4"] {
            g.play_uci(m).unwrap();
        }
        let before = g.positions[3];
        let next = g.positions[4];
        let e = explain(&rules, before, next, &["b8c6".into()], &["f3h4".into(), "g7g5".into(), "h4f3".into()], 0, -900);
        assert_eq!(e.kind, "dropsPiece", "{:?}", e);
        assert_eq!(e.piece.as_deref(), Some("queen"));
        assert_eq!(e.line[0], "Nxh4");
        assert_eq!(e.best_line, ["Nc6"]);
        // Missing a free queen: 1.e4 e5 2.Qh5 Nf6?? 3.? — White's best was Qxf7#? no: use a hanging queen.
        let mut g = Game::new(rules.clone());
        for m in ["e2e4", "d7d5", "d1g4", "c8g4"] {
            g.play_uci(m).unwrap();
        }
        // Black's 2...Bxg4 was fine; pretend Black played ...a6 instead and missed it.
        let e = explain(&rules, g.positions[3], g.positions[3], &["c8g4".into(), "a2a3".into()], &[], 900, 0);
        assert_eq!((e.kind.as_str(), e.piece.as_deref()), ("missedWin", Some("queen")), "{:?}", e);
    }

    #[test]
    fn reviews_a_short_game_with_a_blunder() {
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules);
        // Scholar's-mate trap: Black's 3...Nf6?? allows Qxf7#.
        for m in ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"] {
            g.play_uci(m).unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut calls = 0;
        let rv = review(&g, 150, &stop, |_, _| calls += 1).unwrap();
        assert_eq!(calls, 8);
        assert_eq!(rv.moves.len(), 7);
        assert_eq!(rv.evals.len(), 8);
        let nf6 = &rv.moves[5];
        assert_eq!(nf6.san, "Nf6");
        assert_eq!(nf6.class, Class::Blunder, "{:?}", nf6);
        let why = nf6.why.as_ref().expect("a blunder is explained");
        assert_eq!(why.kind, "allowsMate", "{:?}", why);
        assert_eq!(why.line.first().map(String::as_str), Some("Qxf7#"), "the refutation is the real mate");
        assert!(rv.moves[6].why.is_none(), "good moves need no explanation");
        assert_eq!(rv.moves[6].class, Class::Good, "Qxf7# is the best move");
        assert!(rv.evals[7] >= MATE - 1000, "final position is mate for White");
        assert_eq!(rv.key, review_key(&g, 150));
    }
}
