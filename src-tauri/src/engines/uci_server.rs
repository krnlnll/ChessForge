//! The internal engine as a UCI engine: the `chessforge-engine` program, so other chess
//! programs (GUIs, match runners) can use it. Standard chess only. Build it with
//! `cargo build --release --bin chessforge-engine --features engine-bin`.
use crate::core::game::Game;
use crate::core::notation::from_fen;
use crate::core::rules::Rules;
use crate::engines::internal::{InternalEngine, Limits, SearchFeatures, MATE};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

type Out = Arc<Mutex<Box<dyn Write + Send>>>;

fn say(out: &Out, line: &str) {
    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
    let _ = writeln!(o, "{}", line);
    let _ = o.flush();
}

/// A score as UCI prints it: centipawns, or mate in moves (negative: being mated).
pub fn score_text(s: i32) -> String {
    if s.abs() >= MATE - 200 {
        let plies = MATE - s.abs();
        let moves = (plies + 1) / 2;
        format!("mate {}", if s > 0 { moves } else { -moves })
    } else {
        format!("cp {}", s)
    }
}

/// Time for one move from the `go` arguments (milliseconds), with a safety margin.
pub fn budget(args: &[&str], white: bool) -> (u64, Option<u32>, Option<u64>, bool) {
    let val = |k: &str| args.iter().position(|a| *a == k).and_then(|i| args.get(i + 1)).and_then(|v| v.parse::<i64>().ok());
    let depth = val("depth").map(|d| d.clamp(1, 64) as u32);
    let nodes = val("nodes").map(|n| n.max(1) as u64);
    let infinite = args.contains(&"infinite") || args.contains(&"ponder");
    if let Some(mt) = val("movetime") {
        return ((mt - 20).max(1) as u64, depth, nodes, infinite);
    }
    let (time, inc) = if white { (val("wtime"), val("winc")) } else { (val("btime"), val("binc")) };
    let ms = match time {
        Some(t) => {
            let t = t.max(1);
            let togo = val("movestogo").unwrap_or(30).clamp(1, 60);
            let inc = inc.unwrap_or(0).max(0);
            // A share of what is left plus most of the increment, never more than a third.
            ((t / togo + inc * 3 / 4).min(t / 3) - 30).max(5) as u64
        }
        None if depth.is_some() || nodes.is_some() || infinite => u64::MAX / 4,
        None => 1000,
    };
    (ms, depth, nodes, infinite)
}

struct State {
    rules: Arc<Rules>,
    engine: Option<InternalEngine>,
    game: Game,
    features: SearchFeatures,
    stop: Arc<AtomicBool>,
    job: Option<JoinHandle<InternalEngine>>,
    /// The running search only ends on `stop`.
    infinite: bool,
}

impl State {
    fn finish(&mut self) {
        if let Some(j) = self.job.take() {
            if let Ok(e) = j.join() {
                self.engine = Some(e);
            }
        }
    }
}

/// Read UCI commands until `quit` or the end of input.
pub fn run(input: impl BufRead, out: Out) {
    let rules = Arc::new(crate::core::standard_rules());
    let features = SearchFeatures { threads: 1, hash_mb: 64, ..SearchFeatures::default() };
    let mut st = State { engine: Some(InternalEngine::with_features(rules.clone(), features)), game: Game::new(rules.clone()), rules, features, stop: Arc::new(AtomicBool::new(false)), job: None, infinite: false };
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(16);
    for line in input.lines() {
        let Ok(line) = line else { break };
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.first().copied() {
            Some("uci") => {
                say(&out, &format!("id name ChessForge {}", env!("CARGO_PKG_VERSION")));
                say(&out, "id author the ChessForge contributors");
                say(&out, "option name Hash type spin default 64 min 1 max 512");
                say(&out, &format!("option name Threads type spin default 1 min 1 max {}", cores));
                say(&out, "uciok");
            }
            Some("isready") => say(&out, "readyok"),
            Some("setoption") => {
                st.finish();
                let name_at = words.iter().position(|w| *w == "name");
                let value_at = words.iter().position(|w| *w == "value");
                if let (Some(n), Some(v)) = (name_at, value_at) {
                    let name = words[n + 1..v].join(" ").to_lowercase();
                    let value: u32 = words.get(v + 1).and_then(|x| x.parse().ok()).unwrap_or(0);
                    match name.as_str() {
                        "hash" => st.features.hash_mb = value.clamp(1, 512) as u16,
                        "threads" => st.features.threads = value.clamp(1, cores as u32) as u8,
                        _ => {}
                    }
                    if let Some(e) = st.engine.as_mut() {
                        e.configure(st.features);
                    }
                }
            }
            Some("ucinewgame") => {
                st.finish();
                if let Some(e) = st.engine.as_mut() {
                    e.clear();
                }
                st.game = Game::new(st.rules.clone());
            }
            Some("position") => {
                st.finish();
                let moves_at = words.iter().position(|w| *w == "moves");
                let head = &words[1..moves_at.unwrap_or(words.len())];
                let mut g = Game::new(st.rules.clone());
                if head.first() == Some(&"fen") {
                    let fen = head[1..].join(" ");
                    match from_fen(&st.rules, &fen) {
                        Ok(p) => g = Game::from_position(st.rules.clone(), p),
                        Err(e) => {
                            say(&out, &format!("info string bad FEN: {}", e));
                            continue;
                        }
                    }
                }
                if let Some(m) = moves_at {
                    for u in &words[m + 1..] {
                        if g.play_uci(u).is_err() {
                            say(&out, &format!("info string illegal move {}", u));
                            break;
                        }
                    }
                }
                st.game = g;
            }
            Some("bench") => {
                // The usual engine signature: nodes for a fixed-depth search of the bench
                // positions, one thread. Any change to the search changes this number.
                st.finish();
                let depth = words.get(1).and_then(|d| d.parse().ok()).unwrap_or(8u32).clamp(1, 20);
                let r = crate::lab::bench_one(SearchFeatures { threads: 1, ..SearchFeatures::default() }, depth, u64::MAX / 4);
                say(&out, &format!("{} nodes {} nps", r.nodes, r.nps));
            }
            Some("go") if words.get(1) == Some(&"perft") => {
                // Move-generator check: leaf count per root move, then the total.
                st.finish();
                let depth = words.get(2).and_then(|d| d.parse().ok()).unwrap_or(1u32).clamp(1, 8);
                let pos = *st.game.current();
                let mut total = 0;
                for m in st.rules.legal_moves(&pos) {
                    let mut np = pos;
                    st.rules.apply(&mut np, m, None);
                    let n = st.rules.perft(&np, depth - 1);
                    total += n;
                    say(&out, &format!("{}: {}", st.rules.uci(m), n));
                }
                say(&out, &format!("\nNodes searched: {}", total));
            }
            Some("go") => {
                st.finish();
                let pos = *st.game.current();
                let (ms, depth, nodes, infinite) = budget(&words[1..], pos.side == 0);
                st.infinite = infinite;
                let hist = st.game.history_hashes();
                let Some(mut e) = st.engine.take() else { continue };
                st.stop = Arc::new(AtomicBool::new(false));
                let stop = st.stop.clone();
                let out2 = out.clone();
                let rules = st.rules.clone();
                st.job = Some(std::thread::spawn(move || {
                    if let Some((m, _, _)) = crate::engines::tablebase::best_move(&rules, &pos) {
                        say(&out2, "info string endgame tablebase");
                        say(&out2, &format!("bestmove {}", rules.uci(m)));
                        return e;
                    }
                    let limits = Limits { max_depth: depth.unwrap_or(64), max_nodes: nodes.unwrap_or(u64::MAX), move_time_ms: ms };
                    let res = e.search(&pos, &hist, limits, false, Some(stop));
                    for it in &res.iters {
                        let s = it.top.first().map_or(0, |t| t.1);
                        let pv: Vec<String> = it.pv.iter().map(|m| rules.uci(*m)).collect();
                        let nps = it.nodes * 1000 / it.millis.max(1);
                        say(&out2, &format!("info depth {} score {} nodes {} nps {} time {} pv {}", it.depth, score_text(s), it.nodes, nps, it.millis, pv.join(" ")));
                    }
                    match res.moves.first() {
                        Some(b) => {
                            let ponder = b.pv.get(1).map(|m| format!(" ponder {}", rules.uci(*m))).unwrap_or_default();
                            say(&out2, &format!("bestmove {}{}", rules.uci(b.mv), ponder));
                        }
                        None => say(&out2, "bestmove 0000"),
                    }
                    e
                }));
            }
            Some("stop") | Some("ponderhit") => {
                st.stop.store(true, Ordering::Relaxed);
                st.finish();
            }
            Some("quit") => {
                st.stop.store(true, Ordering::Relaxed);
                st.finish();
                return;
            }
            _ => {}
        }
    }
    // End of input: a bounded search finishes and prints its move; an infinite one is stopped.
    if st.infinite {
        st.stop.store(true, Ordering::Relaxed);
    }
    st.finish();
}

/// The `chessforge-engine` program: UCI on standard input and output.
pub fn run_stdio() {
    let out: Out = Arc::new(Mutex::new(Box::new(std::io::stdout())));
    run(std::io::stdin().lock(), out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn talk(script: &str) -> String {
        let buf = Buf::default();
        let out: Out = Arc::new(Mutex::new(Box::new(buf.clone())));
        run(std::io::Cursor::new(script.to_string()), out);
        let b = buf.0.lock().unwrap().clone();
        String::from_utf8(b).unwrap()
    }

    #[test]
    fn speaks_uci() {
        let o = talk("uci\nisready\nsetoption name Hash value 8\nucinewgame\nposition startpos moves e2e4 e7e5\ngo depth 4\n");
        assert!(o.contains("uciok") && o.contains("readyok"), "{o}");
        assert!(o.contains("info depth 4 score cp"), "{o}");
        let best = o.lines().find_map(|l| l.strip_prefix("bestmove ")).unwrap();
        let g = {
            let mut g = Game::new(Arc::new(crate::core::standard_rules()));
            g.play_uci("e2e4").unwrap();
            g.play_uci("e7e5").unwrap();
            g
        };
        let mv = best.split(' ').next().unwrap();
        assert!(g.clone().play_uci(mv).is_ok(), "bestmove {mv} is legal");
        // A mate in one from a FEN, with the score given as a mate.
        let o = talk("position fen 6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1\ngo depth 3\n");
        assert!(o.contains("bestmove a1a8") && o.contains("score mate 1"), "{o}");
        // A stop ends an infinite search with a move.
        let o = talk("position startpos\ngo infinite\nstop\nquit\n");
        assert!(o.contains("bestmove "), "{o}");
        // The input closing ends an infinite search too.
        assert!(talk("go infinite\n").contains("bestmove "));
    }

    #[test]
    fn perft_divide_and_bench() {
        let o = talk("position startpos\ngo perft 3\n");
        assert!(o.contains("e2e4: 600") && o.contains("Nodes searched: 8902"), "{o}");
        // Depth 5 reaches the smart-time code with an unbounded time (it once overflowed).
        let o = talk("bench 5\nbench 5\n");
        let sigs: Vec<&str> = o.lines().filter(|l| l.ends_with(" nps")).map(|l| l.split(' ').next().unwrap()).collect();
        assert_eq!(sigs.len(), 2);
        assert_eq!(sigs[0], sigs[1], "the bench signature repeats");
    }

    #[test]
    fn time_budget() {
        assert_eq!(budget(&["movetime", "500"], true).0, 480);
        let (ms, ..) = budget(&["wtime", "60000", "btime", "1000", "winc", "1000"], true);
        assert!((1500..=3000).contains(&ms), "{ms}");
        let (ms, ..) = budget(&["wtime", "60000", "btime", "1000"], false);
        assert!(ms <= 333, "a third of what is left at most: {ms}");
        assert_eq!(score_text(MATE - 3), "mate 2");
        assert_eq!(score_text(-(MATE - 2)), "mate -1");
    }
}
