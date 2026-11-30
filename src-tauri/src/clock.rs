//! Chess clocks. Pure time arithmetic on caller-supplied millisecond timestamps
//! (the app passes a monotonic clock), so every rule is unit-testable.
//!
//! - Fischer increment: added to the mover's clock after each completed move.
//! - Simple (US) delay: the first `delay` ms of each move are free.
//! - Bronstein delay: time is charged, then up to `delay` ms of it is refunded.
//!
//! The clock starts with the first move (that move is not timed), like most
//! online sites. A turn can be paused and resumed without consuming time.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum DelayKind {
    #[default]
    None,
    Simple,
    Bronstein,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeControl {
    pub initial_ms: u64,
    #[serde(default)]
    pub increment_ms: u64,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default)]
    pub delay_kind: DelayKind,
}

impl TimeControl {
    /// Presets offered by the UI (id, control).
    pub fn presets() -> Vec<(&'static str, TimeControl)> {
        let m = |min: u64, inc: u64| TimeControl { initial_ms: min * 60_000, increment_ms: inc * 1000, delay_ms: 0, delay_kind: DelayKind::None };
        vec![("bullet", m(1, 0)), ("bullet21", m(2, 1)), ("blitz", m(3, 2)), ("blitz5", m(5, 0)), ("rapid", m(10, 0)), ("rapid15", m(15, 10)), ("classical", m(30, 0))]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Turn {
    team: usize,
    /// Time already spent on this turn before the last pause.
    spent: u64,
    /// When the turn (re)started running; None while paused.
    since: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clock {
    pub tc: TimeControl,
    remaining: Vec<i64>,
    turn: Option<Turn>,
    flagged: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockView {
    pub tc: TimeControl,
    /// Milliseconds left per team at the moment the view was built.
    pub remaining: Vec<i64>,
    /// Team whose clock is running (None before the first move, paused or finished).
    pub running: Option<usize>,
    pub paused: bool,
}

impl Clock {
    pub fn new(tc: TimeControl, teams: usize) -> Clock {
        Clock { tc, remaining: vec![tc.initial_ms as i64; teams], turn: None, flagged: None }
    }

    fn spent(&self, now: u64) -> u64 {
        self.turn.map_or(0, |t| t.spent + t.since.map_or(0, |s| now.saturating_sub(s)))
    }

    /// Time charged so far on the current turn (delay already applied).
    fn charged(&self, now: u64) -> i64 {
        let spent = self.spent(now);
        match self.tc.delay_kind {
            DelayKind::Simple => spent.saturating_sub(self.tc.delay_ms) as i64,
            _ => spent as i64,
        }
    }

    pub fn remaining_at(&self, team: usize, now: u64) -> i64 {
        let base = self.remaining[team];
        match self.turn {
            Some(t) if t.team == team => base - self.charged(now),
            _ => base,
        }
    }

    /// Time left for the team whose clock is running (None when stopped).
    pub fn running_left(&self, now: u64) -> Option<i64> {
        self.turn.filter(|t| t.since.is_some()).map(|t| self.remaining_at(t.team, now))
    }

    /// The team whose time has run out, if any.
    pub fn flag(&mut self, now: u64) -> Option<usize> {
        if self.flagged.is_none() {
            if let Some(t) = self.turn {
                if self.remaining_at(t.team, now) <= 0 {
                    self.remaining[t.team] = 0;
                    self.turn = None;
                    self.flagged = Some(t.team);
                }
            }
        }
        self.flagged
    }

    /// A move was completed by `mover`; `next` starts thinking.
    /// Returns Err(team) if the mover's flag fell before the move.
    pub fn moved(&mut self, mover: usize, next: usize, now: u64) -> Result<(), usize> {
        if let Some(f) = self.flag(now) {
            return Err(f);
        }
        if let Some(t) = self.turn.filter(|t| t.team == mover) {
            let spent = self.spent(now);
            let charged = self.charged(now);
            let refund = if self.tc.delay_kind == DelayKind::Bronstein { spent.min(self.tc.delay_ms) as i64 } else { 0 };
            self.remaining[t.team] = self.remaining[t.team] - charged + refund + self.tc.increment_ms as i64;
        }
        self.turn = Some(Turn { team: next, spent: 0, since: Some(now) });
        Ok(())
    }

    pub fn pause(&mut self, now: u64) {
        if let Some(t) = self.turn.as_mut() {
            if let Some(s) = t.since.take() {
                t.spent += now.saturating_sub(s);
            }
        }
    }

    pub fn resume(&mut self, now: u64) {
        if let Some(t) = self.turn.as_mut() {
            if t.since.is_none() && self.flagged.is_none() {
                t.since = Some(now);
            }
        }
    }

    /// Stop for good (game over).
    pub fn finish(&mut self, now: u64) {
        self.pause(now);
        if let Some(t) = self.turn.take() {
            let c = match self.tc.delay_kind {
                DelayKind::Simple => t.spent.saturating_sub(self.tc.delay_ms) as i64,
                _ => t.spent as i64,
            };
            self.remaining[t.team] -= c;
        }
    }

    /// Give the turn to `team` from now (after an agreed takeback; spectators joining).
    pub fn restart(&mut self, team: usize, now: u64) {
        if self.flagged.is_none() {
            self.turn = Some(Turn { team, spent: 0, since: Some(now) });
        }
    }

    /// LAN guest: adopt the host's times; the running turn restarts now.
    pub fn sync(&mut self, remaining: &[i64], now: u64) {
        if remaining.len() == self.remaining.len() {
            self.remaining = remaining.to_vec();
        }
        if let Some(t) = self.turn.as_mut() {
            t.spent = 0;
            if t.since.is_some() {
                t.since = Some(now);
            }
        }
    }

    pub fn view(&self, now: u64) -> ClockView {
        ClockView {
            tc: self.tc,
            remaining: (0..self.remaining.len()).map(|i| self.remaining_at(i, now).max(0)).collect(),
            running: self.turn.filter(|t| t.since.is_some()).map(|t| t.team),
            paused: self.turn.is_some_and(|t| t.since.is_none()),
        }
    }

    /// How long an engine on move may think, so it never overruns its clock.
    pub fn engine_budget(&self, team: usize, now: u64, ply: usize) -> u64 {
        budget(self.remaining_at(team, now), self.tc, ply)
    }
}

/// Think-time budget from the remaining time: a share of the clock plus most of
/// the increment and free delay, capped well below what is left.
pub fn budget(remaining: i64, tc: TimeControl, ply: usize) -> u64 {
    let rem = remaining.max(0) as u64;
    // Reserve for move transport / engine overhead.
    let reserve = 60 + rem / 20;
    let usable = rem.saturating_sub(reserve);
    let moves_to_go = 40u64.saturating_sub(ply as u64 / 2).max(20);
    // Simple delay is genuinely free; Bronstein time still runs down while thinking.
    let free = if tc.delay_kind == DelayKind::Simple { tc.delay_ms * 9 / 10 } else { 0 };
    let want = rem / moves_to_go + tc.increment_ms * 4 / 5 + free;
    want.min(usable / 3 + free.min(usable)).max(if usable > 0 { 10.min(usable) } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tc(initial: u64, inc: u64, delay: u64, kind: DelayKind) -> TimeControl {
        TimeControl { initial_ms: initial, increment_ms: inc, delay_ms: delay, delay_kind: kind }
    }

    /// White moves at t=0 (untimed first move), then black and white alternate.
    fn start(c: &mut Clock) {
        c.moved(0, 1, 0).unwrap();
    }

    #[test]
    fn first_move_is_free_and_fischer_increment_adds_after_the_move() {
        let mut c = Clock::new(tc(1000, 100, 0, DelayKind::None), 2);
        start(&mut c);
        assert_eq!(c.remaining_at(0, 5_000), 1000, "white's first move cost nothing");
        c.moved(1, 0, 300).unwrap();
        assert_eq!(c.remaining_at(1, 300), 1000 - 300 + 100);
    }

    #[test]
    fn simple_delay_is_free_time() {
        let mut c = Clock::new(tc(1000, 0, 200, DelayKind::Simple), 2);
        start(&mut c);
        c.moved(1, 0, 150).unwrap();
        assert_eq!(c.remaining_at(1, 150), 1000, "inside the delay: nothing charged");
        c.moved(0, 1, 650).unwrap();
        assert_eq!(c.remaining_at(0, 650), 1000 - 300, "500 ms spent, 200 free");
    }

    #[test]
    fn bronstein_refunds_up_to_the_delay() {
        let mut c = Clock::new(tc(1000, 0, 200, DelayKind::Bronstein), 2);
        start(&mut c);
        c.moved(1, 0, 150).unwrap();
        assert_eq!(c.remaining_at(1, 150), 1000, "150 charged, 150 refunded");
        c.moved(0, 1, 650).unwrap();
        assert_eq!(c.remaining_at(0, 650), 1000 - 500 + 200);
        // While thinking, Bronstein shows the full charge (refund comes after the move).
        assert_eq!(c.remaining_at(1, 750), 1000 - 100);
    }

    #[test]
    fn flag_falls_even_if_an_increment_would_have_saved_it() {
        let mut c = Clock::new(tc(100, 1000, 0, DelayKind::None), 2);
        start(&mut c);
        assert_eq!(c.moved(1, 0, 150), Err(1));
        assert_eq!(c.flag(10_000), Some(1));
        assert_eq!(c.view(10_000).remaining[1], 0);
    }

    #[test]
    fn pause_does_not_consume_time() {
        let mut c = Clock::new(tc(1000, 0, 0, DelayKind::None), 2);
        start(&mut c);
        c.pause(100);
        assert!(c.view(5_000).paused);
        assert_eq!(c.remaining_at(1, 5_000), 900);
        c.resume(5_000);
        assert_eq!(c.remaining_at(1, 5_200), 700);
        assert_eq!(c.flag(5_200), None);
    }

    #[test]
    fn budget_never_exceeds_what_is_left() {
        let t = tc(60_000, 0, 0, DelayKind::None);
        for rem in [0i64, 5, 50, 100, 200, 1_000, 5_000, 60_000, 600_000] {
            for ply in [0usize, 20, 80, 200] {
                let b = budget(rem, t, ply) as i64;
                assert!(b >= 1, "{rem} {ply}");
                if rem > 100 {
                    assert!(b < rem - 50, "budget {b} too close to remaining {rem}");
                }
            }
        }
        // Increment is mostly spent; long clocks are rationed.
        let inc = tc(60_000, 2_000, 0, DelayKind::None);
        assert!(budget(60_000, inc, 10) >= 1_500 + 60_000 / 40);
        assert!(budget(600_000, t, 0) <= 600_000 / 20);
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;
    use crate::core::game::{Game, Outcome};
    use crate::engines::{EngineHost, EngineSpec, SearchInput};
    use std::sync::Arc;
    use std::time::Instant;

    /// Two internal engines play a real-time bullet game (2 s + 50 ms). Each
    /// thinks within `engine_budget`; neither may lose on time.
    #[test]
    fn engines_respect_the_clock_and_never_flag() {
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules.clone());
        let tc = TimeControl { initial_ms: 2_000, increment_ms: 50, delay_ms: 0, delay_kind: DelayKind::None };
        let mut clock = Clock::new(tc, 2);
        let mut host = EngineHost::default();
        let base: EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "Internal", "backend": { "type": "internal" }, "moveTimeMs": 5000 })).unwrap();
        let t0 = Instant::now();
        let now = || t0.elapsed().as_millis() as u64;
        while g.outcome() == Outcome::Ongoing && g.moves.len() < 120 {
            let side = g.current().side as usize;
            let mut spec = base.clone();
            spec.move_time_ms = spec.move_time_ms.min(clock.engine_budget(side, now(), g.cursor));
            let input = SearchInput { rules: rules.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: g.moves.iter().map(|m| m.uci.clone()).collect() };
            let d = host.think(&spec, &input, false, None).unwrap();
            assert_eq!(clock.flag(now()), None, "engine overran its clock at ply {}", g.moves.len());
            g.play_uci(&d.uci).unwrap();
            clock.moved(side, g.current().side as usize, now()).unwrap();
        }
        assert!(clock.view(now()).remaining.iter().all(|&r| r > 0));
    }
}

#[cfg(test)]
mod result_tests {
    use crate::core::game::{Game, Outcome};
    use crate::core::notation::from_fen;
    use std::sync::Arc;

    #[test]
    fn flag_loses_unless_the_opponent_cannot_mate() {
        let rules = Arc::new(crate::core::standard_rules());
        // White: king + queen. Black: lone king.
        let pos = from_fen(&rules, "7k/8/8/8/8/8/8/KQ6 b - - 0 1").unwrap();
        let mut g = Game::from_position(rules.clone(), pos);
        g.timeout(1);
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "time".into() });
        let mut g = Game::from_position(rules.clone(), pos);
        g.timeout(0);
        assert_eq!(g.outcome(), Outcome::Draw { reason: "timeout vs insufficient material".into() });
    }
}
