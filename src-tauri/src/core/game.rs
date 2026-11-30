//! A game: positions + move records + navigation + results.
use super::descriptor::RoyalRule;
use super::notation::{san, to_fen};
use super::rules::*;
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Outcome {
    Ongoing,
    Win { team: u8, reason: String },
    Draw { reason: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct MoveRec {
    #[serde(skip)]
    pub mv: Move,
    pub uci: String,
    pub san: String,
    pub team: u8,
    pub relocations: Vec<(u8, u8)>,
}

#[derive(Clone)]
pub struct Game {
    pub rules: Arc<Rules>,
    pub positions: Vec<Position>,
    pub moves: Vec<MoveRec>,
    pub cursor: usize,
    /// Resignation / adjudication at the tip.
    pub forced: Option<Outcome>,
    pub start_fen: Option<String>,
}

/// After a move: in capture mode, teams with no moves are eliminated.
pub fn settle(rules: &Rules, pos: &mut Position) {
    if rules.board.royal_rule != RoyalRule::Capture {
        return;
    }
    while rules.alive_count(pos) > 1 && rules.legal_moves(pos).is_empty() {
        let s = pos.side as usize;
        // Duck Chess: a side with no move at all wins (it is the opponent who goes).
        let gone = if rules.board.duck { rules.next_team(pos, s) } else { s };
        rules.eliminate(pos, gone);
    }
}

/// Result of `pos` given the hashes of every earlier position in the game.
pub fn outcome_of(rules: &Rules, pos: &Position, history: &[Position]) -> Outcome {
    if rules.alive_count(pos) == 1 {
        let t = pos.alive.trailing_zeros() as u8;
        let reason = if rules.board.atomic { "king exploded" } else { "last team standing" };
        return Outcome::Win { team: t, reason: reason.into() };
    }
    if let Some((t, reason)) = rules.variant_winner(pos) {
        return Outcome::Win { team: t as u8, reason: reason.into() };
    }
    if pos.ruled == super::custom::RULED_DRAW {
        return Outcome::Draw { reason: "special rule".into() };
    }
    if rules.goal_race_draw(pos) {
        return Outcome::Draw { reason: "both kings reached the goal".into() };
    }
    if rules.legal_moves(pos).is_empty() {
        let side = pos.side as usize;
        if rules.board.antichess {
            return Outcome::Win { team: side as u8, reason: "no moves left".into() };
        }
        return if rules.in_check(pos, side) {
            let winner = rules.next_team(pos, side) as u8;
            Outcome::Win { team: winner, reason: "checkmate".into() }
        } else {
            Outcome::Draw { reason: "stalemate".into() }
        };
    }
    if rules.insufficient_material(pos) {
        return Outcome::Draw { reason: "insufficient material".into() };
    }
    if rules.board.fifty_move_rule && pos.halfmove >= rules.fifty_limit() {
        return Outcome::Draw { reason: "50-move rule".into() };
    }
    if rules.board.repetition_draw && history.iter().filter(|p| p.hash == pos.hash).count() >= 3 {
        return Outcome::Draw { reason: "threefold repetition".into() };
    }
    Outcome::Ongoing
}

impl Game {
    pub fn new(rules: Arc<Rules>) -> Game {
        let start = rules.start;
        Game { rules, positions: vec![start], moves: vec![], cursor: 0, forced: None, start_fen: None }
    }

    pub fn from_position(rules: Arc<Rules>, pos: Position) -> Game {
        let fen = to_fen(&rules, &pos);
        Game { rules, positions: vec![pos], moves: vec![], cursor: 0, forced: None, start_fen: fen }
    }

    pub fn current(&self) -> &Position {
        &self.positions[self.cursor]
    }

    pub fn at_tip(&self) -> bool {
        self.cursor + 1 == self.positions.len()
    }

    pub fn outcome(&self) -> Outcome {
        if self.at_tip() {
            if let Some(f) = &self.forced {
                return f.clone();
            }
        }
        outcome_of(&self.rules, self.current(), &self.positions[..=self.cursor])
    }

    pub fn legal(&self) -> Vec<Move> {
        if self.outcome() != Outcome::Ongoing {
            return vec![];
        }
        self.rules.legal_moves(self.current())
    }

    /// Play a legal move at the cursor; later history is discarded.
    pub fn play(&mut self, mv: Move) -> Result<&MoveRec, String> {
        let legal = self.legal();
        if !legal.contains(&mv) {
            return Err("illegal move".into());
        }
        let pos = *self.current();
        let san = san(&self.rules, &pos, mv, &legal);
        let mut np = pos;
        let mut rel = Vec::new();
        self.rules.apply(&mut np, mv, Some(&mut rel));
        settle(&self.rules, &mut np);
        self.positions.truncate(self.cursor + 1);
        self.moves.truncate(self.cursor);
        self.forced = None;
        self.positions.push(np);
        self.moves.push(MoveRec { mv, uci: self.rules.uci(mv), san, team: pos.side, relocations: rel });
        self.cursor += 1;
        Ok(self.moves.last().expect("just pushed"))
    }

    pub fn play_uci(&mut self, s: &str) -> Result<&MoveRec, String> {
        let mv = self.legal().into_iter().find(|&m| self.rules.uci(m) == s.trim()).ok_or_else(|| format!("illegal move {}", s))?;
        self.play(mv)
    }

    /// Take back the last move (agreed takebacks). False when there is none.
    pub fn undo_last(&mut self) -> bool {
        if self.moves.is_empty() {
            return false;
        }
        self.positions.truncate(self.moves.len());
        self.moves.pop();
        self.cursor = self.positions.len() - 1;
        self.forced = None;
        true
    }

    pub fn goto(&mut self, ply: usize) {
        self.cursor = ply.min(self.positions.len() - 1);
    }

    pub fn resign(&mut self, team: u8) {
        self.positions.truncate(self.cursor + 1);
        self.moves.truncate(self.cursor);
        let pos = self.current();
        let winner = self.rules.next_team(pos, team as usize) as u8;
        self.forced = Some(Outcome::Win { team: winner, reason: format!("{} resigned", self.rules.teams[team as usize].name) });
    }

    /// `team` ran out of time: the opponent wins, unless it cannot mate at all.
    pub fn timeout(&mut self, team: u8) {
        self.positions.truncate(self.cursor + 1);
        self.moves.truncate(self.cursor);
        let pos = *self.current();
        let winner = self.rules.next_team(&pos, team as usize);
        self.forced = Some(if self.rules.can_mate(&pos, winner) {
            Outcome::Win { team: winner as u8, reason: "time".into() }
        } else {
            Outcome::Draw { reason: "timeout vs insufficient material".into() }
        });
    }

    pub fn adjudicate_draw(&mut self, reason: &str) {
        self.forced = Some(Outcome::Draw { reason: reason.into() });
    }

    /// Hashes of the positions up to the cursor (for engine repetition checks).
    pub fn history_hashes(&self) -> Vec<u64> {
        self.positions[..=self.cursor].iter().map(|p| p.hash).collect()
    }

    pub fn result_tag(&self) -> String {
        match self.outcome() {
            Outcome::Ongoing => "*".into(),
            Outcome::Draw { .. } => "1/2-1/2".into(),
            Outcome::Win { team, .. } if self.rules.n_teams() == 2 => if team == 0 { "1-0" } else { "0-1" }.into(),
            Outcome::Win { .. } => "*".into(),
        }
    }

    pub fn pgn(&self, tags: &[(&str, String)]) -> String {
        self.pgn_with(tags, &Default::default())
    }

    /// PGN with annotations: symbols as NAGs ($1..$6), comments and drawings
    /// (`[%cal]` / `[%csl]`) after each move; ply 0's comment before the first move.
    pub fn pgn_with(&self, tags: &[(&str, String)], notes: &crate::core::annot::Notes) -> String {
        let mut s = String::new();
        let mut all: Vec<(String, String)> = tags.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        all.push(("Result".into(), self.result_tag()));
        if !self.rules.standard {
            all.push(("Variant".into(), format!("ChessForge:{}", self.rules.board.id)));
        }
        if let Outcome::Win { team, reason } = self.outcome() {
            all.push(("Winner".into(), self.rules.teams[team as usize].name.clone()));
            all.push(("Termination".into(), reason));
        } else if let Outcome::Draw { reason } = self.outcome() {
            all.push(("Termination".into(), reason));
        }
        if let Some(f) = &self.start_fen {
            if *f != to_fen(&self.rules, &self.rules.start).unwrap_or_default() {
                all.push(("SetUp".into(), "1".into()));
                all.push(("FEN".into(), f.clone()));
            }
        }
        for (k, v) in all {
            s.push_str(&format!("[{} \"{}\"]\n", k, v.replace('"', "'")));
        }
        s.push('\n');
        // Duck Chess: each turn is two plies (move, then "@square" for the duck).
        let n = self.rules.n_teams() * if self.rules.board.duck { 2 } else { 1 };
        let mut line = String::new();
        if let Some(c) = notes.get(&0).and_then(|a| a.comment_pgn()) {
            line.push_str(&format!("{{{}}} ", c));
        }
        for (i, m) in self.moves.iter().enumerate() {
            if i % n == 0 {
                line.push_str(&format!("{}. ", i / n + 1));
            } else if notes.get(&i).and_then(|a| a.comment_pgn()).is_some() {
                line.push_str(&format!("{}... ", i / n + 1));
            }
            line.push_str(&m.san);
            line.push(' ');
            if let Some(a) = notes.get(&(i + 1)) {
                if let Some(k) = a.nag.as_deref().and_then(crate::core::annot::nag_number) {
                    line.push_str(&format!("${} ", k));
                }
                if let Some(c) = a.comment_pgn() {
                    line.push_str(&format!("{{{}}} ", c));
                }
            }
        }
        line.push_str(&self.result_tag());
        s.push_str(&line);
        s.push('\n');
        s
    }
}
