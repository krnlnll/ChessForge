//! Find chess engines ALREADY installed on this computer (Stockfish, Lc0, ...),
//! so the user can add them with one click. Nothing is downloaded or bundled:
//! GPL engines stay separate programs the user installed themself, and only
//! their path is stored. Looks in PATH and a few usual folders, a few levels deep.
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Engine program names (lowercase prefixes) worth offering.
const NAMES: [&str; 9] = ["stockfish", "lc0", "leela", "komodo", "berserk", "ethereal", "dragon", "rubichess", "koivisto"];
/// Folder names worth looking inside.
const HINTS: [&str; 6] = ["stockfish", "lc0", "leela", "chess", "engine", "winget"];
const MAX_DEPTH: usize = 4;
const MAX_FOUND: usize = 30;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub path: String,
    /// A name from the file name ("Stockfish 17"), until the engine reports its own.
    pub name: String,
}

fn is_engine_file(p: &Path) -> Option<String> {
    let file = p.file_name()?.to_str()?.to_lowercase();
    let stem = if cfg!(windows) { file.strip_suffix(".exe")? } else { file.as_str() };
    let hit = NAMES.iter().find(|n| stem.starts_with(*n))?;
    // Skip helpers that ship next to engines (installers, NNUE nets, docs).
    if ["setup", "install", "uninst", ".nnue", ".txt"].iter().any(|b| stem.contains(b)) || !p.is_file() {
        return None;
    }
    let rest = stem[hit.len()..].trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let pretty = format!("{}{}", &hit[..1].to_uppercase(), &hit[1..]);
    Some(if rest.is_empty() { pretty } else { format!("{} {}", pretty, rest.replace(['_', '-'], " ")) })
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Found>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= MAX_FOUND {
            return;
        }
        let p = e.path();
        if p.is_dir() {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if depth < MAX_DEPTH && HINTS.iter().chain(NAMES.iter()).any(|h| name.contains(h)) {
                walk(&p, depth + 1, out);
            }
        } else if let Some(name) = is_engine_file(&p) {
            let path = p.to_string_lossy().to_string();
            if !out.iter().any(|f| f.path == path) {
                out.push(Found { path, name });
            }
        }
    }
}

/// Usual install folders on this system (only those that exist are searched).
pub fn default_roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(d) = std::env::var_os(var) {
            let d = PathBuf::from(d);
            v.push(d.join("Programs"));
            v.push(d.join("Microsoft").join("WinGet").join("Packages"));
            v.push(d);
        }
    }
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let h = PathBuf::from(h);
        for sub in ["Downloads", "Desktop", "Documents", "chess", "engines"] {
            v.push(h.join(sub));
        }
    }
    for d in ["/usr/games", "/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"] {
        v.push(PathBuf::from(d));
    }
    v.retain(|d| d.is_dir());
    v.dedup();
    v
}

/// Engines under `roots` whose paths are not in `known`.
pub fn scan(roots: &[PathBuf], known: &[String]) -> Vec<Found> {
    let mut out = Vec::new();
    for r in roots {
        // PATH folders are searched flat; the others a few levels deep.
        walk(r, if std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|x| &x == r)) { MAX_DEPTH } else { 0 }, &mut out);
    }
    out.retain(|f| !known.iter().any(|k| Path::new(k) == Path::new(&f.path)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_engine_programs_and_skips_the_rest() {
        let root = std::env::temp_dir().join(format!("cf-detect-{}", std::process::id()));
        let deep = root.join("Stockfish").join("stockfish");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(root.join("Photos").join("lc0")).unwrap();
        let exe = if cfg!(windows) { ".exe" } else { "" };
        let sf = deep.join(format!("stockfish-windows-x86-64-avx2{}", exe));
        std::fs::write(&sf, b"x").unwrap();
        std::fs::write(deep.join("nn-1111.nnue"), b"x").unwrap();
        std::fs::write(deep.join(format!("stockfish-setup{}", exe)), b"x").unwrap();
        // Not inside an engine-looking folder chain: not searched.
        std::fs::write(root.join("Photos").join("lc0").join(format!("lc0{}", exe)), b"x").unwrap();
        let found = scan(&[root.clone()], &[]);
        assert_eq!(found.len(), 1, "{:?}", found);
        assert_eq!(found[0].name, "Stockfish windows x86 64 avx2");
        // Already configured engines are not offered again.
        assert!(scan(&[root.clone()], &[sf.to_string_lossy().to_string()]).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
