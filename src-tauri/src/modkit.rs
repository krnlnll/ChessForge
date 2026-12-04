//! Mod authoring and sharing: preview a piece's moves, validate a board, save
//! editor output as a data mod, and export / import mods as single `.zip` files.
//! Import is a trust boundary: archives are size-limited, paths must stay inside
//! one mod folder, and the mod must load without errors before it is installed.
use crate::core::descriptor::{BoardDesc, PieceDesc};
use crate::core::rules::{Rules, M_CASTLE};
use crate::mods::{sanitize_svg, Catalog};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 500;
const MAX_BYTES: u64 = 20 * 1024 * 1024;

/// One square reachable from the piece (team frame: +y forward, +x right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct Reach {
    pub dx: i32,
    pub dy: i32,
    pub moves: bool,
    pub captures: bool,
}

/// Squares a piece reaches from the centre of an empty 15x15 board (moves) and
/// when every square holds an enemy (captures; riders stop at the first one).
pub fn preview_piece(piece: &PieceDesc, catalog: &[PieceDesc]) -> Result<Vec<Reach>, String> {
    const N: i32 = 15;
    let c = N / 2;
    let king = catalog.iter().find(|p| p.royal && p.id != piece.id).cloned().ok_or("no royal piece available for the preview board")?;
    let mut pieces = vec![piece.clone(), king.clone()];
    pieces[0].royal = piece.royal;
    let row = |cells: &[(i32, &str)]| -> String {
        (0..N).map(|x| cells.iter().find(|(cx, _)| *cx == x).map(|(_, t)| t.to_string()).unwrap_or_else(|| ".".into())).collect::<Vec<_>>().join(" ")
    };
    let mut layout = Vec::new();
    for r in 0..N {
        let y = N - 1 - r;
        let mut cells: Vec<(i32, &str)> = vec![];
        if y == c {
            cells.push((c, "X0"));
        }
        if y == 0 && !piece.royal {
            cells.push((0, "K0"));
        }
        if y == N - 1 {
            cells.push((N - 1, "K1"));
        }
        layout.push(row(&cells));
    }
    let mut legend = std::collections::HashMap::new();
    legend.insert("X".to_string(), piece.id.clone());
    legend.insert("K".to_string(), king.id.clone());
    let board = BoardDesc {
        id: "preview".into(),
        name: "preview".into(),
        description: None,
        width: N as u32,
        height: N as u32,
        hex: false,
        teams: serde_json::from_value(serde_json::json!([{ "name": "A", "color": "#fff", "forward": "north" }, { "name": "B", "color": "#000", "forward": "south" }])).map_err(|e| e.to_string())?,
        layout,
        legend,
        royal_rule: Default::default(),
        promotion_rank: Some(N as u32 - 1),
        promotion_to: vec![],
        fifty_move_rule: true,
        repetition_draw: true,
        piece_values: Default::default(),
        goal_squares: vec![],
        checks_to_win: None,
        atomic: false,
        castling: Default::default(),
        random_back_rank: false,
        drops: false,
        antichess: false,
        no_checks: false,
        goal_race: false,
        fog: false,
        duck: false,
        bughouse: false,
        cards: false,
        rules: vec![],
    };
    let r = Rules::compile(&board, &pieces)?;
    let from = (c * N + c) as usize;
    let targets = |pos: &crate::core::rules::Position| {
        let mut v = Vec::new();
        r.pseudo_moves(pos, &mut v);
        v.into_iter().filter(|m| m.from as usize == from && m.flags & M_CASTLE == 0).map(|m| (m.to as usize, m.is_capture())).collect::<Vec<_>>()
    };
    let mut out: Vec<Reach> = Vec::new();
    let mut add = |to: usize, cap: bool| {
        let (x, y) = r.xy(to);
        let (dx, dy) = (x - c, y - c);
        match out.iter_mut().find(|q| q.dx == dx && q.dy == dy) {
            Some(q) => {
                q.moves |= !cap;
                q.captures |= cap;
            }
            None => out.push(Reach { dx, dy, moves: !cap, captures: cap }),
        }
    };
    for (to, cap) in targets(&r.start) {
        add(to, cap);
    }
    // Fill every other square with an enemy piece (the enemy king's kind) to see captures.
    let mut full = r.start;
    let enemy = full.cells[(N * N - 1) as usize];
    for i in 0..r.n_cells() {
        if i != from && full.cells[i].is_empty() {
            r.set(&mut full, i, enemy);
        }
    }
    for (to, cap) in targets(&full) {
        if cap {
            add(to, true);
        }
    }
    out.sort();
    Ok(out)
}

/// Check a board against the catalog (same validation as loading a mod).
pub fn validate_board(board: &BoardDesc, catalog: &[PieceDesc]) -> Result<(), String> {
    Rules::compile(board, catalog).map(|_| ())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftPiece {
    pub desc: PieceDesc,
    /// Optional SVG markup (sanitized on save).
    #[serde(default)]
    pub svg: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDraft {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub pieces: Vec<DraftPiece>,
    #[serde(default)]
    pub boards: Vec<BoardDesc>,
    /// Themes from the visual theme editor.
    #[serde(default)]
    pub themes: Vec<DraftTheme>,
    /// Piece sets from the piece-set generator (piece id -> SVG).
    #[serde(default)]
    pub piece_sets: Vec<DraftSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftTheme {
    pub id: String,
    pub name: String,
    pub layer: String,
    pub vars: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSet {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub svgs: std::collections::BTreeMap<String, String>,
}

/// A theme value is a plain colour or length: no way to break out of the CSS rule.
fn css_value_ok(v: &str) -> bool {
    v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || " #%.,()-".contains(c)) && !v.to_ascii_lowercase().contains("url")
}

fn theme_ok(t: &DraftTheme) -> bool {
    slug_ok(&t.id)
        && ["background", "buttons", "board"].contains(&t.layer.as_str())
        && t.vars.len() <= 64
        && t.vars.iter().all(|(k, v)| k.starts_with("--") && k.len() <= 40 && k[2..].chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && css_value_ok(v))
}

fn slug_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("{}: {}", path.display(), e))
}

/// Write editor output as a data mod in `dir/<id>` (replacing an earlier save of the same id).
pub fn save_mod(dir: &Path, draft: &ModDraft) -> Result<PathBuf, String> {
    if !slug_ok(&draft.id) || draft.pieces.iter().any(|p| !slug_ok(&p.desc.id)) || draft.boards.iter().any(|b| !slug_ok(&b.id)) || draft.piece_sets.iter().any(|p| !slug_ok(&p.id) || p.svgs.keys().any(|k| !slug_ok(k))) {
        return Err("ids may only use a-z, 0-9 and '-'".into());
    }
    if draft.themes.iter().any(|t| !theme_ok(t)) {
        return Err("a theme has an unknown layer or a value that is not a plain colour".into());
    }
    let root = dir.join(&draft.id);
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(|e| e.to_string())?;
    }
    for sub in ["pieces", "art", "boards", "themes", "piecesets"] {
        std::fs::create_dir_all(root.join(sub)).map_err(|e| e.to_string())?;
    }
    let mut piece_files = vec![];
    for p in &draft.pieces {
        let mut desc = p.desc.clone();
        desc.svg = None;
        if let Some(svg) = &p.svg {
            let art = format!("art/{}.svg", desc.id);
            std::fs::write(root.join(&art), sanitize_svg(svg)).map_err(|e| e.to_string())?;
            desc.art = Some(art);
        }
        let rel = format!("pieces/{}.json", desc.id);
        write_json(&root.join(&rel), &desc)?;
        piece_files.push(rel);
    }
    let mut board_files = vec![];
    for b in &draft.boards {
        let rel = format!("boards/{}.json", b.id);
        write_json(&root.join(&rel), b)?;
        board_files.push(rel);
    }
    let mut theme_files = vec![];
    for t in &draft.themes {
        let rel = format!("themes/{}.json", t.id);
        write_json(&root.join(&rel), t)?;
        theme_files.push(rel);
    }
    let mut set_files = vec![];
    for set in &draft.piece_sets {
        let mut art = serde_json::Map::new();
        for (piece, svg) in &set.svgs {
            let rel = format!("art/{}-{}.svg", set.id, piece);
            std::fs::write(root.join(&rel), sanitize_svg(svg)).map_err(|e| e.to_string())?;
            art.insert(piece.clone(), rel.into());
        }
        let rel = format!("piecesets/{}.json", set.id);
        write_json(&root.join(&rel), &serde_json::json!({ "id": set.id, "name": set.name, "description": set.description, "art": art }))?;
        set_files.push(rel);
    }
    let manifest = serde_json::json!({
        "id": draft.id, "name": draft.name, "version": "1.0.0", "author": draft.author, "description": draft.description,
        "pieces": piece_files, "boards": board_files, "themes": theme_files, "pieceSets": set_files,
    });
    write_json(&root.join("mod.json"), &manifest)?;
    Ok(root)
}

/// Zip a mod folder (entries are prefixed with the folder name).
pub fn export_zip(mod_dir: &Path, out: &Path) -> Result<(), String> {
    let name = mod_dir.file_name().and_then(|n| n.to_str()).ok_or("bad mod folder")?.to_string();
    let file = std::fs::File::create(out).map_err(|e| format!("{}: {}", out.display(), e))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut stack = vec![mod_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| e.to_string())? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let rel = p.strip_prefix(mod_dir).map_err(|e| e.to_string())?;
            let entry = format!("{}/{}", name, rel.to_string_lossy().replace('\\', "/"));
            zip.start_file(entry, opts).map_err(|e| e.to_string())?;
            let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
            zip.write_all(&bytes).map_err(|e| e.to_string())?;
        }
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Install a zipped mod into `user_mods`. The archive must contain exactly one
/// mod folder (or a mod.json at its root), stay within size limits, and load
/// without errors. Returns the installed folder.
pub fn import_zip(zip_path: &Path, user_mods: &Path, catalog_dirs: &[PathBuf], overwrite: bool) -> Result<PathBuf, String> {
    let file = std::fs::File::open(zip_path).map_err(|e| format!("{}: {}", zip_path.display(), e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a valid .zip: {}", e))?;
    if zip.len() > MAX_ENTRIES {
        return Err("the archive has too many files".into());
    }
    let mut total = 0u64;
    let mut names: Vec<PathBuf> = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        total += f.size();
        if total > MAX_BYTES {
            return Err("the archive is too large".into());
        }
        let Some(p) = f.enclosed_name() else { return Err(format!("unsafe path in archive: {}", f.name().map(|n| n.to_string()).unwrap_or_default())) };
        if !f.is_dir() {
            names.push(p);
        }
    }
    // One top folder holding mod.json, or mod.json at the root.
    let tops: std::collections::BTreeSet<String> = names.iter().filter_map(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let flat = names.iter().any(|p| p == Path::new("mod.json"));
    let prefix: Option<String> = if flat {
        None
    } else if tops.len() == 1 && names.iter().any(|p| p.ends_with("mod.json") && p.components().count() == 2) {
        tops.into_iter().next()
    } else {
        return Err("the archive must contain one mod folder with a mod.json".into());
    };
    let staging = user_mods.join(".import");
    let _ = std::fs::remove_dir_all(&staging);
    let folder = staging.join("mod");
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let p = f.enclosed_name().ok_or("unsafe path")?;
        let rel = match &prefix {
            Some(top) => p.strip_prefix(top).map_err(|e| e.to_string())?.to_path_buf(),
            None => p,
        };
        let dest = folder.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::new();
        // The size in the zip header can lie: cap what is really read.
        (&mut f).take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("the mod is too large".into());
        }
        std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
    }
    // Validate against the installed catalog (pieces from other mods may be used).
    let mut dirs = catalog_dirs.to_vec();
    dirs.push(staging.clone());
    let cat = Catalog::load(&dirs);
    let info = cat.mods.iter().find(|m| Path::new(&m.path) == folder).cloned().ok_or("mod.json could not be read")?;
    let fail = |msg: String| {
        let _ = std::fs::remove_dir_all(&staging);
        Err(msg)
    };
    if !info.errors.is_empty() {
        return fail(format!("the mod has errors: {}", info.errors.join("; ")));
    }
    if !slug_ok(&info.id) {
        return fail("the mod id may only use a-z, 0-9 and '-'".into());
    }
    let target = user_mods.join(&info.id);
    if target.exists() {
        if !overwrite {
            return fail(format!("a mod with id '{}' is already installed", info.id));
        }
        std::fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&folder, &target).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&staging);
    Ok(target)
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn theme_values_cannot_inject_css() {
        let t = |k: &str, v: &str| DraftTheme { id: "x".into(), name: "x".into(), layer: "board".into(), vars: [(k.to_string(), v.to_string())].into_iter().collect() };
        assert!(theme_ok(&t("--sq-light", "#eeeed2")));
        assert!(theme_ok(&t("--accent", "rgb(10, 20, 30)")));
        assert!(!theme_ok(&t("--sq-light", "red; } body { display: none")));
        assert!(!theme_ok(&t("--sq-light", "url(http://x)")));
        assert!(!theme_ok(&t("color", "red")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (Catalog, PathBuf) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        (Catalog::load(std::slice::from_ref(&dir)), dir)
    }

    #[test]
    fn preview_matches_known_pieces() {
        let (c, _) = repo();
        let p = |id: &str| c.pieces.iter().find(|p| p.id == id).unwrap().clone();
        let knight = preview_piece(&p("knight"), &c.pieces).unwrap();
        assert_eq!(knight.len(), 8);
        assert!(knight.iter().all(|r| r.moves && r.captures && r.dx.abs() + r.dy.abs() == 3));
        let pawn = preview_piece(&p("pawn"), &c.pieces).unwrap();
        assert!(pawn.contains(&Reach { dx: 0, dy: 1, moves: true, captures: false }));
        assert!(pawn.contains(&Reach { dx: 1, dy: 1, moves: false, captures: true }));
        let rook = preview_piece(&p("rook"), &c.pieces).unwrap();
        assert_eq!(rook.iter().filter(|r| r.moves).count(), 28, "7 squares in 4 directions");
        assert_eq!(rook.iter().filter(|r| r.captures).count(), 4, "riders capture the first piece only");
    }

    #[test]
    fn editor_output_round_trips_with_hand_written_json() {
        let (c, _) = repo();
        let alien = c.pieces.iter().find(|p| p.id == "alien").unwrap().clone();
        let before = preview_piece(&alien, &c.pieces).unwrap();
        // What the visual editor emits: explicit offsets, no symmetry.
        let leaps: Vec<[i32; 2]> = before.iter().filter(|r| r.moves && r.captures).map(|r| [r.dx, r.dy]).collect();
        let mut emitted: PieceDesc = serde_json::from_value(serde_json::json!({
            "id": "alien", "name": "Alien", "symbol": "A", "value": alien.value,
            "moves": [{ "kind": "leaper", "offsets": leaps, "mode": "both", "jumps": true }]
        }))
        .unwrap();
        emitted.on_capture = alien.on_capture;
        assert_eq!(preview_piece(&emitted, &c.pieces).unwrap(), before);
        // And it serializes back to JSON that parses again.
        let text = serde_json::to_string(&emitted).unwrap();
        let back: PieceDesc = serde_json::from_str(&text).unwrap();
        assert_eq!(preview_piece(&back, &c.pieces).unwrap(), before);
    }

    #[test]
    fn save_export_import_into_a_fresh_profile() {
        let (c, repo_dir) = repo();
        let base = std::env::temp_dir().join(format!("cf-modkit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (mine, fresh) = (base.join("profile-a"), base.join("profile-b"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(&fresh).unwrap();
        let piece: PieceDesc = serde_json::from_value(serde_json::json!({
            "id": "camel", "name": "Camel", "symbol": "C", "value": 250,
            "moves": [{ "kind": "leaper", "offsets": [[1, 3]], "symmetry": "all" }]
        }))
        .unwrap();
        let mut board = c.board("standard").unwrap().clone();
        board.id = "camel-chess".into();
        board.name = "Camel chess".into();
        board.layout[7] = "R0 C0 B0 Q0 K0 B0 C0 R0".into();
        board.layout[0] = "R1 C1 B1 Q1 K1 B1 C1 R1".into();
        let mut all = c.pieces.clone();
        all.push(piece.clone());
        validate_board(&board, &all).unwrap();
        let draft = ModDraft { id: "camels".into(), name: "Camels".into(), author: "me".into(), description: String::new(), themes: vec![], piece_sets: vec![], pieces: vec![DraftPiece { desc: piece, svg: Some("<svg viewBox=\"0 0 100 100\"><script>x()</script><circle cx=\"50\" cy=\"50\" r=\"30\"/></svg>".into()) }], boards: vec![board] };
        let dir = save_mod(&mine, &draft).unwrap();
        assert!(!std::fs::read_to_string(dir.join("art/camel.svg")).unwrap().contains("script"));
        let zip_path = base.join("camels.zip");
        export_zip(&dir, &zip_path).unwrap();
        let installed = import_zip(&zip_path, &fresh, std::slice::from_ref(&repo_dir), false).unwrap();
        let cat = Catalog::load(&[repo_dir.clone(), fresh.clone()]);
        let m = cat.mods.iter().find(|m| m.id == "camels").unwrap();
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        assert!(cat.board("camel-chess").is_some() && cat.pieces.iter().any(|p| p.id == "camel" && p.svg.is_some()));
        assert!(installed.ends_with("camels"));
        assert!(import_zip(&zip_path, &fresh, std::slice::from_ref(&repo_dir), false).unwrap_err().contains("already installed"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn import_rejects_unsafe_or_broken_archives() {
        let (_, repo_dir) = repo();
        let base = std::env::temp_dir().join(format!("cf-modkit-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let write = |name: &str, files: &[(&str, &str)]| {
            let p = base.join(name);
            let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
            for (n, body) in files {
                z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
            z.finish().unwrap();
            p
        };
        let slip = write("slip.zip", &[("../evil/mod.json", "{}")]);
        assert!(import_zip(&slip, &base, std::slice::from_ref(&repo_dir), false).is_err());
        let broken = write("broken.zip", &[("x/mod.json", r#"{"id":"x","name":"X","boards":["boards/b.json"]}"#), ("x/boards/b.json", "{ not json")]);
        let err = import_zip(&broken, &base, std::slice::from_ref(&repo_dir), false).unwrap_err();
        assert!(err.contains("errors"), "{err}");
        assert!(!base.join("x").exists() && !base.join(".import").exists(), "nothing installed");
        let _ = std::fs::remove_dir_all(base);
    }
}
