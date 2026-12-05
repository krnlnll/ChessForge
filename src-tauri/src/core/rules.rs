//! Compiled rules + position + generic move generation.
//! Nothing here knows about "8x8" or specific pieces: everything is read from
//! the compiled descriptors, so new pieces/boards need zero code changes.
use super::descriptor::CastlingMode;
use super::descriptor::*;
use std::collections::HashMap;

pub const MAX_CELLS: usize = 256;
pub const MAX_TEAMS: usize = 8;
/// Max piece kinds that can sit in a hand (Crazyhouse boards).
pub const HAND_KINDS: usize = 16;
/// `Move::from` value for a drop from the hand.
pub const DROP: u8 = 254;
pub const NO_SQ: u8 = 255;
/// `Move::from` value for placing the duck (Duck Chess).
pub const DUCK: u8 = 253;

pub const F_MOVED: u8 = 1;
pub const F_FROZEN: u8 = 2;

pub const M_CAPTURE: u8 = 1;
pub const M_EP: u8 = 2;
pub const M_DOUBLE: u8 = 4;
pub const M_CASTLE: u8 = 8;
pub const M_DROP: u8 = 16;
pub const M_DUCK: u8 = 32;
/// Piece flag: promoted (reverts to the promoting kind when captured with drops).
pub const F_PROMOTED: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Piece {
    /// 0 = empty, otherwise kind index + 1.
    pub kind: u8,
    pub team: u8,
    pub flags: u8,
}

impl Piece {
    pub const EMPTY: Piece = Piece { kind: 0, team: 0, flags: 0 };
    #[inline]
    pub fn is_empty(self) -> bool {
        self.kind == 0
    }
    #[inline]
    pub fn k(self) -> usize {
        self.kind as usize - 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    /// Promotion kind index + 1, or 0.
    pub promo: u8,
    pub flags: u8,
}

impl Move {
    pub const NULL: Move = Move { from: 0, to: 0, promo: 0, flags: 0 };
    #[inline]
    pub fn is_capture(self) -> bool {
        self.flags & (M_CAPTURE | M_EP) != 0
    }
    #[inline]
    pub fn is_null(self) -> bool {
        self.from == self.to
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Position {
    pub cells: [Piece; MAX_CELLS],
    pub side: u8,
    /// Bitmask of teams still in the game.
    pub alive: u8,
    /// (target square, square of the piece that may be captured).
    pub ep: Option<(u8, u8)>,
    pub halfmove: u16,
    pub fullmove: u16,
    pub hash: u64,
    pub royal: [u8; MAX_TEAMS],
    /// Checks given per team (Three-check).
    pub checks: [u8; MAX_TEAMS],
    /// Pieces in hand per team and kind (Crazyhouse; 2-team boards only).
    pub hand: [[u8; HAND_KINDS]; 2],
    /// Duck Chess: the duck's cell (NO_SQ before the first placement).
    pub duck: u8,
    /// Duck Chess: the side to move has moved and must now place the duck.
    pub duck_due: bool,
    /// Custom rules: 0 = no verdict, team + 1 = that team won, 255 = drawn.
    pub ruled: u8,
    /// Custom rules: this side is on an extra move (no second one in a row).
    pub bonus: bool,
}

#[derive(Debug, Clone)]
pub struct CPattern {
    pub rider: bool,
    /// Board-frame offsets per team.
    pub offs: Vec<Vec<(i32, i32)>>,
    pub min: u32,
    pub max: u32,
    pub can_move: bool,
    pub can_capture: bool,
    pub jumps: bool,
    pub first_move_only: bool,
    pub from_rank: Option<i32>,
    pub double_step: bool,
    pub en_passant: bool,
}

#[derive(Debug, Clone)]
pub struct Kind {
    pub desc: PieceDesc,
    pub value: i32,
    pub patterns: Vec<CPattern>,
    pub tracks_moved: bool,
    /// Game-phase weight for tapered eval (minor 1, rook 2, queen 4).
    pub phase: i32,
}

#[derive(Debug, Clone)]
pub struct Team {
    pub name: String,
    pub color: String,
    pub fwd: (i32, i32),
    pub right: (i32, i32),
}

#[derive(Debug, Clone)]
pub struct Rules {
    pub board: BoardDesc,
    pub w: i32,
    pub h: i32,
    pub active: Vec<bool>,
    pub teams: Vec<Team>,
    pub kinds: Vec<Kind>,
    pub promo_kinds: Vec<u8>,
    pub promo_rank: Vec<i32>,
    pub start: Position,
    pub has_freeze: bool,
    /// True for plain 8x8 standard chess: FEN + external UCI engines allowed.
    pub standard: bool,
    zob: Vec<u64>,
    z_side: Vec<u64>,
    z_ep: Vec<u64>,
    z_alive: Vec<u64>,
    z_checks: Vec<u64>,
    z_hand: Vec<u64>,
    z_duck: Vec<u64>,
    z_rule: Vec<u64>,
    /// Compiled custom rules, standing "forbid" cells per team, check counting.
    pub custom: Vec<super::custom::CRule>,
    pub forbid: Vec<Vec<bool>>,
    pub count_checks: bool,
    /// King of the Hill goal cells and each cell's king-distance to the nearest goal.
    pub goal: Vec<bool>,
    pub goal_dist: Vec<i32>,
    /// Per team: (kind, pattern) pairs able to capture, for reverse attack lookup.
    attackers: Vec<Vec<(u8, u16)>>,
    /// Hex boards: each cell's team-frame rank per team (empty on square boards).
    pub rank_tab: Vec<Vec<i32>>,
    /// Per team: starts with a royal piece. Teams without one (Horde's pawns)
    /// are eliminated when they have no pieces left instead.
    pub royal_team: Vec<bool>,
}

/// Card chess: the card the side to move holds this turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Card {
    /// No effect.
    Calm,
    /// Move again (not after giving check, never twice in a row).
    Double,
    /// Enemy pieces next to the piece you moved skip their next move.
    Freeze,
    /// Any of your pawns may step two cells forward (both empty).
    Rush,
    /// Your king may move two cells in a straight line (both empty, no capture).
    Sprint,
}

const KING_DIRS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn expand(offs: &[[i32; 2]], sym: Symmetry) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for &[a, b] in offs {
        let cands: Vec<(i32, i32)> = match sym {
            Symmetry::None => vec![(a, b)],
            Symmetry::Mirror => vec![(a, b), (-a, b)],
            Symmetry::All => vec![(a, b), (-a, b), (a, -b), (-a, -b), (b, a), (-b, a), (b, -a), (-b, -a)],
        };
        for c in cands {
            if c != (0, 0) && !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

impl Rules {
    /// Compile a board + the piece catalog into rules. `pieces` may contain more
    /// pieces than the board uses.
    pub fn compile(board: &BoardDesc, pieces: &[PieceDesc]) -> Result<Rules, String> {
        let (w, h) = (board.width as i32, board.height as i32);
        if w < 2 || h < 2 || (w * h) as usize > MAX_CELLS || w > 26 {
            return Err(format!("board {}: size {}x{} unsupported (max 256 cells, 26 files)", board.id, w, h));
        }
        let nt = board.teams.len();
        if !(2..=MAX_TEAMS).contains(&nt) {
            return Err(format!("board {}: needs 2..=8 teams", board.id));
        }
        if nt > 2 && board.royal_rule == RoyalRule::Checkmate {
            return Err(format!("board {}: boards with more than 2 teams must use royalRule \"capture\"", board.id));
        }
        if board.layout.len() != h as usize {
            return Err(format!("board {}: layout has {} rows, expected {}", board.id, board.layout.len(), h));
        }
        let teams: Vec<Team> = board
            .teams
            .iter()
            .map(|t| {
                let (fwd, right) = if board.hex {
                    // Axial coordinates: a 60° turn maps (q, r) to (-r, q + r).
                    let turn = |mut v: (i32, i32)| {
                        for _ in 0..t.turn % 6 {
                            v = (-v.1, v.0 + v.1);
                        }
                        v
                    };
                    (turn((0, 1)), turn((1, 0)))
                } else {
                    match t.forward {
                        Facing::North => ((0, 1), (1, 0)),
                        Facing::South => ((0, -1), (-1, 0)),
                        Facing::East => ((1, 0), (0, -1)),
                        Facing::West => ((-1, 0), (0, 1)),
                    }
                };
                Team { name: t.name.clone(), color: t.color.clone(), fwd, right }
            })
            .collect();

        let by_id: HashMap<&str, &PieceDesc> = pieces.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut kinds: Vec<Kind> = Vec::new();
        let mut kind_of: HashMap<String, u8> = HashMap::new();
        let mut add_kind = |id: &str, kinds: &mut Vec<Kind>| -> Result<u8, String> {
            if let Some(&k) = kind_of.get(id) {
                return Ok(k);
            }
            let d = *by_id.get(id).ok_or_else(|| format!("board {}: unknown piece '{}'", board.id, id))?;
            if board.hex && d.moves.iter().any(|p| p.symmetry != Symmetry::None) {
                return Err(format!("board {}: piece '{}' uses square symmetry; hex boards need explicit offsets", board.id, id));
            }
            if kinds.len() >= 254 {
                return Err("too many piece kinds".into());
            }
            let patterns = d
                .moves
                .iter()
                .map(|p| {
                    let base = expand(&p.offsets, p.symmetry);
                    let offs = teams
                        .iter()
                        .map(|t| base.iter().map(|&(dx, dy)| (dx * t.right.0 + dy * t.fwd.0, dx * t.right.1 + dy * t.fwd.1)).collect())
                        .collect();
                    let rider = p.kind == PatternKind::Rider;
                    CPattern {
                        rider,
                        offs,
                        min: if rider { p.min_steps.max(1) } else { 1 },
                        max: if rider { p.max_steps.unwrap_or(64) } else { 1 },
                        can_move: p.mode != MoveMode::Capture,
                        can_capture: p.mode != MoveMode::Move,
                        jumps: p.jumps,
                        first_move_only: p.first_move_only,
                        from_rank: p.from_rank.map(|r| r as i32),
                        double_step: p.double_step,
                        en_passant: p.en_passant,
                    }
                })
                .collect::<Vec<_>>();
            let tracks_moved = d.castles || d.castle_partner || patterns.iter().any(|p| p.first_move_only);
            let value = *board.piece_values.get(id).unwrap_or(&d.value);
            let phase = match d.role {
                Role::Pawn | Role::King => 0,
                Role::Knight | Role::Bishop => 1,
                Role::Rook => 2,
                Role::Queen => 4,
                Role::Other => ((value + 150) / 300).clamp(0, 4),
            };
            let phase = if d.royal { 0 } else { phase };
            kinds.push(Kind { desc: d.clone(), value, patterns, tracks_moved, phase });
            let k = kinds.len() as u8 - 1;
            kind_of.insert(id.to_string(), k);
            Ok(k)
        };

        // Parse layout.
        let ncell = (w * h) as usize;
        let mut active = vec![true; ncell];
        let mut placed: Vec<(usize, u8, u8)> = Vec::new();
        for (row, line) in board.layout.iter().enumerate() {
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.len() != w as usize {
                return Err(format!("board {}: layout row {} has {} cells, expected {}", board.id, row, toks.len(), w));
            }
            let y = h - 1 - row as i32;
            for (x, tok) in toks.iter().enumerate() {
                let idx = (y * w + x as i32) as usize;
                match *tok {
                    "." => {}
                    "#" => active[idx] = false,
                    t => {
                        let split = t.find(|c: char| c.is_ascii_digit()).ok_or_else(|| format!("board {}: bad token '{}'", board.id, t))?;
                        let (sym, team) = t.split_at(split);
                        let team: usize = team.parse().map_err(|_| format!("board {}: bad team in '{}'", board.id, t))?;
                        if team >= nt {
                            return Err(format!("board {}: team {} out of range in '{}'", board.id, team, t));
                        }
                        let id = board
                            .legend
                            .get(sym)
                            .cloned()
                            .or_else(|| pieces.iter().find(|p| p.symbol == sym).map(|p| p.id.clone()))
                            .ok_or_else(|| format!("board {}: no piece with symbol '{}'", board.id, sym))?;
                        let k = add_kind(&id, &mut kinds)?;
                        placed.push((idx, k, team as u8));
                    }
                }
            }
        }
        let mut promo_kinds = Vec::new();
        for id in &board.promotion_to {
            promo_kinds.push(add_kind(id, &mut kinds)? + 1);
        }
        drop(add_kind);

        // At most one royal per team. A team without one (Horde's pawns, every
        // Antichess team) loses by having no pieces left instead (wins, in Antichess);
        // that needs exactly two teams, and Antichess needs no royal at all.
        let royals: Vec<usize> = (0..nt).map(|t| placed.iter().filter(|p| p.2 as usize == t && kinds[p.1 as usize].desc.royal).count()).collect();
        for (t, &n) in royals.iter().enumerate() {
            if n > 1 || (n == 0 && nt != 2) {
                return Err(format!("board {}: team {} must have exactly one royal piece (has {})", board.id, t, n));
            }
        }
        if board.antichess && royals.iter().any(|&n| n > 0) {
            return Err(format!("board {}: antichess boards have no royal pieces (use the commoner king)", board.id));
        }

        // Variant rules need 2 teams; most are defined in terms of checkmate royals,
        // except Antichess and Fog of war, which need capturable kings.
        let capture_variant = board.antichess || board.fog || board.duck;
        let rule_ok = if capture_variant { board.royal_rule == RoyalRule::Capture } else { board.royal_rule == RoyalRule::Checkmate };
        if board.is_variant_ruleset() && (nt != 2 || !rule_ok) {
            return Err(format!("board {}: variant rules need 2 teams and royalRule \"{}\"", board.id, if capture_variant { "capture" } else { "checkmate" }));
        }
        if board.cards && (board.drops || board.duck || board.fog) {
            return Err(format!("board {}: card chess cannot be mixed with drops, the duck or fog", board.id));
        }
        if board.duck && (ncell > NO_SQ as usize || board.drops) {
            return Err(format!("board {}: duck boards need at most 255 cells and no drops", board.id));
        }
        if board.drops && kinds.len() > HAND_KINDS {
            return Err(format!("board {}: drop boards support at most {} piece kinds", board.id, HAND_KINDS));
        }
        let mut goal = vec![false; ncell];
        for sq in &board.goal_squares {
            let b = sq.as_bytes();
            let x = b.first().map(|c| *c as i32 - b'a' as i32).unwrap_or(-1);
            let y = sq.get(1..).and_then(|n| n.parse::<i32>().ok()).unwrap_or(0) - 1;
            if !(0..w).contains(&x) || !(0..h).contains(&y) || !active[(y * w + x) as usize] {
                return Err(format!("board {}: bad goal square '{}'", board.id, sq));
            }
            goal[(y * w + x) as usize] = true;
        }
        let goal_dist = (0..ncell)
            .map(|c| {
                let (x, y) = ((c as i32) % w, (c as i32) / w);
                (0..ncell).filter(|&g| goal[g]).map(|g| ((g as i32 % w) - x).abs().max(((g as i32 / w) - y).abs())).min().unwrap_or(0)
            })
            .collect();

        // Hex: rank = the cell's forward coordinate in the team's frame, 0 on its home edge.
        let rank_tab: Vec<Vec<i32>> = if board.hex {
            teams
                .iter()
                .map(|t| {
                    let det = t.right.0 * t.fwd.1 - t.right.1 * t.fwd.0;
                    let b: Vec<i32> = (0..ncell as i32).map(|c| (t.right.0 * (c / w) - t.right.1 * (c % w)) / det).collect();
                    let min = (0..ncell).filter(|&c| active[c]).map(|c| b[c]).min().unwrap_or(0);
                    b.iter().map(|v| v - min).collect()
                })
                .collect()
        } else {
            vec![]
        };
        let promo_rank = teams
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let far = match rank_tab.get(i) {
                    Some(tab) => (0..ncell).filter(|&c| active[c]).map(|c| tab[c]).max().unwrap_or(0),
                    None => (if t.fwd.0 == 0 { h } else { w }) - 1,
                };
                board.promotion_rank.map(|r| r as i32).unwrap_or(far)
            })
            .collect();

        let nk = kinds.len();
        let mut seed = 0x5EED_C0FF_EE15_u64 ^ (w as u64) << 8 ^ (h as u64) << 16 ^ (nt as u64) << 24;
        let zob = (0..ncell * nk * nt * 4).map(|_| splitmix(&mut seed)).collect();
        let z_side = (0..nt).map(|_| splitmix(&mut seed)).collect();
        let z_ep = (0..ncell).map(|_| splitmix(&mut seed)).collect();
        let z_alive = (0..nt).map(|_| splitmix(&mut seed)).collect();
        let z_checks = (0..nt * 16).map(|_| splitmix(&mut seed)).collect();
        let z_hand = (0..2 * HAND_KINDS * 64).map(|_| splitmix(&mut seed)).collect();
        // One key per duck cell, plus one for "duck placement due".
        let z_duck = (0..=ncell).map(|_| splitmix(&mut seed)).collect();
        // Rule verdict (0..=8 teams, 9 = draw) and the extra-move flag (10).
        let z_rule = (0..11).map(|_| splitmix(&mut seed)).collect();

        let attackers = (0..nt)
            .map(|_| {
                let mut v = Vec::new();
                for (k, kind) in kinds.iter().enumerate() {
                    // Atomic: royal pieces never capture, so they never give check.
                    if board.atomic && kind.desc.royal {
                        continue;
                    }
                    for (pi, p) in kind.patterns.iter().enumerate() {
                        if p.can_capture {
                            v.push((k as u8, pi as u16));
                        }
                    }
                }
                v
            })
            .collect();

        let custom = super::custom::compile(board, &kinds, w, h, &active, nt)?;
        let forbid = (0..nt)
            .map(|t| {
                let mut m = vec![false; ncell];
                for r in custom.iter().filter(|r| matches!(r.then, super::custom::CThen::Forbid) && r.team.is_none_or(|x| x == t)) {
                    for (c, &f) in r.mask.iter().enumerate() {
                        m[c] |= f;
                    }
                }
                m
            })
            .collect();
        let count_checks = board.checks_to_win.is_some() || custom.iter().any(|r| matches!(r.when, super::custom::CWhen::Checks(_)));
        let has_freeze = board.cards || kinds.iter().any(|k| k.desc.on_capture == CaptureEffect::Freeze) || custom.iter().any(|r| matches!(r.then, super::custom::CThen::Freeze));
        let std_ids = ["pawn", "knight", "bishop", "rook", "queen", "king"];
        let standard = w == 8
            && h == 8
            && nt == 2
            && board.royal_rule == RoyalRule::Checkmate
            && kinds.iter().all(|k| std_ids.contains(&k.desc.id.as_str()))
            && active.iter().all(|&a| a)
            && kinds.iter().any(|k| k.desc.castles)
            && !board.is_variant_ruleset();

        let mut rules = Rules {
            board: board.clone(),
            w,
            h,
            active,
            teams,
            kinds,
            promo_kinds,
            promo_rank,
            start: Position {
                cells: [Piece::EMPTY; MAX_CELLS],
                side: 0,
                alive: ((1u16 << nt) - 1) as u8,
                ep: None,
                halfmove: 0,
                fullmove: 1,
                hash: 0,
                royal: [NO_SQ; MAX_TEAMS],
                checks: [0; MAX_TEAMS],
                hand: [[0; HAND_KINDS]; 2],
                duck: NO_SQ,
                duck_due: false,
                ruled: 0,
                bonus: false,
            },
            has_freeze,
            standard,
            zob,
            z_side,
            z_ep,
            z_alive,
            z_checks,
            z_hand,
            z_duck,
            z_rule,
            custom,
            forbid,
            count_checks,
            goal,
            goal_dist,
            attackers,
            rank_tab,
            royal_team: vec![],
        };
        let mut pos = rules.start;
        for (idx, k, t) in placed {
            rules.set(&mut pos, idx, Piece { kind: k + 1, team: t, flags: 0 });
        }
        pos.hash ^= rules.z_side[0];
        for t in 0..nt {
            pos.hash ^= rules.z_alive[t];
        }
        rules.start = pos;
        rules.royal_team = (0..nt).map(|t| pos.royal[t] != NO_SQ).collect();
        Ok(rules)
    }

    pub fn n_teams(&self) -> usize {
        self.teams.len()
    }
    pub fn n_cells(&self) -> usize {
        (self.w * self.h) as usize
    }
    #[inline]
    pub fn xy(&self, idx: usize) -> (i32, i32) {
        (idx as i32 % self.w, idx as i32 / self.w)
    }
    #[inline]
    pub fn cell(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        let i = (y * self.w + x) as usize;
        if self.active[i] {
            Some(i)
        } else {
            None
        }
    }
    /// Team-frame rank of a cell (0 = that team's back edge).
    #[inline]
    pub fn rank(&self, team: usize, idx: usize) -> i32 {
        if let Some(tab) = self.rank_tab.get(team) {
            return tab[idx];
        }
        let (x, y) = self.xy(idx);
        match self.teams[team].fwd {
            (0, 1) => y,
            (0, -1) => self.h - 1 - y,
            (1, 0) => x,
            _ => self.w - 1 - x,
        }
    }
    /// Card chess: the card is drawn from the position itself (its hash), so the
    /// same position always holds the same card: replays, repetition and the
    /// engine's search all agree, and nobody can see a future card.
    pub fn card(&self, pos: &Position) -> Option<Card> {
        if !self.board.cards || pos.bonus {
            return None;
        }
        let mut st = pos.hash ^ 0xCA4D_5EED;
        Some(match splitmix(&mut st) % 6 {
            0 | 1 => Card::Calm,
            2 => Card::Double,
            3 => Card::Freeze,
            4 => Card::Rush,
            _ => Card::Sprint,
        })
    }

    pub fn kind(&self, p: Piece) -> &Kind {
        &self.kinds[p.k()]
    }
    pub fn kind_by_id(&self, id: &str) -> Option<u8> {
        self.kinds.iter().position(|k| k.desc.id == id).map(|k| k as u8)
    }

    #[inline]
    fn zkey(&self, idx: usize, p: Piece) -> u64 {
        let kind = &self.kinds[p.k()];
        let st = (((p.flags & F_MOVED != 0) && kind.tracks_moved) as usize) | (((p.flags & F_FROZEN != 0) as usize) << 1);
        self.zob[((idx * self.kinds.len() + p.k()) * self.teams.len() + p.team as usize) * 4 + st]
    }

    /// The only way cells change: keeps hash and royal squares in sync.
    #[inline]
    pub fn set(&self, pos: &mut Position, idx: usize, p: Piece) {
        let old = pos.cells[idx];
        if !old.is_empty() {
            pos.hash ^= self.zkey(idx, old);
            if self.kinds[old.k()].desc.royal && pos.royal[old.team as usize] == idx as u8 {
                pos.royal[old.team as usize] = NO_SQ;
            }
        }
        if !p.is_empty() {
            pos.hash ^= self.zkey(idx, p);
            if self.kinds[p.k()].desc.royal {
                pos.royal[p.team as usize] = idx as u8;
            }
        }
        pos.cells[idx] = p;
    }

    fn set_ep(&self, pos: &mut Position, ep: Option<(u8, u8)>) {
        if let Some((t, _)) = pos.ep {
            pos.hash ^= self.z_ep[t as usize];
        }
        if let Some((t, _)) = ep {
            pos.hash ^= self.z_ep[t as usize];
        }
        pos.ep = ep;
    }

    #[inline]
    fn hand_key(&self, team: usize, k: usize, n: u8) -> u64 {
        if n == 0 { 0 } else { self.z_hand[(team * HAND_KINDS + k) * 64 + (n as usize).min(63)] }
    }

    /// Change the count of kind `k` in `team`'s hand (keeps the hash in sync).
    pub fn set_hand(&self, pos: &mut Position, team: usize, k: usize, n: u8) {
        let old = pos.hand[team][k];
        pos.hash ^= self.hand_key(team, k, old) ^ self.hand_key(team, k, n);
        pos.hand[team][k] = n;
    }

    fn set_checks(&self, pos: &mut Position, team: usize, n: u8) {
        let key = |c: u8| if c == 0 { 0 } else { self.z_checks[team * 16 + (c as usize).min(15)] };
        pos.hash ^= key(pos.checks[team]) ^ key(n);
        pos.checks[team] = n;
    }

    pub fn has_goal(&self) -> bool {
        !self.board.goal_squares.is_empty()
    }

    /// A variant-specific win in `pos`: (winning team, reason).
    pub fn variant_winner(&self, pos: &Position) -> Option<(usize, &'static str)> {
        if pos.ruled != 0 && pos.ruled != super::custom::RULED_DRAW {
            return Some((pos.ruled as usize - 1, "special rule"));
        }
        if self.board.antichess {
            if let Some(t) = (0..self.n_teams()).find(|&t| self.alive(pos, t) && self.piece_count(pos, t) == 0) {
                return Some((t, "lost all pieces"));
            }
        }
        if self.board.goal_race && self.n_teams() == 2 {
            let on = |t: usize| pos.royal[t] != NO_SQ && self.goal[pos.royal[t] as usize];
            return match (on(0), on(1)) {
                (true, true) => None, // a draw (see `goal_race_draw`)
                (false, true) => Some((1, "king of the hill")),
                (true, false) => {
                    // Team 1 still has one move to reach the goal too.
                    let reply_reaches = pos.side == 1 && self.legal_moves(pos).iter().any(|m| m.from == pos.royal[1] && self.goal[m.to as usize]);
                    if reply_reaches { None } else { Some((0, "king of the hill")) }
                }
                (false, false) => None,
            };
        }
        if let Some(n) = self.board.checks_to_win {
            if let Some(t) = (0..self.n_teams()).find(|&t| pos.checks[t] >= n) {
                return Some((t, "three checks"));
            }
        }
        if self.has_goal() {
            for t in 0..self.n_teams() {
                let r = pos.royal[t];
                if self.alive(pos, t) && r != NO_SQ && self.goal[r as usize] {
                    return Some((t, "king of the hill"));
                }
            }
        }
        None
    }

    /// Racing Kings: both kings stand on the goal (team 1 caught up): a draw.
    pub fn goal_race_draw(&self, pos: &Position) -> bool {
        self.board.goal_race && (0..2).all(|t| pos.royal[t] != NO_SQ && self.goal[pos.royal[t] as usize])
    }

    /// Fog of war: the cells `team` can see — its own pieces and every square
    /// they could move to (pawns see diagonals only where they could capture).
    pub fn visible(&self, pos: &Position, team: usize) -> Vec<bool> {
        let mut seen = vec![false; self.n_cells()];
        let mut as_team = *pos;
        as_team.side = team as u8;
        let mut moves = Vec::new();
        self.pseudo_moves(&as_team, &mut moves);
        for c in 0..self.n_cells() {
            let p = pos.cells[c];
            if !p.is_empty() && p.team as usize == team {
                seen[c] = true;
            }
        }
        for m in moves {
            seen[m.to as usize] = true;
        }
        seen
    }

    pub fn piece_count(&self, pos: &Position, team: usize) -> usize {
        (0..self.n_cells()).filter(|&c| !pos.cells[c].is_empty() && pos.cells[c].team as usize == team).count()
    }

    /// After team `me` moved into `child`: is that move illegal (own royal exposed)?
    pub fn illegal_after(&self, child: &Position, me: usize) -> bool {
        if self.board.royal_rule != RoyalRule::Checkmate {
            return false;
        }
        if self.board.no_checks {
            // Racing Kings: nobody may be in check after a move.
            return (0..self.n_teams()).any(|t| self.alive(child, t) && self.in_check(child, t));
        }
        if self.board.atomic {
            if child.royal[me] == NO_SQ {
                return true; // exploded its own royal
            }
            if self.alive_count(child) == 1 {
                return false; // exploded the enemy royal: game won
            }
            // Adjacent royals: no capture can reach ours without exploding theirs.
            let mine = child.royal[me] as usize;
            let (x, y) = self.xy(mine);
            if (0..self.n_teams()).any(|t| t != me && child.royal[t] != NO_SQ && {
                let (ex, ey) = self.xy(child.royal[t] as usize);
                (ex - x).abs() <= 1 && (ey - y).abs() <= 1
            }) {
                return false;
            }
        }
        self.in_check(child, me)
    }

    /// Engine only, never a game move: hand the turn to team `t` (no en passant).
    /// Used by null-move pruning (pass) and the 3+ player best-reply search.
    pub fn force_side(&self, pos: &mut Position, t: usize) {
        self.set_ep(pos, None);
        pos.hash ^= self.z_side[pos.side as usize];
        pos.side = t as u8;
        pos.hash ^= self.z_side[t];
    }

    pub fn side_key(&self, t: usize) -> u64 {
        self.z_side[t]
    }
    pub fn ep_key(&self, sq: usize) -> u64 {
        self.z_ep[sq]
    }

    #[inline]
    pub fn alive(&self, pos: &Position, t: usize) -> bool {
        pos.alive & (1 << t) != 0
    }

    pub fn alive_count(&self, pos: &Position) -> u32 {
        pos.alive.count_ones()
    }

    /// Next living team after `t` in turn order.
    pub fn next_team(&self, pos: &Position, t: usize) -> usize {
        let n = self.n_teams();
        for i in 1..=n {
            let c = (t + i) % n;
            if self.alive(pos, c) {
                return c;
            }
        }
        t
    }

    fn pattern_ok(&self, pat: &CPattern, p: Piece, idx: usize) -> bool {
        if pat.first_move_only && p.flags & F_MOVED != 0 {
            return false;
        }
        if let Some(r) = pat.from_rank {
            if self.rank(p.team as usize, idx) != r {
                return false;
            }
        }
        true
    }

    /// Straight-line path between two cells is empty (exclusive of both ends).
    fn path_clear(&self, pos: &Position, from: usize, dx: i32, dy: i32) -> bool {
        let g = gcd(dx.abs(), dy.abs());
        if g <= 1 || !(dx == 0 || dy == 0 || dx.abs() == dy.abs()) {
            return true;
        }
        let (sx, sy) = (dx / g, dy / g);
        let (x, y) = self.xy(from);
        for s in 1..g {
            match self.cell(x + sx * s, y + sy * s) {
                Some(c) if pos.cells[c].is_empty() && c != pos.duck as usize => {}
                _ => return false,
            }
        }
        true
    }

    /// Is `sq` attacked by any piece of team `by`?
    pub fn attacked_by(&self, pos: &Position, sq: usize, by: usize) -> bool {
        let (x, y) = self.xy(sq);
        for &(k, pi) in &self.attackers[by] {
            let pat = &self.kinds[k as usize].patterns[pi as usize];
            for &(dx, dy) in &pat.offs[by] {
                if pat.rider {
                    for s in 1..=pat.max as i32 {
                        let Some(c) = self.cell(x - dx * s, y - dy * s) else { break };
                        if c == pos.duck as usize {
                            break;
                        }
                        let p = pos.cells[c];
                        if p.is_empty() {
                            continue;
                        }
                        if p.kind == k + 1 && p.team as usize == by && s as u32 >= pat.min && p.flags & F_FROZEN == 0 && self.pattern_ok(pat, p, c) {
                            return true;
                        }
                        break;
                    }
                } else if let Some(c) = self.cell(x - dx, y - dy) {
                    let p = pos.cells[c];
                    if p.kind == k + 1
                        && p.team as usize == by
                        && p.flags & F_FROZEN == 0
                        && self.pattern_ok(pat, p, c)
                        && (pat.jumps || self.path_clear(pos, c, dx, dy))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The cheapest piece of team `by` that attacks `sq`: (its cell, its value).
    /// Royal pieces count as the most valuable (they capture last in an exchange).
    pub fn least_attacker(&self, pos: &Position, sq: usize, by: usize) -> Option<(usize, i32)> {
        let (x, y) = self.xy(sq);
        let mut best: Option<(usize, i32)> = None;
        let val = |k: usize| if self.kinds[k].desc.royal { 100_000 } else { self.kinds[k].value };
        for &(k, pi) in &self.attackers[by] {
            let v = val(k as usize);
            if best.is_some_and(|b| b.1 <= v) {
                continue;
            }
            let pat = &self.kinds[k as usize].patterns[pi as usize];
            for &(dx, dy) in &pat.offs[by] {
                let hit = if pat.rider {
                    let mut found = None;
                    for s in 1..=pat.max as i32 {
                        let Some(c) = self.cell(x - dx * s, y - dy * s) else { break };
                        if c == pos.duck as usize {
                            break;
                        }
                        let p = pos.cells[c];
                        if p.is_empty() {
                            continue;
                        }
                        if p.kind == k + 1 && p.team as usize == by && s as u32 >= pat.min && p.flags & F_FROZEN == 0 && self.pattern_ok(pat, p, c) {
                            found = Some(c);
                        }
                        break;
                    }
                    found
                } else {
                    self.cell(x - dx, y - dy).filter(|&c| {
                        let p = pos.cells[c];
                        p.kind == k + 1 && p.team as usize == by && p.flags & F_FROZEN == 0 && self.pattern_ok(pat, p, c) && (pat.jumps || self.path_clear(pos, c, dx, dy))
                    })
                };
                if let Some(c) = hit {
                    best = Some((c, v));
                    break;
                }
            }
        }
        best
    }

    pub fn attacked_by_enemy(&self, pos: &Position, sq: usize, me: usize) -> bool {
        (0..self.n_teams()).any(|t| t != me && self.alive(pos, t) && self.attacked_by(pos, sq, t))
    }

    pub fn in_check(&self, pos: &Position, team: usize) -> bool {
        let r = pos.royal[team];
        r != NO_SQ && self.attacked_by_enemy(pos, r as usize, team)
    }

    fn push_with_promo(&self, team: usize, from: usize, to: usize, flags: u8, promotes: bool, out: &mut Vec<Move>) {
        if !self.custom.is_empty() && self.forbidden(team, to) {
            return;
        }
        if promotes && !self.promo_kinds.is_empty() && self.rank(team, to) == self.promo_rank[team] {
            for &pk in &self.promo_kinds {
                out.push(Move { from: from as u8, to: to as u8, promo: pk, flags });
            }
        } else {
            out.push(Move { from: from as u8, to: to as u8, promo: 0, flags });
        }
    }

    /// Pseudo-legal moves for the side to move (appended to `out`).
    pub fn pseudo_moves(&self, pos: &Position, out: &mut Vec<Move>) {
        let team = pos.side as usize;
        if pos.duck_due {
            // Second half of a Duck Chess turn: move the duck to another empty cell.
            for c in 0..self.n_cells() {
                if self.active[c] && pos.cells[c].is_empty() && c != pos.duck as usize {
                    out.push(Move { from: DUCK, to: c as u8, promo: 0, flags: M_DUCK });
                }
            }
            return;
        }
        if self.board.drops && team < 2 {
            self.drop_moves(pos, team, out);
        }
        for from in 0..self.n_cells() {
            let p = pos.cells[from];
            if p.is_empty() || p.team as usize != team || p.flags & F_FROZEN != 0 {
                continue;
            }
            let start = out.len();
            self.piece_moves(pos, from, p, out);
            if out.len() - start > 1 && self.kinds[p.k()].patterns.len() > 1 {
                // Overlapping patterns may generate the same move twice.
                let seg = &mut out[start..];
                seg.sort_unstable_by_key(|m| (m.to, m.promo, m.flags));
                // Keep the highest-flag duplicate (en passant beats a plain move).
                let mut keep = start;
                for i in start..out.len() {
                    if keep > start && (out[i].to, out[i].promo) == (out[keep - 1].to, out[keep - 1].promo) {
                        out[keep - 1] = out[i];
                    } else {
                        out[keep] = out[i];
                        keep += 1;
                    }
                }
                out.truncate(keep);
            }
        }
        // Antichess: if any capture is possible, a capture must be made.
        if self.board.antichess && out.iter().any(|m| m.is_capture()) {
            out.retain(|m| m.is_capture());
        }
    }

    fn piece_moves(&self, pos: &Position, from: usize, p: Piece, out: &mut Vec<Move>) {
        let team = p.team as usize;
        let kind = &self.kinds[p.k()];
        let promotes = kind.desc.promotes;
        let no_capture = self.board.atomic && kind.desc.royal;
        let (x, y) = self.xy(from);
        for pat in &kind.patterns {
            if !self.pattern_ok(pat, p, from) {
                continue;
            }
            for &(dx, dy) in &pat.offs[team] {
                if pat.rider {
                    for s in 1..=pat.max as i32 {
                        let Some(c) = self.cell(x + dx * s, y + dy * s) else { break };
                        if c == pos.duck as usize {
                            break;
                        }
                        let t = pos.cells[c];
                        let reach = s as u32 >= pat.min;
                        if t.is_empty() {
                            if reach && pat.can_move {
                                let f = if pat.double_step && s >= 2 { M_DOUBLE } else { 0 };
                                self.push_with_promo(team, from, c, f, promotes, out);
                            }
                            if reach && pat.en_passant && pat.can_capture && pos.ep.map(|e| e.0 as usize) == Some(c) && self.ep_victim_enemy(pos, team) {
                                self.push_with_promo(team, from, c, M_EP, promotes, out);
                            }
                            continue;
                        }
                        if reach && pat.can_capture && !no_capture && t.team as usize != team {
                            self.push_with_promo(team, from, c, M_CAPTURE, promotes, out);
                        }
                        break;
                    }
                } else {
                    let Some(c) = self.cell(x + dx, y + dy) else { continue };
                    if c == pos.duck as usize || (!pat.jumps && !self.path_clear(pos, from, dx, dy)) {
                        continue;
                    }
                    let t = pos.cells[c];
                    if t.is_empty() {
                        if pat.can_move {
                            self.push_with_promo(team, from, c, 0, promotes, out);
                        }
                        if pat.en_passant && pat.can_capture && pos.ep.map(|e| e.0 as usize) == Some(c) && self.ep_victim_enemy(pos, team) {
                            self.push_with_promo(team, from, c, M_EP, promotes, out);
                        }
                    } else if pat.can_capture && !no_capture && t.team as usize != team {
                        self.push_with_promo(team, from, c, M_CAPTURE, promotes, out);
                    }
                }
            }
        }
        if kind.desc.castles && p.flags & F_MOVED == 0 {
            self.castle_moves(pos, from, team, out);
        }
        match self.card(pos) {
            Some(Card::Rush) if kind.desc.role == Role::Pawn => {
                let f = self.teams[team].fwd;
                self.card_step(pos, from, f, promotes, out);
            }
            Some(Card::Sprint) if kind.desc.royal => {
                for d in KING_DIRS {
                    self.card_step(pos, from, d, false, out);
                }
            }
            _ => {}
        }
    }

    /// Card move: two empty cells in direction `d` (skipped if already generated).
    fn card_step(&self, pos: &Position, from: usize, d: (i32, i32), promotes: bool, out: &mut Vec<Move>) {
        let (x, y) = self.xy(from);
        let free = |c: Option<usize>| c.filter(|&c| pos.cells[c].is_empty() && c != pos.duck as usize);
        if let (Some(_), Some(c)) = (free(self.cell(x + d.0, y + d.1)), free(self.cell(x + 2 * d.0, y + 2 * d.1))) {
            if !out.iter().any(|m| m.from as usize == from && m.to as usize == c) {
                self.push_with_promo(pos.side as usize, from, c, 0, promotes, out);
            }
        }
    }

    /// Crazyhouse drops: any piece in hand onto any empty cell; promoting pieces
    /// (pawns) never onto their first or promotion rank.
    fn drop_moves(&self, pos: &Position, team: usize, out: &mut Vec<Move>) {
        for (k, &n) in pos.hand[team].iter().enumerate().take(self.kinds.len()) {
            if n == 0 {
                continue;
            }
            let promotes = self.kinds[k].desc.promotes;
            for c in 0..self.n_cells() {
                if !self.active[c] || !pos.cells[c].is_empty() || c == pos.duck as usize || (!self.custom.is_empty() && self.forbidden(team, c)) {
                    continue;
                }
                if promotes {
                    let r = self.rank(team, c);
                    if r == 0 || r >= self.promo_rank[team] {
                        continue;
                    }
                }
                out.push(Move { from: DROP, to: c as u8, promo: k as u8 + 1, flags: M_DROP });
            }
        }
    }

    /// The kind a captured piece returns to the hand as (promoted pieces revert).
    pub fn hand_kind(&self, victim: Piece) -> usize {
        if victim.flags & F_PROMOTED != 0 {
            if let Some(k) = self.kinds.iter().position(|k| k.desc.promotes) {
                return k;
            }
        }
        victim.k()
    }

    /// Number of pseudo-legal targets of the piece on `from` (no allocation; for eval).
    pub fn mobility(&self, pos: &Position, from: usize) -> u32 {
        let p = pos.cells[from];
        let team = p.team as usize;
        let (x, y) = self.xy(from);
        let mut n = 0;
        for pat in &self.kinds[p.k()].patterns {
            if !self.pattern_ok(pat, p, from) {
                continue;
            }
            for &(dx, dy) in &pat.offs[team] {
                if pat.rider {
                    for s in 1..=pat.max as i32 {
                        let Some(c) = self.cell(x + dx * s, y + dy * s) else { break };
                        if c == pos.duck as usize {
                            break;
                        }
                        let t = pos.cells[c];
                        let reach = s as u32 >= pat.min;
                        if t.is_empty() {
                            n += (reach && pat.can_move) as u32;
                            continue;
                        }
                        n += (reach && pat.can_capture && t.team != p.team) as u32;
                        break;
                    }
                } else if let Some(c) = self.cell(x + dx, y + dy) {
                    if c == pos.duck as usize || (!pat.jumps && !self.path_clear(pos, from, dx, dy)) {
                        continue;
                    }
                    let t = pos.cells[c];
                    n += if t.is_empty() { pat.can_move as u32 } else { (pat.can_capture && t.team != p.team) as u32 };
                }
            }
        }
        n
    }

    fn ep_victim_enemy(&self, pos: &Position, team: usize) -> bool {
        pos.ep.map(|(_, v)| {
            let p = pos.cells[v as usize];
            !p.is_empty() && p.team as usize != team
        }) == Some(true)
    }

    /// Partner square for castling from `king` along lateral direction `d`.
    pub fn castle_partner(&self, pos: &Position, king: usize, d: (i32, i32), team: usize) -> Option<usize> {
        let (x, y) = self.xy(king);
        for s in 1..self.w.max(self.h) {
            let c = self.cell(x + d.0 * s, y + d.1 * s)?;
            if c == pos.duck as usize {
                return None;
            }
            let p = pos.cells[c];
            if p.is_empty() {
                continue;
            }
            let ok = p.team as usize == team && p.flags & F_MOVED == 0 && self.kinds[p.k()].desc.castle_partner && s >= 3;
            return if ok { Some(c) } else { None };
        }
        None
    }

    /// Fixed (Chess960) castling partner in direction `d`: the first piece met
    /// must be an unmoved own castle partner.
    fn fixed_partner(&self, pos: &Position, king: usize, d: (i32, i32), team: usize) -> Option<usize> {
        let (x, y) = self.xy(king);
        for s in 1..self.w {
            let c = self.cell(x + d.0 * s, y + d.1 * s)?;
            if c == pos.duck as usize {
                return None;
            }
            let p = pos.cells[c];
            if p.is_empty() {
                continue;
            }
            let ok = p.team as usize == team && p.flags & F_MOVED == 0 && self.kinds[p.k()].desc.castle_partner;
            return ok.then_some(c);
        }
        None
    }

    /// Fixed castling end squares (king, partner) for a castle toward `rook`:
    /// king on the g/c file, partner on the f/d file of the king's rank.
    pub fn fixed_castle_targets(&self, king: usize, rook: usize) -> Option<(usize, usize)> {
        let (kx, y) = self.xy(king);
        let (rx, _) = self.xy(rook);
        let (kt, rt) = if rx > kx { (self.w - 2, self.w - 3) } else { (2, 3) };
        Some((self.cell(kt, y)?, self.cell(rt, y)?))
    }

    fn fixed_castle_moves(&self, pos: &Position, king: usize, team: usize, out: &mut Vec<Move>) {
        if self.attacked_by_enemy(pos, king, team) {
            return;
        }
        let (kx, y) = self.xy(king);
        for d in [(1, 0), (-1, 0)] {
            let Some(rook) = self.fixed_partner(pos, king, d, team) else { continue };
            let Some((kt, rt)) = self.fixed_castle_targets(king, rook) else { continue };
            let (ktx, _) = self.xy(kt);
            let (rtx, _) = self.xy(rt);
            let (rx, _) = self.xy(rook);
            // Every square either piece crosses or lands on must be empty (they may pass each other).
            let span = |a: i32, b: i32| a.min(b)..=a.max(b);
            let clear = span(kx, ktx).chain(span(rx, rtx)).all(|x| {
                let c = self.cell(x, y);
                c.is_some_and(|c| c == king || c == rook || (pos.cells[c].is_empty() && c != pos.duck as usize))
            });
            // The king may not pass through or land on an attacked square.
            let safe = span(kx, ktx).all(|x| self.cell(x, y).is_some_and(|c| c == king || !self.attacked_by_enemy(pos, c, team)));
            if clear && safe {
                out.push(Move { from: king as u8, to: rook as u8, promo: 0, flags: M_CASTLE });
            }
        }
    }

    fn castle_moves(&self, pos: &Position, king: usize, team: usize, out: &mut Vec<Move>) {
        if self.board.castling == CastlingMode::Fixed {
            return self.fixed_castle_moves(pos, king, team, out);
        }
        let checkmate = self.board.royal_rule == RoyalRule::Checkmate;
        if checkmate && self.attacked_by_enemy(pos, king, team) {
            return;
        }
        let r = self.teams[team].right;
        let (x, y) = self.xy(king);
        for d in [r, (-r.0, -r.1)] {
            if self.castle_partner(pos, king, d, team).is_none() {
                continue;
            }
            let (Some(c1), Some(c2)) = (self.cell(x + d.0, y + d.1), self.cell(x + 2 * d.0, y + 2 * d.1)) else { continue };
            if checkmate && (self.attacked_by_enemy(pos, c1, team) || self.attacked_by_enemy(pos, c2, team)) {
                continue;
            }
            out.push(Move { from: king as u8, to: c2 as u8, promo: 0, flags: M_CASTLE });
        }
    }

    /// Apply a move (assumed pseudo-legal). `moved` collects (from,to) piece
    /// relocations for UI animation. Does NOT switch eliminated teams' state
    /// beyond royal capture; call `settle` at the game layer for stuck teams.
    pub fn apply(&self, pos: &mut Position, mv: Move, mut moved: Option<&mut Vec<(u8, u8)>>) {
        if mv.flags & M_DUCK != 0 {
            let team = pos.side as usize;
            self.set_duck(pos, mv.to, false);
            if let Some(v) = moved.as_deref_mut() {
                v.push((DUCK, mv.to));
            }
            self.switch_side(pos, team);
            return;
        }
        if mv.flags & M_DROP != 0 {
            let team = pos.side as usize;
            let k = mv.promo as usize - 1;
            let n = pos.hand[team][k].saturating_sub(1);
            self.set_hand(pos, team, k, n);
            self.set_ep(pos, None);
            pos.halfmove = pos.halfmove.saturating_add(1);
            self.set(pos, mv.to as usize, Piece { kind: mv.promo, team: team as u8, flags: F_MOVED });
            if let Some(v) = moved.as_deref_mut() {
                v.push((DROP, mv.to));
            }
            self.end_turn(pos, team, false);
            return;
        }
        let (from, to) = (mv.from as usize, mv.to as usize);
        let mover = pos.cells[from];
        let team = mover.team as usize;
        let kind = &self.kinds[mover.k()];
        let mut rel = |a: usize, b: usize| {
            if let Some(v) = moved.as_deref_mut() {
                v.push((a as u8, b as u8));
            }
        };
        let old_ep = pos.ep;
        let card = self.card(pos);
        let ctx = (!self.custom.is_empty()).then(|| {
            let victim_sq = if mv.flags & M_EP != 0 { old_ep.map(|e| e.1 as usize).unwrap_or(to) } else { to };
            let captured = (mv.is_capture() && mv.flags & M_CASTLE == 0).then(|| (pos.cells[victim_sq], victim_sq)).filter(|(v, _)| !v.is_empty());
            super::custom::MoveCtx { team, kind: mover.k() as u8, from, to, captured, promo: mv.promo != 0, castle: mv.flags & M_CASTLE != 0 }
        });
        self.set_ep(pos, None);
        pos.halfmove = if mv.is_capture() || kind.desc.resets_fifty { 0 } else { pos.halfmove.saturating_add(1) };
        let landed = Piece { flags: mover.flags | F_MOVED, ..mover };
        let promoted = |k: u8| Piece { kind: k, flags: landed.flags | if self.board.drops { F_PROMOTED } else { 0 }, ..landed };

        if mv.flags & M_CASTLE != 0 && self.board.castling == CastlingMode::Fixed {
            // Fixed castling: `to` is the partner's square.
            if let Some((kt, rt)) = self.fixed_castle_targets(from, to) {
                let rp = pos.cells[to];
                self.set(pos, to, Piece::EMPTY);
                self.set(pos, from, Piece::EMPTY);
                self.set(pos, kt, landed);
                self.set(pos, rt, Piece { flags: rp.flags | F_MOVED, ..rp });
                rel(from, kt);
                rel(to, rt);
            }
        } else if mv.flags & M_CASTLE != 0 {
            let (fx, fy) = self.xy(from);
            let (tx, ty) = self.xy(to);
            let d = ((tx - fx).signum(), (ty - fy).signum());
            if let Some(rook) = self.castle_partner(pos, from, d, team) {
                let rp = pos.cells[rook];
                let rdst = self.cell(fx + d.0, fy + d.1).unwrap_or(rook);
                self.set(pos, rook, Piece::EMPTY);
                self.set(pos, from, Piece::EMPTY);
                self.set(pos, to, landed);
                self.set(pos, rdst, Piece { flags: rp.flags | F_MOVED, ..rp });
                rel(from, to);
                rel(rook, rdst);
            }
        } else if mv.is_capture() {
            let victim_sq = if mv.flags & M_EP != 0 { old_ep.map(|e| e.1 as usize).unwrap_or(to) } else { to };
            let victim = pos.cells[victim_sq];
            let victim_royal = !victim.is_empty() && self.kinds[victim.k()].desc.royal;
            if self.board.drops && !self.board.bughouse && team < 2 && !victim.is_empty() && !victim_royal {
                let k = self.hand_kind(victim);
                let n = pos.hand[team][k].saturating_add(1);
                self.set_hand(pos, team, k, n);
            }
            let effect = if self.board.atomic { CaptureEffect::Explode } else { kind.desc.on_capture };
            match effect {
                CaptureEffect::Explode if self.board.atomic => {
                    // Atomic: victim, capturer and adjacent non-pawn pieces (royals too) vanish.
                    self.set(pos, victim_sq, Piece::EMPTY);
                    self.set(pos, from, Piece::EMPTY);
                    let (x, y) = self.xy(to);
                    for (dx, dy) in KING_DIRS {
                        if let Some(c) = self.cell(x + dx, y + dy) {
                            let p = pos.cells[c];
                            if !p.is_empty() && self.kinds[p.k()].desc.role != Role::Pawn {
                                self.set(pos, c, Piece::EMPTY);
                            }
                        }
                    }
                }
                CaptureEffect::Convert if !victim_royal && !victim.is_empty() => {
                    self.set(pos, victim_sq, Piece { kind: victim.kind, team: mover.team, flags: victim.flags | F_MOVED });
                    // Mover did not move.
                }
                CaptureEffect::Explode if !kind.desc.royal => {
                    self.set(pos, victim_sq, Piece::EMPTY);
                    self.set(pos, from, Piece::EMPTY);
                    let (x, y) = self.xy(to);
                    for (dx, dy) in KING_DIRS {
                        if let Some(c) = self.cell(x + dx, y + dy) {
                            let p = pos.cells[c];
                            if !p.is_empty() && !self.kinds[p.k()].desc.royal {
                                self.set(pos, c, Piece::EMPTY);
                            }
                        }
                    }
                }
                _ => {
                    self.set(pos, victim_sq, Piece::EMPTY);
                    self.set(pos, from, Piece::EMPTY);
                    let lp = if mv.promo != 0 { promoted(mv.promo) } else { landed };
                    self.set(pos, to, lp);
                    rel(from, to);
                    let (x, y) = self.xy(to);
                    if effect == CaptureEffect::CloneToMyTeam && !victim_royal && !victim.is_empty() {
                        let spot = KING_DIRS.iter().find_map(|&(dx, dy)| self.cell(x + dx, y + dy).filter(|&c| pos.cells[c].is_empty()));
                        if let Some(c) = spot {
                            self.set(pos, c, Piece { kind: victim.kind, team: mover.team, flags: F_MOVED });
                        }
                    }
                    if effect == CaptureEffect::Freeze {
                        for (dx, dy) in KING_DIRS {
                            if let Some(c) = self.cell(x + dx, y + dy) {
                                let p = pos.cells[c];
                                if !p.is_empty() && p.team != mover.team {
                                    self.set(pos, c, Piece { flags: p.flags | F_FROZEN, ..p });
                                }
                            }
                        }
                    }
                }
            }
        } else {
            self.set(pos, from, Piece::EMPTY);
            let lp = if mv.promo != 0 { promoted(mv.promo) } else { landed };
            self.set(pos, to, lp);
            rel(from, to);
            if mv.flags & M_DOUBLE != 0 {
                let (fx, fy) = self.xy(from);
                let (tx, ty) = self.xy(to);
                let (sx, sy) = ((tx - fx).signum(), (ty - fy).signum());
                if let Some(t) = self.cell(tx - sx, ty - sy) {
                    self.set_ep(pos, Some((t as u8, to as u8)));
                }
            }
        }

        // First royal move kills all castling rights: mark partners moved so equal
        // positions hash equally (repetition) and match FEN castling fields.
        if kind.desc.castles && mover.flags & F_MOVED == 0 {
            for c in 0..self.n_cells() {
                let p = pos.cells[c];
                if !p.is_empty() && p.team as usize == team && p.flags & F_MOVED == 0 && self.kinds[p.k()].desc.castle_partner {
                    self.set(pos, c, Piece { flags: p.flags | F_MOVED, ..p });
                }
            }
        }

        // The mover's own frozen pieces have now sat out their turn.
        if self.has_freeze {
            for c in 0..self.n_cells() {
                let p = pos.cells[c];
                if !p.is_empty() && p.team as usize == team && p.flags & F_FROZEN != 0 {
                    self.set(pos, c, Piece { flags: p.flags & !F_FROZEN, ..p });
                }
            }
        }

        if card == Some(Card::Freeze) && pos.cells[to].team as usize == team && !pos.cells[to].is_empty() {
            let (x, y) = self.xy(to);
            for (dx, dy) in KING_DIRS {
                if let Some(c) = self.cell(x + dx, y + dy) {
                    let p = pos.cells[c];
                    if !p.is_empty() && p.team as usize != team {
                        self.set(pos, c, Piece { flags: p.flags | F_FROZEN, ..p });
                    }
                }
            }
        }

        // Custom rules run after the move itself (they may grant an extra move).
        let mut extra = match &ctx {
            Some(c) => self.fire_rules(pos, c),
            None => false,
        };
        // Double card: move again, unless that move gave check.
        if card == Some(Card::Double) && !pos.bonus && self.n_teams() == 2 && !self.in_check(pos, 1 - team) {
            extra = true;
        }
        if ctx.is_some() || self.board.cards {
            self.set_bonus(pos, extra);
        }
        self.end_turn(pos, team, extra);
    }

    fn set_bonus(&self, pos: &mut Position, on: bool) {
        if pos.bonus != on {
            pos.hash ^= self.z_rule[10];
            pos.bonus = on;
        }
    }

    /// Custom rules: record a verdict (team + 1, or RULED_DRAW).
    pub fn set_ruled(&self, pos: &mut Position, v: u8) {
        let key = |v: u8| if v == 0 { 0 } else if v == super::custom::RULED_DRAW { self.z_rule[9] } else { self.z_rule[v as usize] };
        pos.hash ^= key(pos.ruled) ^ key(v);
        pos.ruled = v;
    }

    /// Duck Chess: put the duck on `sq` and set whether a placement is due.
    fn set_duck(&self, pos: &mut Position, sq: u8, due: bool) {
        let n = self.n_cells();
        let key = |d: u8| if d == NO_SQ { 0 } else { self.z_duck[d as usize] };
        pos.hash ^= key(pos.duck) ^ key(sq);
        if pos.duck_due != due {
            pos.hash ^= self.z_duck[n];
        }
        pos.duck = sq;
        pos.duck_due = due;
    }

    /// Shared end of every move: eliminations, turn order, check counting.
    fn end_turn(&self, pos: &mut Position, team: usize, keep_turn: bool) {
        // Royal captured => eliminate that team (only possible with royalRule capture);
        // a team that never had a royal piece is eliminated when it has no pieces left.
        for t in 0..self.n_teams() {
            if !self.alive(pos, t) {
                continue;
            }
            let gone = if self.royal_team.get(t).copied().unwrap_or(true) { pos.royal[t] == NO_SQ } else { !self.board.antichess && self.piece_count(pos, t) == 0 };
            if gone {
                self.eliminate(pos, t);
            }
        }

        // Duck Chess: a piece move is only the first half; the same side now places
        // the duck (not after a king capture: the game is over).
        if self.board.duck && self.alive_count(pos) > 1 {
            let d = pos.duck;
            self.set_duck(pos, d, true);
            return;
        }
        if keep_turn && self.alive(pos, team) {
            return; // custom rule: the same side moves again
        }
        self.switch_side(pos, team);
    }

    /// Hand the turn to the next living team (and count Three-check checks).
    fn switch_side(&self, pos: &mut Position, team: usize) {
        pos.hash ^= self.z_side[pos.side as usize];
        let next = self.next_team(pos, team);
        if next <= team {
            pos.fullmove = pos.fullmove.saturating_add(1);
        }
        pos.side = next as u8;
        pos.hash ^= self.z_side[next];

        // Three-check: count checks given by the mover.
        if self.count_checks && next != team && self.in_check(pos, next) {
            let n = pos.checks[team].saturating_add(1);
            self.set_checks(pos, team, n);
        }
    }

    /// Remove a team from play (its pieces vanish).
    pub fn eliminate(&self, pos: &mut Position, t: usize) {
        if !self.alive(pos, t) {
            return;
        }
        for c in 0..self.n_cells() {
            let p = pos.cells[c];
            if !p.is_empty() && p.team as usize == t {
                self.set(pos, c, Piece::EMPTY);
            }
        }
        pos.alive &= !(1 << t);
        pos.hash ^= self.z_alive[t];
        if pos.side as usize == t && pos.alive != 0 {
            pos.hash ^= self.z_side[t];
            let n = self.next_team(pos, t);
            pos.side = n as u8;
            pos.hash ^= self.z_side[n];
        }
    }

    /// Is a pseudo-legal move legal (doesn't leave own royal attacked)?
    pub fn is_legal(&self, pos: &Position, mv: Move) -> bool {
        if self.board.royal_rule == RoyalRule::Capture {
            return true;
        }
        let team = pos.side as usize;
        let mut np = *pos;
        self.apply(&mut np, mv, None);
        !self.illegal_after(&np, team)
    }

    pub fn legal_moves(&self, pos: &Position) -> Vec<Move> {
        let mut v = Vec::with_capacity(64);
        self.pseudo_moves(pos, &mut v);
        v.retain(|&m| self.is_legal(pos, m));
        v
    }

    pub fn perft(&self, pos: &Position, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut v = Vec::with_capacity(64);
        self.pseudo_moves(pos, &mut v);
        let mut n = 0;
        for m in v {
            let mut np = *pos;
            self.apply(&mut np, m, None);
            if self.illegal_after(&np, pos.side as usize) {
                continue;
            }
            n += if depth == 1 { 1 } else { self.perft(&np, depth - 1) };
        }
        n
    }

    /// Only royals (plus at most one minor piece) left => nobody can mate.
    pub fn insufficient_material(&self, pos: &Position) -> bool {
        // A bare king can still win on the hill, by checks, or with dropped pieces.
        if self.alive_count(pos) != 2 || self.has_goal() || self.board.checks_to_win.is_some() || self.board.drops || self.board.antichess || self.royal_team.iter().any(|r| !r) {
            return false;
        }
        let mut extra = 0;
        let mut minor = true;
        for c in 0..self.n_cells() {
            let p = pos.cells[c];
            if p.is_empty() || self.kinds[p.k()].desc.royal {
                continue;
            }
            extra += 1;
            minor &= self.kinds[p.k()].desc.minor;
        }
        extra == 0 || (extra == 1 && minor)
    }

    /// Whether `team` keeps enough material to deliver mate in principle (used when
    /// the opponent's flag falls). Simplified rule: a lone royal piece, or a royal
    /// piece plus one minor piece, cannot mate; anything else can.
    pub fn can_mate(&self, pos: &Position, team: usize) -> bool {
        let mut extra = 0;
        let mut minor = true;
        for c in 0..self.n_cells() {
            let p = pos.cells[c];
            if p.is_empty() || p.team as usize != team || self.kinds[p.k()].desc.royal {
                continue;
            }
            extra += 1;
            minor &= self.kinds[p.k()].desc.minor;
        }
        !(extra == 0 || (extra == 1 && minor))
    }

    /// Plies without capture/pawn move after which the game is drawn.
    pub fn fifty_limit(&self) -> u16 {
        50 * self.n_teams() as u16
    }

    pub fn sq_name(&self, idx: usize) -> String {
        let (x, y) = self.xy(idx);
        format!("{}{}", (b'a' + x as u8) as char, y + 1)
    }

    pub fn parse_sq(&self, s: &str) -> Option<usize> {
        let mut ch = s.chars();
        let f = ch.next()?;
        let x = (f as i32) - ('a' as i32);
        let y: i32 = ch.as_str().parse::<i32>().ok()? - 1;
        self.cell(x, y)
    }

    pub fn uci(&self, mv: Move) -> String {
        if mv.flags & M_DUCK != 0 {
            return format!("@{}", self.sq_name(mv.to as usize));
        }
        if mv.flags & M_DROP != 0 {
            return format!("{}@{}", self.kinds[mv.promo as usize - 1].desc.symbol.to_uppercase(), self.sq_name(mv.to as usize));
        }
        let mut s = format!("{}{}", self.sq_name(mv.from as usize), self.sq_name(mv.to as usize));
        if mv.promo != 0 {
            s.push_str(&self.kinds[mv.promo as usize - 1].desc.symbol.to_lowercase());
        }
        s
    }

    /// Parse UCI text against the legal moves of `pos`.
    pub fn parse_uci(&self, pos: &Position, s: &str) -> Option<Move> {
        let s = s.trim();
        self.legal_moves(pos).into_iter().find(|&m| self.uci(m) == s)
    }
}

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}
