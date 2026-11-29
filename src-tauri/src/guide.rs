//! The developer and modding guide (docs/DEVELOPER-GUIDE.md), bundled into the
//! program: readable in Settings and saved as one Markdown file. A test keeps it
//! in step with the real schemas (every JSON key must be documented).
use tauri::State;

pub const GUIDE: &str = include_str!("../../docs/DEVELOPER-GUIDE.md");

#[tauri::command]
pub fn developer_guide() -> &'static str {
    GUIDE
}

/// Save the guide to `path` (a `.md` file the user picked).
#[tauri::command]
pub fn developer_guide_save(_state: State<'_, crate::app::AppState>, path: String) -> Result<(), String> {
    if !path.to_ascii_lowercase().ends_with(".md") {
        return Err("the guide is saved as a .md file".into());
    }
    std::fs::write(&path, GUIDE).map_err(|e| format!("could not save the guide: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn keys(v: &Value, out: &mut Vec<String>) {
        if let Value::Object(m) = v {
            out.extend(m.keys().cloned());
        }
    }

    /// Every key of the mod schemas appears in the guide, so a new field cannot
    /// ship undocumented.
    #[test]
    fn the_guide_documents_every_schema_key() {
        let mut all = Vec::new();
        let (pieces, board) = crate::core::standard_pack();
        for p in &pieces {
            let v = serde_json::to_value(p).unwrap();
            keys(&v, &mut all);
            for pat in v["moves"].as_array().unwrap() {
                keys(pat, &mut all);
            }
        }
        let b = serde_json::to_value(&board).unwrap();
        keys(&b, &mut all);
        keys(&b["teams"][0], &mut all);
        let mut spec = crate::app::default_engine();
        spec.persona = Some("x".into());
        spec.tier = Some("club".into());
        spec.description = Some("d".into());
        keys(&serde_json::to_value(&spec).unwrap(), &mut all);
        let theme: crate::mods::ThemeDesc = serde_json::from_value(serde_json::json!({ "id": "t", "name": "t", "layer": "board", "vars": {} })).unwrap();
        keys(&serde_json::to_value(&theme).unwrap(), &mut all);
        keys(&serde_json::to_value(crate::book::defaults()[0].clone()).unwrap(), &mut all);
        // Deserialize-only files: mod.json and personalities.
        all.extend(["id", "name", "version", "author", "description", "pieces", "boards", "engines", "themes", "pieceSets", "personalities"].map(String::from));
        all.extend(["style", "elo", "avatar", "phrases"].map(String::from));
        all.extend(crate::roundtable::KINDS.map(String::from));
        all.sort();
        all.dedup();
        let missing: Vec<_> = all.iter().filter(|k| !GUIDE.contains(&format!("`{k}`")) && !GUIDE.contains(&format!("\"{k}\""))).collect();
        assert!(missing.is_empty(), "undocumented keys: {missing:?}");
        assert!(all.len() > 60, "{} keys checked", all.len());
    }
}
