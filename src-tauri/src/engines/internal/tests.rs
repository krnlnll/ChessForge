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

fn mv(e: &InternalEngine, p: &Position, uci: &str) -> Move {
    e.rules().parse_uci(p, uci).unwrap()
}

/// Static exchange evaluation counts both sides' cheapest recaptures, x-rays included.
#[test]
fn see_values_exchanges() {
    let e = eng();
    let r = e.rules().clone();
    let cases = [
        ("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", "e4d5", 100),
        ("4k3/2n5/8/3p4/8/8/8/3QK3 w - - 0 1", "d1d5", -800),
        ("4k3/2n5/8/3p4/8/8/3R4/3QK3 w - - 0 1", "d2d5", -80),
        // The queen behind the rook joins the exchange (x-ray): knight 320, rook 500.
        ("3rk3/8/8/3n4/8/8/3R4/3QK3 w - - 0 1", "d2d5", 320),
        ("4k3/8/8/3n4/8/8/8/3RK3 w - - 0 1", "d1d5", 320),
        // A quiet move onto a square a pawn guards loses the piece.
        ("4k3/8/4p3/8/8/8/8/3QK3 w - - 0 1", "d1d5", -900),
        // The king takes an undefended pawn safely.
        ("4k3/8/8/8/8/8/3p4/4K3 w - - 0 1", "e1d2", 100),
    ];
    for (fen, m, want) in cases {
        let p = from_fen(&r, fen).unwrap();
        assert_eq!(e.see(&p, mv(&e, &p, m)), want, "{fen} {m}");
    }
}

/// Mirror a FEN: ranks flipped, colours swapped, the other side to move.
fn mirror(fen: &str) -> String {
    let f: Vec<&str> = fen.split(' ').collect();
    let board: Vec<String> = f[0].split('/').rev().map(|row| row.chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect()).collect();
    let side = if f[1] == "w" { "b" } else { "w" };
    let castle: String = if f[2] == "-" { "-".into() } else {
        let mut c: Vec<char> = f[2].chars().map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() }).collect();
        c.sort_by_key(|c| (c.is_ascii_lowercase(), *c != 'K' && *c != 'k'));
        c.into_iter().collect()
    };
    let ep = if f[3] == "-" { "-".into() } else { format!("{}{}", &f[3][..1], if &f[3][1..] == "3" { "6" } else { "3" }) };
    format!("{} {} {} {} {} {}", board.join("/"), side, castle, ep, f[4], f[5])
}

/// The evaluation sees a position and its colour-mirrored twin the same way.
#[test]
fn evaluation_is_colour_symmetric() {
    let e = eng();
    let r = e.rules().clone();
    for fen in [
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "2r3k1/5ppp/p2q4/1p1n4/3P4/P1N2Q2/1P3PPP/2R3K1 w - - 0 25",
        "8/5pk1/6p1/3P4/2K5/8/5PPP/8 w - - 0 40",
        "8/8/4k3/8/8/2BN4/8/4K3 w - - 0 1",
        "4k3/8/8/3b4/8/8/4B3/4K3 b - - 0 1",
        "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP3PPP/R2QKB1R w KQ - 0 8",
    ] {
        let a = from_fen(&r, fen).unwrap();
        let m = mirror(fen);
        let b = from_fen(&r, &m).unwrap_or_else(|e| panic!("{m}: {e}"));
        assert_eq!(e.static_eval(&a), e.static_eval(&b), "{fen} vs {m}");
    }
}

/// Endgame knowledge: a bare king is driven to the edge, bishop and knight aim for
/// the right corner, a lone minor piece cannot win.
#[test]
fn endgame_scaling_and_mop_up() {
    let e = eng();
    let r = e.rules().clone();
    let ev = |fen: &str| e.static_eval(&from_fen(&r, fen).unwrap());
    assert!(ev("8/8/8/3k4/8/8/8/R3K3 w - - 0 1") < ev("k7/8/8/8/8/8/8/R3K3 w - - 0 1"), "the bare king on the edge is worse for it");
    // Dark-squared bishop: a1/h8 are the mating corners.
    assert!(ev("7k/8/8/8/8/8/8/2B1KN2 w - - 0 1") > ev("k7/8/8/8/8/8/8/2B1KN2 w - - 0 1"));
    assert!(ev("4k3/8/8/8/8/8/8/2B1K3 w - - 0 1").abs() < 120, "a lone bishop cannot win");
    assert!(ev("4k3/8/8/8/8/8/8/R3K1b1 w - - 0 1") < 200, "rook against bishop is close to a draw");
}

/// The search is deterministic on one thread: the same nodes every run (the bench
/// signature the Lab shows changes only when the search really changes).
#[test]
fn single_thread_search_is_deterministic() {
    let run = || {
        let mut e = eng();
        let r = e.rules().clone();
        let p = from_fen(&r, "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP3PPP/R2QKB1R w KQ - 0 8").unwrap();
        let res = e.search(&p, &[p.hash], Limits { max_depth: 6, max_nodes: u64::MAX, move_time_ms: 600_000 }, false, None);
        (res.nodes, r.uci(res.moves[0].mv))
    };
    assert_eq!(run(), run());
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

/// The brain map only watches: the same search (same nodes, same move) with it on,
/// a capped tree, a best line that starts with the chosen move, and a final snapshot.
#[test]
fn brain_map_records_without_changing_or_slowing_the_search() {
    use std::sync::Mutex;
    let fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3";
    let limits = Limits { max_depth: 6, max_nodes: u64::MAX, move_time_ms: 60_000 };
    let run = |traced: bool| {
        let mut e = eng();
        let r = e.rules().clone();
        let p = from_fen(&r, fen).unwrap();
        let snaps: Arc<Mutex<Vec<brain::BrainSnapshot>>> = Arc::default();
        if traced {
            let s2 = snaps.clone();
            e.brain = Some(brain::Tracer::new(r.clone(), p, Arc::new(move |s| s2.lock().unwrap().push(s)), "test".into(), 120));
        }
        let t0 = Instant::now();
        let res = e.search(&p, &[p.hash], limits, false, None);
        let ms = t0.elapsed().as_millis();
        let best = crate::core::notation::san(&r, &p, res.moves[0].mv, &r.legal_moves(&p));
        let got = snaps.lock().unwrap().clone();
        (res.nodes, best, ms, got)
    };
    let (n0, b0, ms0, _) = run(false);
    let (n1, b1, ms1, snaps) = run(true);
    assert_eq!((n0, &b0), (n1, &b1), "tracing must not change the search");
    eprintln!("brain map: {n0} nodes, {ms0} ms plain vs {ms1} ms traced");
    assert!(ms1 <= ms0 * 3 / 2 + 80, "tracing slowed the search: {ms0} -> {ms1} ms");
    let last = snaps.last().expect("a final snapshot");
    assert!(last.done && last.source == "tree" && last.depth == 6);
    assert!(last.nodes.len() <= 120 && last.capped, "{} nodes", last.nodes.len());
    assert!(last.nodes.iter().all(|n| n.ply as usize <= brain::TRACE_PLY));
    let pv: Vec<&str> = last.nodes.iter().filter(|n| n.pv && n.ply > 0).map(|n| n.san.as_str()).collect();
    assert_eq!(pv.first().copied(), Some(b1.as_str()), "the highlighted line starts with the chosen move: {pv:?}");
    assert!(pv.len() >= 2);
}

/// Every Lab switch keeps the engine sound: each one alone still finds a mate in
/// one and a free queen, and a 2-thread search returns a legal move.
#[test]
fn every_lab_switch_keeps_tactics() {
    let r = Arc::new(standard_rules());
    let base = SearchFeatures::classic();
    let mut variants = vec![base, SearchFeatures::default(), SearchFeatures { threads: 2, ..SearchFeatures::default() }];
    for k in 0..8 {
        let mut f = base;
        match k {
            0 => f.pvs = true,
            1 => f.aspiration = true,
            2 => f.lmr = true,
            3 => f.null_move = true,
            4 => f.futility = true,
            5 => f.losing_captures = true,
            6 => f.smart_time = true,
            _ => f.check_extension = false,
        }
        variants.push(f);
    }
    for f in variants {
        let mut e = InternalEngine::with_features(r.clone(), f);
        assert_eq!(best(&mut e, "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1", 3), "d1d8", "{f:?}");
        assert_eq!(best(&mut e, "4k3/8/8/3q4/8/8/3R4/4K3 w - - 0 1", 4), "d2d5", "{f:?}");
    }
}

/// The 3+ player searches (paranoid and best-reply) deepen with time and stay legal.
#[test]
fn multi_player_searches_deepen_and_stay_legal() {
    let c = crate::mods::tests::repo_mods();
    let rules = Arc::new(Rules::compile(c.board("hex3").unwrap(), &c.pieces).unwrap());
    for multi in [MultiAlgo::Paranoid, MultiAlgo::Brs] {
        let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { multi, ..SearchFeatures::default() });
        let res = e.search(&rules.start, &[], Limits { max_depth: 8, max_nodes: u64::MAX, move_time_ms: 600 }, false, None);
        assert!(rules.legal_moves(&rules.start).contains(&res.moves[0].mv));
        assert!(res.depth >= 2, "{multi:?} reached depth {}", res.depth);
    }
}

/// Plays `a` against `b` from 8 openings, both colours, 80 ms a move; points of `a`.
fn duel(a_f: SearchFeatures, b_f: SearchFeatures, ms: u64) -> (f64, u32) {
    use crate::core::game::{Game, Outcome};
    let r = Arc::new(standard_rules());
    let openings = ["e2e4 e7e5", "d2d4 d7d5", "c2c4 e7e5", "e2e4 c7c5", "d2d4 g8f6", "g1f3 d7d5", "e2e4 e7e6", "e2e4 c7c6"];
    let (mut pts_a, mut games) = (0.0, 0);
    for (i, o) in openings.iter().enumerate() {
        for a_white in [true, false] {
            let mut g = Game::new(r.clone());
            for m in o.split(' ') {
                g.play_uci(m).unwrap();
            }
            let mut a = InternalEngine::with_features(r.clone(), a_f);
            let mut b = InternalEngine::with_features(r.clone(), b_f);
            for _ in 0..160 {
                if g.outcome() != Outcome::Ongoing {
                    break;
                }
                let white = g.current().side == 0;
                let e = if white == a_white { &mut a } else { &mut b };
                let res = e.search(g.current(), &g.history_hashes(), Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: ms }, false, None);
                let u = r.uci(res.moves[0].mv);
                g.play_uci(&u).unwrap();
            }
            let pts = match g.outcome() {
                Outcome::Win { team, .. } => if (team == 0) == a_white { 1.0 } else { 0.0 },
                _ => 0.5,
            };
            pts_a += pts;
            games += 1;
            println!("opening {i} as {}: {pts}", if a_white { "white" } else { "black" });
        }
    }
    (pts_a, games)
}

/// Strength check: `cargo test --release lab_vs_classic -- --ignored --nocapture`
#[test]
#[ignore]
fn lab_vs_classic() {
    let (pts, games) = duel(SearchFeatures::default(), SearchFeatures::classic(), 80);
    println!("Lab search scored {pts}/{games} against the classic search");
    assert!(pts * 2.0 >= games as f64, "the new search must not be weaker");
}

/// The Wave 8 prunings against the same search without them:
/// `cargo test --release wave8_prunings_hold -- --ignored --nocapture`
#[test]
#[ignore]
fn wave8_prunings_hold() {
    let old = SearchFeatures { reverse_futility: false, late_move_pruning: false, iir: false, history_malus: false, ..SearchFeatures::default() };
    let (pts, games) = duel(SearchFeatures::default(), old, 80);
    println!("With the new prunings: {pts}/{games}");
    assert!(pts * 2.0 >= games as f64, "the new prunings must not make the engine weaker");
}
