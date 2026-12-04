//! Small local endgame tablebases, built in memory on first use (no download):
//! king + queen vs king and king + rook vs king on the standard board. Each entry
//! is the exact distance to mate in plies, found by retrograde analysis.
use crate::core::rules::{Move, Position, Rules};
use std::sync::OnceLock;

const N: usize = 64 * 64 * 64;
/// No forced mate (draw: stalemate or the lone king takes the piece).
pub const DRAW: u8 = 255;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Queen,
    Rook,
}

/// Distance to mate in plies, for each (side to move, strong king, piece, weak king).
/// Side 0 = the strong side moves. Illegal positions hold DRAW.
pub struct Table {
    dtm: Vec<u8>,
}

#[inline]
fn idx(s: usize, k: usize, x: usize, b: usize) -> usize {
    s * N + k * 4096 + x * 64 + b
}

#[inline]
fn adjacent(a: usize, b: usize) -> bool {
    let (ax, ay, bx, by) = ((a % 8) as i32, (a / 8) as i32, (b % 8) as i32, (b / 8) as i32);
    a != b && (ax - bx).abs() <= 1 && (ay - by).abs() <= 1
}

fn dirs(kind: Kind) -> &'static [(i32, i32)] {
    const ROOK: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    const QUEEN: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
    match kind {
        Kind::Queen => &QUEEN,
        Kind::Rook => &ROOK,
    }
}

/// Squares the piece on `x` reaches, stopping before `block` or `stop` (`stop` is not reached either).
fn slides(kind: Kind, x: usize, block: usize, stop: usize, mut f: impl FnMut(usize)) {
    for &(dx, dy) in dirs(kind) {
        let (mut cx, mut cy) = ((x % 8) as i32 + dx, (x / 8) as i32 + dy);
        while (0..8).contains(&cx) && (0..8).contains(&cy) {
            let s = (cy * 8 + cx) as usize;
            if s == block || s == stop {
                break;
            }
            f(s);
            cx += dx;
            cy += dy;
        }
    }
}

fn piece_hits(kind: Kind, x: usize, k: usize, target: usize) -> bool {
    let mut hit = false;
    slides(kind, x, k, 64, |s| hit |= s == target);
    hit
}

fn king_steps(k: usize, mut f: impl FnMut(usize)) {
    for t in 0..64 {
        if adjacent(k, t) {
            f(t);
        }
    }
}

fn legal(s: usize, k: usize, x: usize, b: usize, kind: Kind) -> bool {
    k != x && k != b && x != b && !adjacent(k, b) && !(s == 0 && piece_hits(kind, x, k, b))
}

/// Weak-side replies: (new weak king square, took the piece?).
fn weak_moves(k: usize, x: usize, b: usize, kind: Kind, mut f: impl FnMut(usize, bool)) {
    king_steps(b, |t| {
        if adjacent(t, k) {
            return;
        }
        if t == x {
            f(t, true); // the piece is undefended (its king is not next to it)
            return;
        }
        if !piece_hits(kind, x, k, t) {
            f(t, false);
        }
    });
}

impl Table {
    pub fn build(kind: Kind) -> Table {
        let mut dtm = vec![DRAW; 2 * N];
        // Mates: the weak side to move, in check, with no reply.
        for k in 0..64 {
            for x in 0..64 {
                for b in 0..64 {
                    if !legal(1, k, x, b, kind) || !piece_hits(kind, x, k, b) {
                        continue;
                    }
                    let mut any = false;
                    weak_moves(k, x, b, kind, |_, _| any = true);
                    if !any {
                        dtm[idx(1, k, x, b)] = 0;
                    }
                }
            }
        }
        let mut n = 1u8;
        loop {
            let mut changed = false;
            for k in 0..64 {
                for x in 0..64 {
                    for b in 0..64 {
                        if n % 2 == 1 {
                            // Strong side: one move reaching a position solved at n - 1.
                            let i = idx(0, k, x, b);
                            if dtm[i] != DRAW || !legal(0, k, x, b, kind) {
                                continue;
                            }
                            let mut found = false;
                            king_steps(k, |t| found |= t != x && !adjacent(t, b) && dtm[idx(1, t, x, b)] == n - 1);
                            slides(kind, x, k, b, |t| found |= dtm[idx(1, k, t, b)] == n - 1);
                            if found {
                                dtm[i] = n;
                                changed = true;
                            }
                        } else {
                            // Weak side: every reply loses, the longest took n - 1.
                            let i = idx(1, k, x, b);
                            if dtm[i] != DRAW || !legal(1, k, x, b, kind) {
                                continue;
                            }
                            let (mut all, mut any, mut worst) = (true, false, 0u8);
                            weak_moves(k, x, b, kind, |t, took| {
                                any = true;
                                let v = if took { DRAW } else { dtm[idx(0, k, x, t)] };
                                if v == DRAW {
                                    all = false;
                                } else {
                                    worst = worst.max(v);
                                }
                            });
                            if any && all && worst == n - 1 {
                                dtm[i] = n;
                                changed = true;
                            }
                        }
                    }
                }
            }
            if !changed && n % 2 == 0 {
                break;
            }
            n += 1;
        }
        Table { dtm }
    }

    /// Plies to mate with best play (DRAW when there is none).
    pub fn probe(&self, strong_to_move: bool, k: usize, x: usize, b: usize) -> u8 {
        self.dtm[idx(if strong_to_move { 0 } else { 1 }, k, x, b)]
    }
}

pub fn table(kind: Kind) -> &'static Table {
    static Q: OnceLock<Table> = OnceLock::new();
    static R: OnceLock<Table> = OnceLock::new();
    match kind {
        Kind::Queen => Q.get_or_init(|| Table::build(Kind::Queen)),
        Kind::Rook => R.get_or_init(|| Table::build(Kind::Rook)),
    }
}

/// The position as (kind, strong team, strong king, piece, weak king) when the
/// tablebases cover it (standard rules, exactly K+Q/R vs K).
fn shape(r: &Rules, pos: &Position) -> Option<(Kind, u8, usize, usize, usize)> {
    if !r.standard {
        return None;
    }
    let mut kings = [None, None];
    let mut piece = None;
    for (i, p) in pos.cells.iter().enumerate().take(64) {
        if p.is_empty() {
            continue;
        }
        let id = r.kinds[p.kind as usize - 1].desc.id.as_str();
        let team = p.team as usize;
        match id {
            "king" if team < 2 => kings[team] = Some(i),
            "queen" | "rook" if piece.is_none() => piece = Some((if id == "queen" { Kind::Queen } else { Kind::Rook }, p.team, i)),
            _ => return None,
        }
    }
    let (kind, team, x) = piece?;
    Some((kind, team, kings[team as usize]?, x, kings[1 - team as usize]?))
}

/// Tablebase verdict for the side to move: (plies to mate, the side to move wins).
pub fn probe(r: &Rules, pos: &Position) -> Option<(u8, bool)> {
    let (kind, team, k, x, b) = shape(r, pos)?;
    let strong = pos.side == team;
    let v = table(kind).probe(strong, k, x, b);
    Some((v, strong))
}

/// The best move by the tablebase: the fastest mate for the strong side, the
/// longest defence (or a capture) for the weak side.
pub fn best_move(r: &Rules, pos: &Position) -> Option<(Move, u8, bool)> {
    let (dtm, strong) = probe(r, pos)?;
    let legal = r.legal_moves(pos);
    let scored = legal.iter().map(|&m| {
        let mut p = *pos;
        r.apply(&mut p, m, None);
        let after = probe(r, &p).map(|(v, _)| v).unwrap_or(DRAW);
        (m, after)
    });
    let pick = if strong {
        scored.filter(|&(_, v)| v != DRAW).min_by_key(|&(_, v)| v)
    } else {
        // A draw (taking the piece) first, otherwise the slowest mate.
        scored.max_by_key(|&(_, v)| if v == DRAW { 1000 } else { v as i32 })
    };
    pick.map(|(m, _)| (m, dtm, strong))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::notation::from_fen;
    use std::sync::Arc;

    #[test]
    fn known_distances_and_draws() {
        let q = table(Kind::Queen);
        let r = table(Kind::Rook);
        let max = |t: &Table| (0..N).filter(|&i| t.dtm[i] != DRAW).map(|i| t.dtm[i]).max().unwrap();
        // The longest KQK mate is 10 moves, KRK 16 moves (from the side to move).
        assert_eq!(max(q), 19, "KQK: 10 moves = 19 plies for the strong side");
        assert_eq!(max(r), 31, "KRK: 16 moves = 31 plies for the strong side");
        let rules = Arc::new(crate::core::standard_rules());
        // White Qb6, Kc6 v Ka8: mate in one (Qb7#).
        let pos = from_fen(&rules, "k7/8/1QK5/8/8/8/8/8 w - - 0 1").unwrap();
        let (m, dtm, strong) = best_move(&rules, &pos).unwrap();
        assert!(strong && dtm == 1, "mate in one: {dtm}");
        assert_eq!(rules.uci(m), "b6b7");
        // Black to move can take the undefended rook: a draw.
        let pos = from_fen(&rules, "8/8/8/8/8/2k5/1r6/7K w - - 0 1").unwrap();
        assert!(probe(&rules, &pos).is_some());
        let pos = from_fen(&rules, "8/8/8/8/8/8/1kR5/7K b - - 0 1").unwrap();
        assert_eq!(probe(&rules, &pos), Some((DRAW, false)));
    }
}
