//! Personal challenges: one small goal per feature (use it, finish it, master
//! it), counted locally in the `counters` table, plus a weekly challenge drawn
//! from the date (the same for everyone in the same week, no server needed).
use crate::app::{lock, AppState, Inner, Session};
use crate::core::game::Outcome;
use crate::engines::Backend;
use serde::Serialize;
use tauri::State;

type Res<T> = Result<T, String>;

/// (id, counter, target, group, the UI may report it).
const DEFS: &[(&str, &str, i64, &str, bool)] = &[
    // engines
    ("lab", "use:lab", 1, "engines", true),
    ("bench", "use:bench", 3, "engines", false),
    ("autotune", "use:autotune", 1, "engines", false),
    ("tablebase", "use:tablebase", 1, "engines", true),
    ("balance", "use:balance", 2, "engines", false),
    ("compare", "use:compare", 5, "engines", false),
    ("xboard", "use:xboard", 1, "engines", false),
    ("fairy", "use:fairy", 1, "engines", false),
    ("plans", "use:plans", 10, "engines", true),
    // learning
    ("classics", "use:classics", 6, "learning", false),
    ("guessClassic", "use:guessClassic", 1, "learning", true),
    ("exam", "use:exam", 1, "learning", false),
    ("exam1500", "best:exam", 1500, "learning", false),
    ("hoe", "use:hoe", 3, "learning", false),
    ("plan", "use:plan", 1, "learning", false),
    ("clock", "use:clock", 1, "learning", true),
    ("brilliant", "use:brilliant", 1, "learning", true),
    ("blind", "use:blind", 3, "learning", true),
    // play
    ("win", "use:win", 1, "play", false),
    ("winBlack", "use:winBlack", 3, "play", false),
    ("winVariant", "use:winVariant", 5, "play", false),
    ("table", "use:table", 1, "play", true),
    ("summary", "use:summary", 10, "play", true),
    // LAN
    ("swiss", "use:swiss", 1, "lan", true),
    ("simul", "use:simul", 1, "lan", true),
    ("voice", "use:voice", 1, "lan", true),
    ("emote", "use:emote", 10, "lan", true),
    // look and feel
    ("particles", "use:particles", 1, "visual", true),
    ("themeEditor", "use:themeEditor", 1, "visual", true),
    ("pieceGen", "use:pieceGen", 1, "visual", true),
    ("poster", "use:poster", 1, "visual", true),
    ("wallpaper", "use:wallpaper", 1, "visual", true),
    ("photo3d", "use:photo3d", 1, "visual", true),
    ("env3d", "use:env3d", 3, "visual", true),
    ("cameras", "use:cameras", 1, "visual", true),
    ("recognize", "use:recognize", 1, "visual", true),
    ("stream", "use:stream", 1, "visual", true),
    ("zoom", "use:zoom", 1, "visual", true),
    ("eink", "use:eink", 1, "visual", true),
    ("hexKeys", "use:hexKeys", 1, "visual", true),
    ("fantasy", "use:fantasy", 1, "visual", true),
    ("animated", "use:animated", 1, "visual", true),
    // workspace
    ("palette", "use:palette", 5, "workspace", true),
    ("focus", "use:focus", 1, "workspace", true),
    ("panels", "use:panels", 1, "workspace", true),
    ("shortcuts", "use:shortcuts", 1, "workspace", true),
    ("settingsSearch", "use:settingsSearch", 1, "workspace", true),
    ("weekly", "use:weekly", 1, "workspace", false),
];

/// Count one use of a feature.
pub fn used(inner: &Inner, feature: &str) {
    let _ = lock(&inner.db).add_counter(&format!("use:{}", feature), 1);
}

/// Monday-based week number (days since 1970-01-01, a Thursday).
pub fn week_of(ts: i64) -> i64 {
    (ts.div_euclid(86_400) + 3).div_euclid(7)
}

pub fn week_now() -> i64 {
    week_of(crate::data::now())
}

/// The weekly challenge: (kind, parameter, target).
pub fn weekly(week: i64) -> (&'static str, String, i64) {
    const VARIANTS: [&str; 7] = ["atomic", "king-of-the-hill", "three-check", "crazyhouse", "horde", "racing-kings", "antichess"];
    // A fixed scramble of the week number, so neighbouring weeks differ.
    let x = (week as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17);
    match x % 6 {
        0 => ("winBlack", String::new(), 2),
        1 => ("winShort", (25 + (x / 7 % 4) * 5).to_string(), 1),
        2 => ("puzzles", String::new(), 10 + (x / 11 % 3) as i64 * 5),
        3 => ("variant", VARIANTS[(x / 13 % VARIANTS.len() as u64) as usize].to_string(), 2),
        4 => ("exam", String::new(), 1200 + (x / 17 % 4) as i64 * 200),
        _ => ("wins", String::new(), 3 + (x / 19 % 3) as i64),
    }
}

fn weekly_key(week: i64) -> String {
    format!("wk:{}:progress", week)
}

/// After a recorded game: wins and the weekly challenge.
pub fn on_game(inner: &Inner, s: &Session) {
    let humans: Vec<usize> = s.seats.iter().enumerate().filter(|(_, x)| x.human && x.remote.is_none()).map(|(i, _)| i).collect();
    let engines: Vec<&Backend> = s.seats.iter().filter_map(|x| x.engine.as_ref().map(|e| &e.backend)).collect();
    let standard = s.game.rules.standard;
    let db = lock(&inner.db);
    if !standard && engines.iter().any(|b| matches!(b, Backend::Uci { .. })) {
        let _ = db.add_counter("use:fairy", 1);
    }
    if engines.iter().any(|b| matches!(b, Backend::Xboard { .. })) {
        let _ = db.add_counter("use:xboard", 1);
    }
    let [me] = humans[..] else { return };
    let Outcome::Win { team, .. } = s.game.outcome() else { return };
    if team as usize != me {
        return;
    }
    let _ = db.add_counter("use:win", 1);
    if me == 1 {
        let _ = db.add_counter("use:winBlack", 1);
    }
    if !standard {
        let _ = db.add_counter("use:winVariant", 1);
    }
    let week = week_now();
    let (kind, param, _) = weekly(week);
    let counts = match kind {
        "winBlack" => me == 1 && !engines.is_empty(),
        "winShort" => param.parse::<usize>().map(|n| s.game.moves.len().div_ceil(2) <= n).unwrap_or(false),
        "variant" => s.game.rules.board.id == param,
        "wins" => !engines.is_empty(),
        _ => false,
    };
    if counts {
        let _ = db.add_counter(&weekly_key(week), 1);
    }
}

/// A puzzle solved (the weekly puzzle challenge).
pub fn on_puzzle(inner: &Inner) {
    let week = week_now();
    if weekly(week).0 == "puzzles" {
        let _ = lock(&inner.db).add_counter(&weekly_key(week), 1);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Challenge {
    id: &'static str,
    group: &'static str,
    have: i64,
    target: i64,
    done: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Weekly {
    week: i64,
    kind: &'static str,
    param: String,
    have: i64,
    target: i64,
    done: bool,
    days_left: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChallengesView {
    items: Vec<Challenge>,
    weekly: Weekly,
    /// Weekly challenges completed so far.
    weeks_done: i64,
}

#[tauri::command]
pub fn challenges_list(state: State<'_, AppState>) -> ChallengesView {
    let db = lock(&state.0.db);
    let week = week_now();
    let (kind, param, target) = weekly(week);
    let have = if kind == "exam" { db.counter(&format!("wk:{}:exam", week)) } else { db.counter(&weekly_key(week)) };
    let done = have >= target;
    // The first time this week's challenge is complete, it counts once.
    if done && db.counter(&format!("wk:{}:done", week)) == 0 {
        let _ = db.add_counter(&format!("wk:{}:done", week), 1);
        let _ = db.add_counter("use:weekly", 1);
    }
    let days_left = 7 - (crate::data::now().div_euclid(86_400) + 3).rem_euclid(7);
    let items = DEFS.iter().map(|&(id, key, target, group, _)| {
        let have = db.counter(key);
        Challenge { id, group, have: have.min(target), target, done: have >= target }
    });
    ChallengesView { items: items.collect(), weekly: Weekly { week, kind, param, have: have.min(target), target, done, days_left }, weeks_done: db.counter("use:weekly") }
}

/// The UI reports a feature it runs by itself (only keys the list allows).
#[tauri::command]
pub fn challenge_used(state: State<'_, AppState>, id: String) -> Res<()> {
    let (_, key, _, _, ui) = DEFS.iter().find(|d| d.0 == id).ok_or("unknown challenge")?;
    if !ui {
        return Err("this challenge is counted by the app itself".into());
    }
    lock(&state.0.db).add_counter(key, 1).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_and_weekly_challenges_are_stable() {
        // 1970-01-05 was a Monday: a new week starts there.
        assert_eq!(week_of(4 * 86_400 - 1), week_of(0));
        assert_eq!(week_of(4 * 86_400), week_of(0) + 1);
        assert_eq!(weekly(2900), weekly(2900), "the same week, the same challenge");
        let kinds: std::collections::HashSet<_> = (0..60).map(|w| weekly(w).0).collect();
        assert!(kinds.len() >= 5, "the weeks rotate through the kinds: {kinds:?}");
        let ids: std::collections::HashSet<_> = DEFS.iter().map(|d| d.0).collect();
        assert_eq!(ids.len(), DEFS.len(), "challenge ids are unique");
    }
}
