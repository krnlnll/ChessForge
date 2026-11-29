//! Learning tools built on the core and the internal engine:
//! - puzzles taken from your own games (your mistakes become exercises),
//! - teacher notes: short TEMPLATE explanations from simple board signals,
//! - guided basic endgames with technique hints.
//! None of this is a human coach; the UI says so.
use crate::core::descriptor::Role;
use crate::core::game::{outcome_of, Game, Outcome};
use crate::core::notation::{from_fen, san, to_fen};
use crate::core::pgn;
use crate::core::rules::{Move, Position, Rules, M_CASTLE, M_DROP, NO_SQ};
use crate::data::{Db, Puzzle};
use crate::engines::internal::MATE;
use crate::engines::{Decision, EngineHost, EngineSpec, SearchInput};
use crate::review::{self, win_prob, Class};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub fn internal_spec(ms: u64) -> EngineSpec {
    let mut s: EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "ChessForge Internal", "backend": { "type": "internal" } })).expect("valid spec");
    s.move_time_ms = ms;
    s
}

pub fn search(host: &mut EngineHost, rules: &Arc<Rules>, pos: &Position, history: Vec<u64>, ms: u64) -> Result<Decision, String> {
    let input = SearchInput { rules: rules.clone(), pos: *pos, history, start_fen: None, moves: vec![] };
    host.think(&internal_spec(ms), &input, true, Some(Arc::new(AtomicBool::new(false))))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ------------------------------------------------------------------ puzzles

/// Scan up to `max_games` stored games that had a human seat; every human
/// mistake / blunder / missed win becomes a puzzle (find the engine's move).
pub fn scan_games(db: &Mutex<Db>, standard: Arc<Rules>, ms: u64, max_games: i64, stop: &AtomicBool, mut progress: impl FnMut(usize, usize)) -> Result<(usize, usize), String> {
    let games = lock(db).unscanned_games(max_games);
    let total = games.len();
    let mut added = 0;
    for (i, (id, board, seats, text)) in games.into_iter().enumerate() {
        progress(i, total);
        let humans: Vec<u8> = seats.split(" vs ").enumerate().filter(|(_, s)| s.trim() == "Human").map(|(t, _)| t as u8).collect();
        let parsed = pgn::parse_pgn(&text);
        let game = (board == "standard" && !humans.is_empty()).then(|| parsed.first().and_then(|g| pgn::replay(standard.clone(), g).ok())).flatten();
        if let Some(game) = game.filter(|g| !g.moves.is_empty()) {
            let rv = review::review(&game, ms, stop, |_, _| {})?;
            for m in &rv.moves {
                let bad = matches!(m.class, Class::Mistake | Class::Blunder | Class::Miss);
                if !bad || !humans.contains(&m.team) || m.best_uci.is_empty() || m.best_uci == m.uci {
                    continue;
                }
                let before = game.positions[m.ply - 1];
                let Some(fen) = to_fen(&standard, &before) else { continue };
                let e = rv.evals[m.ply - 1];
                let best_score = if m.team == 0 { e } else { -e };
                let p = Puzzle {
                    id: 0,
                    game_id: id,
                    board_id: board.clone(),
                    fen,
                    solution: m.best_uci.clone(),
                    solution_san: m.best_san.clone(),
                    played: m.uci.clone(),
                    played_san: m.san.clone(),
                    best_score,
                    class: format!("{:?}", m.class).to_lowercase(),
                    side: m.team,
                    solved: false,
                    attempts: 0,
                };
                if lock(db).add_puzzle(&p)? {
                    added += 1;
                }
            }
        }
        lock(db).mark_scanned(id)?;
    }
    progress(total, total);
    Ok((total, added))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub correct: bool,
    pub solution: String,
    pub solution_san: String,
}

/// Is `uci` a solution? The stored best move always is; another move counts if
/// the engine rates it (almost) as good — e.g. a different mate.
pub fn check_attempt(rules: &Arc<Rules>, p: &Puzzle, uci: &str, host: &mut EngineHost) -> Result<Attempt, String> {
    let pos = from_fen(rules, &p.fen)?;
    let mv = rules.parse_uci(&pos, uci).ok_or("illegal move")?;
    let mut correct = uci == p.solution;
    if !correct {
        let mut child = pos;
        rules.apply(&mut child, mv, None);
        correct = match outcome_of(rules, &child, &[pos, child]) {
            Outcome::Win { team, .. } => team == pos.side,
            Outcome::Draw { .. } => win_prob(p.best_score) <= 0.55,
            Outcome::Ongoing => {
                let d = search(host, rules, &child, vec![pos.hash, child.hash], 300)?;
                win_prob(-d.best_score) >= win_prob(p.best_score) - 0.04
            }
        };
    }
    Ok(Attempt { correct, solution: p.solution.clone(), solution_san: p.solution_san.clone() })
}

// ------------------------------------------------------------------ teacher notes

/// One short sentence for the UI: a translation key plus its parameters.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Note {
    pub key: String,
    pub params: BTreeMap<String, String>,
}

fn note(key: &str, params: &[(&str, String)]) -> Note {
    Note { key: key.into(), params: params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
}

/// Non-royal pieces of `team` attacked by an enemy and not defended.
fn hanging(r: &Rules, pos: &Position, team: usize) -> Vec<usize> {
    (0..r.n_cells())
        .filter(|&c| {
            let p = pos.cells[c];
            !p.is_empty() && p.team as usize == team && !r.kinds[p.k()].desc.royal && r.attacked_by_enemy(pos, c, team) && !r.attacked_by(pos, c, team)
        })
        .collect()
}

fn pawn_files(r: &Rules, pos: &Position, team: usize) -> Vec<i32> {
    (0..r.n_cells())
        .filter(|&c| {
            let p = pos.cells[c];
            !p.is_empty() && p.team as usize == team && r.kinds[p.k()].desc.role == Role::Pawn
        })
        .map(|c| r.xy(c).0)
        .collect()
}

fn piece_id(r: &Rules, pos: &Position, c: usize) -> String {
    let p = pos.cells[c];
    if p.is_empty() { String::new() } else { r.kinds[p.k()].desc.id.clone() }
}

/// Explain the move `mv` (from `before` to `after`) in at most four notes.
/// `verdict` = the review class of the move and the engine's preferred SAN.
pub fn explain(r: &Rules, before: &Position, mv: Move, after: &Position, verdict: Option<(Class, String)>) -> Vec<Note> {
    let me = before.side as usize;
    let them = after.side as usize;
    let mut notes = Vec::new();
    if let Some((class, best)) = &verdict {
        let class = format!("{:?}", class).to_lowercase();
        if matches!(class.as_str(), "good" | "brilliant") {
            notes.push(note(&format!("teach.verdict.{class}"), &[]));
        } else {
            notes.push(note(&format!("teach.verdict.{class}"), &[("best", best.clone())]));
        }
    }
    if mv.flags & M_DROP == 0 && mv.is_capture() {
        let victim = if mv.flags & crate::core::rules::M_EP != 0 { "pawn".to_string() } else { piece_id(r, before, mv.to as usize) };
        notes.push(note("teach.capture", &[("piece", victim)]));
    }
    if mv.flags & M_CASTLE != 0 {
        notes.push(note("teach.castled", &[]));
    }
    if them != me && r.in_check(after, them) {
        notes.push(note("teach.check", &[]));
    }
    // New threats: enemy pieces we attack now that are loose or worth more than the mover.
    let moved_value = if mv.flags & M_DROP != 0 { r.kinds[mv.promo as usize - 1].value } else { r.kinds[before.cells[mv.from as usize].k()].value };
    if let Some(c) = (0..r.n_cells()).find(|&c| {
        let p = after.cells[c];
        !p.is_empty()
            && p.team as usize != me
            && !r.kinds[p.k()].desc.royal
            && r.attacked_by(after, c, me)
            && !r.attacked_by(before, c, me)
            && (!r.attacked_by(after, c, p.team as usize) || r.kinds[p.k()].value > moved_value)
    }) {
        notes.push(note("teach.threat", &[("piece", piece_id(r, after, c)), ("sq", r.sq_name(c))]));
    }
    // Our loose pieces after the move.
    let was = hanging(r, before, me);
    for c in hanging(r, after, me) {
        let key = if was.contains(&c) { "teach.ignored" } else { "teach.hanging" };
        notes.push(note(key, &[("piece", piece_id(r, after, c)), ("sq", r.sq_name(c))]));
        break;
    }
    // Pawn structure.
    let (fb, fa) = (pawn_files(r, before, me), pawn_files(r, after, me));
    let doubled = |f: &[i32]| f.iter().filter(|x| f.iter().filter(|y| y == x).count() > 1).count();
    let isolated = |f: &[i32]| f.iter().filter(|&&x| !f.contains(&(x - 1)) && !f.contains(&(x + 1))).count();
    if doubled(&fa) > doubled(&fb) {
        notes.push(note("teach.doubled", &[]));
    } else if isolated(&fa) > isolated(&fb) {
        notes.push(note("teach.isolated", &[]));
    }
    // King shelter: a pawn in front of our king moved away.
    let k = before.royal[me];
    if k != NO_SQ && mv.flags & M_DROP == 0 && r.kinds[before.cells[mv.from as usize].k()].desc.role == Role::Pawn {
        let (kx, ky) = r.xy(k as usize);
        let (fx, fy) = r.xy(mv.from as usize);
        let fwd = r.teams[me].fwd;
        let ahead = (fy - ky) * fwd.1 + (fx - kx) * fwd.0;
        // Only for a king that has already settled (moved or castled).
        let settled = before.cells[k as usize].flags & crate::core::rules::F_MOVED != 0;
        if settled && (fx - kx).abs() <= 1 && (1..=2).contains(&ahead) && r.rank(me, k as usize) == 0 {
            notes.push(note("teach.shield", &[]));
        }
    }
    if notes.is_empty() {
        notes.push(note("teach.quiet", &[]));
    }
    notes.truncate(4);
    notes
}

// ------------------------------------------------------------------ endgames

pub const ENDGAMES: [(&str, &[&str]); 3] = [
    ("kqk", &["8/8/8/4k3/8/8/8/KQ6 w - - 0 1", "8/8/2k5/8/8/8/6Q1/6K1 w - - 0 1", "8/5k2/8/8/8/8/1Q6/K7 w - - 0 1"]),
    ("krk", &["8/8/8/4k3/8/8/8/R3K3 w - - 0 1", "8/8/3k4/8/8/8/8/5RK1 w - - 0 1", "8/8/8/8/3k4/8/8/R6K w - - 0 1"]),
    ("kpk", &["4k3/8/8/8/8/4K3/4P3/8 w - - 0 1", "3k4/8/8/8/8/3K4/3P4/8 w - - 0 1", "5k2/8/8/8/8/5K2/5P2/8 w - - 0 1"]),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndgameHint {
    /// Main tip as a note (translation key + params).
    pub tip: Note,
    /// Squares the defending king can still reach (KQK/KRK "box").
    pub box_cells: Vec<u8>,
    /// Key squares for the attacking king (KPK).
    pub key_cells: Vec<u8>,
    /// Engine's move for the attacker and the mate distance when it sees one.
    pub best_san: String,
    pub mate_in: Option<i32>,
}

/// Cells the lone king of `def` can reach without crossing attacked squares.
fn king_box(r: &Rules, pos: &Position, def: usize) -> Vec<u8> {
    let k = pos.royal[def];
    if k == NO_SQ {
        return vec![];
    }
    let att = 1 - def;
    let mut seen = vec![false; r.n_cells()];
    let mut stack = vec![k as usize];
    seen[k as usize] = true;
    let mut out = vec![];
    while let Some(c) = stack.pop() {
        out.push(c as u8);
        let (x, y) = r.xy(c);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let Some(n) = r.cell(x + dx, y + dy) else { continue };
                if seen[n] {
                    continue;
                }
                seen[n] = true;
                let p = pos.cells[n];
                let blocked = (!p.is_empty() && p.team as usize == att) || r.attacked_by(pos, n, att);
                if !blocked {
                    stack.push(n);
                }
            }
        }
    }
    out
}

pub fn endgame_hint(rules: &Arc<Rules>, kind: &str, g: &Game, host: &mut EngineHost) -> Result<EndgameHint, String> {
    let pos = *g.current();
    let att = 0usize;
    let def = 1usize;
    let d = search(host, rules, &pos, g.history_hashes(), 400)?;
    let legal = rules.legal_moves(&pos);
    let best_san = legal.iter().find(|&&m| rules.uci(m) == d.uci).map(|&m| san(rules, &pos, m, &legal)).unwrap_or_default();
    let mate_in = (d.best_score.abs() >= MATE - 500 && d.best_score > 0).then(|| (MATE - d.best_score + 1) / 2);
    if pos.side as usize != att {
        return Ok(EndgameHint { tip: note("eg.wait", &[]), box_cells: king_box(rules, &pos, def), key_cells: vec![], best_san: String::new(), mate_in });
    }
    if kind == "kpk" {
        let pawn = (0..rules.n_cells()).find(|&c| {
            let p = pos.cells[c];
            !p.is_empty() && p.team as usize == att && rules.kinds[p.k()].desc.role == Role::Pawn
        });
        let Some(pc) = pawn else {
            return Ok(EndgameHint { tip: note("eg.kpkLost", &[]), box_cells: vec![], key_cells: vec![], best_san, mate_in });
        };
        let (px, py) = rules.xy(pc);
        // Key squares: two ranks ahead of a pawn on its 2nd-4th rank, one and two ranks ahead beyond.
        let ranks: Vec<i32> = if py <= 3 { vec![py + 2] } else { vec![py + 1, py + 2] };
        let key_cells: Vec<u8> = ranks.iter().flat_map(|&y| (px - 1..=px + 1).filter_map(move |x| rules.cell(x, y))).map(|c| c as u8).collect();
        let (ka, kd) = (pos.royal[att] as usize, pos.royal[def] as usize);
        let tip = if key_cells.contains(&(ka as u8)) {
            note("eg.keyReached", &[("best", best_san.clone())])
        } else {
            let (ax, ay) = rules.xy(ka);
            let (dx, dy) = rules.xy(kd);
            // Direct opposition: same file, one square between; the side NOT to move has it.
            let opposed = ax == dx && (ay - dy).abs() == 2;
            if opposed {
                note("eg.oppositionTheirs", &[("best", best_san.clone())])
            } else {
                note("eg.keySquares", &[("squares", key_cells.iter().map(|&c| rules.sq_name(c as usize)).collect::<Vec<_>>().join(", ")), ("best", best_san.clone())])
            }
        };
        return Ok(EndgameHint { tip, box_cells: vec![], key_cells, best_san, mate_in });
    }
    // KQK / KRK: shrink the box without stalemating or hanging the piece.
    let now = king_box(rules, &pos, def);
    if let Some(n) = mate_in.filter(|&n| n <= 1) {
        return Ok(EndgameHint { tip: note("eg.mateNow", &[("best", best_san.clone())]), box_cells: now, key_cells: vec![], best_san, mate_in: Some(n) });
    }
    let mut best: Option<(usize, String)> = None;
    let mut stalemate: Option<String> = None;
    for &m in &legal {
        let mut child = pos;
        rules.apply(&mut child, m, None);
        let s = san(rules, &pos, m, &legal);
        if rules.legal_moves(&child).is_empty() && !rules.in_check(&child, def) {
            stalemate.get_or_insert(s);
            continue;
        }
        let moved = child.cells[m.to as usize];
        let heavy = !rules.kinds[moved.k()].desc.royal;
        if heavy && rules.attacked_by(&child, m.to as usize, def) && !rules.attacked_by(&child, m.to as usize, att) {
            continue; // the lone king would take it
        }
        let b = king_box(rules, &child, def).len();
        if heavy && best.as_ref().is_none_or(|(n, _)| b < *n) {
            best = Some((b, s));
        }
    }
    let tip = match best {
        Some((n, s)) if n < now.len() => note("eg.shrink", &[("move", s), ("from", now.len().to_string()), ("to", n.to_string())]),
        _ => note("eg.bringKing", &[("best", best_san.clone())]),
    };
    let tip = match stalemate {
        Some(s) if tip.key == "eg.bringKing" => note("eg.stalemateWarn", &[("move", s), ("best", best_san.clone())]),
        _ => tip,
    };
    Ok(EndgameHint { tip, box_cells: now, key_cells: vec![], best_san, mate_in })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn std_rules() -> Arc<Rules> {
        Arc::new(crate::core::standard_rules())
    }

    #[test]
    fn teacher_notes_capture_check_hanging() {
        let r = std_rules();
        let mut g = Game::new(r.clone());
        for m in ["e2e4", "e7e5", "d1h5", "b8c6", "h5f7"] {
            g.play_uci(m).unwrap();
        }
        let (b, a) = (g.positions[4], g.positions[5]);
        let notes = explain(&r, &b, g.moves[4].mv, &a, None);
        let keys: Vec<&str> = notes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys[0], "teach.capture");
        assert!(keys.contains(&"teach.check"));
        assert!(keys.contains(&"teach.hanging"), "the queen on f7 is loose: {keys:?}");
    }

    #[test]
    fn endgame_box_and_key_squares() {
        let r = std_rules();
        let pos = from_fen(&r, "8/8/8/4k3/8/8/8/KQ6 w - - 0 1").unwrap();
        let g = Game::from_position(r.clone(), pos);
        let mut host = EngineHost::default();
        let h = endgame_hint(&r, "kqk", &g, &mut host).unwrap();
        assert!(!h.box_cells.is_empty() && h.box_cells.len() < 64);
        assert_eq!(h.tip.key, "eg.shrink", "{:?}", h.tip);
        let pos = from_fen(&r, "4k3/8/8/8/8/4K3/4P3/8 w - - 0 1").unwrap();
        let g = Game::from_position(r.clone(), pos);
        let h = endgame_hint(&r, "kpk", &g, &mut host).unwrap();
        let names: Vec<String> = h.key_cells.iter().map(|&c| r.sq_name(c as usize)).collect();
        assert_eq!(names, ["d4", "e4", "f4"]);
    }

    #[test]
    fn puzzles_from_a_stored_human_blunder() {
        let r = std_rules();
        let db = Mutex::new(Db::memory().unwrap());
        let mut g = Game::new(r.clone());
        for m in ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"] {
            g.play_uci(m).unwrap();
        }
        let rec = crate::data::GameRecord::from_game(&g, vec!["Engine".into(), "Human".into()], "[]".into(), &[]);
        lock(&db).record_game(&rec).unwrap();
        let stop = AtomicBool::new(false);
        let (scanned, added) = scan_games(&db, r.clone(), 120, 10, &stop, |_, _| {}).unwrap();
        assert_eq!(scanned, 1);
        assert!(added >= 1);
        let ps = lock(&db).puzzles();
        let p = ps.iter().find(|p| p.played == "g8f6").expect("3...Nf6?? becomes a puzzle");
        assert_eq!(p.side, 1);
        let mut host = EngineHost::default();
        assert!(check_attempt(&r, p, &p.solution, &mut host).unwrap().correct);
        assert!(!check_attempt(&r, p, "g8f6", &mut host).unwrap().correct, "repeating the blunder is wrong");
        assert_eq!(scan_games(&db, r, 120, 10, &stop, |_, _| {}).unwrap().0, 0, "scanned once");
    }
}
