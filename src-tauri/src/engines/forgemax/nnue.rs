//! ForgeMAX's neural evaluation (NNUE): 768 inputs (piece, colour, square) seen from
//! each side, a hidden layer per side (HIDDEN neurons, SCReLU), one output. The
//! hidden layer is kept up to date move by move (an "accumulator"), so a new
//! position costs a few vector additions instead of a full pass.
//! Weights are trained by `train.rs` from ForgeMAX's own self-play games.
use super::bitboard::*;
use super::board::*;
use std::sync::{Arc, OnceLock};

/// The net built into the program: `net.bin` beside this file (empty until one is
/// trained and has beaten the hand-written evaluation in a match).
static EMBEDDED: &[u8] = include_bytes!("net.bin");

/// The built-in net, read once (None when the program has none).
pub fn embedded() -> Option<Arc<Net>> {
    static NET: OnceLock<Option<Arc<Net>>> = OnceLock::new();
    NET.get_or_init(|| if EMBEDDED.is_empty() { None } else { Net::from_bytes(EMBEDDED).ok().map(Arc::new) }).clone()
}

pub const INPUTS: usize = 768;
pub const HIDDEN: usize = 256;
/// Quantisation: hidden values are scaled by QA, output weights by QB.
pub const QA: i32 = 255;
pub const QB: i32 = 64;
/// Output in centipawns = raw * SCALE.
pub const SCALE: i32 = 400;

/// The net in its playing (integer) form.
pub struct Net {
    pub w1: Vec<[i16; HIDDEN]>,
    pub b1: [i16; HIDDEN],
    /// Output weights: the side to move's half first, then the other side's.
    pub w2: [i16; 2 * HIDDEN],
    pub b2: i32,
}

/// Input index of a piece seen from `persp` (each side sees the board from its own end).
#[inline(always)]
pub fn feature(persp: usize, pc: usize, sq: usize) -> usize {
    let (color, t) = (pc / 6, pc % 6);
    if persp == WHITE {
        color * 384 + t * 64 + sq
    } else {
        (color ^ 1) * 384 + t * 64 + (sq ^ 56)
    }
}

#[derive(Clone, Copy)]
#[repr(align(64))]
pub struct Accumulator {
    pub v: [[i16; HIDDEN]; 2],
}

impl Net {
    pub fn from_bytes(bytes: &[u8]) -> Result<Net, String> {
        let need = (INPUTS * HIDDEN + HIDDEN + 2 * HIDDEN) * 2 + 4;
        if bytes.len() != need {
            return Err(format!("net file has {} bytes, expected {}", bytes.len(), need));
        }
        let mut it = bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]));
        let mut w1 = vec![[0i16; HIDDEN]; INPUTS];
        for row in w1.iter_mut() {
            for x in row.iter_mut() {
                *x = it.next().ok_or("short net")?;
            }
        }
        let mut b1 = [0i16; HIDDEN];
        for x in b1.iter_mut() {
            *x = it.next().ok_or("short net")?;
        }
        let mut w2 = [0i16; 2 * HIDDEN];
        for x in w2.iter_mut() {
            *x = it.next().ok_or("short net")?;
        }
        if w2.iter().any(|w| w.abs() > W2_MAX) {
            return Err(format!("net output weights must stay within ±{}", W2_MAX));
        }
        let tail = &bytes[bytes.len() - 4..];
        let b2 = i32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
        Ok(Net { w1, b1, w2, b2 })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((INPUTS * HIDDEN + 3 * HIDDEN) * 2 + 4);
        for row in &self.w1 {
            for x in row {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
        for x in self.b1.iter().chain(self.w2.iter()) {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out.extend_from_slice(&self.b2.to_le_bytes());
        out
    }

    /// The accumulator of a position from scratch.
    pub fn refresh(&self, b: &Board) -> Accumulator {
        let mut acc = Accumulator { v: [self.b1, self.b1] };
        let mut occ = b.occ();
        while occ != 0 {
            let sq = pop(&mut occ);
            let pc = b.mailbox[sq] as usize;
            for p in 0..2 {
                add(&mut acc.v[p], &self.w1[feature(p, pc, sq)]);
            }
        }
        acc
    }

    /// The accumulator after `m` (played on `b`), from the one before it.
    #[inline]
    pub fn update(&self, prev: &Accumulator, b: &Board, m: Move) -> Accumulator {
        #[cfg(target_arch = "x86_64")]
        if avx2() {
            // SAFETY: the CPU reported AVX2.
            return unsafe { self.update_avx2(prev, b, m) };
        }
        self.update_plain(prev, b, m)
    }

    /// The same code compiled for AVX2 (wider vectors), chosen at run time.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn update_avx2(&self, prev: &Accumulator, b: &Board, m: Move) -> Accumulator {
        self.update_plain(prev, b, m)
    }

    #[inline(always)]
    fn update_plain(&self, prev: &Accumulator, b: &Board, m: Move) -> Accumulator {
        let mut acc = Accumulator { v: [[0; HIDDEN]; 2] };
        let (from, to, flag) = (m.from(), m.to(), m.flag());
        let us = b.stm;
        let pc = b.mailbox[from] as usize;
        let placed = if m.is_promo() { us * 6 + m.promo_type() } else { pc };
        let castle = flag == CASTLE_K || flag == CASTLE_Q;
        for p in 0..2 {
            let (old, v) = (&prev.v[p], &mut acc.v[p]);
            let (a1, s1) = (&self.w1[feature(p, placed, to)], &self.w1[feature(p, pc, from)]);
            // One pass per side: the new accumulator straight from the old one.
            if castle {
                let (rf, rt) = if flag == CASTLE_K { (to + 1, to - 1) } else { (to - 2, to + 1) };
                let rook = us * 6 + ROOK_T;
                let (a2, s2) = (&self.w1[feature(p, rook, rt)], &self.w1[feature(p, rook, rf)]);
                for i in 0..HIDDEN {
                    v[i] = old[i].wrapping_add(a1[i]).wrapping_add(a2[i]).wrapping_sub(s1[i]).wrapping_sub(s2[i]);
                }
            } else if m.is_capture() {
                let cap_sq = if flag == EP { to ^ 8 } else { to };
                let s2 = &self.w1[feature(p, b.mailbox[cap_sq] as usize, cap_sq)];
                for i in 0..HIDDEN {
                    v[i] = old[i].wrapping_add(a1[i]).wrapping_sub(s1[i]).wrapping_sub(s2[i]);
                }
            } else {
                for i in 0..HIDDEN {
                    v[i] = old[i].wrapping_add(a1[i]).wrapping_sub(s1[i]);
                }
            }
        }
        acc
    }

    /// Centipawns for the side to move.
    #[inline]
    pub fn evaluate(&self, acc: &Accumulator, stm: usize) -> i32 {
        #[cfg(target_arch = "x86_64")]
        if avx2() {
            // SAFETY: the CPU reported AVX2.
            return unsafe { self.evaluate_avx2(acc, stm) };
        }
        self.evaluate_plain(acc, stm)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn evaluate_avx2(&self, acc: &Accumulator, stm: usize) -> i32 {
        self.evaluate_plain(acc, stm)
    }

    #[inline(always)]
    fn evaluate_plain(&self, acc: &Accumulator, stm: usize) -> i32 {
        let sum = half(&acc.v[stm], &self.w2[..HIDDEN]) + half(&acc.v[stm ^ 1], &self.w2[HIDDEN..]);
        ((sum / QA as i64 + self.b2 as i64) * SCALE as i64 / (QA * QB) as i64) as i32
    }

    /// What the net does in a position, for the mind view: the `k` hidden neurons (of
    /// the side to move's half) that add the most to the output, each with its
    /// activation (0..1) and its share of the output (-1..1 of the largest), and the
    /// strongest real input weights into them (square, neuron, weight scaled to -1..1).
    pub fn view(&self, b: &Board, k: usize) -> NetView {
        let acc = self.refresh(b);
        let us = b.stm;
        let mut hidden: Vec<(usize, f32, f32)> = (0..HIDDEN)
            .map(|i| {
                let a = (acc.v[us][i] as i32).clamp(0, QA) as f32 / QA as f32;
                (i, a, a * a * self.w2[i] as f32)
            })
            .collect();
        hidden.sort_by(|x, y| y.2.abs().total_cmp(&x.2.abs()));
        hidden.truncate(k);
        let top = hidden.first().map_or(1.0, |h| h.2.abs()).max(1e-6);
        let mut links = vec![];
        let mut occ = b.occ();
        while occ != 0 {
            let sq = pop(&mut occ);
            let f = feature(us, b.mailbox[sq] as usize, sq);
            for &(i, _, _) in &hidden {
                links.push((sq as u8, i as u16, self.w1[f][i] as f32));
            }
        }
        // Keep the strongest few per neuron, so the drawing stays readable.
        links.sort_by(|x, y| y.2.abs().total_cmp(&x.2.abs()));
        let mut per = std::collections::HashMap::new();
        links.retain(|l| {
            let n = per.entry(l.1).or_insert(0);
            *n += 1;
            *n <= 4
        });
        let wmax = links.iter().map(|l| l.2.abs()).fold(1e-6, f32::max);
        NetView {
            eval: self.evaluate(&acc, us),
            hidden: hidden.into_iter().map(|(i, a, c)| (i as u16, a, c / top)).collect(),
            links: links.into_iter().map(|(s, i, w)| (s, i, w / wmax)).collect(),
        }
    }

    /// Hidden activations (0..1) of both halves, side to move first: for the mind view.
    pub fn activations(&self, acc: &Accumulator, stm: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(2 * HIDDEN);
        for p in [stm, stm ^ 1] {
            for &x in acc.v[p].iter() {
                let a = (x as i32).clamp(0, QA) as f32 / QA as f32;
                out.push(a * a);
            }
        }
        out
    }
}

/// Whether this CPU has AVX2 (asked once).
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn avx2() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| std::is_x86_feature_detected!("avx2"))
}

/// Output weights stay within this, so a clipped activation times a weight fits i16
/// (255 * 127) and 128 such products times the activation again fit i32.
pub const W2_MAX: i16 = 127;
const LANES: usize = 128;

/// One half's SCReLU sum: Σ clamp(v)² · w, exact. Written so the compiler can use
/// 16-bit multiplies with 32-bit sums (several times faster than 64-bit math).
#[inline(always)]
fn half(v: &[i16; HIDDEN], w: &[i16]) -> i64 {
    let mut total = 0i64;
    for (vc, wc) in v.chunks_exact(LANES).zip(w.chunks_exact(LANES)) {
        let mut s = 0i32;
        for i in 0..LANES {
            let a = vc[i].clamp(0, QA as i16);
            s += (a * wc[i]) as i32 * a as i32;
        }
        total += s as i64;
    }
    total
}

/// See [`Net::view`].
#[derive(Debug, Clone, serde::Serialize)]
pub struct NetView {
    /// The net's output, centipawns for the side to move.
    pub eval: i32,
    /// (neuron, activation 0..1, share of the output -1..1).
    pub hidden: Vec<(u16, f32, f32)>,
    /// (square a1 = 0, neuron, input weight -1..1).
    pub links: Vec<(u8, u16, f32)>,
}

#[inline(always)]
fn add(v: &mut [i16; HIDDEN], w: &[i16; HIDDEN]) {
    for i in 0..HIDDEN {
        v[i] = v[i].wrapping_add(w[i]);
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_net() -> Net {
        // A deterministic made-up net: enough to check the bookkeeping, not to play.
        let mut s = 12345u64;
        let mut r = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s % 61) as i16) - 30
        };
        let w1 = (0..INPUTS).map(|_| std::array::from_fn(|_| r())).collect();
        Net { w1, b1: std::array::from_fn(|_| r() + 40), w2: std::array::from_fn(|_| r()), b2: 77 }
    }

    /// The plain 64-bit sum the fast one must equal.
    fn reference(net: &Net, acc: &Accumulator, stm: usize) -> i32 {
        let mut sum: i64 = 0;
        for (p, base) in [(stm, 0), (stm ^ 1, HIDDEN)] {
            for i in 0..HIDDEN {
                let a = (acc.v[p][i] as i64).clamp(0, QA as i64);
                sum += a * a * net.w2[base + i] as i64;
            }
        }
        ((sum / QA as i64 + net.b2 as i64) * SCALE as i64 / (QA * QB) as i64) as i32
    }

    #[test]
    fn incremental_updates_match_a_refresh() {
        let net = tiny_net();
        let mut b = Board::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        let mut acc = net.refresh(&b);
        for i in 0..60 {
            let moves = b.legal_moves();
            if moves.is_empty() {
                break;
            }
            // Prefer castling, captures and promotions to exercise every update path.
            let m = moves.iter().copied().find(|m| m.flag() == CASTLE_K || m.flag() == CASTLE_Q || m.flag() == EP || m.is_promo()).unwrap_or(moves[(i * 7 + b.key as usize) % moves.len()]);
            acc = net.update(&acc, &b, m);
            b = b.play(m);
            let fresh = net.refresh(&b);
            assert_eq!(acc.v, fresh.v, "after {}", m.uci());
            assert_eq!(net.evaluate(&acc, b.stm), reference(&net, &acc, b.stm));
        }
        let v = net.view(&b, 12);
        assert_eq!(v.hidden.len(), 12);
        assert_eq!(v.eval, net.evaluate(&acc, b.stm));
        assert!(v.links.iter().all(|l| l.2.abs() <= 1.0) && v.links.len() <= 12 * 4);
        let bytes = net.to_bytes();
        let back = Net::from_bytes(&bytes).unwrap();
        assert_eq!(back.evaluate(&acc, b.stm), net.evaluate(&acc, b.stm));
    }
}
