use super::game::{Game, Outcome};
use super::notation::{from_fen, to_fen};
use super::standard_rules;
use std::sync::Arc;

const KIWIPETE: &str = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1";

#[test]
fn perft_start_depth_4() {
    let r = standard_rules();
    let expect = [20u64, 400, 8902, 197281];
    for (d, &n) in expect.iter().enumerate() {
        assert_eq!(r.perft(&r.start, d as u32 + 1), n, "depth {}", d + 1);
    }
}

#[test]
fn perft_tricky_positions() {
    let r = standard_rules();
    let cases: [(&str, &[u64]); 4] = [
        (KIWIPETE, &[48, 2039, 97862]),
        ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", &[14, 191, 2812, 43238]),
        ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", &[6, 264, 9467]),
        ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", &[44, 1486, 62379]),
    ];
    for (fen, counts) in cases {
        let p = from_fen(&r, fen).unwrap();
        for (d, &n) in counts.iter().enumerate() {
            assert_eq!(r.perft(&p, d as u32 + 1), n, "{} depth {}", fen, d + 1);
        }
    }
}

#[test]
fn fen_round_trip_and_hash_matches() {
    let r = standard_rules();
    let start = to_fen(&r, &r.start).unwrap();
    assert_eq!(start, "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    let p = from_fen(&r, &start).unwrap();
    assert_eq!(p.hash, r.start.hash);
    let k = from_fen(&r, KIWIPETE).unwrap();
    assert_eq!(to_fen(&r, &k).unwrap(), KIWIPETE);
}

#[test]
fn incremental_hash_equals_fresh_hash() {
    let r = Arc::new(standard_rules());
    let mut g = Game::new(r.clone());
    for m in ["e2e4", "d7d5", "e4d5", "g8f6", "f1b5", "c7c6", "d5c6", "d8d2", "b1d2", "e7e5", "c6b7", "e8e7", "b7a8q"] {
        g.play_uci(m).unwrap();
        let fen = to_fen(&r, g.current()).unwrap();
        assert_eq!(from_fen(&r, &fen).unwrap().hash, g.current().hash, "after {}", m);
    }
}

#[test]
fn san_and_results() {
    let r = Arc::new(standard_rules());
    let mut g = Game::new(r.clone());
    for m in ["f2f3", "e7e5", "g2g4", "d8h4"] {
        g.play_uci(m).unwrap();
    }
    let sans: Vec<&str> = g.moves.iter().map(|m| m.san.as_str()).collect();
    assert_eq!(sans, ["f3", "e5", "g4", "Qh4#"]);
    assert_eq!(g.outcome(), Outcome::Win { team: 1, reason: "checkmate".into() });
    assert!(g.legal().is_empty());

    let stale = from_fen(&r, "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
    let g2 = Game::from_position(r.clone(), stale);
    assert_eq!(g2.outcome(), Outcome::Draw { reason: "stalemate".into() });

    let mut g3 = Game::new(r.clone());
    for _ in 0..2 {
        for m in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            g3.play_uci(m).unwrap();
        }
    }
    assert_eq!(g3.outcome(), Outcome::Draw { reason: "threefold repetition".into() });
}

#[test]
fn castling_and_en_passant_san() {
    let r = Arc::new(standard_rules());
    let p = from_fen(&r, "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
    let mut g = Game::from_position(r.clone(), p);
    g.play_uci("e1g1").unwrap();
    g.play_uci("e8c8").unwrap();
    assert_eq!(g.moves[0].san, "O-O");
    assert_eq!(g.moves[1].san, "O-O-O");
    assert_eq!(g.moves[0].relocations.len(), 2, "king + rook animate");

    let p = from_fen(&r, "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").unwrap();
    let mut g = Game::from_position(r, p);
    g.play_uci("e5d6").unwrap();
    assert_eq!(g.moves[0].san, "exd6");
    assert!(g.current().cells.iter().filter(|c| !c.is_empty()).count() == 3);
}

#[test]
fn navigation_truncates_future() {
    let r = Arc::new(standard_rules());
    let mut g = Game::new(r);
    for m in ["e2e4", "e7e5", "g1f3"] {
        g.play_uci(m).unwrap();
    }
    g.goto(1);
    g.play_uci("d7d5").unwrap();
    assert_eq!(g.moves.len(), 2);
    assert_eq!(g.moves[1].san, "d5");
}
