//! Reasons for a move, in words: what the move does on the board (captures,
//! checks, threats, saved or protected pieces, development, castling) and what
//! the engine expects next. Built from the rules and the engine's own line, so
//! every reason is a checked fact about the position, never a guess about the
//! engine's "thoughts". The UI turns each reason key into a translated sentence.
use crate::core::rules::{Move, Position, Rules, DROP, DUCK, M_CASTLE};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    /// mate, promote, capture, captureFree, check, castle, saves, protects,
    /// attacks, fork, develop, center, drop, quiet, expects.
    pub key: &'static str,
    /// Piece kind id (e.g. "knight") and its display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sq: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub san: Option<String>,
}

fn named(r: &Rules, pos: &Position, c: usize, key: &'static str) -> Reason {
    let k = &r.kinds[pos.cells[c].k()].desc;
    Reason { key, piece: Some(k.id.clone()), piece_name: Some(k.name.clone()), sq: Some(r.sq_name(c)), san: None }
}

fn hanging(r: &Rules, pos: &Position, c: usize, team: usize) -> bool {
    r.attacked_by_enemy(pos, c, team) && !r.attacked_by(pos, c, team)
}

/// Why `mv` (legal in `pos`) is played. `reply` = the engine's expected answer (SAN), if any.
pub fn explain(r: &Rules, pos: &Position, mv: Move, reply: Option<&str>) -> Vec<Reason> {
    let me = pos.side as usize;
    let mut out = Vec::new();
    if mv.from == DUCK {
        return out;
    }
    let mut after = *pos;
    r.apply(&mut after, mv, None);
    crate::core::game::settle(r, &mut after);
    let to = mv.to as usize;
    let moved_val = if mv.from == DROP { 0 } else { r.kinds[pos.cells[mv.from as usize].k()].value };
    let opp_moves = r.legal_moves(&after);
    let check = r.n_teams() == 2 && r.in_check(&after, after.side as usize);
    if check && opp_moves.is_empty() {
        out.push(Reason { key: "mate", ..Default::default() });
        return out;
    }
    if mv.promo > 0 {
        let k = &r.kinds[mv.promo as usize - 1].desc;
        out.push(Reason { key: "promote", piece: Some(k.id.clone()), piece_name: Some(k.name.clone()), sq: Some(r.sq_name(to)), san: None });
    }
    if mv.from == DROP {
        out.push(named(r, &after, to, "drop"));
    }
    if mv.is_capture() {
        // The captured piece (en passant: the pawn beside the target square).
        let victim = if pos.cells[to].is_empty() { pos.ep.map(|(_, c)| c as usize) } else { Some(to) };
        if let Some(v) = victim.filter(|&v| !pos.cells[v].is_empty()) {
            let val = r.kinds[pos.cells[v].k()].value;
            // "Wins material" when it cannot be taken back, or takes more than it risks.
            let free = !r.attacked_by_enemy(&after, to, me) || val > moved_val;
            out.push(named(r, pos, v, if free { "captureFree" } else { "capture" }));
        }
    }
    if check {
        out.push(Reason { key: "check", ..Default::default() });
    }
    if mv.flags & M_CASTLE != 0 {
        out.push(Reason { key: "castle", ..Default::default() });
    }
    let enemy_cells = |p: &Position| -> Vec<usize> {
        (0..r.n_cells()).filter(|&c| !p.cells[c].is_empty() && p.cells[c].team as usize != me && !r.kinds[p.cells[c].k()].desc.royal).collect()
    };
    // New attacks on enemy pieces that matter: undefended ones, or worth more than the attacker.
    let targets: Vec<usize> = enemy_cells(&after)
        .into_iter()
        .filter(|&c| r.attacked_by(&after, c, me) && !r.attacked_by(pos, c, me))
        .filter(|&c| !r.attacked_by(&after, c, after.cells[c].team as usize) || r.kinds[after.cells[c].k()].value > moved_val)
        .collect();
    if targets.len() >= 2 || (check && !targets.is_empty()) {
        let mut f = named(r, &after, targets[0], "fork");
        f.san = targets.get(1).map(|&c| r.sq_name(c));
        out.push(f);
    } else if let Some(&c) = targets.first() {
        out.push(named(r, &after, c, "attacks"));
    }
    if mv.from != DROP {
        let from = mv.from as usize;
        // It ran away from an attack it could not afford.
        if r.attacked_by_enemy(pos, from, me) && (hanging(r, pos, from, me) || moved_val > 100) && !r.attacked_by_enemy(&after, to, me) && !mv.is_capture() {
            out.push(named(r, pos, from, "saves"));
        }
        // A friendly piece that was hanging is now protected.
        if let Some(c) = (0..r.n_cells()).find(|&c| c != from && !pos.cells[c].is_empty() && pos.cells[c].team as usize == me && !r.kinds[pos.cells[c].k()].desc.royal && hanging(r, pos, c, me) && !hanging(r, &after, c, me)) {
            out.push(named(r, pos, c, "protects"));
        }
        let kind = &r.kinds[pos.cells[from].k()];
        let role = format!("{:?}", kind.desc.role).to_lowercase();
        let early = pos.fullmove <= 12;
        if early && r.rank(me, from) == 0 && !kind.desc.royal && role != "pawn" && moved_val < 500 && out.is_empty() {
            out.push(named(r, &after, to, "develop"));
        } else if early && r.standard && matches!(r.sq_name(to).as_str(), "d4" | "e4" | "d5" | "e5") && out.is_empty() {
            out.push(named(r, &after, to, "center"));
        }
    }
    if out.is_empty() {
        out.push(Reason { key: "quiet", ..Default::default() });
    }
    if let Some(s) = reply.filter(|s| !s.is_empty()) {
        out.push(Reason { key: "expects", san: Some(s.to_string()), ..Default::default() });
    }
    out
}

/// Plain English sentence (for logs, the local language model and tests).
pub fn sentence(rs: &[Reason]) -> String {
    rs.iter()
        .map(|x| {
            let p = x.piece_name.clone().unwrap_or_default().to_lowercase();
            let sq = x.sq.clone().unwrap_or_default();
            match x.key {
                "mate" => "it is checkmate".to_string(),
                "promote" => format!("it promotes to a {}", p),
                "drop" => format!("it drops a {} on {}", p, sq),
                "captureFree" => format!("it wins the {} on {}", p, sq),
                "capture" => format!("it trades on {} (takes the {})", sq, p),
                "check" => "it gives check".to_string(),
                "castle" => "it castles: the king is safer".to_string(),
                "fork" => format!("it attacks two pieces at once ({} and {})", sq, x.san.clone().unwrap_or_default()),
                "attacks" => format!("it attacks the {} on {}", p, sq),
                "saves" => format!("it saves the {} from {}", p, sq),
                "protects" => format!("it protects the {} on {}", p, sq),
                "develop" => format!("it develops the {} to {}", p, sq),
                "center" => format!("it takes the centre with {}", sq),
                "expects" => format!("it expects {}", x.san.clone().unwrap_or_default()),
                _ => "it improves the position quietly".to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::notation::from_fen;

    fn keys(fen: &str, uci: &str) -> Vec<&'static str> {
        let r = crate::core::standard_rules();
        let p = from_fen(&r, fen).unwrap();
        let mv = r.parse_uci(&p, uci).unwrap();
        explain(&r, &p, mv, Some("Nf6")).iter().map(|x| x.key).collect()
    }

    #[test]
    fn reasons_are_facts_about_the_position() {
        // Back-rank mate.
        assert_eq!(keys("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "a1a8"), vec!["mate"]);
        // Free queen.
        assert!(keys("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", "d1d5").contains(&"captureFree"));
        // Knight fork of king and rook: check + fork.
        let f = keys("r3k3/8/8/1N6/8/8/8/4K3 w - - 0 1", "b5c7");
        assert!(f.contains(&"check") && f.contains(&"fork"), "{:?}", f);
        // Development in the opening, with the expected reply last.
        assert_eq!(keys("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2", "g1f3"), vec!["develop", "expects"]);
        // Castling.
        assert!(keys("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 10", "e1g1").contains(&"castle"));
        // Running away with an attacked knight.
        assert!(keys("4k3/8/8/4p3/3N4/8/8/4K3 b - - 0 20", "e5d4").contains(&"captureFree"));
        assert!(keys("4k3/8/2p5/3N4/8/8/8/4K3 w - - 0 20", "d5f4").contains(&"saves"));
    }
}
