//! Original evaluation. Works on ANY compiled board: piece-square tables are
//! generated from geometry (centre distance, team-frame rank) instead of fixed
//! 8x8 tables, so custom boards and pieces get sensible values too.
use crate::core::descriptor::Role;
use crate::core::rules::*;
use serde::{Deserialize, Serialize};

/// Style weights. Percent values (100 = neutral) unless noted.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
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
}

impl Default for EvalParams {
    fn default() -> Self {
        EvalParams { material: 100, pst: 100, mobility: 100, king_shield: 100, king_danger: 100, king_attack: 100, pawns: 100, check_bonus: 0, simplify: 0, hanging: 0, contempt: 0 }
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
}

/// Static evaluation, centipawns, from the perspective of team `me`
/// (me minus the average of living opponents).
pub fn evaluate(r: &Rules, t: &EvalTables, p: &EvalParams, pos: &Position, me: usize) -> i32 {
    let nt = t.nt;
    let mut ts = [TeamScore::default(); MAX_TEAMS];
    let mut phase = 0;
    // Pawn files per team, lateral coordinate.
    let mut pawn_files = [[0u8; MAX_LAT]; MAX_TEAMS];
    let two = r.alive_count(pos) == 2;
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
            let lat = lateral(r, team, c);
            if lat < MAX_LAT {
                pawn_files[team][lat] += 1;
            }
        } else if !kind.desc.royal && p.mobility != 0 {
            s.mobility += r.mobility(pos, c) as i32;
        }
    }
    let phase = phase.min(t.max_phase);
    let mut score = [0i32; MAX_TEAMS];
    for team in 0..nt {
        if !r.alive(pos, team) {
            continue;
        }
        let s = ts[team];
        let pst = (s.mg * phase + s.eg * (t.max_phase - phase)) / t.max_phase;
        let mob = s.mobility * (2 * phase + (t.max_phase - phase)) / t.max_phase;
        let mut v = s.material * p.material / 100 + pst * p.pst / 100 + mob * p.mobility / 100;
        v += king_terms(r, p, pos, team, phase, t.max_phase);
        if two && p.pawns != 0 {
            v += pawn_terms(r, pos, team, &pawn_files) * p.pawns / 100;
        }
        if p.hanging != 0 {
            v -= hanging_penalty(r, pos, team) * p.hanging / 100;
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
    out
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
    for dy in -2..=2 {
        for dx in -2..=2 {
            let Some(c) = r.cell(kx + dx, ky + dy) else { continue };
            let pc = pos.cells[c];
            if pc.is_empty() || pc.team as usize == team || r.kinds[pc.k()].desc.role == Role::Pawn || r.kinds[pc.k()].desc.royal {
                continue;
            }
            danger += 10 + r.kinds[pc.k()].value / 60;
        }
    }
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

fn pawn_terms(r: &Rules, pos: &Position, team: usize, files: &[[u8; MAX_LAT]; MAX_TEAMS]) -> i32 {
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
