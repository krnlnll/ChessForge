//! Original evaluation. Works on ANY compiled board: piece-square tables are
//! generated from geometry (centre distance, team-frame rank) instead of fixed
//! 8x8 tables, so custom boards and pieces get sensible values too.
use crate::core::descriptor::Role;
use crate::core::rules::*;
use serde::{Deserialize, Serialize};

/// Style weights. Percent values (100 = neutral) unless noted.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EvalParams {
    pub material: i32,
    pub pst: i32,
    pub mobility: i32,
    /// Own king protection (pawn shield, enemy pieces nearby).
    pub king_shield: i32,
    pub king_danger: i32,
    /// Bonus for OUR pieces swarming the enemy king.
    pub king_attack: i32,
    pub pawns: i32,
    /// Centipawns for the side that has the enemy in check.
    pub check_bonus: i32,
    /// Centipawns: reward trading down when ahead (simplification).
    pub simplify: i32,
    /// Percent of a hanging piece's value counted as a penalty.
    pub hanging: i32,
    /// Centipawns a draw is worth to the engine (negative = avoids draws).
    pub contempt: i32,
    /// Percent: pieces attacked by something cheaper, bishop pair, rooks on open files,
    /// passed pawns escorted by the kings (the structure terms).
    pub threats: i32,
    /// Centipawns for having the move.
    pub tempo: i32,
}

impl Default for EvalParams {
    fn default() -> Self {
        EvalParams { material: 100, pst: 100, mobility: 100, king_shield: 100, king_danger: 100, king_attack: 100, pawns: 100, check_bonus: 0, simplify: 0, hanging: 0, contempt: 0, threats: 100, tempo: 12 }
    }
}

/// Pawn structure results kept by pawn placement (2-team boards): the pawn score of
/// each team and where its passed pawns stand.
#[derive(Clone, Copy, Default)]
struct PawnEntry {
    key: u64,
    score: [i32; 2],
    passed: [[u8; 8]; 2],
    n_passed: [u8; 2],
}

/// A small per-engine cache of pawn structures (pawns move rarely, so most
/// positions of a search share a few structures).
pub struct PawnCache(std::cell::RefCell<Vec<PawnEntry>>);

impl Default for PawnCache {
    fn default() -> Self {
        PawnCache(std::cell::RefCell::new(vec![PawnEntry::default(); 4096]))
    }
}

impl PawnCache {
    pub fn clear(&self) {
        self.0.borrow_mut().iter_mut().for_each(|e| *e = PawnEntry::default());
    }
}

/// Precomputed per-board tables.
pub struct EvalTables {
    /// [kind][team][cell] midgame / endgame PST values.
    mg: Vec<i16>,
    eg: Vec<i16>,
    nc: usize,
    nt: usize,
    max_phase: i32,
}

impl EvalTables {
    pub fn new(r: &Rules) -> EvalTables {
        let (nc, nt, nk) = (r.n_cells(), r.n_teams(), r.kinds.len());
        let mut mg = vec![0i16; nk * nt * nc];
        let mut eg = vec![0i16; nk * nt * nc];
        let cx = (r.w - 1) as f32 / 2.0;
        let cy = (r.h - 1) as f32 / 2.0;
        for (k, kind) in r.kinds.iter().enumerate() {
            for t in 0..nt {
                let extent = if r.teams[t].fwd.0 == 0 { r.h } else { r.w } as f32;
                for c in 0..nc {
                    let (x, y) = r.xy(c);
                    let (fx, fy) = (x as f32 - cx, y as f32 - cy);
                    // 0 at the centre, ~1 at the edge.
                    let centre = (fx.abs() / cx.max(1.0)).max(fy.abs() / cy.max(1.0));
                    let rank = r.rank(t, c) as f32;
                    let adv = rank / (extent - 1.0).max(1.0);
                    let lateral = if r.teams[t].fwd.0 == 0 { fx.abs() / cx.max(1.0) } else { fy.abs() / cy.max(1.0) };
                    let (m, e) = match kind.desc.role {
                        Role::Pawn => (adv * 50.0 + (1.0 - lateral) * 12.0 * (adv > 0.2 && adv < 0.7) as i32 as f32, adv * adv * 120.0),
                        Role::Knight => (25.0 - centre * 45.0, 15.0 - centre * 30.0),
                        Role::Bishop => (12.0 - centre * 20.0, 10.0 - centre * 15.0),
                        Role::Rook => (if (rank - (extent - 2.0)).abs() < 0.5 { 20.0 } else { 0.0 } + (1.0 - lateral) * 5.0, 0.0),
                        Role::Queen => (4.0 - centre * 10.0, 12.0 - centre * 20.0),
                        Role::King => (-adv * 60.0 + lateral * 15.0, 25.0 - centre * 45.0),
                        Role::Other => (10.0 - centre * 18.0, 10.0 - centre * 18.0),
                    };
                    let i = (k * nt + t) * nc + c;
                    mg[i] = m as i16;
                    eg[i] = e as i16;
                }
            }
        }
        let max_phase = (0..nc)
            .filter_map(|c| {
                let p = r.start.cells[c];
                (!p.is_empty()).then(|| r.kinds[p.k()].phase)
            })
            .sum::<i32>()
            .max(1);
        EvalTables { mg, eg, nc, nt, max_phase }
    }
}

const MAX_LAT: usize = 32;

/// Per-team accumulators (fixed size: no heap allocation in the hot path).
#[derive(Default, Clone, Copy)]
struct TeamScore {
    material: i32,
    mg: i32,
    eg: i32,
    mobility: i32,
    pieces: i32,
    pawns: i32,
    /// Material of pieces other than pawns and royals.
    npm: i32,
    bishops: i32,
    knights: i32,
    /// Colour of the last bishop's cell (0 or 1).
    bishop_colour: i32,
    rooks: [u8; 4],
    n_rooks: usize,
}

#[inline]
fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Chebyshev distance between two cells.
#[inline]
fn dist(r: &Rules, a: usize, b: usize) -> i32 {
    let ((ax, ay), (bx, by)) = (r.xy(a), r.xy(b));
    (ax - bx).abs().max((ay - by).abs())
}

/// Static evaluation, centipawns, from the perspective of team `me`
/// (me minus the average of living opponents).
pub fn evaluate(r: &Rules, t: &EvalTables, p: &EvalParams, pos: &Position, me: usize) -> i32 {
    evaluate_with(r, t, p, pos, me, None)
}

/// The same, reusing pawn structures from `cache` when given.
pub fn evaluate_with(r: &Rules, t: &EvalTables, p: &EvalParams, pos: &Position, me: usize, cache: Option<&PawnCache>) -> i32 {
    let nt = t.nt;
    let mut ts = [TeamScore::default(); MAX_TEAMS];
    let mut phase = 0;
    // Pawn files per team, lateral coordinate.
    let mut pawn_files = [[0u8; MAX_LAT]; MAX_TEAMS];
    let two = r.alive_count(pos) == 2;
    let mut pawn_key = 0u64;
    for c in 0..t.nc {
        let pc = pos.cells[c];
        if pc.is_empty() {
            continue;
        }
        let k = pc.k();
        let team = pc.team as usize;
        let kind = &r.kinds[k];
        let s = &mut ts[team];
        if !kind.desc.royal {
            s.material += kind.value;
            s.pieces += 1;
        }
        phase += kind.phase;
        let i = (k * nt + team) * t.nc + c;
        s.mg += t.mg[i] as i32;
        s.eg += t.eg[i] as i32;
        if kind.desc.role == Role::Pawn {
            s.pawns += 1;
            pawn_key ^= mix((c as u64) << 3 | team as u64);
            let lat = lateral(r, team, c);
            if lat < MAX_LAT {
                pawn_files[team][lat] += 1;
            }
        } else if !kind.desc.royal {
            s.npm += kind.value;
            match kind.desc.role {
                Role::Bishop => {
                    s.bishops += 1;
                    let (x, y) = r.xy(c);
                    s.bishop_colour = (x + y) & 1;
                }
                Role::Knight => s.knights += 1,
                Role::Rook if s.n_rooks < 4 => {
                    s.rooks[s.n_rooks] = c as u8;
                    s.n_rooks += 1;
                }
                _ => {}
            }
            if p.mobility != 0 {
                s.mobility += r.mobility(pos, c) as i32;
            }
        }
    }
    let phase = phase.min(t.max_phase);
    let mp = t.max_phase;
    let taper = |mg: i32, eg: i32| (mg * phase + eg * (mp - phase)) / mp;
    // Pawn structure, from the cache when this placement was seen before.
    let structure = two && nt == 2 && p.pawns != 0;
    let mut pe = PawnEntry::default();
    if structure {
        let slot = (pawn_key >> 52) as usize;
        let hit = cache.and_then(|c| {
            let e = c.0.borrow()[slot];
            (e.key == pawn_key && e.key != 0).then_some(e)
        });
        pe = match hit {
            Some(e) => e,
            None => {
                let mut e = PawnEntry { key: pawn_key, ..Default::default() };
                for team in 0..2 {
                    e.score[team] = pawn_terms(r, pos, team, &pawn_files, &mut e.passed[team], &mut e.n_passed[team]);
                }
                if let Some(c) = cache {
                    if pawn_key != 0 {
                        c.0.borrow_mut()[slot] = e;
                    }
                }
                e
            }
        };
    }
    let mut score = [0i32; MAX_TEAMS];
    for team in 0..nt {
        if !r.alive(pos, team) {
            continue;
        }
        let s = ts[team];
        let pst = taper(s.mg, s.eg);
        let mob = s.mobility * (2 * phase + (mp - phase)) / mp;
        let mut v = s.material * p.material / 100 + pst * p.pst / 100 + mob * p.mobility / 100;
        v += king_terms(r, p, pos, team, phase, mp);
        if structure && team < 2 {
            v += pe.score[team] * p.pawns / 100;
        } else if two && p.pawns != 0 {
            let (mut pp, mut np) = ([0u8; 8], 0u8);
            v += pawn_terms(r, pos, team, &pawn_files, &mut pp, &mut np) * p.pawns / 100;
        }
        if p.hanging != 0 {
            v -= hanging_penalty(r, pos, team) * p.hanging / 100;
        }
        if two && nt == 2 && p.threats != 0 {
            let enemy = 1 - team;
            let mut x = 0;
            if s.bishops >= 2 {
                x += taper(30, 50);
            }
            for &rc in &s.rooks[..s.n_rooks] {
                let f = lateral(r, team, rc as usize);
                if f < MAX_LAT && pawn_files[team][f] == 0 {
                    x += if pawn_files[enemy][f] == 0 { taper(25, 10) } else { taper(12, 5) };
                }
            }
            if structure {
                x += passed_kings(r, pos, team, &pe.passed[team][..pe.n_passed[team] as usize], mp - phase, mp);
            }
            x -= threats(r, pos, team);
            v += x * p.threats / 100;
        }
        v += variant_terms(r, pos, team);
        score[team] = v;
    }
    let mut opp = 0;
    let mut n_opp = 0;
    for team in 0..nt {
        if team != me && r.alive(pos, team) {
            opp += score[team];
            n_opp += 1;
        }
    }
    let mut out = score[me] - if n_opp > 0 { opp / n_opp } else { 0 };
    if p.simplify != 0 && two {
        // When ahead, fewer pieces on the board is better (Capablanca-like trading).
        let total: i32 = ts.iter().map(|s| s.pieces).sum();
        let ahead = (ts[me].material - opp / n_opp.max(1)).signum();
        out += ahead * p.simplify * (32 - total.min(32)) / 8;
    }
    if p.check_bonus != 0 && two {
        let side = pos.side as usize;
        if r.in_check(pos, side) {
            out += if side == me { -p.check_bonus } else { p.check_bonus };
        }
    }
    if two && nt == 2 && r.board.royal_rule == crate::core::descriptor::RoyalRule::Checkmate && !r.board.antichess && !r.board.drops {
        out = endgame_scale(r, pos, &ts, me, out);
        out += if pos.side as usize == me { p.tempo } else { -p.tempo };
    }
    out
}

/// Endgames: a side with no pawns and less than a minor piece more cannot win
/// (scaled down), opposite-coloured bishops alone are drawish (halved), and a bare
/// king is driven to the edge (the right corner with bishop and knight).
fn endgame_scale(r: &Rules, pos: &Position, ts: &[TeamScore; MAX_TEAMS], me: usize, out: i32) -> i32 {
    let strong = if out > 0 { me } else { 1 - me };
    let weak = 1 - strong;
    let (s, w) = (ts[strong], ts[weak]);
    let mut v = out;
    if s.pawns == 0 && s.npm - w.npm < 400 {
        // Two knights cannot force mate at all.
        v /= if s.knights == 2 && s.bishops == 0 && s.n_rooks == 0 && s.npm < 800 { 8 } else { 4 };
    } else if s.npm == w.npm && s.bishops == 1 && w.bishops == 1 && s.npm == r.kinds.iter().find(|k| k.desc.role == Role::Bishop).map_or(-1, |k| k.value) && s.bishop_colour != w.bishop_colour {
        v /= 2;
    }
    // Mop-up: a lone king against enough material to mate.
    let (sk, wk) = (pos.royal[strong], pos.royal[weak]);
    if w.pawns == 0 && w.npm == 0 && sk != NO_SQ && wk != NO_SQ && (s.npm >= 500 || (s.bishops >= 1 && s.knights >= 1)) {
        let wk = wk as usize;
        let (x, y) = r.xy(wk);
        let edge = (x.min(r.w - 1 - x)).min(y.min(r.h - 1 - y));
        let mut bonus = (3 - edge.min(3)) * 40 + (8 - dist(r, sk as usize, wk).min(8)) * 12;
        if s.bishops == 1 && s.knights >= 1 && s.npm < 800 {
            // Bishop and knight mate only in a corner of the bishop's colour.
            let corners = [(0, 0), (r.w - 1, 0), (0, r.h - 1), (r.w - 1, r.h - 1)];
            let d = corners.iter().filter(|&&(cx, cy)| (cx + cy) & 1 == s.bishop_colour).map(|&(cx, cy)| (cx - x).abs().max((cy - y).abs())).min().unwrap_or(0);
            bonus += (7 - d.min(7)) * 25;
        }
        v += if strong == me { bonus } else { -bonus };
    }
    v
}

/// Passed pawns in the endgame: the own king near the square in front helps, the
/// enemy king near it stops the pawn, and a piece standing in front blocks it.
fn passed_kings(r: &Rules, pos: &Position, team: usize, passed: &[u8], eg: i32, mp: i32) -> i32 {
    let enemy = 1 - team;
    let (ok, ek) = (pos.royal[team], pos.royal[enemy]);
    let extent = if r.teams[team].fwd.0 == 0 { r.h } else { r.w };
    let f = r.teams[team].fwd;
    let mut v = 0;
    for &c in passed {
        let c = c as usize;
        let rank8 = r.rank(team, c) * 7 / (extent - 1).max(1);
        let (x, y) = r.xy(c);
        let Some(front) = r.cell(x + f.0, y + f.1) else { continue };
        let w = (rank8 - 2).max(0);
        let mut b = 0;
        if ok != NO_SQ && ek != NO_SQ {
            b += (5 * dist(r, ek as usize, front).min(5) - 2 * dist(r, ok as usize, front).min(5)) * w;
        }
        if !pos.cells[front].is_empty() {
            b -= rank8 * rank8 * 2;
        }
        v += b;
    }
    v * eg / mp
}

/// Pieces attacked by something cheaper (a pawn on a knight, a minor on a rook...).
fn threats(r: &Rules, pos: &Position, team: usize) -> i32 {
    let mut pen = 0;
    for c in 0..r.n_cells() {
        let pc = pos.cells[c];
        if pc.is_empty() || pc.team as usize != team {
            continue;
        }
        let k = &r.kinds[pc.k()];
        if k.desc.royal || k.desc.role == Role::Pawn || k.value < 250 {
            continue;
        }
        if let Some((_, by)) = r.least_attacker(pos, c, 1 - team) {
            if by < k.value {
                pen += ((k.value - by) / 8).min(70);
            }
        }
    }
    pen
}

/// Variant goals: checks already given, the royal's distance to the hill, pieces in hand.
fn variant_terms(r: &Rules, pos: &Position, team: usize) -> i32 {
    let mut v = 0;
    if r.board.antichess {
        // Losing chess: every piece you still have counts against you (this
        // cancels the normal material term and turns it around).
        let mine: i32 = (0..r.n_cells()).map(|c| pos.cells[c]).filter(|p| !p.is_empty() && p.team as usize == team).map(|p| r.kinds[p.k()].value).sum();
        v -= 2 * mine;
    }
    if let Some(n) = r.board.checks_to_win {
        v += pos.checks[team] as i32 * 500 / n.max(1) as i32;
    }
    if r.has_goal() && pos.royal[team] != NO_SQ {
        v += (6 - r.goal_dist[pos.royal[team] as usize].min(6)) * 30;
    }
    if r.board.drops && team < 2 {
        for (k, &n) in pos.hand[team].iter().enumerate().take(r.kinds.len()) {
            v += n as i32 * r.kinds[k].value * 11 / 10;
        }
    }
    v
}

#[inline]
fn lateral(r: &Rules, team: usize, c: usize) -> usize {
    let (x, y) = r.xy(c);
    (if r.teams[team].fwd.0 == 0 { x } else { y }) as usize
}

fn king_terms(r: &Rules, p: &EvalParams, pos: &Position, team: usize, phase: i32, max_phase: i32) -> i32 {
    let k = pos.royal[team];
    if k == NO_SQ {
        return 0;
    }
    let (kx, ky) = r.xy(k as usize);
    let f = r.teams[team].fwd;
    let rt = r.teams[team].right;
    let mut shield = 0;
    for s in [-1, 0, 1] {
        for d in 1..=2 {
            if let Some(c) = r.cell(kx + f.0 * d + rt.0 * s, ky + f.1 * d + rt.1 * s) {
                let pc = pos.cells[c];
                if !pc.is_empty() && pc.team as usize == team && r.kinds[pc.k()].desc.role == Role::Pawn {
                    shield += if d == 1 { 14 } else { 7 };
                }
            }
        }
    }
    let mut danger = 0;
    let mut attack = 0;
    let mut attackers = 0usize;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let Some(c) = r.cell(kx + dx, ky + dy) else { continue };
            let pc = pos.cells[c];
            if pc.is_empty() || pc.team as usize == team || r.kinds[pc.k()].desc.role == Role::Pawn || r.kinds[pc.k()].desc.royal {
                continue;
            }
            danger += 10 + r.kinds[pc.k()].value / 60;
            attackers += 1;
        }
    }
    // One attacker alone rarely mates; each extra one makes the others count more.
    const WEIGHT: [i32; 8] = [0, 50, 100, 140, 170, 190, 200, 200];
    danger = danger * WEIGHT[attackers.min(7)] / 100;
    // Our pieces near each enemy king.
    for e in 0..r.n_teams() {
        if e == team || !r.alive(pos, e) || pos.royal[e] == NO_SQ {
            continue;
        }
        let (ex, ey) = r.xy(pos.royal[e] as usize);
        for dy in -2..=2 {
            for dx in -2..=2 {
                let Some(c) = r.cell(ex + dx, ey + dy) else { continue };
                let pc = pos.cells[c];
                if !pc.is_empty() && pc.team as usize == team && !r.kinds[pc.k()].desc.royal && r.kinds[pc.k()].desc.role != Role::Pawn {
                    attack += 6 + r.kinds[pc.k()].value / 100;
                }
            }
        }
    }
    // King terms matter in the middlegame only.
    (shield * p.king_shield / 100 - danger * p.king_danger / 100 + attack * p.king_attack / 100) * phase / max_phase
}

fn pawn_terms(r: &Rules, pos: &Position, team: usize, files: &[[u8; MAX_LAT]; MAX_TEAMS], passed_out: &mut [u8; 8], n_passed: &mut u8) -> i32 {
    let enemy = (0..r.n_teams()).find(|&e| e != team && r.alive(pos, e));
    let mut v = 0;
    let my = &files[team];
    for f in 0..MAX_LAT {
        if my[f] > 1 {
            v -= 12 * (my[f] as i32 - 1);
        }
        if my[f] > 0 {
            let l = if f > 0 { my[f - 1] } else { 0 };
            let rr = if f + 1 < MAX_LAT { my[f + 1] } else { 0 };
            if l == 0 && rr == 0 {
                v -= 10 * my[f] as i32;
            }
        }
    }
    let Some(enemy) = enemy else { return v };
    for c in 0..r.n_cells() {
        let pc = pos.cells[c];
        if pc.is_empty() || pc.team as usize != team || r.kinds[pc.k()].desc.role != Role::Pawn {
            continue;
        }
        let lat = lateral(r, team, c) as i32;
        let rank = r.rank(team, c);
        let mut passed = true;
        for e in 0..r.n_cells() {
            let ep = pos.cells[e];
            if ep.is_empty() || ep.team as usize != enemy || r.kinds[ep.k()].desc.role != Role::Pawn {
                continue;
            }
            if (lateral(r, team, e) as i32 - lat).abs() <= 1 && r.rank(team, e) > rank {
                passed = false;
                break;
            }
        }
        if passed {
            v += 10 + rank * rank * 3;
            if (*n_passed as usize) < passed_out.len() {
                passed_out[*n_passed as usize] = c as u8;
                *n_passed += 1;
            }
        }
    }
    v
}

fn hanging_penalty(r: &Rules, pos: &Position, team: usize) -> i32 {
    let mut pen = 0;
    for c in 0..r.n_cells() {
        let pc = pos.cells[c];
        if pc.is_empty() || pc.team as usize != team || r.kinds[pc.k()].desc.royal {
            continue;
        }
        if r.attacked_by_enemy(pos, c, team) && !r.attacked_by(pos, c, team) {
            pen += r.kinds[pc.k()].value / 4;
        }
    }
    pen
}
