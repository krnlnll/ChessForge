//! The user's opening book, stored per profile in the settings table. The
//! default lines and the matching logic live in the shared core.
pub use chessforge_core::book::*;
use std::sync::Arc;

const KEY: &str = "openingBook";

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
        if l.name.trim().is_empty() || l.name.len() > 120 || l.eco.len() > 8 || l.moves.len() > 2000 {
            return Err("each book line needs a name (and a short ECO code)".into());
        }
        replay(&rules, l).map_err(|e| format!("book line {}: {}", l.name, e))?;
    }
    db.set(KEY, &serde_json::to_string(&lines).map_err(|e| e.to_string())?)?;
    Ok(lines)
}

pub fn reset(db: &crate::data::Db) -> Result<Vec<BookLine>, String> {
    db.set(KEY, &serde_json::to_string(&defaults()).map_err(|e| e.to_string())?)?;
    Ok(defaults())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_lines_are_validated_stored_and_reset() {
        let db = crate::data::Db::open(&std::env::temp_dir().join(format!("cf-book-{}.db", std::process::id()))).unwrap();
        let bad = BookLine { eco: "Z00".into(), name: "Nonsense".into(), moves: "1. e4 e5 2. Ke3".into() };
        assert!(save(&db, vec![bad]).unwrap_err().starts_with("book line Nonsense: "));
        let mine = BookLine { eco: "C20".into(), name: "My line".into(), moves: "1. e4 e5 2. Qh5".into() };
        assert_eq!(save(&db, vec![mine.clone()]).unwrap(), vec![mine]);
        assert_eq!(load(&db).len(), 1);
        assert_eq!(reset(&db).unwrap().len(), 20);
    }
}
