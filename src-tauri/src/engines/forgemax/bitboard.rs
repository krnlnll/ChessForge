//! Bitboards for the 8x8 board (a1 = bit 0, h8 = bit 63): leaper attacks built at
//! compile time, slider attacks from magic tables found at start-up with a fixed
//! seed (the same tables every run).
use std::sync::OnceLock;

pub type Bb = u64;

pub const FILE_A: Bb = 0x0101_0101_0101_0101;
pub const FILE_H: Bb = FILE_A << 7;
pub const RANK_1: Bb = 0xFF;
pub const RANK_2: Bb = RANK_1 << 8;
pub const RANK_4: Bb = RANK_1 << 24;
pub const RANK_5: Bb = RANK_1 << 32;
pub const RANK_7: Bb = RANK_1 << 48;
pub const RANK_8: Bb = RANK_1 << 56;
pub const DARK: Bb = 0xAA55_AA55_AA55_AA55;

#[inline(always)]
pub const fn bit(sq: usize) -> Bb {
    1u64 << sq
}

#[inline(always)]
pub fn lsb(b: Bb) -> usize {
    b.trailing_zeros() as usize
}

/// Iterate the set squares of a bitboard.
#[inline(always)]
pub fn pop(b: &mut Bb) -> usize {
    let s = b.trailing_zeros() as usize;
    *b &= *b - 1;
    s
}

#[inline(always)]
pub const fn file_of(sq: usize) -> usize {
    sq & 7
}

#[inline(always)]
pub const fn rank_of(sq: usize) -> usize {
    sq >> 3
}

const fn leaper(deltas: &[(i32, i32)]) -> [Bb; 64] {
    let mut t = [0u64; 64];
    let mut sq = 0;
    while sq < 64 {
        let (f, r) = ((sq % 8) as i32, (sq / 8) as i32);
        let mut i = 0;
        while i < deltas.len() {
            let (nf, nr) = (f + deltas[i].0, r + deltas[i].1);
            if nf >= 0 && nf < 8 && nr >= 0 && nr < 8 {
                t[sq] |= 1u64 << (nr * 8 + nf);
            }
            i += 1;
        }
        sq += 1;
    }
    t
}

pub const KNIGHT: [Bb; 64] = leaper(&[(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)]);
pub const KING: [Bb; 64] = leaper(&[(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)]);
/// Squares a pawn of each colour on `sq` attacks.
pub const PAWN: [[Bb; 64]; 2] = [leaper(&[(-1, 1), (1, 1)]), leaper(&[(-1, -1), (1, -1)])];

const ROOK_DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const BISHOP_DIRS: [(i32, i32); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];

/// Ray attacks from `sq` stopping at (and including) the first blocker.
fn slide(sq: usize, occ: Bb, dirs: &[(i32, i32); 4]) -> Bb {
    let mut a = 0;
    for &(df, dr) in dirs {
        let (mut f, mut r) = ((sq % 8) as i32 + df, (sq / 8) as i32 + dr);
        while (0..8).contains(&f) && (0..8).contains(&r) {
            let s = (r * 8 + f) as usize;
            a |= bit(s);
            if occ & bit(s) != 0 {
                break;
            }
            f += df;
            r += dr;
        }
    }
    a
}

/// The relevant occupancy mask: the rays without the board edge they end on.
fn mask(sq: usize, dirs: &[(i32, i32); 4]) -> Bb {
    let mut m = 0;
    for &(df, dr) in dirs {
        let (mut f, mut r) = ((sq % 8) as i32 + df, (sq / 8) as i32 + dr);
        while (0..8).contains(&(f + df)) && (0..8).contains(&(r + dr)) {
            m |= bit((r * 8 + f) as usize);
            f += df;
            r += dr;
        }
    }
    m
}

#[derive(Clone, Copy, Default)]
struct Magic {
    mask: Bb,
    magic: u64,
    shift: u32,
    offset: usize,
}

pub struct Tables {
    rook: [Magic; 64],
    bishop: [Magic; 64],
    attacks: Vec<Bb>,
    /// Squares strictly between two aligned squares (0 otherwise).
    pub between: Vec<[Bb; 64]>,
    /// The full line through two aligned squares (0 otherwise).
    pub line: Vec<[Bb; 64]>,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn sparse(&mut self) -> u64 {
        self.next() & self.next() & self.next()
    }
}

fn find(sq: usize, dirs: &[(i32, i32); 4], rng: &mut Rng, attacks: &mut Vec<Bb>) -> Magic {
    let m = mask(sq, dirs);
    let bits = m.count_ones();
    let n = 1usize << bits;
    let mut occs = Vec::with_capacity(n);
    let mut refs = Vec::with_capacity(n);
    let mut sub: Bb = 0;
    loop {
        occs.push(sub);
        refs.push(slide(sq, sub, dirs));
        sub = sub.wrapping_sub(m) & m;
        if sub == 0 {
            break;
        }
    }
    let offset = attacks.len();
    attacks.resize(offset + n, 0);
    let shift = 64 - bits;
    let mut used = vec![0u32; n];
    let mut epoch = 0u32;
    loop {
        let magic = rng.sparse();
        if (m.wrapping_mul(magic) >> 56).count_ones() < 6 {
            continue;
        }
        epoch += 1;
        let mut ok = true;
        for i in 0..n {
            let idx = (occs[i].wrapping_mul(magic) >> shift) as usize;
            if used[idx] != epoch {
                used[idx] = epoch;
                attacks[offset + idx] = refs[i];
            } else if attacks[offset + idx] != refs[i] {
                ok = false;
                break;
            }
        }
        if ok {
            return Magic { mask: m, magic, shift, offset };
        }
    }
}

pub fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut attacks = Vec::with_capacity(110_000);
        let mut rook = [Magic::default(); 64];
        let mut bishop = [Magic::default(); 64];
        for sq in 0..64 {
            rook[sq] = find(sq, &ROOK_DIRS, &mut rng, &mut attacks);
            bishop[sq] = find(sq, &BISHOP_DIRS, &mut rng, &mut attacks);
        }
        let mut between = vec![[0u64; 64]; 64];
        let mut line = vec![[0u64; 64]; 64];
        for a in 0..64 {
            for b in 0..64 {
                if a == b {
                    continue;
                }
                for dirs in [&ROOK_DIRS, &BISHOP_DIRS] {
                    if slide(a, 0, dirs) & bit(b) != 0 {
                        between[a][b] = slide(a, bit(b), dirs) & slide(b, bit(a), dirs);
                        line[a][b] = (slide(a, 0, dirs) & slide(b, 0, dirs)) | bit(a) | bit(b);
                    }
                }
            }
        }
        Tables { rook, bishop, attacks, between, line }
    })
}

#[inline(always)]
pub fn rook_attacks(sq: usize, occ: Bb) -> Bb {
    let t = tables();
    let m = &t.rook[sq];
    t.attacks[m.offset + ((occ & m.mask).wrapping_mul(m.magic) >> m.shift) as usize]
}

#[inline(always)]
pub fn bishop_attacks(sq: usize, occ: Bb) -> Bb {
    let t = tables();
    let m = &t.bishop[sq];
    t.attacks[m.offset + ((occ & m.mask).wrapping_mul(m.magic) >> m.shift) as usize]
}

#[inline(always)]
pub fn queen_attacks(sq: usize, occ: Bb) -> Bb {
    rook_attacks(sq, occ) | bishop_attacks(sq, occ)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magic_tables_match_ray_walks() {
        let mut rng = Rng(7);
        for sq in 0..64 {
            for _ in 0..200 {
                let occ = rng.next() & rng.next();
                assert_eq!(rook_attacks(sq, occ), slide(sq, occ, &ROOK_DIRS));
                assert_eq!(bishop_attacks(sq, occ), slide(sq, occ, &BISHOP_DIRS));
            }
        }
        assert_eq!(KNIGHT[0], bit(10) | bit(17));
        assert_eq!(PAWN[0][8], bit(17));
        assert_eq!(tables().between[0][63].count_ones(), 6);
    }
}
