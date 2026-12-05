//! Optional LAN multiplayer (OFF by default; the user turns it on in Settings).
//!
//! Two ChessForge instances on the same local network play peer to peer over a
//! single TCP connection: no servers, no internet, no telemetry. Only private,
//! loopback and link-local IP literals are accepted (no host names, so not even
//! a DNS lookup leaves the machine), and the host refuses any other peer.
//!
//! Both sides run the full rules core and check every move. The host's clock is
//! the authority: it charges both players, adjudicates flags and sends the guest
//! the times after each move. Game-ending events carry the ply they happened at,
//! so a move still in flight when the game ended is dropped on both sides.
//!
//! Protocol: one JSON object per line (`Msg`), at most 64 KB per line.
use crate::app::{clock_after_move, game_view, interrupt, lock, maybe_record, now_ms, rules_with_layout, settle_clock, validate_tc, GameView, Inner, Seat, Session};
use crate::clock::{Clock, TimeControl};
use crate::core::game::{Game, Outcome};
use crate::core::notation::to_fen;
use crate::core::rules::Rules;
use crate::engines::styles::Rng;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 47800;
const PROTO: u32 = 1;
const APP: &str = "ChessForge";
const MAX_LINE: usize = 64 * 1024;
const HANDSHAKE: Duration = Duration::from_secs(10);

/// Events to the UI: "lan" (LanStatus) and "lan-view" (GameView).
pub type Emit = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Msg {
    /// `watch`: join as a spectator.
    Hello {
        app: String,
        proto: u32,
        name: String,
        #[serde(default)]
        watch: bool,
    },
    Start { board_id: String, layout: Option<Vec<String>>, fen: Option<String>, time_control: Option<TimeControl>, guest_team: u8, host_name: String },
    /// `ply` = moves played before this one. The host adds the clocks after the move.
    Move { ply: usize, uci: String, clock: Option<Vec<i64>> },
    /// Host → guest: the clocks after the guest's move `ply`.
    Clock { ply: usize, remaining: Vec<i64> },
    Resign { team: u8, ply: usize },
    /// Host → guest: `team`'s flag fell with `ply` moves played.
    Timeout { team: u8, ply: usize, remaining: Vec<i64> },
    Bye { reason: String },
    Chat { text: String, quick: Option<String>, ts: u64 },
    /// A draw offer or a takeback request ("draw" / "takeback") made with `ply` moves played.
    Offer { kind: String, ply: usize },
    Answer { kind: String, accept: bool, ply: usize },
    /// Host → spectators: the whole game so far, then live events.
    Spectate { board_id: String, layout: Option<Vec<String>>, fen: Option<String>, time_control: Option<TimeControl>, moves: Vec<String>, white: String, black: String, clock: Option<Vec<i64>> },
    /// Host → spectators: an agreed takeback (now `ply` moves) / an agreed draw.
    Undo { ply: usize },
    Agreed { ply: usize },
    /// A reaction shown over the board (one of `EMOTES`).
    Emote { code: String },
    /// Voice chat set-up between the two players (WebRTC offer / answer / ice / hangup).
    /// The audio itself flows directly between the two computers, never through here.
    Signal { kind: String, data: String },
}

/// The reactions a player can send (anything else is dropped).
pub const EMOTES: [&str; 10] = ["gg", "wow", "oops", "think", "laugh", "fire", "clap", "hello", "thanks", "sad"];
const SIGNAL_KINDS: [&str; 4] = ["offer", "answer", "ice", "hangup"];
const MAX_SIGNAL: usize = 16 * 1024;

/// Send a reaction to the other player.
pub fn local_emote(s: &mut Session, code: &str) -> Result<(), String> {
    if !EMOTES.contains(&code) {
        return Err("unknown reaction".into());
    }
    if s.lan.as_ref().is_none_or(|l| l.spectator) {
        return Err("reactions are for the two players of a LAN game".into());
    }
    send(s, &Msg::Emote { code: code.into() });
    Ok(())
}

/// Send one voice set-up message to the other player.
pub fn local_signal(s: &mut Session, kind: &str, data: &str) -> Result<(), String> {
    if !SIGNAL_KINDS.contains(&kind) || data.len() > MAX_SIGNAL {
        return Err("bad voice message".into());
    }
    if s.lan.as_ref().is_none_or(|l| l.spectator) {
        return Err("voice is for the two players of a LAN game".into());
    }
    send(s, &Msg::Signal { kind: kind.into(), data: data.into() });
    Ok(())
}

/// An offer waiting for an answer; `mine` = this computer asked.
#[derive(Debug, Clone)]
struct Pending {
    kind: String,
    mine: bool,
    ply: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub kind: String,
    pub mine: bool,
}

const MAX_WATCHERS: usize = 8;

/// The live connection of the session's LAN game.
pub struct LanLink {
    pub id: u64,
    pub host: bool,
    /// The team this computer plays.
    pub me: u8,
    pub peer: String,
    my_name: String,
    board_id: String,
    tc: Option<TimeControl>,
    out: TcpStream,
    /// This computer only watches (it cannot move, resign, offer or chat).
    pub spectator: bool,
    pending: Option<Pending>,
    /// Host: spectators' connections (write-only).
    watchers: Vec<TcpStream>,
}

impl LanLink {
    pub fn my_name(&self) -> &str {
        &self.my_name
    }

    fn send(&mut self, m: &Msg) -> Result<(), String> {
        let mut line = serde_json::to_string(m).map_err(|e| e.to_string())?;
        line.push('\n');
        self.out.write_all(line.as_bytes()).map_err(|_| "the other player disconnected".to_string())
    }

    /// Host: send to every spectator, dropping the ones that went away.
    fn to_watchers(&mut self, m: &Msg) {
        if self.watchers.is_empty() {
            return;
        }
        let line = format!("{}\n", serde_json::to_string(m).unwrap_or_default());
        self.watchers.retain_mut(|w| w.write_all(line.as_bytes()).is_ok());
    }

    /// Say goodbye to the peer and the spectators and close everything.
    fn close(&mut self, reason: &str) {
        let bye = Msg::Bye { reason: reason.into() };
        let _ = self.send(&bye);
        self.to_watchers(&bye);
        let _ = self.out.shutdown(Shutdown::Both);
        for w in &self.watchers {
            let _ = w.shutdown(Shutdown::Both);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanStatus {
    /// "off", "hosting" (waiting for a guest), "joining" or "connected".
    pub state: &'static str,
    /// This computer's local IP addresses (shown while hosting).
    pub addresses: Vec<String>,
    pub port: u16,
    pub peer: Option<String>,
    pub host: bool,
    pub team: Option<u8>,
    pub error: Option<String>,
    pub spectator: bool,
    /// Host: how many spectators are watching.
    pub watchers: usize,
    /// A draw offer / takeback request waiting for an answer.
    pub offer: Option<OfferView>,
}

impl Default for LanStatus {
    fn default() -> Self {
        LanStatus { state: "off", addresses: vec![], port: DEFAULT_PORT, peer: None, host: false, team: None, error: None, spectator: false, watchers: 0, offer: None }
    }
}

#[derive(Default)]
pub struct LanCtl {
    status: LanStatus,
    /// Where status changes go (set by the first host/join; the UI listens).
    emit: Option<Emit>,
    /// While hosting: stop flag and the port to poke so `accept` wakes up.
    waiting: Option<(Arc<AtomicBool>, u16)>,
    seq: u64,
}

pub struct HostConfig {
    pub board_id: String,
    /// The host's team; None = random.
    pub team: Option<u8>,
    pub name: String,
    pub port: u16,
    pub time_control: Option<TimeControl>,
}

/// Addresses that stay inside the local network.
pub fn allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            let s0 = v.segments()[0];
            v.is_loopback() || (s0 & 0xfe00) == 0xfc00 || (s0 & 0xffc0) == 0xfe80 || v.to_ipv4_mapped().is_some_and(|x| allowed(IpAddr::V4(x)))
        }
    }
}

/// "192.168.1.20" or "192.168.1.20:47800" (IP literals only: no DNS).
pub fn parse_addr(s: &str) -> Result<SocketAddr, String> {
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

/// This computer's LAN addresses. A connected UDP socket only asks the OS which
/// interface routes to a private address; no packet is sent.
pub(crate) fn local_addresses() -> Vec<String> {
    let mut out = Vec::new();
    for probe in ["192.168.0.1:9", "10.0.0.1:9", "172.16.0.1:9"] {
        let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { continue };
        if sock.connect(probe).is_err() {
            continue;
        }
        if let Ok(a) = sock.local_addr() {
            let ip = a.ip();
            if allowed(ip) && !ip.is_loopback() && !out.contains(&ip.to_string()) {
                out.push(ip.to_string());
            }
        }
    }
    out
}

fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
    if n.is_empty() { "?".into() } else { n }
}

pub(crate) fn ensure_enabled(inner: &Inner) -> Result<(), String> {
    if lock(&inner.db).get("lanEnabled").as_deref() == Some("true") { Ok(()) } else { Err("LAN play is turned off".into()) }
}

pub fn status(inner: &Inner) -> LanStatus {
    lock(&inner.lan).status.clone()
}

/// Store the status and tell the UI (every change, whatever caused it).
fn set_status(inner: &Inner, st: LanStatus) -> LanStatus {
    let emit = {
        let mut c = lock(&inner.lan);
        c.status = st.clone();
        c.emit.clone()
    };
    if let Some(e) = emit {
        e("lan", serde_json::to_value(&st).unwrap_or_default());
    }
    st
}

fn emit_view(emit: &Emit, v: &GameView) {
    emit("lan-view", serde_json::to_value(v).unwrap_or_default());
}

// ---------------- reading lines ----------------

enum Incoming {
    Msg(Msg),
    /// Read timeout: nothing arrived.
    Idle,
    Closed(String),
}

struct Lines {
    r: BufReader<TcpStream>,
    buf: Vec<u8>,
}

impl Lines {
    fn new(s: TcpStream) -> Lines {
        Lines { r: BufReader::new(s), buf: Vec::new() }
    }

    fn next(&mut self, timeout: Duration) -> Incoming {
        let _ = self.r.get_ref().set_read_timeout(Some(timeout));
        loop {
            let room = (MAX_LINE + 1).saturating_sub(self.buf.len()) as u64;
            // A partial line stays in `buf` across timeouts (read_until keeps what it read).
            match (&mut self.r).take(room).read_until(b'\n', &mut self.buf) {
                Ok(0) => return Incoming::Closed("the other player disconnected".into()),
                Ok(_) if self.buf.ends_with(b"\n") => {
                    let line = std::mem::take(&mut self.buf);
                    return match serde_json::from_slice::<Msg>(&line) {
                        Ok(m) => Incoming::Msg(m),
                        Err(_) => Incoming::Closed("the other computer is not running a compatible ChessForge".into()),
                    };
                }
                Ok(_) if self.buf.len() > MAX_LINE => return Incoming::Closed("the other computer is not running a compatible ChessForge".into()),
                Ok(_) => continue,
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Incoming::Idle,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Incoming::Closed("the other player disconnected".into()),
            }
        }
    }
}

fn prepare(stream: &TcpStream) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
}

// ---------------- starting a game ----------------

/// Put a LAN game into the session: this computer plays `link.me`.
fn install(inner: &Inner, s: &mut Session, rules: Arc<Rules>, link: LanLink) {
    interrupt(inner, s);
    let mut seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    seats[1 - link.me as usize] = Seat { human: false, engine: None, remote: Some(link.peer.clone()), partner: None };
    s.clock = link.tc.map(|tc| Clock::new(tc, 2));
    s.trainer = None;
    s.game = Game::new(rules);
    s.seats = seats;
    s.recorded = false;
    s.notes.clear();
    s.lan = Some(link);
}

/// Host: draw a fresh game (Chess960 gets a new layout), tell the guest, install it.
fn host_start(inner: &Inner, s: &mut Session, mut link: LanLink, guest_team: u8) -> Result<(), String> {
    let rules = inner.rules_for_new_game(&link.board_id)?;
    let start = Msg::Start {
        board_id: link.board_id.clone(),
        layout: rules.board.random_back_rank.then(|| rules.board.layout.clone()),
        fen: to_fen(&rules, &rules.start),
        time_control: link.tc,
        guest_team,
        host_name: link.my_name.clone(),
    };
    link.me = 1 - guest_team;
    link.send(&start)?;
    install(inner, s, rules, link);
    Ok(())
}

/// Guest: rebuild the host's board and starting position, refusing any mismatch.
fn guest_start(inner: &Inner, s: &mut Session, mut link: LanLink, start: Msg) -> Result<(), String> {
    let Msg::Start { board_id, layout, fen, time_control, guest_team, host_name } = start else { return Err("the LAN game went out of sync".into()) };
    let rules = rules_with_layout(inner, &board_id, &layout).map_err(|_| "this board is not installed on both computers".to_string())?;
    if rules.n_teams() != 2 || guest_team > 1 {
        return Err("LAN games need a 2-player board".into());
    }
    if fen != to_fen(&rules, &rules.start) {
        return Err("the two computers have different versions of this board".into());
    }
    if let Some(tc) = &time_control {
        validate_tc(tc)?;
    }
    link.me = guest_team;
    link.peer = clean_name(&host_name);
    link.board_id = board_id;
    link.tc = time_control;
    install(inner, s, rules, link);
    Ok(())
}

fn connected_status(link: &LanLink, port: u16) -> LanStatus {
    LanStatus {
        state: "connected",
        port,
        peer: Some(link.peer.clone()),
        host: link.host,
        team: (!link.spectator).then_some(link.me),
        spectator: link.spectator,
        watchers: link.watchers.len(),
        offer: link.pending.as_ref().map(|p| OfferView { kind: p.kind.clone(), mine: p.mine }),
        ..Default::default()
    }
}

/// Refresh the shown status from the session's link (offers, spectators).
fn refresh_status(inner: &Inner, s: &Session) {
    if let Some(l) = s.lan.as_ref() {
        let port = lock(&inner.lan).status.port;
        set_status(inner, connected_status(l, port));
    }
}

/// Host: stop accepting connections (the game ended or was left).
fn stop_listening(inner: &Inner) {
    let waiting = lock(&inner.lan).waiting.take();
    if let Some((stop, port)) = waiting {
        stop.store(true, Ordering::Relaxed);
        // Wake the blocking accept so the hosting thread ends.
        let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1));
    }
}

/// The current game for spectators: start position, every move, names, clocks.
fn snapshot(s: &Session) -> Option<Msg> {
    let l = s.lan.as_ref()?;
    let r = &s.game.rules;
    let names: Vec<String> = s.seats.iter().map(|x| x.remote.clone().unwrap_or_else(|| l.my_name.clone())).collect();
    Some(Msg::Spectate {
        board_id: l.board_id.clone(),
        layout: r.board.random_back_rank.then(|| r.board.layout.clone()),
        fen: to_fen(r, &r.start),
        time_control: l.tc,
        moves: s.game.moves.iter().map(|m| m.uci.clone()).collect(),
        white: names.first().cloned().unwrap_or_default(),
        black: names.get(1).cloned().unwrap_or_default(),
        clock: clocks(s),
    })
}

/// Spectator: rebuild the host's game from a snapshot (every move checked).
fn watch_start(inner: &Inner, s: &mut Session, mut link: LanLink, m: Msg) -> Result<(), String> {
    let Msg::Spectate { board_id, layout, fen, time_control, moves, white, black, clock } = m else { return Err("the LAN game went out of sync".into()) };
    let rules = rules_with_layout(inner, &board_id, &layout).map_err(|_| "this board is not installed on both computers".to_string())?;
    if rules.n_teams() != 2 {
        return Err("LAN games need a 2-player board".into());
    }
    if fen != to_fen(&rules, &rules.start) {
        return Err("the two computers have different versions of this board".into());
    }
    if let Some(tc) = &time_control {
        validate_tc(tc)?;
    }
    let mut g = Game::new(rules);
    for u in moves.iter().take(2_000) {
        g.play_uci(u).map_err(|_| "the LAN game went out of sync".to_string())?;
    }
    interrupt(inner, s);
    let now = now_ms();
    s.clock = time_control.map(|tc| {
        let mut c = Clock::new(tc, 2);
        if !g.moves.is_empty() && g.outcome() == Outcome::Ongoing {
            c.restart(g.current().side as usize, now);
        }
        if let Some(r) = &clock {
            c.sync(r, now);
        }
        c
    });
    let (w, b) = (clean_name(&white), clean_name(&black));
    link.peer = format!("{} – {}", w, b);
    link.board_id = board_id;
    link.tc = time_control;
    link.spectator = true;
    s.seats = vec![Seat { human: false, engine: None, remote: Some(w), partner: None }, Seat { human: false, engine: None, remote: Some(b), partner: None }];
    s.game = g;
    s.trainer = None;
    s.recorded = true; // spectators do not store other people's games
    s.lan = Some(link);
    Ok(())
}

/// Host: a spectator connects while a game is on.
fn add_watcher(inner: &Inner, stream: TcpStream, id: u64) -> Result<(), String> {
    prepare(&stream);
    let mut lines = Lines::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut out = stream;
    let bye = |out: &mut TcpStream, reason: &str| {
        let _ = out.write_all(format!("{}\n", serde_json::json!({ "t": "bye", "reason": reason })).as_bytes());
    };
    let Incoming::Msg(Msg::Hello { app, proto, watch, .. }) = lines.next(HANDSHAKE) else { return Err("no hello".into()) };
    if app != APP || proto != PROTO {
        bye(&mut out, "the other computer is not running a compatible ChessForge");
        return Err("incompatible peer".into());
    }
    if !watch {
        bye(&mut out, "this game already has two players");
        return Err("a third player".into());
    }
    let mut s = lock(&inner.session);
    let Some(snap) = snapshot(&s).filter(|_| s.lan.as_ref().is_some_and(|l| l.id == id)) else { return Err("no game".into()) };
    let l = s.lan.as_mut().expect("checked");
    if l.watchers.len() >= MAX_WATCHERS {
        bye(&mut out, "too many spectators");
        return Err("full".into());
    }
    out.write_all(format!("{}\n", serde_json::to_string(&snap).unwrap_or_default()).as_bytes()).map_err(|e| e.to_string())?;
    l.watchers.push(out);
    refresh_status(inner, &s);
    Ok(())
}

// ---------------- host ----------------

/// Open the port and wait for one guest in the background.
pub fn host(inner: &Arc<Inner>, cfg: HostConfig, emit: Emit) -> Result<LanStatus, String> {
    ensure_enabled(inner)?;
    leave(inner, "the other player left the game");
    let rules = inner.rules_for_new_game(&cfg.board_id)?;
    if rules.n_teams() != 2 || cfg.team.is_some_and(|t| t > 1) {
        return Err("LAN games need a 2-player board".into());
    }
    if rules.board.bughouse {
        return Err(crate::app::BUGHOUSE_LAN.into());
    }
    if let Some(tc) = &cfg.time_control {
        validate_tc(tc)?;
    }
    let listener = TcpListener::bind(("0.0.0.0", cfg.port)).map_err(|e| {
        eprintln!("LAN: bind {}: {}", cfg.port, e);
        "could not open the LAN port (is it in use?)".to_string()
    })?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let id = {
        let mut c = lock(&inner.lan);
        c.seq += 1;
        c.waiting = Some((stop.clone(), port));
        c.emit = Some(emit.clone());
        c.seq
    };
    let st = set_status(inner, LanStatus { state: "hosting", addresses: local_addresses(), port, host: true, ..Default::default() });
    let inner = inner.clone();
    std::thread::spawn(move || {
        // First the opponent, then (while the game lasts) spectators.
        let mut playing = false;
        for conn in listener.incoming() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let Ok(stream) = conn else { continue };
            if !stream.peer_addr().is_ok_and(|a| allowed(a.ip())) {
                continue; // not on the local network: drop it
            }
            if playing {
                if let Err(e) = add_watcher(&inner, stream, id) {
                    eprintln!("LAN: a spectator was refused: {}", e);
                }
                continue;
            }
            match host_handshake(&inner, stream, &cfg, id) {
                Ok(lines) => {
                    let (st, view) = {
                        let s = lock(&inner.session);
                        let Some(l) = s.lan.as_ref() else { return };
                        (connected_status(l, port), game_view(&s))
                    };
                    set_status(&inner, st);
                    emit_view(&emit, &view);
                    let (i2, e2) = (inner.clone(), emit.clone());
                    std::thread::spawn(move || reader(i2, lines, id, e2));
                    playing = true;
                }
                Err(e) => eprintln!("LAN: a connection was refused: {}", e),
            }
        }
    });
    Ok(st)
}

fn host_handshake(inner: &Inner, stream: TcpStream, cfg: &HostConfig, id: u64) -> Result<Lines, String> {
    prepare(&stream);
    let mut lines = Lines::new(stream.try_clone().map_err(|e| e.to_string())?);
    let Incoming::Msg(Msg::Hello { app, proto, name, watch }) = lines.next(HANDSHAKE) else { return Err("no hello".into()) };
    let mut link = LanLink { id, host: true, me: 0, peer: clean_name(&name), my_name: clean_name(&cfg.name), board_id: cfg.board_id.clone(), tc: cfg.time_control, out: stream, spectator: false, pending: None, watchers: vec![] };
    if app != APP || proto != PROTO {
        let _ = link.send(&Msg::Bye { reason: "the other computer is not running a compatible ChessForge".into() });
        return Err("incompatible peer".into());
    }
    if watch {
        let _ = link.send(&Msg::Bye { reason: "the game has not started yet".into() });
        return Err("a spectator before the game".into());
    }
    let guest_team = match cfg.team {
        Some(t) => 1 - t,
        None => (Rng::from_time().next_u64() & 1) as u8,
    };
    let mut s = lock(&inner.session);
    // Still the current hosting attempt? (The user may have left meanwhile.)
    if lock(&inner.lan).waiting.as_ref().is_none_or(|(stop, _)| stop.load(Ordering::Relaxed)) {
        return Err("hosting was cancelled".into());
    }
    s.chat.clear();
    host_start(inner, &mut s, link, guest_team)?;
    Ok(lines)
}

// ---------------- guest ----------------

/// Connect to a host on the local network and start its game. Blocking (≤ 15 s).
pub fn join(inner: &Arc<Inner>, address: &str, name: &str, watch: bool, emit: Emit) -> Result<LanStatus, String> {
    ensure_enabled(inner)?;
    let addr = parse_addr(address)?;
    leave(inner, "the other player left the game");
    let id = {
        let mut c = lock(&inner.lan);
        c.seq += 1;
        c.emit = Some(emit.clone());
        c.seq
    };
    set_status(inner, LanStatus { state: "joining", ..Default::default() });
    let fail = |e: String| {
        set_status(inner, LanStatus { error: Some(e.clone()), ..Default::default() });
        e
    };
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| {
        eprintln!("LAN: connect {}: {}", addr, e);
        fail("could not reach the host".into())
    })?;
    prepare(&stream);
    let mut lines = Lines::new(stream.try_clone().map_err(|e| fail(e.to_string()))?);
    let mut link = LanLink { id, host: false, me: 1, peer: String::new(), my_name: clean_name(name), board_id: String::new(), tc: None, out: stream, spectator: false, pending: None, watchers: vec![] };
    link.send(&Msg::Hello { app: APP.into(), proto: PROTO, name: link.my_name.clone(), watch }).map_err(fail)?;
    let start = match lines.next(HANDSHAKE) {
        Incoming::Msg(m @ Msg::Start { .. }) if !watch => m,
        Incoming::Msg(m @ Msg::Spectate { .. }) if watch => m,
        Incoming::Msg(Msg::Bye { reason }) => return Err(fail(reason)),
        Incoming::Msg(_) | Incoming::Closed(_) | Incoming::Idle => return Err(fail("the host did not answer".into())),
    };
    let (st, view) = {
        let mut s = lock(&inner.session);
        let mut out = link.out.try_clone().map_err(|e| fail(e.to_string()))?;
        s.chat.clear();
        let started = if watch { watch_start(inner, &mut s, link, start) } else { guest_start(inner, &mut s, link, start) };
        if let Err(e) = started {
            let _ = out.write_all(format!("{}\n", serde_json::json!({ "t": "bye", "reason": e })).as_bytes());
            return Err(fail(e));
        }
        let l = s.lan.as_ref().expect("installed");
        (connected_status(l, addr.port()), game_view(&s))
    };
    set_status(inner, st.clone());
    emit_view(&emit, &view);
    let inner = inner.clone();
    std::thread::spawn(move || reader(inner, lines, id, emit));
    Ok(st)
}

// ---------------- the running game ----------------

/// Until the link closes: apply the peer's messages, and (host) adjudicate flags
/// on time, by sleeping in `read` exactly until the running clock would fall.
fn reader(inner: Arc<Inner>, mut lines: Lines, id: u64, emit: Emit) {
    // At most one reaction every half second reaches the screen.
    let mut last_emote = 0u64;
    loop {
        let wait = {
            let s = lock(&inner.session);
            let Some(l) = s.lan.as_ref().filter(|l| l.id == id) else { return };
            let left = if l.host {
                s.clock.as_ref().and_then(|c| {
                    let v = c.view(now_ms());
                    v.running.map(|t| v.remaining[t])
                })
            } else {
                None
            };
            Duration::from_millis(left.map_or(5_000, |ms| (ms.max(0) as u64 + 5).clamp(20, 5_000)))
        };
        match lines.next(wait) {
            Incoming::Idle => {
                let mut s = lock(&inner.session);
                if s.lan.as_ref().map(|l| l.id) != Some(id) {
                    return;
                }
                let before = s.game.outcome() == Outcome::Ongoing;
                settle_clock(&inner, &mut s);
                if before && s.game.outcome() != Outcome::Ongoing {
                    let v = game_view(&s);
                    drop(s);
                    emit_view(&emit, &v);
                }
            }
            Incoming::Msg(Msg::Chat { text, quick, ts }) => {
                let mut s = lock(&inner.session);
                let Some(l) = s.lan.as_ref().filter(|l| l.id == id && !l.spectator) else { continue };
                // The sender is always the peer, whatever the message claims.
                if let Ok(mut m) = crate::chat::make(Some(1 - l.me), &l.peer.clone(), &text, quick.as_deref()) {
                    m.ts = ts.min(crate::chat::now_secs() + 60);
                    crate::chat::push(&mut s.chat, m);
                    let log = s.chat.clone();
                    drop(s);
                    emit("chat", serde_json::to_value(&log).unwrap_or_default());
                }
            }
            Incoming::Msg(Msg::Emote { code }) => {
                let s = lock(&inner.session);
                let Some(l) = s.lan.as_ref().filter(|l| l.id == id && !l.spectator) else { continue };
                let peer = l.peer.clone();
                drop(s);
                if EMOTES.contains(&code.as_str()) && now_ms() >= last_emote + 500 {
                    last_emote = now_ms();
                    emit("lan-emote", serde_json::json!({ "code": code, "from": peer }));
                }
            }
            Incoming::Msg(Msg::Signal { kind, data }) => {
                let s = lock(&inner.session);
                if s.lan.as_ref().filter(|l| l.id == id && !l.spectator).is_none() {
                    continue;
                }
                drop(s);
                if SIGNAL_KINDS.contains(&kind.as_str()) && data.len() <= MAX_SIGNAL {
                    emit("lan-signal", serde_json::json!({ "kind": kind, "data": data }));
                }
            }
            Incoming::Msg(m) => {
                let mut s = lock(&inner.session);
                if s.lan.as_ref().map(|l| l.id) != Some(id) {
                    return;
                }
                let watching = s.lan.as_ref().is_some_and(|l| l.spectator);
                let r = if watching { apply_watch(&inner, &mut s, m) } else { apply(&inner, &mut s, m) };
                match r {
                    Ok(None) => {
                        let v = game_view(&s);
                        drop(s);
                        emit_view(&emit, &v);
                    }
                    Ok(Some(reason)) => {
                        drop(s);
                        disconnect(&inner, id, &reason, false, &emit);
                        return;
                    }
                    Err(e) => {
                        drop(s);
                        disconnect(&inner, id, &e, true, &emit);
                        return;
                    }
                }
            }
            Incoming::Closed(why) => {
                disconnect(&inner, id, &why, false, &emit);
                return;
            }
        }
    }
}

fn clocks(s: &Session) -> Option<Vec<i64>> {
    s.clock.as_ref().map(|c| c.view(now_ms()).remaining)
}

/// Apply one message from the peer. Ok(Some(reason)) = the peer said goodbye.
fn apply(inner: &Inner, s: &mut Session, m: Msg) -> Result<Option<String>, String> {
    let (host, me) = s.lan.as_ref().map(|l| (l.host, l.me)).ok_or("the LAN game went out of sync")?;
    let them = 1 - me;
    let tip = s.game.positions.len() - 1;
    match m {
        Msg::Move { ply, uci, clock } => {
            s.game.goto(tip);
            settle_clock(inner, s);
            if s.game.outcome() != Outcome::Ongoing {
                return Ok(None); // the game ended before this move arrived (the peer is told separately)
            }
            if ply != tip || s.game.current().side != them {
                return Err("the LAN game went out of sync".into());
            }
            s.game.play_uci(&uci).map_err(|_| "the other player sent an illegal move".to_string())?;
            clock_after_move(s, them as usize);
            cancel_offer(inner, s);
            if host {
                let remaining = clocks(s);
                if let Some(r) = &remaining {
                    send(s, &Msg::Clock { ply: ply + 1, remaining: r.clone() });
                }
                watch(s, &Msg::Move { ply, uci, clock: remaining });
            } else if let (Some(c), Some(r)) = (s.clock.as_mut(), clock) {
                c.sync(&r, now_ms());
            }
        }
        Msg::Offer { kind, ply } => {
            let last_was_theirs = s.game.moves.last().is_some_and(|m| m.team == them);
            let ok = ply == tip
                && s.game.outcome() == Outcome::Ongoing
                && s.lan.as_ref().is_some_and(|l| l.pending.is_none())
                && (kind == "draw" || (kind == "takeback" && last_was_theirs));
            if ok {
                if let Some(l) = s.lan.as_mut() {
                    l.pending = Some(Pending { kind, mine: false, ply });
                }
            } else {
                send(s, &Msg::Answer { kind, accept: false, ply });
            }
            refresh_status(inner, s);
            return Ok(None);
        }
        Msg::Answer { kind, accept, ply } => {
            let matches = s.lan.as_ref().and_then(|l| l.pending.as_ref()).is_some_and(|p| p.mine && p.kind == kind && p.ply == ply);
            if matches {
                if let Some(l) = s.lan.as_mut() {
                    l.pending = None;
                }
                if accept {
                    settle_offer(inner, s, &kind, ply)?;
                }
                refresh_status(inner, s);
            }
            return Ok(None);
        }
        Msg::Clock { ply, remaining } if !host => {
            if ply == tip {
                if let Some(c) = s.clock.as_mut() {
                    c.sync(&remaining, now_ms());
                }
            }
        }
        Msg::Resign { team, ply } if team == them && ply <= tip => {
            s.game.goto(ply);
            if s.game.outcome() == Outcome::Ongoing {
                s.game.resign(team);
                if let Some(c) = s.clock.as_mut() {
                    c.finish(now_ms());
                }
                watch(s, &Msg::Resign { team, ply });
            } else {
                s.game.goto(tip);
            }
            cancel_offer(inner, s);
        }
        Msg::Timeout { team, ply, remaining } if !host && team < 2 && ply <= tip => {
            s.game.goto(ply);
            if s.game.outcome() == Outcome::Ongoing {
                s.game.timeout(team);
                if let Some(c) = s.clock.as_mut() {
                    c.finish(now_ms());
                    c.sync(&remaining, now_ms());
                }
            } else {
                s.game.goto(tip);
            }
        }
        m @ Msg::Start { .. } if !host => {
            let link = s.lan.take().ok_or("the LAN game went out of sync")?;
            guest_start(inner, s, link, m)?;
            return Ok(None);
        }
        Msg::Bye { reason } => {
            eprintln!("LAN: the other player left: {}", reason);
            return Ok(Some("the other player left the game".into()));
        }
        _ => return Err("the LAN game went out of sync".into()),
    }
    s.recorded = false;
    maybe_record(inner, s);
    Ok(None)
}

/// Host: forward an event to the spectators.
fn watch(s: &mut Session, m: &Msg) {
    if let Some(l) = s.lan.as_mut().filter(|l| l.host) {
        l.to_watchers(m);
    }
}

fn cancel_offer(inner: &Inner, s: &mut Session) {
    if s.lan.as_mut().and_then(|l| l.pending.take()).is_some() {
        refresh_status(inner, s);
    }
}

/// Carry out an agreed draw or takeback (both computers do this).
fn settle_offer(inner: &Inner, s: &mut Session, kind: &str, ply: usize) -> Result<(), String> {
    let tip = s.game.positions.len() - 1;
    if ply != tip || s.game.outcome() != Outcome::Ongoing {
        return Err("the LAN game went out of sync".into());
    }
    s.game.goto(tip);
    let host = s.lan.as_ref().is_some_and(|l| l.host);
    match kind {
        "draw" => {
            s.game.adjudicate_draw("agreement");
            if let Some(c) = s.clock.as_mut() {
                c.finish(now_ms());
            }
            s.recorded = false;
            maybe_record(inner, s);
            watch(s, &Msg::Agreed { ply });
        }
        "takeback" => {
            s.game.undo_last();
            let side = s.game.current().side as usize;
            if let Some(c) = s.clock.as_mut() {
                c.restart(side, now_ms());
            }
            let ply = s.game.positions.len() - 1;
            watch(s, &Msg::Undo { ply });
            if host {
                if let Some(remaining) = clocks(s) {
                    send(s, &Msg::Clock { ply, remaining: remaining.clone() });
                    watch(s, &Msg::Clock { ply, remaining });
                }
            }
        }
        _ => return Err("the LAN game went out of sync".into()),
    }
    Ok(())
}

/// Spectator: apply the host's events to the replica (every move checked).
fn apply_watch(inner: &Inner, s: &mut Session, m: Msg) -> Result<Option<String>, String> {
    let tip = s.game.positions.len() - 1;
    let now = now_ms();
    match m {
        Msg::Move { ply, uci, clock } => {
            if ply != tip {
                return Err("the LAN game went out of sync".into());
            }
            s.game.goto(tip);
            let side = s.game.current().side as usize;
            s.game.play_uci(&uci).map_err(|_| "the LAN game went out of sync".to_string())?;
            clock_after_move(s, side);
            if let (Some(c), Some(r)) = (s.clock.as_mut(), clock) {
                c.sync(&r, now);
            }
        }
        Msg::Clock { ply, remaining } if ply == tip => {
            if let Some(c) = s.clock.as_mut() {
                c.sync(&remaining, now);
            }
        }
        Msg::Resign { team, ply } if team < 2 && ply <= tip => {
            s.game.goto(ply);
            s.game.resign(team);
            if let Some(c) = s.clock.as_mut() {
                c.finish(now);
            }
        }
        Msg::Timeout { team, ply, remaining } if team < 2 && ply <= tip => {
            s.game.goto(ply);
            s.game.timeout(team);
            if let Some(c) = s.clock.as_mut() {
                c.finish(now);
                c.sync(&remaining, now);
            }
        }
        Msg::Undo { ply } if ply + 1 == tip => {
            s.game.goto(tip);
            s.game.undo_last();
            let side = s.game.current().side as usize;
            if let Some(c) = s.clock.as_mut() {
                c.restart(side, now);
            }
        }
        Msg::Agreed { ply } if ply <= tip => {
            s.game.goto(ply);
            s.game.adjudicate_draw("agreement");
            if let Some(c) = s.clock.as_mut() {
                c.finish(now);
            }
        }
        m @ Msg::Spectate { .. } => {
            let link = s.lan.take().ok_or("the LAN game went out of sync")?;
            watch_start(inner, s, link, m)?;
        }
        Msg::Bye { .. } => return Ok(Some("the game you were watching ended".into())),
        _ => {}
    }
    s.recorded = true;
    Ok(None)
}

fn send(s: &mut Session, m: &Msg) {
    if let Some(l) = s.lan.as_mut() {
        // A broken link is noticed (and reported) by the reader thread.
        let _ = l.send(m);
    }
}

/// The link is gone: the game stays on the board to study, with both sides
/// local, no clock, and it is not saved as a finished game.
fn orphan(s: &mut Session) {
    for seat in s.seats.iter_mut().filter(|x| x.remote.is_some()) {
        *seat = Seat { human: true, engine: None, remote: None, partner: None };
    }
    s.clock = None;
    s.recorded = true;
}

/// End the link: optionally say goodbye, leave the game to study, tell the UI.
fn disconnect(inner: &Inner, id: u64, reason: &str, bye: bool, emit: &Emit) {
    let (mut link, view) = {
        let mut s = lock(&inner.session);
        if s.lan.as_ref().map(|l| l.id) != Some(id) {
            return;
        }
        let link = s.lan.take().expect("checked");
        orphan(&mut s);
        (link, game_view(&s))
    };
    set_status(inner, LanStatus { error: Some(reason.into()), ..Default::default() });
    if bye {
        link.close(reason);
    } else {
        link.to_watchers(&Msg::Bye { reason: reason.into() });
        let _ = link.out.shutdown(Shutdown::Both);
    }
    stop_listening(inner);
    emit_view(emit, &view);
}

// ---------------- hooks for the app's commands ----------------

/// After a local move was applied: tell the peer (the host adds the clocks).
pub fn local_move(inner: &Inner, s: &mut Session, ply: usize, uci: &str) {
    let Some(host) = s.lan.as_ref().map(|l| l.host) else { return };
    let clock = if host { clocks(s) } else { None };
    cancel_offer(inner, s);
    send(s, &Msg::Move { ply, uci: uci.into(), clock: clock.clone() });
    watch(s, &Msg::Move { ply, uci: uci.into(), clock });
}

/// Offer a draw or ask to take back your last move.
pub fn offer(inner: &Inner, s: &mut Session, kind: &str) -> Result<(), String> {
    let tip = s.game.positions.len() - 1;
    let l = s.lan.as_ref().ok_or("there is no LAN game")?;
    if l.spectator {
        return Err("spectators can only watch".into());
    }
    if kind != "draw" && kind != "takeback" {
        return Err("the LAN game went out of sync".into());
    }
    if s.game.outcome() != Outcome::Ongoing {
        return Err("game is over".into());
    }
    if l.pending.is_some() {
        return Err("an offer is already waiting for an answer".into());
    }
    if kind == "takeback" && s.game.moves.last().map(|m| m.team) != Some(l.me) {
        return Err("you can only take back your own last move".into());
    }
    if let Some(l) = s.lan.as_mut() {
        l.pending = Some(Pending { kind: kind.into(), mine: true, ply: tip });
    }
    send(s, &Msg::Offer { kind: kind.into(), ply: tip });
    refresh_status(inner, s);
    Ok(())
}

/// Answer the other player's offer.
pub fn answer(inner: &Inner, s: &mut Session, accept: bool) -> Result<(), String> {
    let p = s.lan.as_mut().and_then(|l| l.pending.take_if(|p| !p.mine)).ok_or("there is no offer to answer")?;
    if accept {
        settle_offer(inner, s, &p.kind, p.ply)?;
    }
    send(s, &Msg::Answer { kind: p.kind, accept, ply: p.ply });
    refresh_status(inner, s);
    Ok(())
}

pub fn is_spectator(s: &Session) -> bool {
    s.lan.as_ref().is_some_and(|l| l.spectator)
}

pub fn local_chat(s: &mut Session, m: &crate::chat::ChatMsg) {
    send(s, &Msg::Chat { text: m.text.clone(), quick: m.quick.clone(), ts: m.ts });
}

pub fn local_resign(s: &mut Session, team: u8, ply: usize) {
    send(s, &Msg::Resign { team, ply });
    watch(s, &Msg::Resign { team, ply });
}

/// Host: a flag fell (found by `settle_clock`).
pub fn local_timeout(s: &mut Session, team: u8) {
    if s.lan.as_ref().is_some_and(|l| l.host) {
        let ply = s.game.positions.len() - 1;
        let remaining = clocks(s).unwrap_or_default();
        send(s, &Msg::Timeout { team, ply, remaining: remaining.clone() });
        watch(s, &Msg::Timeout { team, ply, remaining });
    }
}

/// Host: same board and time control, colours swapped.
pub fn rematch(inner: &Inner, s: &mut Session) -> Result<(), String> {
    let link = s.lan.take().ok_or("the LAN game went out of sync")?;
    if !link.host {
        s.lan = Some(link);
        return Err("only the host can start a rematch".into());
    }
    let guest_team = link.me; // the guest takes the host's old colour
    host_start(inner, s, link, guest_team)?;
    if let Some(snap) = snapshot(s) {
        watch(s, &snap);
    }
    Ok(())
}

/// The session game is being replaced (new game, puzzle, ...): leave the LAN game.
pub fn drop_link(inner: &Inner, s: &mut Session, reason: &str) {
    if let Some(mut link) = s.lan.take() {
        link.close(reason);
        set_status(inner, LanStatus::default());
        stop_listening(inner);
    }
}

/// Stop hosting or leave the current LAN game.
pub fn leave(inner: &Inner, reason: &str) -> LanStatus {
    {
        let mut s = lock(&inner.session);
        if let Some(mut link) = s.lan.take() {
            link.close(reason);
            orphan(&mut s);
        }
    }
    stop_listening(inner);
    set_status(inner, LanStatus::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{play_local, rematch_local, Paths};
    use crate::clock::DelayKind;
    use std::sync::mpsc;

    fn instance(tag: &str, enabled: bool) -> Arc<Inner> {
        let base = std::env::temp_dir().join(format!("cf-lan-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let user_mods = base.join("mods");
        let mods = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let inner = Arc::new(Inner::new(Paths { data: base.clone(), mod_dirs: vec![mods, user_mods.clone()], user_mods }).unwrap());
        if enabled {
            lock(&inner.db).set("lanEnabled", "true").unwrap();
        }
        inner
    }

    type Rx = mpsc::Receiver<serde_json::Value>;

    /// An emitter that forwards game views (and chat logs, tagged) to a channel.
    fn views() -> (Emit, Rx) {
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        (
            Arc::new(move |ev: &str, v| {
                if ev == "lan-view" {
                    let _ = lock(&tx).send(v);
                } else if ev == "chat" {
                    let _ = lock(&tx).send(serde_json::json!({ "chat": v }));
                }
            }),
            rx,
        )
    }

    fn chat_local(inner: &Inner, name: &str, text: &str, quick: Option<&str>) -> Vec<crate::chat::ChatMsg> {
        let mut s = lock(&inner.session);
        let me = s.lan.as_ref().map(|l| l.me);
        let m = crate::chat::make(me, name, text, quick).unwrap();
        let m = crate::chat::ChatMsg { name: s.lan.as_ref().unwrap().my_name().to_string(), ..m };
        local_chat(&mut s, &m);
        crate::chat::push(&mut s.chat, m);
        s.chat.clone()
    }

    fn wait_chat(rx: &Rx, n: usize) -> Vec<serde_json::Value> {
        wait_for(rx, "chat", |v| v["chat"].as_array().is_some_and(|a| a.len() == n))["chat"].as_array().unwrap().clone()
    }

    /// Drain updates until one matches.
    fn wait_for(rx: &Rx, what: &str, ok: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        loop {
            let v = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| panic!("no LAN update: {}", what));
            if ok(&v) {
                return v;
            }
        }
    }

    fn hist(v: &serde_json::Value) -> Vec<String> {
        v["history"].as_array().unwrap().iter().map(|m| m["uci"].as_str().unwrap().to_string()).collect()
    }

    fn plies(n: usize) -> impl Fn(&serde_json::Value) -> bool {
        move |v| v["history"].as_array().unwrap().len() == n
    }

    fn connect(tag: &str, tc: Option<TimeControl>) -> (Arc<Inner>, Arc<Inner>, Rx, Rx) {
        let (h, g) = (instance(&format!("{}h", tag), true), instance(&format!("{}g", tag), true));
        let (he, hr) = views();
        let (ge, gr) = views();
        let st = host(&h, HostConfig { board_id: "standard".into(), team: Some(0), name: "Ana".into(), port: 0, time_control: tc }, he).unwrap();
        assert_eq!(st.state, "hosting");
        let st = join(&g, &format!("127.0.0.1:{}", st.port), "Luis", false, ge).unwrap();
        assert_eq!((st.state, st.team, st.peer.as_deref()), ("connected", Some(1), Some("Ana")));
        wait_for(&hr, "host sees the guest", |v| v["seats"][1]["remote"] == "Luis");
        wait_for(&gr, "guest gets the game", plies(0));
        assert_eq!(status(&h).state, "connected");
        (h, g, hr, gr)
    }

    #[test]
    fn two_instances_play_a_game_and_a_rematch() {
        let (h, g, hr, gr) = connect("play", None);
        // Nobody can move for the other side, not even in God mode.
        assert!(play_local(&g, "e2e4", false).is_err(), "the guest plays black");
        assert!(play_local(&g, "e2e4", true).is_err());
        let moves = ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"];
        for (i, mv) in moves.iter().enumerate() {
            let (me, other) = if i % 2 == 0 { (&h, &gr) } else { (&g, &hr) };
            play_local(me, mv, false).unwrap();
            let v = wait_for(other, "the move arrives", plies(i + 1));
            assert_eq!(hist(&v), moves[..=i]);
        }
        let (ho, go) = (lock(&h.session).game.outcome(), lock(&g.session).game.outcome());
        assert_eq!(ho, go);
        assert!(matches!(go, Outcome::Win { team: 0, .. }), "{:?}", go);
        // Chat both ways; the guest's claimed name is ignored (it is always the peer).
        let log = chat_local(&g, "Luis", "Good game!", Some("gg"));
        assert_eq!(log.len(), 1);
        let got = wait_chat(&hr, 1);
        assert_eq!((got[0]["name"].as_str(), got[0]["team"].as_u64(), got[0]["quick"].as_str()), (Some("Luis"), Some(1), Some("gg")));
        chat_local(&h, "whoever", "Thanks!", None);
        let got = wait_chat(&gr, 2);
        assert_eq!((got[1]["name"].as_str(), got[1]["text"].as_str()), (Some("Ana"), Some("Thanks!")));
        // Only the host starts a rematch; colours swap.
        assert!(rematch_local(&g, false).is_err());
        rematch_local(&h, false).unwrap();
        let v = wait_for(&gr, "rematch", plies(0));
        assert_eq!((v["seats"][0]["human"].as_bool(), v["seats"][1]["remote"].as_str()), (Some(true), Some("Ana")));
        play_local(&g, "d2d4", false).unwrap();
        wait_for(&hr, "the guest opens", plies(1));
        // Leaving tells the other side.
        leave(&g, "bye");
        wait_for(&hr, "the host sees the guest leave", |_| status(&h).state == "off");
        assert_eq!(status(&h).error.as_deref(), Some("the other player left the game"));
        let s = lock(&h.session);
        assert!(s.seats.iter().all(|x| x.human && x.remote.is_none()) && s.clock.is_none() && s.lan.is_none());
    }

    fn status_has(inner: &Inner, ok: impl Fn(&LanStatus) -> bool) {
        for _ in 0..200 {
            if ok(&status(inner)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("status never matched: {:?}", status(inner));
    }

    #[test]
    fn draws_and_takebacks_need_consent() {
        let (h, g, hr, gr) = connect("offers", Some(TimeControl { initial_ms: 120_000, increment_ms: 0, delay_ms: 0, delay_kind: DelayKind::None }));
        play_local(&h, "e2e4", false).unwrap();
        wait_for(&gr, "e4", plies(1));
        // Only your own last move can be taken back.
        assert!(offer(&g, &mut lock(&g.session), "takeback").is_err());
        offer(&h, &mut lock(&h.session), "takeback").unwrap();
        assert!(offer(&h, &mut lock(&h.session), "draw").is_err(), "one offer at a time");
        status_has(&g, |st| st.offer.as_ref().is_some_and(|o| o.kind == "takeback" && !o.mine));
        // Declined: nothing changes.
        answer(&g, &mut lock(&g.session), false).unwrap();
        status_has(&h, |st| st.offer.is_none());
        assert_eq!(lock(&h.session).game.moves.len(), 1);
        // Accepted: both boards go back and White is on move again, clocks in sync.
        offer(&h, &mut lock(&h.session), "takeback").unwrap();
        status_has(&g, |st| st.offer.is_some());
        answer(&g, &mut lock(&g.session), true).unwrap();
        wait_for(&hr, "takeback reaches the host", plies(0));
        assert_eq!(lock(&g.session).game.moves.len(), 0);
        assert_eq!(lock(&h.session).game.current().side, 0);
        play_local(&h, "d2d4", false).unwrap();
        wait_for(&gr, "d4 after the takeback", plies(1));
        // A move cancels a pending offer.
        offer(&h, &mut lock(&h.session), "draw").unwrap();
        status_has(&g, |st| st.offer.is_some());
        play_local(&g, "d7d5", false).unwrap();
        status_has(&g, |st| st.offer.is_none());
        status_has(&h, |st| st.offer.is_none());
        assert!(answer(&g, &mut lock(&g.session), true).is_err(), "nothing left to answer");
        // A draw by agreement ends both games the same way.
        offer(&g, &mut lock(&g.session), "draw").unwrap();
        status_has(&h, |st| st.offer.is_some());
        answer(&h, &mut lock(&h.session), true).unwrap();
        wait_for(&gr, "agreed draw", |v| v["outcome"]["type"] == "draw");
        let draw = Outcome::Draw { reason: "agreement".into() };
        assert_eq!((lock(&h.session).game.outcome(), lock(&g.session).game.outcome()), (draw.clone(), draw));
    }

    #[test]
    fn spectators_see_the_game_but_cannot_touch_it() {
        let (h, g, hr, gr) = connect("watch", None);
        play_local(&h, "e2e4", false).unwrap();
        wait_for(&gr, "e4", plies(1));
        play_local(&g, "c7c5", false).unwrap();
        wait_for(&hr, "c5", plies(2));
        // A third computer watches: it gets the moves so far.
        let w = instance("watchw", true);
        let (we, wr) = views();
        let port = status(&h).port;
        let st = join(&w, &format!("127.0.0.1:{}", port), "Eva", true, we).unwrap();
        assert!(st.spectator && st.team.is_none(), "{:?}", st);
        assert_eq!(hist(&wait_for(&wr, "snapshot", plies(2))), ["e2e4", "c7c5"]);
        status_has(&h, |st| st.watchers == 1);
        // Live moves from both sides reach the spectator.
        play_local(&h, "g1f3", false).unwrap();
        wait_for(&wr, "Nf3", plies(3));
        wait_for(&gr, "Nf3", plies(3));
        play_local(&g, "d7d6", false).unwrap();
        wait_for(&wr, "d6", plies(4));
        // The spectator can do nothing.
        assert!(play_local(&w, "d2d4", false).is_err());
        assert!(play_local(&w, "d2d4", true).is_err());
        assert!(offer(&w, &mut lock(&w.session), "draw").is_err());
        assert!(lock(&w.session).recorded, "spectators do not store the game");
        // A third player is refused.
        let x = instance("watchx", true);
        let (xe, _xr) = views();
        assert_eq!(join(&x, &format!("127.0.0.1:{}", port), "Max", false, xe).unwrap_err(), "this game already has two players");
        // The result reaches the spectator too.
        crate::app::resign_for_test(&g);
        let v = wait_for(&wr, "resignation", |v| v["outcome"]["type"] == "win");
        assert_eq!(v["outcome"]["team"], 0);
        // The host leaves: the spectator is told.
        leave(&h, "bye");
        status_has(&w, |st| st.state == "off" && st.error.is_some());
        drop(hr);
    }

    #[test]
    fn host_clock_rules_both_sides_and_flags_on_time() {
        let tc = TimeControl { initial_ms: 1_500, increment_ms: 100, delay_ms: 0, delay_kind: DelayKind::None };
        let (h, g, hr, gr) = connect("clock", Some(tc));
        play_local(&h, "e2e4", false).unwrap(); // the first move is not timed
        wait_for(&gr, "e4", plies(1));
        std::thread::sleep(Duration::from_millis(300));
        play_local(&g, "e7e5", false).unwrap();
        wait_for(&hr, "e5", plies(2));
        // The guest adopts the host's charge for its move (≈300 ms, + 100 increment).
        let v = wait_for(&gr, "clock sync", |v| v["clock"]["running"] == 0);
        let host_black = lock(&h.session).clock.as_ref().unwrap().view(now_ms()).remaining[1];
        let guest_black = v["clock"]["remaining"][1].as_i64().unwrap();
        assert!((guest_black - host_black).abs() <= 30, "guest {} vs host {}", guest_black, host_black);
        // At least the 300 ms slept (+100 increment); slow CI machines add scheduling time on top.
        assert!((700..=1_320).contains(&host_black), "charged {}", 1_600 - host_black);
        // White never moves again: the host's flag falls and both sides agree.
        let v = wait_for(&gr, "timeout", |v| v["outcome"]["type"] == "win");
        assert_eq!((v["outcome"]["team"].as_u64(), v["outcome"]["reason"].as_str()), (Some(1), Some("time")));
        assert_eq!(v["clock"]["remaining"][0], 0);
        assert_eq!(lock(&h.session).game.outcome(), Outcome::Win { team: 1, reason: "time".into() });
        drop(hr);
    }

    #[test]
    fn a_bad_peer_is_disconnected_and_nothing_changes() {
        let h = instance("bad", true);
        let (he, _hr) = views();
        let st = host(&h, HostConfig { board_id: "standard".into(), team: Some(0), name: "Ana".into(), port: 0, time_control: None }, he).unwrap();
        let mut raw = TcpStream::connect(("127.0.0.1", st.port)).unwrap();
        raw.write_all(b"{\"t\":\"hello\",\"app\":\"ChessForge\",\"proto\":1,\"name\":\"Mallory\"}\n").unwrap();
        let mut lines = Lines::new(raw.try_clone().unwrap());
        assert!(matches!(lines.next(HANDSHAKE), Incoming::Msg(Msg::Start { guest_team: 1, .. })));
        // Black tries to move for white.
        raw.write_all(b"{\"t\":\"move\",\"ply\":0,\"uci\":\"e2e4\",\"clock\":null}\n").unwrap();
        assert!(matches!(lines.next(HANDSHAKE), Incoming::Msg(Msg::Bye { .. })));
        assert_eq!(status(&h).error.as_deref(), Some("the LAN game went out of sync"));
        assert!(lock(&h.session).game.moves.is_empty());
    }

    #[test]
    fn lan_is_off_by_default_and_local_only() {
        let off = instance("off", false);
        let (e, _r) = views();
        let cfg = HostConfig { board_id: "standard".into(), team: None, name: "x".into(), port: 0, time_control: None };
        assert_eq!(host(&off, cfg, e.clone()).unwrap_err(), "LAN play is turned off");
        assert_eq!(join(&off, "192.168.1.20", "x", false, e).unwrap_err(), "LAN play is turned off");
        assert_eq!(parse_addr("192.168.1.20").unwrap().port(), DEFAULT_PORT);
        assert_eq!(parse_addr("10.0.0.7:5000").unwrap().port(), 5000);
        assert!(parse_addr("[fe80::1]:47800").is_ok());
        for bad in ["8.8.8.8", "1.1.1.1:47800", "example.com", "chess.local", "[2001:db8::1]:1"] {
            assert!(parse_addr(bad).is_err(), "{}", bad);
        }
        // Remote seats can only come from a LAN game.
        let seats = vec![Seat { human: true, engine: None, remote: None, partner: None }, Seat { human: false, engine: None, remote: Some("x".into()), partner: None }];
        let rules = crate::core::standard_rules();
        assert!(crate::app::validate_seats_for_test(&rules, &seats).is_err());
    }
}
