//! Runtime mod loader. A mod is a folder with `mod.json` listing data files:
//! pieces, boards, engine presets, themes and piece-art sets. Data mods need NO code. A broken
//! mod is reported (not fatal) and skipped.
use crate::core::descriptor::{BoardDesc, PieceDesc};
use crate::core::rules::Rules;
use crate::engines::EngineSpec;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    pieces: Vec<String>,
    #[serde(default)]
    boards: Vec<String>,
    #[serde(default)]
    engines: Vec<String>,
    #[serde(default)]
    themes: Vec<String>,
    /// Roundtable / banter personalities (see roundtable.rs).
    #[serde(default)]
    personalities: Vec<String>,
    #[serde(default)]
    piece_sets: Vec<String>,
    /// Engine Lab configurations (search switches, margins, opening plan).
    #[serde(default)]
    lab_profiles: Vec<String>,
}

/// A piece-art set file: piece id -> SVG path inside the mod. Art only; it never
/// changes rules. Pieces it does not list fall back to the default art.
#[derive(Debug, Clone, Deserialize)]
struct PieceSetFile {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    art: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceSetDesc {
    pub id: String,
    pub name: String,
    pub description: String,
    /// piece id -> sanitized SVG markup
    pub svgs: HashMap<String, String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDesc {
    pub id: String,
    pub name: String,
    /// "background" | "buttons" | "board"
    pub layer: String,
    pub vars: HashMap<String, String>,
    #[serde(default)]
    pub source: String,
    /// Campaign reward: hidden until this campaign level is won.
    #[serde(default)]
    pub reward: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub path: String,
    pub content: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub pieces: Vec<PieceDesc>,
    /// (board, source mod id)
    pub boards: Vec<(BoardDesc, String)>,
    pub engines: Vec<EngineSpec>,
    pub themes: Vec<ThemeDesc>,
    pub piece_sets: Vec<PieceSetDesc>,
    pub personalities: Vec<crate::roundtable::Persona>,
    pub lab_profiles: Vec<crate::labx::LabProfile>,
    pub mods: Vec<ModInfo>,
}

/// Strip anything executable from mod SVG (trust boundary: mods are third-party
/// files). The page CSP also blocks inline scripts; this is defence in depth.
pub fn sanitize_svg(svg: &str) -> String {
    static RE: OnceLock<[Regex; 8]> = OnceLock::new();
    let re = RE.get_or_init(|| {
        [
            // Elements that run code or pull in other documents and styles.
            Regex::new(r"(?is)<\s*(?:script|foreignObject|iframe|object|embed|style)\b.*?(?:</\s*(?:script|foreignObject|iframe|object|embed|style)\s*>|/>)").expect("re"),
            // Event handlers, quoted or not.
            Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)"#).expect("re"),
            // Links that leave the drawing (only "#id" references stay), quoted or not, so
            // javascript:, data:, http(s): and entity-encoded tricks all go.
            Regex::new(r##"(?i)\s+(?:xlink:)?(?:href|src)\s*=\s*(?:"\s*[^"#][^"]*"|'\s*[^'#][^']*'|[^\s"'#>][^\s>]*)"##).expect("re"),
            // Any attribute (style, fill, ...) with url(...) that is not "#id": no network fetches.
            Regex::new(r##"(?i)\s+[a-z:-]+\s*=\s*(?:"[^"]*url\(\s*'?\s*[^'#\s)][^"]*"|'[^']*url\(\s*"?\s*[^"#\s)][^']*')"##).expect("re"),
            // Animations that rewrite links.
            Regex::new(r#"(?is)<\s*(?:set|animate)\b[^>]*attributeName\s*=\s*["']?\s*(?:xlink:)?href[^>]*>"#).expect("re"),
            Regex::new(r"(?is)<\?xml.*?\?>|<!DOCTYPE.*?>").expect("re"),
            // Unclosed leftovers of dangerous tags.
            Regex::new(r"(?i)</?\s*(?:script|foreignObject|iframe|object|embed|style)\b[^>]*>").expect("re"),
            // HTML comments can hide markup from the rules above.
            Regex::new(r"(?s)<!--.*?-->").expect("re"),
        ]
    });
    let mut s = svg.to_string();
    // Twice: a removal could join pieces into a new match.
    for _ in 0..2 {
        for r in re.iter() {
            s = r.replace_all(&s, "").to_string();
        }
    }
    s
}

fn read_json<T: serde::de::DeserializeOwned>(dir: &Path, rel: &str) -> Result<T, String> {
    let p = dir.join(rel);
    // Mod files must stay inside the mod folder.
    if rel.contains("..") || Path::new(rel).is_absolute() {
        return Err(format!("{}: path escapes the mod folder", rel));
    }
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {}", rel, e))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {}", rel, e))
}

impl Catalog {
    pub fn with_standard() -> Catalog {
        let (pieces, board) = crate::core::standard_pack();
        Catalog { pieces, boards: vec![(board, "core".into())], ..Default::default() }
    }

    /// Load every `<dir>/<mod>/mod.json` under each directory (later dirs may add more).
    pub fn load(dirs: &[PathBuf]) -> Catalog {
        let mut cat = Catalog::with_standard();
        let mut seen_mods: Vec<String> = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            let mut folders: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("mod.json").is_file()).collect();
            folders.sort();
            for f in folders {
                cat.load_mod(&f, &mut seen_mods);
            }
        }
        cat
    }

    fn load_mod(&mut self, dir: &Path, seen: &mut Vec<String>) {
        let m: Manifest = match read_json(dir, "mod.json") {
            Ok(m) => m,
            Err(e) => {
                self.mods.push(ModInfo { id: dir.display().to_string(), name: "(unreadable mod)".into(), version: String::new(), author: String::new(), description: String::new(), path: dir.display().to_string(), content: vec![], errors: vec![e] });
                return;
            }
        };
        let mut info = ModInfo { id: m.id.clone(), name: m.name.clone(), version: m.version.clone(), author: m.author.clone(), description: m.description.clone(), path: dir.display().to_string(), content: vec![], errors: vec![] };
        if seen.contains(&m.id) {
            info.errors.push(format!("duplicate mod id '{}' (already loaded); skipped", m.id));
            self.mods.push(info);
            return;
        }
        seen.push(m.id.clone());
        for rel in &m.pieces {
            match read_json::<PieceDesc>(dir, rel) {
                Ok(mut p) => {
                    if self.pieces.iter().any(|x| x.id == p.id) {
                        info.errors.push(format!("piece '{}' already exists; skipped", p.id));
                        continue;
                    }
                    if let Some(art) = &p.art {
                        if art.contains("..") || Path::new(art).is_absolute() || art.contains(':') {
                            info.errors.push(format!("piece '{}': art path escapes mod folder", p.id));
                        } else {
                            match std::fs::read_to_string(dir.join(art)) {
                                Ok(svg) => p.svg = Some(sanitize_svg(&svg)),
                                Err(e) => info.errors.push(format!("piece '{}': art {}: {}", p.id, art, e)),
                            }
                        }
                    } else if let Some(svg) = &p.svg {
                        p.svg = Some(sanitize_svg(svg));
                    }
                    info.content.push(format!("piece: {}", p.name));
                    self.pieces.push(p);
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.boards {
            match read_json::<BoardDesc>(dir, rel) {
                Ok(b) => {
                    if self.boards.iter().any(|(x, _)| x.id == b.id) {
                        info.errors.push(format!("board '{}' already exists; skipped", b.id));
                        continue;
                    }
                    // Validate now so a broken board never reaches a game.
                    match Rules::compile(&b, &self.pieces) {
                        Ok(_) => {
                            info.content.push(format!("board: {}", b.name));
                            self.boards.push((b, m.id.clone()));
                        }
                        Err(e) => info.errors.push(e),
                    }
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.engines {
            match read_json::<EngineSpec>(dir, rel) {
                Ok(mut e) => {
                    e.id = format!("{}:{}", m.id, e.id);
                    info.content.push(format!("engine preset: {}", e.name));
                    self.engines.push(e);
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.themes {
            match read_json::<ThemeDesc>(dir, rel) {
                Ok(mut t) => {
                    if !["background", "buttons", "board"].contains(&t.layer.as_str()) {
                        info.errors.push(format!("theme '{}': layer must be background, buttons or board", t.id));
                        continue;
                    }
                    // Only CSS custom properties, and no url() to outside resources.
                    t.vars.retain(|k, v| k.starts_with("--") && !v.to_ascii_lowercase().contains("url(") && !v.contains(';'));
                    t.source = m.id.clone();
                    info.content.push(format!("theme: {}", t.name));
                    self.themes.push(t);
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.lab_profiles {
            match read_json::<crate::labx::LabProfile>(dir, rel) {
                Ok(mut p) => {
                    p.id = format!("{}:{}", m.id, p.id);
                    p.source = m.id.clone();
                    p.name = p.name.chars().take(40).collect();
                    p.features = p.features.sanitized();
                    info.content.push(format!("engine configuration: {}", p.name));
                    self.lab_profiles.push(p);
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.piece_sets {
            match read_json::<PieceSetFile>(dir, rel) {
                Ok(f) => {
                    let mut svgs = HashMap::new();
                    for (piece, art) in &f.art {
                        if art.contains("..") || Path::new(art).is_absolute() || art.contains(':') {
                            info.errors.push(format!("piece set '{}': art path escapes mod folder", f.id));
                            continue;
                        }
                        match std::fs::read_to_string(dir.join(art)) {
                            Ok(svg) => {
                                svgs.insert(piece.clone(), sanitize_svg(&svg));
                            }
                            Err(e) => info.errors.push(format!("piece set '{}': art {}: {}", f.id, art, e)),
                        }
                    }
                    info.content.push(format!("piece set: {}", f.name));
                    self.piece_sets.push(PieceSetDesc { id: format!("{}:{}", m.id, f.id), name: f.name, description: f.description, svgs, source: m.id.clone() });
                }
                Err(e) => info.errors.push(e),
            }
        }
        for rel in &m.personalities {
            match read_json::<crate::roundtable::PersonaFile>(dir, rel).and_then(|f| crate::roundtable::validate(&f).map(|_| f)) {
                Ok(f) => {
                    if f.avatar.contains("..") || Path::new(&f.avatar).is_absolute() || f.avatar.contains(':') {
                        info.errors.push(format!("personality '{}': avatar path escapes mod folder", f.id));
                        continue;
                    }
                    let avatar = match std::fs::read_to_string(dir.join(&f.avatar)) {
                        Ok(svg) => sanitize_svg(&svg),
                        Err(e) => {
                            info.errors.push(format!("personality '{}': avatar {}: {}", f.id, f.avatar, e));
                            continue;
                        }
                    };
                    let id = format!("{}:{}", m.id, f.id);
                    info.content.push(format!("personality: {}", f.name.get("en").cloned().unwrap_or_default()));
                    self.personalities.push(crate::roundtable::Persona { id, name: f.name, style: f.style, elo: f.elo, avatar, source: m.id.clone(), phrases: f.phrases });
                }
                Err(e) => info.errors.push(e),
            }
        }
        self.mods.push(info);
    }

    pub fn board(&self, id: &str) -> Option<&BoardDesc> {
        self.boards.iter().map(|(b, _)| b).find(|b| b.id == id)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::game::{Game, Outcome};
    use std::sync::Arc;

    pub(crate) fn repo_mods() -> Catalog {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        Catalog::load(&[dir])
    }

    fn variant(id: &str) -> Arc<Rules> {
        let c = repo_mods();
        Arc::new(Rules::compile(c.board(id).unwrap_or_else(|| panic!("{}", id)), &c.pieces).unwrap())
    }

    fn sq(r: &Rules, s: &str) -> usize {
        r.parse_sq(s).unwrap()
    }

    #[test]
    fn antichess_forces_captures_and_losing_everything_wins() {
        let r = variant("antichess");
        let mut g = Game::new(r.clone());
        for m in ["e2e3", "b7b5"] {
            g.play_uci(m).unwrap();
        }
        // Bxb5 is available, so every legal move must be a capture.
        let legal = g.legal();
        assert!(!legal.is_empty() && legal.iter().all(|m| m.is_capture()), "{:?}", legal.iter().map(|&m| r.uci(m)).collect::<Vec<_>>());
        // The king is an ordinary piece: no check, it can be captured.
        assert!(!r.in_check(g.current(), 0) && r.royal_team.iter().all(|x| !x));
        // A side with no pieces wins; a side with no move wins.
        let mut pos = r.start;
        for c in 0..r.n_cells() {
            r.set(&mut pos, c, crate::core::rules::Piece::EMPTY);
        }
        let k = r.kind_by_id("commoner").unwrap();
        r.set(&mut pos, sq(&r, "h8"), crate::core::rules::Piece { kind: k + 1, team: 1, flags: 0 });
        assert_eq!(Game::from_position(r.clone(), pos).outcome(), Outcome::Win { team: 0, reason: "lost all pieces".into() });
        let pawn = r.kind_by_id("pawn").unwrap();
        r.set(&mut pos, sq(&r, "a2"), crate::core::rules::Piece { kind: pawn + 1, team: 0, flags: 1 });
        r.set(&mut pos, sq(&r, "a3"), crate::core::rules::Piece { kind: pawn + 1, team: 1, flags: 1 });
        // White to move, its pawn is blocked: no move left, so White wins.
        assert_eq!(Game::from_position(r.clone(), pos).outcome(), Outcome::Win { team: 0, reason: "no moves left".into() });
        // The engine plays it (and must capture when it can).
        let mut host = crate::engines::EngineHost::default();
        let spec: crate::engines::EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "i", "backend": { "type": "internal" }, "moveTimeMs": 100 })).unwrap();
        let input = crate::engines::SearchInput { rules: r.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: vec![] };
        let d = host.think(&spec, &input, false, None).unwrap();
        assert!(legal.iter().any(|&m| r.uci(m) == d.uci), "engine must capture: {}", d.uci);
    }

    #[test]
    fn duck_chess_two_part_turns_blocking_king_capture_and_pgn() {
        let r = variant("duck");
        assert!(r.board.humans_only());
        let mut g = Game::new(r.clone());
        g.play_uci("e2e4").unwrap();
        // Same side must now place the duck; only duck placements are legal.
        assert_eq!(g.current().side, 0);
        assert!(g.legal().iter().all(|m| m.flags & crate::core::rules::M_DUCK != 0));
        assert_eq!(g.legal().len(), 64 - 32);
        g.play_uci("@a3").unwrap();
        assert_eq!(g.current().side, 1);
        for m in ["f7f5", "@a4", "d1h5"] {
            g.play_uci(m).unwrap();
        }
        // The duck must move: a5 is fine, a4 (where it is) is not.
        assert!(g.play_uci("@a4").is_err());
        let mut blocked = g.clone();
        blocked.play_uci("@a5").unwrap();
        blocked.play_uci("a7a6").unwrap();
        blocked.play_uci("@g6").unwrap(); // Black blocks h5-e8 with the duck
        assert!(blocked.play_uci("h5e8").is_err(), "the duck blocks the queen");
        assert!(blocked.play_uci("g1g6").is_err());
        // Without the block the queen takes the king: game over, no duck placement.
        for m in ["@a5", "a7a6", "@b4", "h5e8"] {
            g.play_uci(m).unwrap();
        }
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "last team standing".into() });
        let pgn = g.pgn(&[]);
        assert!(pgn.contains("1. e4 @a3 f5 @a4 2. Qh5 @a5 a6 @b4 3. Qxe8#"), "{pgn}");
        let back = crate::core::pgn::replay(r.clone(), &crate::core::pgn::parse_pgn(&pgn)[0]).unwrap();
        assert_eq!(back.current().hash, g.current().hash);
        assert_eq!(back.current().duck, g.current().duck);
        // Repetition hashing sees the duck square.
        let mut a = Game::new(r.clone());
        let mut b = Game::new(r.clone());
        a.play_uci("e2e4").unwrap();
        b.play_uci("e2e4").unwrap();
        a.play_uci("@a3").unwrap();
        b.play_uci("@h3").unwrap();
        assert_ne!(a.current().hash, b.current().hash);
    }

    #[test]
    fn racing_kings_forbid_checks_and_race_to_the_eighth_rank() {
        let r = variant("racing-kings");
        let g = Game::new(r.clone());
        assert!(!g.legal().is_empty());
        for &m in &g.legal() {
            let mut child = *g.current();
            r.apply(&mut child, m, None);
            assert!(!r.in_check(&child, 1), "{} gives check", r.uci(m));
        }
        // Kings only: White on the 8th first, Black one step away = not over yet; Black arrives = draw.
        let kk = r.kind_by_id("racing-king").unwrap();
        let mut pos = r.start;
        for c in 0..r.n_cells() {
            r.set(&mut pos, c, crate::core::rules::Piece::EMPTY);
        }
        r.set(&mut pos, sq(&r, "h8"), crate::core::rules::Piece { kind: kk + 1, team: 0, flags: 1 });
        r.set(&mut pos, sq(&r, "a7"), crate::core::rules::Piece { kind: kk + 1, team: 1, flags: 1 });
        pos.side = 1;
        let mut g = Game::from_position(r.clone(), pos);
        assert_eq!(g.outcome(), Outcome::Ongoing, "Black may still reach the goal");
        g.play_uci("a7a8").unwrap();
        assert_eq!(g.outcome(), Outcome::Draw { reason: "both kings reached the goal".into() });
        // Too far away: White wins at once.
        let mut pos2 = pos;
        r.set(&mut pos2, sq(&r, "a7"), crate::core::rules::Piece::EMPTY);
        r.set(&mut pos2, sq(&r, "a5"), crate::core::rules::Piece { kind: kk + 1, team: 1, flags: 1 });
        assert_eq!(Game::from_position(r.clone(), pos2).outcome(), Outcome::Win { team: 0, reason: "king of the hill".into() });
    }

    #[test]
    fn horde_pawns_double_step_from_the_first_rank_and_die_out() {
        let r = variant("horde");
        assert_eq!(r.royal_team, vec![false, true]);
        let g = Game::new(r.clone());
        let ucis: Vec<String> = g.legal().iter().map(|&m| r.uci(m)).collect();
        assert!(ucis.contains(&"a4a5".to_string()) && ucis.len() == 8, "only the front pawns can move at first: {:?}", ucis);
        // Black wins by capturing the last white piece.
        let hp = r.kind_by_id("horde-pawn").unwrap();
        let rook = r.kind_by_id("rook").unwrap();
        let king = r.kind_by_id("king").unwrap();
        let mut pos = r.start;
        for c in 0..r.n_cells() {
            r.set(&mut pos, c, crate::core::rules::Piece::EMPTY);
        }
        r.set(&mut pos, sq(&r, "a1"), crate::core::rules::Piece { kind: hp + 1, team: 0, flags: 0 });
        r.set(&mut pos, sq(&r, "a8"), crate::core::rules::Piece { kind: rook + 1, team: 1, flags: 1 });
        r.set(&mut pos, sq(&r, "e8"), crate::core::rules::Piece { kind: king + 1, team: 1, flags: 1 });
        pos.side = 0;
        let mut g = Game::from_position(r.clone(), pos);
        let first: Vec<String> = g.legal().iter().map(|&m| r.uci(m)).collect();
        assert!(first.contains(&"a1a3".to_string()), "first-rank double step: {:?}", first);
        g.play_uci("a1a2").unwrap();
        g.play_uci("a8a2").unwrap();
        assert!(matches!(g.outcome(), Outcome::Win { team: 1, .. }), "{:?}", g.outcome());
    }

    #[test]
    fn fog_shows_only_your_pieces_and_their_moves() {
        let r = variant("fog-of-war");
        let g = Game::new(r.clone());
        let seen = r.visible(g.current(), 0);
        assert!(seen[sq(&r, "e2")] && seen[sq(&r, "e4")] && seen[sq(&r, "f3")], "own pieces and their moves");
        assert!(!seen[sq(&r, "e7")] && !seen[sq(&r, "e5")], "the enemy camp is hidden");
        // Kings are captured, not mated.
        assert_eq!(r.board.royal_rule, crate::core::descriptor::RoyalRule::Capture);
    }

    #[test]
    fn example_mods_load_without_errors() {
        let c = repo_mods();
        for m in &c.mods {
            assert!(m.errors.is_empty(), "{}: {:?}", m.id, m.errors);
        }
        assert!(c.pieces.iter().any(|p| p.id == "alien" && p.svg.is_some()));
        assert!(c.board("ffa4").is_some() && c.board("alien-invasion").is_some());
        assert!(c.engines.iter().any(|e| e.id == "alien-ufo:martian"));
        assert!(c.themes.iter().any(|t| t.id == "area51"));
        let set = c.piece_sets.iter().find(|s| s.id == "alien-ufo:saucer").expect("example piece set");
        assert!(set.svgs.get("pawn").is_some_and(|s| s.contains("<svg")));
    }

    #[test]
    fn fantasy_mod_has_twenty_pieces_and_playable_boards() {
        let c = repo_mods();
        let m = c.mods.iter().find(|m| m.id == "fantasy").expect("fantasy mod");
        assert!(m.errors.is_empty(), "{:?}", m.errors);
        let ids = ["wisp", "sprite", "golem", "troll", "dryad", "basilisk", "banshee", "sphinx", "ogre", "treant", "kraken", "gargoyle", "wyvern", "phoenix", "centaur", "chimera", "unicorn", "griffin", "minotaur", "hydra"];
        for id in ids {
            let p = c.pieces.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("{id}"));
            assert!(p.svg.as_deref().is_some_and(|s| s.contains("<svg")), "{id} has art");
        }
        for b in ["fantasy-realm", "fantasy-menagerie"] {
            let r = rules(&c, b);
            assert!(!r.legal_moves(&r.start).is_empty(), "{b}: the first player can move");
        }
    }

    #[test]
    fn svg_sanitizer_strips_scripts_and_handlers() {
        let bad = r#"<svg onload="alert(1)"><script>alert(2)</script><a href="javascript:x()"><path d="M0 0" onclick='y()'/></a></svg>"#;
        let s = sanitize_svg(bad);
        assert!(!s.contains("script") && !s.contains("onload") && !s.contains("onclick") && !s.contains("javascript"), "{}", s);
        assert!(s.contains("<path"));
        let sneaky = r##"<svg><a href=javascript:x()><circle r="2"/></a><image href = "https://example.com/beacon.png"/><a xlink:href="&#106;avascript:y()">t</a>
<style>@import url(https://example.com/x.css);</style><rect style="fill:url(https://example.com/p)" fill="url(#grad)"/><set attributeName="href" to="javascript:z()"/>
<use href="#body"/><!-- <script>q()</script> --></svg>"##;
        let s = sanitize_svg(sneaky);
        for bad in ["javascript", "&#106;", "example.com", "<style", "<set", "<!--"] {
            assert!(!s.contains(bad), "{} left in {}", bad, s);
        }
        assert!(s.contains(r##"href="#body""##) && s.contains(r##"fill="url(#grad)""##), "internal references stay: {}", s);
    }

    fn rules(c: &Catalog, id: &str) -> Arc<Rules> {
        Arc::new(Rules::compile(c.board(id).unwrap(), &c.pieces).unwrap())
    }

    #[test]
    fn alien_leaps_three_diagonally_over_pieces() {
        let c = repo_mods();
        let r = rules(&c, "alien-invasion");
        assert!(!r.standard);
        let g = Game::new(r.clone());
        // White Alien on c1 jumps over the b2/d2 pawns: c1 -> f4 only (a3 side is off-board).
        let alien: Vec<String> = g.legal().into_iter().filter(|m| r.sq_name(m.from as usize) == "c1").map(|m| r.uci(m)).collect();
        assert_eq!(alien, ["c1f4"]);
    }

    #[test]
    fn ufo_clones_captured_piece_to_its_team() {
        let c = repo_mods();
        let r = rules(&c, "alien-invasion");
        let mut g = Game::new(r.clone());
        // Bring the white UFO (b1) next to a black pawn and capture it.
        for m in ["b2b4", "h7h6", "b1b2", "h6h5", "b2b3", "h5h4", "b3c4", "g7g6", "c4c5", "g6g5", "c5c6", "f7f6"] {
            g.play_uci(m).unwrap();
        }
        let before = g.current().cells.iter().filter(|p| !p.is_empty() && p.team == 0).count();
        g.play_uci("c6d7").unwrap();
        let pos = g.current();
        let after = pos.cells.iter().filter(|p| !p.is_empty() && p.team == 0).count();
        assert_eq!(after, before + 1, "captured pawn reappears as a white pawn");
        assert_eq!(g.outcome(), Outcome::Ongoing);
    }

    #[test]
    fn four_player_elimination_and_turn_order() {
        let c = repo_mods();
        let r = rules(&c, "ffa4");
        assert_eq!(r.n_teams(), 4);
        let mut g = Game::new(r.clone());
        assert_eq!(g.current().side, 0);
        let mv = g.legal()[0];
        g.play(mv).unwrap();
        assert_eq!(g.current().side, 1, "red -> blue");
        // Remove Blue's king by hand and check elimination + win detection.
        let mut p = *g.current();
        let k = p.royal[1] as usize;
        r.set(&mut p, k, crate::core::rules::Piece::EMPTY);
        r.eliminate(&mut p, 1);
        assert!(!r.alive(&p, 1));
        assert_eq!(p.side, 2, "blue's turn skipped once eliminated");
        for t in [2, 3] {
            r.eliminate(&mut p, t);
        }
        let g2 = Game::from_position(r.clone(), p);
        assert_eq!(g2.outcome(), Outcome::Win { team: 0, reason: "last team standing".into() });
    }

    #[test]
    fn capture_effects_explode_convert_freeze() {
        use crate::core::descriptor::CaptureEffect;
        let c = Catalog::with_standard();
        let (mut pieces, board) = (c.pieces.clone(), c.boards[0].0.clone());
        for (eff, id) in [(CaptureEffect::Explode, "bomb"), (CaptureEffect::Convert, "priest"), (CaptureEffect::Freeze, "cryo")] {
            let mut p = pieces.iter().find(|p| p.id == "rook").unwrap().clone();
            p.id = id.into();
            p.symbol = "X".into();
            p.castle_partner = false;
            p.on_capture = eff;
            pieces.push(p);
        }
        let mk = |id: &str| {
            let sym = "X";
            let mut b = board.clone();
            b.id = format!("t-{}", id);
            b.legend.insert("X".into(), id.into());
            b.layout = vec!["K1 . . . . . . .".into(), ". . . . . . . .".into(), ". . . . . . . .".into(), "P1 P1 . . . . . .".into(), ". . . . . . . .".into(), ". . . . . . . .".into(), ". . . . . . . .".into(), format!("{}0 . . . . . . K0", sym)];
            Arc::new(Rules::compile(&b, &pieces).unwrap())
        };
        // Explode: a1xa5 removes a5, the bomb, and b5.
        let r = mk("bomb");
        let mut g = Game::new(r.clone());
        g.play_uci("a1a5").unwrap();
        let n = g.current().cells.iter().filter(|p| !p.is_empty()).count();
        assert_eq!(n, 2, "only the two kings survive the explosion");
        // Convert: the pawn switches sides and the priest stays on a1.
        let r = mk("priest");
        let mut g = Game::new(r.clone());
        g.play_uci("a1a5").unwrap();
        let a5 = g.current().cells[r.parse_sq("a5").unwrap()];
        let a1 = g.current().cells[r.parse_sq("a1").unwrap()];
        assert_eq!((a5.team, a1.is_empty()), (0, false));
        // Freeze: b5 pawn is frozen for black's next turn.
        let r = mk("cryo");
        let mut g = Game::new(r.clone());
        g.play_uci("a1a5").unwrap();
        let b5 = r.parse_sq("b5").unwrap();
        assert!(g.legal().iter().all(|m| m.from as usize != b5), "frozen pawn cannot move");
        let k = g.legal().into_iter().find(|m| r.sq_name(m.from as usize) == "a8").unwrap();
        g.play(k).unwrap();
        g.play_uci("h1h2").unwrap();
        assert!(g.legal().iter().any(|m| m.from as usize == b5), "unfrozen after sitting out a turn");
    }

    // ---- built-in variants (mods/variants) ----

    fn fen_game(c: &Catalog, board: &str, fen: &str) -> (Arc<Rules>, Game) {
        let r = rules(c, board);
        let pos = crate::core::notation::from_fen(&r, fen).unwrap();
        (r.clone(), Game::from_position(r, pos))
    }

    #[test]
    fn variants_load_as_non_standard_boards() {
        let c = repo_mods();
        for id in ["king-of-the-hill", "three-check", "atomic"] {
            let r = rules(&c, id);
            assert!(!r.standard, "{id} must not be offered to UCI engines");
            assert_eq!(r.perft(&r.start, 3), 8902, "{id}: same opening moves as chess");
        }
    }

    #[test]
    fn king_of_the_hill_wins_on_the_centre() {
        let c = repo_mods();
        let mut g = Game::new(rules(&c, "king-of-the-hill"));
        for m in ["e2e3", "e7e6", "e1e2", "e8e7", "e2d3", "e7d6"] {
            g.play_uci(m).unwrap();
        }
        assert_eq!(g.outcome(), Outcome::Ongoing);
        g.play_uci("d3d4").unwrap();
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "king of the hill".into() });
        // The engine sees the hill too.
        let (r, g) = fen_game(&c, "king-of-the-hill", "4k3/8/8/8/8/3K4/8/8 w - - 0 1");
        let mut host = crate::engines::EngineHost::default();
        let spec: crate::engines::EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "i", "backend": { "type": "internal" }, "moveTimeMs": 300 })).unwrap();
        let input = crate::engines::SearchInput { rules: r, pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: vec![] };
        let d = host.think(&spec, &input, false, None).unwrap();
        assert!(["d3d4", "d3e4"].contains(&d.uci.as_str()), "engine played {}", d.uci);
    }

    #[test]
    fn three_check_counts_checks_and_wins_on_the_third() {
        let c = repo_mods();
        let (_, mut g) = fen_game(&c, "three-check", "4k3/8/8/8/8/8/8/Q3K3 w - - 0 1");
        for (m, n) in [("a1a8", 1), ("e8e7", 1), ("a8a7", 2), ("e7e6", 2)] {
            g.play_uci(m).unwrap();
            assert_eq!(g.current().checks[0], n);
        }
        let before = g.current().hash;
        g.play_uci("a7a6").unwrap();
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "three checks".into() });
        assert_ne!(before, g.current().hash);
    }

    #[test]
    fn atomic_explosions_and_king_rules() {
        let c = repo_mods();
        let mut g = Game::new(rules(&c, "atomic"));
        for m in ["e2e4", "d7d5", "e4d5"] {
            g.play_uci(m).unwrap();
        }
        let pos = g.current();
        let pawns = |t: u8| (0..64).filter(|&i| !pos.cells[i].is_empty() && pos.cells[i].team == t && g.rules.kinds[pos.cells[i].k()].desc.id == "pawn").count();
        assert_eq!((pawns(0), pawns(1)), (7, 7), "capturer and victim both exploded");
        // Kings never capture.
        let (r, g) = fen_game(&c, "atomic", "4k3/8/8/8/8/8/3p4/4K3 w - - 0 1");
        assert!(!r.legal_moves(g.current()).iter().any(|&m| r.uci(m) == "e1d2"));
        // Capturing next to the enemy king explodes it: immediate win.
        let (_, mut g) = fen_game(&c, "atomic", "4k3/4q3/8/8/8/8/4R3/4K3 w - - 0 1");
        g.play_uci("e2e7").unwrap();
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "king exploded".into() });
        // A capture that would explode your own king is illegal.
        let (r, g) = fen_game(&c, "atomic", "4k3/8/8/8/8/8/3pQ3/4K3 w - - 0 1");
        assert!(!r.legal_moves(g.current()).iter().any(|&m| r.uci(m) == "e2d2"), "Qxd2 would blow up the white king");
    }


    #[test]
    fn chess960_numbering_and_constraints() {
        let c = repo_mods();
        let base = c.board("chess960").unwrap();
        let classical = crate::core::setup::shuffle_back_rank(base, &c.pieces, 518).unwrap();
        assert_eq!(classical.layout[7], "R0 N0 B0 Q0 K0 B0 N0 R0", "518 is the classical setup");
        let mut seen = std::collections::HashSet::new();
        for n in 0..960 {
            let b = crate::core::setup::shuffle_back_rank(base, &c.pieces, n).unwrap();
            let row: Vec<&str> = b.layout[7].split_whitespace().collect();
            let at = |s: &str| row.iter().enumerate().filter(|(_, t)| t.starts_with(s)).map(|(i, _)| i).collect::<Vec<_>>();
            let (bs, rs, k) = (at("B"), at("R"), at("K")[0]);
            assert_ne!(bs[0] % 2, bs[1] % 2, "{n}: bishops on opposite colours");
            assert!(rs[0] < k && k < rs[1], "{n}: king between the rooks");
            assert_eq!(b.layout[0].replace('1', "0"), b.layout[7], "{n}: mirrored for Black");
            Rules::compile(&b, &c.pieces).unwrap();
            seen.insert(b.layout[7].clone());
        }
        assert_eq!(seen.len(), 960);
    }

    #[test]
    fn fixed_castling_matches_classical_perft_and_handles_960_squares() {
        let c = repo_mods();
        let mut std_fixed = c.board("chess960").unwrap().clone();
        std_fixed.random_back_rank = false;
        let r = Arc::new(Rules::compile(&std_fixed, &c.pieces).unwrap());
        assert_eq!(r.perft(&r.start, 4), 197_281);
        let kiwi = crate::core::notation::from_fen(&r, "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!(r.perft(&kiwi, 3), 97_862, "same move counts as classical castling");
        // King on b1 between rooks on a1/h1: O-O-O -> Kc1 Rd1, O-O -> Kg1 Rf1.
        let pos = crate::core::notation::from_fen(&r, "rk5r/8/8/8/8/8/8/RK5R w KQkq - 0 1").unwrap();
        let ucis: Vec<String> = r.legal_moves(&pos).into_iter().map(|m| r.uci(m)).collect();
        assert!(ucis.contains(&"b1a1".into()) && ucis.contains(&"b1h1".into()), "{ucis:?}");
        let mut g = Game::from_position(r.clone(), pos);
        assert_eq!(g.play_uci("b1a1").unwrap().san, "O-O-O");
        let p = *g.current();
        assert_eq!(r.kinds[p.cells[r.parse_sq("c1").unwrap()].k()].desc.id, "king");
        assert_eq!(r.kinds[p.cells[r.parse_sq("d1").unwrap()].k()].desc.id, "rook");
        assert!(p.cells[r.parse_sq("a1").unwrap()].is_empty() && p.cells[r.parse_sq("b1").unwrap()].is_empty());
    }


    #[test]
    fn crazyhouse_perft_drops_and_promoted_pieces() {
        let c = repo_mods();
        let r = rules(&c, "crazyhouse");
        // Published crazyhouse perft from the start position.
        assert_eq!(r.perft(&r.start, 4), 197_281);
        assert_eq!(r.perft(&r.start, 5), 4_888_832);
        let mut g = Game::new(r.clone());
        for m in ["e2e4", "d7d5", "e4d5"] {
            g.play_uci(m).unwrap();
        }
        let pawn = r.kind_by_id("pawn").unwrap() as usize;
        assert_eq!(g.current().hand[0][pawn], 1, "captured pawn goes to White's hand");
        g.play_uci("d8d5").unwrap();
        assert_eq!(g.current().hand[1][pawn], 1);
        let drops: Vec<String> = g.legal().into_iter().filter(|m| m.flags & crate::core::rules::M_DROP != 0).map(|m| r.uci(m)).collect();
        assert!(drops.contains(&"P@e6".to_string()));
        assert!(!drops.iter().any(|d| d.ends_with('1') || d.ends_with('8')), "no pawn drops on the first/last rank");
        let rec = g.play_uci("P@e6").unwrap().clone();
        assert_eq!(rec.san, "P@e6");
        assert_eq!(g.current().hand[0][pawn], 0);
        // Incremental hash equals a from-scratch rebuild of the same position.
        let p = *g.current();
        let mut q = crate::core::notation::empty_position(&r);
        for i in 0..r.n_cells() {
            if !p.cells[i].is_empty() {
                r.set(&mut q, i, p.cells[i]);
            }
        }
        for t in 0..2 {
            for k in 0..r.kinds.len() {
                r.set_hand(&mut q, t, k, p.hand[t][k]);
            }
        }
        q.side = p.side;
        let side_fix = r.side_key(0) ^ r.side_key(p.side as usize);
        assert_eq!(q.hash ^ side_fix, p.hash, "hash includes the hands");
        // A promoted piece returns to the capturer's hand as a pawn.
        let pos = crate::core::notation::from_fen(&r, "1n6/P6k/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        let mut g = Game::from_position(r.clone(), pos);
        g.play_uci("a7a8q").unwrap();
        g.play_uci("b8a6").unwrap();
        g.play_uci("a8a6").unwrap();
        let knight = r.kind_by_id("knight").unwrap() as usize;
        assert_eq!(g.current().hand[0][knight], 1);
        let mut g2 = Game::from_position(r.clone(), crate::core::notation::from_fen(&r, "7k/P7/8/8/8/8/1r6/4K3 w - - 0 1").unwrap());
        g2.play_uci("a7a8q").unwrap();
        g2.play_uci("b2b8").unwrap();
        g2.play_uci("e1d2").unwrap();
        g2.play_uci("b8a8").unwrap();
        assert_eq!(g2.current().hand[1][pawn], 1, "the captured promoted queen comes back as a pawn");
        assert_eq!(g2.current().hand[1][r.kind_by_id("queen").unwrap() as usize], 0);
    }


    /// Every ladder preset has a known tier, and the weak end really loses to the
    /// strong end (material-adjudicated short games, colours alternating).
    #[test]
    fn engine_ladder_is_ordered_and_weak_loses_to_strong() {
        let c = repo_mods();
        let ladder: Vec<_> = c.engines.iter().filter(|e| e.id.starts_with("engine-ladder:")).collect();
        assert!(ladder.len() >= 10, "{}", ladder.len());
        for t in crate::engines::TIERS {
            assert!(ladder.iter().any(|e| e.tier.as_deref() == Some(t)), "no preset in tier {t}");
        }
        assert!(ladder.iter().all(|e| e.description.as_deref().is_some_and(|d| !d.is_empty())));
        let get = |id: &str| {
            let mut e = ladder.iter().find(|e| e.id == format!("engine-ladder:{id}")).map(|e| (*e).clone()).unwrap();
            e.move_time_ms = e.move_time_ms.min(60); // keep the test quick
            e
        };
        let r = rules(&c, "standard");
        let mut host = crate::engines::EngineHost::default();
        let mut score = |weak: &crate::engines::EngineSpec, strong: &crate::engines::EngineSpec| {
            let mut strong_points = 0.0;
            for game in 0..4 {
                let mut g = Game::new(r.clone());
                let strong_side = (game % 2) as u8;
                while g.outcome() == Outcome::Ongoing && g.moves.len() < 80 {
                    let side = g.current().side;
                    let spec = if side == strong_side { strong } else { weak };
                    let input = crate::engines::SearchInput { rules: r.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: vec![] };
                    let d = host.think(spec, &input, false, None).unwrap();
                    g.play_uci(&d.uci).unwrap();
                }
                strong_points += match g.outcome() {
                    Outcome::Win { team, .. } => if team == strong_side { 1.0 } else { 0.0 },
                    Outcome::Draw { .. } => 0.5,
                    Outcome::Ongoing => {
                        let m = crate::engines::material_for(&r, g.current(), strong_side);
                        if m > 150 { 1.0 } else if m < -150 { 0.0 } else { 0.5 }
                    }
                };
            }
            strong_points
        };
        let s1 = score(&get("dice"), &get("member"));
        assert!(s1 >= 3.5, "club member vs dice scored only {s1}/4");
        let s2 = score(&get("goldfish"), &get("expert"));
        assert!(s2 >= 3.0, "expert vs goldfish scored only {s2}/4");
    }

    #[test]
    fn the_internal_engine_plays_every_variant() {
        let c = repo_mods();
        let spec: crate::engines::EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "i", "backend": { "type": "internal" }, "moveTimeMs": 40 })).unwrap();
        for id in ["king-of-the-hill", "three-check", "atomic", "chess960", "crazyhouse"] {
            let r = rules(&c, id);
            let mut g = Game::new(r.clone());
            let mut host = crate::engines::EngineHost::default();
            while g.outcome() == Outcome::Ongoing && g.moves.len() < 40 {
                let input = crate::engines::SearchInput { rules: r.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: g.moves.iter().map(|m| m.uci.clone()).collect() };
                let d = host.think(&spec, &input, false, None).unwrap();
                g.play_uci(&d.uci).unwrap_or_else(|e| panic!("{id}: engine move {} rejected: {e}", d.uci));
            }
        }
    }


    #[test]
    fn hex_three_players_each_get_the_same_rotated_army() {
        let c = repo_mods();
        let r = rules(&c, "hex3");
        assert_eq!(r.n_teams(), 3);
        assert!(!r.standard);
        assert_eq!(r.active.iter().filter(|&&a| a).count(), 169);
        for t in 0..3 {
            assert_eq!(r.piece_count(&r.start, t), 17, "team {t}");
            assert_eq!(r.promo_rank[t], 14, "team {t} promotes on the far edge");
        }
        // Team 0's middle pawn: two forward cells, two double steps on its first move.
        let mut from: Vec<String> = r.legal_moves(&r.start).iter().filter(|m| r.sq_name(m.from as usize) == "h2").map(|&m| r.uci(m)).collect();
        from.sort();
        assert_eq!(from, ["h2f4", "h2g3", "h2h3", "h2h4"]);
        assert_eq!(r.rank(0, sq(&r, "h2")), 1);
        // The board is symmetric under the 120° turn: every army has as many moves.
        let counts: Vec<usize> = (0..3)
            .map(|t| {
                let mut p = r.start;
                p.side = t as u8;
                r.legal_moves(&p).len()
            })
            .collect();
        assert!(counts.iter().all(|&n| n == counts[0] && n > 20), "{counts:?}");
        // Turn order goes round all three, and the internal engine plays it.
        let mut g = crate::core::game::Game::new(r.clone());
        for _ in 0..3 {
            let mv = g.legal()[0];
            g.play_uci(&r.uci(mv)).unwrap();
        }
        assert_eq!(g.current().side, 0);
        let mut host = crate::engines::EngineHost::default();
        let spec: crate::engines::EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "i", "backend": { "type": "internal" }, "moveTimeMs": 200 })).unwrap();
        let input = crate::engines::SearchInput { rules: r.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: vec![] };
        let best = host.think(&spec, &input, false, None).unwrap().uci;
        assert!(g.legal().iter().any(|&m| r.uci(m) == best), "{best}");
    }

    #[test]
    fn hex_boards_refuse_square_symmetry() {
        let c = repo_mods();
        let mut b = c.board("hex3").unwrap().clone();
        b.legend.insert("K".into(), "commoner".into());
        let e = Rules::compile(&b, &c.pieces).unwrap_err();
        assert!(e.contains("explicit offsets"), "{e}");
    }

    #[test]
    fn card_chess_draws_every_card_and_each_one_works() {
        use crate::core::rules::{Card, F_FROZEN};
        let c = repo_mods();
        let r = rules(&c, "cards");
        assert!(!r.standard);
        assert!(rules(&c, "standard").card(&rules(&c, "standard").start).is_none());
        let mut seen = std::collections::HashSet::new();
        let (mut rush, mut double, mut freeze) = (false, false, false);
        let mut seed = 7u64;
        for _game in 0..40 {
            let mut g = crate::core::game::Game::new(r.clone());
            for _ply in 0..40 {
                if g.outcome() != crate::core::game::Outcome::Ongoing {
                    break;
                }
                let pos = *g.current();
                let card = r.card(&pos);
                assert_eq!(card, r.card(&pos), "the same position holds the same card");
                if let Some(cd) = card {
                    seen.insert(format!("{cd:?}"));
                }
                let legal = g.legal();
                if card == Some(Card::Rush) {
                    // A pawn that already moved may still step two cells.
                    rush |= legal.iter().any(|m| {
                        let p = pos.cells[m.from as usize];
                        !p.is_empty() && r.kinds[p.k()].desc.role == crate::core::descriptor::Role::Pawn && r.rank(pos.side as usize, m.from as usize) > 1 && (r.rank(pos.side as usize, m.to as usize) - r.rank(pos.side as usize, m.from as usize)) == 2
                    });
                }
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let mv = legal[(seed >> 33) as usize % legal.len()];
                g.play_uci(&r.uci(mv)).unwrap();
                let after = *g.current();
                if card == Some(Card::Double) && !r.in_check(&after, 1 - pos.side as usize) && g.outcome() == crate::core::game::Outcome::Ongoing {
                    assert_eq!(after.side, pos.side, "double move keeps the turn");
                    assert!(r.card(&after).is_none(), "no card on the extra move");
                    double = true;
                }
                if card == Some(Card::Freeze) {
                    freeze |= after.cells.iter().any(|p| !p.is_empty() && p.flags & F_FROZEN != 0);
                }
            }
        }
        assert_eq!(seen.len(), 5, "{seen:?}");
        assert!(rush && double && freeze, "rush {rush} double {double} freeze {freeze}");
    }
}
