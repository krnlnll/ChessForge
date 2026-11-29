use super::*;
use crate::core::notation::from_fen;
use crate::core::standard_rules;
use crate::engines::styles::{choose, Candidate, Policy, Rng, Style};

fn eng() -> InternalEngine {
    InternalEngine::new(Arc::new(standard_rules()))
}

fn best(e: &mut InternalEngine, fen: &str, depth: u32) -> String {
    let r = e.rules().clone();
    let p = from_fen(&r, fen).unwrap();
    let res = e.search(&p, &[p.hash], Limits { max_depth: depth, max_nodes: u64::MAX, move_time_ms: 60_000 }, false, None);
    r.uci(res.moves[0].mv)
}

#[test]
fn finds_mate_in_one() {
    let mut e = eng();
    // Back-rank mate.
    assert_eq!(best(&mut e, "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", 3), "a1a8");
    // Scholar's mate pattern.
    assert_eq!(best(&mut e, "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5Q2/PPPP1PPP/RNB1K1NR w KQkq - 0 1", 3), "f3f7");
}

#[test]
fn takes_free_queen_and_does_not_hang_its_own() {
    let mut e = eng();
    // Black queen on d4 en prise to the e3 pawn.
    assert_eq!(best(&mut e, "4k3/8/8/8/3q4/4P3/8/4K3 w - - 0 1", 4), "e3d4");
    // White queen attacked by a pawn: must move it (not leave it hanging).
    let r = e.rules().clone();
    let p = from_fen(&r, "4k3/8/8/2p5/3Q4/8/8/4K3 w - - 0 1").unwrap();
    let res = e.search(&p, &[p.hash], Limits { max_depth: 4, max_nodes: u64::MAX, move_time_ms: 60_000 }, false, None);
    let mv = res.moves[0].mv;
    assert_eq!(r.sq_name(mv.from as usize), "d4", "queen should move");
    let mut np = p;
    r.apply(&mut np, mv, None);
    assert!(!r.attacked_by(&np, mv.to as usize, 1) || mv.is_capture(), "queen must land safely");
}

#[test]
fn depth_limit_respected_and_score_all_ranks_every_move() {
    let mut e = eng();
    let r = e.rules().clone();
    let res = e.search(&r.start, &[r.start.hash], Limits { max_depth: 3, max_nodes: u64::MAX, move_time_ms: 60_000 }, true, None);
    assert_eq!(res.depth, 3);
    assert_eq!(res.moves.len(), 20);
    assert!(res.moves.windows(2).all(|w| w[0].score >= w[1].score));
}

#[test]
fn node_and_stop_limits_return_a_move() {
    let mut e = eng();
    let r = e.rules().clone();
    let res = e.search(&r.start, &[], Limits { max_depth: 30, max_nodes: 5_000, move_time_ms: 60_000 }, false, None);
    assert!(!res.moves.is_empty());
    let stop = Arc::new(AtomicBool::new(true));
    let res = e.search(&r.start, &[], Limits { max_depth: 30, max_nodes: u64::MAX, move_time_ms: 60_000 }, false, Some(stop));
    assert!(!res.moves.is_empty(), "pre-stopped search still yields depth-1 move");
}

#[test]
fn styles_unpredictable_zero_chaos_is_default_and_endgame_is_bad() {
    let mut e = eng();
    let r = e.rules().clone();
    let p = from_fen(&r, "4k3/8/8/8/3q4/4P3/8/4K3 w - - 0 1").unwrap();
    let res = e.search(&p, &[], Limits { max_depth: 3, max_nodes: u64::MAX, move_time_ms: 60_000 }, true, None);
    let cands: Vec<Candidate> = res.moves.iter().map(|s| Candidate { score: s.score, capture: s.mv.is_capture(), check: false, greedy: 0 }).collect();
    let mut rng = Rng::new(42);
    for _ in 0..50 {
        let p0 = Policy { style: Style::Unpredictable, chaos: 0.0, blunder_rate: 0.0, temperature: 0.0 };
        assert_eq!(choose(&p0, &cands, &mut rng), 0);
        let pe = Policy { style: Style::Endgame, chaos: 0.0, blunder_rate: 0.0, temperature: 0.0 };
        let i = choose(&pe, &cands, &mut rng);
        assert!(i >= cands.len() - 3, "endgame picks one of the worst moves");
        assert!(cands[i].score < cands[0].score - 300, "and it is clearly bad");
    }
    // High chaos actually varies.
    let ph = Policy { style: Style::Unpredictable, chaos: 1.0, blunder_rate: 0.0, temperature: 0.0 };
    let picks: std::collections::HashSet<usize> = (0..100).map(|_| choose(&ph, &cands, &mut rng)).collect();
    assert!(picks.len() > 3);
}

#[test]
fn aggressive_eval_differs_from_default() {
    let mut e = eng();
    let r = e.rules().clone();
    let p = from_fen(&r, "r1bq1rk1/ppp2ppp/2n2n2/3pp3/2B1P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 0 1").unwrap();
    let d = e.static_eval(&p);
    e.params = crate::engines::styles::eval_params(Style::Aggressive);
    let a = e.static_eval(&p);
    assert_ne!(d, a);
}

/// Speed report: `cargo test --release nps -- --nocapture --ignored`
#[test]
#[ignore]
fn nps() {
    let mut e = eng();
    let r = e.rules().clone();
    let res = e.search(&r.start, &[], Limits { max_depth: 7, max_nodes: u64::MAX, move_time_ms: 600_000 }, false, None);
    let nps = res.nodes * 1000 / res.millis.max(1);
    println!("depth {} nodes {} in {} ms => {} nodes/sec, best {}", res.depth, res.nodes, res.millis, nps, r.uci(res.moves[0].mv));
    let t = std::time::Instant::now();
    let n = r.perft(&r.start, 5);
    println!("perft(5) = {} in {} ms", n, t.elapsed().as_millis());
}
