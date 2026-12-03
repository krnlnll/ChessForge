//! "Your double": an engine that imitates how you play, built only from your own
//! stored games (standard chess, on this computer).
//!
//! - It remembers the moves you chose in each position you reached (your
//!   moves only, first 40 plies of each game) and plays them again, weighted by
//!   how often you chose them.
//! - Out of your book, the internal engine plays at your estimated rating with
//!   the human-like move picker, and evaluation weights nudged by your habits
//!   (how often you capture, check, castle, push pawns, bring the queen out).
//!
//! HONEST: it copies your habits and your known moves; it is not a model of how
//! you think, and with few games it plays mostly like a normal engine.
use crate::core::game::Game;
use crate::core::rules::Move;
use crate::engines::internal::eval::EvalParams;
use crate::engines::styles::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const BOOK_PLIES: usize = 40;
const MAX_POSITIONS: usize = 20_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Traits {
    /// Share of your moves that capture / give check / move a pawn (0..1).
    pub captures: f32,
    pub checks: f32,
    pub pawn_moves: f32,
    /// Share of games where you castled, and where your queen moved in your first 8 moves.
    pub castled: f32,
    pub early_queen: f32,
    pub moves: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mirror {
    pub games: usize,
    pub rating: u32,
    pub traits: Traits,
    /// Habit words for the UI: attacker, solid, pawns, earlyQueen, balanced.
    pub words: Vec<String>,
    pub params: EvalParams,
    /// Position hash (hex) -> your moves there and how often.
    pub book: HashMap<String, Vec<(String, u32)>>,
}

impl Mirror {
    pub fn positions(&self) -> usize {
        self.book.len()
    }
}

/// Build your double from your games (`(game, your team)`) and rating estimate.
pub fn build(games: &[(Game, u8)], rating: Option<i32>) -> Mirror {
    let mut t = Traits::default();
    let mut book: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let (mut castled, mut early_q) = (0usize, 0usize);
    for (g, me) in games {
        let r = &g.rules;
        let (mut did_castle, mut q_early, mut mine) = (false, false, 0usize);
        for (i, m) in g.moves.iter().enumerate() {
            if m.team != *me {
                continue;
            }
            let pos = &g.positions[i];
            let mv: Move = m.mv;
            mine += 1;
            t.moves += 1;
            if mv.is_capture() {
                t.captures += 1.0;
            }
            if m.san.contains('+') || m.san.contains('#') {
                t.checks += 1.0;
            }
            if (mv.from as usize) < r.n_cells() && !pos.cells[mv.from as usize].is_empty() {
                let id = &r.kinds[pos.cells[mv.from as usize].k()].desc.id;
                if id == "pawn" {
                    t.pawn_moves += 1.0;
                }
                if id == "queen" && mine <= 8 {
                    q_early = true;
                }
            }
            if mv.flags & crate::core::rules::M_CASTLE != 0 {
                did_castle = true;
            }
            if i < BOOK_PLIES && (book.len() < MAX_POSITIONS || book.contains_key(&format!("{:016x}", pos.hash))) {
                *book.entry(format!("{:016x}", pos.hash)).or_default().entry(m.uci.clone()).or_default() += 1;
            }
        }
        castled += did_castle as usize;
        early_q += q_early as usize;
    }
    let n = t.moves.max(1) as f32;
    t.captures /= n;
    t.checks /= n;
    t.pawn_moves /= n;
    let ng = games.len().max(1) as f32;
    t.castled = castled as f32 / ng;
    t.early_queen = early_q as f32 / ng;
    let (params, words) = habits(&t, games.len());
    Mirror {
        games: games.len(),
        rating: rating.unwrap_or(1200).clamp(400, 2800) as u32,
        traits: t,
        words,
        params,
        book: book.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(),
    }
}

/// Evaluation weights and words from your habits, compared with typical club
/// play (about 18% captures, 5% checks, 30% pawn moves). Neutral with no games.
fn habits(t: &Traits, games: usize) -> (EvalParams, Vec<String>) {
    let d = EvalParams::default();
    if games == 0 || t.moves < 10 {
        return (d, vec!["balanced".into()]);
    }
    let aggression = ((t.checks - 0.05) * 4.0 + (t.captures - 0.18) * 2.0).clamp(-0.5, 0.8);
    let pawns = ((t.pawn_moves - 0.30) * 1.5).clamp(-0.4, 0.5);
    let p = EvalParams {
        king_attack: 100 + (aggression * 100.0) as i32,
        check_bonus: (aggression * 30.0).max(0.0) as i32,
        contempt: (aggression * 40.0) as i32,
        material: 100 - (aggression * 10.0) as i32,
        king_shield: 100 + ((t.castled - 0.5) * 80.0) as i32,
        pawns: 100 + (pawns * 100.0) as i32,
        mobility: 100 + (t.early_queen * 40.0) as i32,
        ..d
    };
    let mut w = Vec::new();
    if aggression > 0.15 {
        w.push("attacker");
    }
    if t.castled > 0.7 && aggression <= 0.0 {
        w.push("solid");
    }
    if t.pawn_moves > 0.38 {
        w.push("pawns");
    }
    if t.early_queen > 0.25 {
        w.push("earlyQueen");
    }
    if w.is_empty() {
        w.push("balanced");
    }
    (p, w.into_iter().map(String::from).collect())
}

/// One of your moves in this position (legal ones only), weighted by how often you played it.
pub fn pick(m: &Mirror, hash: u64, legal: &[String], rng: &mut Rng) -> Option<(String, u32, u32)> {
    let mine: Vec<&(String, u32)> = m.book.get(&format!("{:016x}", hash))?.iter().filter(|(u, _)| legal.contains(u)).collect();
    let total: u32 = mine.iter().map(|(_, c)| *c).sum();
    if total == 0 {
        return None;
    }
    let mut x = rng.below(total as usize) as u32;
    for (u, c) in &mine {
        if x < *c {
            return Some((u.clone(), *c, total));
        }
        x -= c;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn game(moves: &[&str]) -> Game {
        let mut g = Game::new(Arc::new(crate::core::standard_rules()));
        for m in moves {
            g.play_uci(m).unwrap();
        }
        g
    }

    #[test]
    fn your_double_replays_your_moves_and_reads_your_habits() {
        // You (White) always open e4 and attack early with the queen and checks.
        let g1 = game(&["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"]);
        let g2 = game(&["e2e4", "c7c5", "d1h5", "g7g6", "h5c5", "d7d6", "c5b5"]);
        let g3 = game(&["d2d4", "d7d5", "c2c4", "e7e6", "b1c3", "g8f6", "c1g5", "f8e7"]);
        let games = vec![(g1, 0u8), (g2, 0), (g3, 0)];
        let m = build(&games, Some(1350));
        assert_eq!(m.games, 3);
        assert_eq!(m.rating, 1350);
        assert!(m.traits.early_queen > 0.6, "{:?}", m.traits);
        assert!(m.words.contains(&"earlyQueen".to_string()), "{:?}", m.words);
        // From the start position it plays e4 twice as often as d4, and only your moves.
        let start = crate::core::standard_rules().start.hash;
        let legal: Vec<String> = ["e2e4", "d2d4", "g1f3"].iter().map(|s| s.to_string()).collect();
        let mut rng = Rng::new(3);
        let picks: Vec<String> = (0..300).map(|_| pick(&m, start, &legal, &mut rng).unwrap().0).collect();
        let e4 = picks.iter().filter(|u| *u == "e2e4").count();
        assert!(picks.iter().all(|u| u == "e2e4" || u == "d2d4"));
        assert!((170..=230).contains(&e4), "{}", e4);
        // Opponent moves are not in your book; an unknown position gives nothing.
        let after_e4 = games[0].0.positions[1].hash;
        assert!(pick(&m, after_e4, &["e7e5".to_string()], &mut rng).is_none());
        // No games: neutral weights.
        assert_eq!(build(&[], None).params, EvalParams::default());
    }
}
