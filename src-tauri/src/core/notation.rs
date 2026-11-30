//! FEN (2-team boards), SAN and PGN.
use super::descriptor::{RoyalRule, Role};
use super::rules::*;

pub fn empty_position(rules: &Rules) -> Position {
    let mut p = rules.start;
    for c in 0..rules.n_cells() {
        if !p.cells[c].is_empty() {
            rules.set(&mut p, c, Piece::EMPTY);
        }
    }
    p
}

fn kind_by_symbol(rules: &Rules, sym: char) -> Option<u8> {
    let s = sym.to_ascii_uppercase().to_string();
    rules.kinds.iter().position(|k| k.desc.symbol == s).map(|k| k as u8 + 1)
}

/// Parse a FEN for a 2-team board (uppercase = team 0, lowercase = team 1).
pub fn from_fen(rules: &Rules, fen: &str) -> Result<Position, String> {
    if rules.n_teams() != 2 {
        return Err("FEN is only supported for 2-team boards".into());
    }
    let parts: Vec<&str> = fen.split_whitespace().collect();
    if parts.len() < 2 {
        return Err("FEN needs at least placement and side".into());
    }
    let mut pos = empty_position(rules);
    let rows: Vec<&str> = parts[0].split('/').collect();
    if rows.len() != rules.h as usize {
        return Err(format!("FEN has {} ranks, board has {}", rows.len(), rules.h));
    }
    for (r, row) in rows.iter().enumerate() {
        let y = rules.h - 1 - r as i32;
        let mut x = 0i32;
        let mut num = 0i32;
        for ch in row.chars() {
            if let Some(d) = ch.to_digit(10) {
                num = num * 10 + d as i32;
                continue;
            }
            x += num;
            num = 0;
            let k = kind_by_symbol(rules, ch).ok_or_else(|| format!("unknown piece '{}' in FEN", ch))?;
            let team = if ch.is_ascii_uppercase() { 0 } else { 1 };
            let c = rules.cell(x, y).ok_or("FEN square off board")?;
            let tracks = rules.kinds[k as usize - 1].tracks_moved;
            rules.set(&mut pos, c, Piece { kind: k, team, flags: if tracks { F_MOVED } else { 0 } });
            x += 1;
        }
        x += num;
        if x != rules.w {
            return Err(format!("FEN rank {} has {} files", r + 1, x));
        }
    }
    let side = match parts[1] {
        "w" => 0,
        "b" => 1,
        s => return Err(format!("bad side '{}'", s)),
    };
    if side != pos.side as usize {
        rules_set_side(rules, &mut pos, side);
    }
    let castling = parts.get(2).copied().unwrap_or("-");
    for (ch, team, right) in [('K', 0, true), ('Q', 0, false), ('k', 1, true), ('q', 1, false)] {
        if !castling.contains(ch) {
            continue;
        }
        let k = pos.royal[team];
        if k == NO_SQ {
            continue;
        }
        let (_, ky) = rules.xy(k as usize);
        let rx = if right { rules.w - 1 } else { 0 };
        let Some(rc) = rules.cell(rx, ky) else { continue };
        let rp = pos.cells[rc];
        if !rp.is_empty() && rp.team as usize == team && rules.kinds[rp.k()].desc.castle_partner {
            rules.set(&mut pos, rc, Piece { flags: rp.flags & !F_MOVED, ..rp });
            let kp = pos.cells[k as usize];
            rules.set(&mut pos, k as usize, Piece { flags: kp.flags & !F_MOVED, ..kp });
        }
    }
    if let Some(ep) = parts.get(3).filter(|s| **s != "-") {
        let t = rules.parse_sq(ep).ok_or("bad en-passant square")?;
        let prev = 1 - side;
        let f = rules.teams[prev].fwd;
        let (x, y) = rules.xy(t);
        if let Some(v) = rules.cell(x + f.0, y + f.1) {
            set_ep_raw(rules, &mut pos, Some((t as u8, v as u8)));
        }
    }
    pos.halfmove = parts.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
    pos.fullmove = parts.get(5).and_then(|s| s.parse().ok()).unwrap_or(1);
    for t in 0..2 {
        if pos.royal[t] == NO_SQ {
            return Err("FEN must contain both royal pieces".into());
        }
    }
    Ok(pos)
}

fn rules_set_side(rules: &Rules, pos: &mut Position, side: usize) {
    pos.hash ^= rules.side_key(pos.side as usize) ^ rules.side_key(side);
    pos.side = side as u8;
}

fn set_ep_raw(rules: &Rules, pos: &mut Position, ep: Option<(u8, u8)>) {
    if let Some((t, _)) = pos.ep {
        pos.hash ^= rules.ep_key(t as usize);
    }
    if let Some((t, _)) = ep {
        pos.hash ^= rules.ep_key(t as usize);
    }
    pos.ep = ep;
}

pub fn to_fen(rules: &Rules, pos: &Position) -> Option<String> {
    if rules.n_teams() != 2 {
        return None;
    }
    let mut s = String::new();
    for r in 0..rules.h {
        let y = rules.h - 1 - r;
        let mut empty = 0;
        for x in 0..rules.w {
            let p = rules.cell(x, y).map(|c| pos.cells[c]).unwrap_or(Piece::EMPTY);
            if p.is_empty() {
                empty += 1;
                continue;
            }
            if empty > 0 {
                s.push_str(&empty.to_string());
                empty = 0;
            }
            let sym = rules.kinds[p.k()].desc.symbol.chars().next().unwrap_or('?');
            s.push(if p.team == 0 { sym.to_ascii_uppercase() } else { sym.to_ascii_lowercase() });
        }
        if empty > 0 {
            s.push_str(&empty.to_string());
        }
        if r + 1 < rules.h {
            s.push('/');
        }
    }
    if rules.board.drops {
        // Crazyhouse FEN: pieces in hand in brackets.
        s.push('[');
        for team in 0..2 {
            for (k, &n) in pos.hand[team].iter().enumerate().take(rules.kinds.len()) {
                let sym = rules.kinds[k].desc.symbol.chars().next().unwrap_or('?');
                for _ in 0..n {
                    s.push(if team == 0 { sym.to_ascii_uppercase() } else { sym.to_ascii_lowercase() });
                }
            }
        }
        s.push(']');
    }
    s.push_str(if pos.side == 0 { " w " } else { " b " });
    let mut c = String::new();
    if rules.board.castling == super::descriptor::CastlingMode::Fixed {
        // Shredder-FEN: the file letter of every rook that keeps its castling right.
        for team in 0..2usize {
            let k = pos.royal[team];
            if k == NO_SQ || pos.cells[k as usize].flags & F_MOVED != 0 {
                continue;
            }
            let (_, ky) = rules.xy(k as usize);
            for x in (0..rules.w).rev() {
                let Some(rc) = rules.cell(x, ky) else { continue };
                let rp = pos.cells[rc];
                if !rp.is_empty() && rp.team as usize == team && rp.flags & F_MOVED == 0 && rules.kinds[rp.k()].desc.castle_partner {
                    let f = (b'a' + x as u8) as char;
                    c.push(if team == 0 { f.to_ascii_uppercase() } else { f });
                }
            }
        }
    }
    for (ch, team, right) in [('K', 0usize, true), ('Q', 0, false), ('k', 1, true), ('q', 1, false)] {
        if rules.board.castling == super::descriptor::CastlingMode::Fixed {
            break;
        }
        let k = pos.royal[team];
        if k == NO_SQ || pos.cells[k as usize].flags & F_MOVED != 0 {
            continue;
        }
        let (_, ky) = rules.xy(k as usize);
        let rx = if right { rules.w - 1 } else { 0 };
        if let Some(rc) = rules.cell(rx, ky) {
            let rp = pos.cells[rc];
            if !rp.is_empty() && rp.team as usize == team && rp.flags & F_MOVED == 0 && rules.kinds[rp.k()].desc.castle_partner {
                c.push(ch);
            }
        }
    }
    s.push_str(if c.is_empty() { "-" } else { &c });
    s.push(' ');
    match pos.ep {
        Some((t, _)) => s.push_str(&rules.sq_name(t as usize)),
        None => s.push('-'),
    }
    s.push_str(&format!(" {} {}", pos.halfmove, pos.fullmove));
    Some(s)
}

/// Standard Algebraic Notation for `mv` in `pos` (`legal` = legal moves of `pos`).
pub fn san(rules: &Rules, pos: &Position, mv: Move, legal: &[Move]) -> String {
    let mut s = String::new();
    if mv.flags & M_DUCK != 0 {
        return rules.uci(mv); // "@d5": where the duck goes
    }
    if mv.flags & M_DROP != 0 {
        s = rules.uci(mv);
        let mut np = *pos;
        rules.apply(&mut np, mv, None);
        let them = np.side as usize;
        if them != pos.side as usize && rules.in_check(&np, them) {
            s.push(if rules.legal_moves(&np).is_empty() { '#' } else { '+' });
        }
        return s;
    }
    let mover = pos.cells[mv.from as usize];
    if mv.flags & M_CASTLE != 0 && rules.board.castling == super::descriptor::CastlingMode::Fixed {
        let (fx, _) = rules.xy(mv.from as usize);
        let (rx, _) = rules.xy(mv.to as usize);
        s.push_str(if rx > fx { "O-O" } else { "O-O-O" });
    } else if mv.flags & M_CASTLE != 0 {
        let (fx, fy) = rules.xy(mv.from as usize);
        let (tx, ty) = rules.xy(mv.to as usize);
        let d = ((tx - fx).signum(), (ty - fy).signum());
        let dist = rules
            .castle_partner(pos, mv.from as usize, d, mover.team as usize)
            .map(|r| {
                let (rx, ry) = rules.xy(r);
                (rx - fx).abs().max((ry - fy).abs())
            })
            .unwrap_or(3);
        s.push_str(if dist <= 3 { "O-O" } else { "O-O-O" });
    } else {
        let kind = rules.kind(mover);
        let pawn = kind.desc.role == Role::Pawn;
        let (fx, fy) = rules.xy(mv.from as usize);
        if !pawn {
            s.push_str(&kind.desc.symbol);
            let others: Vec<Move> = legal
                .iter()
                .copied()
                .filter(|m| m.to == mv.to && m.from != mv.from && pos.cells[m.from as usize].kind == mover.kind && m.promo == mv.promo)
                .collect();
            if !others.is_empty() {
                let same_file = others.iter().any(|m| rules.xy(m.from as usize).0 == fx);
                let same_rank = others.iter().any(|m| rules.xy(m.from as usize).1 == fy);
                let name = rules.sq_name(mv.from as usize);
                if !same_file {
                    s.push_str(&name[..1]);
                } else if !same_rank {
                    s.push_str(&name[1..]);
                } else {
                    s.push_str(&name);
                }
            }
        } else if mv.is_capture() {
            s.push((b'a' + fx as u8) as char);
        }
        if mv.is_capture() {
            s.push('x');
        }
        s.push_str(&rules.sq_name(mv.to as usize));
        if mv.promo != 0 {
            s.push('=');
            s.push_str(&rules.kinds[mv.promo as usize - 1].desc.symbol);
        }
    }
    let mut np = *pos;
    rules.apply(&mut np, mv, None);
    if rules.alive_count(&np) < rules.alive_count(pos) {
        s.push('#');
    } else if !rules.board.duck && rules.in_check(&np, np.side as usize) {
        let mate = rules.board.royal_rule == RoyalRule::Checkmate && rules.legal_moves(&np).is_empty();
        s.push(if mate { '#' } else { '+' });
    }
    s
}
