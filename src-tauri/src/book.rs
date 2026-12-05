//! Default opening book: named main lines (standard chess) that engines with
//! "use book" follow and the explorer marks. The 20 bundled lines are copied
//! verbatim from the lichess `chess-openings` data (CC0-1.0); the user can edit
//! and extend the list, which is stored per profile in the settings table.
use crate::core::game::Game;
use crate::core::pgn;
use crate::core::rules::{Position, Rules};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const DEFAULTS: &str = include_str!("book.tsv");
const KEY: &str = "openingBook";
pub const MAX_LINES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookLine {
    pub eco: String,
    pub name: String,
    /// SAN movetext, e.g. "1. e4 e5 2. Nf3 Nc6".
    pub moves: String,
    /// Who the line is credited to (a content creator or a player), if anyone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// "creator", "played" or "named" (see `named_book.tsv`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The engine's evaluation after the line, centipawns for White (built-in lines).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eval: Option<i32>,
}

pub fn defaults() -> Vec<BookLine> {
    DEFAULTS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            Some(BookLine { eco: p.next()?.into(), name: p.next()?.into(), moves: p.next()?.into(), by: None, role: None, eval: None })
        })
        .collect()
}

/// The line replayed from the start (error names the first illegal move).
pub fn replay(rules: &Arc<Rules>, line: &BookLine) -> Result<Game, String> {
    let g = pgn::parse_pgn(&line.moves).into_iter().next().ok_or("no moves in the line")?;
    let game = pgn::replay(rules.clone(), &g)?;
    if game.moves.is_empty() {
        return Err("no moves in the line".into());
    }
    Ok(game)
}

pub fn load(db: &crate::data::Db) -> Vec<BookLine> {
    db.get(KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(defaults)
}

/// Validate every line (legal from the start position, non-empty name) and store.
pub fn save(db: &crate::data::Db, lines: Vec<BookLine>) -> Result<Vec<BookLine>, String> {
    if lines.len() > MAX_LINES {
        return Err("too many book lines".into());
    }
    let rules = Arc::new(crate::core::standard_rules());
    for l in &lines {
        check_line(&rules, l)?;
    }
    db.set(KEY, &serde_json::to_string(&lines).map_err(|e| e.to_string())?)?;
    Ok(lines)
}

/// A line is valid: named, short ECO and credit, legal from the start position.
pub fn check_line(rules: &Arc<Rules>, l: &BookLine) -> Result<(), String> {
    if l.name.trim().is_empty() || l.name.len() > 120 || l.eco.len() > 8 || l.moves.len() > 2000 || l.by.as_ref().is_some_and(|b| b.len() > 120) {
        return Err("each book line needs a name (and a short ECO code)".into());
    }
    if l.role.as_deref().is_some_and(|r| !["creator", "played", "named"].contains(&r)) {
        return Err(format!("book line {}: unknown credit role", l.name));
    }
    replay(rules, l).map(|_| ()).map_err(|e| format!("book line {}: {}", l.name, e))
}

pub fn reset(db: &crate::data::Db) -> Result<Vec<BookLine>, String> {
    db.set(KEY, &serde_json::to_string(&defaults()).map_err(|e| e.to_string())?)?;
    Ok(defaults())
}

/// Book continuations from `pos`: (uci, index of the line). Matches by position,
/// so a transposition into a book line also finds it.
pub fn continuations(lines: &[BookLine], rules: &Arc<Rules>, pos: &Position) -> Vec<(String, usize)> {
    if !rules.standard {
        return vec![];
    }
    let mut out: Vec<(String, usize)> = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let Ok(g) = replay(rules, l) else { continue };
        for (ply, p) in g.positions.iter().enumerate().take(g.moves.len()) {
            if p.hash == pos.hash && p.side == pos.side {
                out.push((g.moves[ply].uci.clone(), i));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every default line is a verbatim row of the bundled CC0 data set and plays legally.
    #[test]
    fn default_lines_come_from_the_dataset_and_are_legal() {
        let eco = include_str!("core/eco.tsv");
        let lines = defaults();
        assert_eq!(lines.len(), 20);
        let rules = Arc::new(crate::core::standard_rules());
        for l in &lines {
            assert!(eco.lines().any(|r| r == format!("{}\t{}\t{}", l.eco, l.name, l.moves)), "not verbatim: {}", l.name);
            let g = replay(&rules, l).unwrap();
            assert!(g.moves.len() >= 5, "{} is too short", l.name);
            // The named opening of the final position agrees with the line's ECO family.
            let named = crate::core::eco::opening_of(&g).expect("named");
            assert_eq!(&named.eco[..1], &l.eco[..1], "{} -> {:?}", l.name, named);
        }
    }

    #[test]
    fn continuations_follow_lines_and_transpositions() {
        let rules = Arc::new(crate::core::standard_rules());
        let lines = defaults();
        let start = *Game::new(rules.clone()).current();
        let first: std::collections::BTreeSet<String> = continuations(&lines, &rules, &start).into_iter().map(|(u, _)| u).collect();
        assert_eq!(first.into_iter().collect::<Vec<_>>(), vec!["c2c4", "d2d4", "e2e4"]);
        // After 1. e4 c5 the Sicilian lines (Najdorf, Dragon) continue with Nf3.
        let mut g = Game::new(rules.clone());
        g.play_uci("e2e4").unwrap();
        g.play_uci("c7c5").unwrap();
        let c = continuations(&lines, &rules, g.current());
        assert!(c.iter().all(|(u, _)| u == "g1f3") && c.len() == 2, "{:?}", c);
        // An illegal user line is refused with its name.
        let db = crate::data::Db::open(&std::env::temp_dir().join(format!("cf-book-{}.db", std::process::id()))).unwrap();
        let bad = BookLine { eco: "Z00".into(), name: "Nonsense".into(), moves: "1. e4 e5 2. Ke3".into(), by: None, role: None, eval: None };
        assert!(save(&db, vec![bad]).unwrap_err().starts_with("book line Nonsense: "));
        let mine = BookLine { eco: "C20".into(), name: "My line".into(), moves: "1. e4 e5 2. Qh5".into(), by: None, role: None, eval: None };
        assert_eq!(save(&db, vec![mine.clone()]).unwrap(), vec![mine]);
        assert_eq!(load(&db).len(), 1);
        assert_eq!(reset(&db).unwrap().len(), 20);
    }
}
