//! Style layer: a thin policy ON TOP of one engine.
//! Eval-term styles (aggressive, defensive, inspired-by presets) change the
//! engine's evaluation weights so the search itself leans that way. Selection
//! styles (unpredictable, endgame, human) pick from the engine's ranked
//! `topMoves` list. Every style only ever returns a move from that legal list.
//!
//! HONESTY: "unpredictable" and "endgame" are fun/training personalities. Strong
//! engines are not confused by odd moves; these styles do not beat them.
use crate::engines::internal::eval::EvalParams;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Default,
    Aggressive,
    Defensive,
    Human,
    Unpredictable,
    Endgame,
    Magnus,
    Fischer,
    Kasparov,
    Capablanca,
    Romantic,
    Positional,
    /// Everything to win: every search technique, most cores, a big table, endgame
    /// tables, sound book lines, a draw only when it is behind.
    Max,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleInfo {
    pub id: Style,
    pub label: &'static str,
    pub description: &'static str,
    /// True for named-player flavours: heuristic presets, NOT models of real players.
    pub inspired_by: bool,
}

pub fn catalog() -> Vec<StyleInfo> {
    use Style::*;
    vec![
        StyleInfo { id: Default, label: "Default", description: "Plays the engine's best move.", inspired_by: false },
        StyleInfo { id: Aggressive, label: "Aggressive", description: "Extra weight on checks, attacks near the enemy king, avoids draws; values material slightly less (more willing to sacrifice).", inspired_by: false },
        StyleInfo { id: Defensive, label: "Defensive", description: "Heavier king safety, penalises hanging pieces, happy with draws.", inspired_by: false },
        StyleInfo { id: Human, label: "Human-like", description: "Targets the chosen ELO with a human-ish blunder model and a preference for natural captures/checks. For real human imitation, configure a Maia network as a UCI engine.", inspired_by: false },
        StyleInfo { id: Unpredictable, label: "Unpredictable", description: "Stochastic pick controlled by the chaos slider: low chaos ≈ best move, high chaos mixes in decent and silly moves. For fun and variety — it does NOT beat strong engines.", inspired_by: false },
        StyleInfo { id: Endgame, label: "Throw the game", description: "Joke / trainer mode: deliberately plays near-worst legal moves and may resign. It is losing on purpose.", inspired_by: false },
        StyleInfo { id: Magnus, label: "Magnus (inspired-by)", description: "Heuristic preset: universal, slight endgame and mobility preference. Not a model of the real player.", inspired_by: true },
        StyleInfo { id: Fischer, label: "Fischer (inspired-by)", description: "Heuristic preset: active pieces, clear initiative, avoids draws. Not a model of the real player.", inspired_by: true },
        StyleInfo { id: Kasparov, label: "Kasparov (inspired-by)", description: "Heuristic preset: dynamic king attacks and initiative. Not a model of the real player.", inspired_by: true },
        StyleInfo { id: Capablanca, label: "Capablanca (inspired-by)", description: "Heuristic preset: simplify when ahead, endgame preference, low risk. Not a model of the real player.", inspired_by: true },
        StyleInfo { id: Romantic, label: "Romantic", description: "Gambits and attacks: material counts for less, initiative, king attacks and checks for more, and draws are avoided — so it sacrifices more often. Sound or not, the search still decides.", inspired_by: false },
        StyleInfo { id: Max, label: "ForgeMAX", description: "Everything to win. In standard chess it is ForgeMAX, the dedicated engine (bitboards, all cores but one, a 256 MB table); on other boards, the generic engine with every technique that measured as a gain. Both use the endgame tables, only sound book lines, more time when the position is critical, and avoid a draw when better and take it when worse.", inspired_by: false },
        StyleInfo { id: Positional, label: "Positional", description: "Piece placement, pawn structure and safety over tactics; keeps pieces on when ahead and is happy to manoeuvre.", inspired_by: false },
    ]
}

pub fn eval_params(style: Style) -> EvalParams {
    let d = EvalParams::default();
    match style {
        Style::Default | Style::Human | Style::Unpredictable | Style::Endgame | Style::Max => d,
        Style::Aggressive => EvalParams { material: 92, king_attack: 220, king_shield: 70, check_bonus: 35, contempt: 40, mobility: 120, ..d },
        Style::Defensive => EvalParams { material: 105, king_shield: 180, king_danger: 170, king_attack: 60, hanging: 100, contempt: -15, ..d },
        Style::Magnus => EvalParams { mobility: 120, pawns: 115, contempt: 10, hanging: 40, ..d },
        Style::Fischer => EvalParams { mobility: 150, king_attack: 130, pawns: 110, contempt: 25, ..d },
        Style::Kasparov => EvalParams { mobility: 140, king_attack: 190, check_bonus: 25, king_shield: 90, contempt: 30, material: 96, ..d },
        Style::Capablanca => EvalParams { simplify: 12, pawns: 130, king_attack: 70, hanging: 80, contempt: 0, mobility: 90, ..d },
        Style::Romantic => EvalParams { material: 84, king_attack: 250, check_bonus: 40, mobility: 140, king_shield: 60, contempt: 45, ..d },
        Style::Positional => EvalParams { pst: 135, pawns: 145, mobility: 120, king_attack: 70, king_shield: 120, hanging: 60, simplify: -6, contempt: 5, ..d },
    }
}

/// Small xorshift64* RNG (no dependency; not for cryptography).
#[derive(Debug, Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.max(1))
    }
    pub fn from_time() -> Rng {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
        Rng::new(t ^ 0x2545_F491_4F6C_DD1D)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    pub score: i32,
    pub capture: bool,
    pub check: bool,
    /// What the move wins right away (centipawns of material), ignoring every
    /// reply: the one-move horizon a weaker player calculates with.
    pub greedy: i32,
}

/// A "natural" mistake, judged the way a weaker player looks at a position:
/// captures and checks are noticed first, the material won right away counts
/// fully, and how much worse the move really is (vs the best) only a tenth.
/// So the errors look like a person's (grabbing a pawn and missing the reply),
/// not random moves. An approximation of human play, not a model of a player.
fn natural_mistake(cands: &[Candidate], _temp: f64, rng: &mut Rng) -> usize {
    let best = cands.first().map_or(0, |c| c.score) as f64;
    let seen: Vec<f64> = cands
        .iter()
        .map(|c| c.greedy as f64 + if c.capture { 50.0 } else { 0.0 } + if c.check { 25.0 } else { 0.0 } + 0.1 * (c.score as f64 - best))
        .collect();
    softmax_pick(&seen, 40.0, rng)
}

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub style: Style,
    /// 0..1, only used by `Unpredictable`.
    pub chaos: f32,
    /// Chance per move of a deliberate inaccuracy (lower ELO).
    pub blunder_rate: f32,
    /// Softmax temperature in centipawns for inaccuracies / human style.
    pub temperature: f32,
}

impl Policy {
    /// Does this policy need every root move scored?
    pub fn needs_ranked(&self) -> bool {
        matches!(self.style, Style::Human | Style::Endgame) || (self.style == Style::Unpredictable && self.chaos > 0.0) || self.blunder_rate > 0.0
    }
}

fn softmax_pick(scores: &[f64], temp: f64, rng: &mut Rng) -> usize {
    let best = scores.iter().cloned().fold(f64::MIN, f64::max);
    let w: Vec<f64> = scores.iter().map(|s| ((s - best) / temp.max(1.0)).exp()).collect();
    let total: f64 = w.iter().sum();
    let mut x = rng.f64() * total;
    for (i, wi) in w.iter().enumerate() {
        if x < *wi {
            return i;
        }
        x -= wi;
    }
    0
}

/// Pick an index into `cands`, which must be sorted best-first.
pub fn choose(p: &Policy, cands: &[Candidate], rng: &mut Rng) -> usize {
    let n = cands.len();
    if n <= 1 {
        return 0;
    }
    let scores: Vec<f64> = cands.iter().map(|c| c.score as f64).collect();
    match p.style {
        Style::Endgame => {
            // Near-worst: one of the 3 lowest-scored moves.
            let k = n.min(3);
            n - 1 - rng.below(k)
        }
        Style::Unpredictable => {
            let c = p.chaos.clamp(0.0, 1.0) as f64;
            if c <= 0.0 {
                return 0;
            }
            if rng.f64() < c * c * 0.25 {
                return rng.below(n); // a silly move
            }
            softmax_pick(&scores, 5.0 + c * c * 400.0, rng)
        }
        Style::Human => {
            let adj: Vec<f64> = cands.iter().map(|c| c.score as f64 + if c.capture { 30.0 } else { 0.0 } + if c.check { 20.0 } else { 0.0 }).collect();
            if rng.f64() < p.blunder_rate as f64 {
                return natural_mistake(cands, p.temperature as f64, rng);
            }
            softmax_pick(&adj, p.temperature as f64, rng)
        }
        _ => {
            if p.blunder_rate > 0.0 && rng.f64() < p.blunder_rate as f64 {
                natural_mistake(cands, p.temperature as f64, rng)
            } else {
                0
            }
        }
    }
}
