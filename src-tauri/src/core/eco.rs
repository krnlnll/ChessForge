//! Opening names (ECO codes) computed locally from the bundled lichess
//! `chess-openings` data set (CC0-1.0, public domain). Each line is replayed
//! once into a position hash, so transpositions find the same name.
use super::game::Game;
use super::pgn;
use super::rules::{Position, Rules};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const DATA: &str = include_str!("eco.tsv");

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Opening {
    pub eco: String,
    pub name: String,
}

/// Position key for names: the hash without the en-passant square, so a double
/// pawn step that allows no capture matches the same position reached otherwise.
fn key(rules: &Rules, pos: &Position) -> u64 {
    match pos.ep {
        Some((t, _)) => pos.hash ^ rules.ep_key(t as usize),
        None => pos.hash,
    }
}

/// Position key (standard chess) -> opening. Built on first use.
fn table() -> &'static HashMap<u64, Opening> {
    static T: OnceLock<HashMap<u64, Opening>> = OnceLock::new();
    T.get_or_init(|| {
        let rules = Arc::new(super::standard_rules());
        let mut map = HashMap::new();
        for line in DATA.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.splitn(3, '\t');
            let (Some(eco), Some(name), Some(moves)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Some(g) = pgn::parse_pgn(moves).into_iter().next() else { continue };
            if let Ok(game) = pgn::replay(rules.clone(), &g) {
                // First (most general) name wins for a position reached by several lines.
                map.entry(key(&rules, game.current())).or_insert(Opening { eco: eco.into(), name: name.into() });
            }
        }
        map
    })
}

/// Opening of a single position (standard chess only).
pub fn lookup(rules: &Rules, pos: &Position) -> Option<Opening> {
    if !rules.standard {
        return None;
    }
    table().get(&key(rules, pos)).cloned()
}

/// Deepest named position up to the game's cursor.
pub fn opening_of(g: &Game) -> Option<Opening> {
    if !g.rules.standard {
        return None;
    }
    g.positions[..=g.cursor].iter().rev().find_map(|p| table().get(&key(&g.rules, p)).cloned())
}

pub fn count() -> usize {
    table().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(moves: &[&str]) -> Option<Opening> {
        let mut g = Game::new(Arc::new(crate::core::standard_rules()));
        for m in moves {
            g.play_uci(m).unwrap();
        }
        opening_of(&g)
    }

    #[test]
    fn names_common_openings_and_transpositions() {
        assert!(count() > 3000, "{} positions", count());
        let ruy = named(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]).unwrap();
        assert_eq!(ruy.eco, "C60");
        assert!(ruy.name.starts_with("Ruy Lopez"), "{}", ruy.name);
        assert!(named(&["e2e4", "c7c5"]).unwrap().name.starts_with("Sicilian Defense"));
        // A later non-book move keeps the last known name.
        let deep = named(&["e2e4", "c7c5", "a2a3", "h7h6", "h2h3"]).unwrap();
        assert_eq!(deep.eco, "B20");
        // Transposition: 1.Nf3 d5 2.d4 reaches the same position as 1.d4 d5 2.Nf3.
        assert_eq!(named(&["g1f3", "d7d5", "d2d4"]), named(&["d2d4", "d7d5", "g1f3"]));
        assert!(named(&[]).is_none());
    }
}
