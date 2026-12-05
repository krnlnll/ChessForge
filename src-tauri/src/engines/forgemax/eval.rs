//! ForgeMAX's hand-written evaluation: every weight is a (middlegame, endgame) pair
//! in one flat table, so the tuner can fit all of them from games. The evaluation
//! is linear in the weights apart from the endgame scale, which lets the tuner read
//! a position's "trace" (how often each weight applies) instead of re-evaluating.
use super::bitboard::*;
use super::board::*;

pub const MAT: usize = 0;
pub const PST: usize = MAT + 6;
pub const MOB_N: usize = PST + 6 * 64;
pub const MOB_B: usize = MOB_N + 9;
pub const MOB_R: usize = MOB_B + 14;
pub const MOB_Q: usize = MOB_R + 15;
pub const PASSED: usize = MOB_Q + 28;
pub const DOUBLED: usize = PASSED + 8;
pub const ISOLATED: usize = DOUBLED + 1;
pub const SUPPORTED: usize = ISOLATED + 1;
pub const PHALANX: usize = SUPPORTED + 1;
pub const BISHOP_PAIR: usize = PHALANX + 1;
pub const ROOK_OPEN: usize = BISHOP_PAIR + 1;
pub const ROOK_SEMI: usize = ROOK_OPEN + 1;
pub const SHIELD: usize = ROOK_SEMI + 1;
pub const KING_ATT: usize = SHIELD + 1;
pub const THREAT_PAWN: usize = KING_ATT + 4;
pub const THREAT_MINOR: usize = THREAT_PAWN + 1;
pub const THREAT_ROOK: usize = THREAT_MINOR + 1;
pub const HANGING: usize = THREAT_ROOK + 1;
pub const PASSED_OWN_KING: usize = HANGING + 1;
pub const PASSED_ENEMY_KING: usize = PASSED_OWN_KING + 1;
pub const PASSED_BLOCKED: usize = PASSED_ENEMY_KING + 1;
pub const KING_OPEN: usize = PASSED_BLOCKED + 1;
pub const TEMPO: usize = KING_OPEN + 1;
pub const N_PARAMS: usize = TEMPO + 1;

/// (middlegame, endgame) weights.
pub type Weights = [[i32; 2]; N_PARAMS];

const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
pub const MAX_PHASE: i32 = 24;

/// Weights fitted by Texel tuning (`chessforge-lab texel`); empty until a tuning run
/// is kept, then one "mg eg" pair per line.
const TUNED: &str = include_str!("weights.txt");

/// Read weights written by `train::weights_text`.
pub fn parse(text: &str) -> Option<Weights> {
    let pairs: Vec<[i32; 2]> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split_whitespace().map(|x| x.parse::<i32>());
            match (it.next(), it.next()) {
                (Some(Ok(a)), Some(Ok(b))) => Some([a, b]),
                _ => None,
            }
        })
        .collect::<Option<Vec<_>>>()?;
    pairs.try_into().ok()
}

/// The playing weights: the tuned ones when present, else the starting shapes.
pub fn initial() -> Weights {
    parse(TUNED).unwrap_or_else(formula)
}

/// The starting weights: the same ideas as the app's generic engine (piece-square
/// shapes from distance to the centre and advancement), before any tuning.
pub fn formula() -> Weights {
    let mut w = [[0i32; 2]; N_PARAMS];
    for (t, v) in [(0, [90, 110]), (1, [320, 300]), (2, [330, 320]), (3, [480, 520]), (4, [940, 960]), (5, [0, 0])] {
        w[MAT + t] = v;
    }
    for t in 0..6 {
        for sq in 0..64 {
            let (f, r) = (file_of(sq) as f32, rank_of(sq) as f32);
            let centre = ((f - 3.5).abs() / 3.5).max((r - 3.5).abs() / 3.5);
            let lateral = (f - 3.5).abs() / 3.5;
            let adv = r / 7.0;
            let (m, e) = match t {
                0 => (adv * 50.0 + (1.0 - lateral) * 12.0 * ((adv > 0.2 && adv < 0.7) as i32 as f32), adv * adv * 120.0),
                1 => (25.0 - centre * 45.0, 15.0 - centre * 30.0),
                2 => (12.0 - centre * 20.0, 10.0 - centre * 15.0),
                3 => (if r == 6.0 { 20.0 } else { 0.0 } + (1.0 - lateral) * 5.0, 0.0),
                4 => (4.0 - centre * 10.0, 12.0 - centre * 20.0),
                _ => (-adv * 60.0 + lateral * 15.0, 25.0 - centre * 45.0),
            };
            let pawn_edge = t == 0 && (r == 0.0 || r == 7.0);
            w[PST + t * 64 + sq] = if pawn_edge { [0, 0] } else { [m as i32, e as i32] };
        }
    }
    for (base, n, centre) in [(MOB_N, 9, 4), (MOB_B, 14, 6), (MOB_R, 15, 7), (MOB_Q, 28, 13)] {
        for k in 0..n {
            let d = k as i32 - centre;
            w[base + k] = [2 * d, d];
        }
    }
    for (rr, v) in [0, 5, 10, 20, 35, 60, 100, 0].iter().enumerate() {
        w[PASSED + rr] = [v / 2, *v];
    }
    w[DOUBLED] = [-10, -20];
    w[ISOLATED] = [-10, -12];
    w[SUPPORTED] = [8, 6];
    w[PHALANX] = [6, 4];
    w[BISHOP_PAIR] = [30, 50];
    w[ROOK_OPEN] = [25, 10];
    w[ROOK_SEMI] = [12, 5];
    w[SHIELD] = [10, 0];
    w[KING_ATT] = [8, 0];
    w[KING_ATT + 1] = [8, 0];
    w[KING_ATT + 2] = [12, 0];
    w[KING_ATT + 3] = [20, 0];
    w[THREAT_PAWN] = [40, 30];
    w[THREAT_MINOR] = [25, 20];
    w[THREAT_ROOK] = [25, 20];
    w[HANGING] = [-15, -15];
    w[PASSED_OWN_KING] = [0, -2];
    w[PASSED_ENEMY_KING] = [0, 5];
    w[PASSED_BLOCKED] = [-2, -4];
    w[KING_OPEN] = [-20, 0];
    w[TEMPO] = [12, 12];
    w
}

/// Receives each weight's use: `n` = White's count minus Black's.
pub trait Acc {
    fn add(&mut self, idx: usize, n: i32);
}

/// Sums the weights while evaluating.
pub struct Sum<'a> {
    pub w: &'a Weights,
    pub mg: i32,
    pub eg: i32,
}

impl Acc for Sum<'_> {
    #[inline(always)]
    fn add(&mut self, idx: usize, n: i32) {
        self.mg += self.w[idx][0] * n;
        self.eg += self.w[idx][1] * n;
    }
}

/// Collects the trace of a position for the tuner.
#[derive(Default)]
pub struct Trace {
    pub terms: Vec<(u16, i16)>,
}

impl Acc for Trace {
    fn add(&mut self, idx: usize, n: i32) {
        if n != 0 {
            match self.terms.iter_mut().find(|(i, _)| *i as usize == idx) {
                Some(t) => t.1 += n as i16,
                None => self.terms.push((idx as u16, n as i16)),
            }
        }
    }
}

#[inline(always)]
fn relative(color: usize, sq: usize) -> usize {
    if color == WHITE {
        sq
    } else {
        sq ^ 56
    }
}

#[inline(always)]
fn dist(a: usize, b: usize) -> i32 {
    (file_of(a) as i32 - file_of(b) as i32).abs().max((rank_of(a) as i32 - rank_of(b) as i32).abs())
}

fn pawn_attacks(b: &Board, color: usize) -> Bb {
    let p = b.of(color, PAWN_T);
    if color == WHITE {
        ((p & !FILE_A) << 7) | ((p & !FILE_H) << 9)
    } else {
        ((p & !FILE_A) >> 9) | ((p & !FILE_H) >> 7)
    }
}

/// Squares in front of `sq` on its file and the two next to it (passed-pawn span).
fn front_span(color: usize, sq: usize) -> Bb {
    let f = file_of(sq);
    let mut files = FILE_A << f;
    if f > 0 {
        files |= FILE_A << (f - 1);
    }
    if f < 7 {
        files |= FILE_A << (f + 1);
    }
    let r = rank_of(sq);
    let ahead = if color == WHITE { if r >= 7 { 0 } else { !0u64 << ((r + 1) * 8) } } else if r == 0 { 0 } else { !0u64 >> ((8 - r) * 8) };
    files & ahead
}

/// Everything except the endgame scale; returns the phase (0..24).
pub fn terms<A: Acc>(b: &Board, acc: &mut A) -> i32 {
    let occ = b.occ();
    let mut phase = 0;
    let pawn_att = [pawn_attacks(b, WHITE), pawn_attacks(b, BLACK)];
    let mut attacks = [0u64; 2];
    let mut zone_att = [[0i32; 4]; 2];
    let kings = [b.king_sq(WHITE), b.king_sq(BLACK)];
    let zones = [KING[kings[0]] | bit(kings[0]), KING[kings[1]] | bit(kings[1])];
    for c in 0..2 {
        let sign = if c == WHITE { 1 } else { -1 };
        let them = c ^ 1;
        attacks[c] = pawn_att[c] | KING[kings[c]];
        let mob_area = !(b.colors[c] | pawn_att[them]);
        for t in 0..6 {
            let mut pcs = b.of(c, t);
            acc.add(MAT + t, sign * pcs.count_ones() as i32);
            while pcs != 0 {
                let sq = pop(&mut pcs);
                phase += PHASE[t];
                acc.add(PST + t * 64 + relative(c, sq), sign);
                let att = match t {
                    KNIGHT_T => KNIGHT[sq],
                    BISHOP_T => bishop_attacks(sq, occ ^ b.of(c, QUEEN_T)),
                    ROOK_T => rook_attacks(sq, occ ^ b.of(c, QUEEN_T) ^ b.of(c, ROOK_T)),
                    QUEEN_T => queen_attacks(sq, occ),
                    _ => continue,
                };
                attacks[c] |= att;
                let mob = (att & mob_area).count_ones() as usize;
                let base = [0, MOB_N, MOB_B, MOB_R, MOB_Q][t];
                acc.add(base + mob, sign);
                let z = (att & zones[them]).count_ones() as i32;
                if z > 0 {
                    zone_att[c][t - 1] += z;
                }
                if t == ROOK_T {
                    let file = FILE_A << file_of(sq);
                    if file & b.of(c, PAWN_T) == 0 {
                        acc.add(if file & b.of(them, PAWN_T) == 0 { ROOK_OPEN } else { ROOK_SEMI }, sign);
                    }
                }
            }
        }
        if b.of(c, BISHOP_T).count_ones() >= 2 {
            acc.add(BISHOP_PAIR, sign);
        }
    }
    for c in 0..2 {
        let sign = if c == WHITE { 1 } else { -1 };
        let them = c ^ 1;
        let mine = b.of(c, PAWN_T);
        let theirs = b.of(them, PAWN_T);
        let mut p = mine;
        while p != 0 {
            let sq = pop(&mut p);
            let f = file_of(sq);
            let file = FILE_A << f;
            let rr = rank_of(relative(c, sq));
            let adj = (if f > 0 { FILE_A << (f - 1) } else { 0 }) | (if f < 7 { FILE_A << (f + 1) } else { 0 });
            if mine & adj == 0 {
                acc.add(ISOLATED, sign);
            }
            if PAWN[them][sq] & mine != 0 {
                acc.add(SUPPORTED, sign);
            }
            if adj & mine & (RANK_1 << (rank_of(sq) * 8)) != 0 {
                acc.add(PHALANX, sign);
            }
            if front_span(c, sq) & file & mine != 0 {
                acc.add(DOUBLED, sign);
            }
            if front_span(c, sq) & theirs == 0 {
                acc.add(PASSED + rr, sign);
                let ahead = if c == WHITE { sq + 8 } else { sq.wrapping_sub(8) };
                if ahead < 64 {
                    let w = (rr as i32 - 2).max(0);
                    acc.add(PASSED_OWN_KING, sign * dist(kings[c], ahead) * w);
                    acc.add(PASSED_ENEMY_KING, sign * dist(kings[them], ahead) * w);
                    if occ & bit(ahead) != 0 {
                        acc.add(PASSED_BLOCKED, sign * rr as i32);
                    }
                }
            }
        }
        // King: the pawn shield, an open file, and the pieces aiming at its zone.
        let k = kings[c];
        let kf = file_of(k);
        let mut shield_files = FILE_A << kf;
        if kf > 0 {
            shield_files |= FILE_A << (kf - 1);
        }
        if kf < 7 {
            shield_files |= FILE_A << (kf + 1);
        }
        let kr = rank_of(k);
        let rows = if c == WHITE { (RANK_1 << ((kr + 1).min(7) * 8)) | (RANK_1 << ((kr + 2).min(7) * 8)) } else { (RANK_1 << (kr.saturating_sub(1) * 8)) | (RANK_1 << (kr.saturating_sub(2) * 8)) };
        acc.add(SHIELD, sign * (mine & shield_files & rows).count_ones() as i32);
        if mine & (FILE_A << kf) == 0 {
            acc.add(KING_OPEN, sign);
        }
        for t in 0..4 {
            acc.add(KING_ATT + t, sign * zone_att[c][t]);
        }
        // Threats: our pawns on their pieces, minors on rooks and queens, rooks on
        // queens, and their pieces we attack that nothing defends.
        let their_pieces = b.colors[them] & !b.pieces[PAWN_T] & !b.pieces[KING_T];
        acc.add(THREAT_PAWN, sign * (pawn_att[c] & their_pieces).count_ones() as i32);
        let (mut minor_att, mut rook_att) = (0, 0);
        for t in [KNIGHT_T, BISHOP_T, ROOK_T] {
            let mut pcs = b.of(c, t);
            while pcs != 0 {
                let sq = pop(&mut pcs);
                match t {
                    KNIGHT_T => minor_att |= KNIGHT[sq],
                    BISHOP_T => minor_att |= bishop_attacks(sq, occ),
                    _ => rook_att |= rook_attacks(sq, occ),
                }
            }
        }
        acc.add(THREAT_MINOR, sign * (minor_att & (b.of(them, ROOK_T) | b.of(them, QUEEN_T))).count_ones() as i32);
        acc.add(THREAT_ROOK, sign * (rook_att & b.of(them, QUEEN_T)).count_ones() as i32);
        // Their loose pieces count against them (so a plus for us).
        acc.add(HANGING, -sign * (b.colors[them] & !b.pieces[KING_T] & attacks[c] & !attacks[them]).count_ones() as i32);
    }
    acc.add(TEMPO, if b.stm == WHITE { 1 } else { -1 });
    phase.min(MAX_PHASE)
}

/// Endgame scale out of 64 for the side that is ahead (White's score `v`).
pub fn scale(b: &Board, v: i32) -> i32 {
    let strong = if v > 0 { WHITE } else { BLACK };
    let weak = strong ^ 1;
    let npm = |c: usize| b.of(c, KNIGHT_T).count_ones() as i32 * 3 + b.of(c, BISHOP_T).count_ones() as i32 * 3 + b.of(c, ROOK_T).count_ones() as i32 * 5 + b.of(c, QUEEN_T).count_ones() as i32 * 9;
    if b.of(strong, PAWN_T) == 0 && npm(strong) - npm(weak) <= 3 {
        // No pawns and at most a minor up: hard or impossible to win.
        return if npm(strong) <= 3 || (b.of(strong, KNIGHT_T).count_ones() == 2 && npm(strong) == 6) { 4 } else { 16 };
    }
    let wb = b.of(WHITE, BISHOP_T);
    let bb = b.of(BLACK, BISHOP_T);
    if npm(WHITE) == 3 && npm(BLACK) == 3 && wb.count_ones() == 1 && bb.count_ones() == 1 && ((wb & DARK != 0) != (bb & DARK != 0)) {
        return 32; // opposite-coloured bishops
    }
    64
}

/// Mop-up: a bare king is driven to the edge (the bishop's corner with B+N).
fn mop_up(b: &Board, v: i32) -> i32 {
    let strong = if v > 0 { WHITE } else { BLACK };
    let weak = strong ^ 1;
    if b.colors[weak] != b.of(weak, KING_T) || b.of(strong, PAWN_T) != 0 {
        return 0;
    }
    let (sk, wk) = (b.king_sq(strong), b.king_sq(weak));
    let (f, r) = (file_of(wk) as i32, rank_of(wk) as i32);
    let edge = f.min(7 - f).min(r.min(7 - r));
    let mut bonus = (3 - edge.min(3)) * 40 + (8 - dist(sk, wk)) * 12;
    let bish = b.of(strong, BISHOP_T);
    if bish.count_ones() == 1 && b.of(strong, KNIGHT_T) != 0 && b.of(strong, ROOK_T) | b.of(strong, QUEEN_T) == 0 {
        let dark = bish & DARK != 0;
        let corners: [usize; 2] = if dark { [0, 63] } else { [7, 56] };
        let d = corners.iter().map(|&c| dist(c, wk)).min().unwrap_or(0);
        bonus += (7 - d) * 25;
    }
    if strong == WHITE {
        bonus
    } else {
        -bonus
    }
}

/// Static evaluation in centipawns for the side to move.
pub fn evaluate(b: &Board, w: &Weights) -> i32 {
    let mut s = Sum { w, mg: 0, eg: 0 };
    let phase = terms(b, &mut s);
    let v = (s.mg * phase + s.eg * (MAX_PHASE - phase)) / MAX_PHASE;
    let v = v * scale(b, v) / 64 + mop_up(b, v);
    if b.stm == WHITE {
        v
    } else {
        -v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mirror(fen: &str) -> String {
        let mut p = fen.split_whitespace();
        let rows: Vec<String> = p.next().unwrap().split('/').rev().map(|r| r.chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect()).collect();
        let side = if p.next() == Some("w") { "b" } else { "w" };
        let castle: String = p.next().unwrap_or("-").chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect();
        format!("{} {} {} - 0 1", rows.join("/"), side, castle)
    }

    #[test]
    fn evaluation_is_colour_symmetric() {
        let w = initial();
        for fen in [START_FEN, "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4", "8/5k2/3p4/1p1Pp2p/pP2Pp1P/P4P1K/8/8 b - - 99 50", "4k3/8/8/8/8/8/4P3/4K2R w K - 0 1", "8/8/8/4k3/8/8/2B5/K1N5 w - - 0 1"] {
            let a = Board::from_fen(fen).unwrap();
            let b = Board::from_fen(&mirror(fen)).unwrap();
            assert_eq!(evaluate(&a, &w), evaluate(&b, &w), "{}", fen);
        }
    }

    #[test]
    fn trace_matches_the_sum() {
        let w = initial();
        let b = Board::from_fen("r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4").unwrap();
        let mut t = Trace::default();
        let phase = terms(&b, &mut t);
        let (mg, eg) = t.terms.iter().fold((0, 0), |(m, e), &(i, n)| (m + w[i as usize][0] * n as i32, e + w[i as usize][1] * n as i32));
        let mut s = Sum { w: &w, mg: 0, eg: 0 };
        assert_eq!(terms(&b, &mut s), phase);
        assert_eq!((mg, eg), (s.mg, s.eg));
    }
}
