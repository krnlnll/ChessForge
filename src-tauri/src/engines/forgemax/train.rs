//! The learning loop: self-play games make training positions, Texel tuning fits the
//! hand-written evaluation to them, and the NNUE trainer fits the net. All on the
//! CPU, no outside data: positions come from ForgeMAX's own games.
//!
//! A position is 32 bytes: occupancy (8), piece codes as nibbles in square order
//! (16), White's search score (i16), the result for White (0 loss, 1 draw, 2 win),
//! the side to move, 4 spare bytes.
use super::bitboard::*;
use super::board::*;
use super::eval::{self, Weights, N_PARAMS};
use super::nnue::{self, HIDDEN, INPUTS};
use super::search::{ForgeMax, Limits};
use std::io::{BufWriter, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const RECORD: usize = 32;

#[derive(Clone, Copy)]
pub struct Record {
    pub b: [u8; RECORD],
}

impl Record {
    pub fn new(board: &Board, white_score: i32) -> Record {
        let mut b = [0u8; RECORD];
        let occ = board.occ();
        b[..8].copy_from_slice(&occ.to_le_bytes());
        let mut o = occ;
        let mut i = 0;
        while o != 0 {
            let sq = pop(&mut o);
            let pc = board.mailbox[sq];
            b[8 + i / 2] |= if i % 2 == 0 { pc } else { pc << 4 };
            i += 1;
        }
        b[24..26].copy_from_slice(&(white_score.clamp(-32000, 32000) as i16).to_le_bytes());
        b[27] = board.stm as u8;
        Record { b }
    }
    pub fn set_result(&mut self, white: u8) {
        self.b[26] = white;
    }
    pub fn occ(&self) -> u64 {
        u64::from_le_bytes(self.b[..8].try_into().expect("8 bytes"))
    }
    pub fn score(&self) -> i32 {
        i16::from_le_bytes([self.b[24], self.b[25]]) as i32
    }
    pub fn result(&self) -> u8 {
        self.b[26]
    }
    pub fn stm(&self) -> usize {
        self.b[27] as usize & 1
    }
    /// (piece code, square) of every piece.
    pub fn pieces(&self, out: &mut [(u8, u8); 32]) -> usize {
        let mut o = self.occ();
        let mut i = 0;
        while o != 0 && i < 32 {
            let sq = pop(&mut o);
            let nib = self.b[8 + i / 2];
            out[i] = (if i % 2 == 0 { nib & 15 } else { nib >> 4 }, sq as u8);
            i += 1;
        }
        i
    }
    pub fn board(&self) -> Option<Board> {
        let mut ps = [(0u8, 0u8); 32];
        let n = self.pieces(&mut ps);
        let mut mailbox = [NONE; 64];
        for &(pc, sq) in &ps[..n] {
            if pc >= 12 {
                return None;
            }
            mailbox[sq as usize] = pc;
        }
        Board::from_placement(&mailbox, self.stm())
    }
}

pub fn read_records(path: &str, max: usize) -> Result<Vec<Record>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {}", path, e))?;
    let mut bytes = vec![];
    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.chunks_exact(RECORD).take(max).map(|c| Record { b: c.try_into().expect("32 bytes") }).collect())
}

/// Self-play settings.
pub struct Datagen {
    pub out: String,
    pub positions: u64,
    pub nodes: u64,
    pub threads: usize,
    pub random_plies: usize,
    pub net: Option<Arc<nnue::Net>>,
    pub seed: u64,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn f32(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// One self-play game; returns its kept positions with the result filled in.
fn selfplay(e: &mut ForgeMax, rng: &mut Rng, nodes: u64, random_plies: usize) -> Vec<Record> {
    e.new_game();
    let mut b = Board::startpos();
    let mut keys = vec![];
    // A few random moves first, so the games differ.
    for _ in 0..random_plies {
        let moves = b.legal_moves();
        if moves.is_empty() {
            return vec![];
        }
        keys.push(b.key);
        b = b.play(moves[rng.below(moves.len())]);
    }
    if b.legal_moves().is_empty() {
        return vec![];
    }
    let mut recs: Vec<Record> = vec![];
    let (mut win_run, mut draw_run) = (0, 0);
    let result: u8;
    loop {
        let moves = b.legal_moves();
        if moves.is_empty() {
            result = if b.in_check() { if b.stm == WHITE { 0 } else { 2 } } else { 1 };
            break;
        }
        if b.halfmove >= 100 || b.insufficient() || keys.iter().filter(|&&k| k == b.key).count() >= 2 {
            result = 1;
            break;
        }
        let rep = e.go(&b, &keys, Limits::nodes(nodes), &mut |_| {});
        let score = rep.score;
        let white = if b.stm == WHITE { score } else { -score };
        if !b.in_check() && !rep.best.is_tactical() && score.abs() < 3000 {
            recs.push(Record::new(&b, white));
        }
        // Adjudication: a decisive score held for a while, or a long quiet equal game.
        win_run = if score.abs() >= 2500 { win_run + 1 } else { 0 };
        draw_run = if keys.len() > 80 && score.abs() <= 10 { draw_run + 1 } else { 0 };
        if win_run >= 4 {
            result = if white > 0 { 2 } else { 0 };
            break;
        }
        if draw_run >= 12 || keys.len() > 600 {
            result = 1;
            break;
        }
        keys.push(b.key);
        b = b.play(rep.best);
    }
    for r in &mut recs {
        r.set_result(result);
    }
    recs
}

/// Self-play on `threads` threads (each its own one-thread engine) until `positions`
/// are written. Many threads with few nodes per move is fine here: every game is
/// labelled by its own search, CPU sharing only makes it slower, not wrong.
pub fn datagen(cfg: &Datagen, stop: &AtomicBool, progress: &(dyn Fn(u64, u64, f64) + Sync)) -> Result<u64, String> {
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&cfg.out).map_err(|e| format!("{}: {}", cfg.out, e))?;
    let out = Mutex::new(BufWriter::new(file));
    let written = AtomicU64::new(0);
    let games = AtomicU64::new(0);
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..cfg.threads.clamp(1, 100) {
            let (out, written, games) = (&out, &written, &games);
            std::thread::Builder::new()
                .stack_size(16 << 20)
                .spawn_scoped(s, move || {
                    let mut e = ForgeMax::new(8, 1);
                    e.set_net(cfg.net.clone());
                    let mut rng = Rng(cfg.seed ^ (t as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
                    while !stop.load(Ordering::Relaxed) && written.load(Ordering::Relaxed) < cfg.positions {
                        let plies = cfg.random_plies + rng.below(3);
                        let recs = selfplay(&mut e, &mut rng, cfg.nodes, plies);
                        if recs.is_empty() {
                            continue;
                        }
                        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                        for r in &recs {
                            let _ = o.write_all(&r.b);
                        }
                        drop(o);
                        let n = written.fetch_add(recs.len() as u64, Ordering::Relaxed) + recs.len() as u64;
                        let g = games.fetch_add(1, Ordering::Relaxed) + 1;
                        if g % 50 == 0 {
                            progress(g, n, start.elapsed().as_secs_f64());
                        }
                    }
                })
                .expect("datagen thread");
        }
    });
    out.into_inner().unwrap_or_else(|e| e.into_inner()).flush().map_err(|e| e.to_string())?;
    Ok(written.load(Ordering::Relaxed))
}

#[inline]
fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Target for a position from White's view: a blend of the game result and the
/// search's own score (both as an expected score 0..1).
#[inline]
fn target_white(r: &Record, lambda: f64) -> f64 {
    lambda * r.result() as f64 / 2.0 + (1.0 - lambda) * sigmoid(r.score() as f64 / 400.0)
}

/// Counts every weight's use in one position (White minus Black).
struct DenseTrace {
    counts: Vec<i32>,
    touched: Vec<u16>,
}

impl eval::Acc for DenseTrace {
    #[inline(always)]
    fn add(&mut self, idx: usize, n: i32) {
        if n != 0 {
            if self.counts[idx] == 0 {
                self.touched.push(idx as u16);
            }
            self.counts[idx] += n;
        }
    }
}

/// Texel tuning: fit every evaluation weight to the positions with Adam, full batch.
pub fn texel(recs: &[Record], start: &Weights, epochs: usize, lambda: f64, threads: usize, report: &dyn Fn(usize, f64)) -> Weights {
    let mut w: Vec<[f64; 2]> = start.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let (mut m, mut v) = (vec![[0f64; 2]; N_PARAMS], vec![[0f64; 2]; N_PARAMS]);
    let boards: Vec<(Board, f64)> = recs.iter().filter_map(|r| r.board().map(|b| (b, target_white(r, lambda)))).collect();
    let lr = 1.0;
    for epoch in 1..=epochs {
        let chunk = boards.len().div_ceil(threads.max(1)).max(1);
        let parts: Vec<(Vec<[f64; 2]>, f64)> = std::thread::scope(|s| {
            let hs: Vec<_> = boards
                .chunks(chunk)
                .map(|part| {
                    let w = &w;
                    s.spawn(move || {
                        let mut g = vec![[0f64; 2]; N_PARAMS];
                        let mut loss = 0.0;
                        let mut tr = DenseTrace { counts: vec![0; N_PARAMS], touched: Vec::with_capacity(128) };
                        for (b, t) in part {
                            for &i in &tr.touched {
                                tr.counts[i as usize] = 0;
                            }
                            tr.touched.clear();
                            let phase = eval::terms(b, &mut tr) as f64;
                            let (mut mg, mut eg) = (0.0, 0.0);
                            for &i in &tr.touched {
                                let c = tr.counts[i as usize] as f64;
                                mg += w[i as usize][0] * c;
                                eg += w[i as usize][1] * c;
                            }
                            let lin = (mg * phase + eg * (24.0 - phase)) / 24.0;
                            let sc = eval::scale(b, lin as i32) as f64 / 64.0;
                            let p = sigmoid(lin * sc / 400.0);
                            loss += (p - t) * (p - t);
                            let d = 2.0 * (p - t) * p * (1.0 - p) / 400.0 * sc;
                            for &i in &tr.touched {
                                let c = tr.counts[i as usize] as f64;
                                g[i as usize][0] += d * c * phase / 24.0;
                                g[i as usize][1] += d * c * (24.0 - phase) / 24.0;
                            }
                        }
                        (g, loss)
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().expect("tuner thread")).collect()
        });
        let n = boards.len().max(1) as f64;
        let mut grad = vec![[0f64; 2]; N_PARAMS];
        let mut loss = 0.0;
        for (g, l) in parts {
            loss += l;
            for i in 0..N_PARAMS {
                grad[i][0] += g[i][0] / n;
                grad[i][1] += g[i][1] / n;
            }
        }
        let (b1, b2, eps) = (0.9f64, 0.999f64, 1e-8);
        for i in 0..N_PARAMS {
            // The king's material has no meaning; keep it at 0.
            if i == eval::MAT + KING_T {
                continue;
            }
            for k in 0..2 {
                m[i][k] = b1 * m[i][k] + (1.0 - b1) * grad[i][k];
                v[i][k] = b2 * v[i][k] + (1.0 - b2) * grad[i][k] * grad[i][k];
                let mh = m[i][k] / (1.0 - b1.powi(epoch as i32));
                let vh = v[i][k] / (1.0 - b2.powi(epoch as i32));
                w[i][k] -= lr * mh / (vh.sqrt() + eps);
            }
        }
        report(epoch, loss / n);
    }
    std::array::from_fn(|i| [w[i][0].round() as i32, w[i][1].round() as i32])
}

/// The weights as text (one "mg eg" pair per line), the format `eval::initial` reads.
pub fn weights_text(w: &Weights) -> String {
    let mut s = format!("# ForgeMAX evaluation weights ({} pairs, middlegame endgame), fitted by Texel tuning on self-play positions.\n", N_PARAMS);
    for p in w {
        s.push_str(&format!("{} {}\n", p[0], p[1]));
    }
    s
}

/// The net while training (floats).
pub struct FloatNet {
    pub w1: Vec<f32>,
    pub b1: Vec<f32>,
    pub w2: Vec<f32>,
    pub b2: f32,
}

impl FloatNet {
    pub fn random(seed: u64) -> FloatNet {
        let mut rng = Rng(seed | 1);
        let mut gauss = |sd: f32| {
            let (u, v) = (rng.f32().max(1e-7), rng.f32());
            sd * (-2.0 * u.ln()).sqrt() * (std::f32::consts::TAU * v).cos()
        };
        FloatNet {
            w1: (0..INPUTS * HIDDEN).map(|_| gauss(0.1)).collect(),
            b1: (0..HIDDEN).map(|_| 0.05).collect(),
            w2: (0..2 * HIDDEN).map(|_| gauss(1.0 / (2.0 * HIDDEN as f32).sqrt())).collect(),
            b2: 0.0,
        }
    }

    pub fn quantize(&self) -> nnue::Net {
        let q = |x: f32, s: i32| (x * s as f32).round().clamp(-32767.0, 32767.0) as i16;
        nnue::Net {
            w1: (0..INPUTS).map(|f| std::array::from_fn(|j| q(self.w1[f * HIDDEN + j], nnue::QA))).collect(),
            b1: std::array::from_fn(|j| q(self.b1[j], nnue::QA)),
            w2: std::array::from_fn(|j| q(self.w2[j], nnue::QB).clamp(-nnue::W2_MAX, nnue::W2_MAX)),
            b2: (self.b2 * (nnue::QA * nnue::QB) as f32).round() as i32,
        }
    }
}

struct Grads {
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: f32,
    rows: Vec<u16>,
    seen: Vec<bool>,
    loss: f64,
}

impl Grads {
    fn new() -> Grads {
        Grads { w1: vec![0.0; INPUTS * HIDDEN], b1: vec![0.0; HIDDEN], w2: vec![0.0; 2 * HIDDEN], b2: 0.0, rows: vec![], seen: vec![false; INPUTS], loss: 0.0 }
    }
    fn reset(&mut self) {
        for &f in &self.rows {
            self.w1[f as usize * HIDDEN..(f as usize + 1) * HIDDEN].fill(0.0);
            self.seen[f as usize] = false;
        }
        self.rows.clear();
        self.b1.fill(0.0);
        self.w2.fill(0.0);
        self.b2 = 0.0;
        self.loss = 0.0;
    }
}

/// One position's forward and backward pass, adding its gradient to `g`.
fn backprop(net: &FloatNet, r: &Record, lambda: f32, g: &mut Grads) {
    let mut ps = [(0u8, 0u8); 32];
    let n = r.pieces(&mut ps);
    let stm = r.stm();
    let mut feats = [[0usize; 32]; 2];
    let mut h = [[0f32; HIDDEN]; 2];
    for (side, persp) in [stm, stm ^ 1].into_iter().enumerate() {
        h[side].copy_from_slice(&net.b1);
        for (k, &(pc, sq)) in ps[..n].iter().enumerate() {
            let f = nnue::feature(persp, pc as usize, sq as usize);
            feats[side][k] = f;
            let row = &net.w1[f * HIDDEN..(f + 1) * HIDDEN];
            for j in 0..HIDDEN {
                h[side][j] += row[j];
            }
        }
    }
    let mut out = net.b2;
    for side in 0..2 {
        for j in 0..HIDDEN {
            let a = h[side][j].clamp(0.0, 1.0);
            out += a * a * net.w2[side * HIDDEN + j];
        }
    }
    let p = 1.0 / (1.0 + (-out).exp());
    let (score, result) = if stm == WHITE { (r.score() as f32, r.result() as f32 / 2.0) } else { (-r.score() as f32, 1.0 - r.result() as f32 / 2.0) };
    let t = lambda * result + (1.0 - lambda) / (1.0 + (-score / 400.0).exp());
    g.loss += ((p - t) * (p - t)) as f64;
    let d = 2.0 * (p - t) * p * (1.0 - p);
    g.b2 += d;
    for side in 0..2 {
        let mut dh = [0f32; HIDDEN];
        for j in 0..HIDDEN {
            let x = h[side][j];
            let a = x.clamp(0.0, 1.0);
            g.w2[side * HIDDEN + j] += d * a * a;
            if x > 0.0 && x < 1.0 {
                dh[j] = d * net.w2[side * HIDDEN + j] * 2.0 * x;
            }
        }
        for j in 0..HIDDEN {
            g.b1[j] += dh[j];
        }
        for &f in &feats[side][..n] {
            if !g.seen[f] {
                g.seen[f] = true;
                g.rows.push(f as u16);
            }
            let row = &mut g.w1[f * HIDDEN..(f + 1) * HIDDEN];
            for j in 0..HIDDEN {
                row[j] += dh[j];
            }
        }
    }
}

pub struct TrainCfg {
    pub epochs: usize,
    pub batch: usize,
    pub lr: f32,
    pub lambda: f32,
    pub threads: usize,
    pub seed: u64,
}

/// Train a net on the positions (mini-batch Adam, learning rate dropped late).
pub fn train(recs: &[Record], cfg: &TrainCfg, stop: &AtomicBool, report: &dyn Fn(usize, f64, f64, &FloatNet)) -> FloatNet {
    let mut net = FloatNet::random(cfg.seed);
    let sizes = [INPUTS * HIDDEN, HIDDEN, 2 * HIDDEN, 1];
    let mut m: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n]).collect();
    let mut v: Vec<Vec<f32>> = sizes.iter().map(|&n| vec![0.0; n]).collect();
    let threads = cfg.threads.clamp(1, 64);
    let mut grads: Vec<Grads> = (0..threads).map(|_| Grads::new()).collect();
    let mut order: Vec<u32> = (0..recs.len() as u32).collect();
    let mut rng = Rng(cfg.seed ^ 0xABCD | 1);
    let mut step = 0i32;
    let start = Instant::now();
    for epoch in 1..=cfg.epochs {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let lr = cfg.lr * if epoch * 10 > cfg.epochs * 85 / 10 { 0.1 } else if epoch * 10 > cfg.epochs * 6 { 0.3 } else { 1.0 };
        let mut loss = 0.0;
        for batch in order.chunks(cfg.batch.max(256)) {
            let per = batch.len().div_ceil(threads);
            std::thread::scope(|s| {
                for (g, part) in grads.iter_mut().zip(batch.chunks(per)) {
                    let net = &net;
                    s.spawn(move || {
                        g.reset();
                        for &i in part {
                            backprop(net, &recs[i as usize], cfg.lambda, g);
                        }
                    });
                }
            });
            // Sum the threads' gradients into the first, then one Adam step.
            let (first, rest) = grads.split_first_mut().expect("threads");
            for g in rest.iter() {
                for &f in &g.rows {
                    if !first.seen[f as usize] {
                        first.seen[f as usize] = true;
                        first.rows.push(f);
                    }
                    let (a, b) = (f as usize * HIDDEN, (f as usize + 1) * HIDDEN);
                    for j in a..b {
                        first.w1[j] += g.w1[j];
                    }
                }
                for j in 0..HIDDEN {
                    first.b1[j] += g.b1[j];
                }
                for j in 0..2 * HIDDEN {
                    first.w2[j] += g.w2[j];
                }
                first.b2 += g.b2;
                first.loss += g.loss;
            }
            loss += first.loss;
            step += 1;
            let scale = 1.0 / batch.len() as f32;
            let (b1, b2, eps) = (0.9f32, 0.999f32, 1e-8f32);
            let (c1, c2) = (1.0 - b1.powi(step), 1.0 - b2.powi(step));
            let adam = |p: &mut f32, g: f32, m: &mut f32, v: &mut f32, clip: f32| {
                *m = b1 * *m + (1.0 - b1) * g;
                *v = b2 * *v + (1.0 - b2) * g * g;
                *p -= lr * (*m / c1) / ((*v / c2).sqrt() + eps);
                *p = p.clamp(-clip, clip);
            };
            // Only the input rows this batch touched get a step (the rest had no gradient).
            for &f in &first.rows {
                for j in f as usize * HIDDEN..(f as usize + 1) * HIDDEN {
                    adam(&mut net.w1[j], first.w1[j] * scale, &mut m[0][j], &mut v[0][j], 1.98);
                }
            }
            for j in 0..HIDDEN {
                adam(&mut net.b1[j], first.b1[j] * scale, &mut m[1][j], &mut v[1][j], 1.98);
            }
            for j in 0..2 * HIDDEN {
                adam(&mut net.w2[j], first.w2[j] * scale, &mut m[2][j], &mut v[2][j], 1.98);
            }
            adam(&mut net.b2, first.b2 * scale, &mut m[3][0], &mut v[3][0], 100.0);
        }
        report(epoch, loss / recs.len().max(1) as f64, start.elapsed().as_secs_f64(), &net);
    }
    net
}

/// Mean squared error of a playing net (or the hand-written evaluation) on positions.
pub fn validate(recs: &[Record], net: Option<&nnue::Net>, w: &Weights, lambda: f64) -> f64 {
    let mut loss = 0.0;
    let mut n = 0;
    for r in recs {
        let Some(b) = r.board() else { continue };
        let stm_cp = match net {
            Some(net) => net.evaluate(&net.refresh(&b), b.stm),
            None => eval::evaluate(&b, w),
        };
        let white = if b.stm == WHITE { stm_cp } else { -stm_cp };
        let p = sigmoid(white as f64 / 400.0);
        let t = target_white(r, lambda);
        loss += (p - t) * (p - t);
        n += 1;
    }
    loss / n.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip() {
        let b = Board::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R b - - 0 1").unwrap();
        let mut r = Record::new(&b, -123);
        r.set_result(2);
        let back = r.board().unwrap();
        assert_eq!(back.mailbox, b.mailbox);
        assert_eq!(back.stm, BLACK);
        assert_eq!((r.score(), r.result()), (-123, 2));
    }

    #[test]
    fn a_tiny_net_learns_material() {
        // Positions where White is a queen up and wins, or Black is and wins.
        let mut recs = vec![];
        for (fen, res, sc) in [("4k3/8/8/8/8/8/8/Q3K3 w - - 0 1", 2u8, 900), ("q3k3/8/8/8/8/8/8/4K3 w - - 0 1", 0, -900), ("4k3/8/8/8/8/8/8/Q3K3 b - - 0 1", 2, 900), ("q3k3/8/8/8/8/8/8/4K3 b - - 0 1", 0, -900)] {
            let mut r = Record::new(&Board::from_fen(fen).unwrap(), sc);
            r.set_result(res);
            for _ in 0..64 {
                recs.push(r);
            }
        }
        let cfg = TrainCfg { epochs: 40, batch: 64, lr: 0.01, lambda: 0.5, threads: 2, seed: 3 };
        let net = train(&recs, &cfg, &AtomicBool::new(false), &|_, _, _, _| {}).quantize();
        let b = Board::from_fen("4k3/8/8/8/8/8/8/Q3K3 w - - 0 1").unwrap();
        assert!(net.evaluate(&net.refresh(&b), b.stm) > 200);
        let b = Board::from_fen("q3k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        assert!(net.evaluate(&net.refresh(&b), b.stm) < -200);
    }

    #[test]
    fn selfplay_writes_labelled_positions() {
        let mut e = ForgeMax::new(4, 1);
        let mut rng = Rng(9);
        let recs = selfplay(&mut e, &mut rng, 300, 6);
        assert!(!recs.is_empty());
        let res = recs[0].result();
        assert!(res <= 2 && recs.iter().all(|r| r.result() == res && r.board().is_some()));
    }
}
