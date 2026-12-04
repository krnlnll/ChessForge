//! One-file backup and restore of all local data: the SQLite database (games,
//! book, stats, ratings, puzzles, settings, license hash) and your user mods.
//! The backup is a .zip with `chessforge-backup.json`, `chessforge.db` and `mods/…`.
use crate::data::Db;
use std::io::{Read, Write};
use std::path::Path;

const MANIFEST: &str = "chessforge-backup.json";
const DB_FILE: &str = "chessforge.db";
const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub fn create(db: &Db, user_mods: &Path, out: &Path, version: &str) -> Result<(), String> {
    let tmp = out.with_extension("db.tmp");
    let _ = std::fs::remove_file(&tmp);
    db.backup_to(&tmp)?;
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {}", out.display(), e))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let manifest = serde_json::json!({ "app": "ChessForge", "format": 1, "version": version });
    zip.start_file(MANIFEST, opts).map_err(|e| e.to_string())?;
    zip.write_all(manifest.to_string().as_bytes()).map_err(|e| e.to_string())?;
    zip.start_file(DB_FILE, opts).map_err(|e| e.to_string())?;
    zip.write_all(&std::fs::read(&tmp).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    if user_mods.is_dir() {
        let mut stack = vec![user_mods.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).map_err(|e| e.to_string())? {
                let p = e.map_err(|e| e.to_string())?.path();
                let rel = p.strip_prefix(user_mods).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                if rel.starts_with('.') {
                    continue; // staging folders
                }
                if p.is_dir() {
                    stack.push(p);
                } else {
                    zip.start_file(format!("mods/{}", rel), opts).map_err(|e| e.to_string())?;
                    zip.write_all(&std::fs::read(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Replace all local data with a backup. The archive is checked first (manifest,
/// database present and readable, safe paths, size limit); only then is anything
/// overwritten.
pub fn restore(db: &mut Db, user_mods: &Path, src: &Path) -> Result<(), String> {
    let file = std::fs::File::open(src).map_err(|e| format!("{}: {}", src.display(), e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a valid backup: {}", e))?;
    let mut total = 0u64;
    let mut has_db = false;
    let mut manifest = String::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        total += f.size();
        if total > MAX_BYTES {
            return Err("the backup is too large".into());
        }
        let Some(name) = f.enclosed_name() else { return Err("unsafe path in backup".into()) };
        if name == Path::new(MANIFEST) {
            f.read_to_string(&mut manifest).map_err(|e| e.to_string())?;
        }
        has_db |= name == Path::new(DB_FILE);
    }
    let m: serde_json::Value = serde_json::from_str(&manifest).map_err(|_| "this file is not a ChessForge backup".to_string())?;
    if m.get("app").and_then(|v| v.as_str()) != Some("ChessForge") || !has_db {
        return Err("this file is not a ChessForge backup".into());
    }
    // Extract to a staging folder, check the database opens, then swap in.
    let staging = user_mods.with_file_name(".restore");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.enclosed_name().ok_or("unsafe path in backup")?;
        let dest = staging.join(&name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::new();
        // The size in the zip header can lie: cap what is really read.
        (&mut f).take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("the backup is too large".into());
        }
        std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
    }
    let restored_db = staging.join(DB_FILE);
    if let Err(e) = Db::open(&restored_db).map(|_| ()) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("the backup's database cannot be read: {}", e));
    }
    db.restore_from(&restored_db)?;
    // Mods: replace the user mods folder with the backup's copy.
    if user_mods.is_dir() {
        std::fs::remove_dir_all(user_mods).map_err(|e| e.to_string())?;
    }
    let staged_mods = staging.join("mods");
    if staged_mods.is_dir() {
        std::fs::rename(&staged_mods, user_mods).map_err(|e| e.to_string())?;
    } else {
        std::fs::create_dir_all(user_mods).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::game::Game;
    use crate::data::GameRecord;
    use std::sync::Arc;

    #[test]
    fn backup_wipe_restore_brings_everything_back() {
        let base = std::env::temp_dir().join(format!("cf-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mods = base.join("data").join("mods");
        std::fs::create_dir_all(mods.join("my-mod")).unwrap();
        std::fs::write(mods.join("my-mod").join("mod.json"), r#"{"id":"my-mod","name":"Mine"}"#).unwrap();
        let mut db = Db::open(&base.join("data").join("chessforge.db")).unwrap();
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules);
        for m in ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"] {
            g.play_uci(m).unwrap();
        }
        db.record_game(&GameRecord::from_game(&g, vec!["A".into(), "B".into()], "{}".into(), &[])).unwrap();
        db.set("ui", r#"{"lang":"es"}"#).unwrap();
        let before = (db.stats().total_games, db.stats().book_entries, db.leaderboard().len());
        let file = base.join("backup.zip");
        create(&db, &mods, &file, "0.1.0").unwrap();
        // Wipe everything.
        db.reset_learning().unwrap();
        db.delete("ui").unwrap();
        std::fs::remove_dir_all(&mods).unwrap();
        assert_eq!(db.stats().total_games, 0);
        restore(&mut db, &mods, &file).unwrap();
        assert_eq!((db.stats().total_games, db.stats().book_entries, db.leaderboard().len()), before);
        assert_eq!(db.get("ui").as_deref(), Some(r#"{"lang":"es"}"#));
        assert!(mods.join("my-mod").join("mod.json").is_file());
        // Not a backup: rejected, nothing touched.
        let junk = base.join("junk.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&junk).unwrap());
        z.start_file("hello.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"hi").unwrap();
        z.finish().unwrap();
        assert!(restore(&mut db, &mods, &junk).unwrap_err().contains("not a ChessForge backup"));
        assert_eq!(db.stats().total_games, before.0);
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }
}
