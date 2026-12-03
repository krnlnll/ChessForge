//! Engines: the original internal engine, the style layer, the UCI adapter, and
//! a host that turns an `EngineSpec` (backend + style + strength) into a move.
pub mod explain;
pub mod internal;
pub mod styles;
pub mod uci;

use crate::core::rules::{Position, Rules};
use internal::{InternalEngine, Limits, MATE};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use styles::{Candidate, Policy, Rng, Style};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Backend {
    Internal,
    /// External UCI binary installed by the user (standard chess only).
    Uci { path: String },
}

fn default_time() -> u64 {
    1000
}
fn default_resign() -> i32 {
    -800
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSpec {
    pub id: String,
    pub name: String,
    pub backend: Backend,
    #[serde(default)]
    pub style: Style,
    /// 0..1, for the unpredictable style.
    #[serde(default)]
    pub chaos: f32,
    /// None = full strength.
    #[serde(default)]
    pub elo: Option<u32>,
    #[serde(default)]
    pub depth: Option<u32>,
    #[serde(default)]
    pub nodes: Option<u64>,
    #[serde(default = "default_time")]
    pub move_time_ms: u64,
    /// Bias opening choice with the personal opening book.
    #[serde(default)]
    pub use_book: bool,
    /// "Throw" style may resign once its own best line is below `resign_below_cp`.
    #[serde(default)]
    pub resign: bool,
    #[serde(default = "default_resign")]
    pub resign_below_cp: i32,
    /// A roundtable personality playing as this engine (rival bots): it talks.
    #[serde(default)]
    pub persona: Option<String>,
    /// Strength-ladder tier: random, stupid, beginner, casual, club, strong or max.
    #[serde(default)]
    pub tier: Option<String>,
    /// One line shown under the name (presets).
    #[serde(default)]
    pub description: Option<String>,
    /// Evaluation weights that replace the style's (your double, built from your games).
    #[serde(default)]
    pub params: Option<internal::eval::EvalParams>,
    /// Your double: plays the moves you played in the same positions, when it knows them.
    #[serde(default)]
    pub imitate: bool,
    /// Adaptive difficulty: its ELO moves during a game with how the game goes.
    #[serde(default)]
    pub adaptive: bool,
    /// Blend the trained Forge Net into the internal engine's evaluation.
    #[serde(default)]
    pub net: bool,
}

/// The ladder from weakest to strongest (presets carry one of these in `tier`).
pub const TIERS: [&str; 7] = ["random", "stupid", "beginner", "casual", "club", "strong", "max"];

/// Approximate ELO -> search budget. Calibrated by feel and self-play, NOT a
/// rating system: treat the numbers as "weaker/stronger", not exact ratings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strength {
    pub depth: u32,
    pub nodes: u64,
    pub noise: i32,
    pub blunder_rate: f32,
    pub temperature: f32,
}

pub fn strength_for_elo(elo: Option<u32>) -> Strength {
    match elo {
        None => Strength { depth: 64, nodes: u64::MAX, noise: 0, blunder_rate: 0.0, temperature: 0.0 },
        Some(e) => {
            let e = e.clamp(400, 3000) as f64;
            Strength {
                depth: (1.0 + (e - 400.0) / 250.0) as u32,
                nodes: (300.0 * 2f64.powf((e - 400.0) / 180.0)) as u64,
                noise: ((2200.0 - e) / 8.0).max(0.0) as i32,
                blunder_rate: ((1800.0 - e) / 4000.0).max(0.0) as f32,
                temperature: ((2400.0 - e) / 6.0).max(10.0) as f32,
            }
        }
    }
}

/// Adaptive difficulty: the next ELO for an engine after a move it scored
/// `engine_score` (its own view, centipawns). Winning easily -> it eases off;
/// losing -> it tries harder. It follows the game, not your rating. 400..2600.
pub fn adapt_elo(elo: u32, engine_score: i32) -> u32 {
    let e = elo as i32;
    let n = match engine_score {
        s if s > 300 => e - 60,
        s if s > 150 => e - 25,
        s if s < -300 => e + 80,
        s if s < -100 => e + 35,
        _ => e,
    };
    n.clamp(400, 2600) as u32
}

/// What an engine is asked to look at.
#[derive(Clone)]
pub struct SearchInput {
    pub rules: Arc<Rules>,
    pub pos: Position,
    pub history: Vec<u64>,
    /// For UCI: starting FEN (None = startpos) and the moves played since.
    pub start_fen: Option<String>,
    pub moves: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedMove {
    pub uci: String,
    pub score: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub uci: String,
    /// Mover's perspective centipawns of the chosen move.
    pub score: i32,
    pub best_score: i32,
    pub mate: bool,
    /// Ranked best -> worst (all legal moves in analysis mode).
    pub ranked: Vec<RankedMove>,
    pub pv: Vec<String>,
    pub depth: u32,
    pub nodes: u64,
    pub millis: u64,
    pub resign: bool,
    pub engine: String,
    pub note: String,
}

/// Material balance for `team` (own minus others), kings excluded.
pub(crate) fn material_for(r: &Rules, pos: &crate::core::rules::Position, team: u8) -> i32 {
    (0..r.n_cells())
        .map(|c| pos.cells[c])
        .filter(|p| !p.is_empty() && !r.kinds[p.k()].desc.royal)
        .map(|p| if p.team == team { r.kinds[p.k()].value } else { -r.kinds[p.k()].value })
        .sum()
}

/// Boards no engine plays (Duck Chess): every engine call refuses them.
pub const HUMANS_ONLY: &str = "This variant is for humans only: no engine plays it.";

pub const VARIANT_NOTICE: &str = "External UCI engines only play standard chess. This board/piece set is a variant, so only the internal engine can play it.";

#[derive(Default)]
pub struct EngineHost {
    internal: HashMap<String, (usize, InternalEngine)>,
    uci: HashMap<String, uci::UciEngine>,
    rng: Option<Rng>,
    /// Analysis that keeps the spec's style (roundtable voices).
    keep_style: bool,
    /// Brain map: where to send search snapshots and how many nodes to draw (None = off).
    pub brain: Option<(internal::brain::BrainSink, usize)>,
}

impl EngineHost {
    /// Full-strength analysis (every move ranked, best first) seen through the
    /// spec's style: its evaluation weights, not the neutral ones.
    pub fn think_in_style(&mut self, spec: &EngineSpec, input: &SearchInput, stop: Option<Arc<AtomicBool>>) -> Result<Decision, String> {
        self.keep_style = true;
        let r = self.think(spec, input, true, stop);
        self.keep_style = false;
        r
    }

    fn rng(&mut self) -> &mut Rng {
        self.rng.get_or_insert_with(Rng::from_time)
    }

    fn internal_for(&mut self, key: &str, rules: &Arc<Rules>) -> &mut InternalEngine {
        let ptr = Arc::as_ptr(rules) as usize;
        let stale = self.internal.get(key).map(|(p, _)| *p != ptr).unwrap_or(true);
        if stale {
            self.internal.insert(key.to_string(), (ptr, InternalEngine::new(rules.clone())));
        }
        &mut self.internal.get_mut(key).expect("inserted").1
    }

    pub fn uci_for(&mut self, path: &str) -> Result<&mut uci::UciEngine, String> {
        let dead = self.uci.get_mut(path).map(|e| !e.alive()).unwrap_or(true);
        if dead {
            self.uci.remove(path);
            let e = uci::UciEngine::start(path)?;
            self.uci.insert(path.to_string(), e);
        }
        Ok(self.uci.get_mut(path).expect("inserted"))
    }

    pub fn drop_engine(&mut self, path: &str) {
        self.uci.remove(path);
    }

    /// Ask an engine for a move (`analyze` = score every legal move, no style).
    pub fn think(&mut self, spec: &EngineSpec, input: &SearchInput, analyze: bool, stop: Option<Arc<AtomicBool>>) -> Result<Decision, String> {
        if input.rules.board.humans_only() {
            return Err(HUMANS_ONLY.into());
        }
        let st = strength_for_elo(if analyze { None } else { spec.elo });
        let policy = Policy { style: if analyze { Style::Default } else { spec.style }, chaos: spec.chaos, blunder_rate: st.blunder_rate, temperature: st.temperature };
        let ranked_needed = analyze || policy.needs_ranked();
        let depth = spec.depth.unwrap_or(64).min(st.depth);
        let nodes = spec.nodes.unwrap_or(u64::MAX).min(st.nodes);
        let r = input.rules.clone();
        let legal = r.legal_moves(&input.pos);
        if legal.is_empty() {
            return Err("no legal moves".into());
        }

        let (mut ranked, pv, d, n, ms, name) = match &spec.backend {
            Backend::Internal => {
                let key = format!("{}@{}", spec.id, r.board.id);
                let seed = self.rng().next_u64();
                let neutral = analyze && !self.keep_style;
                let tracer = self.brain.clone().map(|(sink, cap)| internal::brain::Tracer::new(r.clone(), input.pos, sink, spec.name.clone(), cap));
                let eng = self.internal_for(&key, &r);
                eng.params = if neutral { Default::default() } else { spec.params.unwrap_or_else(|| styles::eval_params(spec.style)) };
                eng.set_net(if spec.net { internal::net::current() } else { None });
                eng.noise = st.noise;
                eng.set_seed(seed);
                let limits = Limits { max_depth: depth, max_nodes: nodes, move_time_ms: spec.move_time_ms };
                eng.brain = tracer;
                let res = eng.search(&input.pos, &input.history, limits, ranked_needed, stop);
                eng.brain = None;
                let pv = res.moves.first().map(|s| s.pv.iter().map(|m| r.uci(*m)).collect()).unwrap_or_default();
                let ranked: Vec<RankedMove> = res.moves.iter().map(|s| RankedMove { uci: r.uci(s.mv), score: s.score }).collect();
                (ranked, pv, res.depth, res.nodes, res.millis, "ChessForge Internal".to_string())
            }
            Backend::Uci { path } => {
                if !r.standard {
                    return Err(VARIANT_NOTICE.into());
                }
                let stop = stop.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
                let e = self.uci_for(path)?;
                e.limit_strength(if analyze { None } else { spec.elo })?;
                let multipv = if ranked_needed { legal.len().min(if analyze || spec.style == Style::Endgame { 64 } else { 8 }) } else { 1 } as u32;
                let t0 = std::time::Instant::now();
                let res = e.go(input.start_fen.as_deref(), &input.moves, spec.depth, spec.nodes, spec.move_time_ms, multipv, &stop)?;
                let name = e.name.clone();
                let mut ranked: Vec<RankedMove> = res.lines.iter().filter_map(|l| l.pv.first().map(|m| RankedMove { uci: m.clone(), score: l.score })).collect();
                if ranked.is_empty() || ranked[0].uci != res.bestmove {
                    ranked.retain(|m| m.uci != res.bestmove);
                    ranked.insert(0, RankedMove { uci: res.bestmove.clone(), score: res.lines.first().map(|l| l.score).unwrap_or(0) });
                }
                let pv = res.lines.first().map(|l| l.pv.clone()).unwrap_or_default();
                let depth = res.lines.first().map(|l| l.depth).unwrap_or(0);
                if let Some((sink, cap)) = &self.brain {
                    let lines: Vec<(Vec<String>, i32)> = res.lines.iter().map(|l| (l.pv.clone(), l.score)).collect();
                    sink(internal::brain::from_lines(&r, &input.pos, &lines, name.clone(), depth, res.nodes, *cap));
                }
                (ranked, pv, depth, res.nodes, t0.elapsed().as_millis() as u64, name)
            }
        };
        // Only legal moves survive (defends against a misbehaving engine).
        ranked.retain(|m| legal.iter().any(|&l| r.uci(l) == m.uci));
        if ranked.is_empty() {
            return Err("engine returned no legal move".into());
        }
        let cands: Vec<Candidate> = ranked
            .iter()
            .map(|m| {
                let mv = legal.iter().copied().find(|&l| r.uci(l) == m.uci).unwrap_or_default();
                let mut np = input.pos;
                r.apply(&mut np, mv, None);
                let greedy = material_for(&r, &np, input.pos.side) - material_for(&r, &input.pos, input.pos.side);
                Candidate { score: m.score, capture: mv.is_capture(), check: r.in_check(&np, np.side as usize), greedy }
            })
            .collect();
        let idx = if analyze { 0 } else { styles::choose(&policy, &cands, self.rng()) };
        let best_score = ranked[0].score;
        let chosen = ranked[idx].clone();
        let resign = !analyze && spec.resign && spec.style == Style::Endgame && best_score < spec.resign_below_cp;
        let note = match (analyze, spec.style) {
            (true, _) => String::new(),
            (_, Style::Endgame) => "Throwing on purpose (joke/trainer mode).".into(),
            (_, Style::Unpredictable) => format!("Chaos {:.0}% — for fun, not strength.", spec.chaos * 100.0),
            _ if r.n_teams() > 2 => "Multi-player board: shallow paranoid search, limited strength.".into(),
            _ => String::new(),
        };
        Ok(Decision {
            uci: chosen.uci,
            score: chosen.score,
            best_score,
            mate: best_score.abs() >= MATE - 200,
            pv: if idx == 0 { pv } else { vec![ranked[idx].uci.clone()] },
            ranked: if analyze { ranked } else { ranked.into_iter().take(8).collect() },
            depth: d,
            nodes: n,
            millis: ms,
            resign,
            engine: name,
            note,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Weak engines fall for a poisoned pawn (Qxd5?? Nxd5) far more often than
    /// strong ones, and never pick a random silly move instead.
    #[test]
    fn weak_engines_make_natural_mistakes() {
        let rules = Arc::new(crate::core::standard_rules());
        let pos = crate::core::notation::from_fen(&rules, "4k3/8/5n2/3p4/8/8/8/3QK3 w - - 0 1").unwrap();
        let input = SearchInput { rules: rules.clone(), pos, history: vec![pos.hash], start_fen: None, moves: vec![] };
        let mut host = EngineHost::default();
        let best = host.think(&EngineSpec { move_time_ms: 200, ..default_spec() }, &input, true, None).unwrap().uci;
        assert_ne!(best, "d1d5", "the capture really is a blunder");
        // Moves other than the best, over 200 tries.
        let errors = |host: &mut EngineHost, elo: u32, style: Style| {
            let spec = EngineSpec { elo: Some(elo), style, move_time_ms: 40, ..default_spec() };
            let mut count: std::collections::HashMap<String, usize> = Default::default();
            for _ in 0..200 {
                let u = host.think(&spec, &input, false, None).unwrap().uci;
                if u != best {
                    *count.entry(u).or_default() += 1;
                }
            }
            count
        };
        // Here every queen move but one keeps the win; only Qxd5 drops the queen.
        let weak = errors(&mut host, 800, Style::Human);
        assert!(weak.get("d1d5").copied().unwrap_or(0) >= 6, "an 800 human sometimes grabs the poisoned pawn: {:?}", weak);
        let strong = errors(&mut host, 2400, Style::Human);
        assert_eq!(strong.get("d1d5").copied().unwrap_or(0), 0, "{:?}", strong);
        let weak_default = errors(&mut host, 800, Style::Default);
        assert!(weak_default.get("d1d5").copied().unwrap_or(0) >= 3, "ELO-limited engines err naturally too: {:?}", weak_default);
    }

    fn default_spec() -> EngineSpec {
        serde_json::from_value(serde_json::json!({ "id": "internal", "name": "Internal", "backend": { "type": "internal" }, "moveTimeMs": 40 })).unwrap()
    }
    use crate::core::game::{Game, Outcome};
    use crate::core::standard_rules;

    fn spec(id: &str, backend: Backend) -> EngineSpec {
        serde_json::from_value(serde_json::json!({ "id": id, "name": id, "backend": backend, "moveTimeMs": 100 })).unwrap()
    }

    fn input(g: &Game) -> SearchInput {
        SearchInput { rules: g.rules.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: g.moves.iter().map(|m| m.uci.clone()).collect() }
    }

    #[test]
    fn adaptive_engines_ease_off_when_winning_and_push_when_losing() {
        assert_eq!(adapt_elo(1500, 0), 1500);
        assert_eq!(adapt_elo(1500, 500), 1440);
        assert_eq!(adapt_elo(1500, -500), 1580);
        assert_eq!(adapt_elo(420, 900), 400);
        assert_eq!(adapt_elo(2590, -900), 2600);
        // A long one-sided game walks the level down steadily.
        let mut e = 2000;
        for _ in 0..10 {
            e = adapt_elo(e, 400);
        }
        assert_eq!(e, 1400);
    }

    #[test]
    fn internal_vs_internal_runs_to_a_result() {
        let mut host = EngineHost::default();
        let mut g = Game::new(Arc::new(standard_rules()));
        let a = EngineSpec { depth: Some(3), ..spec("a", Backend::Internal) };
        let b = EngineSpec { style: Style::Unpredictable, chaos: 0.7, depth: Some(2), ..spec("b", Backend::Internal) };
        for ply in 0..400 {
            if g.outcome() != Outcome::Ongoing {
                break;
            }
            let s = if ply % 2 == 0 { &a } else { &b };
            let d = host.think(s, &input(&g), false, None).unwrap();
            g.play_uci(&d.uci).unwrap();
        }
        if g.outcome() == Outcome::Ongoing {
            g.adjudicate_draw("move limit");
        }
        assert_ne!(g.outcome(), Outcome::Ongoing);
    }

    #[test]
    fn uci_engine_refuses_variants() {
        let (mut pieces, mut board) = crate::core::standard_pack();
        board.id = "tiny".into();
        board.fifty_move_rule = false;
        pieces[0].value = 101; // still standard ids => still standard
        let r = Arc::new(Rules::compile(&board, &pieces).unwrap());
        assert!(r.standard);
        board.width = 9;
        for row in board.layout.iter_mut() {
            row.push_str(" .");
        }
        let v = Arc::new(Rules::compile(&board, &pieces).unwrap());
        assert!(!v.standard);
        let g = Game::new(v);
        let err = EngineHost::default().think(&spec("x", Backend::Uci { path: "nope.exe".into() }), &input(&g), false, None).unwrap_err();
        assert_eq!(err, VARIANT_NOTICE);
    }

    /// Needs a real engine: `STOCKFISH=path cargo test --release stockfish -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn stockfish_vs_internal() {
        let path = std::env::var("STOCKFISH").expect("set STOCKFISH to the engine path");
        let mut host = EngineHost::default();
        let mut g = Game::new(Arc::new(standard_rules()));
        let sf = EngineSpec { elo: Some(1400), ..spec("sf", Backend::Uci { path }) };
        let me = spec("me", Backend::Internal);
        for ply in 0..300 {
            if g.outcome() != Outcome::Ongoing {
                break;
            }
            let d = host.think(if ply % 2 == 0 { &sf } else { &me }, &input(&g), false, None).unwrap();
            g.play_uci(&d.uci).unwrap();
        }
        println!("{}", g.pgn(&[("White", "Stockfish 1400".into()), ("Black", "ChessForge Internal".into())]));
        let a = host.think(&EngineSpec { move_time_ms: 300, ..sf.clone() }, &input(&Game::new(g.rules.clone())), true, None).unwrap();
        println!("analysis: {} ranked moves, best {} {}", a.ranked.len(), a.uci, a.score);
        assert_eq!(a.ranked.len(), 20);
    }
}
