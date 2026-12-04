//! Custom rules ("when X, then Y") made in the visual rule editor.
//!
//! A SAFE, bounded catalog: 12 conditions, 13 effects and 2 filters (piece kind,
//! team). Rules are plain data in a board's JSON (`"rules": [...]`), compiled
//! once and run by the core after every move, deterministically, in the order
//! listed. There is no scripting: nothing here can loop, read files or call out.
//! The internal engine plays them through the same move generator and result
//! check (approximately: it does not plan around fog). External UCI engines
//! cannot play custom rules.
use super::descriptor::*;
use super::rules::*;
use serde::{Deserialize, Serialize};

/// Most rules a board may carry.
pub const MAX_RULES: usize = 16;
/// `Position::ruled` value of a draw decided by a rule.
pub const RULED_DRAW: u8 = 255;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleDesc {
    pub when: When,
    pub then: Then,
    /// Only when the piece involved is of this kind (piece id). For "captured"
    /// it is the captured piece; otherwise the piece that moved.
    #[serde(default)]
    pub piece: Option<String>,
    /// Only when this team moved (0 = first team). For "turn" it names the team
    /// the effect is for.
    #[serde(default)]
    pub team: Option<u8>,
}

/// Conditions (when).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum When {
    /// A standing rule (used with "forbid" and "fog").
    Always,
    /// Any move.
    Moves,
    /// A piece moves onto one of these squares.
    Reach { squares: Vec<String> },
    /// A piece reaches this rank, counted from its own side (1 = home rank).
    ReachRank { rank: u32 },
    /// The moving piece captures.
    Capture,
    /// A piece is captured (the piece filter names the captured kind).
    Captured,
    /// The mover has given this many checks in the game.
    Checks { n: u8 },
    /// Move number `n` has been completed by every team.
    Turn { n: u16 },
    /// A pawn promotes.
    Promote,
    /// The mover castles.
    Castle,
    /// The opponent has this many pieces or fewer (royal pieces included).
    PiecesLeft { n: u32 },
    /// The mover has at least `count` pieces on these squares.
    Occupy { squares: Vec<String>, count: u32 },
}

/// Effects (then).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Then {
    Win,
    Lose,
    Draw,
    /// On a capture: the captured piece joins the mover on the square the
    /// capturer came from. Otherwise: the moving piece joins the opponent.
    ChangeSide,
    /// On a capture: a copy of the captured piece joins the mover next to it.
    CloneCaptured,
    /// The same team moves again (never twice in a row).
    ExtraMove,
    /// Standing rule: nobody (or only the filtered team) may move onto these squares.
    Forbid { squares: Vec<String> },
    /// The moving piece and every non-royal piece next to it vanish.
    Explode,
    /// Standing rule: these squares are hidden (from everybody, or from the filtered team).
    Fog { squares: Vec<String> },
    /// The moving piece turns into this kind.
    Transform { into: String },
    /// Enemy pieces next to the moving piece skip their next move.
    Freeze,
    /// The moving piece vanishes.
    Remove,
    /// A piece of the mover's team appears on this square (if it is empty).
    Spawn { piece: String, square: String },
    /// Portal: the moving piece jumps on to this square (if it is empty).
    Teleport { square: String },
    /// Ice: the moving piece slides on in the direction it moved while it stands
    /// on one of the "reach" squares and the next cell is empty.
    Slide,
}

#[derive(Debug, Clone)]
pub enum CWhen {
    Always,
    Moves,
    Reach(Vec<bool>),
    ReachRank(i32),
    Capture,
    Captured,
    Checks(u8),
    Turn(u16),
    Promote,
    Castle,
    PiecesLeft(usize),
    Occupy(Vec<bool>, usize),
}

#[derive(Debug, Clone)]
pub enum CThen {
    Win,
    Lose,
    Draw,
    ChangeSide,
    CloneCaptured,
    ExtraMove,
    Forbid,
    Explode,
    Fog,
    Transform(u8),
    Freeze,
    Remove,
    Spawn(u8, usize),
    Teleport(usize),
    Slide,
}

#[derive(Debug, Clone)]
pub struct CRule {
    pub when: CWhen,
    pub then: CThen,
    pub piece: Option<u8>,
    pub team: Option<usize>,
    /// Forbid / Fog cells.
    pub mask: Vec<bool>,
}

/// What a move did, for the conditions.
pub struct MoveCtx {
    pub team: usize,
    pub kind: u8,
    pub from: usize,
    pub to: usize,
    /// (captured piece, its square)
    pub captured: Option<(Piece, usize)>,
    pub promo: bool,
    pub castle: bool,
}

fn squares(board: &BoardDesc, list: &[String], w: i32, h: i32, active: &[bool]) -> Result<Vec<bool>, String> {
    let mut m = vec![false; (w * h) as usize];
    if list.is_empty() {
        return Err(format!("board {}: a rule needs at least one square", board.id));
    }
    for sq in list {
        let b = sq.as_bytes();
        let x = b.first().map(|c| *c as i32 - b'a' as i32).unwrap_or(-1);
        let y = sq.get(1..).and_then(|n| n.parse::<i32>().ok()).unwrap_or(0) - 1;
        if !(0..w).contains(&x) || !(0..h).contains(&y) || !active[(y * w + x) as usize] {
            return Err(format!("board {}: bad rule square '{}'", board.id, sq));
        }
        m[(y * w + x) as usize] = true;
    }
    Ok(m)
}

/// Compile and check a board's rules against its pieces.
pub fn compile(board: &BoardDesc, kinds: &[Kind], w: i32, h: i32, active: &[bool], n_teams: usize) -> Result<Vec<CRule>, String> {
    if board.rules.is_empty() {
        return Ok(vec![]);
    }
    let bad = |what: &str| Err(format!("board {}: {}", board.id, what));
    if board.rules.len() > MAX_RULES {
        return bad(&format!("at most {} custom rules", MAX_RULES));
    }
    if n_teams != 2 {
        return bad("custom rules need exactly 2 teams");
    }
    let kind = |id: &str| kinds.iter().position(|k| k.desc.id == id).map(|k| k as u8).ok_or_else(|| format!("board {}: rule piece '{}' is not on this board", board.id, id));
    let mut out = Vec::new();
    for r in &board.rules {
        let piece = r.piece.as_deref().map(kind).transpose()?;
        let team = r.team.map(|t| t as usize);
        if team.is_some_and(|t| t >= n_teams) {
            return bad("rule team out of range");
        }
        let when = match &r.when {
            When::Always => CWhen::Always,
            When::Moves => CWhen::Moves,
            When::Reach { squares: s } => CWhen::Reach(squares(board, s, w, h, active)?),
            When::ReachRank { rank } => {
                if *rank == 0 || *rank as i32 > w.max(h) {
                    return bad("rule rank out of range");
                }
                CWhen::ReachRank(*rank as i32 - 1)
            }
            When::Capture => CWhen::Capture,
            When::Captured => CWhen::Captured,
            When::Checks { n } if *n > 0 => CWhen::Checks(*n),
            When::Turn { n } if *n > 0 => CWhen::Turn(*n),
            When::Checks { .. } | When::Turn { .. } => return bad("a rule count must be at least 1"),
            When::Promote => CWhen::Promote,
            When::Castle => CWhen::Castle,
            When::PiecesLeft { n } => CWhen::PiecesLeft(*n as usize),
            When::Occupy { squares: s, count } => {
                if *count == 0 {
                    return bad("a rule count must be at least 1");
                }
                CWhen::Occupy(squares(board, s, w, h, active)?, *count as usize)
            }
        };
        let mut mask = vec![];
        let then = match &r.then {
            Then::Win => CThen::Win,
            Then::Lose => CThen::Lose,
            Then::Draw => CThen::Draw,
            Then::ChangeSide => CThen::ChangeSide,
            Then::CloneCaptured => CThen::CloneCaptured,
            Then::ExtraMove => CThen::ExtraMove,
            Then::Forbid { squares: s } => {
                mask = squares(board, s, w, h, active)?;
                CThen::Forbid
            }
            Then::Explode => CThen::Explode,
            Then::Fog { squares: s } => {
                mask = squares(board, s, w, h, active)?;
                CThen::Fog
            }
            Then::Transform { into } => {
                let k = kind(into)?;
                if kinds[k as usize].desc.royal {
                    return bad("a piece cannot turn into a royal piece");
                }
                CThen::Transform(k)
            }
            Then::Freeze => CThen::Freeze,
            Then::Remove => CThen::Remove,
            Then::Spawn { piece: p, square } => {
                let k = kind(p)?;
                if kinds[k as usize].desc.royal {
                    return bad("a rule cannot create a royal piece");
                }
                let m = squares(board, std::slice::from_ref(square), w, h, active)?;
                CThen::Spawn(k, m.iter().position(|&x| x).unwrap_or(0))
            }
            Then::Teleport { square } => {
                let m = squares(board, std::slice::from_ref(square), w, h, active)?;
                CThen::Teleport(m.iter().position(|&x| x).unwrap_or(0))
            }
            Then::Slide => CThen::Slide,
        };
        let standing = matches!(then, CThen::Forbid | CThen::Fog);
        if standing != matches!(when, CWhen::Always) {
            return bad("\"forbid\" and \"fog\" go with \"always\", and \"always\" only with them");
        }
        if matches!(then, CThen::CloneCaptured | CThen::Explode) && !matches!(when, CWhen::Capture | CWhen::Captured) {
            return bad("\"clone the captured piece\" and \"explode\" need a capture condition");
        }
        if matches!(then, CThen::Slide) && !matches!(when, CWhen::Reach(_)) {
            return bad("\"slide\" (ice) needs a \"reach these squares\" condition");
        }
        out.push(CRule { when, then, piece, team, mask });
    }
    Ok(out)
}

fn gcd_i(a: i32, b: i32) -> i32 {
    if b == 0 {
        a
    } else {
        gcd_i(b, a % b)
    }
}

const AROUND: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

impl Rules {
    /// Standing "forbid" rules: may `team` move onto `cell`?
    #[inline]
    pub fn forbidden(&self, team: usize, cell: usize) -> bool {
        self.forbid[team].get(cell).copied().unwrap_or(false)
    }

    /// Cells hidden from `team` by standing "fog" rules (None = no fog rule).
    pub fn rule_fog(&self, team: usize) -> Option<Vec<bool>> {
        let mut out: Option<Vec<bool>> = None;
        for r in self.custom.iter().filter(|r| matches!(r.then, CThen::Fog) && r.team.is_none_or(|t| t == team)) {
            let o = out.get_or_insert_with(|| vec![false; self.n_cells()]);
            for (c, &m) in r.mask.iter().enumerate() {
                o[c] |= m;
            }
        }
        out
    }

    /// Run the custom rules after a move. Returns true when the mover gets an extra move.
    pub fn fire_rules(&self, pos: &mut Position, ctx: &MoveCtx) -> bool {
        let mut extra = false;
        let me = ctx.team;
        let foe = 1 - me;
        for r in &self.custom {
            if pos.ruled != 0 {
                break; // a rule already decided the game
            }
            let landed = pos.cells[ctx.to];
            let still_here = !landed.is_empty() && landed.team as usize == me;
            let mover_ok = r.piece.is_none_or(|k| k == ctx.kind);
            let fired = match &r.when {
                CWhen::Always => false,
                CWhen::Turn(n) => me == 1 && pos.fullmove == *n,
                _ if r.team.is_some_and(|t| t != me) => false,
                CWhen::Moves => mover_ok,
                CWhen::Reach(m) => mover_ok && m[ctx.to],
                CWhen::ReachRank(rank) => mover_ok && self.rank(me, ctx.to) == *rank,
                CWhen::Capture => mover_ok && ctx.captured.is_some(),
                CWhen::Captured => ctx.captured.is_some_and(|(v, _)| r.piece.is_none_or(|k| k + 1 == v.kind)),
                CWhen::Checks(n) => {
                    let gives = self.alive(pos, foe) && self.in_check(pos, foe);
                    pos.checks[me].saturating_add(gives as u8) >= *n
                }
                CWhen::Promote => mover_ok && ctx.promo,
                CWhen::Castle => mover_ok && ctx.castle,
                CWhen::PiecesLeft(n) => self.piece_count(pos, foe) <= *n,
                CWhen::Occupy(m, count) => (0..self.n_cells()).filter(|&c| m[c] && !pos.cells[c].is_empty() && pos.cells[c].team as usize == me).count() >= *count,
            };
            if !fired {
                continue;
            }
            // "turn" names the team the effect is for; otherwise it is the mover.
            let subj = if matches!(r.when, CWhen::Turn(_)) { r.team.unwrap_or(me) } else { me };
            let royal = |p: Piece| !p.is_empty() && self.kinds[p.k()].desc.royal;
            match r.then {
                CThen::Win => self.set_ruled(pos, subj as u8 + 1),
                CThen::Lose => self.set_ruled(pos, (1 - subj) as u8 + 1),
                CThen::Draw => self.set_ruled(pos, RULED_DRAW),
                CThen::ChangeSide => match ctx.captured {
                    Some((v, _)) if !royal(v) => {
                        if pos.cells[ctx.from].is_empty() {
                            self.set(pos, ctx.from, Piece { kind: v.kind, team: me as u8, flags: v.flags | F_MOVED });
                        }
                    }
                    Some(_) => {}
                    None if still_here && !royal(landed) => self.set(pos, ctx.to, Piece { team: foe as u8, ..landed }),
                    None => {}
                },
                CThen::CloneCaptured => {
                    if let Some((v, sq)) = ctx.captured.filter(|(v, _)| !royal(*v)) {
                        let (x, y) = self.xy(sq);
                        let spot = AROUND.iter().find_map(|&(dx, dy)| self.cell(x + dx, y + dy).filter(|&c| pos.cells[c].is_empty() && c != pos.duck as usize));
                        if let Some(c) = spot {
                            self.set(pos, c, Piece { kind: v.kind, team: me as u8, flags: F_MOVED });
                        }
                    }
                }
                CThen::ExtraMove => extra = !pos.bonus,
                CThen::Forbid | CThen::Fog => {}
                CThen::Explode => {
                    let (x, y) = self.xy(ctx.to);
                    if still_here && !royal(landed) {
                        self.set(pos, ctx.to, Piece::EMPTY);
                    }
                    for (dx, dy) in AROUND {
                        if let Some(c) = self.cell(x + dx, y + dy) {
                            if !pos.cells[c].is_empty() && !royal(pos.cells[c]) {
                                self.set(pos, c, Piece::EMPTY);
                            }
                        }
                    }
                }
                CThen::Transform(k) => {
                    if still_here && !royal(landed) {
                        self.set(pos, ctx.to, Piece { kind: k + 1, ..landed });
                    }
                }
                CThen::Freeze => {
                    let (x, y) = self.xy(ctx.to);
                    for (dx, dy) in AROUND {
                        if let Some(c) = self.cell(x + dx, y + dy) {
                            let p = pos.cells[c];
                            if !p.is_empty() && p.team as usize == foe {
                                self.set(pos, c, Piece { flags: p.flags | F_FROZEN, ..p });
                            }
                        }
                    }
                }
                CThen::Remove => {
                    if still_here && !royal(landed) {
                        self.set(pos, ctx.to, Piece::EMPTY);
                    }
                }
                CThen::Spawn(k, c) => {
                    if pos.cells[c].is_empty() && c != pos.duck as usize {
                        self.set(pos, c, Piece { kind: k + 1, team: subj as u8, flags: F_MOVED });
                    }
                }
                CThen::Teleport(c) => {
                    if still_here && c != ctx.to && pos.cells[c].is_empty() && c != pos.duck as usize {
                        self.set(pos, ctx.to, Piece::EMPTY);
                        self.set(pos, c, landed);
                    }
                }
                CThen::Slide => {
                    let CWhen::Reach(ice) = &r.when else { continue };
                    if !still_here || ctx.castle || ctx.from >= self.n_cells() {
                        continue;
                    }
                    let ((fx, fy), (tx, ty)) = (self.xy(ctx.from), self.xy(ctx.to));
                    let (dx, dy) = (tx - fx, ty - fy);
                    let g = gcd_i(dx.abs(), dy.abs()).max(1);
                    let (sx, sy) = (dx / g, dy / g);
                    let mut at = ctx.to;
                    while ice[at] {
                        let (x, y) = self.xy(at);
                        match self.cell(x + sx, y + sy) {
                            Some(n) if pos.cells[n].is_empty() && n != pos.duck as usize => {
                                self.set(pos, at, Piece::EMPTY);
                                self.set(pos, n, landed);
                                at = n;
                            }
                            _ => break,
                        }
                    }
                }
            }
        }
        extra
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::game::{Game, Outcome};
    use std::sync::Arc;

    fn board_with(rules: serde_json::Value) -> Result<Arc<Rules>, String> {
        let c = crate::mods::tests::repo_mods();
        let mut b = c.board("standard").unwrap().clone();
        b.id = "custom-test".into();
        b.rules = serde_json::from_value(rules).map_err(|e| e.to_string())?;
        Rules::compile(&b, &c.pieces).map(Arc::new)
    }

    fn play(r: &Arc<Rules>, moves: &[&str]) -> Game {
        let mut g = Game::new(r.clone());
        for m in moves {
            g.play_uci(m).unwrap_or_else(|e| panic!("{m}: {e}"));
        }
        g
    }

    #[test]
    fn reach_a_square_wins_and_the_engine_sees_it() {
        let r = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["e5"] }, "then": { "type": "win" }, "piece": "pawn" }])).unwrap();
        assert!(!r.standard, "custom rules keep external engines away");
        let g = play(&r, &["e2e4", "a7a6", "e4e5"]);
        assert_eq!(g.outcome(), Outcome::Win { team: 0, reason: "special rule".into() });
        // A knight on e5 does not count (piece filter).
        let g = play(&r, &["g1f3", "a7a6", "f3e5"]);
        assert_eq!(g.outcome(), Outcome::Ongoing);
        // The internal engine finds the winning move.
        let g = play(&r, &["e2e4", "a7a6"]);
        let mut host = crate::engines::EngineHost::default();
        let spec: crate::engines::EngineSpec = serde_json::from_value(serde_json::json!({ "id": "internal", "name": "i", "backend": { "type": "internal" }, "moveTimeMs": 300 })).unwrap();
        let input = crate::engines::SearchInput { rules: r.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: vec![] };
        assert_eq!(host.think(&spec, &input, false, None).unwrap().uci, "e4e5");
    }

    #[test]
    fn on_capture_the_captured_piece_changes_side() {
        let r = board_with(serde_json::json!([{ "when": { "type": "capture" }, "then": { "type": "changeSide" } }])).unwrap();
        let g = play(&r, &["e2e4", "d7d5", "e4d5"]);
        let p = g.current().cells[r.parse_sq("e4").unwrap()];
        assert_eq!((r.kinds[p.k()].desc.id.as_str(), p.team), ("pawn", 0), "the black pawn now plays for White on e4");
        assert_eq!(r.piece_count(g.current(), 0), 17);
        assert_eq!(r.piece_count(g.current(), 1), 15);
    }

    #[test]
    fn forbid_extra_move_turn_and_fog() {
        let r = board_with(serde_json::json!([{ "when": { "type": "always" }, "then": { "type": "forbid", "squares": ["e4", "d5"] } }])).unwrap();
        let g = Game::new(r.clone());
        assert!(!g.legal().iter().any(|&m| r.uci(m) == "e2e4"));
        assert!(g.legal().iter().any(|&m| r.uci(m) == "e2e3"));

        let r = board_with(serde_json::json!([{ "when": { "type": "capture" }, "then": { "type": "extraMove" } }])).unwrap();
        let g = play(&r, &["e2e4", "d7d5", "e4d5"]);
        assert_eq!(g.current().side, 0, "White moves again after capturing");
        let g = play(&r, &["e2e4", "d7d5", "e4d5", "d1h5", "g8f6", "h5f7"]);
        assert_eq!(g.current().side, 0);
        // Never two extra moves in a row: capturing again on the extra move passes the turn.
        let g = play(&r, &["e2e4", "d7d5", "b1c3", "e7e6", "e4d5"]);
        assert_eq!(g.current().side, 0);
        let g = play(&r, &["e2e4", "d7d5", "b1c3", "e7e6", "e4d5", "d5e6"]);
        assert_eq!(g.current().side, 1);

        let r = board_with(serde_json::json!([{ "when": { "type": "turn", "n": 2 }, "then": { "type": "win" }, "team": 1 }])).unwrap();
        let g = play(&r, &["e2e4", "e7e5", "g1f3"]);
        assert_eq!(g.outcome(), Outcome::Ongoing);
        let g = play(&r, &["e2e4", "e7e5", "g1f3", "b8c6"]);
        assert_eq!(g.outcome(), Outcome::Win { team: 1, reason: "special rule".into() }, "Black survived two moves");

        let r = board_with(serde_json::json!([{ "when": { "type": "always" }, "then": { "type": "fog", "squares": ["a8", "b8"] }, "team": 0 }])).unwrap();
        assert_eq!(r.rule_fog(0).unwrap().iter().filter(|&&x| x).count(), 2);
        assert!(r.rule_fog(1).is_none());
    }

    #[test]
    fn bad_rules_are_refused_with_a_reason() {
        let e = board_with(serde_json::json!([{ "when": { "type": "moves" }, "then": { "type": "forbid", "squares": ["e4"] } }])).unwrap_err();
        assert!(e.contains("always"), "{e}");
        let e = board_with(serde_json::json!([{ "when": { "type": "moves" }, "then": { "type": "explode" } }])).unwrap_err();
        assert!(e.contains("capture condition"), "{e}");
        let e = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["z9"] }, "then": { "type": "win" } }])).unwrap_err();
        assert!(e.contains("bad rule square"), "{e}");
        let e = board_with(serde_json::json!([{ "when": { "type": "moves" }, "then": { "type": "transform", "into": "king" } }])).unwrap_err();
        assert!(e.contains("royal"), "{e}");
        assert!(board_with(serde_json::json!([{ "when": { "type": "nope" }, "then": { "type": "win" } }])).is_err());
    }

    #[test]
    fn effects_transform_spawn_explode_remove_freeze_clone() {
        let r = board_with(serde_json::json!([
            { "when": { "type": "reachRank", "rank": 4 }, "then": { "type": "transform", "into": "knight" }, "piece": "pawn" },
            { "when": { "type": "castle" }, "then": { "type": "spawn", "piece": "queen", "square": "e3" } },
        ]))
        .unwrap();
        let g = play(&r, &["e2e4"]);
        let p = g.current().cells[r.parse_sq("e4").unwrap()];
        assert_eq!(r.kinds[p.k()].desc.id, "knight");
        let g = play(&r, &["g1f3", "a7a6", "g2g3", "a6a5", "f1g2", "b7b6", "e1g1"]);
        let q = g.current().cells[r.parse_sq("e3").unwrap()];
        assert_eq!((r.kinds[q.k()].desc.id.as_str(), q.team), ("queen", 0));

        let r = board_with(serde_json::json!([{ "when": { "type": "capture" }, "then": { "type": "explode" } }])).unwrap();
        let g = play(&r, &["e2e4", "d7d5", "e4d5"]);
        assert!(g.current().cells[r.parse_sq("d5").unwrap()].is_empty());
        let r = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["h3"] }, "then": { "type": "remove" } }])).unwrap();
        let g = play(&r, &["g1h3"]);
        assert_eq!(r.piece_count(g.current(), 0), 15);
        let r = board_with(serde_json::json!([{ "when": { "type": "captured" }, "then": { "type": "cloneCaptured" }, "piece": "pawn" }])).unwrap();
        let g = play(&r, &["e2e4", "d7d5", "e4d5"]);
        assert_eq!(r.piece_count(g.current(), 0), 17);
        let r = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["e6"] }, "then": { "type": "freeze" } }])).unwrap();
        let g = play(&r, &["e2e4", "a7a6", "e4e5", "a6a5", "e5e6"]);
        assert!(g.current().cells[r.parse_sq("d7").unwrap()].flags & F_FROZEN != 0);
        assert!(!g.legal().iter().any(|&m| r.uci(m) == "d7d6"), "frozen pawn skips a move");
    }

    #[test]
    fn portals_and_ice_move_the_piece_on() {
        let r = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["e4"] }, "then": { "type": "teleport", "square": "e5" } }])).unwrap();
        let g = play(&r, &["e2e4"]);
        assert!(g.current().cells[r.parse_sq("e4").unwrap()].is_empty());
        assert!(!g.current().cells[r.parse_sq("e5").unwrap()].is_empty(), "the pawn came out of the portal on e5");
        let r = board_with(serde_json::json!([{ "when": { "type": "reach", "squares": ["e3", "e4", "e5"] }, "then": { "type": "slide" } }])).unwrap();
        let g = play(&r, &["e2e3"]);
        assert!(!g.current().cells[r.parse_sq("e6").unwrap()].is_empty(), "the pawn slid over the ice to e6");
        // Sliding stops in front of a piece.
        let g = play(&r, &["a2a3", "e7e6", "e2e3"]);
        assert!(!g.current().cells[r.parse_sq("e5").unwrap()].is_empty());
        let e = board_with(serde_json::json!([{ "when": { "type": "moves" }, "then": { "type": "slide" } }])).unwrap_err();
        assert!(e.contains("slide"), "{e}");
    }
}
