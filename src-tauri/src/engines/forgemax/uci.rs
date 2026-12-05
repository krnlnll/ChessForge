//! ForgeMAX as a UCI program (the `chessforge-engine` binary): for other chess
//! GUIs, match runners and the app's own Lab. Info lines stream while it thinks.
use super::board::*;
use super::search::*;
use super::{ForgeMax, BENCH};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

pub type Out = Arc<Mutex<dyn Write + Send>>;

fn say(out: &Out, s: &str) {
    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
    let _ = writeln!(o, "{}", s);
    let _ = o.flush();
}

pub fn score_text(s: i32) -> String {
    if s >= MATE_BOUND {
        format!("mate {}", (MATE - s + 1) / 2)
    } else if s <= -MATE_BOUND {
        format!("mate -{}", (MATE + s) / 2)
    } else {
        format!("cp {}", s)
    }
}

fn info_line(it: &Iteration, hashfull: u32) -> String {
    let nps = it.nodes * 1000 / it.ms.max(1);
    let pv: Vec<String> = it.pv.iter().map(|m| m.uci()).collect();
    format!("info depth {} seldepth {} score {} nodes {} nps {} hashfull {} time {} pv {}", it.depth, it.seldepth, score_text(it.score), it.nodes, nps, hashfull, it.ms, pv.join(" "))
}

struct State {
    engine: Option<ForgeMax>,
    board: Board,
    history: Vec<u64>,
    /// The running search and its own stop flag (raised by `stop`, never cleared by the search).
    job: Option<(JoinHandle<ForgeMax>, Arc<AtomicBool>)>,
    infinite: bool,
    /// UseNNUE, and a net loaded with EvalFile (None = the built-in one).
    use_net: bool,
    net_file: Option<Arc<super::nnue::Net>>,
}

impl State {
    /// Wait for a running search and take the engine back.
    fn finish(&mut self) {
        if let Some((h, _)) = self.job.take() {
            if let Ok(e) = h.join() {
                self.engine = Some(e);
            }
        }
    }
}

fn position(st: &mut State, args: &[&str]) {
    let moves_at = args.iter().position(|t| *t == "moves");
    let head = &args[..moves_at.unwrap_or(args.len())];
    let board = match head.first() {
        Some(&"startpos") => Some(Board::startpos()),
        Some(&"fen") => Board::from_fen(&head[1..].join(" ")).ok(),
        _ => None,
    };
    let Some(mut b) = board else { return };
    let mut hist = vec![];
    if let Some(i) = moves_at {
        for u in &args[i + 1..] {
            match b.parse_uci(u) {
                Some(m) => {
                    hist.push(b.key);
                    b = b.play(m);
                }
                None => break,
            }
        }
    }
    st.board = b;
    st.history = hist;
}

/// Bench: fixed positions at a fixed depth on one thread; the node count is the
/// search's signature (any change to the search changes it).
pub fn bench(depth: i32) -> (u64, u64) {
    let mut total = 0;
    let start = Instant::now();
    for fen in BENCH {
        let mut e = ForgeMax::new(16, 1);
        let b = Board::from_fen(fen).expect("bench position");
        total += e.go(&b, &[], Limits::depth(depth), &mut |_| {}).nodes;
    }
    (total, total * 1000 / (start.elapsed().as_millis() as u64).max(1))
}

pub fn run(input: impl BufRead, out: Out) {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let mut st = State { engine: Some(ForgeMax::new(64, 1)), board: Board::startpos(), history: vec![], job: None, infinite: false, use_net: true, net_file: None };
    for line in input.lines() {
        let Ok(line) = line else { break };
        let toks: Vec<&str> = line.split_whitespace().collect();
        let Some(&cmd) = toks.first() else { continue };
        match cmd {
            "uci" => {
                say(&out, &format!("id name ForgeMAX {}", env!("CARGO_PKG_VERSION")));
                say(&out, "id author the ChessForge authors");
                say(&out, "option name Hash type spin default 64 min 1 max 1024");
                say(&out, &format!("option name Threads type spin default 1 min 1 max {}", cores));
                say(&out, "option name SyzygyPath type string default <empty>");
                say(&out, &format!("option name UseNNUE type check default {}", super::nnue::embedded().is_some()));
                say(&out, "option name EvalFile type string default <built-in>");
                say(&out, "uciok");
            }
            "isready" => say(&out, "readyok"),
            "setoption" => {
                st.finish();
                let name = toks.iter().skip_while(|t| **t != "name").nth(1).map(|s| s.to_ascii_lowercase());
                // The value may hold spaces (a folder path): everything after "value".
                let text = toks.iter().skip_while(|t| **t != "value").skip(1).copied().collect::<Vec<_>>().join(" ");
                if name.as_deref() == Some("syzygypath") {
                    let path = if text == "<empty>" { "" } else { text.as_str() };
                    match super::syzygy::set_path(path) {
                        Ok(n) if n > 0 => say(&out, &format!("info string endgame tables up to {} pieces", n)),
                        Ok(_) => {}
                        Err(e) => say(&out, &format!("info string {}", e)),
                    }
                    continue;
                }
                if matches!(name.as_deref(), Some("usennue") | Some("evalfile")) {
                    if name.as_deref() == Some("usennue") {
                        st.use_net = text.eq_ignore_ascii_case("true");
                    } else if text.is_empty() || text == "<built-in>" {
                        st.net_file = None;
                    } else {
                        match std::fs::read(&text).map_err(|e| e.to_string()).and_then(|b| super::nnue::Net::from_bytes(&b)) {
                            Ok(n) => st.net_file = Some(Arc::new(n)),
                            Err(e) => say(&out, &format!("info string {}: {}", text, e)),
                        }
                    }
                    let net = if st.use_net { st.net_file.clone().or_else(super::nnue::embedded) } else { None };
                    if st.use_net && net.is_none() {
                        say(&out, "info string no net: the hand-written evaluation plays");
                    }
                    if let Some(e) = st.engine.as_mut() {
                        e.set_net(net);
                    }
                    continue;
                }
                let value = text.parse::<usize>().ok();
                if let (Some(n), Some(v), Some(e)) = (name, value, st.engine.as_mut()) {
                    match n.as_str() {
                        "hash" => e.set_hash(v.clamp(1, 1024)),
                        "threads" => e.set_threads(v.clamp(1, cores)),
                        _ => {}
                    }
                }
            }
            "ucinewgame" => {
                st.finish();
                if let Some(e) = st.engine.as_mut() {
                    e.new_game();
                }
            }
            "position" => {
                st.finish();
                position(&mut st, &toks[1..]);
            }
            "go" => {
                st.finish();
                let num = |k: &str| toks.iter().position(|t| *t == k).and_then(|i| toks.get(i + 1)).and_then(|v| v.parse::<u64>().ok());
                if toks.get(1) == Some(&"perft") {
                    let d = num("perft").unwrap_or(1).clamp(1, 7) as u32;
                    let start = Instant::now();
                    let mut total = 0;
                    for m in st.board.legal_moves() {
                        let n = if d <= 1 { 1 } else { st.board.play(m).perft(d - 1) };
                        total += n;
                        say(&out, &format!("{}: {}", m.uci(), n));
                    }
                    say(&out, &format!("\nNodes searched: {} ({} ms)", total, start.elapsed().as_millis()));
                    continue;
                }
                let us = st.board.stm;
                let (time, inc) = if us == WHITE { (num("wtime"), num("winc")) } else { (num("btime"), num("binc")) };
                let mut limits = match (num("movetime"), time) {
                    (Some(ms), _) => Limits::movetime(ms.saturating_sub(20).max(1)),
                    (None, Some(t)) => Limits::clock(t, inc.unwrap_or(0), num("movestogo")),
                    _ => Limits::infinite(),
                };
                if let Some(d) = num("depth") {
                    limits.depth = (d as i32).clamp(1, MAX_PLY as i32 - 1);
                }
                if let Some(n) = num("nodes") {
                    limits.nodes = n.max(1);
                }
                st.infinite = toks.contains(&"infinite");
                let Some(mut e) = st.engine.take() else { continue };
                let (b, hist, o) = (st.board, st.history.clone(), out.clone());
                let flag = Arc::new(AtomicBool::new(false));
                e.set_stop(Some(flag.clone()));
                let handle = std::thread::spawn(move || {
                    let sh = e.sh.clone();
                    let rep = e.go(&b, &hist, limits, &mut |it| say(&o, &info_line(it, sh.tt.hashfull())));
                    let best = if rep.best.is_null() { "0000".to_string() } else { rep.best.uci() };
                    if rep.ponder.is_null() {
                        say(&o, &format!("bestmove {}", best));
                    } else {
                        say(&o, &format!("bestmove {} ponder {}", best, rep.ponder.uci()));
                    }
                    e
                });
                st.job = Some((handle, flag));
            }
            "stop" => {
                if let Some((_, sh)) = &st.job {
                    sh.store(true, Ordering::Relaxed);
                }
                st.finish();
            }
            "ponderhit" => {}
            "quit" => break,
            "perft" => {
                let d = toks.get(1).and_then(|v| v.parse().ok()).unwrap_or(1u32).clamp(1, 7);
                say(&out, &format!("{}", st.board.perft(d)));
            }
            "bench" => {
                st.finish();
                let d = toks.get(1).and_then(|v| v.parse().ok()).unwrap_or(10i32).clamp(1, 30);
                let (nodes, nps) = bench(d);
                say(&out, &format!("{} nodes {} nps", nodes, nps));
            }
            "eval" => {
                let e = super::eval::evaluate(&st.board, &super::eval::initial());
                say(&out, &format!("static eval {} (side to move)", e));
            }
            "d" => say(&out, &st.board.fen()),
            _ => {}
        }
    }
    // End of input: an infinite search must not keep the program alive.
    if let Some((_, sh)) = &st.job {
        if st.infinite {
            sh.store(true, Ordering::Relaxed);
        }
    }
    st.finish();
}

pub fn run_stdio() {
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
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
        let out: Out = Arc::new(Mutex::new(buf.clone()));
        run(std::io::Cursor::new(script.to_string()), out);
        let v = buf.0.lock().unwrap().clone();
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn speaks_uci() {
        let o = talk("uci\nisready\nposition startpos moves e2e4 e7e5\ngo depth 6\nposition fen 6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1\ngo movetime 200\nquit\n");
        assert!(o.contains("id name ForgeMAX"));
        assert!(o.contains("uciok") && o.contains("readyok"));
        assert!(o.contains("info depth 6"));
        assert!(o.contains("bestmove d1d8"));
        assert_eq!(o.matches("bestmove").count(), 2);
    }

    #[test]
    fn clock_budget_stays_inside_the_time() {
        let l = Limits::clock(1000, 0, None);
        assert!(l.soft_ms >= 30 && l.hard_ms <= 1000 && l.soft_ms <= l.hard_ms);
        let l = Limits::clock(60_000, 1000, None);
        assert!(l.soft_ms > 2000 && l.soft_ms < 5000);
        let l = Limits::clock(5, 0, None);
        assert!(l.hard_ms >= 1);
    }

    #[test]
    fn perft_and_infinite_end_cleanly() {
        let o = talk("position startpos\ngo perft 3\ngo infinite\n");
        assert!(o.contains("Nodes searched: 8902"));
        assert!(o.contains("bestmove"));
    }
}
