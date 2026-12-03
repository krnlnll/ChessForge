//! Rivals remember you: each personality bot keeps your record against it (on
//! this computer), the openings you used, your streaks, and greets you with
//! them. A rival you beat three times in a row "studies" and comes back 100 ELO
//! stronger (up to +300); one that beats you three times in a row eases off by
//! 100 (down to -300). Stored in the settings table as JSON ("rivalMemory").
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const KEY: &str = "rivalMemory";
const GRUDGE_STEP: i32 = 100;
const GRUDGE_MAX: i32 = 300;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub games: u32,
    /// Your wins / draws / losses against this rival.
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// +n = you won the last n games, -n = it won the last n.
    pub streak: i32,
    pub last_ts: i64,
    /// "win", "draw" or "loss" (yours).
    pub last_result: String,
    pub last_opening: Option<String>,
    pub openings: HashMap<String, u32>,
    /// ELO added to the rival's level for your next game (studied / eased off).
    pub grudge: i32,
}

pub type Memory = HashMap<String, Record>;

pub fn load(json: Option<String>) -> Memory {
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// After a finished game: `score` is yours (1, 0.5, 0).
pub fn update(rec: &mut Record, score: f64, opening: Option<String>, ts: i64) {
    rec.games += 1;
    rec.last_ts = ts;
    if score >= 1.0 {
        rec.wins += 1;
        rec.streak = rec.streak.max(0) + 1;
        rec.last_result = "win".into();
    } else if score <= 0.0 {
        rec.losses += 1;
        rec.streak = rec.streak.min(0) - 1;
        rec.last_result = "loss".into();
    } else {
        rec.draws += 1;
        rec.streak = 0;
        rec.last_result = "draw".into();
    }
    if rec.streak > 0 && rec.streak % 3 == 0 {
        rec.grudge = (rec.grudge + GRUDGE_STEP).min(GRUDGE_MAX);
    }
    if rec.streak < 0 && rec.streak % 3 == 0 {
        rec.grudge = (rec.grudge - GRUDGE_STEP).max(-GRUDGE_MAX);
    }
    if let Some(o) = opening.filter(|o| !o.is_empty()) {
        *rec.openings.entry(o.clone()).or_default() += 1;
        rec.last_opening = Some(o);
    }
}

/// What the rival says when a new game starts, from your shared history.
pub fn greeting(rec: Option<&Record>, lang: &str) -> String {
    let es = lang == "es";
    let Some(r) = rec.filter(|r| r.games > 0) else {
        return if es { "Primera vez que jugamos. Veamos de qué estás hecho.".into() } else { "First time we play. Let's see what you're made of.".into() };
    };
    let mut parts = Vec::new();
    parts.push(if es {
        format!("Nos vemos otra vez. Vamos {} victorias tuyas, {} mías y {} tablas.", r.wins, r.losses, r.draws)
    } else {
        format!("We meet again. That's {} wins for you, {} for me and {} draws.", r.wins, r.losses, r.draws)
    });
    let last = match (r.last_result.as_str(), es) {
        ("win", true) => "La última vez me ganaste",
        ("win", false) => "Last time you beat me",
        ("loss", true) => "La última vez te gané yo",
        ("loss", false) => "Last time I beat you",
        (_, true) => "La última vez quedamos en tablas",
        (_, false) => "Last time it was a draw",
    };
    parts.push(match &r.last_opening {
        Some(o) => if es { format!("{} (apertura: {}).", last, o) } else { format!("{} (opening: {}).", last, o) },
        None => format!("{}.", last),
    });
    if let Some((fav, n)) = r.openings.iter().max_by_key(|(k, n)| (**n, std::cmp::Reverse((*k).clone()))).filter(|(_, n)| **n >= 2) {
        parts.push(if es { format!("Ya sé que te gusta jugar {} ({} veces).", fav, n) } else { format!("I know you like to play {} ({} times).", fav, n) });
    }
    if r.grudge > 0 {
        parts.push(if es { format!("Estuve estudiando: hoy juego {} ELO más fuerte.", r.grudge) } else { format!("I've been studying: today I play {} ELO stronger.", r.grudge) });
    } else if r.grudge < 0 {
        parts.push(if es { format!("Te voy a dar un respiro: hoy juego {} ELO más suave.", -r.grudge) } else { format!("I'll go easy on you: {} ELO softer today.", -r.grudge) });
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rivals_remember_streaks_openings_and_study() {
        let mut r = Record::default();
        assert!(greeting(None, "en").starts_with("First time"));
        for _ in 0..3 {
            update(&mut r, 1.0, Some("Italian Game".into()), 10);
        }
        assert_eq!((r.games, r.wins, r.streak, r.grudge), (3, 3, 3, 100));
        let g = greeting(Some(&r), "es");
        assert!(g.contains("3 victorias tuyas") && g.contains("Italian Game") && g.contains("100 ELO más fuerte"), "{}", g);
        update(&mut r, 0.5, None, 11);
        assert_eq!((r.streak, r.grudge, r.last_result.as_str()), (0, 100, "draw"));
        for _ in 0..6 {
            update(&mut r, 0.0, Some("Sicilian Defence".into()), 12);
        }
        assert_eq!((r.losses, r.streak, r.grudge), (6, -6, -100));
        assert!(greeting(Some(&r), "en").contains("Last time I beat you (opening: Sicilian Defence)"));
        let mut big = Record::default();
        for _ in 0..30 {
            update(&mut big, 1.0, None, 1);
        }
        assert_eq!(big.grudge, GRUDGE_MAX);
        // Round trip through the stored JSON.
        let mut m = Memory::new();
        m.insert("blaze".into(), r.clone());
        assert_eq!(load(Some(serde_json::to_string(&m).unwrap()))["blaze"], r);
        assert!(load(Some("garbage".into())).is_empty());
    }
}
