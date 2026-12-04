//! Bughouse over LAN (humans only): four players, two linked boards, teams of two.
//!
//! Seats: 0 = board A White, 1 = board A Black, 2 = board B White, 3 = board B Black.
//! Team 1 = seats 0 + 3, team 2 = seats 1 + 2 (partners sit on different boards
//! with opposite colours). A captured piece goes to the partner's pocket on the
//! other board, who can drop it there (Crazyhouse drop rules).
//!
//! The host (seat 0) is the authority: it holds both games and both clocks,
//! checks every move with the rules core and sends every player the state after
//! each change. Guests send intents only. LAN rules as for 2-player games: OFF
//! unless LAN play is on, local IP literals only, no servers, no telemetry.
//!
//! Protocol: one JSON object per line (`Msg`), at most 512 KB per line.
use crate::app::{lock, now_ms, view_of, Inner, Seat};
use crate::clock::{Clock, TimeControl};
use crate::core::game::{Game, Outcome};
use crate::core::rules::{Rules, M_EP};
use crate::lan::{allowed, Emit};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 47810;
pub const BOARD_ID: &str = "bughouse";
const APP: &str = "ChessForge-Bughouse";
const PROTO: u32 = 1;
const MAX_LINE: u64 = 512 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Msg {
    Hello { app: String, proto: u32, name: String },
    Move { board: u8, uci: String },
    Resign,
    /// Host → guest: the whole state, as that guest sees it.
    View { view: BugView },
    /// Host → guest: the last intent was refused.
    Refused { reason: String },
    Bye { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BugResult {
    /// Winning team (0 = seats 0+3, 1 = seats 1+2); None = drawn.
    pub team: Option<u8>,
    pub reason: String,
    /// The board whose result decided the match.
    pub board: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BugView {
    /// "off", "host" or "guest".
    pub role: String,
    pub you: u8,
    /// Player names per seat (None = still free).
    pub names: Vec<Option<String>>,
    /// Both boards (GameView each) once all four players are in.
    pub boards: Vec<serde_json::Value>,
    pub result: Option<BugResult>,
    /// Host: this computer's LAN addresses and port.
    pub addresses: Vec<String>,
    pub port: u16,
    /// Why the match ended or the link closed.
    pub reason: Option<String>,
}

struct HostMatch {
    rules: Arc<Rules>,
    names: [Option<String>; 4],
    outs: [Option<TcpStream>; 4],
    games: Option<[Game; 2]>,
    clocks: [Option<Clock>; 2],
    tc: Option<TimeControl>,
    result: Option<BugResult>,
    addresses: Vec<String>,
    port: u16,
    stop: Arc<AtomicBool>,
    /// Wakes the flag watcher after every move (dropped = watcher ends).
    wake: Option<Sender<()>>,
}

enum Role {
    Off,
    Host(Box<HostMatch>),
    Guest { out: TcpStream, view: BugView },
}

struct Bug {
    role: Role,
    /// Bumped on every host/join/leave so stale threads stop.
    gen: u64,
    emit: Option<Emit>,
    /// Last reason shown after the match closed.
    reason: Option<String>,
}

fn bug() -> MutexGuard<'static, Bug> {
    static B: OnceLock<Mutex<Bug>> = OnceLock::new();
    lock(B.get_or_init(|| Mutex::new(Bug { role: Role::Off, gen: 0, emit: None, reason: None })))
}

/// Team of a seat: 0 for seats 0 and 3, 1 for seats 1 and 2.
pub fn team_of(seat: usize) -> u8 {
    if seat == 0 || seat == 3 { 0 } else { 1 }
}

fn partner(seat: usize) -> usize {
    3 - seat
}

fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
    if n.is_empty() { "?".into() } else { n }
}

fn send(out: &mut TcpStream, m: &Msg) -> bool {
    let mut line = serde_json::to_vec(m).unwrap_or_default();
    line.push(b'\n');
    out.write_all(&line).is_ok()
}

fn read_msg(r: &mut BufReader<TcpStream>) -> Option<Msg> {
    let mut buf = Vec::new();
    match r.by_ref().take(MAX_LINE).read_until(b'\n', &mut buf) {
        Ok(n) if n > 0 && buf.ends_with(b"\n") => serde_json::from_slice(&buf).ok(),
        _ => None,
    }
}

fn parse_addr(s: &str) -> Result<SocketAddr, String> {
    let s = s.trim();
    let addr = s
        .parse::<SocketAddr>()
        .or_else(|_| s.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, DEFAULT_PORT)))
        .map_err(|_| "enter a local IP address such as 192.168.1.20".to_string())?;
    if !allowed(addr.ip()) {
        return Err("only local-network addresses are allowed".into());
    }
    Ok(addr)
}

fn ensure_enabled(inner: &Inner) -> Result<(), String> {
    if lock(&inner.db).get("lanEnabled").as_deref() == Some("true") { Ok(()) } else { Err("LAN play is turned off".into()) }
}

// ---------------- views ----------------

fn host_view(m: &HostMatch, seat: usize, gen: u64) -> BugView {
    let boards = match &m.games {
        Some(gs) => (0..2)
            .map(|b| {
                let seats: Vec<Seat> = (0..2).map(|c| Seat { human: true, engine: None, remote: m.names[2 * b + c].clone(), partner: None }).collect();
                serde_json::to_value(view_of(&gs[b], &seats, false, gen, m.clocks[b].as_ref())).unwrap_or_default()
            })
            .collect(),
        None => vec![],
    };
    BugView {
        role: if seat == 0 { "host" } else { "guest" }.into(),
        you: seat as u8,
        names: m.names.to_vec(),
        boards,
        result: m.result.clone(),
        addresses: m.addresses.clone(),
        port: m.port,
        reason: None,
    }
}

fn off_view(reason: Option<String>) -> BugView {
    BugView { role: "off".into(), names: vec![None; 4], reason, ..Default::default() }
}

/// The current view for this computer's interface.
fn local_view(b: &Bug) -> BugView {
    match &b.role {
        Role::Off => off_view(b.reason.clone()),
        Role::Host(m) => host_view(m, 0, b.gen),
        Role::Guest { view, .. } => view.clone(),
    }
}

/// Host: send every player its view; tell this computer's interface too.
fn broadcast(b: &mut Bug) {
    let gen = b.gen;
    if let Role::Host(m) = &mut b.role {
        for seat in 1..4 {
            let v = host_view(m, seat, gen);
            if let Some(out) = m.outs[seat].as_mut() {
                send(out, &Msg::View { view: v });
            }
        }
    }
    notify(b);
}

fn notify(b: &Bug) {
    if let Some(e) = &b.emit {
        e("bughouse", serde_json::to_value(local_view(b)).unwrap_or_default());
    }
}

// ---------------- the match (host) ----------------

fn start(m: &mut HostMatch, gen: u64) {
    let now = now_ms();
    m.games = Some([Game::new(m.rules.clone()), Game::new(m.rules.clone())]);
    // Both White clocks start together when the fourth player sits down.
    m.clocks = [0, 1].map(|_| {
        m.tc.map(|tc| {
            let mut c = Clock::new(tc, 2);
            c.restart(0, now);
            c
        })
    });
    if m.tc.is_some() {
        let (tx, rx) = channel::<()>();
        m.wake = Some(tx);
        std::thread::spawn(move || loop {
            let wait = {
                let mut b = bug();
                if b.gen != gen {
                    return;
                }
                let Role::Host(m) = &mut b.role else { return };
                if m.result.is_some() {
                    return;
                }
                let now = now_ms();
                let flagged = (0..2).find_map(|bd| m.clocks[bd].as_mut().and_then(|c| c.flag(now)).map(|f| (bd, f)));
                if let Some((bd, f)) = flagged {
                    flag_result(m, bd, f);
                    broadcast(&mut b);
                    return;
                }
                m.clocks.iter().flatten().filter_map(|c| c.running_left(now)).min().unwrap_or(60_000)
            };
            // Sleep until the next flag could fall, or until a move changes the clocks.
            if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_millis(wait.clamp(5, 60_000) as u64)) {
                return;
            }
        });
    }
}

fn finish_clocks(m: &mut HostMatch) {
    let now = now_ms();
    m.clocks.iter_mut().flatten().for_each(|c| c.finish(now));
    m.wake = None;
}

fn flag_result(m: &mut HostMatch, board: usize, color: usize) {
    let loser = 2 * board + color;
    m.result = Some(BugResult { team: Some(1 - team_of(loser)), reason: "time".into(), board: board as u8 });
    finish_clocks(m);
}

fn end(m: &mut HostMatch, result: BugResult) {
    if m.result.is_none() {
        m.result = Some(result);
        finish_clocks(m);
    }
}

/// Play `uci` for `seat` on `board`. Captures go to the partner's pocket.
fn host_move(m: &mut HostMatch, seat: usize, board: u8, uci: &str) -> Result<(), String> {
    if m.result.is_some() {
        return Err("the match is over".into());
    }
    let b = board as usize;
    if b != seat / 2 {
        return Err("that is not your board".into());
    }
    let color = seat % 2;
    let now = now_ms();
    if let Some(f) = m.clocks[b].as_mut().and_then(|c| c.flag(now)) {
        flag_result(m, b, f);
        return Ok(());
    }
    let rules = m.rules.clone();
    let gs = m.games.as_mut().ok_or("the match has not started")?;
    let g = &mut gs[b];
    if g.current().side as usize != color {
        return Err("it is not your turn".into());
    }
    let mv = g.legal().into_iter().find(|&mv| rules.uci(mv) == uci).ok_or_else(|| format!("illegal move {}", uci))?;
    let pos = *g.current();
    let victim = if mv.flags & M_EP != 0 {
        pos.ep.map(|e| pos.cells[e.1 as usize])
    } else if mv.is_capture() {
        Some(pos.cells[mv.to as usize])
    } else {
        None
    };
    g.play(mv)?;
    let next = g.current().side as usize;
    if let Some(c) = m.clocks[b].as_mut() {
        let _ = c.moved(color, next, now);
    }
    if let Some(v) = victim.filter(|v| !v.is_empty() && !rules.kinds[v.k()].desc.royal) {
        let p = partner(seat);
        let (ob, oc) = (p / 2, p % 2);
        let k = rules.hand_kind(v);
        let tip = gs[ob].positions.last_mut().expect("a game has a position");
        let n = tip.hand[oc][k].saturating_add(1);
        rules.set_hand(tip, oc, k, n);
    }
    for (bd, g) in gs.iter().enumerate() {
        let decided = match g.outcome() {
            Outcome::Ongoing => None,
            Outcome::Win { team, reason } => Some(BugResult { team: Some(team_of(2 * bd + team as usize)), reason, board: bd as u8 }),
            Outcome::Draw { reason } => Some(BugResult { team: None, reason, board: bd as u8 }),
        };
        if let Some(r) = decided {
            end(m, r);
            break;
        }
    }
    if let Some(w) = &m.wake {
        let _ = w.send(());
    }
    Ok(())
}

fn resign(m: &mut HostMatch, seat: usize) -> Result<(), String> {
    if m.games.is_none() || m.result.is_some() {
        return Err("no match in progress".into());
    }
    let name = m.names[seat].clone().unwrap_or_default();
    end(m, BugResult { team: Some(1 - team_of(seat)), reason: format!("{} resigned", name), board: (seat / 2) as u8 });
    Ok(())
}

// ---------------- hosting ----------------

pub fn host(inner: &Arc<Inner>, name: &str, port: u16, tc: Option<TimeControl>, emit: Emit) -> Result<BugView, String> {
    ensure_enabled(inner)?;
    leave("the host closed the match");
    if let Some(tc) = &tc {
        crate::app::validate_tc(tc)?;
    }
    let rules = inner.rules_for_new_game(BOARD_ID)?;
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| {
        eprintln!("bughouse: bind {}: {}", port, e);
        "could not open the LAN port (is it in use?)".to_string()
    })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let gen = {
        let mut b = bug();
        b.gen += 1;
        b.emit = Some(emit);
        b.reason = None;
        let mut names: [Option<String>; 4] = Default::default();
        names[0] = Some(clean_name(name));
        b.role = Role::Host(Box::new(HostMatch {
            rules,
            names,
            outs: Default::default(),
            games: None,
            clocks: [None, None],
            tc,
            result: None,
            addresses: crate::lan::local_addresses(),
            port,
            stop: stop.clone(),
            wake: None,
        }));
        notify(&b);
        b.gen
    };
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(stream) = conn else { continue };
            if !stream.peer_addr().is_ok_and(|a| allowed(a.ip())) {
                continue; // not on the local network: drop it
            }
            if let Err(e) = admit(stream, gen) {
                eprintln!("bughouse: a player was refused: {}", e);
            }
        }
    });
    Ok(local_view(&bug()))
}

/// Handshake a new player and give them the next free seat.
fn admit(stream: TcpStream, gen: u64) -> Result<(), String> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut out = stream.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(stream);
    let Some(Msg::Hello { app, proto, name }) = read_msg(&mut r) else { return Err("no hello".into()) };
    if app != APP || proto != PROTO {
        send(&mut out, &Msg::Bye { reason: "the other computer is not running a compatible ChessForge".into() });
        return Err("incompatible peer".into());
    }
    let _ = r.get_ref().set_read_timeout(None);
    let mut b = bug();
    if b.gen != gen {
        return Err("hosting was cancelled".into());
    }
    let Role::Host(m) = &mut b.role else { return Err("hosting was cancelled".into()) };
    let Some(seat) = (1..4).find(|&s| m.names[s].is_none()) else {
        send(&mut out, &Msg::Bye { reason: "the match is full".into() });
        return Err("full".into());
    };
    m.names[seat] = Some(clean_name(&name));
    m.outs[seat] = Some(out);
    if m.names.iter().all(|n| n.is_some()) {
        start(m, gen);
    }
    broadcast(&mut b);
    drop(b);
    std::thread::spawn(move || host_reader(r, seat, gen));
    Ok(())
}

/// Host side: intents from the guest in `seat`.
fn host_reader(mut r: BufReader<TcpStream>, seat: usize, gen: u64) {
    loop {
        let msg = read_msg(&mut r);
        let mut b = bug();
        if b.gen != gen {
            return;
        }
        let Role::Host(m) = &mut b.role else { return };
        let refused = match msg {
            Some(Msg::Move { board, uci }) => host_move(m, seat, board, &uci).err(),
            Some(Msg::Resign) => resign(m, seat).err(),
            Some(Msg::Bye { .. }) | None => {
                let name = m.names[seat].take().unwrap_or_default();
                if let Some(o) = m.outs[seat].take() {
                    let _ = o.shutdown(Shutdown::Both);
                }
                if m.games.is_some() {
                    end(m, BugResult { team: None, reason: format!("{} left the match", name), board: (seat / 2) as u8 });
                }
                broadcast(&mut b);
                return;
            }
            Some(_) => None,
        };
        if let (Some(reason), Some(out)) = (refused, m.outs[seat].as_mut()) {
            send(out, &Msg::Refused { reason });
        }
        broadcast(&mut b);
    }
}

// ---------------- joining ----------------

pub fn join(inner: &Inner, address: &str, name: &str, emit: Emit) -> Result<BugView, String> {
    ensure_enabled(inner)?;
    let addr = parse_addr(address)?;
    leave("you left the match");
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|_| "no Bughouse match at that address".to_string())?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let mut out = stream.try_clone().map_err(|e| e.to_string())?;
    if !send(&mut out, &Msg::Hello { app: APP.into(), proto: PROTO, name: clean_name(name) }) {
        return Err("no Bughouse match at that address".into());
    }
    let gen = {
        let mut b = bug();
        b.gen += 1;
        b.emit = Some(emit);
        b.reason = None;
        b.role = Role::Guest { out, view: BugView { role: "guest".into(), names: vec![None; 4], ..Default::default() } };
        notify(&b);
        b.gen
    };
    std::thread::spawn(move || {
        let mut r = BufReader::new(stream);
        loop {
            let msg = read_msg(&mut r);
            let mut b = bug();
            if b.gen != gen {
                return;
            }
            match msg {
                Some(Msg::View { view }) => {
                    if let Role::Guest { view: v, .. } = &mut b.role {
                        *v = view;
                    }
                    notify(&b);
                }
                Some(Msg::Refused { reason }) => {
                    if let Some(e) = &b.emit {
                        e("bughouse-refused", serde_json::Value::String(reason));
                    }
                }
                Some(Msg::Bye { reason }) => return close(&mut b, reason),
                None => return close(&mut b, "the host closed the match".into()),
                Some(_) => {}
            }
        }
    });
    Ok(local_view(&bug()))
}

/// Guest: the link is gone. Keep the last boards on screen with the reason.
fn close(b: &mut Bug, reason: String) {
    if let Role::Guest { view, .. } = &b.role {
        let mut v = view.clone();
        v.role = "off".into();
        v.reason = Some(reason.clone());
        if let Some(e) = &b.emit {
            e("bughouse", serde_json::to_value(&v).unwrap_or_default());
        }
    }
    b.role = Role::Off;
    b.reason = Some(reason);
}

// ---------------- actions from this computer ----------------

pub fn play(board: u8, uci: &str) -> Result<BugView, String> {
    let mut b = bug();
    match &mut b.role {
        Role::Off => return Err("no Bughouse match".into()),
        Role::Host(m) => host_move(m, 0, board, uci)?,
        // The host decides; its answer arrives as a new view (or "refused").
        Role::Guest { out, .. } => {
            if !send(out, &Msg::Move { board, uci: uci.into() }) {
                return Err("the host closed the match".into());
            }
        }
    }
    broadcast(&mut b);
    Ok(local_view(&b))
}

pub fn resign_local() -> Result<BugView, String> {
    let mut b = bug();
    match &mut b.role {
        Role::Off => return Err("no Bughouse match".into()),
        Role::Host(m) => resign(m, 0)?,
        Role::Guest { out, .. } => {
            send(out, &Msg::Resign);
        }
    }
    broadcast(&mut b);
    Ok(local_view(&b))
}

/// Close whatever is open (host: tell every player; guest: tell the host).
pub fn leave(reason: &str) -> BugView {
    let mut b = bug();
    b.gen += 1;
    match std::mem::replace(&mut b.role, Role::Off) {
        Role::Off => {}
        Role::Host(mut m) => {
            for out in m.outs.iter_mut().flatten() {
                send(out, &Msg::Bye { reason: reason.into() });
                let _ = out.shutdown(Shutdown::Both);
            }
            m.stop.store(true, Ordering::Relaxed);
            // Wake the accept loop so it sees `stop`.
            let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], m.port)), Duration::from_millis(300));
        }
        Role::Guest { mut out, .. } => {
            send(&mut out, &Msg::Bye { reason: reason.into() });
            let _ = out.shutdown(Shutdown::Both);
        }
    }
    b.reason = None;
    let v = local_view(&b);
    notify(&b);
    v
}

pub fn state() -> BugView {
    local_view(&bug())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Arc<Rules> {
        let c = crate::mods::tests::repo_mods();
        Arc::new(Rules::compile(c.board(BOARD_ID).unwrap(), &c.pieces).unwrap())
    }

    fn fresh(tc: Option<TimeControl>) -> HostMatch {
        let mut m = HostMatch {
            rules: rules(),
            names: [Some("A".into()), Some("B".into()), Some("C".into()), Some("D".into())],
            outs: Default::default(),
            games: None,
            clocks: [None, None],
            tc,
            result: None,
            addresses: vec![],
            port: 0,
            stop: Arc::new(AtomicBool::new(false)),
            wake: None,
        };
        m.games = Some([Game::new(m.rules.clone()), Game::new(m.rules.clone())]);
        m
    }

    #[test]
    fn captures_go_to_the_partner_who_can_drop_them() {
        let mut m = fresh(None);
        // Board A: 1. e4 d5 2. exd5 — White (seat 0) captures a pawn.
        host_move(&mut m, 0, 0, "e2e4").unwrap();
        host_move(&mut m, 1, 0, "d7d5").unwrap();
        assert!(host_move(&mut m, 2, 0, "e4d5").is_err(), "seat 2 plays on board B only");
        assert!(host_move(&mut m, 1, 0, "a7a6").is_err(), "not Black's turn");
        host_move(&mut m, 0, 0, "e4d5").unwrap();
        let r = m.rules.clone();
        let pawn = r.kind_by_id("pawn").unwrap() as usize;
        let gs = m.games.as_ref().unwrap();
        // Not in the capturer's pocket; in the partner's (seat 3 = board B, Black).
        assert_eq!(gs[0].current().hand[0][pawn], 0);
        assert_eq!(gs[1].current().hand[1][pawn], 1);
        // Seat 3 drops it on board B after White moves there.
        host_move(&mut m, 2, 1, "g1f3").unwrap();
        host_move(&mut m, 3, 1, "P@e5").unwrap();
        assert_eq!(m.games.as_ref().unwrap()[1].current().hand[1][pawn], 0);
        assert!(m.result.is_none());
        // Resigning ends the whole match for the other team.
        resign(&mut m, 1).unwrap();
        assert_eq!(m.result.as_ref().unwrap().team, Some(0));
        assert!(host_move(&mut m, 2, 1, "e2e4").is_err());
    }

    #[test]
    fn a_mate_on_one_board_decides_the_match() {
        let mut m = fresh(None);
        for (seat, uci) in [(2, "f2f3"), (3, "e7e5"), (2, "g2g4"), (3, "d8h4")] {
            host_move(&mut m, seat, 1, uci).unwrap();
        }
        // Black on board B (seat 3) mated: team 0 (seats 0 + 3) wins.
        let res = m.result.clone().unwrap();
        assert_eq!((res.team, res.board, res.reason.as_str()), (Some(0), 1, "checkmate"));
    }

    #[test]
    fn a_flag_on_either_board_ends_the_match() {
        let tc = TimeControl { initial_ms: 1, increment_ms: 0, delay_ms: 0, delay_kind: Default::default() };
        let mut m = fresh(Some(tc));
        let now = now_ms();
        m.clocks = [0, 1].map(|_| {
            let mut c = Clock::new(tc, 2);
            c.restart(0, now);
            Some(c)
        });
        std::thread::sleep(Duration::from_millis(5));
        host_move(&mut m, 2, 1, "e2e4").unwrap();
        // Board B White (seat 2, team 1) lost on time.
        let res = m.result.clone().unwrap();
        assert_eq!((res.team, res.board, res.reason.as_str()), (Some(0), 1, "time"));
    }
}
