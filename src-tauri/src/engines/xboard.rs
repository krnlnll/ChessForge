//! XBoard / WinBoard (CECP v2) adapter for EXTERNAL engines the user installed.
//! Standard chess only, like UCI. The engine is driven in "force" mode: the app
//! sends the position, asks for one move and reads the thinking lines.
use super::internal::MATE;
use super::uci::{UciLine, UciResult};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct XboardEngine {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    pub name: String,
    pub setboard: bool,
    pub path: String,
}

/// Value of `key=` in a `feature` line (quoted values keep their spaces).
pub fn feature(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!("{}=", key))? + key.len() + 1;
    let rest = &line[at..];
    if let Some(q) = rest.strip_prefix('"') {
        q.split('"').next().map(str::to_string)
    } else {
        rest.split_whitespace().next().map(str::to_string)
    }
}

/// A thinking line: `ply score time nodes pv...` (score in centipawns from the mover's side).
pub fn parse_thinking(line: &str) -> Option<UciLine> {
    let mut it = line.split_whitespace();
    let depth: u32 = it.next()?.trim_end_matches(['.', '&']).parse().ok()?;
    let score: i32 = it.next()?.parse().ok()?;
    let _time: i64 = it.next()?.parse().ok()?;
    let _nodes: u64 = it.next()?.parse().ok()?;
    // Common mate convention: 100000 + plies, or MATE-ish values.
    let score = if score.abs() >= 99_000 { score.signum() * (MATE - (100_000 - score.abs()).abs().min(200)) } else { score.clamp(-MATE + 201, MATE - 201) };
    let pv: Vec<String> = it.map(|m| m.trim_end_matches(['+', '#', '!', '?']).to_string()).filter(|m| !m.is_empty() && !m.starts_with('{')).collect();
    Some(UciLine { multipv: 1, depth, score, pv })
}

impl XboardEngine {
    pub fn start(path: &str) -> Result<XboardEngine, String> {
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
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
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
        let mut e = XboardEngine { child, stdin, rx, name: String::new(), setboard: false, path: path.to_string() };
        e.send("xboard")?;
        e.send("protover 2")?;
        let lines = e.wait_for(|l| l.starts_with("feature") && l.contains("done=1"), Duration::from_secs(20)).map_err(|err| format!("not an XBoard engine ({})", err))?;
        for l in lines.iter().filter(|l| l.starts_with("feature")) {
            if let Some(n) = feature(l, "myname") {
                e.name = n;
            }
            if feature(l, "setboard").as_deref() == Some("1") {
                e.setboard = true;
            }
            // Acknowledge every feature (CECP asks for accepted/rejected).
            for key in l.split_whitespace().skip(1).filter_map(|kv| kv.split_once('=').map(|(k, _)| k.to_string())) {
                e.send(&format!("accepted {}", key))?;
            }
        }
        if e.name.is_empty() {
            e.name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "XBoard engine".into());
        }
        if !e.setboard {
            return Err("this XBoard engine cannot take a position (no setboard feature)".into());
        }
        e.send("post")?;
        e.send("easy")?;
        Ok(e)
    }

    fn send(&mut self, s: &str) -> Result<(), String> {
        writeln!(self.stdin, "{}", s).and_then(|_| self.stdin.flush()).map_err(|e| format!("engine crashed or closed its input: {}", e))
    }

    fn wait_for(&self, done: impl Fn(&str) -> bool, timeout: Duration) -> Result<Vec<String>, String> {
        let deadline = Instant::now() + timeout;
        let mut out = Vec::new();
        loop {
            match self.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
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

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// One move from `fen` within `ms`; stops early (sends `?`) when `stop` is set.
    pub fn go(&mut self, fen: &str, ms: u64, stop: &Arc<AtomicBool>) -> Result<UciResult, String> {
        while self.rx.try_recv().is_ok() {} // drop stale output
        self.send("new")?;
        self.send("force")?;
        self.send(&format!("setboard {}", fen))?;
        self.send(&format!("st {}", (ms / 1000).max(1)))?;
        self.send("go")?;
        let deadline = Instant::now() + Duration::from_millis(ms * 3 + 5000);
        let mut res = UciResult::default();
        let mut asked = false;
        loop {
            let tick = Duration::from_millis(50).min(deadline.saturating_duration_since(Instant::now()));
            match self.rx.recv_timeout(tick) {
                Ok(l) => {
                    let l = l.trim();
                    if let Some(mv) = l.strip_prefix("move ") {
                        res.bestmove = mv.trim().to_string();
                        self.send("force")?;
                        return Ok(res);
                    }
                    if l.starts_with("Illegal move") || l.starts_with("Error") {
                        return Err(format!("engine said: {}", l));
                    }
                    if let Some(line) = parse_thinking(l) {
                        res.lines = vec![line];
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if Instant::now() >= deadline {
                        return Err("engine did not move in time".into());
                    }
                    if stop.load(Ordering::Relaxed) && !asked {
                        self.send("?")?;
                        asked = true;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Err("engine process exited".into()),
            }
        }
    }
}

impl Drop for XboardEngine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_and_thinking_lines_parse() {
        let f = r#"feature myname="Old Faithful 2.1" setboard=1 usermove=1 done=1"#;
        assert_eq!(feature(f, "myname").as_deref(), Some("Old Faithful 2.1"));
        assert_eq!(feature(f, "setboard").as_deref(), Some("1"));
        assert_eq!(feature(f, "san"), None);
        let l = parse_thinking("9 -35 120 456789 e2e4 e7e5 g1f3").unwrap();
        assert_eq!((l.depth, l.score, l.pv.len()), (9, -35, 3));
        let m = parse_thinking("12& 100003 50 1000 d1h5#").unwrap();
        assert!(m.score > MATE - 200 && m.pv == ["d1h5"]);
        assert!(parse_thinking("telluser hello").is_none());
    }
}
