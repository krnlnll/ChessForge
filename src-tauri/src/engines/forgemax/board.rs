//! The standard chess position on bitboards: FEN, pseudo-legal move generation,
//! copy-make, attacks, static exchange evaluation and hashing.
use super::bitboard::*;

pub const WHITE: usize = 0;
pub const BLACK: usize = 1;
pub const PAWN_T: usize = 0;
pub const KNIGHT_T: usize = 1;
pub const BISHOP_T: usize = 2;
pub const ROOK_T: usize = 3;
pub const QUEEN_T: usize = 4;
pub const KING_T: usize = 5;
/// Piece code: colour * 6 + type; NONE for an empty square.
pub const NONE: u8 = 12;
pub const NO_SQ: u8 = 64;

/// A move in 16 bits: from (6) | to (6) | flag (4).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct Move(pub u16);

pub const QUIET: u16 = 0;
pub const DOUBLE: u16 = 1;
pub const CASTLE_K: u16 = 2;
pub const CASTLE_Q: u16 = 3;
pub const CAPTURE: u16 = 4;
pub const EP: u16 = 5;
pub const PROMO: u16 = 8;

impl Move {
    pub const NULL: Move = Move(0);
    #[inline(always)]
    pub const fn new(from: usize, to: usize, flag: u16) -> Move {
        Move(from as u16 | (to as u16) << 6 | flag << 12)
    }
    #[inline(always)]
    pub const fn from(self) -> usize {
        (self.0 & 63) as usize
    }
    #[inline(always)]
    pub const fn to(self) -> usize {
        ((self.0 >> 6) & 63) as usize
    }
    #[inline(always)]
    pub const fn flag(self) -> u16 {
        self.0 >> 12
    }
    #[inline(always)]
    pub const fn is_capture(self) -> bool {
        self.flag() & CAPTURE != 0
    }
    #[inline(always)]
    pub const fn is_promo(self) -> bool {
        self.flag() & PROMO != 0
    }
    /// Captures and promotions: the moves quiescence looks at.
    #[inline(always)]
    pub const fn is_tactical(self) -> bool {
        self.flag() & (CAPTURE | PROMO) != 0
    }
    /// The promoted piece type (knight..queen).
    #[inline(always)]
    pub const fn promo_type(self) -> usize {
        (self.flag() & 3) as usize + 1
    }
    #[inline(always)]
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
    pub fn uci(self) -> String {
        if self.is_null() {
            return "0000".into();
        }
        let sq = |s: usize| format!("{}{}", (b'a' + file_of(s) as u8) as char, rank_of(s) + 1);
        let mut s = format!("{}{}", sq(self.from()), sq(self.to()));
        if self.is_promo() {
            s.push(['n', 'b', 'r', 'q'][self.promo_type() - 1]);
        }
        s
    }
}

pub struct MoveList {
    pub moves: [Move; 256],
    pub len: usize,
}

impl Default for MoveList {
    fn default() -> Self {
        MoveList { moves: [Move::NULL; 256], len: 0 }
    }
}

impl MoveList {
    #[inline(always)]
    fn push(&mut self, m: Move) {
        self.moves[self.len] = m;
        self.len += 1;
    }
    pub fn as_slice(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

// Zobrist keys from a fixed generator, built at compile time.
const fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}
const fn zobrist() -> [[u64; 64]; 12] {
    let mut t = [[0u64; 64]; 12];
    let mut i = 0;
    while i < 12 * 64 {
        t[i / 64][i % 64] = splitmix(i as u64 * 7919 + 1);
        i += 1;
    }
    t
}
pub const Z_PIECE: [[u64; 64]; 12] = zobrist();
pub const Z_SIDE: u64 = splitmix(0xF0F0_1234);
const fn z_small(n: usize, salt: u64) -> [u64; 16] {
    let mut t = [0u64; 16];
    let mut i = 0;
    while i < n {
        t[i] = splitmix(salt + i as u64 * 104_729);
        i += 1;
    }
    t
}
pub const Z_CASTLE: [u64; 16] = z_small(16, 0xC0FF_EE00);
pub const Z_EP: [u64; 16] = z_small(8, 0xEE00_1100);

/// Castling rights kept after a piece leaves or lands on each square.
const fn castle_masks() -> [u8; 64] {
    let mut m = [15u8; 64];
    m[0] = 15 & !2; // a1: white queen side
    m[7] = 15 & !1; // h1: white king side
    m[4] = 15 & !3; // e1
    m[56] = 15 & !8; // a8
    m[63] = 15 & !4; // h8
    m[60] = 15 & !12; // e8
    m
}
const CASTLE_MASK: [u8; 64] = castle_masks();

/// Exchange values for SEE and move ordering.
pub const SEE_VALUE: [i32; 6] = [100, 320, 330, 500, 950, 20_000];

#[derive(Clone, Copy)]
pub struct Board {
    pub pieces: [Bb; 6],
    pub colors: [Bb; 2],
    pub mailbox: [u8; 64],
    pub stm: usize,
    pub castling: u8,
    pub ep: u8,
    pub halfmove: u16,
    pub fullmove: u16,
    pub key: u64,
    pub pawn_key: u64,
    /// Hash of each side's non-pawn pieces (for correction history).
    pub minor_key: u64,
    pub checkers: Bb,
}

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

impl Board {
    pub fn startpos() -> Board {
        Board::from_fen(START_FEN).expect("start position")
    }

    fn empty() -> Board {
        Board { pieces: [0; 6], colors: [0; 2], mailbox: [NONE; 64], stm: WHITE, castling: 0, ep: NO_SQ, halfmove: 0, fullmove: 1, key: 0, pawn_key: 0, minor_key: 0, checkers: 0 }
    }

    pub fn from_fen(fen: &str) -> Result<Board, String> {
        let mut b = Board::empty();
        let mut parts = fen.split_whitespace();
        let placement = parts.next().ok_or("empty FEN")?;
        let rows: Vec<&str> = placement.split('/').collect();
        if rows.len() != 8 {
            return Err("FEN needs 8 ranks".into());
        }
        for (i, row) in rows.iter().enumerate() {
            let rank = 7 - i;
            let mut f = 0usize;
            for c in row.chars() {
                if let Some(d) = c.to_digit(10) {
                    f += d as usize;
                } else {
                    let t = "pnbrqk".find(c.to_ascii_lowercase()).ok_or_else(|| format!("bad piece {}", c))?;
                    let col = if c.is_ascii_uppercase() { WHITE } else { BLACK };
                    if f >= 8 {
                        return Err("rank too long".into());
                    }
                    b.put(col * 6 + t, rank * 8 + f);
                    f += 1;
                }
            }
            if f != 8 {
                return Err("rank of the wrong length".into());
            }
        }
        b.stm = match parts.next().unwrap_or("w") {
            "w" => WHITE,
            "b" => BLACK,
            _ => return Err("bad side to move".into()),
        };
        for c in parts.next().unwrap_or("-").chars() {
            b.castling |= match c {
                'K' => 1,
                'Q' => 2,
                'k' => 4,
                'q' => 8,
                _ => 0,
            };
        }
        // Rights need the king and rook on their squares.
        let has = |b: &Board, pc: usize, sq: usize| b.mailbox[sq] as usize == pc;
        if !(has(&b, KING_T, 4) && has(&b, ROOK_T, 7)) {
            b.castling &= !1;
        }
        if !(has(&b, KING_T, 4) && has(&b, ROOK_T, 0)) {
            b.castling &= !2;
        }
        if !(has(&b, 6 + KING_T, 60) && has(&b, 6 + ROOK_T, 63)) {
            b.castling &= !4;
        }
        if !(has(&b, 6 + KING_T, 60) && has(&b, 6 + ROOK_T, 56)) {
            b.castling &= !8;
        }
        if let Some(e) = parts.next().filter(|e| *e != "-") {
            let e = e.as_bytes();
            if e.len() == 2 && (b'a'..=b'h').contains(&e[0]) && (e[1] == b'3' || e[1] == b'6') {
                let sq = (e[1] - b'1') as usize * 8 + (e[0] - b'a') as usize;
                // Keep the square only when a pawn can take there.
                if PAWN[b.stm ^ 1][sq] & b.pieces[PAWN_T] & b.colors[b.stm] != 0 {
                    b.ep = sq as u8;
                }
            }
        }
        b.halfmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        b.fullmove = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
        if b.pieces[KING_T].count_ones() != 2 || (b.pieces[KING_T] & b.colors[WHITE]).count_ones() != 1 {
            return Err("each side needs one king".into());
        }
        b.key = b.compute_key();
        b.checkers = b.attackers_to(b.king_sq(b.stm), b.occ()) & b.colors[b.stm ^ 1];
        if b.attackers_to(b.king_sq(b.stm ^ 1), b.occ()) & b.colors[b.stm] != 0 {
            return Err("the side not to move is in check".into());
        }
        Ok(b)
    }

    /// A position from its pieces alone (no castling, no en passant); None if it
    /// is not a legal arrangement.
    pub fn from_placement(mailbox: &[u8; 64], stm: usize) -> Option<Board> {
        let mut b = Board::empty();
        for (sq, &pc) in mailbox.iter().enumerate() {
            if pc < 12 {
                b.put(pc as usize, sq);
            }
        }
        b.stm = stm & 1;
        if b.of(WHITE, KING_T).count_ones() != 1 || b.of(BLACK, KING_T).count_ones() != 1 {
            return None;
        }
        b.key = b.compute_key();
        b.checkers = b.attackers_to(b.king_sq(b.stm), b.occ()) & b.colors[b.stm ^ 1];
        if b.attacked_by(b.king_sq(b.stm ^ 1), b.stm) {
            return None;
        }
        Some(b)
    }

    pub fn fen(&self) -> String {
        let mut s = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for f in 0..8 {
                let p = self.mailbox[rank * 8 + f];
                if p == NONE {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    s.push_str(&empty.to_string());
                    empty = 0;
                }
                let c = b"PNBRQKpnbrqk"[p as usize] as char;
                s.push(c);
            }
            if empty > 0 {
                s.push_str(&empty.to_string());
            }
            if rank > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.stm == WHITE { " w " } else { " b " });
        let mut c = String::new();
        for (bitv, ch) in [(1, 'K'), (2, 'Q'), (4, 'k'), (8, 'q')] {
            if self.castling & bitv != 0 {
                c.push(ch);
            }
        }
        s.push_str(if c.is_empty() { "-" } else { &c });
        if self.ep == NO_SQ {
            s.push_str(" -");
        } else {
            s.push_str(&format!(" {}{}", (b'a' + file_of(self.ep as usize) as u8) as char, rank_of(self.ep as usize) + 1));
        }
        s.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        s
    }

    fn compute_key(&mut self) -> u64 {
        let mut k = 0;
        let (mut pk, mut mk) = (0, 0);
        for sq in 0..64 {
            let p = self.mailbox[sq];
            if p != NONE {
                k ^= Z_PIECE[p as usize][sq];
                if p as usize % 6 == PAWN_T {
                    pk ^= Z_PIECE[p as usize][sq];
                } else {
                    mk ^= Z_PIECE[p as usize][sq];
                }
            }
        }
        if self.stm == BLACK {
            k ^= Z_SIDE;
        }
        k ^= Z_CASTLE[self.castling as usize];
        if self.ep != NO_SQ {
            k ^= Z_EP[file_of(self.ep as usize)];
        }
        self.pawn_key = pk;
        self.minor_key = mk;
        k
    }

    #[inline(always)]
    fn put(&mut self, pc: usize, sq: usize) {
        self.pieces[pc % 6] |= bit(sq);
        self.colors[pc / 6] |= bit(sq);
        self.mailbox[sq] = pc as u8;
    }

    #[inline(always)]
    fn toggle(&mut self, pc: usize, sq: usize) {
        self.pieces[pc % 6] ^= bit(sq);
        self.colors[pc / 6] ^= bit(sq);
        self.key ^= Z_PIECE[pc][sq];
        if pc % 6 == PAWN_T {
            self.pawn_key ^= Z_PIECE[pc][sq];
        } else {
            self.minor_key ^= Z_PIECE[pc][sq];
        }
    }

    #[inline(always)]
    pub fn occ(&self) -> Bb {
        self.colors[0] | self.colors[1]
    }

    #[inline(always)]
    pub fn of(&self, color: usize, t: usize) -> Bb {
        self.pieces[t] & self.colors[color]
    }

    #[inline(always)]
    pub fn king_sq(&self, color: usize) -> usize {
        lsb(self.of(color, KING_T))
    }

    #[inline(always)]
    pub fn piece_type(&self, sq: usize) -> usize {
        self.mailbox[sq] as usize % 6
    }

    #[inline(always)]
    pub fn in_check(&self) -> bool {
        self.checkers != 0
    }

    /// Pieces of both colours attacking `sq` with the given occupancy.
    #[inline(always)]
    pub fn attackers_to(&self, sq: usize, occ: Bb) -> Bb {
        (PAWN[BLACK][sq] & self.of(WHITE, PAWN_T))
            | (PAWN[WHITE][sq] & self.of(BLACK, PAWN_T))
            | (KNIGHT[sq] & self.pieces[KNIGHT_T])
            | (KING[sq] & self.pieces[KING_T])
            | (bishop_attacks(sq, occ) & (self.pieces[BISHOP_T] | self.pieces[QUEEN_T]))
            | (rook_attacks(sq, occ) & (self.pieces[ROOK_T] | self.pieces[QUEEN_T]))
    }

    #[inline(always)]
    pub fn attacked_by(&self, sq: usize, by: usize) -> bool {
        self.attackers_to(sq, self.occ()) & self.colors[by] != 0
    }

    /// Non-pawn material of a side (no king): a guard for null-move pruning.
    #[inline(always)]
    pub fn has_pieces(&self, color: usize) -> bool {
        self.colors[color] & !(self.pieces[PAWN_T] | self.pieces[KING_T]) != 0
    }

    /// Pieces of `color` pinned to their own king.
    pub fn pinned(&self, color: usize) -> Bb {
        let k = self.king_sq(color);
        let them = color ^ 1;
        let occ = self.occ();
        let mut snipers = (rook_attacks(k, 0) & (self.of(them, ROOK_T) | self.of(them, QUEEN_T))) | (bishop_attacks(k, 0) & (self.of(them, BISHOP_T) | self.of(them, QUEEN_T)));
        let mut pinned = 0;
        while snipers != 0 {
            let s = pop(&mut snipers);
            let b = tables().between[k][s] & occ;
            if b.count_ones() == 1 && b & self.colors[color] != 0 {
                pinned |= b;
            }
        }
        pinned
    }

    /// Pseudo-legal moves (castling is checked fully). `tactical` = captures and
    /// promotions only.
    pub fn generate(&self, list: &mut MoveList, tactical: bool) {
        let us = self.stm;
        let them = us ^ 1;
        let occ = self.occ();
        let own = self.colors[us];
        let enemy = self.colors[them];
        let targets = if tactical { enemy } else { !own };
        // Pawns.
        let pawns = self.of(us, PAWN_T);
        let (up, rank7, rank3): (i32, Bb, Bb) = if us == WHITE { (8, RANK_7, RANK_2 << 8) } else { (-8, RANK_2, RANK_7 >> 8) };
        let shift = |b: Bb, d: i32| if d > 0 { b << d } else { b >> -d };
        let promo = |list: &mut MoveList, from: usize, to: usize, cap: bool| {
            let base = if cap { PROMO | CAPTURE } else { PROMO };
            for t in [3u16, 0, 1, 2] {
                list.push(Move::new(from, to, base | t));
            }
        };
        let empty = !occ;
        let single = shift(pawns & !rank7, up) & empty;
        if !tactical {
            let mut s = single;
            while s != 0 {
                let to = pop(&mut s);
                list.push(Move::new((to as i32 - up) as usize, to, QUIET));
            }
            let mut d = shift(single & rank3, up) & empty;
            while d != 0 {
                let to = pop(&mut d);
                list.push(Move::new((to as i32 - 2 * up) as usize, to, DOUBLE));
            }
        }
        let mut pp = shift(pawns & rank7, up) & empty;
        while pp != 0 {
            let to = pop(&mut pp);
            promo(list, (to as i32 - up) as usize, to, false);
        }
        let mut p = pawns;
        while p != 0 {
            let from = pop(&mut p);
            let mut caps = PAWN[us][from] & enemy;
            while caps != 0 {
                let to = pop(&mut caps);
                if bit(from) & rank7 != 0 {
                    promo(list, from, to, true);
                } else {
                    list.push(Move::new(from, to, CAPTURE));
                }
            }
            if self.ep != NO_SQ && PAWN[us][from] & bit(self.ep as usize) != 0 {
                list.push(Move::new(from, self.ep as usize, EP));
            }
        }
        // Pieces.
        for t in [KNIGHT_T, BISHOP_T, ROOK_T, QUEEN_T, KING_T] {
            let mut b = self.of(us, t);
            while b != 0 {
                let from = pop(&mut b);
                let att = match t {
                    KNIGHT_T => KNIGHT[from],
                    BISHOP_T => bishop_attacks(from, occ),
                    ROOK_T => rook_attacks(from, occ),
                    QUEEN_T => queen_attacks(from, occ),
                    _ => KING[from],
                };
                let mut a = att & targets;
                while a != 0 {
                    let to = pop(&mut a);
                    list.push(Move::new(from, to, if enemy & bit(to) != 0 { CAPTURE } else { QUIET }));
                }
            }
        }
        // Castling: the path empty, the king not in check and not passing an attacked square.
        if !tactical && self.checkers == 0 {
            let (k, q, ks) = if us == WHITE { (1u8, 2u8, 4usize) } else { (4u8, 8u8, 60usize) };
            if self.castling & k != 0 && occ & (bit(ks + 1) | bit(ks + 2)) == 0 && !self.attacked_by(ks + 1, them) && !self.attacked_by(ks + 2, them) {
                list.push(Move::new(ks, ks + 2, CASTLE_K));
            }
            if self.castling & q != 0 && occ & (bit(ks - 1) | bit(ks - 2) | bit(ks - 3)) == 0 && !self.attacked_by(ks - 1, them) && !self.attacked_by(ks - 2, them) {
                list.push(Move::new(ks, ks - 2, CASTLE_Q));
            }
        }
    }

    /// Whether a pseudo-legal move leaves the own king safe (cheap for most moves).
    #[inline]
    pub fn is_legal(&self, m: Move, pinned: Bb) -> bool {
        let us = self.stm;
        let (from, to) = (m.from(), m.to());
        let k = self.king_sq(us);
        if from == k {
            if m.flag() == CASTLE_K || m.flag() == CASTLE_Q {
                return true; // checked when generated
            }
            let occ = self.occ() ^ bit(from);
            return self.attackers_to(to, occ) & self.colors[us ^ 1] & !bit(to) == 0;
        }
        if m.flag() == EP {
            let cap = to ^ 8;
            let occ = (self.occ() ^ bit(from) ^ bit(cap)) | bit(to);
            let them = us ^ 1;
            return (rook_attacks(k, occ) & (self.of(them, ROOK_T) | self.of(them, QUEEN_T))) == 0 && (bishop_attacks(k, occ) & (self.of(them, BISHOP_T) | self.of(them, QUEEN_T))) == 0;
        }
        if self.checkers != 0 {
            // One checker: capture it or block; two: only the king may move.
            if self.checkers.count_ones() > 1 {
                return false;
            }
            let c = lsb(self.checkers);
            if (tables().between[k][c] | self.checkers) & bit(to) == 0 {
                return false;
            }
        }
        pinned & bit(from) == 0 || tables().line[k][from] & bit(to) != 0
    }

    /// Legal moves (for the root and the app).
    pub fn legal_moves(&self) -> Vec<Move> {
        let mut l = MoveList::default();
        self.generate(&mut l, false);
        let pinned = self.pinned(self.stm);
        l.as_slice().iter().copied().filter(|&m| self.is_legal(m, pinned)).collect()
    }

    /// The position after a (legal) move.
    #[inline]
    pub fn play(&self, m: Move) -> Board {
        let mut b = *self;
        let us = self.stm;
        let them = us ^ 1;
        let (from, to, flag) = (m.from(), m.to(), m.flag());
        let pc = self.mailbox[from] as usize;
        b.halfmove += 1;
        if b.ep != NO_SQ {
            b.key ^= Z_EP[file_of(b.ep as usize)];
            b.ep = NO_SQ;
        }
        if m.is_capture() {
            let cap_sq = if flag == EP { to ^ 8 } else { to };
            let cap = self.mailbox[cap_sq] as usize;
            b.toggle(cap, cap_sq);
            b.mailbox[cap_sq] = NONE;
            b.halfmove = 0;
        }
        b.toggle(pc, from);
        b.mailbox[from] = NONE;
        let placed = if m.is_promo() { us * 6 + m.promo_type() } else { pc };
        b.toggle(placed, to);
        b.mailbox[to] = placed as u8;
        if pc % 6 == PAWN_T {
            b.halfmove = 0;
            if flag == DOUBLE {
                let ep = (from + to) / 2;
                if PAWN[us][ep] & self.of(them, PAWN_T) != 0 {
                    b.ep = ep as u8;
                    b.key ^= Z_EP[file_of(ep)];
                }
            }
        }
        if flag == CASTLE_K || flag == CASTLE_Q {
            let (rf, rt) = if flag == CASTLE_K { (to + 1, to - 1) } else { (to - 2, to + 1) };
            let rook = us * 6 + ROOK_T;
            b.toggle(rook, rf);
            b.mailbox[rf] = NONE;
            b.toggle(rook, rt);
            b.mailbox[rt] = rook as u8;
        }
        let rights = b.castling & CASTLE_MASK[from] & CASTLE_MASK[to];
        if rights != b.castling {
            b.key ^= Z_CASTLE[b.castling as usize] ^ Z_CASTLE[rights as usize];
            b.castling = rights;
        }
        b.stm = them;
        b.key ^= Z_SIDE;
        if us == BLACK {
            b.fullmove += 1;
        }
        b.checkers = b.attackers_to(b.king_sq(them), b.occ()) & b.colors[us];
        b
    }

    /// Pass the move (null-move pruning).
    #[inline]
    pub fn play_null(&self) -> Board {
        let mut b = *self;
        if b.ep != NO_SQ {
            b.key ^= Z_EP[file_of(b.ep as usize)];
            b.ep = NO_SQ;
        }
        b.stm ^= 1;
        b.key ^= Z_SIDE;
        b.halfmove += 1;
        b.checkers = 0;
        b
    }

    /// Hash of the position after `m`, without playing it (for prefetching).
    #[inline]
    pub fn key_after(&self, m: Move) -> u64 {
        let pc = self.mailbox[m.from()] as usize;
        let mut k = self.key ^ Z_SIDE ^ Z_PIECE[pc][m.from()] ^ Z_PIECE[pc][m.to()];
        let cap = self.mailbox[m.to()];
        if cap != NONE {
            k ^= Z_PIECE[cap as usize][m.to()];
        }
        k
    }

    pub fn parse_uci(&self, s: &str) -> Option<Move> {
        self.legal_moves().into_iter().find(|m| m.uci() == s)
    }

    /// The captured piece type of a capture (pawn for en passant).
    #[inline(always)]
    pub fn captured(&self, m: Move) -> usize {
        if m.flag() == EP {
            PAWN_T
        } else {
            self.piece_type(m.to())
        }
    }

    /// Static exchange: does `m` win at least `threshold` after the best recaptures?
    pub fn see_ge(&self, m: Move, threshold: i32) -> bool {
        if m.flag() == CASTLE_K || m.flag() == CASTLE_Q || m.flag() == EP || m.is_promo() {
            return 0 >= threshold;
        }
        let (from, to) = (m.from(), m.to());
        let mut swap = if self.mailbox[to] == NONE { 0 } else { SEE_VALUE[self.piece_type(to)] } - threshold;
        if swap < 0 {
            return false;
        }
        swap = SEE_VALUE[self.piece_type(from)] - swap;
        if swap <= 0 {
            return true;
        }
        let mut occ = self.occ() ^ bit(from) ^ bit(to);
        let mut side = self.stm;
        let mut attackers = self.attackers_to(to, occ) & occ;
        let diag = self.pieces[BISHOP_T] | self.pieces[QUEEN_T];
        let straight = self.pieces[ROOK_T] | self.pieces[QUEEN_T];
        let mut res = 1;
        loop {
            side ^= 1;
            attackers &= occ;
            let mine = attackers & self.colors[side];
            if mine == 0 {
                break;
            }
            res ^= 1;
            // The least valuable attacker takes next; x-rays behind it join in.
            let mut t = PAWN_T;
            while t <= KING_T && mine & self.pieces[t] == 0 {
                t += 1;
            }
            if t == KING_T {
                // The king may take only if nothing defends the square any more.
                return if attackers & self.colors[side ^ 1] != 0 { res ^ 1 == 1 } else { res == 1 };
            }
            swap = SEE_VALUE[t] - swap;
            if swap < res {
                break;
            }
            occ ^= bit(lsb(mine & self.pieces[t]));
            if t == PAWN_T || t == BISHOP_T || t == QUEEN_T {
                attackers |= bishop_attacks(to, occ) & diag;
            }
            if t == ROOK_T || t == QUEEN_T {
                attackers |= rook_attacks(to, occ) & straight;
            }
        }
        res == 1
    }

    /// Too little material for either side to mate.
    pub fn insufficient(&self) -> bool {
        if self.pieces[PAWN_T] | self.pieces[ROOK_T] | self.pieces[QUEEN_T] != 0 {
            return false;
        }
        let minors = self.pieces[KNIGHT_T] | self.pieces[BISHOP_T];
        if minors.count_ones() <= 1 {
            return true;
        }
        // Bishops only, all on one colour.
        self.pieces[KNIGHT_T] == 0 && (self.pieces[BISHOP_T] & DARK == 0 || self.pieces[BISHOP_T] & !DARK == 0)
    }

    pub fn perft(&self, depth: u32) -> u64 {
        let mut l = MoveList::default();
        self.generate(&mut l, false);
        let pinned = self.pinned(self.stm);
        let mut n = 0;
        for &m in l.as_slice() {
            if !self.is_legal(m, pinned) {
                continue;
            }
            n += if depth <= 1 { 1 } else { self.play(m).perft(depth - 1) };
        }
        n
    }
}
