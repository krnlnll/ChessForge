//! Training helpers: spaced repetition, the daily plan and streaks, "guess the
//! move" scoring, "calculate 3 moves" grading and the board veil (blindfold /
//! ghost pieces). Pure logic here; storage lives in `data.rs`, commands in `app.rs`.
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------ spaced repetition

/// One card (a failed puzzle or an opening position you got wrong).
/// Scheduling is a small SM-2 variant: right answers grow the interval
/// (1 day, 3 days, then × ease); a wrong answer brings the card back in 10
/// minutes and lowers its ease.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    /// "puzzle" (item = puzzle id) or "opening" (item = "<fen>|<team>").
    pub kind: String,
    pub item: String,
    pub ease: f64,
    pub interval_days: f64,
    /// Unix seconds when it is due.
    pub due: i64,
    pub reps: u32,
    pub lapses: u32,
}

pub const RELEARN_SECS: i64 = 600;

impl Card {
    pub fn new(kind: &str, item: &str, now: i64) -> Card {
        Card { kind: kind.into(), item: item.into(), ease: 2.5, interval_days: 0.0, due: now, reps: 0, lapses: 0 }
    }

    pub fn review(&mut self, correct: bool, now: i64) {
        if correct {
            self.reps += 1;
            self.interval_days = match self.reps {
                1 => 1.0,
                2 => 3.0,
                _ => (self.interval_days * self.ease).round().max(1.0),
            };
            self.ease = (self.ease + 0.1).min(3.0);
            self.due = now + (self.interval_days * 86_400.0) as i64;
        } else {
            self.lapses += 1;
            self.reps = 0;
            self.interval_days = 0.0;
            self.ease = (self.ease - 0.2).max(1.3);
            self.due = now + RELEARN_SECS;
        }
    }
}

// ------------------------------------------------------------ daily plan

pub const GOAL_PUZZLES: u32 = 2;
pub const GOAL_OPENING: u32 = 1;
pub const GOAL_ENDGAME: u32 = 1;

/// The local calendar day number for `now` with the UI's timezone offset
/// (minutes, as JavaScript's getTimezoneOffset: UTC − local).
pub fn local_day(now: i64, tz_offset_min: i64) -> i64 {
    (now - tz_offset_min * 60).div_euclid(86_400)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayProgress {
    pub puzzles: u32,
    pub opening: u32,
    pub endgame: u32,
}

impl DayProgress {
    pub fn complete(&self) -> bool {
        self.puzzles >= GOAL_PUZZLES && self.opening >= GOAL_OPENING && self.endgame >= GOAL_ENDGAME
    }
}

/// Consecutive complete days ending today, or ending yesterday when today is
/// not finished yet (the streak is still alive). `complete_days` is any order.
pub fn streak(complete_days: &[i64], today: i64) -> u32 {
    let has = |d: i64| complete_days.contains(&d);
    let mut d = if has(today) { today } else { today - 1 };
    let mut n = 0;
    while has(d) {
        n += 1;
        d -= 1;
    }
    n
}

pub fn best_streak(complete_days: &[i64]) -> u32 {
    let mut days = complete_days.to_vec();
    days.sort_unstable();
    days.dedup();
    let (mut best, mut run, mut prev) = (0u32, 0u32, i64::MIN);
    for d in days {
        run = if d == prev + 1 { run + 1 } else { 1 };
        best = best.max(run);
        prev = d;
    }
    best
}

// ------------------------------------------------------------ guess the move

/// Points for a guess: 2 = the move actually played in the game, 1 = the
/// engine's best move (when different), 0 otherwise.
pub fn guess_points(guess: &str, real: &str, engine_best: Option<&str>) -> u32 {
    if guess == real {
        2
    } else if engine_best == Some(guess) {
        1
    } else {
        0
    }
}

// ------------------------------------------------------------ calculate 3 moves

/// Grade an answer in the final position from the engine's ranking
/// (mover-perspective centipawns, best first): 2 = the best move, 1 = within
/// 60 centipawns of it, 0 = legal but worse.
pub fn calc_points(answer: &str, ranked: &[(String, i32)]) -> u32 {
    let Some((best, top)) = ranked.first() else { return 0 };
    if answer == best {
        return 2;
    }
    match ranked.iter().find(|(u, _)| u == answer) {
        Some((_, s)) if top - s <= 60 => 1,
        _ => 0,
    }
}

// ------------------------------------------------------------ board veil

/// What the board shows: everything, pieces as anonymous team discs ("ghost"),
/// or no pieces at all ("blind"). Moves are still checked by the core.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Veil {
    #[default]
    Off,
    Ghost,
    Blind,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_grow_on_success_and_come_back_after_a_miss() {
        let mut c = Card::new("puzzle", "7", 1_000);
        c.review(false, 1_000);
        assert_eq!((c.due, c.lapses, c.reps), (1_000 + RELEARN_SECS, 1, 0));
        assert!((c.ease - 2.3).abs() < 1e-9);
        c.review(true, 2_000);
        assert_eq!(c.interval_days, 1.0);
        c.review(true, 3_000);
        assert_eq!(c.interval_days, 3.0);
        c.review(true, 4_000);
        assert_eq!(c.interval_days, (3.0f64 * 2.5).round(), "interval × ease");
        assert_eq!(c.due, 4_000 + (c.interval_days * 86_400.0) as i64);
        for _ in 0..20 {
            c.review(false, 0);
        }
        assert!(c.ease >= 1.3, "ease has a floor");
    }

    #[test]
    fn local_days_and_streaks() {
        // 2026-11-29 02:00 UTC is still Nov 28 in UTC−3 (offset +180).
        let t = 1_795_917_600; // 2026-11-29T02:00:00Z
        assert_eq!(local_day(t, 180), local_day(t, 0) - 1);
        assert_eq!(streak(&[], 100), 0);
        assert_eq!(streak(&[98, 99, 100], 100), 3);
        assert_eq!(streak(&[98, 99], 100), 2, "today not done yet: yesterday's streak is alive");
        assert_eq!(streak(&[97, 98], 100), 0, "a missed day breaks it");
        assert_eq!(best_streak(&[1, 2, 3, 7, 8, 3]), 3);
        assert!(DayProgress { puzzles: 2, opening: 1, endgame: 1 }.complete());
        assert!(!DayProgress { puzzles: 1, opening: 1, endgame: 1 }.complete());
    }

    #[test]
    fn guess_and_calc_scoring() {
        assert_eq!(guess_points("e2e4", "e2e4", Some("d2d4")), 2);
        assert_eq!(guess_points("d2d4", "e2e4", Some("d2d4")), 1);
        assert_eq!(guess_points("c2c4", "e2e4", Some("d2d4")), 0);
        let ranked = vec![("g1f3".to_string(), 40), ("d2d4".to_string(), -10), ("a2a3".to_string(), -90)];
        assert_eq!(calc_points("g1f3", &ranked), 2);
        assert_eq!(calc_points("d2d4", &ranked), 1);
        assert_eq!(calc_points("a2a3", &ranked), 0);
        assert_eq!(calc_points("h2h4", &ranked), 0);
    }
}
