//! ForgeMAX: the app's strongest engine, for standard chess only. Bitboards, magic
//! slider tables and copy-make make it several times faster than the generic engine
//! (which still plays every variant, custom board and fantasy piece).
pub mod bitboard;
pub mod board;
pub mod eval;
pub mod nnue;
pub mod search;
pub mod syzygy;
pub mod train;
pub mod tt;
pub mod uci;

pub use board::{Board, Move};
pub use search::{ForgeMax, Iteration, Limits, Report};

/// Positions for `bench`: openings, middlegames and endgames (FEN).
pub const BENCH: [&str; 12] = [
    board::START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r1bqkb1r/pppp1ppp/2n2n2/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
    "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP3PPP/R2QKB1R w KQ - 0 8",
    "2rq1rk1/pp1bppbp/3p1np1/4n3/3NP3/1BN1BP2/PPPQ2PP/2KR3R w - - 5 12",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "8/8/1p1k4/p2p4/P2P1K2/1P6/8/8 w - - 0 1",
    "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1",
    "r2q1rk1/ppp2ppp/2n1bn2/2bpp3/4P3/2PP1NP1/PP1N1PBP/R1BQ1RK1 w - - 0 8",
    "3r1rk1/p4ppp/1q2p3/2p1P3/2P5/1PQ3P1/P4P1P/3RR1K1 b - - 0 21",
];

#[cfg(test)]
mod tests {
    use super::board::*;
    use super::search::*;

    #[test]
    fn perft_matches_known_counts() {
        // Standard perft results for these well-known test positions.
        let cases: [(&str, u32, u64); 6] = [
            (START_FEN, 4, 197_281),
            ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 3, 97_862),
            ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 5, 674_624),
            ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", 4, 422_333),
            ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", 3, 62_379),
            ("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", 3, 89_890),
        ];
        for (fen, d, n) in cases {
            let b = Board::from_fen(fen).unwrap();
            assert_eq!(b.perft(d), n, "{}", fen);
            assert_eq!(Board::from_fen(&b.fen()).unwrap().key, b.key);
        }
    }

    #[test]
    fn incremental_hash_matches_a_fresh_one() {
        let mut b = Board::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        for _ in 0..40 {
            let moves = b.legal_moves();
            if moves.is_empty() {
                break;
            }
            let m = moves[(b.key % moves.len() as u64) as usize];
            b = b.play(m);
            let fresh = Board::from_fen(&b.fen()).unwrap();
            assert_eq!(fresh.key, b.key, "{}", b.fen());
            assert_eq!(fresh.pawn_key, b.pawn_key);
            assert_eq!(fresh.checkers, b.checkers);
        }
    }

    #[test]
    fn see_values_exchanges() {
        // Rook takes a pawn defended by a pawn: loses material.
        let b = Board::from_fen("4k3/8/2p5/3p4/8/8/8/3RK3 w - - 0 1").unwrap();
        let m = b.parse_uci("d1d5").unwrap();
        assert!(!b.see_ge(m, 0));
        assert!(b.see_ge(m, -500));
        // An undefended pawn is a clean win.
        let b = Board::from_fen("4k3/8/8/3p4/8/8/8/3RK3 w - - 0 1").unwrap();
        assert!(b.see_ge(b.parse_uci("d1d5").unwrap(), 100));
    }

    #[test]
    fn finds_mates_and_avoids_blunders() {
        let mut e = ForgeMax::new(16, 1);
        // Mate in one (back rank).
        let b = Board::from_fen("6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1").unwrap();
        let r = e.go(&b, &[], Limits::depth(6), &mut |_| {});
        assert_eq!(r.best.uci(), "d1d8");
        assert!(r.score >= MATE_BOUND);
        // King and rook: the corner mate.
        let b = Board::from_fen("k7/8/1K6/8/8/8/8/7R w - - 0 1").unwrap();
        let r = e.go(&b, &[], Limits::depth(6), &mut |_| {});
        assert_eq!(r.best.uci(), "h1h8");
        // Stalemate is a draw; a lone king against a queen is not.
        let b = Board::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert!(b.legal_moves().is_empty() && !b.in_check());
    }

    #[test]
    fn threads_agree_on_an_obvious_move() {
        let mut e = ForgeMax::new(16, 3);
        // Free queen.
        let b = Board::from_fen("4k3/8/8/3q4/8/8/8/3QK3 w - - 0 1").unwrap();
        let r = e.go(&b, &[], Limits::depth(8), &mut |_| {});
        assert_eq!(r.best.uci(), "d1d5");
        assert!(r.nodes > 0);
    }
}
