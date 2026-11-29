//! Campaign: levels against the roundtable personalities with rising strength,
//! some from special positions. Beating a level unlocks the next one; some
//! levels unlock a reward theme (themes whose `reward` names that level stay
//! hidden until then). Names and texts are i18n keys in the UI (`camp.<id>.*`).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Goal {
    Win,
    /// A draw is enough.
    Draw,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub id: &'static str,
    /// Roundtable personality id (mod id included).
    pub rival: &'static str,
    pub elo: u32,
    /// Start position (None = the normal start).
    pub fen: Option<&'static str>,
    /// Your team.
    pub color: u8,
    pub goal: Goal,
}

pub const LEVELS: [Level; 6] = [
    Level { id: "first-steps", rival: "roundtable:professor", elo: 700, fen: None, color: 0, goal: Goal::Win },
    Level { id: "fortress", rival: "roundtable:bastion", elo: 900, fen: None, color: 1, goal: Goal::Win },
    Level { id: "rook-ending", rival: "roundtable:sage", elo: 1100, fen: Some("8/8/8/4k3/8/8/8/R3K3 w - - 0 1"), color: 0, goal: Goal::Win },
    Level { id: "gambit", rival: "roundtable:troubadour", elo: 1300, fen: Some("rnbqkbnr/pppp1ppp/8/4p3/4PP2/8/PPPP2PP/RNBQKBNR b KQkq - 0 2"), color: 1, goal: Goal::Win },
    Level { id: "inferno", rival: "roundtable:blaze", elo: 1600, fen: None, color: 0, goal: Goal::Win },
    Level { id: "final", rival: "roundtable:professor", elo: 1900, fen: None, color: 1, goal: Goal::Draw },
];

/// Saved progress (settings key "campaign").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub done: Vec<String>,
}

impl Progress {
    pub fn parse(json: Option<&str>) -> Progress {
        json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default()
    }

    pub fn is_done(&self, id: &str) -> bool {
        self.done.iter().any(|d| d == id)
    }

    /// A level is open when it is the first one or the previous one is done.
    pub fn unlocked(&self, id: &str) -> bool {
        match LEVELS.iter().position(|l| l.id == id) {
            Some(0) => true,
            Some(i) => self.is_done(LEVELS[i - 1].id),
            None => false,
        }
    }

    pub fn complete(&mut self, id: &str) -> bool {
        if self.is_done(id) {
            return false;
        }
        self.done.push(id.to_string());
        true
    }
}

pub fn level(id: &str) -> Option<&'static Level> {
    LEVELS.iter().find(|l| l.id == id)
}

/// Did you meet the level's goal? `winner` = winning team (None = draw).
pub fn succeeded(l: &Level, winner: Option<u8>) -> bool {
    match (l.goal, winner) {
        (_, Some(w)) => w == l.color,
        (Goal::Draw, None) => true,
        (Goal::Win, None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_unlock_in_order_and_goals_are_checked() {
        let mut p = Progress::parse(None);
        assert!(p.unlocked("first-steps") && !p.unlocked("fortress") && !p.unlocked("nope"));
        assert!(p.complete("first-steps"));
        assert!(!p.complete("first-steps"), "once");
        assert!(p.unlocked("fortress") && !p.unlocked("rook-ending"));
        let back = Progress::parse(Some(&serde_json::to_string(&p).unwrap()));
        assert_eq!(back, p);
        let win = level("inferno").unwrap();
        assert!(succeeded(win, Some(0)) && !succeeded(win, Some(1)) && !succeeded(win, None));
        let draw = level("final").unwrap();
        assert!(succeeded(draw, None) && succeeded(draw, Some(1)) && !succeeded(draw, Some(0)));
        // Every special position is legal and the rivals exist in the bundled mod.
        let rules = crate::core::standard_rules();
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let cat = crate::mods::Catalog::load(&[dir]);
        for l in &LEVELS {
            if let Some(f) = l.fen {
                assert!(crate::core::notation::from_fen(&rules, f).is_ok(), "{}", l.id);
            }
            assert!(cat.personalities.iter().any(|p| p.id == l.rival), "{} rival {}", l.id, l.rival);
        }
        // Reward themes exist and name real levels.
        let rewards: Vec<_> = cat.themes.iter().filter_map(|t| t.reward.clone()).collect();
        assert_eq!(rewards.len(), 3);
        assert!(rewards.iter().all(|r| level(r).is_some()));
    }
}
