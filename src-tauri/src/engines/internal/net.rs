//! "Forge Net": a SMALL original neural evaluation, trained on this computer from
//! games the internal engine plays against itself. 768 inputs (piece type and
//! colour on each square, seen from the side to move) -> 32 hidden units (ReLU)
//! -> 1 output. Standard 8x8 chess only.
//!
//! HONEST: this is a tiny network trained in minutes to imitate the classical
//! evaluation's search results plus game results. It is not Stockfish's NNUE and
//! is not expected to be stronger than the classical evaluation; the engine
//! blends the two (half each) when "Forge Net" is switched on.
use crate::core::rules::{Position, Rules};
use crate::engines::styles::Rng;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

pub const IN: usize = 768;
pub const H: usize = 32;
/// Output units -> centipawns (the network learns tanh(cp / SCALE)).
const SCALE: f32 = 400.0;
const MAGIC: &[u8; 6] = b"CFNET1";

#[derive(Clone, Debug, PartialEq)]
pub struct Net {
    w1: Vec<f32>,
    b1: [f32; H],
    w2: [f32; H],
    b2: f32,
}

/// Standard piece ids in feature order.
const KINDS: [&str; 6] = ["pawn", "knight", "bishop", "rook", "queen", "king"];

/// Kind index -> feature plane (0..6), or None when the board is not plain chess.
pub fn kind_map(r: &Rules) -> Option<Vec<u8>> {
    if !r.standard || r.w != 8 || r.h != 8 || r.n_teams() != 2 {
        return None;
    }
    r.kinds.iter().map(|k| KINDS.iter().position(|id| *id == k.desc.id).map(|i| i as u8)).collect()
}

/// Active input features of `pos`, from the side to move's point of view.
pub fn features(map: &[u8], pos: &Position, out: &mut Vec<u16>) {
    out.clear();
    let me = pos.side;
    for c in 0..64 {
        let p = pos.cells[c];
        if p.is_empty() {
            continue;
        }
        let Some(&plane) = map.get(p.k()) else { continue };
        let (x, y) = (c % 8, c / 8);
        // Mirror the board for Black so "my pawns go up" in both cases.
        let sq = if me == 0 { c } else { (7 - y) * 8 + x };
        let side = if p.team == me { 0 } else { 6 };
        out.push(((plane as usize + side) * 64 + sq) as u16);
    }
}

impl Net {
    pub fn random(seed: u64) -> Net {
        let mut rng = Rng::new(seed);
        let mut g = |s: f32| (rng.f64() as f32 * 2.0 - 1.0) * s;
        let w1 = (0..IN * H).map(|_| g(0.1)).collect();
        let mut w2 = [0.0; H];
        w2.iter_mut().for_each(|w| *w = g(0.3));
        Net { w1, b1: [0.0; H], w2, b2: 0.0 }
    }

    fn hidden(&self, feats: &[u16]) -> [f32; H] {
        let mut acc = self.b1;
        for &f in feats {
            let row = &self.w1[f as usize * H..f as usize * H + H];
            for j in 0..H {
                acc[j] += row[j];
            }
        }
        acc
    }

    /// Raw output (tanh space before the squash).
    pub fn raw(&self, feats: &[u16]) -> f32 {
        let h = self.hidden(feats);
        self.b2 + (0..H).map(|j| self.w2[j] * h[j].max(0.0)).sum::<f32>()
    }

    /// Centipawns for the side to move.
    pub fn eval_cp(&self, feats: &[u16]) -> i32 {
        (self.raw(feats) * SCALE).clamp(-2000.0, 2000.0) as i32
    }

    /// One SGD step on a sample; returns its squared error.
    fn step(&mut self, feats: &[u16], target: f32, lr: f32) -> f32 {
        let h = self.hidden(feats);
        let o = self.b2 + (0..H).map(|j| self.w2[j] * h[j].max(0.0)).sum::<f32>();
        let y = o.tanh();
        let err = y - target;
        let g = 2.0 * err * (1.0 - y * y);
        for j in 0..H {
            let a = h[j].max(0.0);
            let gh = if h[j] > 0.0 { g * self.w2[j] } else { 0.0 };
            self.w2[j] -= lr * g * a;
            self.b1[j] -= lr * gh;
            if gh != 0.0 {
                for &f in feats {
                    self.w1[f as usize * H + j] -= lr * gh;
                }
            }
        }
        self.b2 -= lr * g;
        err * err
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mut b = Vec::with_capacity(16 + 4 * (IN * H + 2 * H + 1));
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&(H as u32).to_le_bytes());
        for v in self.w1.iter().chain(self.b1.iter()).chain(self.w2.iter()).chain(std::iter::once(&self.b2)) {
            b.extend_from_slice(&v.to_le_bytes());
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &b).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn load(path: &Path) -> Result<Net, String> {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        let n = IN * H + 2 * H + 1;
        if b.len() != 10 + 4 * n || &b[..6] != MAGIC || u32::from_le_bytes([b[6], b[7], b[8], b[9]]) as usize != H {
            return Err("not a Forge Net file (or a different version)".into());
        }
        let f: Vec<f32> = b[10..].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        if f.iter().any(|v| !v.is_finite()) {
            return Err("the network file is damaged".into());
        }
        let mut b1 = [0.0; H];
        let mut w2 = [0.0; H];
        b1.copy_from_slice(&f[IN * H..IN * H + H]);
        w2.copy_from_slice(&f[IN * H + H..IN * H + 2 * H]);
        Ok(Net { w1: f[..IN * H].to_vec(), b1, w2, b2: f[n - 1] })
    }
}

/// A training example: features + target in tanh space (-1..1, side to move).
#[derive(Clone)]
pub struct Sample {
    pub feats: Vec<u16>,
    pub target: f32,
}

pub fn mean_loss(net: &Net, data: &[Sample]) -> f32 {
    if data.is_empty() {
        return 0.0;
    }
    data.iter().map(|s| (net.raw(&s.feats).tanh() - s.target).powi(2)).sum::<f32>() / data.len() as f32
}

/// Plain SGD over shuffled samples. `on_epoch(epoch, loss)` may return false to stop.
pub fn train(mut net: Net, data: &mut [Sample], epochs: u32, seed: u64, on_epoch: &mut dyn FnMut(u32, f32) -> bool) -> Net {
    let mut rng = Rng::new(seed);
    for e in 0..epochs {
        // Fisher-Yates shuffle.
        for i in (1..data.len()).rev() {
            data.swap(i, rng.below(i + 1));
        }
        let lr = 0.02 / (1.0 + e as f32 * 0.25);
        let total: f32 = data.iter().map(|s| net.step(&s.feats, s.target, lr)).sum();
        if !on_epoch(e + 1, total / data.len().max(1) as f32) {
            break;
        }
    }
    net
}

/// The trained network in use (None until one is trained or loaded).
fn slot() -> &'static RwLock<Option<Arc<Net>>> {
    static S: OnceLock<RwLock<Option<Arc<Net>>>> = OnceLock::new();
    S.get_or_init(|| RwLock::new(None))
}

pub fn current() -> Option<Arc<Net>> {
    slot().read().ok().and_then(|g| g.clone())
}

pub fn install(net: Option<Net>) {
    if let Ok(mut g) = slot().write() {
        *g = net.map(Arc::new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::notation::from_fen;

    #[test]
    fn training_lowers_the_loss_and_the_file_round_trips() {
        let r = crate::core::standard_rules();
        let map = kind_map(&r).expect("standard chess");
        // Target: material balance for the side to move (a function the net can learn).
        let fens = [
            "4k3/8/8/8/8/8/8/3QK3 w - - 0 1",
            "4k3/8/8/8/8/8/8/3QK3 b - - 0 1",
            "3qk3/8/8/8/8/8/8/4K3 w - - 0 1",
            "3qk3/8/8/8/8/8/8/4K3 b - - 0 1",
            "4k3/8/8/8/8/8/8/R3K3 w - - 0 1",
            "r3k3/8/8/8/8/8/8/4K3 w - - 0 1",
            "4k3/pppp4/8/8/8/8/8/4K3 w - - 0 1",
            "4k3/8/8/8/8/8/PPPP4/4K3 w - - 0 1",
        ];
        let mut data: Vec<Sample> = fens
            .iter()
            .map(|f| {
                let p = from_fen(&r, f).unwrap();
                let mut feats = vec![];
                features(&map, &p, &mut feats);
                let mat = crate::engines::material_for(&r, &p, p.side);
                Sample { feats, target: (mat as f32 / SCALE).tanh() }
            })
            .collect();
        let start = Net::random(7);
        let before = mean_loss(&start, &data);
        let net = train(start, &mut data, 300, 9, &mut |_, _| true);
        let after = mean_loss(&net, &data);
        assert!(after < before * 0.2, "loss {} -> {}", before, after);
        // Up a queen is good, down a queen is bad, from either side.
        let eval = |f: &str| {
            let mut v = vec![];
            features(&map, &from_fen(&r, f).unwrap(), &mut v);
            net.eval_cp(&v)
        };
        assert!(eval(fens[0]) > 300 && eval(fens[1]) < -300, "{} {}", eval(fens[0]), eval(fens[1]));
        let path = std::env::temp_dir().join(format!("cfnet-{}.bin", std::process::id()));
        net.save(&path).unwrap();
        assert_eq!(Net::load(&path).unwrap(), net);
        std::fs::write(&path, b"nope").unwrap();
        assert!(Net::load(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn self_play_data_and_an_engine_with_the_net_still_finds_mate() {
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut games = 0;
        let data = self_play_samples(2, 5, &stop, &mut |g, _| games = g);
        assert_eq!(games, 2);
        assert!(data.len() > 20 && data.iter().all(|s| s.target.abs() <= 1.0 && !s.feats.is_empty()));
        let r = Arc::new(crate::core::standard_rules());
        let mut e = super::super::InternalEngine::new(r.clone());
        e.set_net(Some(Arc::new(Net::random(1))));
        assert!(e.net.is_some());
        let p = from_fen(&r, "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
        let res = e.search(&p, &[p.hash], super::super::Limits { max_depth: 3, max_nodes: u64::MAX, move_time_ms: 2000 }, false, None);
        assert_eq!(r.uci(res.moves[0].mv), "a1a8");
    }

    #[test]
    fn only_plain_chess_has_features() {
        assert!(kind_map(&crate::core::standard_rules()).is_some());
        let (pieces, mut board) = crate::core::standard_pack();
        board.width = 9;
        for row in board.layout.iter_mut() {
            row.push_str(" .");
        }
        assert!(kind_map(&Rules::compile(&board, &pieces).unwrap()).is_none());
    }
}

/// Training data from games the internal engine plays against itself: a few
/// random opening moves for variety, then short searches. Each position's target
/// mixes the search score (75%) with the final result (25%), side to move.
pub fn self_play_samples(games: u32, seed: u64, stop: &std::sync::atomic::AtomicBool, on_game: &mut dyn FnMut(u32, usize)) -> Vec<Sample> {
    use crate::core::game::{Game, Outcome};
    use std::sync::atomic::Ordering;
    let rules = Arc::new(crate::core::standard_rules());
    let map = kind_map(&rules).expect("standard chess");
    let mut eng = super::InternalEngine::new(rules.clone());
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    for gi in 0..games {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        eng.set_seed(rng.next_u64());
        let mut g = Game::new(rules.clone());
        let random_plies = 4 + rng.below(5);
        let mut found: Vec<(Vec<u16>, f32, u8)> = Vec::new();
        for ply in 0..240 {
            if g.outcome() != Outcome::Ongoing {
                break;
            }
            let legal = g.legal();
            let mv = if ply < random_plies {
                legal[rng.below(legal.len())]
            } else {
                let res = eng.search(g.current(), &g.history_hashes(), super::Limits { max_depth: 3, max_nodes: 4000, move_time_ms: 300 }, false, None);
                let Some(best) = res.moves.first() else { break };
                if best.score.abs() < super::MATE - 200 && !rules.in_check(g.current(), g.current().side as usize) {
                    let mut f = Vec::new();
                    features(&map, g.current(), &mut f);
                    found.push((f, best.score as f32, g.current().side));
                }
                best.mv
            };
            if g.play(mv).is_err() {
                break;
            }
        }
        // Result from White's point of view (unfinished games count as draws).
        let white = match g.outcome() {
            Outcome::Win { team, .. } => if team == 0 { 1.0 } else { -1.0 },
            _ => 0.0,
        };
        for (feats, score, side) in found {
            let result = if side == 0 { white } else { -white };
            out.push(Sample { feats, target: 0.75 * (score / SCALE).tanh() + 0.25 * result });
        }
        on_game(gi + 1, out.len());
    }
    out
}
