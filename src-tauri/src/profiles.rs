//! Local profiles: several people on one computer, each with their own games,
//! book, stats, puzzles, rating, training and settings (one database file each).
//! The registry (`profiles.json`) lists them and remembers the active one. The
//! first profile ("main") is the original `chessforge.db`.
//!
//! Portable mode: when a file named `portable.txt` sits next to the program, all
//! data lives in a `ChessForgeData` folder beside it (for a USB stick).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAIN: &str = "main";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub active: String,
    pub list: Vec<Profile>,
}

impl Default for Registry {
    fn default() -> Self {
        Registry { active: MAIN.into(), list: vec![Profile { id: MAIN.into(), name: String::new() }] }
    }
}

impl Registry {
    pub fn load(data: &Path) -> Registry {
        std::fs::read_to_string(data.join("profiles.json")).ok().and_then(|t| serde_json::from_str::<Registry>(&t).ok()).filter(|r| r.list.iter().any(|p| p.id == r.active)).unwrap_or_default()
    }

    pub fn save(&self, data: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(data.join("profiles.json"), json).map_err(|e| e.to_string())
    }

    /// Add a profile; returns its id. Names: 1–24 visible characters, unique.
    pub fn add(&mut self, name: &str) -> Result<String, String> {
        let name: String = name.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
        if name.is_empty() {
            return Err("the profile needs a name".into());
        }
        if self.list.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
            return Err("there is already a profile with that name".into());
        }
        if self.list.len() >= 20 {
            return Err("too many profiles".into());
        }
        let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(16).collect();
        let base = if slug.is_empty() { "profile".to_string() } else { slug };
        let mut id = base.clone();
        let mut n = 2;
        while id == MAIN || self.list.iter().any(|p| p.id == id) {
            id = format!("{}-{}", base, n);
            n += 1;
        }
        self.list.push(Profile { id: id.clone(), name });
        Ok(id)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        if id == MAIN || id == self.active {
            return Err("this profile cannot be deleted (it is the main or the active one)".into());
        }
        let before = self.list.len();
        self.list.retain(|p| p.id != id);
        if self.list.len() == before {
            return Err("unknown profile".into());
        }
        Ok(())
    }
}

/// The database file of a profile.
pub fn db_path(data: &Path, id: &str) -> PathBuf {
    if id == MAIN {
        data.join("chessforge.db")
    } else {
        data.join("profiles").join(format!("{}.db", id))
    }
}

/// Settings copied into a new profile so it starts familiar (and the admin key
/// stays the same, so its one-time notice is not shown again).
pub const INHERITED: [&str; 6] = ["license.salt", "license.hash", "ui", "engines", "tzOffset", "lanEnabled"];

/// Portable mode: data folder beside the program when `portable.txt` is there.
pub fn portable_data(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir.join("portable.txt").is_file().then(|| exe_dir.join("ChessForgeData"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_adds_names_saves_and_protects_main() {
        let dir = std::env::temp_dir().join(format!("cf-prof-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Registry::load(&dir);
        assert_eq!(r, Registry::default());
        let a = r.add("  Ana María ").unwrap();
        assert_eq!(a, "ana-mar-a");
        assert!(r.add("ana maría").is_err(), "names are unique");
        assert!(r.add("\u{7} ").is_err(), "a name is needed");
        let b = r.add("Main").unwrap();
        assert_eq!(b, "main-2", "never collides with the main profile");
        r.active = a.clone();
        r.save(&dir).unwrap();
        assert_eq!(Registry::load(&dir), r);
        assert!(r.remove(MAIN).is_err() && r.remove(&a).is_err(), "main and active are protected");
        r.remove(&b).unwrap();
        assert!(r.remove("nope").is_err());
        assert_eq!(db_path(&dir, MAIN), dir.join("chessforge.db"));
        assert_eq!(db_path(&dir, &a), dir.join("profiles").join("ana-mar-a.db"));
        // A registry pointing at a missing profile falls back to the default.
        std::fs::write(dir.join("profiles.json"), r#"{"active":"ghost","list":[{"id":"main","name":""}]}"#).unwrap();
        assert_eq!(Registry::load(&dir), Registry::default());
        // Portable mode needs the marker file.
        assert_eq!(portable_data(&dir), None);
        std::fs::write(dir.join("portable.txt"), "").unwrap();
        assert_eq!(portable_data(&dir), Some(dir.join("ChessForgeData")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
