//! Swiss tournaments over the LAN (off unless the LAN is turned on in Settings).
//!
//! One computer directs: players join it, it pairs each round with the same
//! Swiss rules as engine tournaments and tells every player who to play and who
//! hosts. The games themselves are ordinary LAN games between the two players
//! (White hosts); afterwards each player reports the result and the director
//! updates the standings for everyone. Same address rules as LAN games: private
//! IP literals only, no servers, no internet.
use crate::lan::{allowed, Emit};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const SWISS_PORT: u16 = 47801;
const MAX_LINE: u64 = 4096;
const MAX_PLAYERS: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SwissMsg {
    Join { name: String },
    /// Director → player: this round's game. `host_ip` = White's address (White hosts).
    Pairing { round: u32, color: u8, opponent: String, host_ip: String },
    Bye { round: u32 },
    Standings { round: u32, rounds: u32, rows: Vec<Row> },
    /// Player → director: the result of this round's game, from the reporter's side (1, 0.5, 0).
    Report { round: u32, score: f32 },
    Closed { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    pub score: f32,
    pub games: u32,
}

struct Player {
    name: String,
    ip: String,
    score: f32,
    games: u32,
    met: Vec<usize>,
    whites: i32,
    had_bye: bool,
    out: Option<TcpStream>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairView {
    white: String,
    black: String,
    /// White's score (None = waiting for the players' report).
    result: Option<f32>,
    /// The two players reported different results.
    disputed: bool,
}

struct Pair {
    w: usize,
    b: usize,
    result: Option<f32>,
    disputed: bool,
}

#[derive(Default)]
struct Director {
    open: bool,
    rounds: u32,
    round: u32,
    players: Vec<Player>,
    pairs: Vec<Pair>,
    bye: Option<usize>,
    stop: Option<Arc<AtomicBool>>,
    emit: Option<Emit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectorView {
    open: bool,
    rounds: u32,
    round: u32,
    port: u16,
    players: Vec<Row>,
    pairs: Vec<PairView>,
    bye: Option<String>,
    /// Every game of the current round has a result.
    round_done: bool,
}

fn director() -> &'static Mutex<Director> {
    static D: OnceLock<Mutex<Director>> = OnceLock::new();
    D.get_or_init(Default::default)
}

fn lockd() -> std::sync::MutexGuard<'static, Director> {
    director().lock().unwrap_or_else(|e| e.into_inner())
}

fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string()
}

fn send_line(out: &mut TcpStream, m: &SwissMsg) -> bool {
    serde_json::to_string(m).map(|s| out.write_all(format!("{}\n", s).as_bytes()).is_ok()).unwrap_or(false)
}

/// One line of at most MAX_LINE bytes (None = closed or too long).
fn read_msg(r: &mut BufReader<TcpStream>) -> Option<SwissMsg> {
    let mut line = String::new();
    let n = r.by_ref().take(MAX_LINE).read_line(&mut line).ok()?;
    if n == 0 || !line.ends_with('\n') {
        return None;
    }
    serde_json::from_str(line.trim()).ok()
}

impl Director {
    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self.players.iter().map(|p| Row { name: p.name.clone(), score: p.score, games: p.games }).collect();
        rows.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.name.cmp(&b.name)));
        rows
    }

    fn view(&self) -> DirectorView {
        DirectorView {
            open: self.open,
            rounds: self.rounds,
            round: self.round,
            port: SWISS_PORT,
            players: self.rows(),
            pairs: self.pairs.iter().map(|p| PairView { white: self.players[p.w].name.clone(), black: self.players[p.b].name.clone(), result: p.result, disputed: p.disputed }).collect(),
            bye: self.bye.map(|i| self.players[i].name.clone()),
            round_done: self.pairs.iter().all(|p| p.result.is_some()),
        }
    }

    fn broadcast(&mut self, m: &SwissMsg) {
        for p in &mut self.players {
            if let Some(o) = p.out.as_mut() {
                if !send_line(o, m) {
                    p.out = None;
                }
            }
        }
    }

    fn changed(&mut self) {
        let st = SwissMsg::Standings { round: self.round, rounds: self.rounds, rows: self.rows() };
        self.broadcast(&st);
        if let Some(e) = &self.emit {
            e("swiss", serde_json::to_value(self.view()).unwrap_or_default());
        }
    }

    /// Record White's score for a pair; the scores of both players follow.
    fn set_result(&mut self, i: usize, white: f32) {
        let Some(p) = self.pairs.get_mut(i) else { return };
        let old = p.result.replace(white);
        let (w, b) = (p.w, p.b);
        if let Some(o) = old {
            self.players[w].score -= o;
            self.players[b].score -= 1.0 - o;
        } else {
            self.players[w].games += 1;
            self.players[b].games += 1;
        }
        self.players[w].score += white;
        self.players[b].score += 1.0 - white;
    }
}

/// Open a Swiss tournament on this computer (players join on SWISS_PORT).
pub fn open(rounds: u32, emit: Emit) -> Result<DirectorView, String> {
    let mut d = lockd();
    if d.open {
        return Ok(d.view());
    }
    let listener = TcpListener::bind(("0.0.0.0", SWISS_PORT)).map_err(|e| format!("could not open port {}: {}", SWISS_PORT, e))?;
    let stop = Arc::new(AtomicBool::new(false));
    *d = Director { open: true, rounds: rounds.clamp(1, 15), stop: Some(stop.clone()), emit: Some(emit), ..Default::default() };
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(stream) = conn else { continue };
            let Ok(peer) = stream.peer_addr() else { continue };
            if !allowed(peer.ip()) {
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            std::thread::spawn(move || serve(stream, peer.ip()));
        }
    });
    Ok(d.view())
}

/// One player's connection: Join first, then Reports.
fn serve(stream: TcpStream, ip: IpAddr) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(out) = stream.try_clone() else { return };
    let mut r = BufReader::new(stream);
    let Some(SwissMsg::Join { name }) = read_msg(&mut r) else { return };
    let _ = r.get_ref().set_read_timeout(None);
    let me = {
        let mut d = lockd();
        let name = clean(&name);
        if !d.open || d.round > 0 || d.players.len() >= MAX_PLAYERS || name.is_empty() || d.players.iter().any(|p| p.name == name) {
            let mut o = out;
            let _ = send_line(&mut o, &SwissMsg::Closed { reason: "the tournament is full, already started, or the name is taken".into() });
            return;
        }
        d.players.push(Player { name, ip: ip.to_string(), score: 0.0, games: 0, met: vec![], whites: 0, had_bye: false, out: Some(out) });
        d.changed();
        d.players.len() - 1
    };
    while let Some(m) = read_msg(&mut r) {
        let SwissMsg::Report { round, score } = m else { continue };
        let mut d = lockd();
        if round != d.round || !matches!(score, s if s == 0.0 || s == 0.5 || s == 1.0) {
            continue;
        }
        let Some(i) = d.pairs.iter().position(|p| p.w == me || p.b == me) else { continue };
        let white = if d.pairs[i].w == me { score } else { 1.0 - score };
        match d.pairs[i].result {
            None => d.set_result(i, white),
            Some(v) if v != white => d.pairs[i].disputed = true,
            Some(_) => d.pairs[i].disputed = false,
        }
        d.changed();
    }
    let mut d = lockd();
    if let Some(p) = d.players.get_mut(me) {
        p.out = None;
    }
}

/// Pair the next round (every game of the current one needs a result).
pub fn pair_next() -> Result<DirectorView, String> {
    let mut d = lockd();
    if !d.open {
        return Err("no Swiss tournament is open".into());
    }
    if d.players.len() < 2 {
        return Err("at least 2 players must join".into());
    }
    if d.pairs.iter().any(|p| p.result.is_none()) {
        return Err("some games of this round have no result yet".into());
    }
    if d.round >= d.rounds {
        return Err("the last round is over".into());
    }
    let n = d.players.len();
    let scores: Vec<f32> = d.players.iter().map(|p| p.score).collect();
    let met: Vec<Vec<bool>> = d.players.iter().map(|p| (0..n).map(|j| p.met.contains(&j)).collect()).collect();
    let whites: Vec<i32> = d.players.iter().map(|p| p.whites).collect();
    let byes: Vec<bool> = d.players.iter().map(|p| p.had_bye).collect();
    let (pairs, bye) = crate::tournament::swiss_pairings(&scores, &met, &whites, &byes);
    d.round += 1;
    let round = d.round;
    d.pairs = pairs.iter().map(|&(w, b)| Pair { w, b, result: None, disputed: false }).collect();
    d.bye = bye;
    for &(w, b) in &pairs {
        d.players[w].met.push(b);
        d.players[b].met.push(w);
        d.players[w].whites += 1;
        let host_ip = d.players[w].ip.clone();
        let (wn, bn) = (d.players[w].name.clone(), d.players[b].name.clone());
        for (i, color, opponent) in [(w, 0u8, bn), (b, 1u8, wn)] {
            if let Some(o) = d.players[i].out.as_mut() {
                send_line(o, &SwissMsg::Pairing { round, color, opponent, host_ip: host_ip.clone() });
            }
        }
    }
    if let Some(i) = bye {
        d.players[i].had_bye = true;
        d.players[i].score += 1.0;
        if let Some(o) = d.players[i].out.as_mut() {
            send_line(o, &SwissMsg::Bye { round });
        }
    }
    d.changed();
    Ok(d.view())
}

/// The director sets (or corrects) a result: White's score.
pub fn set_result(pair: usize, white: f32) -> Result<DirectorView, String> {
    if !(white == 0.0 || white == 0.5 || white == 1.0) {
        return Err("a result is 1, 0.5 or 0".into());
    }
    let mut d = lockd();
    if pair >= d.pairs.len() {
        return Err("no such game".into());
    }
    d.set_result(pair, white);
    d.pairs[pair].disputed = false;
    d.changed();
    Ok(d.view())
}

pub fn view() -> DirectorView {
    lockd().view()
}

pub fn close() -> DirectorView {
    let mut d = lockd();
    if let Some(s) = d.stop.take() {
        s.store(true, Ordering::Relaxed);
        // Wake the accept loop so it sees the stop flag.
        let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], SWISS_PORT)), Duration::from_millis(300));
    }
    d.broadcast(&SwissMsg::Closed { reason: "the director closed the tournament".into() });
    for p in &mut d.players {
        if let Some(o) = p.out.take() {
            let _ = o.shutdown(Shutdown::Both);
        }
    }
    *d = Director::default();
    d.view()
}

// ------------------------------------------------------------------ player side

fn player_link() -> &'static Mutex<Option<TcpStream>> {
    static P: OnceLock<Mutex<Option<TcpStream>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// Join a director at `address` (IP literal, private network only).
pub fn join(address: &str, name: &str, emit: Emit) -> Result<(), String> {
    // A bare IP means the Swiss port; "ip:port" keeps its port.
    let addr = match address.trim().parse::<IpAddr>() {
        Ok(ip) if allowed(ip) => SocketAddr::new(ip, SWISS_PORT),
        _ => crate::lan::parse_addr(address)?,
    };
    let name = clean(name);
    if name.is_empty() {
        return Err("enter your name first".into());
    }
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| format!("could not reach the director: {}", e))?;
    if !send_line(&mut stream, &SwissMsg::Join { name }) {
        return Err("could not reach the director".into());
    }
    let reader = stream.try_clone().map_err(|e| e.to_string())?;
    if let Some(old) = player_link().lock().unwrap_or_else(|e| e.into_inner()).replace(stream) {
        let _ = old.shutdown(Shutdown::Both);
    }
    std::thread::spawn(move || {
        let mut r = BufReader::new(reader);
        while let Some(m) = read_msg(&mut r) {
            if matches!(m, SwissMsg::Join { .. } | SwissMsg::Report { .. }) {
                continue;
            }
            emit("swiss-player", serde_json::to_value(&m).unwrap_or_default());
        }
        emit("swiss-player", serde_json::to_value(SwissMsg::Closed { reason: "disconnected from the director".into() }).unwrap_or_default());
    });
    Ok(())
}

pub fn report(round: u32, score: f32) -> Result<(), String> {
    let mut g = player_link().lock().unwrap_or_else(|e| e.into_inner());
    let s = g.as_mut().ok_or("you are not in a Swiss tournament")?;
    if send_line(s, &SwissMsg::Report { round, score }) {
        Ok(())
    } else {
        Err("lost the connection to the director".into())
    }
}

pub fn leave() {
    if let Some(s) = player_link().lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = s.shutdown(Shutdown::Both);
    }
}

// ------------------------------------------------------------------ commands

use crate::app::AppState;
use tauri::{Emitter, State};

fn emitter(app: &tauri::AppHandle) -> Emit {
    let app = app.clone();
    Arc::new(move |event: &str, payload: serde_json::Value| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub fn swiss_lan_open(app: tauri::AppHandle, state: State<'_, AppState>, rounds: u32) -> Result<DirectorView, String> {
    crate::lan::ensure_enabled(&state.0)?;
    let v = open(rounds, emitter(&app))?;
    crate::challenges::used(&state.0, "swiss");
    Ok(v)
}

#[tauri::command]
pub fn swiss_lan_pair() -> Result<DirectorView, String> {
    pair_next()
}

#[tauri::command]
pub fn swiss_lan_result(pair: usize, white: f32) -> Result<DirectorView, String> {
    set_result(pair, white)
}

#[tauri::command]
pub fn swiss_lan_view() -> DirectorView {
    view()
}

#[tauri::command]
pub fn swiss_lan_close() -> DirectorView {
    close()
}

#[tauri::command]
pub async fn swiss_lan_join(app: tauri::AppHandle, state: State<'_, AppState>, address: String, name: String) -> Result<(), String> {
    crate::lan::ensure_enabled(&state.0)?;
    let emit = emitter(&app);
    tauri::async_runtime::spawn_blocking(move || join(&address, &name, emit)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn swiss_lan_report(round: u32, score: f32) -> Result<(), String> {
    report(round, score)
}

#[tauri::command]
pub fn swiss_lan_leave() {
    leave()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_move_scores_and_can_be_corrected() {
        let mut d = Director { open: true, rounds: 3, ..Default::default() };
        for n in ["a", "b"] {
            d.players.push(Player { name: n.into(), ip: "192.168.1.2".into(), score: 0.0, games: 0, met: vec![], whites: 0, had_bye: false, out: None });
        }
        d.pairs.push(Pair { w: 0, b: 1, result: None, disputed: false });
        d.set_result(0, 1.0);
        assert_eq!((d.players[0].score, d.players[1].score, d.players[0].games), (1.0, 0.0, 1));
        d.set_result(0, 0.5);
        assert_eq!((d.players[0].score, d.players[1].score, d.players[1].games), (0.5, 0.5, 1));
        assert_eq!(d.rows()[0].score, 0.5);
        let m: SwissMsg = serde_json::from_str(r#"{"t":"report","round":1,"score":0.5}"#).unwrap();
        assert_eq!(m, SwissMsg::Report { round: 1, score: 0.5 });
        assert_eq!(clean("  Ana\u{7}  María  "), "Ana  María");
    }
}
