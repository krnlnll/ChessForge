//! Position editor backend: build and validate an arbitrary position from a
//! piece-per-cell description. The UI only proposes; everything is checked here.
use super::descriptor::{RoyalRule, Role};
use super::notation::empty_position;
use super::rules::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupPiece {
    pub piece: String,
    pub team: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    /// One entry per cell (index = cell), None for empty.
    pub cells: Vec<Option<SetupPiece>>,
    pub side: u8,
    /// Cells of castle-partner pieces (rooks) that keep their castling right.
    #[serde(default)]
    pub castling: Vec<u8>,
    /// En-passant target cell, if the previous move was a double step.
    #[serde(default)]
    pub ep: Option<u8>,
    /// Board shape for the editor (filled on output, ignored on input).
    #[serde(default)]
    pub active: Vec<bool>,
    /// Piece ids this board can hold (filled on output, ignored on input).
    #[serde(default)]
    pub pieces: Vec<String>,
}

/// Castle-partner cells that may keep a castling right: the partner and its
/// team's castling royal both stand on their starting squares.
pub fn castle_candidates(rules: &Rules, s: &Setup) -> Vec<u8> {
    let home = |c: usize| -> bool {
        let (Some(Some(sp)), st) = (s.cells.get(c), rules.start.cells[c]) else { return false };
        !st.is_empty() && st.team == sp.team && rules.kinds[st.k()].desc.id == sp.piece
    };
    (0..rules.n_cells().min(s.cells.len()))
        .filter(|&c| {
            let Some(sp) = &s.cells[c] else { return false };
            let partner = rules.kinds.iter().any(|k| k.desc.id == sp.piece && k.desc.castle_partner);
            let king_home = (0..rules.n_cells()).any(|k| {
                matches!(&s.cells[k], Some(kp) if kp.team == sp.team && rules.kinds.iter().any(|kd| kd.desc.id == kp.piece && kd.desc.castles)) && home(k)
            });
            partner && home(c) && king_home
        })
        .map(|c| c as u8)
        .collect()
}

/// Chess960: rearrange the back ranks of a 2-team board into start position
/// number `n` (0..959, Scharnagl numbering; 518 is the classical setup). The
/// back rank must hold 2 bishops, 2 knights, 2 castle partners, 1 castling
/// royal and 1 other piece (the queen).
pub fn shuffle_back_rank(board: &super::descriptor::BoardDesc, pieces: &[super::descriptor::PieceDesc], n: u32) -> Result<super::descriptor::BoardDesc, String> {
    if board.teams.len() != 2 || board.width != 8 {
        return Err("Chess960 needs an 8-file, 2-team board".into());
    }
    let h = board.layout.len();
    let row0 = h - 1; // team 0's back rank (bottom row of the layout)
    let toks: Vec<String> = board.layout[row0].split_whitespace().map(String::from).collect();
    let role_of = |tok: &str| -> Option<&super::descriptor::PieceDesc> {
        let sym = tok.trim_end_matches(|c: char| c.is_ascii_digit());
        let id = board.legend.get(sym).cloned().or_else(|| pieces.iter().find(|p| p.symbol == sym).map(|p| p.id.clone()))?;
        pieces.iter().find(|p| p.id == id)
    };
    let (mut b, mut nn, mut r, mut k, mut q) = (vec![], vec![], vec![], vec![], vec![]);
    for t in &toks {
        let p = role_of(t).ok_or("Chess960 back rank has an unknown piece")?;
        let sym = t.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        match (p.role, p.castles, p.castle_partner) {
            (_, true, _) => k.push(sym),
            (_, _, true) => r.push(sym),
            (Role::Bishop, _, _) => b.push(sym),
            (Role::Knight, _, _) => nn.push(sym),
            _ => q.push(sym),
        }
    }
    if (b.len(), nn.len(), r.len(), k.len(), q.len()) != (2, 2, 2, 1, 1) {
        return Err("Chess960 needs a classical back rank (2B, 2N, 2R, K, Q)".into());
    }
    let n = n % 960;
    let mut files: [Option<String>; 8] = Default::default();
    let mut rest = n;
    files[(rest % 4 * 2 + 1) as usize] = Some(b[0].clone()); // light-squared bishop: b, d, f, h
    rest /= 4;
    files[(rest % 4 * 2) as usize] = Some(b[1].clone()); // dark-squared bishop: a, c, e, g
    rest /= 4;
    let free = |f: &[Option<String>; 8]| (0..8).filter(|&i| f[i].is_none()).collect::<Vec<_>>();
    let qi = free(&files)[(rest % 6) as usize];
    files[qi] = Some(q[0].clone());
    rest /= 6;
    const KNIGHTS: [(usize, usize); 10] = [(0, 1), (0, 2), (0, 3), (0, 4), (1, 2), (1, 3), (1, 4), (2, 3), (2, 4), (3, 4)];
    let (a, c) = KNIGHTS[rest as usize];
    let fr = free(&files);
    files[fr[a]] = Some(nn[0].clone());
    files[fr[c]] = Some(nn[1].clone());
    let fr = free(&files);
    files[fr[0]] = Some(r[0].clone());
    files[fr[1]] = Some(k[0].clone());
    files[fr[2]] = Some(r[1].clone());
    let syms: Vec<String> = files.into_iter().map(|s| s.unwrap_or_default()).collect();
    let mut out = board.clone();
    out.layout[row0] = syms.iter().map(|s| format!("{}0", s)).collect::<Vec<_>>().join(" ");
    out.layout[0] = syms.iter().map(|s| format!("{}1", s)).collect::<Vec<_>>().join(" ");
    Ok(out)
}

/// The editable description of a position.
pub fn to_setup(rules: &Rules, pos: &Position) -> Setup {
    let cells = (0..rules.n_cells())
        .map(|c| {
            let p = pos.cells[c];
            (!p.is_empty()).then(|| SetupPiece { piece: rules.kinds[p.k()].desc.id.clone(), team: p.team })
        })
        .collect();
    let castling = (0..rules.n_cells())
        .filter(|&c| {
            let p = pos.cells[c];
            !p.is_empty() && rules.kinds[p.k()].desc.castle_partner && p.flags & F_MOVED == 0 && {
                let k = pos.royal[p.team as usize];
                k != NO_SQ && pos.cells[k as usize].flags & F_MOVED == 0
            }
        })
        .map(|c| c as u8)
        .collect();
    Setup { cells, side: pos.side, castling, ep: pos.ep.map(|(t, _)| t), active: rules.active.clone(), pieces: rules.kinds.iter().map(|k| k.desc.id.clone()).collect() }
}

fn err<T>(msg: impl Into<String>) -> Result<T, String> {
    Err(msg.into())
}

/// Build a position, rejecting anything that cannot arise in a game.
pub fn build(rules: &Rules, s: &Setup) -> Result<Position, String> {
    let n = rules.n_cells();
    if s.cells.len() != n {
        return err(format!("setup has {} cells, board has {}", s.cells.len(), n));
    }
    if s.side as usize >= rules.n_teams() {
        return err("invalid side to move");
    }
    let mut pos = empty_position(rules);
    let mut royals = vec![0usize; rules.n_teams()];
    for (c, cell) in s.cells.iter().enumerate() {
        let Some(sp) = cell else { continue };
        if !rules.active[c] {
            return err(format!("{} is not a square of this board", rules.sq_name(c)));
        }
        let team = sp.team as usize;
        if team >= rules.n_teams() {
            return err("invalid team");
        }
        let k = rules.kinds.iter().position(|k| k.desc.id == sp.piece).ok_or_else(|| format!("piece '{}' is not available on this board", sp.piece))?;
        let kind = &rules.kinds[k];
        if kind.desc.royal {
            royals[team] += 1;
        }
        if kind.desc.role == Role::Pawn || kind.desc.promotes {
            let r = rules.rank(team, c);
            if r == 0 || r >= rules.promo_rank[team] {
                return err(format!("a {} cannot stand on {}", kind.desc.name.to_lowercase(), rules.sq_name(c)));
            }
        }
        // Unmoved only if it still stands where the start position puts it
        // (castling rights are decided separately below).
        let start = rules.start.cells[c];
        let home = !start.is_empty() && start.k() == k && start.team as usize == team;
        let moved = kind.tracks_moved && (kind.desc.castles || kind.desc.castle_partner || !home);
        rules.set(&mut pos, c, Piece { kind: k as u8 + 1, team: sp.team, flags: if moved { F_MOVED } else { 0 } });
    }
    let board_has_royals = rules.kinds.iter().any(|k| k.desc.royal);
    for (t, &count) in royals.iter().enumerate() {
        let name = &rules.teams[t].name;
        if board_has_royals && count == 0 {
            return err(format!("{} has no king", name));
        }
        if count > 1 {
            return err(format!("{} has more than one king", name));
        }
    }
    // Castling rights: partner + its royal become unmoved.
    for &c in &s.castling {
        let c = c as usize;
        let p = *pos.cells.get(c).ok_or("invalid castling square")?;
        if p.is_empty() || !rules.kinds[p.k()].desc.castle_partner {
            return err(format!("no castling piece on {}", rules.sq_name(c)));
        }
        let k = pos.royal[p.team as usize];
        if k == NO_SQ || !rules.kinds[pos.cells[k as usize].k()].desc.castles || rules.rank(p.team as usize, k as usize) != rules.rank(p.team as usize, c) {
            return err(format!("castling with {} needs the king on the same rank", rules.sq_name(c)));
        }
        let kp = pos.cells[k as usize];
        // Both pieces must stand on their starting squares.
        let at_home = |cell: usize, p: Piece| {
            let st = rules.start.cells[cell];
            !st.is_empty() && st.team == p.team && st.k() == p.k()
        };
        if !at_home(k as usize, kp) || !at_home(c, p) {
            return err(format!("castling with {} needs the king and that piece on their starting squares", rules.sq_name(c)));
        }
        rules.set(&mut pos, c, Piece { flags: p.flags & !F_MOVED, ..p });
        rules.set(&mut pos, k as usize, Piece { flags: kp.flags & !F_MOVED, ..kp });
    }
    if s.side != pos.side {
        pos.hash ^= rules.side_key(pos.side as usize) ^ rules.side_key(s.side as usize);
        pos.side = s.side;
    }
    if let Some(t) = s.ep {
        let t = t as usize;
        if rules.n_teams() != 2 || t >= n || !rules.active[t] || !pos.cells[t].is_empty() {
            return err("invalid en-passant square");
        }
        let prev = 1 - s.side as usize;
        let f = rules.teams[prev].fwd;
        let (x, y) = rules.xy(t);
        let pawn = rules.cell(x + f.0, y + f.1).filter(|&v| {
            let p = pos.cells[v];
            !p.is_empty() && p.team as usize == prev && rules.kinds[p.k()].patterns.iter().any(|pt| pt.double_step)
        });
        let origin_empty = rules.cell(x - f.0, y - f.1).is_some_and(|o| pos.cells[o].is_empty());
        let Some(v) = pawn.filter(|_| origin_empty) else {
            return err(format!("no pawn could have just double-stepped past {}", rules.sq_name(t)));
        };
        pos.hash ^= rules.ep_key(t);
        pos.ep = Some((t as u8, v as u8));
    }
    if rules.board.royal_rule == RoyalRule::Checkmate {
        for t in 0..rules.n_teams() {
            if t != s.side as usize && pos.royal[t] != NO_SQ && rules.in_check(&pos, t) {
                return err(format!("{} is in check but it is not their move", rules.teams[t].name));
            }
        }
    }
    pos.halfmove = 0;
    pos.fullmove = 1;
    Ok(pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::game::{Game, Outcome};
    use crate::core::notation::to_fen;
    use std::sync::Arc;

    fn rules() -> Arc<Rules> {
        Arc::new(crate::core::standard_rules())
    }
    fn sq(r: &Rules, s: &str) -> usize {
        r.parse_sq(s).unwrap()
    }
    fn put(r: &Rules, s: &mut Setup, at: &str, piece: &str, team: u8) {
        s.cells[sq(r, at)] = Some(SetupPiece { piece: piece.into(), team });
    }
    fn blank(r: &Rules) -> Setup {
        Setup { cells: vec![None; r.n_cells()], side: 0, castling: vec![], ep: None, active: vec![], pieces: vec![] }
    }

    #[test]
    fn start_position_round_trips() {
        let r = rules();
        let s = to_setup(&r, &r.start);
        assert_eq!(s.castling.len(), 4);
        assert_eq!(castle_candidates(&r, &s).len(), 4);
        assert_eq!(s.pieces.len(), 6);
        let p = build(&r, &s).unwrap();
        assert_eq!(p.hash, r.start.hash);
        assert_eq!(to_fen(&r, &p), to_fen(&r, &r.start));
    }

    #[test]
    fn known_position_builds_and_plays_legally() {
        let r = rules();
        // Lucena-style: Kc8, Pc7, Rd1 for White; Ke7, Rb2 for Black; White to move.
        let mut s = blank(&r);
        put(&r, &mut s, "c8", "king", 0);
        put(&r, &mut s, "c7", "pawn", 0);
        put(&r, &mut s, "d1", "rook", 0);
        put(&r, &mut s, "e7", "king", 1);
        put(&r, &mut s, "b2", "rook", 1);
        let p = build(&r, &s).unwrap();
        assert_eq!(to_fen(&r, &p).unwrap(), "2K5/2P1k3/8/8/8/8/1r6/3R4 w - - 0 1");
        let mut g = Game::from_position(r.clone(), p);
        g.play_uci("d1e1").unwrap();
        assert!(g.play_uci("e7d6").is_ok(), "the king steps out of the rook check");
        assert_eq!(g.outcome(), Outcome::Ongoing);
    }

    #[test]
    fn illegal_setups_are_rejected() {
        let r = rules();
        let mut s = blank(&r);
        put(&r, &mut s, "e1", "king", 0);
        assert!(build(&r, &s).unwrap_err().contains("no king"));
        put(&r, &mut s, "e8", "king", 1);
        put(&r, &mut s, "d8", "king", 1);
        assert!(build(&r, &s).unwrap_err().contains("more than one king"));
        s.cells[sq(&r, "d8")] = None;
        put(&r, &mut s, "a1", "pawn", 0);
        assert!(build(&r, &s).unwrap_err().contains("cannot stand"));
        s.cells[sq(&r, "a1")] = None;
        put(&r, &mut s, "e2", "rook", 0);
        s.cells[sq(&r, "e2")] = None;
        put(&r, &mut s, "e4", "rook", 0); // gives check to e8 with White to move
        s.side = 1;
        assert!(build(&r, &s).is_ok(), "Black to move while in check is fine");
        s.side = 0;
        assert!(build(&r, &s).unwrap_err().contains("in check"));
        s.cells[sq(&r, "e4")] = None;
        s.castling = vec![sq(&r, "h1") as u8];
        assert!(build(&r, &s).unwrap_err().contains("castling"));
        s.castling.clear();
        s.ep = Some(sq(&r, "d6") as u8);
        assert!(build(&r, &s).unwrap_err().contains("double-stepped"));
    }

    #[test]
    fn castling_and_en_passant_rights_are_honoured() {
        let r = rules();
        let mut s = blank(&r);
        put(&r, &mut s, "e1", "king", 0);
        put(&r, &mut s, "h1", "rook", 0);
        put(&r, &mut s, "e8", "king", 1);
        put(&r, &mut s, "d5", "pawn", 1);
        put(&r, &mut s, "e5", "pawn", 0);
        s.castling = vec![sq(&r, "h1") as u8];
        s.ep = Some(sq(&r, "d6") as u8);
        let p = build(&r, &s).unwrap();
        let ucis: Vec<String> = r.legal_moves(&p).into_iter().map(|m| r.uci(m)).collect();
        assert!(ucis.contains(&"e1g1".to_string()), "castling right kept");
        assert!(ucis.contains(&"e5d6".to_string()), "en passant available");
        s.castling.clear();
        s.ep = None;
        let p = build(&r, &s).unwrap();
        let ucis: Vec<String> = r.legal_moves(&p).into_iter().map(|m| r.uci(m)).collect();
        assert!(!ucis.contains(&"e1g1".to_string()));
        assert!(!ucis.contains(&"e5d6".to_string()));
    }
}
