//! UCI adapter for EXTERNAL engines (Stockfish, Lc0+Maia, PlentyChess, ...).
//! External engines speak STANDARD chess only; the app never sends them variants.
//! Binaries are never bundled: the user points the app at one they installed.
use super::internal::MATE;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UciOption {
    pub name: String,
    pub kind: String,
    pub default: String,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct UciLine {
    pub multipv: u32,
    pub depth: u32,
    /// Side-to-move perspective centipawns (mate mapped to +-MATE).
    pub score: i32,
    pub pv: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UciResult {
    pub bestmove: String,
    pub lines: Vec<UciLine>,
    pub nodes: u64,
}

pub struct UciEngine {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    pub name: String,
    pub options: Vec<UciOption>,
    pub path: String,
}

fn parse_option(line: &str) -> Option<UciOption> {
    // option name Skill Level type spin default 20 min 0 max 20
    let rest = line.strip_prefix("option name ")?;
    let (name, rest) = rest.split_once(" type ")?;
    let mut it = rest.split_whitespace();
    let kind = it.next()?.to_string();
    let toks: Vec<&str> = it.collect();
    let get = |k: &str| toks.iter().position(|t| *t == k).and_then(|i| toks.get(i + 1)).map(|s| s.to_string());
    Some(UciOption {
        name: name.trim().to_string(),
        kind,
        default: get("default").unwrap_or_default(),
        min: get("min").and_then(|v| v.parse().ok()),
        max: get("max").and_then(|v| v.parse().ok()),
    })
}

pub fn parse_info(line: &str) -> Option<UciLine> {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.first() != Some(&"info") || !toks.contains(&"pv") || !toks.contains(&"score") {
        return None;
    }
    let mut l = UciLine { multipv: 1, ..Default::default() };
    let mut i = 1;
    while i < toks.len() {
        match toks[i] {
            "depth" => l.depth = toks.get(i + 1)?.parse().ok()?,
            "multipv" => l.multipv = toks.get(i + 1)?.parse().ok()?,
            "score" => {
                let v: i32 = toks.get(i + 2)?.parse().ok()?;
                l.score = match *toks.get(i + 1)? {
                    "mate" if v > 0 => MATE - v,
                    "mate" => -MATE - v,
                    _ => v,
                };
                i += 1;
            }
            "pv" => {
                l.pv = toks[i + 1..].iter().map(|s| s.to_string()).collect();
                break;
            }
            _ => {}
        }
        i += 1;
    }
    Some(l)
}

impl UciEngine {
    pub fn start(path: &str) -> Result<UciEngine, String> {
        let meta = std::fs::metadata(path).map_err(|e| format!("engine not found at '{}': {}", path, e))?;
        if !meta.is_file() {
            return Err(format!("'{}' is not a file", path));
        }
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(dir) = std::path::Path::new(path).parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(|e| format!("could not start engine: {}", e))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut e = UciEngine { child, stdin, rx, name: String::new(), options: vec![], path: path.to_string() };
        e.send("uci")?;
        // Generous: antivirus may scan a large engine binary on its first launch.
        let lines = e.wait_for(|l| l == "uciok", Duration::from_secs(30)).map_err(|err| format!("not a UCI engine ({})", err))?;
        for l in lines {
            if let Some(n) = l.strip_prefix("id name ") {
                e.name = n.trim().to_string();
            } else if let Some(o) = parse_option(&l) {
                e.options.push(o);
            }
        }
        if e.name.is_empty() {
            e.name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "UCI engine".into());
        }
        e.ready()?;
        Ok(e)
    }

    pub fn send(&mut self, s: &str) -> Result<(), String> {
        writeln!(self.stdin, "{}", s).and_then(|_| self.stdin.flush()).map_err(|e| format!("engine crashed or closed its input: {}", e))
    }

    /// Collect lines until `done(line)` or timeout. Blocks on the channel (no busy loop).
    fn wait_for(&self, done: impl Fn(&str) -> bool, timeout: Duration) -> Result<Vec<String>, String> {
        let deadline = Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(l) => {
                    let d = done(l.trim());
                    out.push(l);
                    if d {
                        return Ok(out);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err("timed out".into()),
                Err(RecvTimeoutError::Disconnected) => return Err("engine process exited".into()),
            }
        }
    }

    pub fn ready(&mut self) -> Result<(), String> {
        self.send("isready")?;
        self.wait_for(|l| l == "readyok", Duration::from_secs(10)).map(|_| ())
    }

    pub fn has_option(&self, name: &str) -> Option<&UciOption> {
        self.options.iter().find(|o| o.name.eq_ignore_ascii_case(name))
    }

    pub fn set_option(&mut self, name: &str, value: &str) -> Result<(), String> {
        if self.has_option(name).is_some() {
            self.send(&format!("setoption name {} value {}", name, value))?;
        }
        Ok(())
    }

    /// Strength limit: UCI_LimitStrength/UCI_Elo when offered, else Skill Level.
    pub fn limit_strength(&mut self, elo: Option<u32>) -> Result<(), String> {
        match elo {
            Some(elo) => {
                if let Some(o) = self.has_option("UCI_Elo").cloned() {
                    let v = (elo as i64).clamp(o.min.unwrap_or(0), o.max.unwrap_or(4000));
                    self.set_option("UCI_LimitStrength", "true")?;
                    self.set_option("UCI_Elo", &v.to_string())?;
                } else if let Some(o) = self.has_option("Skill Level").cloned() {
                    let lvl = ((elo as i64 - 800) / 100).clamp(o.min.unwrap_or(0), o.max.unwrap_or(20));
                    self.set_option("Skill Level", &lvl.to_string())?;
                }
            }
            None => {
                self.set_option("UCI_LimitStrength", "false")?;
                if let Some(o) = self.has_option("Skill Level").cloned() {
                    self.set_option("Skill Level", &o.max.unwrap_or(20).to_string())?;
                }
            }
        }
        Ok(())
    }

    pub fn go(&mut self, start_fen: Option<&str>, moves: &[String], depth: Option<u32>, nodes: Option<u64>, movetime: u64, multipv: u32, stop: &AtomicBool) -> Result<UciResult, String> {
        let mut go = String::from("go");
        if let Some(d) = depth {
            go.push_str(&format!(" depth {}", d));
        }
        if let Some(n) = nodes {
            go.push_str(&format!(" nodes {}", n));
        }
        go.push_str(&format!(" movetime {}", movetime.max(10)));
        self.go_line(start_fen, moves, &go, movetime, multipv, stop)
    }

    /// A search with game clocks (ms): the engine plans its own time.
    pub fn go_clock(&mut self, moves: &[String], wtime: u64, btime: u64, inc: u64, stop: &AtomicBool) -> Result<UciResult, String> {
        let go = format!("go wtime {} btime {} winc {} binc {}", wtime.max(1), btime.max(1), inc, inc);
        self.go_line(None, moves, &go, wtime.max(btime), 1, stop)
    }

    /// Send `position` and the `go` line, then wait for `bestmove` (at most `budget` + 15 s).
    fn go_line(&mut self, start_fen: Option<&str>, moves: &[String], go: &str, budget: u64, multipv: u32, stop: &AtomicBool) -> Result<UciResult, String> {
        self.set_option("MultiPV", &multipv.max(1).to_string())?;
        self.ready()?;
        let mut pos = match start_fen {
            Some(f) => format!("position fen {}", f),
            None => "position startpos".to_string(),
        };
        if !moves.is_empty() {
            pos.push_str(" moves ");
            pos.push_str(&moves.join(" "));
        }
        self.send(&pos)?;
        self.send(go)?;
        let deadline = Instant::now() + Duration::from_millis(budget + 15_000);
        let mut res = UciResult::default();
        let mut sent_stop = false;
        loop {
            if stop.load(Ordering::Relaxed) && !sent_stop {
                self.send("stop")?;
                sent_stop = true;
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                return Err("engine timed out and was stopped".into());
            }
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => {
                    let l = l.trim();
                    if let Some(info) = parse_info(l) {
                        if let Some(n) = l.split_whitespace().skip_while(|t| *t != "nodes").nth(1).and_then(|v| v.parse().ok()) {
                            res.nodes = n;
                        }
                        let idx = info.multipv.saturating_sub(1) as usize;
                        if res.lines.len() <= idx {
                            res.lines.resize(idx + 1, UciLine::default());
                        }
                        res.lines[idx] = info;
                    } else if let Some(b) = l.strip_prefix("bestmove ") {
                        res.bestmove = b.split_whitespace().next().unwrap_or("").to_string();
                        res.lines.retain(|x| !x.pv.is_empty());
                        return Ok(res);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("engine crashed during search".into()),
            }
        }
    }

    pub fn new_game(&mut self) -> Result<(), String> {
        self.send("ucinewgame")?;
        self.ready()
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for UciEngine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        if self.child.try_wait().ok().flatten().is_none() {
            std::thread::sleep(Duration::from_millis(50));
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_info_lines() {
        let l = parse_info("info depth 12 seldepth 18 multipv 2 score cp -35 nodes 12345 nps 1 pv e7e5 g1f3").unwrap();
        assert_eq!((l.depth, l.multipv, l.score), (12, 2, -35));
        assert_eq!(l.pv, ["e7e5", "g1f3"]);
        let m = parse_info("info depth 5 score mate 2 pv d1h5").unwrap();
        assert_eq!(m.score, MATE - 2);
        let o = parse_option("option name Skill Level type spin default 20 min 0 max 20").unwrap();
        assert_eq!((o.name.as_str(), o.max), ("Skill Level", Some(20)));
    }
    #[test]
    fn rejects_missing_binary() {
        assert!(UciEngine::start("Z:/definitely/not/here.exe").is_err());
    }
}
