//! Tauri commands. The UI only renders and sends intents; every rule, legality
//! check, result and engine decision is made here in Rust.
use crate::clock::{Clock, ClockView, TimeControl};
use crate::core::descriptor::{CaptureEffect, RoyalRule};
use crate::core::game::{outcome_of, Game, Outcome};
use crate::engines::internal::MATE;
use crate::core::notation::{from_fen, san, to_fen};
use crate::core::setup::{self, Setup};
use crate::core::rules::{Rules, NO_SQ};
use crate::data::{Db, GameRecord, Stats, BOOK_PLIES};
use crate::engines::styles::{self, Rng, StyleInfo};
use crate::engines::{uci::UciEngine, Backend, Decision, EngineHost, EngineSpec, RankedMove, SearchInput, HUMANS_ONLY, VARIANT_NOTICE};
use crate::mods::{Catalog, ModInfo, PieceSetDesc, ThemeDesc};
use crate::review::{self as rv, Review};
use crate::tournament::{self, Runner, TournamentConfig, TournamentState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;
use tauri::{Emitter, State};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seat {
    pub human: bool,
    #[serde(default)]
    pub engine: Option<EngineSpec>,
    /// LAN opponent's name (seats created by LAN games only).
    #[serde(default)]
    pub remote: Option<String>,
    /// 2 v 2 on one board: this team's second player. The two take turns:
    /// this seat plays the team's 1st, 3rd, 5th... turn, the partner the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<Box<Seat>>,
}

/// 2 v 2: which of a team's two players has (or had) the turn at the cursor
/// (0 = the seat, 1 = its partner). An extra move stays with the same player.
pub(crate) fn partner_turn(g: &Game, team: usize) -> usize {
    let mut turns = 0;
    let mut prev = None;
    for m in &g.moves[..g.cursor] {
        if m.team as usize == team && prev != Some(team) {
            turns += 1;
        }
        prev = Some(m.team as usize);
    }
    let continuing = prev == Some(team) && g.current().side as usize == team;
    if continuing { (turns + 1) % 2 } else { turns % 2 }
}

/// The player who moves for `team` now (the partner on its turns in 2 v 2).
pub(crate) fn active_seat<'a>(s: &'a Session, team: usize) -> Option<&'a Seat> {
    let seat = s.seats.get(team)?;
    match &seat.partner {
        Some(p) if partner_turn(&s.game, team) == 1 => Some(p),
        _ => Some(seat),
    }
}

pub struct Session {
    pub game: Game,
    pub seats: Vec<Seat>,
    /// Bumped on every manual change; in-flight engine moves for an older
    /// generation are discarded (pause / god-mode override).
    pub gen: u64,
    pub god_lock: bool,
    pub recorded: bool,
    /// Chess clock for timed 2-team games (None = untimed).
    pub clock: Option<Clock>,
    /// Opening trainer: the team the human drills (the other side replies from the book).
    pub trainer: Option<u8>,
    /// Optional LAN game link (None unless the user plays over the local network).
    pub lan: Option<crate::lan::LanLink>,
    /// Chat between the people playing this game (hotseat or LAN).
    pub chat: Vec<crate::chat::ChatMsg>,
    /// Live engine banter state for this game.
    pub banter: crate::roundtable::Banter,
    /// The mover's remaining clock after each ply of the current game (timed games).
    pub move_clocks: Vec<Option<i64>>,
    /// Training modes and state for the current game.
    pub training: Training,
    /// What the board shows (blindfold / ghost pieces); kept across games.
    pub veil: crate::training::Veil,
    /// Annotations on the current game, by ply.
    pub notes: crate::core::annot::Notes,
    /// Teaching the engine: its move was taken back and this team waits for your correction.
    pub teaching: Option<u8>,
    /// Adaptive engines: their current ELO by seat (this game only).
    pub adaptive: HashMap<usize, u32>,
}

impl Session {
    /// A new game at the start position with these seats.
    pub fn fresh(rules: Arc<Rules>, seats: Vec<Seat>) -> Session {
        Session { game: Game::new(rules), seats, gen: 0, god_lock: false, recorded: false, clock: None, trainer: None, lan: None, chat: vec![], banter: Default::default(), move_clocks: vec![], training: Default::default(), veil: Default::default(), notes: Default::default(), teaching: None, adaptive: HashMap::new() }
    }
}

/// Per-game training state (reset whenever the session game is replaced).
#[derive(Default)]
pub struct Training {
    /// Opening trainer checks your moves against your repertoire, not the book.
    pub repertoire: bool,
    /// In-book moves made in this trainer session (the daily plan counts 5).
    pub trainer_hits: u32,
    /// A guided endgame is running, and whether today's plan already counted it.
    pub endgame: bool,
    pub counted: bool,
    /// An opening card being drilled ("<fen>|<team>").
    pub drill: Option<String>,
    pub guess: Option<GuessState>,
    pub calc: Option<CalcState>,
    /// A campaign level being played.
    pub campaign: Option<&'static str>,
    /// The level exam being taken.
    pub exam: Option<crate::studio::ExamState>,
}

pub struct GuessState {
    moves: Vec<String>,
    side: u8,
    idx: usize,
    score: u32,
    max: u32,
    white: String,
    black: String,
}

pub struct CalcState {
    line: Vec<String>,
    final_pos: crate::core::rules::Position,
    history: Vec<u64>,
}

/// Monotonic milliseconds for the clocks (never wall-clock time, so system clock
/// changes cannot affect a game).
pub(crate) fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// The game to offer under “Continue” on the welcome screen.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LastGame {
    board_id: String,
    /// Chess960 and other per-game layouts.
    layout: Option<Vec<String>>,
    start_fen: Option<String>,
    moves: Vec<String>,
    seats: Vec<Seat>,
    ts: u64,
}

/// Remember the session game while it is a normal game in progress.
pub(crate) fn persist_last(inner: &Inner, s: &Session) {
    let db = lock(&inner.db);
    let g = &s.game;
    // LAN games cannot be continued alone.
    if s.recorded || s.trainer.is_some() || s.lan.is_some() || g.outcome() != Outcome::Ongoing || g.moves.is_empty() {
        let _ = db.delete("lastGame");
        return;
    }
    let last = LastGame {
        board_id: g.rules.board.id.clone(),
        layout: g.rules.board.random_back_rank.then(|| g.rules.board.layout.clone()),
        start_fen: g.start_fen.clone(),
        moves: g.moves.iter().map(|m| m.uci.clone()).collect(),
        seats: s.seats.clone(),
        ts: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
    };
    if let Ok(j) = serde_json::to_string(&last) {
        let _ = db.set("lastGame", &j);
    }
}

/// Adjudicate a fallen flag. Called before every view and move.
pub(crate) fn settle_clock(inner: &Inner, s: &mut Session) {
    let lan_host = match s.lan.as_ref() {
        Some(_) if !s.game.at_tip() => {
            // A LAN game keeps running while you browse: judge the clock at the tip.
            let cur = s.game.cursor;
            s.game.goto(s.game.positions.len() - 1);
            settle_clock(inner, s);
            if s.game.outcome() == Outcome::Ongoing {
                s.game.goto(cur);
            }
            return;
        }
        Some(l) => Some(l.host),
        None => None,
    };
    let now = now_ms();
    let ongoing = s.game.at_tip() && s.game.outcome() == Outcome::Ongoing;
    let Some(c) = s.clock.as_mut() else { return };
    if !ongoing {
        c.finish(now);
        return;
    }
    if lan_host == Some(false) {
        return; // LAN guest: the host's clock adjudicates flags
    }
    if let Some(team) = c.flag(now) {
        s.game.timeout(team as u8);
        s.recorded = false;
        maybe_record(inner, s);
        crate::lan::local_timeout(s, team as u8);
    }
}

pub(crate) const BUGHOUSE_LAN: &str = "Bughouse is a 4-player LAN match (LAN → Bughouse)";

/// Clock bookkeeping after a move by `mover` was applied to the game.
pub(crate) fn clock_after_move(s: &mut Session, mover: usize) {
    let now = now_ms();
    let next = s.game.current().side as usize;
    let over = s.game.outcome() != Outcome::Ongoing;
    let ply = s.game.moves.len();
    if let Some(c) = s.clock.as_mut() {
        // The flag was checked just before the move, so this cannot fail.
        // Duck Chess: the mover's clock keeps running until the duck is placed.
        if !s.game.current().duck_due {
            let _ = c.moved(mover, next, now);
        }
        if over {
            c.finish(now);
        }
        let left = c.view(now).remaining.get(mover).copied();
        // Keep the list aligned with this game's plies (a new game overwrites it).
        s.move_clocks.truncate(ply.saturating_sub(1));
        s.move_clocks.resize(ply.saturating_sub(1), None);
        s.move_clocks.push(left);
    }
}

pub struct Paths {
    pub data: PathBuf,
    pub mod_dirs: Vec<PathBuf>,
    pub user_mods: PathBuf,
}

pub struct Inner {
    pub paths: Paths,
    pub catalog: Mutex<Catalog>,
    pub rules: Mutex<HashMap<String, Arc<Rules>>>,
    pub session: Mutex<Session>,
    /// Minimised games (multi-board view).
    pub boards: Mutex<crate::boards::Boards>,
    pub play_host: Mutex<EngineHost>,
    pub ana_host: Mutex<EngineHost>,
    pub play_stop: Mutex<Arc<AtomicBool>>,
    /// Stops the engine thinking on your time (pondering).
    pub ponder_stop: Mutex<Arc<AtomicBool>>,
    pub ana_stop: Mutex<Arc<AtomicBool>>,
    pub council_stop: Mutex<Arc<AtomicBool>>,
    pub review_stop: Mutex<Arc<AtomicBool>>,
    pub db: Arc<Mutex<Db>>,
    pub tourney: Arc<Mutex<TournamentState>>,
    pub tourney_stop: Mutex<Arc<AtomicBool>>,
    pub tourney_god: Mutex<Arc<tournament::GodCtl>>,
    pub admin: AtomicBool,
    pub lan: Mutex<crate::lan::LanCtl>,
}

pub struct AppState(pub Arc<Inner>);

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere must not brick the app: recover the data.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn default_engine() -> EngineSpec {
    serde_json::from_value(serde_json::json!({ "id": "internal", "name": "ChessForge Internal", "backend": { "type": "internal" }, "moveTimeMs": 800 })).expect("valid spec")
}

impl Inner {
    pub fn new(paths: Paths) -> Result<Inner, String> {
        std::fs::create_dir_all(&paths.data).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&paths.user_mods).map_err(|e| e.to_string())?;
        // The active local profile's database (the main one by default).
        let registry = crate::profiles::Registry::load(&paths.data);
        let db_file = crate::profiles::db_path(&paths.data, &registry.active);
        if let Some(dir) = db_file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let db = Db::open(&db_file)?;
        db.license_init()?;
        let admin = db.admin_unlocked();
        let catalog = Catalog::load(&paths.mod_dirs);
        let rules = Arc::new(crate::core::standard_rules());
        let mut ai = default_engine();
        ai.elo = Some(1500);
        let session = Session::fresh(rules.clone(), vec![Seat { human: true, engine: None, remote: None, partner: None }, Seat { human: false, engine: Some(ai), remote: None, partner: None }]);
        let mut rc = HashMap::new();
        rc.insert("standard".to_string(), rules);
        Ok(Inner {
            paths,
            catalog: Mutex::new(catalog),
            rules: Mutex::new(rc),
            session: Mutex::new(session),
            boards: Default::default(),
            play_host: Default::default(),
            ana_host: Default::default(),
            play_stop: Default::default(),
            ponder_stop: Default::default(),
            ana_stop: Default::default(),
            council_stop: Default::default(),
            review_stop: Default::default(),
            db: Arc::new(Mutex::new(db)),
            tourney: Default::default(),
            tourney_stop: Default::default(),
            tourney_god: Default::default(),
            admin: AtomicBool::new(admin),
            lan: Default::default(),
        })
    }

    pub(crate) fn rules_for(&self, board_id: &str) -> Result<Arc<Rules>, String> {
        if let Some(r) = lock(&self.rules).get(board_id) {
            return Ok(r.clone());
        }
        let cat = lock(&self.catalog);
        let b = cat.board(board_id).ok_or_else(|| format!("unknown board '{}'", board_id))?;
        let r = Arc::new(Rules::compile(b, &cat.pieces)?);
        lock(&self.rules).insert(board_id.to_string(), r.clone());
        Ok(r)
    }

    /// Rules for a fresh game: boards with a random back rank (Chess960) get a
    /// newly drawn setup every time; other boards use the cached rules.
    pub(crate) fn rules_for_new_game(&self, board_id: &str) -> Result<Arc<Rules>, String> {
        let cat = lock(&self.catalog);
        let b = cat.board(board_id).ok_or_else(|| format!("unknown board '{}'", board_id))?;
        if !b.random_back_rank {
            drop(cat);
            return self.rules_for(board_id);
        }
        let n = (Rng::from_time().next_u64() % 960) as u32;
        let shuffled = crate::core::setup::shuffle_back_rank(b, &cat.pieces, n)?;
        Ok(Arc::new(Rules::compile(&shuffled, &cat.pieces)?))
    }

    pub(crate) fn saved_engines(&self) -> Vec<EngineSpec> {
        let db = lock(&self.db);
        db.get("engines").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| vec![default_engine()])
    }
}

// ---------------- views ----------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceView {
    id: String,
    name: String,
    symbol: String,
    svg: Option<String>,
    value: i32,
    royal: bool,
    castle_partner: bool,
    effect: CaptureEffect,
    description: Option<String>,
    looks_like: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamView {
    name: String,
    color: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardView {
    id: String,
    name: String,
    description: Option<String>,
    width: u32,
    height: u32,
    teams: Vec<TeamView>,
    standard: bool,
    capture_royal: bool,
    /// No engine seats on this board (Duck Chess).
    humans_only: bool,
    /// Played only as a 4-player LAN match.
    bughouse: bool,
    source: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    pieces: Vec<PieceView>,
    boards: Vec<BoardView>,
    engines: Vec<EngineSpec>,
    presets: Vec<EngineSpec>,
    themes: Vec<ThemeDesc>,
    piece_sets: Vec<PieceSetDesc>,
    personalities: Vec<crate::roundtable::Persona>,
    styles: Vec<StyleInfo>,
    mods: Vec<ModInfo>,
    variant_notice: &'static str,
    user_mods_dir: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellView {
    piece: String,
    team: u8,
    frozen: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegalView {
    uci: String,
    from: u8,
    to: u8,
    promo: Option<String>,
    san: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistView {
    san: String,
    uci: String,
    team: u8,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastMove {
    from: u8,
    to: u8,
    relocations: Vec<(u8, u8)>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    board_id: String,
    board_name: String,
    width: i32,
    height: i32,
    active: Vec<bool>,
    teams: Vec<TeamView>,
    cells: Vec<Option<CellView>>,
    side: u8,
    alive: Vec<bool>,
    legal: Vec<LegalView>,
    history: Vec<HistView>,
    cursor: usize,
    outcome: Outcome,
    last: Option<LastMove>,
    check: Vec<u8>,
    fen: Option<String>,
    standard: bool,
    notice: Option<String>,
    seats: Vec<Seat>,
    god_lock: bool,
    gen: u64,
    hash: String,
    fullmove: u16,
    clock: Option<ClockView>,
    /// Crazyhouse: pieces in hand per team (empty on other boards).
    hands: Vec<Vec<HandView>>,
    /// Three-check: checks given per team and the target.
    checks: Option<(Vec<u8>, u8)>,
    /// King of the Hill goal cells.
    goal: Vec<u8>,
    /// Rules summary for the UI ("atomic", "drops", ...).
    variant: Vec<&'static str>,
    /// Fog of war: the cells the viewing side can see (None = everything).
    fog: Option<Vec<bool>>,
    /// Duck Chess: the duck's cell, and whether the side to move must place it now.
    duck: Option<u8>,
    duck_due: bool,
    /// Your annotations by ply (comments, symbols, arrows, circles).
    notes: crate::core::annot::Notes,
    /// Teaching: the team whose move you are correcting (None = not teaching).
    pub(crate) teaching: Option<u8>,
    /// Hexagonal cells (axial coordinates).
    hex: bool,
    /// Card chess: the card the side to move holds.
    card: Option<crate::core::rules::Card>,
    /// Special squares made by the rule editor (lava, ice, portals).
    specials: Vec<SpecialView>,
    /// 2 v 2: per team, whether the partner (1) or the first player (0) has the turn.
    partner_turn: Vec<u8>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecialView {
    cell: u8,
    /// "lava", "ice" or "portal".
    kind: &'static str,
    /// Portal exit.
    to: Option<u8>,
}

fn specials(r: &Rules) -> Vec<SpecialView> {
    use crate::core::custom::{CThen, CWhen};
    let mut out = Vec::new();
    for rule in &r.custom {
        let CWhen::Reach(m) = &rule.when else { continue };
        let (kind, to) = match rule.then {
            CThen::Remove => ("lava", None),
            CThen::Slide => ("ice", None),
            CThen::Teleport(c) => ("portal", Some(c as u8)),
            _ => continue,
        };
        out.extend((0..m.len()).filter(|&c| m[c]).map(|c| SpecialView { cell: c as u8, kind, to }));
    }
    out
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandView {
    piece: String,
    count: u8,
}

pub(crate) fn game_view(s: &Session) -> GameView {
    let mut v = view_of(&s.game, &s.seats, s.god_lock, s.gen, s.clock.as_ref());
    if s.seats.iter().any(|x| x.partner.is_some()) {
        // 2 v 2: each team's seat in the view is the player whose turn it is,
        // with the teammate as its partner (the UI reads whose move it is from it).
        v.partner_turn = (0..s.seats.len()).map(|t| partner_turn(&s.game, t) as u8).collect();
        for (t, seat) in s.seats.iter().enumerate() {
            if let (Some(p), 1) = (&seat.partner, v.partner_turn[t]) {
                v.seats[t] = Seat { partner: Some(Box::new(Seat { partner: None, ..seat.clone() })), ..(**p).clone() };
            }
        }
    }
    v.notes = s.notes.clone();
    v.teaching = s.teaching;
    // Adaptive engines show the level they are playing at right now.
    for (i, elo) in &s.adaptive {
        if let Some(e) = v.seats.get_mut(*i).and_then(|x| x.engine.as_mut()) {
            e.elo = Some(*elo);
        }
    }
    apply_fog(s, &mut v);
    apply_rule_fog(s, &mut v);
    // Visibility is decided here, not in the UI: blindfold hides every piece,
    // ghost mode keeps only the team colour. Moves are still checked normally.
    match s.veil {
        crate::training::Veil::Off => {}
        crate::training::Veil::Blind => {
            v.cells.iter_mut().for_each(|c| *c = None);
            v.fen = None;
        }
        crate::training::Veil::Ghost => {
            v.cells.iter_mut().flatten().for_each(|c| c.piece = "ghost".into());
            v.fen = None;
        }
    }
    v
}

/// View of any game (the session's, or a tournament game being watched).
pub(crate) fn view_of(g: &Game, seats: &[Seat], god_lock: bool, gen: u64, clock: Option<&Clock>) -> GameView {
    let r = &g.rules;
    let pos = g.current();
    let legal_moves = g.legal();
    let legal = legal_moves
        .iter()
        .map(|&m| LegalView { uci: r.uci(m), from: m.from, to: m.to, promo: (m.promo != 0).then(|| r.kinds[m.promo as usize - 1].desc.id.clone()), san: san(r, pos, m, &legal_moves) })
        .collect();
    let cells = (0..r.n_cells())
        .map(|c| {
            let p = pos.cells[c];
            (!p.is_empty()).then(|| CellView { piece: r.kinds[p.k()].desc.id.clone(), team: p.team, frozen: p.flags & crate::core::rules::F_FROZEN != 0 })
        })
        .collect();
    let check = (0..r.n_teams())
        .filter(|&t| r.alive(pos, t) && pos.royal[t] != NO_SQ && r.board.royal_rule == RoyalRule::Checkmate && r.in_check(pos, t))
        .map(|t| pos.royal[t])
        .collect();
    let last = (g.cursor > 0).then(|| {
        let m = &g.moves[g.cursor - 1];
        LastMove { from: m.mv.from, to: m.mv.to, relocations: m.relocations.clone() }
    });
    let notice = if r.board.humans_only() {
        Some(HUMANS_ONLY.to_string())
    } else if !r.standard {
        Some(if r.n_teams() > 2 { format!("{} Multi-player search is shallow (limited strength).", VARIANT_NOTICE) } else { VARIANT_NOTICE.to_string() })
    } else {
        None
    };
    GameView {
        board_id: r.board.id.clone(),
        board_name: r.board.name.clone(),
        width: r.w,
        height: r.h,
        active: r.active.clone(),
        teams: r.teams.iter().map(|t| TeamView { name: t.name.clone(), color: t.color.clone() }).collect(),
        cells,
        side: pos.side,
        alive: (0..r.n_teams()).map(|t| r.alive(pos, t)).collect(),
        legal,
        history: g.moves.iter().map(|m| HistView { san: m.san.clone(), uci: m.uci.clone(), team: m.team }).collect(),
        cursor: g.cursor,
        outcome: g.outcome(),
        last,
        check,
        fen: to_fen(r, pos),
        standard: r.standard,
        notice,
        seats: seats.to_vec(),
        god_lock,
        gen,
        hash: format!("{:016x}", pos.hash),
        fullmove: pos.fullmove,
        clock: clock.map(|c| c.view(now_ms())),
        hands: if r.board.drops {
            (0..2)
                .map(|t| (0..r.kinds.len()).filter(|&k| pos.hand[t][k] > 0).map(|k| HandView { piece: r.kinds[k].desc.id.clone(), count: pos.hand[t][k] }).collect())
                .collect()
        } else {
            vec![]
        },
        checks: r.board.checks_to_win.map(|n| (pos.checks[..r.n_teams()].to_vec(), n)),
        goal: (0..r.n_cells()).filter(|&c| r.goal[c]).map(|c| c as u8).collect(),
        variant: [
            (r.board.atomic, "atomic"),
            (r.board.drops, "drops"),
            (r.has_goal(), "hill"),
            (r.board.checks_to_win.is_some(), "checks"),
            (r.board.castling == crate::core::descriptor::CastlingMode::Fixed, "960"),
            (r.board.duck, "duck"),
        ]
        .into_iter()
        .filter_map(|(on, v)| on.then_some(v))
        .collect(),
        fog: None,
        duck: (pos.duck != NO_SQ).then_some(pos.duck),
        duck_due: pos.duck_due,
        notes: Default::default(),
        teaching: None,
        hex: r.board.hex,
        card: r.card(pos),
        specials: specials(r),
        partner_turn: vec![],
    }
}

pub(crate) fn seat_label(seat: &Seat) -> String {
    if let Some(p) = &seat.partner {
        let one = Seat { partner: None, ..seat.clone() };
        return format!("{} & {}", seat_label(&one), seat_label(p));
    }
    if let Some(name) = &seat.remote {
        return format!("{} (LAN)", name);
    }
    match (&seat.engine, seat.human) {
        (Some(e), false) => {
            let style = if e.style == styles::Style::Default { String::new() } else { format!(" [{:?}]", e.style) };
            let elo = e.elo.map(|x| format!(" {}", x)).unwrap_or_default();
            format!("{}{}{}", e.name, elo, style)
        }
        _ => "Human".into(),
    }
}

/// Save a finished game once (learning DB).
pub(crate) fn maybe_record(inner: &Inner, s: &mut Session) {
    if s.recorded || !s.game.at_tip() || s.game.outcome() == Outcome::Ongoing || s.game.moves.is_empty() {
        return;
    }
    s.recorded = true;
    let seats: Vec<String> = s.seats.iter().map(seat_label).collect();
    let mut tags = vec![("Event", "ChessForge game".to_string())];
    if seats.len() == 2 {
        tags.push(("White", seats[0].clone()));
        tags.push(("Black", seats[1].clone()));
    }
    let mut rec = GameRecord::from_game(&s.game, seats, serde_json::to_string(&s.seats).unwrap_or_default(), &tags);
    rec.pgn = s.game.pgn_with(&tags, &s.notes);
    if s.clock.is_some() && s.move_clocks.len() == s.game.moves.len() {
        rec.clocks = serde_json::to_string(&s.move_clocks).ok();
    }
    let mut db = lock(&inner.db);
    if db.get("chatSave").as_deref() == Some("true") {
        rec.pgn = crate::chat::into_pgn(&rec.pgn, &s.chat);
    }
    if let Err(e) = db.record_game(&rec) {
        eprintln!("could not record game: {}", e);
    }
    drop(db);
    crate::coach::remember_rival(inner, s);
    crate::challenges::on_game(inner, s);
    crate::keeper::after_game();
}

fn validate_seats(r: &Rules, seats: &[Seat]) -> Result<(), String> {
    if r.board.bughouse {
        return Err(BUGHOUSE_LAN.into());
    }
    if seats.len() != r.n_teams() {
        return Err(format!("this board needs {} seats", r.n_teams()));
    }
    if seats.iter().any(|s| s.partner.is_some()) && (r.n_teams() != 2 || seats.iter().any(|s| s.partner.is_none())) {
        return Err("2 v 2 needs a 2-player board and a partner on both sides".into());
    }
    let all: Vec<&Seat> = seats.iter().flat_map(|s| std::iter::once(s).chain(s.partner.as_deref())).collect();
    if all.iter().any(|s| s.partner.as_ref().is_some_and(|p| p.partner.is_some())) {
        return Err("a partner cannot have a partner".into());
    }
    for s in all {
        if s.remote.is_some() {
            return Err("remote seats are created by LAN games only".into());
        }
        if !s.human {
            if r.board.humans_only() {
                return Err(HUMANS_ONLY.into());
            }
            let e = s.engine.as_ref().ok_or("engine seat without an engine")?;
            if !crate::engines::external_ok(&e.backend, r) {
                return Err(VARIANT_NOTICE.into());
            }
        }
    }
    Ok(())
}

/// Tests: resign for your own side in the session game (the command body).
#[cfg(test)]
pub(crate) fn resign_for_test(inner: &Inner) {
    let mut s = lock(&inner.session);
    let me = s.lan.as_ref().map(|l| l.me).unwrap_or(0);
    let tip = s.game.positions.len() - 1;
    s.game.goto(tip);
    s.game.resign(me);
    let ply = s.game.cursor;
    crate::lan::local_resign(&mut s, me, ply);
}

#[cfg(test)]
pub(crate) fn validate_seats_for_test(r: &Rules, seats: &[Seat]) -> Result<(), String> {
    validate_seats(r, seats)
}

pub(crate) fn search_input(g: &Game) -> SearchInput {
    SearchInput {
        rules: g.rules.clone(),
        pos: *g.current(),
        history: g.history_hashes(),
        start_fen: g.start_fen.clone().filter(|f| Some(f.clone()) != to_fen(&g.rules, &g.rules.start)),
        moves: g.moves[..g.cursor].iter().map(|m| m.uci.clone()).collect(),
    }
}

// ---------------- commands ----------------

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_catalog(state: State<'_, AppState>) -> CatalogView {
    catalog_view(&state.0)
}

fn catalog_view(inner: &Inner) -> CatalogView {
    let engines = inner.saved_engines();
    let cat = lock(&inner.catalog);
    let progress = crate::campaign::Progress::parse(lock(&inner.db).get("campaign").as_deref());
    let boards = cat
        .boards
        .iter()
        .map(|(b, src)| {
            let standard = Rules::compile(b, &cat.pieces).map(|r| r.standard).unwrap_or(false);
            BoardView {
                id: b.id.clone(),
                name: b.name.clone(),
                description: b.description.clone(),
                width: b.width,
                height: b.height,
                teams: b.teams.iter().map(|t| TeamView { name: t.name.clone(), color: t.color.clone() }).collect(),
                standard,
                capture_royal: b.royal_rule == RoyalRule::Capture,
                humans_only: b.humans_only(),
                bughouse: b.bughouse,
                source: src.clone(),
            }
        })
        .collect();
    CatalogView {
        pieces: cat.pieces.iter().map(|p| PieceView { id: p.id.clone(), name: p.name.clone(), symbol: p.symbol.clone(), svg: p.svg.clone(), value: p.value, royal: p.royal, castle_partner: p.castle_partner, effect: p.on_capture, description: p.description.clone(), looks_like: p.looks_like.clone() }).collect(),
        boards,
        engines,
        presets: cat.engines.clone(),
        themes: cat.themes.iter().filter(|t| t.reward.as_ref().is_none_or(|r| progress.is_done(r))).cloned().collect(),
        piece_sets: cat.piece_sets.clone(),
        personalities: cat.personalities.clone(),
        styles: styles::catalog(),
        mods: cat.mods.clone(),
        variant_notice: VARIANT_NOTICE,
        user_mods_dir: inner.paths.user_mods.display().to_string(),
    }
}

#[tauri::command]
pub fn get_state(state: State<'_, AppState>) -> GameView {
    let mut s = lock(&state.0.session);
    settle_clock(&state.0, &mut s);
    game_view(&s)
}

/// Pause or resume the running clock (engine Pause / Play).
#[tauri::command]
pub fn set_clock_running(state: State<'_, AppState>, running: bool) -> GameView {
    let mut s = lock(&state.0.session);
    settle_clock(&state.0, &mut s);
    let now = now_ms();
    if let (false, Some(c)) = (s.lan.is_some(), s.clock.as_mut()) {
        if running { c.resume(now) } else { c.pause(now) }
    }
    game_view(&s)
}

// ---------------- position editor ----------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupCheck {
    /// Why the setup is not a legal position (None = valid).
    error: Option<String>,
    fen: Option<String>,
    legal: usize,
    outcome: Option<Outcome>,
    castle_candidates: Vec<u8>,
}

/// A setup to edit: "current" game position, "start" position or "empty" board.
#[tauri::command]
pub fn setup_of(state: State<'_, AppState>, board_id: String, which: String) -> Res<Setup> {
    let inner = &state.0;
    if which == "current" {
        let s = lock(&inner.session);
        if s.game.rules.board.id == board_id {
            return Ok(setup::to_setup(&s.game.rules, s.game.current()));
        }
    }
    let rules = inner.rules_for(&board_id)?;
    let pos = if which == "empty" { crate::core::notation::empty_position(&rules) } else { rules.start };
    Ok(setup::to_setup(&rules, &pos))
}

#[tauri::command]
pub fn setup_from_fen(state: State<'_, AppState>, board_id: String, fen: String) -> Res<Setup> {
    let rules = state.0.rules_for(&board_id)?;
    let pos = from_fen(&rules, &fen)?;
    Ok(setup::to_setup(&rules, &pos))
}

/// Validate a setup (live feedback while editing).
#[tauri::command]
pub fn setup_check(state: State<'_, AppState>, board_id: String, setup: Setup) -> Res<SetupCheck> {
    let rules = state.0.rules_for(&board_id)?;
    let castle_candidates = setup::castle_candidates(&rules, &setup);
    Ok(match setup::build(&rules, &setup) {
        Ok(pos) => {
            let g = Game::from_position(rules.clone(), pos);
            SetupCheck { error: None, fen: to_fen(&rules, &pos), legal: g.legal().len(), outcome: Some(g.outcome()), castle_candidates }
        }
        Err(e) => SetupCheck { error: Some(e), fen: None, legal: 0, outcome: None, castle_candidates },
    })
}

/// Start a new game from an edited position.
#[tauri::command]
pub fn setup_start(state: State<'_, AppState>, board_id: String, setup: Setup, seats: Vec<Seat>, time_control: Option<TimeControl>) -> Res<GameView> {
    let inner = &state.0;
    let rules = inner.rules_for(&board_id)?;
    validate_seats(&rules, &seats)?;
    if let Some(tc) = &time_control {
        validate_tc(tc)?;
        if rules.n_teams() != 2 {
            return Err("clocks are available on 2-player boards only".into());
        }
    }
    let pos = setup::build(&rules, &setup)?;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = time_control.map(|tc| Clock::new(tc, rules.n_teams()));
    s.game = Game::from_position(rules, pos);
    s.seats = seats;
    s.recorded = false;
    Ok(game_view(&s))
}

// ---------------- post-game review & rematch ----------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReviewProgress {
    done: usize,
    total: usize,
}

/// Review the whole current game (cached per game in the database).
#[tauri::command]
pub async fn review_game(app: tauri::AppHandle, state: State<'_, AppState>, ms_per_position: u64) -> Res<Review> {
    let inner = state.0.clone();
    let ms = ms_per_position.clamp(50, 5_000);
    let g = lock(&inner.session).game.clone();
    let key = rv::review_key(&g, ms);
    if let Some(r) = lock(&inner.db).review(&key).and_then(|j| serde_json::from_str::<Review>(&j).ok()) {
        return Ok(r);
    }
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut cur = lock(&inner.review_stop);
        cur.store(true, Ordering::Relaxed);
        *cur = stop.clone();
    }
    tauri::async_runtime::spawn_blocking(move || {
        let r = rv::review(&g, ms, &stop, |done, total| {
            let _ = app.emit("review", ReviewProgress { done, total });
        })?;
        if let Ok(j) = serde_json::to_string(&r) {
            if let Err(e) = lock(&inner.db).put_review(&r.key, &j) {
                eprintln!("could not cache review: {}", e);
            }
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A cached review for the current game, if one exists (no engine work).
#[tauri::command]
pub fn cached_review(state: State<'_, AppState>, ms_per_position: u64) -> Option<Review> {
    let g = lock(&state.0.session).game.clone();
    let key = rv::review_key(&g, ms_per_position.clamp(50, 5_000));
    lock(&state.0.db).review(&key).and_then(|j| serde_json::from_str(&j).ok())
}

/// Same board and starting position, same time control; colours swapped
/// (or drawn at random when `random`).
#[tauri::command]
pub fn rematch(state: State<'_, AppState>, random: bool) -> Res<GameView> {
    rematch_local(&state.0, random)
}

pub(crate) fn rematch_local(inner: &Inner, random: bool) -> Res<GameView> {
    let mut s = lock(&inner.session);
    if s.lan.is_some() {
        crate::lan::rematch(inner, &mut s)?;
        return Ok(game_view(&s));
    }
    interrupt(inner, &mut s);
    let rules = s.game.rules.clone();
    let start = s.game.positions[0];
    if s.seats.len() == 2 {
        let swap = if random { Rng::from_time().next_u64() & 1 == 1 } else { true };
        if swap {
            s.seats.swap(0, 1);
        }
    }
    s.clock = s.clock.as_ref().map(|c| Clock::new(c.tc, rules.n_teams()));
    s.game = if s.game.start_fen.is_some() || start.hash != rules.start.hash { Game::from_position(rules, start) } else { Game::new(rules) };
    s.recorded = false;
    Ok(game_view(&s))
}

/// Pre-move hints: moves `team` could make if it were its turn now. Only a hint
/// for the UI; a queued pre-move is played through `play_move` and checked then.
#[tauri::command]
pub fn premove_targets(state: State<'_, AppState>, team: u8) -> Vec<LegalView> {
    let s = lock(&state.0.session);
    let r = &s.game.rules;
    let mut p = *s.game.current();
    if s.game.outcome() != Outcome::Ongoing || team as usize >= r.n_teams() || p.side == team || !r.alive(&p, team as usize) {
        return vec![];
    }
    p.side = team;
    p.ep = None;
    let legal = r.legal_moves(&p);
    legal
        .iter()
        .map(|&m| LegalView { uci: r.uci(m), from: m.from, to: m.to, promo: (m.promo != 0).then(|| r.kinds[m.promo as usize - 1].desc.id.clone()), san: san(r, &p, m, &legal) })
        .collect()
}

// ---------------- learning: puzzles, opening trainer, teacher, endgames ----------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    done: usize,
    total: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    scanned: usize,
    added: usize,
}

/// Turn your mistakes in stored games into puzzles (newest 20 unscanned games per run).
#[tauri::command]
pub async fn puzzles_scan(app: tauri::AppHandle, state: State<'_, AppState>) -> Res<ScanResult> {
    let inner = state.0.clone();
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut cur = lock(&inner.review_stop);
        cur.store(true, Ordering::Relaxed);
        *cur = stop.clone();
    }
    let rules = inner.rules_for("standard")?;
    tauri::async_runtime::spawn_blocking(move || {
        let (scanned, added) = crate::learn::scan_games(&inner.db, rules, 150, 20, &stop, |done, total| {
            let _ = app.emit("puzzles", ScanProgress { done, total });
        })?;
        Ok(ScanResult { scanned, added })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn puzzles_list(state: State<'_, AppState>) -> Vec<crate::data::Puzzle> {
    lock(&state.0.db).puzzles()
}

/// Put a puzzle position on the board (both seats human, no clock).
#[tauri::command]
pub fn puzzle_load(state: State<'_, AppState>, id: i64) -> Res<GameView> {
    let inner = &state.0;
    let p = lock(&inner.db).puzzles().into_iter().find(|p| p.id == id).ok_or("puzzle not found")?;
    let rules = inner.rules_for(&p.board_id)?;
    let pos = from_fen(&rules, &p.fen)?;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; rules.n_teams()];
    s.game = Game::from_position(rules, pos);
    s.recorded = true; // exercises are not learned as games
    Ok(game_view(&s))
}

/// A puzzle position (plus moves) for the desktop widget, without touching the game.
#[tauri::command]
pub fn puzzle_peek(state: State<'_, AppState>, id: i64, moves: Vec<String>) -> Res<GameView> {
    let inner = &state.0;
    let p = lock(&inner.db).puzzles().into_iter().find(|p| p.id == id).ok_or("puzzle not found")?;
    let rules = inner.rules_for(&p.board_id)?;
    let mut g = Game::from_position(rules.clone(), from_fen(&rules, &p.fen)?);
    for m in moves.iter().take(40) {
        g.play_uci(m)?;
    }
    let seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; rules.n_teams()];
    Ok(view_of(&g, &seats, false, 0, None))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleAttemptView {
    attempt: crate::learn::Attempt,
    view: GameView,
}

/// Check a puzzle answer in the core; a correct move is also played on the board.
#[tauri::command]
pub async fn puzzle_attempt(state: State<'_, AppState>, id: i64, uci: String) -> Res<PuzzleAttemptView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = lock(&inner.db).puzzles().into_iter().find(|p| p.id == id).ok_or("puzzle not found")?;
        let rules = inner.rules_for(&p.board_id)?;
        let attempt = crate::learn::check_attempt(&rules, &p, &uci, &mut EngineHost::default())?;
        if attempt.correct {
            crate::challenges::on_puzzle(&inner);
        }
        {
            let db = lock(&inner.db);
            db.puzzle_result(id, attempt.correct)?;
            // Spaced repetition: a miss schedules the puzzle again; a hit on a
            // scheduled puzzle pushes it further out.
            let item = id.to_string();
            let now = crate::chat::now_secs() as i64;
            match db.srs_get("puzzle", &item) {
                Some(mut c) => {
                    c.review(attempt.correct, now);
                    db.srs_put(&c)?;
                }
                None if !attempt.correct => {
                    let mut c = crate::training::Card::new("puzzle", &item, now);
                    c.review(false, now);
                    db.srs_put(&c)?;
                }
                None => {}
            }
        }
        if attempt.correct {
            daily_bump(&inner, "puzzles");
        }
        let mut s = lock(&inner.session);
        if attempt.correct && s.game.positions[0].hash == from_fen(&rules, &p.fen)?.hash && s.game.cursor == 0 {
            s.game.play_uci(&uci)?;
        }
        Ok(PuzzleAttemptView { attempt, view: game_view(&s) })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainerMove {
    view: GameView,
    /// The position had book moves and the played move was one of them.
    in_book: bool,
    /// Book moves known at the position before the move (SAN, games, mover's score %).
    known: Vec<(String, i64, i64)>,
}

fn book_lines(inner: &Inner, g: &Game) -> Vec<(String, i64, i64)> {
    let r = &g.rules;
    let pos = *g.current();
    let legal = r.legal_moves(&pos);
    lock(&inner.db)
        .book_moves(&r.board.id, pos.hash)
        .into_iter()
        .filter_map(|b| {
            let m = legal.iter().copied().find(|&m| r.uci(m) == b.uci)?;
            let pct = if b.games > 0 { (b.wins * 100 + b.draws * 50) / b.games } else { 0 };
            Some((san(r, &pos, m, &legal), b.games, pct))
        })
        .collect()
}

/// Start drilling your repertoire as `team` (standard chess).
#[tauri::command]
pub fn trainer_start(state: State<'_, AppState>, team: u8, source: Option<String>) -> Res<GameView> {
    let inner = &state.0;
    let rules = inner.rules_for("standard")?;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    s.game = Game::new(rules);
    s.trainer = Some(team.min(1));
    s.training.repertoire = source.as_deref() == Some("repertoire");
    s.recorded = true;
    Ok(game_view(&s))
}

/// Your move in the trainer: flags a deviation from your book.
#[tauri::command]
pub fn trainer_move(state: State<'_, AppState>, uci: String) -> Res<TrainerMove> {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    if s.trainer != Some(s.game.current().side) {
        return Err("it is not your move in the trainer".into());
    }
    let team = s.game.current().side;
    let known = if s.training.repertoire { rep_lines(inner, &s.game, team) } else { book_lines(inner, &s.game) };
    let fen = to_fen(&s.game.rules, s.game.current());
    s.game.play_uci(&uci)?;
    let played = s.game.moves.last().map(|m| m.san.clone()).unwrap_or_default();
    let in_book = known.iter().any(|(san, _, _)| *san == played);
    if in_book {
        s.training.trainer_hits += 1;
        if s.training.trainer_hits == 5 {
            daily_bump(inner, "opening");
        }
    } else if !known.is_empty() && !s.training.repertoire {
        // A wrong turn in your book becomes a spaced-repetition card.
        if let Some(fen) = fen {
            let item = format!("{}|{}", fen, team);
            let db = lock(&inner.db);
            if db.srs_get("opening", &item).is_none() {
                let now = crate::chat::now_secs() as i64;
                let mut c = crate::training::Card::new("opening", &item, now);
                c.review(false, now);
                db.srs_put(&c)?;
            }
        }
    }
    Ok(TrainerMove { view: game_view(&s), in_book, known })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainerReply {
    view: GameView,
    out_of_book: bool,
}

/// The opponent answers with a move from your book (weighted by results).
#[tauri::command]
pub fn trainer_reply(state: State<'_, AppState>) -> Res<TrainerReply> {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    let Some(me) = s.trainer else { return Err("the opening trainer is not running".into()) };
    if s.game.current().side == me || s.game.outcome() != Outcome::Ongoing {
        return Ok(TrainerReply { view: game_view(&s), out_of_book: false });
    }
    // From your repertoire when practising it (any stored reply), else from your book.
    if s.training.repertoire {
        let pos = s.game.current().hash;
        let replies = lock(&inner.db).rep_moves(me, pos);
        if !replies.is_empty() {
            let pick = &replies[(Rng::from_time().next_u64() % replies.len() as u64) as usize].0;
            s.game.play_uci(pick)?;
            return Ok(TrainerReply { view: game_view(&s), out_of_book: false });
        }
    }
    let input = search_input(&s.game);
    // The trainer drills your own book, so it answers from it only.
    match personal_book_pick(inner, &input) {
        Some(d) => {
            s.game.play_uci(&d.uci)?;
            Ok(TrainerReply { view: game_view(&s), out_of_book: false })
        }
        None => Ok(TrainerReply { view: game_view(&s), out_of_book: true }),
    }
}

/// Book moves at the current position (for showing your repertoire).
#[tauri::command]
pub fn trainer_known(state: State<'_, AppState>) -> Vec<(String, i64, i64)> {
    let s = lock(&state.0.session);
    book_lines(&state.0, &s.game)
}

/// Teacher notes for the move that led to ply `ply` (template sentences).
#[tauri::command]
pub async fn explain_ply(state: State<'_, AppState>, ply: usize) -> Res<Vec<crate::learn::Note>> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let g = {
            let s = lock(&inner.session);
            if lan_live(&s) {
                return Err("analysis is off during a LAN game".to_string());
            }
            s.game.clone()
        };
        if ply == 0 || ply > g.moves.len() {
            return Ok(vec![]);
        }
        let r = g.rules.clone();
        let (before, after) = (g.positions[ply - 1], g.positions[ply]);
        let mut host = EngineHost::default();
        // Verdict for 2-team boards: compare with the engine's best move.
        let verdict = if r.n_teams() == 2 {
            let hist: Vec<u64> = g.positions[..ply].iter().map(|p| p.hash).collect();
            let b = crate::learn::search(&mut host, &r, &before, hist.clone(), 250)?;
            let a_score = match outcome_of(&r, &after, &g.positions[..=ply]) {
                Outcome::Win { team, .. } => if team == before.side { MATE } else { -MATE },
                Outcome::Draw { .. } => 0,
                Outcome::Ongoing => {
                    let mut h2 = hist;
                    h2.push(after.hash);
                    -crate::learn::search(&mut host, &r, &after, h2, 250)?.best_score
                }
            };
            let played = &g.moves[ply - 1];
            let (class, _) = rv::classify(b.best_score, a_score, played.uci == b.uci, false);
            let legal = r.legal_moves(&before);
            let best_san = legal.iter().find(|&&m| r.uci(m) == b.uci).map(|&m| san(&r, &before, m, &legal)).unwrap_or_default();
            Some((class, best_san))
        } else {
            None
        };
        Ok(crate::learn::explain(&r, &before, g.moves[ply - 1].mv, &after, verdict))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Start a guided endgame: you attack (White), the internal engine defends.
#[tauri::command]
pub fn endgame_start(state: State<'_, AppState>, kind: String, index: usize) -> Res<GameView> {
    let inner = &state.0;
    let (_, fens) = crate::learn::ENDGAMES.iter().find(|(k, _)| *k == kind).ok_or("unknown endgame")?;
    let rules = inner.rules_for("standard")?;
    let pos = from_fen(&rules, fens[index % fens.len()])?;
    let mut defender = default_engine();
    defender.move_time_ms = 500;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }, Seat { human: false, engine: Some(defender), remote: None, partner: None }];
    s.game = Game::from_position(rules, pos);
    s.training.endgame = true;
    s.recorded = true;
    Ok(game_view(&s))
}

#[tauri::command]
pub async fn endgame_hint(state: State<'_, AppState>, kind: String) -> Res<crate::learn::EndgameHint> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let g = lock(&inner.session).game.clone();
        let rules = g.rules.clone();
        crate::learn::endgame_hint(&rules, &kind, &g, &mut EngineHost::default())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Presets for the time-control picker: (id, control).
#[tauri::command]
pub fn time_presets() -> Vec<(&'static str, TimeControl)> {
    TimeControl::presets()
}

pub(crate) fn validate_tc(tc: &TimeControl) -> Result<(), String> {
    let ok = (1_000..=36_000_000).contains(&tc.initial_ms) && tc.increment_ms <= 600_000 && tc.delay_ms <= 600_000;
    if ok { Ok(()) } else { Err("invalid time control".into()) }
}

/// A game against a person on the LAN, or a fog-of-war game, is in progress:
/// no engine help (it would show what the fog hides).
pub(crate) fn lan_live(s: &Session) -> bool {
    (s.lan.is_some() || s.game.rules.board.fog) && s.game.outcome() == Outcome::Ongoing
}

/// Who is looking at a fog-of-war board: your side in a LAN game or against an
/// engine, the side to move when two people share the computer, nobody (show
/// everything) when engines play each other or the game is over.
fn fog_viewer(s: &Session) -> Option<usize> {
    if !s.game.rules.board.fog || s.game.outcome() != Outcome::Ongoing {
        return None;
    }
    if let Some(l) = s.lan.as_ref() {
        return (!l.spectator).then_some(l.me as usize);
    }
    let humans: Vec<usize> = (0..s.seats.len()).filter(|&t| s.seats[t].human).collect();
    match humans.len() {
        0 => None,
        1 => Some(humans[0]),
        _ => Some(s.game.current().side as usize),
    }
}

/// Hide what the viewer cannot see: cells, the opponent's moves in the list,
/// the opponent's last-move highlight, check marks and the FEN.
/// Custom "fog" rules: hide those cells from the person looking (engines see everything).
fn apply_rule_fog(s: &Session, v: &mut GameView) {
    if s.game.rules.custom.is_empty() || s.game.outcome() != Outcome::Ongoing {
        return;
    }
    let viewer = if let Some(l) = s.lan.as_ref() {
        (!l.spectator).then_some(l.me as usize)
    } else {
        let humans: Vec<usize> = (0..s.seats.len()).filter(|&t| s.seats[t].human).collect();
        match humans.len() {
            0 => None,
            1 => Some(humans[0]),
            _ => Some(s.game.current().side as usize),
        }
    };
    let Some(mask) = viewer.and_then(|t| s.game.rules.rule_fog(t)) else { return };
    let mut seen = v.fog.take().unwrap_or_else(|| vec![true; mask.len()]);
    for (c, cell) in v.cells.iter_mut().enumerate() {
        if mask[c] {
            *cell = None;
            seen[c] = false;
        }
    }
    v.fog = Some(seen);
}

fn apply_fog(s: &Session, v: &mut GameView) {
    let Some(me) = fog_viewer(s) else { return };
    let r = &s.game.rules;
    let seen = r.visible(s.game.current(), me);
    for (c, cell) in v.cells.iter_mut().enumerate() {
        if !seen[c] {
            *cell = None;
        }
    }
    for h in v.history.iter_mut().filter(|h| h.team as usize != me) {
        h.san = "?".into();
        h.uci.clear();
    }
    if let Some(l) = &v.last {
        if s.game.cursor > 0 && s.game.moves[s.game.cursor - 1].team as usize != me && !(seen[l.from as usize] && seen[l.to as usize]) {
            v.last = None;
        }
    }
    v.check.clear();
    v.fen = None;
    v.fog = Some(seen);
}

/// The UI language from the saved preferences ("en" when unknown).
pub(crate) fn ui_lang(db: &Db) -> String {
    db.get("ui").and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()).and_then(|v| v["lang"].as_str().map(str::to_string)).unwrap_or_else(|| "en".into())
}

/// Live banter after an engine move in the session game (when banter is on).
fn banter_lines(inner: &Inner, s: &mut Session, side: usize, d: &Decision) -> Vec<crate::roundtable::Line> {
    // A rival bot (an engine seat with a personality) always talks; other
    // engines only when banter is switched on.
    let persona_of = |t: usize| s.seats.get(t).and_then(|x| x.engine.as_ref()).and_then(|e| e.persona.clone());
    let rival = persona_of(side);
    let (lang, on) = {
        let db = lock(&inner.db);
        (ui_lang(&db), db.get("banter").as_deref() == Some("true"))
    };
    if !on && rival.is_none() {
        return vec![];
    }
    let personas = lock(&inner.catalog).personalities.clone();
    let voice = |t: usize| -> Option<crate::roundtable::Persona> {
        let e = s.seats.get(t)?.engine.as_ref()?;
        match &e.persona {
            Some(id) => personas.iter().find(|p| &p.id == id).cloned(),
            None if on => crate::roundtable::persona_for(&personas, e.style).cloned(),
            None => None,
        }
    };
    let Some(mover_p) = voice(side) else { return vec![] };
    let opp = if s.seats.len() == 2 { voice(1 - side).map(|p| ((1 - side) as u8, p)) } else { None };
    let lines = crate::roundtable::banter_as(&mut s.banter, &s.game, side as u8, Some(&mover_p), opp.as_ref().map(|(t, p)| (*t, p)), d, &lang);
    crate::llm::maybe_rephrase(inner, lines, &lang)
}

pub(crate) fn interrupt(inner: &Inner, s: &mut Session) {
    s.gen += 1;
    lock(&inner.play_stop).store(true, Ordering::Relaxed);
    lock(&inner.ponder_stop).store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn new_game(state: State<'_, AppState>, board_id: String, seats: Vec<Seat>, time_control: Option<TimeControl>) -> Res<GameView> {
    let inner = &state.0;
    let rules = inner.rules_for_new_game(&board_id)?;
    validate_seats(&rules, &seats)?;
    if let Some(tc) = &time_control {
        validate_tc(tc)?;
        if rules.n_teams() != 2 {
            return Err("clocks are available on 2-player boards only".into());
        }
    }
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = time_control.map(|tc| Clock::new(tc, rules.n_teams()));
    s.trainer = None;
    s.game = Game::new(rules);
    s.seats = seats;
    s.recorded = false;
    Ok(game_view(&s))
}

#[tauri::command]
pub fn set_seats(state: State<'_, AppState>, seats: Vec<Seat>) -> Res<GameView> {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    if s.lan.is_some() {
        return Err("a LAN game is in progress: leave it first".into());
    }
    validate_seats(&s.game.rules, &seats)?;
    // Changing who plays abandons a campaign level (no winning it with both sides).
    s.training.campaign = None;
    interrupt(inner, &mut s);
    s.seats = seats;
    Ok(game_view(&s))
}

/// Human move, or GOD MODE override of an engine seat (only while unlocked).
#[tauri::command]
pub fn play_move(state: State<'_, AppState>, uci: String, god_override: bool) -> Res<GameView> {
    play_local(&state.0, &uci, god_override)
}

pub(crate) fn play_local(inner: &Inner, uci: &str, god_override: bool) -> Res<GameView> {
    let mut s = lock(&inner.session);
    let side = s.game.current().side as usize;
    if crate::lan::is_spectator(&s) {
        return Err("spectators can only watch".into());
    }
    if active_seat(&s, side).is_some_and(|x| x.remote.is_some()) {
        return Err("it is your opponent's turn".into());
    }
    if s.lan.is_some() && !s.game.at_tip() {
        return Err("go to the latest move to play".into());
    }
    let human = active_seat(&s, side).map(|x| x.human).unwrap_or(true);
    if !human && s.training.campaign.is_some() {
        return Err("God mode is off during a campaign level".into());
    }
    if !human {
        if !god_override {
            return Err("it is an engine's turn (use God mode to override)".into());
        }
        require_admin(inner)?;
        if s.god_lock {
            return Err("manual intervention is locked".into());
        }
    }
    interrupt(inner, &mut s);
    settle_clock(inner, &mut s);
    if s.game.outcome() != Outcome::Ongoing && s.game.at_tip() {
        // The flag fell just before this move arrived: the result stands.
        return Ok(game_view(&s));
    }
    let ply = s.game.cursor;
    s.game.play_uci(uci)?;
    clock_after_move(&mut s, side);
    crate::lan::local_move(inner, &mut s, ply, uci);
    s.recorded = false;
    maybe_record(inner, &mut s);
    endgame_done(inner, &mut s);
    persist_last(inner, &s);
    Ok(game_view(&s))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineMoveResult {
    view: GameView,
    decision: Option<Decision>,
    applied: bool,
    /// Roundtable banter about this move (empty unless banter is on).
    banter: Vec<crate::roundtable::Line>,
    /// Why the engine played it (facts about the position).
    why: Vec<crate::engines::explain::Reason>,
}

/// Reasons for an engine's move, with its expected reply from its own line.
fn why_of(input: &SearchInput, d: &Decision) -> Vec<crate::engines::explain::Reason> {
    let r = &input.rules;
    let Some(mv) = r.parse_uci(&input.pos, &d.uci) else { return vec![] };
    let mut after = input.pos;
    r.apply(&mut after, mv, None);
    let reply = d.pv.get(1).and_then(|u| {
        let l = r.legal_moves(&after);
        l.iter().copied().find(|&m| r.uci(m) == *u).map(|m| san(r, &after, m, &l))
    });
    crate::engines::explain::explain(r, &input.pos, mv, reply.as_deref())
}

/// A move from the active book plan (by default the editable main lines; the
/// Engine Lab can switch it to the Named lines or a book of your own).
fn default_book_pick(inner: &Inner, input: &SearchInput) -> Option<Decision> {
    let (plan, lines) = {
        let db = lock(&inner.db);
        let plan = crate::books::active(&db);
        let lines = crate::books::lines(&db, &plan.book).unwrap_or_else(|| crate::book::load(&db));
        (plan, lines)
    };
    let ply = input.history.len().saturating_sub(1);
    let (uci, line) = crate::books::pick(&lines, &plan, &input.rules, &input.pos, ply, &mut Rng::from_time())?;
    let credit = line.by.as_ref().map(|b| format!(" ({})", b)).unwrap_or_default();
    Some(Decision {
        uci: uci.clone(),
        score: 0,
        best_score: 0,
        mate: false,
        ranked: vec![RankedMove { uci: uci.clone(), score: 0 }],
        pv: vec![uci],
        depth: 0,
        nodes: 0,
        millis: 0,
        resign: false,
        engine: "Opening book".into(),
        note: format!("Book: {} {}{}", line.eco, line.name, credit),
        stats: None,
    })
}

/// The Max style's book: lines of the Named book the engine judged level, 16 plies at most.
fn max_book_pick(input: &SearchInput) -> Option<Decision> {
    let plan = crate::books::BookPlan { book: crate::books::NAMED_ID.into(), pick: crate::books::Pick::Sound, line: None, max_plies: 16 };
    let ply = input.history.len().saturating_sub(1);
    let (uci, line) = crate::books::pick(crate::books::named(), &plan, &input.rules, &input.pos, ply, &mut Rng::from_time())?;
    let credit = line.by.as_ref().map(|b| format!(" ({})", b)).unwrap_or_default();
    Some(Decision {
        uci: uci.clone(),
        score: line.eval.map(|e| if input.pos.side == 0 { e } else { -e }).unwrap_or(0),
        best_score: 0,
        mate: false,
        ranked: vec![RankedMove { uci: uci.clone(), score: 0 }],
        pv: vec![uci],
        depth: 0,
        nodes: 0,
        millis: 0,
        resign: false,
        engine: "Opening book".into(),
        note: format!("Book (Max, sound lines): {} {}{}", line.eco, line.name, credit),
        stats: None,
    })
}

/// Named default-book lines first; once the game leaves them, your personal book.
pub(crate) fn book_pick(inner: &Inner, input: &SearchInput) -> Option<Decision> {
    default_book_pick(inner, input).or_else(|| personal_book_pick(inner, input)).or_else(|| crate::studio::selfbook_pick(inner, input))
}

/// A move from the book learned from your own games (weighted by results).
fn personal_book_pick(inner: &Inner, input: &SearchInput) -> Option<Decision> {
    if input.moves.len() >= BOOK_PLIES {
        return None;
    }
    let r = &input.rules;
    let legal: Vec<String> = r.legal_moves(&input.pos).into_iter().map(|m| r.uci(m)).collect();
    let moves: Vec<_> = lock(&inner.db).book_moves(&r.board.id, input.pos.hash).into_iter().filter(|m| legal.contains(&m.uci)).collect();
    if moves.is_empty() {
        return None;
    }
    // Weight = games x expected score^2 (prefers moves that scored well for the mover).
    let w: Vec<f64> = moves.iter().map(|m| m.games as f64 * ((m.wins as f64 + 0.5 * m.draws as f64 + 1.0) / (m.games as f64 + 2.0)).powi(2)).collect();
    let total: f64 = w.iter().sum();
    let mut x = Rng::from_time().f64() * total;
    let mut pick = &moves[0];
    for (m, wi) in moves.iter().zip(&w) {
        if x < *wi {
            pick = m;
            break;
        }
        x -= wi;
    }
    Some(Decision {
        uci: pick.uci.clone(),
        score: 0,
        best_score: 0,
        mate: false,
        ranked: vec![RankedMove { uci: pick.uci.clone(), score: 0 }],
        pv: vec![pick.uci.clone()],
        depth: 0,
        nodes: 0,
        millis: 0,
        resign: false,
        engine: "Personal opening book".into(),
        note: format!("Book move: {} games, {}W {}D {}L for the mover", pick.games, pick.wins, pick.draws, pick.losses),
        stats: None,
    })
}

/// Let the engine seat whose turn it is move. Discarded if the game changed meanwhile.
#[tauri::command]
pub async fn engine_move(state: State<'_, AppState>) -> Res<EngineMoveResult> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (spec, input, gen0, side) = {
            let mut s = lock(&inner.session);
            settle_clock(&inner, &mut s);
            if s.game.outcome() != Outcome::Ongoing {
                return Err("game is over".to_string());
            }
            let side = s.game.current().side as usize;
            if s.teaching.is_some() {
                return Err("waiting for your correction (teaching)".to_string());
            }
            let seat = active_seat(&s, side).ok_or("no seat")?;
            if seat.human {
                return Err("it is a human's turn".to_string());
            }
            let mut spec = seat.engine.clone().ok_or("no engine")?;
            if spec.adaptive {
                spec.elo = Some(s.adaptive.get(&side).copied().unwrap_or(spec.elo.unwrap_or(1200)));
            }
            let ply = s.game.cursor;
            if let Some(c) = s.clock.as_mut() {
                // Engines respect the clock: think within a budget that cannot overrun it.
                c.resume(now_ms());
                spec.move_time_ms = spec.move_time_ms.min(c.engine_budget(side, now_ms(), ply));
                // Time pressure starts below a quarter of the starting time.
                let left = c.remaining_at(side, now_ms()).max(0) as f32;
                let quarter = (c.tc.initial_ms as f32 / 4.0).max(1.0);
                spec.pressure = (1.0 - left / quarter).clamp(0.0, 1.0);
            }
            (spec, search_input(&s.game), s.gen, side)
        };
        let stop = Arc::new(AtomicBool::new(false));
        *lock(&inner.play_stop) = stop.clone();
        // Your corrections first, then your double's own moves, then the opening book.
        let personal = crate::coach::lesson_pick(&inner, &spec, &input).or_else(|| if spec.imitate { crate::coach::mirror_pick(&inner, &input) } else { None });
        // Max plays only the sound lines of the Named book, whatever book is active.
        let max = spec.style == crate::engines::styles::Style::Max;
        let book = if max { max_book_pick(&input) } else { book_pick(&inner, &input) };
        let decision = match (personal, spec.use_book || max, book) {
            (Some(d), _, _) => d,
            (None, true, Some(d)) => d,
            _ => {
                lock(&inner.ponder_stop).store(true, Ordering::Relaxed);
                let mut host = lock(&inner.play_host);
                host.brain = brain_sink(&side.to_string());
                let d = host.think(&spec, &input, false, Some(stop));
                host.brain = None;
                d?
            }
        };
        let mut s = lock(&inner.session);
        if s.gen != gen0 {
            return Ok(EngineMoveResult { view: game_view(&s), decision: Some(decision), applied: false, banter: vec![], why: vec![] });
        }
        settle_clock(&inner, &mut s);
        if s.game.outcome() != Outcome::Ongoing {
            return Ok(EngineMoveResult { view: game_view(&s), decision: Some(decision), applied: false, banter: vec![], why: vec![] });
        }
        if decision.resign {
            s.game.resign(side as u8);
            if let Some(c) = s.clock.as_mut() {
                c.finish(now_ms());
            }
        } else {
            s.game.play_uci(&decision.uci)?;
            clock_after_move(&mut s, side);
            if spec.adaptive && decision.depth > 0 {
                let now = spec.elo.unwrap_or(1200);
                s.adaptive.insert(side, crate::engines::adapt_elo(now, decision.best_score));
            }
        }
        s.recorded = false;
        maybe_record(&inner, &mut s);
        endgame_done(&inner, &mut s);
        persist_last(&inner, &s);
        let banter = if decision.resign { vec![] } else { banter_lines(&inner, &mut s, side, &decision) };
        let why = why_of(&input, &decision);
        if spec.ponder && !decision.resign {
            ponder(&inner, &s, &spec, &decision);
        }
        Ok(EngineMoveResult { view: game_view(&s), decision: Some(decision), applied: true, banter, why })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Pondering: while you think, the engine searches the position after the reply
/// it expects. Its transposition table keeps what it found, so its next search
/// starts ahead when you play that reply (and loses nothing when you do not).
fn ponder(inner: &Arc<Inner>, s: &Session, spec: &EngineSpec, d: &Decision) {
    let (Backend::Internal, Some(reply)) = (&spec.backend, d.pv.get(1)) else { return };
    let mut g = s.game.clone();
    if !g.at_tip() || g.play_uci(reply).is_err() || g.outcome() != Outcome::Ongoing {
        return;
    }
    let input = search_input(&g);
    let stop = Arc::new(AtomicBool::new(false));
    *lock(&inner.ponder_stop) = stop.clone();
    // Full depth until stopped (the next engine turn or any interruption stops it).
    let spec = EngineSpec { move_time_ms: 120_000, depth: None, nodes: None, ..spec.clone() };
    let inner = inner.clone();
    std::thread::spawn(move || {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let mut host = lock(&inner.play_host);
        if !stop.load(Ordering::Relaxed) {
            let _ = host.think(&spec, &input, false, Some(stop));
        }
    });
}

#[tauri::command]
pub fn stop_engine(state: State<'_, AppState>) -> GameView {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    settle_clock(inner, &mut s);
    if let (false, Some(c)) = (s.lan.is_some(), s.clock.as_mut()) {
        c.pause(now_ms());
    }
    game_view(&s)
}

#[tauri::command]
pub fn goto_ply(state: State<'_, AppState>, ply: usize) -> GameView {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    settle_clock(inner, &mut s);
    if let (false, Some(c)) = (s.lan.is_some(), s.clock.as_mut()) {
        // Browsing history pauses the clock; playing a move resumes it (LAN clocks keep running).
        c.pause(now_ms());
    }
    s.game.goto(ply);
    game_view(&s)
}

#[tauri::command]
pub fn resign(state: State<'_, AppState>, team: u8) -> GameView {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    // In a LAN game you resign for your own side, from the current position.
    if crate::lan::is_spectator(&s) {
        return game_view(&s); // spectators only watch
    }
    let team = match s.lan.as_ref().map(|l| l.me) {
        Some(me) => {
            let tip = s.game.positions.len() - 1;
            s.game.goto(tip);
            me
        }
        None => team,
    };
    interrupt(inner, &mut s);
    settle_clock(inner, &mut s);
    if s.game.outcome() == Outcome::Ongoing {
        s.game.resign(team);
        let ply = s.game.cursor;
        crate::lan::local_resign(&mut s, team, ply);
        if let Some(c) = s.clock.as_mut() {
            c.finish(now_ms());
        }
        s.recorded = false;
        maybe_record(inner, &mut s);
        endgame_done(inner, &mut s);
    }
    game_view(&s)
}

#[tauri::command]
pub fn set_god_lock(state: State<'_, AppState>, locked: bool) -> GameView {
    let mut s = lock(&state.0.session);
    s.god_lock = locked;
    game_view(&s)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnaMove {
    uci: String,
    san: String,
    from: u8,
    to: u8,
    score: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisView {
    hash: String,
    side: u8,
    ranked: Vec<AnaMove>,
    pv: Vec<AnaMove>,
    /// Side-to-move perspective.
    score: i32,
    /// Team 0 perspective (eval bar) for 2-team boards.
    team0_score: i32,
    mate: bool,
    depth: u32,
    nodes: u64,
    millis: u64,
    engine: String,
    /// Why the best move: facts about the position (captures, threats, ...).
    why: Vec<crate::engines::explain::Reason>,
    /// The plan: the side to move's next moves in the engine's line.
    plan: Vec<crate::engines::explain::Reason>,
}

/// The game at the cursor with `moves` played on a copy (the split-screen board).
/// The session game is never touched; every move is checked by the core.
pub(crate) fn explored(s: &Session, moves: &[String]) -> Res<Game> {
    if moves.len() > 300 {
        return Err("that line is too long".into());
    }
    let mut g = s.game.clone();
    for m in moves {
        g.play_uci(m)?;
    }
    Ok(g)
}

/// A view of the split-screen board: the game position plus your own line.
#[tauri::command]
pub fn explore_view(state: State<'_, AppState>, moves: Vec<String>) -> Res<GameView> {
    let s = lock(&state.0.session);
    if lan_live(&s) || s.game.rules.board.fog || !matches!(s.veil, crate::training::Veil::Off) {
        return Err("the analysis board is off in LAN games, fog of war and blindfold training".into());
    }
    let g = explored(&s, &moves)?;
    let seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; g.rules.n_teams()];
    let mut v = view_of(&g, &seats, false, 0, None);
    v.history.drain(..s.game.cursor.min(v.history.len()));
    Ok(v)
}

#[tauri::command]
pub async fn analyze(state: State<'_, AppState>, engine_id: Option<String>, move_time_ms: u64, power: Option<u32>, style: Option<styles::Style>, extra: Option<Vec<String>>) -> Res<AnalysisView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let input = {
            let s = lock(&inner.session);
            if lan_live(&s) {
                return Err(if s.game.rules.board.fog { "analysis is off in fog of war" } else { "analysis is off during a LAN game" }.to_string());
            }
            // The split-screen board analyses its own line from the game position.
            let g = explored(&s, extra.as_deref().unwrap_or_default())?;
            if g.outcome() != Outcome::Ongoing {
                return Err("game is over".to_string());
            }
            search_input(&g)
        };
        let r = input.rules.clone();
        let mut spec = engine_id
            .and_then(|id| inner.saved_engines().into_iter().chain(lock(&inner.catalog).engines.clone()).find(|e| e.id == id))
            .unwrap_or_else(default_engine);
        if !crate::engines::external_ok(&spec.backend, &r) {
            spec = default_engine();
        }
        spec.move_time_ms = move_time_ms.clamp(100, 30_000);
        // Power: None = full strength (the default). A level caps how deep and how
        // many positions the analysis looks at, like an engine at that ELO, but
        // without its deliberate mistakes: the arrows show what it would find.
        let cap = power.map(|e| crate::engines::strength_for_elo(Some(e)));
        spec.depth = cap.map(|c| c.depth);
        spec.nodes = cap.map(|c| c.nodes);
        spec.elo = None;
        // Style: None / Default = neutral evaluation (the default).
        let styled = style.filter(|s| *s != styles::Style::Default);
        if let Some(st) = styled {
            spec.style = st;
            spec.params = None;
        }
        // Cancel the previous analysis, then take the host.
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut cur = lock(&inner.ana_stop);
            cur.store(true, Ordering::Relaxed);
            *cur = stop.clone();
        }
        let d = {
            let mut host = lock(&inner.ana_host);
            host.brain = brain_sink("analysis");
            let d = if styled.is_some() { host.think_in_style(&spec, &input, Some(stop)) } else { host.think(&spec, &input, true, Some(stop)) };
            host.brain = None;
            d?
        };
        let legal = r.legal_moves(&input.pos);
        let find = |u: &str| legal.iter().copied().find(|&m| r.uci(m) == u);
        let ranked = d.ranked.iter().filter_map(|m| find(&m.uci).map(|mv| AnaMove { uci: m.uci.clone(), san: san(&r, &input.pos, mv, &legal), from: mv.from, to: mv.to, score: m.score })).collect();
        let mut pv = Vec::new();
        let mut p = input.pos;
        for u in &d.pv {
            let l = r.legal_moves(&p);
            let Some(mv) = l.iter().copied().find(|&m| r.uci(m) == *u) else { break };
            pv.push(AnaMove { uci: u.clone(), san: san(&r, &p, mv, &l), from: mv.from, to: mv.to, score: 0 });
            r.apply(&mut p, mv, None);
        }
        let side = input.pos.side;
        let why = find(&d.uci).map(|mv| crate::engines::explain::explain(&r, &input.pos, mv, pv.get(1).map(|m: &AnaMove| m.san.as_str()))).unwrap_or_default();
        Ok(AnalysisView {
            hash: format!("{:016x}", input.pos.hash),
            side,
            ranked,
            pv,
            score: d.best_score,
            team0_score: if side == 0 { d.best_score } else { -d.best_score },
            mate: d.mate,
            depth: d.depth,
            nodes: d.nodes,
            millis: d.millis,
            engine: d.engine,
            why,
            plan: crate::engines::explain::plan(&r, &input.pos, &d.pv),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn export_pgn(state: State<'_, AppState>) -> String {
    let s = lock(&state.0.session);
    let seats: Vec<String> = s.seats.iter().map(seat_label).collect();
    let mut tags = vec![("Event", "ChessForge game".to_string())];
    if seats.len() == 2 {
        tags.push(("White", seats[0].clone()));
        tags.push(("Black", seats[1].clone()));
    }
    s.game.pgn_with(&tags, &s.notes)
}

// ---- engine manager ----

#[tauri::command]
pub fn save_engine(state: State<'_, AppState>, spec: EngineSpec) -> Res<Vec<EngineSpec>> {
    let mut list = state.0.saved_engines();
    if spec.id.trim().is_empty() || spec.name.trim().is_empty() {
        return Err("engine needs an id and a name".into());
    }
    if let Backend::Uci { path } | Backend::Xboard { path } = &spec.backend {
        if !std::path::Path::new(path).is_file() {
            return Err(format!("no file at '{}'", path));
        }
    }
    list.retain(|e| e.id != spec.id);
    list.push(spec);
    lock(&state.0.db).set("engines", &serde_json::to_string(&list).map_err(|e| e.to_string())?)?;
    Ok(list)
}

#[tauri::command]
pub fn delete_engine(state: State<'_, AppState>, id: String) -> Res<Vec<EngineSpec>> {
    let mut list = state.0.saved_engines();
    list.retain(|e| e.id != id);
    if list.is_empty() {
        list.push(default_engine());
    }
    lock(&state.0.db).set("engines", &serde_json::to_string(&list).map_err(|e| e.to_string())?)?;
    Ok(list)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineProbe {
    name: String,
    /// "uci" or "xboard".
    protocol: &'static str,
    options: Vec<String>,
    supports_elo: bool,
    supports_skill: bool,
}

/// Validate a UCI binary: handshake, name and strength options.
#[tauri::command]
pub async fn test_engine(path: String) -> Res<EngineProbe> {
    tauri::async_runtime::spawn_blocking(move || {
        let e = match UciEngine::start(&path) {
            Ok(e) => e,
            Err(uci_err) => {
                // Not UCI: try XBoard / WinBoard.
                let x = crate::engines::xboard::XboardEngine::start(&path).map_err(|x_err| format!("{}; {}", uci_err, x_err))?;
                return Ok(EngineProbe { name: x.name.clone(), protocol: "xboard", options: vec![], supports_elo: false, supports_skill: false });
            }
        };
        Ok(EngineProbe {
            protocol: "uci",
            name: e.name.clone(),
            options: e.options.iter().map(|o| format!("{} ({})", o.name, o.kind)).collect(),
            supports_elo: e.has_option("UCI_Elo").is_some(),
            supports_skill: e.has_option("Skill Level").is_some(),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- stats / book ----

#[tauri::command]
pub fn get_stats(state: State<'_, AppState>) -> Stats {
    lock(&state.0.db).stats()
}

#[tauri::command]
pub fn book_here(state: State<'_, AppState>) -> Vec<crate::data::BookMove> {
    let (board, hash) = {
        let s = lock(&state.0.session);
        (s.game.rules.board.id.clone(), s.game.current().hash)
    };
    lock(&state.0.db).book_moves(&board, hash)
}

#[tauri::command]
pub fn stored_game_pgn(state: State<'_, AppState>, id: i64) -> Option<String> {
    lock(&state.0.db).game_pgn(id)
}

// ---- tournaments ----

#[tauri::command]
pub fn tournament_start(app: tauri::AppHandle, state: State<'_, AppState>, config: TournamentConfig) -> Res<TournamentState> {
    start_tournament(app, state.0.clone(), config)
}

/// Start a tournament on a background thread (the command and the nightly run).
pub(crate) fn start_tournament(app: tauri::AppHandle, inner: Arc<Inner>, config: TournamentConfig) -> Res<TournamentState> {
    if lock(&inner.tourney).running {
        return Err("a tournament is already running".into());
    }
    let rules = inner.rules_for(&config.board_id)?;
    tournament::validate(&config, &rules)?;
    let stop = Arc::new(AtomicBool::new(false));
    *lock(&inner.tourney_stop) = stop.clone();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let safe: String = config.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let out_dir = inner.paths.data.join("tournaments").join(format!("{}-{}", stamp, safe));
    {
        let mut t = lock(&inner.tourney);
        *t = TournamentState { running: true, name: config.name.clone(), ..Default::default() };
    }
    // Live viewing: every move of the current game is sent as a board view,
    // with roundtable banter when it is on.
    let live_app = app.clone();
    let (banter_on, lang) = {
        let db = lock(&inner.db);
        (db.get("banter").as_deref() == Some("true"), ui_lang(&db))
    };
    let personas = lock(&inner.catalog).personalities.clone();
    let banter_state = Mutex::new(crate::roundtable::Banter::default());
    let llm_inner = inner.clone();
    let on_move = move |g: &Game, round: &str, white: &EngineSpec, black: &EngineSpec, d: &Decision| {
        let seats = vec![Seat { human: false, engine: None, remote: None, partner: None }; 2];
        let banter = if banter_on {
            let mover = g.moves.last().map_or(0, |m| m.team);
            let (ms, os) = if mover == 0 { (white.style, black.style) } else { (black.style, white.style) };
            let lines = crate::roundtable::banter(&mut lock(&banter_state), &personas, g, mover, ms, Some((1 - mover, os)), d, &lang);
            crate::llm::maybe_rephrase(&llm_inner, lines, &lang)
        } else {
            vec![]
        };
        let _ = live_app.emit("tournament-live", LiveGame { round: round.to_string(), white: white.name.clone(), black: black.name.clone(), view: view_of(g, &seats, true, 0, None), banter });
    };
    let god = Arc::new(tournament::GodCtl::default());
    *lock(&inner.tourney_god) = god.clone();
    let runner = Runner { cfg: config, rules, db: inner.db.clone(), out_dir, state: inner.tourney.clone(), stop, on_move: Some(Box::new(on_move)), god };
    std::thread::spawn(move || {
        runner.run(&|st| {
            let _ = app.emit("tournament", st);
        });
    });
    let st = lock(&inner.tourney).clone();
    Ok(st)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveGame {
    round: String,
    white: String,
    black: String,
    view: GameView,
    banter: Vec<crate::roundtable::Line>,
}

/// Internal Elo leaderboard of your engines.
#[tauri::command]
pub fn leaderboard(state: State<'_, AppState>) -> Vec<crate::data::RatingRow> {
    lock(&state.0.db).leaderboard()
}

/// Most games a tournament may run at once on this machine.
#[tauri::command]
pub fn tournament_max_concurrency() -> u32 {
    tournament::max_concurrency()
}

#[tauri::command]
pub fn tournament_status(state: State<'_, AppState>) -> TournamentState {
    lock(&state.0.tourney).clone()
}

#[tauri::command]
pub fn tournament_stop(state: State<'_, AppState>) {
    lock(&state.0.tourney_stop).store(true, Ordering::Relaxed);
    lock(&state.0.tourney_god).update(|g| g.paused = false); // wake paused games so they end
}

#[tauri::command]
pub fn tournament_god_state(state: State<'_, AppState>) -> tournament::GodState {
    lock(&state.0.tourney_god).get()
}

/// God Mode in a running tournament (admin): pause/resume all games, lock
/// manual intervention, or force the next move of the game `round`.
#[tauri::command]
pub fn tournament_god(state: State<'_, AppState>, paused: Option<bool>, locked: Option<bool>, round: Option<String>, uci: Option<String>) -> Res<tournament::GodState> {
    require_admin(&state.0)?;
    let god = lock(&state.0.tourney_god).clone();
    if let (Some(r), Some(u)) = (round, uci) {
        let now = god.get();
        if now.locked && locked != Some(false) {
            return Err("manual intervention is locked".into());
        }
        // Only a move that is legal in that game right now (it is played on its next turn).
        if !now.legal.get(&r).is_some_and(|l| l.contains(&u)) {
            return Err("that move is not legal in that game now".into());
        }
        god.update(|g| {
            g.forced.insert(r, u);
        });
    }
    Ok(god.update(|g| {
        if let Some(p) = paused {
            g.paused = p;
        }
        if let Some(l) = locked {
            g.locked = l;
        }
    }))
}

// ---- license / admin / settings ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    admin: bool,
}

#[tauri::command]
pub fn license_status(state: State<'_, AppState>) -> LicenseStatus {
    LicenseStatus { admin: state.0.admin.load(Ordering::Relaxed) }
}

/// Enter the global admin code. A wrong code changes nothing.
#[tauri::command]
pub fn admin_login(state: State<'_, AppState>, key: String) -> Res<bool> {
    if !Db::license_verify(&key) {
        return Ok(false);
    }
    state.0.admin.store(true, Ordering::Relaxed);
    lock(&state.0.db).set_admin_unlocked(true)?;
    Ok(true)
}

/// Lock the admin tools again on this profile.
#[tauri::command]
pub fn admin_logout(state: State<'_, AppState>) -> Res<()> {
    state.0.admin.store(false, Ordering::Relaxed);
    let mut s = lock(&state.0.session);
    s.god_lock = false;
    drop(s);
    lock(&state.0.db).set_admin_unlocked(false)
}

fn require_admin(inner: &Inner) -> Res<()> {
    if inner.admin.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err("admin key required".into())
    }
}

#[tauri::command]
pub fn admin_reset_learning(state: State<'_, AppState>) -> Res<Stats> {
    require_admin(&state.0)?;
    let db = lock(&state.0.db);
    db.reset_learning()?;
    Ok(db.stats())
}

/// Re-scan mod folders (pieces/boards/themes/engine presets) without restarting.
#[tauri::command]
pub fn reload_mods(state: State<'_, AppState>) -> CatalogView {
    let inner = &state.0;
    *lock(&inner.catalog) = Catalog::load(&inner.paths.mod_dirs);
    lock(&inner.rules).retain(|k, _| k == "standard");
    catalog_view(inner)
}

// ---- safety net: backup / restore, welcome screen, continue last game ----

#[tauri::command]
pub fn backup_create(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> Res<()> {
    let inner = &state.0;
    if !path.to_ascii_lowercase().ends_with(".zip") {
        return Err("a backup file must end in .zip".into());
    }
    let db = lock(&inner.db);
    crate::backup::create(&db, &inner.paths.user_mods, std::path::Path::new(&path), &app.package_info().version.to_string())
}

/// Replace all local data with a backup, then reload mods. The UI reloads afterwards.
#[tauri::command]
pub fn backup_restore(state: State<'_, AppState>, path: String) -> Res<()> {
    let inner = &state.0;
    crate::lan::leave(inner, "the other player left the game");
    {
        let mut s = lock(&inner.session);
        interrupt(inner, &mut s);
    }
    {
        let mut db = lock(&inner.db);
        crate::backup::restore(&mut db, &inner.paths.user_mods, std::path::Path::new(&path))?;
    }
    reload(inner);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastGameInfo {
    board_id: String,
    plies: usize,
    seats: Vec<Seat>,
    ts: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WelcomeInfo {
    last: Option<LastGameInfo>,
    /// Your results as the Human seat (all boards).
    games: i64,
    wins: i64,
    draws: i64,
    losses: i64,
    puzzles: usize,
    puzzles_solved: usize,
    top_engine: Option<(String, i32)>,
    stored_games: i64,
}

#[tauri::command]
pub fn welcome_info(state: State<'_, AppState>) -> WelcomeInfo {
    let db = lock(&state.0.db);
    let st = db.stats();
    let human: Vec<_> = st.engines.iter().filter(|r| r.key == "Human").collect();
    let sum = |f: fn(&crate::data::StatRow) -> i64| human.iter().map(|r| f(r)).sum::<i64>();
    let puzzles = db.puzzles();
    let last = db.get("lastGame").and_then(|j| serde_json::from_str::<LastGame>(&j).ok()).map(|l| LastGameInfo { board_id: l.board_id, plies: l.moves.len(), seats: l.seats, ts: l.ts });
    WelcomeInfo {
        last,
        games: sum(|r| r.games),
        wins: sum(|r| r.wins),
        draws: sum(|r| r.draws),
        losses: sum(|r| r.losses),
        puzzles: puzzles.len(),
        puzzles_solved: puzzles.iter().filter(|p| p.solved).count(),
        top_engine: db.leaderboard().first().map(|r| (r.name.clone(), r.rating)),
        stored_games: st.stored_games,
    }
}

/// Rules of a board, with a per-game back-rank layout (Chess960) when given.
pub(crate) fn rules_with_layout(inner: &Inner, board_id: &str, layout: &Option<Vec<String>>) -> Res<Arc<Rules>> {
    match layout {
        Some(layout) => {
            let cat = lock(&inner.catalog);
            let mut b = cat.board(board_id).ok_or("the board of that game is not installed")?.clone();
            b.layout = layout.clone();
            Ok(Arc::new(Rules::compile(&b, &cat.pieces)?))
        }
        None => inner.rules_for(board_id),
    }
}

/// Rebuild the saved game in progress (replaying its moves) and continue it.
#[tauri::command]
pub fn continue_last(state: State<'_, AppState>) -> Res<GameView> {
    let inner = &state.0;
    let l: LastGame = lock(&inner.db).get("lastGame").and_then(|j| serde_json::from_str(&j).ok()).ok_or("there is no game to continue")?;
    let rules = rules_with_layout(inner, &l.board_id, &l.layout)?;
    validate_seats(&rules, &l.seats)?;
    let mut game = match &l.start_fen {
        Some(fen) if l.layout.is_none() => Game::from_position(rules.clone(), from_fen(&rules, fen)?),
        _ => Game::new(rules.clone()),
    };
    for m in &l.moves {
        game.play_uci(m)?;
    }
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = l.seats;
    s.game = game;
    s.recorded = false;
    Ok(game_view(&s))
}

// ---- data: PGN import, searchable database, opening explorer, exports ----

const MAX_PGN_BYTES: u64 = 10 * 1024 * 1024;

fn read_pgn_file(path: &str) -> Res<Vec<crate::core::pgn::PgnGame>> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_PGN_BYTES {
        return Err("the PGN file is larger than 10 MB".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let games = crate::core::pgn::parse_pgn(&text);
    if games.is_empty() {
        return Err("no games found in that file".into());
    }
    Ok(games.into_iter().take(5000).collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PgnSummary {
    index: usize,
    white: String,
    black: String,
    event: String,
    date: String,
    result: String,
    plies: usize,
    error: Option<String>,
}

/// List the games in a PGN file (each is checked by replaying it).
#[tauri::command]
pub fn pgn_read(state: State<'_, AppState>, path: String) -> Res<Vec<PgnSummary>> {
    let rules = state.0.rules_for("standard")?;
    Ok(read_pgn_file(&path)?
        .iter()
        .enumerate()
        .map(|(index, g)| {
            let replay = crate::core::pgn::replay(rules.clone(), g);
            PgnSummary {
                index,
                white: g.tag("White").unwrap_or("?").into(),
                black: g.tag("Black").unwrap_or("?").into(),
                event: g.tag("Event").unwrap_or("").into(),
                date: g.tag("Date").unwrap_or("").into(),
                result: if g.result.is_empty() { g.tag("Result").unwrap_or("*").into() } else { g.result.clone() },
                plies: g.sans.len(),
                error: replay.err(),
            }
        })
        .collect())
}

/// Keep the annotations read from a PGN with the game just loaded.
pub(crate) fn with_notes(inner: &Inner, notes: crate::core::annot::Notes, _v: GameView) -> GameView {
    let mut s = lock(&inner.session);
    let n = s.game.moves.len();
    s.notes = notes.into_iter().filter(|(p, a)| *p <= n && !a.is_empty()).collect();
    game_view(&s)
}

pub(crate) fn load_into_session(inner: &Inner, game: Game) -> GameView {
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; game.rules.n_teams()];
    s.game = game;
    s.recorded = true; // already stored, or someone else's game
    game_view(&s)
}

/// Open one game from a PGN file on the board (to replay, analyze or review).
#[tauri::command]
pub fn pgn_open(state: State<'_, AppState>, path: String, index: usize) -> Res<GameView> {
    let inner = &state.0;
    let games = read_pgn_file(&path)?;
    let g = games.get(index).ok_or("no such game in the file")?;
    let game = crate::core::pgn::replay(inner.rules_for("standard")?, g)?;
    let v = load_into_session(inner, game);
    Ok(with_notes(inner, g.notes.clone(), v))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    imported: usize,
    failed: usize,
}

/// Store every readable game of a PGN file in the database (searchable, not learned).
#[tauri::command]
pub fn pgn_import_db(state: State<'_, AppState>, path: String) -> Res<ImportResult> {
    let inner = &state.0;
    let rules = inner.rules_for("standard")?;
    let (mut imported, mut failed) = (0, 0);
    for g in read_pgn_file(&path)? {
        match crate::core::pgn::replay(rules.clone(), &g) {
            Ok(game) => {
                let seats = vec![g.tag("White").unwrap_or("?").to_string(), g.tag("Black").unwrap_or("?").to_string()];
                let tags: Vec<(&str, String)> = g.tags.iter().filter(|(k, _)| k != "Result").map(|(k, v)| (k.as_str(), v.clone())).collect();
                let mut rec = GameRecord::from_game(&game, seats, "{\"imported\":true}".into(), &tags);
                rec.imported = true;
                // Keep the file's own result (the game may have ended by resignation or time).
                let res = if g.result.is_empty() { g.tag("Result").unwrap_or("*").to_string() } else { g.result.clone() };
                rec.result = res;
                lock(&inner.db).record_game(&rec)?;
                imported += 1;
            }
            Err(_) => failed += 1,
        }
    }
    Ok(ImportResult { imported, failed })
}

#[tauri::command]
pub fn games_search(state: State<'_, AppState>, filter: crate::data::GameFilter) -> Res<Vec<crate::data::GameRow>> {
    let inner = &state.0;
    let rules = inner.rules_for("standard")?;
    lock(&inner.db).backfill_openings(rules, 500)?;
    Ok(lock(&inner.db).search_games(&filter))
}

/// Open a stored game on the board.
#[tauri::command]
pub fn stored_open(state: State<'_, AppState>, id: i64) -> Res<GameView> {
    let inner = &state.0;
    let (board, pgn) = {
        let db = lock(&inner.db);
        let board = db.search_games(&crate::data::GameFilter { limit: Some(1000), ..Default::default() }).into_iter().find(|r| r.id == id).map(|r| r.board_id).ok_or("game not found")?;
        (board, db.game_pgn(id).ok_or("game not found")?)
    };
    let rules = inner.rules_for(&board)?;
    let g = crate::core::pgn::parse_pgn(&pgn).into_iter().next().ok_or("the stored game could not be read")?;
    let game = crate::core::pgn::replay(rules, &g)?;
    let v = load_into_session(inner, game);
    Ok(with_notes(inner, g.notes.clone(), v))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerMove {
    uci: String,
    san: String,
    opening: Option<crate::core::eco::Opening>,
    /// A default-book line that continues with this move ("ECO name").
    book: Option<crate::core::eco::Opening>,
    games: i64,
    wins: i64,
    draws: i64,
    losses: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpeningInfo {
    current: Option<crate::core::eco::Opening>,
    moves: Vec<ExplorerMove>,
}

/// Opening explorer: the name of this line, plus each move's resulting opening
/// name and your own results with it.
#[tauri::command]
pub fn opening_info(state: State<'_, AppState>) -> OpeningInfo {
    let inner = &state.0;
    let s = lock(&inner.session);
    let g = &s.game;
    let r = &g.rules;
    if !r.standard {
        return OpeningInfo { current: None, moves: vec![] };
    }
    let pos = *g.current();
    let book = lock(&inner.db).book_moves(&r.board.id, pos.hash);
    let lines = crate::book::load(&lock(&inner.db));
    let cont = crate::book::continuations(&lines, r, &pos);
    let legal = r.legal_moves(&pos);
    let mut moves: Vec<ExplorerMove> = legal
        .iter()
        .map(|&m| {
            let mut child = pos;
            r.apply(&mut child, m, None);
            let uci = r.uci(m);
            let b = book.iter().find(|b| b.uci == uci);
            ExplorerMove {
                san: san(r, &pos, m, &legal),
                opening: crate::core::eco::lookup(r, &child),
                book: cont.iter().find(|(u, _)| *u == uci).map(|(_, i)| crate::core::eco::Opening { eco: lines[*i].eco.clone(), name: lines[*i].name.clone() }),
                games: b.map_or(0, |b| b.games),
                wins: b.map_or(0, |b| b.wins),
                draws: b.map_or(0, |b| b.draws),
                losses: b.map_or(0, |b| b.losses),
                uci,
            }
        })
        .filter(|m| m.games > 0 || m.opening.is_some() || m.book.is_some())
        .collect();
    moves.sort_by(|a, b| b.book.is_some().cmp(&a.book.is_some()).then(b.games.cmp(&a.games)).then(b.opening.is_some().cmp(&a.opening.is_some())));
    OpeningInfo { current: crate::core::eco::opening_of(g), moves }
}

#[tauri::command]
pub fn book_list(state: State<'_, AppState>) -> Vec<crate::book::BookLine> {
    crate::book::load(&lock(&state.0.db))
}

#[tauri::command]
pub fn book_save(state: State<'_, AppState>, lines: Vec<crate::book::BookLine>) -> Res<Vec<crate::book::BookLine>> {
    crate::book::save(&lock(&state.0.db), lines)
}

#[tauri::command]
pub fn book_reset(state: State<'_, AppState>) -> Res<Vec<crate::book::BookLine>> {
    crate::book::reset(&lock(&state.0.db))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frames {
    width: i32,
    height: i32,
    active: Vec<bool>,
    teams: Vec<TeamView>,
    /// One board per ply (0 = start), each a list of cells.
    frames: Vec<Vec<Option<CellView>>>,
    /// Last move (from, to) per frame.
    last: Vec<Option<(u8, u8)>>,
    hex: bool,
    /// The move that led to each frame (none for the start).
    sans: Vec<Option<String>>,
}

/// Every position of the current game, for GIF / image export.
#[tauri::command]
pub fn game_frames(state: State<'_, AppState>) -> Frames {
    let s = lock(&state.0.session);
    let g = &s.game;
    let r = &g.rules;
    let cells = |p: &crate::core::rules::Position| {
        (0..r.n_cells())
            .map(|c| {
                let x = p.cells[c];
                (!x.is_empty()).then(|| CellView { piece: r.kinds[x.k()].desc.id.clone(), team: x.team, frozen: x.flags & crate::core::rules::F_FROZEN != 0 })
            })
            .collect()
    };
    Frames {
        width: r.w,
        height: r.h,
        active: r.active.clone(),
        teams: r.teams.iter().map(|t| TeamView { name: t.name.clone(), color: t.color.clone() }).collect(),
        frames: g.positions.iter().map(cells).collect(),
        last: std::iter::once(None).chain(g.moves.iter().map(|m| Some((m.mv.from, m.mv.to)))).collect(),
        hex: r.board.hex,
        sans: std::iter::once(None).chain(g.moves.iter().map(|m| Some(m.san.clone()))).collect(),
    }
}

/// Write an exported image or video (chosen through the save dialog). The bytes
/// arrive as a raw binary body (a JSON array of numbers is far too slow for a
/// video); the path comes URL-encoded in the `path` header.
#[tauri::command]
pub fn save_bytes(request: tauri::ipc::Request<'_>) -> Res<()> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err("the file content must be sent as binary".into());
    };
    let path = request.headers().get("path").and_then(|v| v.to_str().ok()).and_then(percent_decode).ok_or("missing file path")?;
    write_export(&path, data)
}

/// `encodeURIComponent` undone; None for broken escapes or invalid UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn write_export(path: &str, data: &[u8]) -> Res<()> {
    let lower = path.to_ascii_lowercase();
    if ![".png", ".gif", ".mp4", ".webm", ".svg"].iter().any(|e| lower.ends_with(e)) {
        return Err("only .png, .gif, .mp4, .webm and .svg files can be saved here".into());
    }
    if data.len() > 200 * 1024 * 1024 {
        return Err("the image is too large".into());
    }
    std::fs::write(path, data).map_err(|e| e.to_string())
}

#[cfg(test)]
mod save_tests {
    #[test]
    fn export_paths_decode_and_only_media_files_are_written() {
        use super::{percent_decode, write_export};
        assert_eq!(percent_decode("C%3A%5CUsuarios%5CPe%C3%B1a%5Cpartida%201.webm").as_deref(), Some("C:\\Usuarios\\Peña\\partida 1.webm"));
        assert_eq!(percent_decode("bad%2"), None);
        assert_eq!(percent_decode("bad%zz"), None);
        let dir = std::env::temp_dir().join("chessforge-save-test");
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("v.webm");
        write_export(ok.to_str().unwrap(), b"abc").unwrap();
        assert_eq!(std::fs::read(&ok).unwrap(), b"abc");
        assert!(write_export(dir.join("x.exe").to_str().unwrap(), b"abc").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}

// ---- mod authoring: visual editors, save, export / import .zip ----

#[tauri::command]
pub fn piece_preview(state: State<'_, AppState>, piece: crate::core::descriptor::PieceDesc) -> Res<Vec<crate::modkit::Reach>> {
    let cat = lock(&state.0.catalog);
    crate::modkit::preview_piece(&piece, &cat.pieces)
}

/// Validate a board; `extra` are unsaved pieces from the piece editor.
#[tauri::command]
pub fn board_validate(state: State<'_, AppState>, board: crate::core::descriptor::BoardDesc, extra: Vec<crate::core::descriptor::PieceDesc>) -> Res<()> {
    let mut pieces = lock(&state.0.catalog).pieces.clone();
    pieces.retain(|p| !extra.iter().any(|e| e.id == p.id));
    pieces.extend(extra);
    crate::modkit::validate_board(&board, &pieces)
}

fn reload(inner: &Inner) -> CatalogView {
    *lock(&inner.catalog) = Catalog::load(&inner.paths.mod_dirs);
    lock(&inner.rules).retain(|k, _| k == "standard");
    catalog_view(inner)
}

/// Save editor output as a mod in your user mods folder and reload mods.
#[tauri::command]
pub fn mod_save(state: State<'_, AppState>, draft: crate::modkit::ModDraft) -> Res<CatalogView> {
    let inner = &state.0;
    let dir = crate::modkit::save_mod(&inner.paths.user_mods, &draft)?;
    let view = reload(inner);
    let errors = lock(&inner.catalog).mods.iter().find(|m| std::path::Path::new(&m.path) == dir).map(|m| m.errors.clone()).unwrap_or_default();
    if !errors.is_empty() {
        return Err(format!("the mod has errors: {}", errors.join("; ")));
    }
    Ok(view)
}

/// Export an installed mod (by its folder, as listed in the catalog) to a .zip file.
#[tauri::command]
pub fn mod_export(state: State<'_, AppState>, mod_path: String, out: String) -> Res<()> {
    let known = lock(&state.0.catalog).mods.iter().any(|m| m.path == mod_path);
    if !known {
        return Err("unknown mod".into());
    }
    crate::modkit::export_zip(std::path::Path::new(&mod_path), std::path::Path::new(&out))
}

/// Install a mod from a .zip file (validated before it is installed).
#[tauri::command]
pub fn mod_import(state: State<'_, AppState>, zip: String, overwrite: bool) -> Res<CatalogView> {
    let inner = &state.0;
    let others: Vec<std::path::PathBuf> = inner.paths.mod_dirs.iter().filter(|d| **d != inner.paths.user_mods).cloned().collect();
    crate::modkit::import_zip(std::path::Path::new(&zip), &inner.paths.user_mods, &others, overwrite)?;
    Ok(reload(inner))
}

/// Read an SVG chosen for a piece's art (size-limited, sanitized).
#[tauri::command]
pub fn read_svg(path: String) -> Res<String> {
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > 256 * 1024 {
        return Err("the SVG file is larger than 256 KB".into());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if !text.contains("<svg") {
        return Err("that file is not an SVG".into());
    }
    Ok(crate::mods::sanitize_svg(&text))
}

const SETTING_KEYS: [&str; 10] = ["updateEnabled", "pruneCap", "ui", "lanEnabled", "chatSave", "banter", "llmEndpoint", "llmModel", "tzOffset", "syzygyPath"];

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> HashMap<String, String> {
    let db = lock(&state.0.db);
    SETTING_KEYS.iter().filter_map(|k| db.get(k).map(|v| (k.to_string(), v))).collect()
}

#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, key: String, value: String) -> Res<()> {
    if !SETTING_KEYS.contains(&key.as_str()) {
        return Err(format!("unknown setting '{}'", key));
    }
    if key == "pruneCap" && value.parse::<u32>().map(|v| v < 10).unwrap_or(true) {
        return Err("pruneCap must be a number >= 10".into());
    }
    if key == "tzOffset" && value.parse::<i64>().map(|v| !(-900..=900).contains(&v)).unwrap_or(true) {
        return Err("tzOffset must be minutes between -900 and 900".into());
    }
    if key == "llmEndpoint" && !value.is_empty() {
        crate::llm::check_endpoint(&value)?;
    }
    if key == "syzygyPath" {
        // Load first: a folder without tables is refused, not stored.
        let n = crate::engines::forgemax::syzygy::set_path(&value)?;
        if n == 0 && !value.trim().is_empty() {
            return Err(format!("no Syzygy tables (.rtbw/.rtbz) in {}", value.trim()));
        }
    }
    let db = lock(&state.0.db);
    db.set(&key, &value)?;
    if key == "pruneCap" {
        db.prune()?;
    }
    drop(db);
    if key == "lanEnabled" && value != "true" {
        crate::lan::leave(&state.0, "the other player left the game");
    }
    Ok(())
}

// ---- visual stats ----

#[tauri::command]
pub fn stats_visual(state: State<'_, AppState>) -> Res<crate::profile::VisualStats> {
    let inner = &state.0;
    let tz = lock(&inner.db).get("tzOffset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let rows: HashMap<i64, (i64, String)> = lock(&inner.db).human_games().into_iter().map(|g| (g.id, (g.ts, g.result))).collect();
    let games: Vec<(Game, u8, i64, f64)> = my_games(inner)?
        .into_iter()
        .filter_map(|(id, g, me, _)| {
            let (ts, result) = rows.get(&id)?;
            let team = g.rules.teams.get(me as usize)?.name.clone();
            Some((g, me, *ts, crate::profile::score_for(result, &team)))
        })
        .collect();
    Ok(crate::profile::visual(&games, tz))
}

// ---- correspondence without a network: a small file per move ----

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrFile {
    app: String,
    kind: String,
    version: u32,
    board_id: String,
    #[serde(default)]
    layout: Option<Vec<String>>,
    #[serde(default)]
    start_fen: Option<String>,
    moves: Vec<String>,
    white: String,
    black: String,
    #[serde(default)]
    notes: crate::core::annot::Notes,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrView {
    view: GameView,
    white: String,
    black: String,
    /// Moves played so far.
    plies: usize,
}

/// Save the current game as a correspondence file (send it however you like).
#[tauri::command]
pub fn corr_export(state: State<'_, AppState>, path: String, white: String, black: String) -> Res<()> {
    corr_write(&state.0, &path, &white, &black)
}

fn corr_write(inner: &Inner, path: &str, white: &str, black: &str) -> Res<()> {
    if !path.to_ascii_lowercase().ends_with(".cfcorr") {
        return Err("a correspondence file must end in .cfcorr".into());
    }
    let s = lock(&inner.session);
    let g = &s.game;
    if g.rules.n_teams() != 2 {
        return Err("correspondence needs a 2-player board".into());
    }
    let clean = |x: &str| x.chars().filter(|c| !c.is_control()).take(40).collect::<String>();
    let file = CorrFile {
        app: "ChessForge".into(),
        kind: "correspondence".into(),
        version: 1,
        board_id: g.rules.board.id.clone(),
        layout: g.rules.board.random_back_rank.then(|| g.rules.board.layout.clone()),
        start_fen: g.start_fen.clone().filter(|f| Some(f.clone()) != to_fen(&g.rules, &g.rules.start)),
        moves: g.moves.iter().map(|m| m.uci.clone()).collect(),
        white: clean(white),
        black: clean(black),
        notes: s.notes.clone(),
    };
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("{}: {}", path, e))
}

/// Open a correspondence file: every move is replayed and checked by the core;
/// you continue the game on this computer (both sides are human seats).
#[tauri::command]
pub fn corr_import(state: State<'_, AppState>, path: String) -> Res<CorrView> {
    corr_read(&state.0, &path)
}

fn corr_read(inner: &Inner, path: &str) -> Res<CorrView> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {}", path, e))?;
    if meta.len() > 1_000_000 {
        return Err("this is not a ChessForge correspondence file".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {}", path, e))?;
    let f: CorrFile = serde_json::from_str(&text).map_err(|_| "this is not a ChessForge correspondence file".to_string())?;
    if f.app != "ChessForge" || f.kind != "correspondence" || f.version != 1 || f.moves.len() > 2_000 {
        return Err("this is not a ChessForge correspondence file".into());
    }
    let rules = rules_with_layout(inner, &f.board_id, &f.layout)?;
    if rules.n_teams() != 2 {
        return Err("correspondence needs a 2-player board".into());
    }
    let mut game = match &f.start_fen {
        Some(fen) => Game::from_position(rules.clone(), from_fen(&rules, fen)?),
        None => Game::new(rules.clone()),
    };
    for (i, m) in f.moves.iter().enumerate() {
        game.play_uci(m).map_err(|_| format!("move {} in the file is illegal ({})", i + 1, m))?;
    }
    let plies = game.moves.len();
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    s.game = game;
    s.recorded = false;
    s.notes = f.notes.into_iter().filter(|(p, a)| *p <= plies && !a.is_empty()).map(|(p, a)| (p, a.cleaned(|sq| rules.parse_sq(sq).is_some()))).collect();
    Ok(CorrView { view: game_view(&s), white: f.white, black: f.black, plies })
}

// ---- local profiles ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesView {
    active: String,
    list: Vec<crate::profiles::Profile>,
    /// Data lives beside the program (portable mode).
    portable: bool,
    data_dir: String,
}

fn profiles_view(inner: &Inner) -> ProfilesView {
    let r = crate::profiles::Registry::load(&inner.paths.data);
    let portable = std::env::current_exe().ok().and_then(|e| e.parent().and_then(crate::profiles::portable_data)).is_some();
    ProfilesView { active: r.active, list: r.list, portable, data_dir: inner.paths.data.display().to_string() }
}

#[tauri::command]
pub fn profiles_list(state: State<'_, AppState>) -> ProfilesView {
    profiles_view(&state.0)
}

/// Create a profile: a fresh database that inherits the admin key, your
/// preferences and engine list (not your games or stats).
#[tauri::command]
pub fn profile_create(state: State<'_, AppState>, name: String) -> Res<ProfilesView> {
    let inner = &state.0;
    let data = &inner.paths.data;
    let mut r = crate::profiles::Registry::load(data);
    let id = r.add(&name)?;
    let path = crate::profiles::db_path(data, &id);
    std::fs::create_dir_all(path.parent().expect("profiles dir")).map_err(|e| e.to_string())?;
    {
        let fresh = Db::open(&path)?;
        let cur = lock(&inner.db);
        for k in crate::profiles::INHERITED {
            if let Some(v) = cur.get(k) {
                fresh.set(k, &v)?;
            }
        }
        fresh.license_init()?;
    }
    r.save(data)?;
    Ok(profiles_view(inner))
}

/// Switch to another profile; the UI reloads afterwards.
#[tauri::command]
pub fn profile_switch(state: State<'_, AppState>, id: String) -> Res<ProfilesView> {
    let inner = &state.0;
    let data = &inner.paths.data;
    let mut r = crate::profiles::Registry::load(data);
    if !r.list.iter().any(|p| p.id == id) {
        return Err("unknown profile".into());
    }
    crate::lan::leave(inner, "the other player left the game");
    let db = Db::open(&crate::profiles::db_path(data, &id))?;
    db.license_init()?;
    *lock(&inner.db) = db;
    {
        let mut s = lock(&inner.session);
        interrupt(inner, &mut s);
        s.chat.clear();
        s.training = Training::default();
        s.notes.clear();
        s.clock = None;
        s.trainer = None;
        s.game = Game::new(inner.rules_for("standard")?);
        s.recorded = false;
    }
    r.active = id;
    r.save(data)?;
    Ok(profiles_view(inner))
}

/// Delete a profile and its data (not the main or the active one).
#[tauri::command]
pub fn profile_delete(state: State<'_, AppState>, id: String) -> Res<ProfilesView> {
    let inner = &state.0;
    let data = &inner.paths.data;
    let mut r = crate::profiles::Registry::load(data);
    r.remove(&id)?;
    let path = crate::profiles::db_path(data, &id);
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", path.display(), suffix));
    }
    r.save(data)?;
    Ok(profiles_view(inner))
}

// ---- annotations ----

/// Set (or clear, when empty) the annotation of `ply` (0 = before the first move).
#[tauri::command]
pub fn annotate(state: State<'_, AppState>, ply: usize, note: crate::core::annot::Annotation) -> Res<GameView> {
    let mut s = lock(&state.0.session);
    if ply > s.game.moves.len() {
        return Err("there is no such move".into());
    }
    let r = s.game.rules.clone();
    let note = note.cleaned(|sq| r.parse_sq(sq).is_some());
    if note.is_empty() {
        s.notes.remove(&ply);
    } else {
        s.notes.insert(ply, note);
    }
    Ok(game_view(&s))
}

// ---- training: daily plan, spaced repetition, guess the move, calculate, veil, repertoire ----

/// Today's day number in the user's timezone (offset sent by the UI at start).
fn today(inner: &Inner) -> i64 {
    let tz = lock(&inner.db).get("tzOffset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    crate::training::local_day(crate::chat::now_secs() as i64, tz)
}

fn daily_bump(inner: &Inner, kind: &str) {
    let day = today(inner);
    if let Err(e) = lock(&inner.db).daily_add(day, kind) {
        eprintln!("daily plan: {}", e);
    }
}

/// When a game ends: a guided endgame counts once for today's plan, and a
/// campaign level is marked won (unlocking the next one and its reward).
fn endgame_done(inner: &Inner, s: &mut Session) {
    let outcome = s.game.outcome();
    if outcome == Outcome::Ongoing || s.training.counted {
        return;
    }
    if s.training.endgame {
        s.training.counted = true;
        daily_bump(inner, "endgame");
    }
    if let Some(level) = s.training.campaign.and_then(crate::campaign::level) {
        s.training.counted = true;
        let winner = match outcome {
            Outcome::Win { team, .. } => Some(team),
            _ => None,
        };
        if crate::campaign::succeeded(level, winner) {
            let db = lock(&inner.db);
            let mut p = crate::campaign::Progress::parse(db.get("campaign").as_deref());
            if p.complete(level.id) {
                if let Ok(j) = serde_json::to_string(&p) {
                    let _ = db.set("campaign", &j);
                }
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelView {
    #[serde(flatten)]
    level: crate::campaign::Level,
    done: bool,
    unlocked: bool,
    /// The reward theme's name, if this level unlocks one.
    reward: Option<String>,
}

#[tauri::command]
pub fn campaign_list(state: State<'_, AppState>) -> Vec<LevelView> {
    let inner = &state.0;
    let p = crate::campaign::Progress::parse(lock(&inner.db).get("campaign").as_deref());
    let cat = lock(&inner.catalog);
    crate::campaign::LEVELS
        .iter()
        .map(|l| LevelView {
            level: l.clone(),
            done: p.is_done(l.id),
            unlocked: p.unlocked(l.id),
            reward: cat.themes.iter().find(|t| t.reward.as_deref() == Some(l.id)).map(|t| t.name.clone()),
        })
        .collect()
}

/// Play a campaign level (it must be unlocked) against its rival.
#[tauri::command]
pub fn campaign_start(state: State<'_, AppState>, id: String) -> Res<GameView> {
    let inner = &state.0;
    let level = crate::campaign::level(&id).ok_or("unknown campaign level")?;
    if !crate::campaign::Progress::parse(lock(&inner.db).get("campaign").as_deref()).unlocked(level.id) {
        return Err("win the previous level first".into());
    }
    let persona = lock(&inner.catalog).personalities.iter().find(|p| p.id == level.rival).cloned().ok_or("the campaign rivals are not installed")?;
    let rules = inner.rules_for("standard")?;
    let pos = match level.fen {
        Some(f) => from_fen(&rules, f)?,
        None => rules.start,
    };
    let mut bot = crate::roundtable::spec_for(&persona, 800);
    bot.name = persona.name_in(&ui_lang(&lock(&inner.db)));
    bot.elo = Some(level.elo);
    bot.persona = Some(persona.id.clone());
    let mut seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    seats[1 - level.color as usize] = Seat { human: false, engine: Some(bot), remote: None, partner: None };
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = seats;
    s.game = if level.fen.is_some() { Game::from_position(rules, pos) } else { Game::new(rules) };
    s.training.campaign = Some(level.id);
    s.recorded = false;
    Ok(game_view(&s))
}

fn rep_lines(inner: &Inner, g: &Game, side: u8) -> Vec<(String, i64, i64)> {
    lock(&inner.db).rep_moves(side, g.current().hash).into_iter().map(|(_, san, _)| (san, 0, 0)).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyStatus {
    today: crate::training::DayProgress,
    goals: [u32; 3],
    done: bool,
    streak: u32,
    best_streak: u32,
    /// Spaced-repetition cards due now / in total.
    due: usize,
    cards: i64,
    /// Suggestions: a puzzle to do, an opening card due, an endgame for today.
    puzzle: Option<i64>,
    opening: Option<String>,
    endgame: &'static str,
}

#[tauri::command]
pub fn daily_status(state: State<'_, AppState>) -> DailyStatus {
    let inner = &state.0;
    let day = today(inner);
    let db = lock(&inner.db);
    let now = crate::chat::now_secs() as i64;
    let (due, cards) = db.srs_due(now, 200);
    let complete = db.daily_complete_days();
    let progress = db.daily_get(day);
    let puzzle = due.iter().find(|c| c.kind == "puzzle").and_then(|c| c.item.parse().ok()).or_else(|| db.puzzles().iter().find(|p| !p.solved).map(|p| p.id));
    let kinds: Vec<&'static str> = crate::learn::ENDGAMES.iter().map(|(k, _)| *k).collect();
    DailyStatus {
        done: progress.complete(),
        today: progress,
        goals: [crate::training::GOAL_PUZZLES, crate::training::GOAL_OPENING, crate::training::GOAL_ENDGAME],
        streak: crate::training::streak(&complete, day),
        best_streak: crate::training::best_streak(&complete),
        due: due.len(),
        cards,
        puzzle,
        opening: due.iter().find(|c| c.kind == "opening").map(|c| c.item.clone()),
        endgame: kinds[(day.rem_euclid(kinds.len() as i64)) as usize],
    }
}

#[tauri::command]
pub fn srs_due_list(state: State<'_, AppState>) -> Vec<crate::training::Card> {
    lock(&state.0.db).srs_due(crate::chat::now_secs() as i64, 50).0
}

fn parse_opening_item(item: &str) -> Res<(String, u8)> {
    let (fen, team) = item.rsplit_once('|').ok_or("unknown card")?;
    Ok((fen.to_string(), team.parse::<u8>().map_err(|_| "unknown card")?.min(1)))
}

/// Load an opening card: the position where you left your book; you play `team`.
#[tauri::command]
pub fn srs_opening_load(state: State<'_, AppState>, item: String) -> Res<GameView> {
    let inner = &state.0;
    let (fen, _) = parse_opening_item(&item)?;
    let rules = inner.rules_for("standard")?;
    let pos = from_fen(&rules, &fen)?;
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    s.game = Game::from_position(rules, pos);
    s.training.drill = Some(item);
    s.recorded = true;
    Ok(game_view(&s))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrillResult {
    correct: bool,
    /// Your book moves at the position (SAN).
    book: Vec<String>,
    view: GameView,
}

/// Answer an opening card: any move from your book counts.
#[tauri::command]
pub fn srs_opening_attempt(state: State<'_, AppState>, uci: String) -> Res<DrillResult> {
    let inner = &state.0;
    let mut s = lock(&inner.session);
    let item = s.training.drill.clone().ok_or("there is no card being drilled")?;
    if s.game.cursor != 0 {
        return Err("there is no card being drilled".into());
    }
    let book: Vec<String> = book_lines(inner, &s.game).into_iter().map(|(san, _, _)| san).collect();
    let r = s.game.rules.clone();
    let pos = *s.game.current();
    let legal = r.legal_moves(&pos);
    let mv = legal.iter().copied().find(|&m| r.uci(m) == uci).ok_or_else(|| format!("illegal move {}", uci))?;
    let correct = book.contains(&san(&r, &pos, mv, &legal));
    {
        let db = lock(&inner.db);
        let now = crate::chat::now_secs() as i64;
        let mut c = db.srs_get("opening", &item).unwrap_or_else(|| crate::training::Card::new("opening", &item, now));
        c.review(correct, now);
        db.srs_put(&c)?;
    }
    if correct {
        s.game.play_uci(&uci)?;
        daily_bump(inner, "opening");
    }
    Ok(DrillResult { correct, book, view: game_view(&s) })
}

/// A stored standard game, replayed (by id, or a random one with enough moves).
fn pick_game(inner: &Inner, id: Option<i64>, min_plies: i64) -> Res<(Game, String, String)> {
    let rules = inner.rules_for("standard")?;
    let pgn = match id {
        Some(id) => lock(&inner.db).game_pgn(id).ok_or("game not found")?,
        None => lock(&inner.db).random_game(min_plies).map(|(_, p)| p).ok_or("there is no stored game long enough")?,
    };
    let parsed = crate::core::pgn::parse_pgn(&pgn);
    let pg = parsed.first().ok_or("game not found")?;
    let g = crate::core::pgn::replay(rules, pg)?;
    let tag = |k: &str| pg.tags.iter().find(|(t, _)| t == k).map(|(_, v)| v.clone()).unwrap_or_default();
    Ok((g, tag("White"), tag("Black")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuessView {
    view: GameView,
    side: u8,
    score: u32,
    max: u32,
    idx: usize,
    total: usize,
    white: String,
    black: String,
    /// The last guess (none right after starting).
    last: Option<GuessLast>,
    done: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuessLast {
    yours: String,
    real: String,
    best: Option<String>,
    points: u32,
}

/// Play the game's own moves until it is `side`'s turn (or the game ends).
fn guess_advance(s: &mut Session) -> Res<()> {
    let Some(g) = s.training.guess.as_mut() else { return Ok(()) };
    while g.idx < g.moves.len() && s.game.current().side != g.side {
        s.game.play_uci(&g.moves[g.idx])?;
        g.idx += 1;
    }
    Ok(())
}

fn guess_view(s: &Session, last: Option<GuessLast>) -> GuessView {
    let g = s.training.guess.as_ref().expect("guess running");
    GuessView { view: game_view(s), side: g.side, score: g.score, max: g.max, idx: g.idx, total: g.moves.len(), white: g.white.clone(), black: g.black.clone(), last, done: g.idx >= g.moves.len() }
}

/// Guess the move: replay a stored game; at each of `side`'s turns you guess.
#[tauri::command]
pub fn guess_start(state: State<'_, AppState>, game_id: Option<i64>, side: u8, classic: Option<String>) -> Res<GuessView> {
    let inner = &state.0;
    let (full, white, black) = match classic {
        Some(nick) => crate::studio::classic_game(inner, &nick)?,
        None => pick_game(inner, game_id, 20)?,
    };
    let mut s = lock(&inner.session);
    interrupt(inner, &mut s);
    crate::lan::drop_link(inner, &mut s, "the other player left the game");
    s.chat.clear();
    s.training = Training::default();
    s.notes.clear();
    s.clock = None;
    s.trainer = None;
    s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
    s.game = Game::from_position(full.rules.clone(), full.positions[0]);
    s.recorded = true;
    s.training.guess = Some(GuessState { moves: full.moves.iter().map(|m| m.uci.clone()).collect(), side: side.min(1), idx: 0, score: 0, max: 0, white, black });
    guess_advance(&mut s)?;
    Ok(guess_view(&s, None))
}

#[tauri::command]
pub async fn guess_move(state: State<'_, AppState>, uci: String) -> Res<GuessView> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (input, real) = {
            let s = lock(&inner.session);
            let g = s.training.guess.as_ref().ok_or("guess the move is not running")?;
            if g.idx >= g.moves.len() || s.game.current().side != g.side || !s.game.at_tip() {
                return Err("it is not your turn to guess".to_string());
            }
            (search_input(&s.game), g.moves[g.idx].clone())
        };
        let r = input.rules.clone();
        let legal = r.legal_moves(&input.pos);
        let to_san = |u: &str| legal.iter().copied().find(|&m| r.uci(m) == u).map(|m| san(&r, &input.pos, m, &legal));
        let yours = to_san(&uci).ok_or_else(|| format!("illegal move {}", uci))?;
        let mut spec = default_engine();
        spec.move_time_ms = 300;
        let best = EngineHost::default().think(&spec, &input, true, None).ok().map(|d| d.uci);
        let points = crate::training::guess_points(&uci, &real, best.as_deref());
        let last = GuessLast { yours, real: to_san(&real).unwrap_or_default(), best: best.as_deref().and_then(to_san), points };
        let mut s = lock(&inner.session);
        let g = s.training.guess.as_mut().ok_or("guess the move is not running")?;
        g.score += points;
        g.max += 2;
        g.idx += 1;
        s.game.play_uci(&real)?;
        guess_advance(&mut s)?;
        Ok(guess_view(&s, Some(last)))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcView {
    view: GameView,
    /// The moves to play in your head (SAN), from the frozen position.
    line: Vec<String>,
    /// Who moves after the line.
    to_move: u8,
}

/// Calculate 3 moves: a frozen position from a stored game and the next three
/// moves as text; find the best move in the final position without seeing it.
#[tauri::command]
pub fn calc_start(state: State<'_, AppState>) -> Res<CalcView> {
    let inner = &state.0;
    for _ in 0..8 {
        let (full, _, _) = pick_game(inner, None, 20)?;
        let n = full.moves.len();
        if n < 16 {
            continue;
        }
        let k = 8 + (Rng::from_time().next_u64() as usize % (n - 12));
        let final_pos = full.positions[k + 3];
        let tail = Game::from_position(full.rules.clone(), final_pos);
        if tail.outcome() != Outcome::Ongoing || tail.legal().is_empty() {
            continue;
        }
        let line: Vec<String> = full.moves[k..k + 3].iter().map(|m| m.san.clone()).collect();
        let ucis: Vec<String> = full.moves[k..k + 3].iter().map(|m| m.uci.clone()).collect();
        let history = full.positions[..=k + 3].iter().map(|p| p.hash).collect();
        let mut s = lock(&inner.session);
        interrupt(inner, &mut s);
        crate::lan::drop_link(inner, &mut s, "the other player left the game");
        s.chat.clear();
        s.training = Training::default();
    s.notes.clear();
        s.clock = None;
        s.trainer = None;
        s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }; 2];
        s.game = Game::from_position(full.rules.clone(), full.positions[k]);
        s.recorded = true;
        s.training.calc = Some(CalcState { line: ucis, final_pos, history });
        return Ok(CalcView { view: game_view(&s), line, to_move: final_pos.side });
    }
    Err("there is no stored game long enough".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcResult {
    points: u32,
    yours: String,
    best: String,
    /// Moves within 60 centipawns of the best (SAN, up to three).
    good: Vec<String>,
    /// The board now shows the line played out.
    view: GameView,
}

#[tauri::command]
pub async fn calc_answer(state: State<'_, AppState>, answer: String) -> Res<CalcResult> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (rules, pos, history) = {
            let s = lock(&inner.session);
            let c = s.training.calc.as_ref().ok_or("calculate is not running")?;
            (s.game.rules.clone(), c.final_pos, c.history.clone())
        };
        let legal = rules.legal_moves(&pos);
        let clean = |x: &str| x.trim().trim_end_matches(['+', '#', '!', '?']).to_string();
        let mv = legal
            .iter()
            .copied()
            .find(|&m| rules.uci(m) == answer.trim() || clean(&san(&rules, &pos, m, &legal)) == clean(&answer))
            .ok_or_else(|| format!("illegal move {}", answer.trim()))?;
        let input = SearchInput { rules: rules.clone(), pos, history, start_fen: None, moves: vec![] };
        let mut spec = default_engine();
        spec.move_time_ms = 600;
        let d = EngineHost::default().think(&spec, &input, true, None)?;
        let ranked: Vec<(String, i32)> = d.ranked.iter().map(|m| (m.uci.clone(), m.score)).collect();
        let to_san = |u: &str| legal.iter().copied().find(|&m| rules.uci(m) == u).map(|m| san(&rules, &pos, m, &legal)).unwrap_or_default();
        let points = crate::training::calc_points(&rules.uci(mv), &ranked);
        let top = ranked.first().map(|r| r.1).unwrap_or(0);
        let good = ranked.iter().filter(|(_, s)| top - s <= 60).take(3).map(|(u, _)| to_san(u)).collect();
        let mut s = lock(&inner.session);
        let c = s.training.calc.take().ok_or("calculate is not running")?;
        for u in &c.line {
            s.game.play_uci(u)?;
        }
        Ok(CalcResult { points, yours: san(&rules, &pos, mv, &legal), best: ranked.first().map(|r| to_san(&r.0)).unwrap_or_default(), good, view: game_view(&s) })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Board visibility for training: "off", "ghost" (pieces without identity) or "blind".
#[tauri::command]
pub fn set_veil(state: State<'_, AppState>, mode: crate::training::Veil) -> GameView {
    let mut s = lock(&state.0.session);
    s.veil = mode;
    game_view(&s)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepMove {
    uci: String,
    san: String,
    note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepView {
    /// Your stored moves at the current position.
    here: Vec<RepMove>,
    /// Moves in this repertoire.
    total: i64,
    /// The move that led here (can be added), if any.
    last: Option<String>,
}

fn rep_view(inner: &Inner, s: &Session, side: u8) -> RepView {
    let db = lock(&inner.db);
    let g = &s.game;
    RepView {
        here: db.rep_moves(side, g.current().hash).into_iter().map(|(uci, san, note)| RepMove { uci, san, note }).collect(),
        total: db.rep_count(side),
        last: (g.cursor > 0).then(|| g.moves[g.cursor - 1].san.clone()),
    }
}

/// Add the move that led to the board position to your repertoire for `side`.
#[tauri::command]
pub fn rep_add(state: State<'_, AppState>, side: u8, note: String) -> Res<RepView> {
    let inner = &state.0;
    let s = lock(&inner.session);
    if !s.game.rules.standard {
        return Err("the repertoire is for standard chess".into());
    }
    let k = s.game.cursor.checked_sub(1).ok_or("play or select the move to add first")?;
    let m = &s.game.moves[k];
    let note: String = note.chars().filter(|c| !c.is_control()).take(200).collect();
    lock(&inner.db).rep_add(side.min(1), s.game.positions[k].hash, &m.uci, &m.san, note.trim())?;
    Ok(rep_view(inner, &s, side.min(1)))
}

#[tauri::command]
pub fn rep_here(state: State<'_, AppState>, side: u8) -> RepView {
    let s = lock(&state.0.session);
    rep_view(&state.0, &s, side.min(1))
}

#[tauri::command]
pub fn rep_delete(state: State<'_, AppState>, side: u8, uci: String) -> Res<RepView> {
    let inner = &state.0;
    let s = lock(&inner.session);
    lock(&inner.db).rep_delete(side.min(1), s.game.current().hash, &uci)?;
    Ok(rep_view(inner, &s, side.min(1)))
}

// ---- your rating and weakness map (profile.rs) ----

const PROFILE_MS: u64 = 250;

/// Your rated games: standard chess, you against an engine with an ELO setting.
pub(crate) fn rated_games(db: &Db) -> (Vec<crate::profile::RatedGame>, usize) {
    let mut out = Vec::new();
    let mut unrated = 0;
    for g in db.human_games() {
        let Ok(seats) = serde_json::from_str::<Vec<Seat>>(&g.settings) else { continue };
        // 2 v 2 games are not rated (two people share a side).
        if g.board_id != "standard" || seats.len() != 2 || seats.iter().filter(|s| s.human).count() != 1 || seats.iter().any(|s| s.partner.is_some()) {
            continue;
        }
        let me = seats.iter().position(|s| s.human).expect("one human");
        let opp = &seats[1 - me];
        let Some(e) = opp.engine.as_ref().filter(|_| opp.remote.is_none()) else { continue };
        match e.elo {
            Some(elo) => out.push(crate::profile::RatedGame { ts: g.ts, opponent: seat_label(opp), opponent_elo: elo, score: crate::profile::score_for(&g.result, if me == 0 { "White" } else { "Black" }) }),
            None => unrated += 1,
        }
    }
    (out, unrated)
}

#[tauri::command]
pub fn profile_rating(state: State<'_, AppState>) -> crate::profile::MyRating {
    let (games, unrated) = rated_games(&lock(&state.0.db));
    crate::profile::rate(&games, unrated)
}

/// Your standard games (one Human seat) as replayed games, with your team and clocks.
pub(crate) fn my_games(inner: &Inner) -> Res<Vec<(i64, Game, u8, Option<Vec<Option<i64>>>)>> {
    let rules = inner.rules_for("standard")?;
    let rows = lock(&inner.db).human_games();
    Ok(rows
        .into_iter()
        .filter(|g| g.board_id == "standard")
        .filter_map(|g| {
            let seats: Vec<Seat> = serde_json::from_str(&g.settings).ok()?;
            let me = (seats.iter().filter(|s| s.human).count() == 1 && seats.iter().all(|s| s.partner.is_none())).then(|| seats.iter().position(|s| s.human)).flatten()? as u8;
            let parsed = crate::core::pgn::parse_pgn(&g.pgn);
            let game = crate::core::pgn::replay(rules.clone(), parsed.first()?).ok()?;
            let clocks = g.clocks.as_deref().and_then(|c| serde_json::from_str(c).ok());
            (!game.moves.is_empty()).then_some((g.id, game, me, clocks))
        })
        .collect())
}

pub(crate) fn profile_weakness_now(inner: &Inner) -> Res<crate::profile::Weakness> {
    let mut done = Vec::new();
    let mut pending = 0;
    for (id, game, me, clocks) in my_games(inner)? {
        let key = rv::review_key(&game, PROFILE_MS);
        match lock(&inner.db).review(&key).and_then(|j| serde_json::from_str::<Review>(&j).ok()) {
            Some(review) => done.push(crate::profile::Reviewed { id, game, review, me, clocks }),
            None => pending += 1,
        }
    }
    Ok(crate::profile::weakness(&done, pending))
}

#[tauri::command]
pub fn profile_weakness(state: State<'_, AppState>) -> Res<crate::profile::Weakness> {
    profile_weakness_now(&state.0)
}

/// Review up to `max_games` of your games that have no review yet (progress in
/// "profile-progress" events), then return the updated weakness map.
#[tauri::command]
pub async fn profile_analyze(app: tauri::AppHandle, state: State<'_, AppState>, max_games: usize) -> Res<crate::profile::Weakness> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let stop = Arc::new(AtomicBool::new(false));
        *lock(&inner.review_stop) = stop.clone();
        let todo: Vec<Game> = my_games(&inner)?
            .into_iter()
            .map(|(_, g, _, _)| g)
            .filter(|g| lock(&inner.db).review(&rv::review_key(g, PROFILE_MS)).is_none())
            .take(max_games.clamp(1, 200))
            .collect();
        let total = todo.len();
        for (i, g) in todo.iter().enumerate() {
            let _ = app.emit("profile-progress", ReviewProgress { done: i, total });
            let r = rv::review(g, PROFILE_MS, &stop, |_, _| {})?;
            if let Ok(j) = serde_json::to_string(&r) {
                lock(&inner.db).put_review(&r.key, &j)?;
            }
        }
        let _ = app.emit("profile-progress", ReviewProgress { done: total, total });
        profile_weakness_now(&inner)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- engine roundtable (templated from engine data; optional local LLM) ----

/// The council: `voices` (personality ids) analyse the current position and
/// talk. Lines also arrive one by one as "roundtable" events.
#[tauri::command]
pub async fn roundtable_council(app: tauri::AppHandle, state: State<'_, AppState>, voices: Vec<String>, ms_each: u64) -> Res<Vec<crate::roundtable::Line>> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let input = {
            let s = lock(&inner.session);
            if s.game.outcome() != Outcome::Ongoing {
                return Err("game is over".to_string());
            }
            if lan_live(&s) {
                return Err("analysis is off during a LAN game".to_string());
            }
            if !s.game.rules.standard && s.game.rules.n_teams() != 2 {
                return Err("the roundtable needs a 2-player board".to_string());
            }
            search_input(&s.game)
        };
        let all = lock(&inner.catalog).personalities.clone();
        let picked: Vec<_> = voices.iter().filter_map(|id| all.iter().find(|p| &p.id == id).cloned()).take(6).collect();
        if picked.len() < 2 {
            return Err("pick at least two voices".to_string());
        }
        let lang = ui_lang(&lock(&inner.db));
        let stop = Arc::new(AtomicBool::new(false));
        *lock(&inner.council_stop) = stop.clone();
        let ms = ms_each.clamp(100, 3_000);
        let lines = crate::roundtable::council(&picked, &input, &lang, ms, stop, &mut |l| {
            let l = crate::llm::maybe_rephrase(&inner, vec![l.clone()], &lang).remove(0);
            let _ = app.emit("roundtable", &l);
        })?;
        Ok(crate::llm::maybe_rephrase(&inner, lines, &lang))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn roundtable_stop(state: State<'_, AppState>) {
    lock(&state.0.council_stop).store(true, Ordering::Relaxed);
}

// ---- player chat (hotseat and LAN) ----

#[tauri::command]
pub fn chat_list(state: State<'_, AppState>) -> Vec<crate::chat::ChatMsg> {
    lock(&state.0.session).chat.clone()
}

/// Send a chat line. Over LAN you always speak as yourself; in hotseat you pick
/// one of the human seats. Chat is only for games between people.
#[tauri::command]
pub fn chat_send(state: State<'_, AppState>, team: Option<u8>, name: String, text: String, quick: Option<String>) -> Res<Vec<crate::chat::ChatMsg>> {
    let mut s = lock(&state.0.session);
    if crate::lan::is_spectator(&s) {
        return Err("spectators can only watch".into());
    }
    let msg = match s.lan.as_ref() {
        Some(l) => crate::chat::make(Some(l.me), l.my_name(), &text, quick.as_deref())?,
        None => {
            if s.seats.iter().filter(|x| x.human).count() < 2 {
                return Err("chat is for games between people".into());
            }
            if team.is_some_and(|t| !s.seats.get(t as usize).is_some_and(|x| x.human)) {
                return Err("chat is for games between people".into());
            }
            crate::chat::make(team, &name, &text, quick.as_deref())?
        }
    };
    crate::lan::local_chat(&mut s, &msg);
    crate::chat::push(&mut s.chat, msg);
    Ok(s.chat.clone())
}

// ---- optional LAN multiplayer (off by default; see lan.rs) ----

fn lan_emitter(app: &tauri::AppHandle) -> crate::lan::Emit {
    let app = app.clone();
    Arc::new(move |event: &str, payload: serde_json::Value| {
        let _ = app.emit(event, payload);
    })
}

// ---------------- brain map (engine search visualisation) ----------------

struct BrainCfg {
    /// "off", a seat ("0", "1", ...) or "analysis".
    watch: String,
    cap: usize,
    emit: Option<crate::lan::Emit>,
}

fn brain_cfg() -> MutexGuard<'static, BrainCfg> {
    static B: std::sync::OnceLock<Mutex<BrainCfg>> = std::sync::OnceLock::new();
    lock(B.get_or_init(|| Mutex::new(BrainCfg { watch: "off".into(), cap: crate::engines::internal::brain::DEFAULT_CAP, emit: None })))
}

/// A sink for `target` when the brain map watches it (None = no recording at all).
fn brain_sink(target: &str) -> Option<(crate::engines::internal::brain::BrainSink, usize)> {
    let c = brain_cfg();
    let emit = c.emit.clone()?;
    (c.watch == target).then(|| {
        let sink: crate::engines::internal::brain::BrainSink = Arc::new(move |snap| emit("brain", serde_json::to_value(&snap).unwrap_or_default()));
        (sink, c.cap)
    })
}

/// Choose what the brain map watches ("off", a seat number, "analysis") and how many nodes it draws.
#[tauri::command]
pub fn brain_set(app: tauri::AppHandle, watch: String, cap: usize) -> Res<usize> {
    use crate::engines::internal::brain::{MAX_CAP, MIN_CAP};
    if !(watch == "off" || watch == "analysis" || watch.parse::<u8>().is_ok_and(|t| (t as usize) < crate::core::rules::MAX_TEAMS)) {
        return Err("unknown brain map target".into());
    }
    let mut c = brain_cfg();
    c.watch = watch;
    c.cap = cap.clamp(MIN_CAP, MAX_CAP);
    c.emit = Some(lan_emitter(&app));
    Ok(c.cap)
}

// ---------------- Bughouse over LAN (4 players) ----------------

#[tauri::command]
pub fn bug_host(app: tauri::AppHandle, state: State<'_, AppState>, name: String, port: Option<u16>, time_control: Option<TimeControl>) -> Res<crate::bughouse::BugView> {
    crate::bughouse::host(&state.0, &name, port.unwrap_or(crate::bughouse::DEFAULT_PORT), time_control, lan_emitter(&app))
}

#[tauri::command]
pub async fn bug_join(app: tauri::AppHandle, state: State<'_, AppState>, address: String, name: String) -> Res<crate::bughouse::BugView> {
    let inner = state.0.clone();
    let emit = lan_emitter(&app);
    tauri::async_runtime::spawn_blocking(move || crate::bughouse::join(&inner, &address, &name, emit)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn bug_move(board: u8, uci: String) -> Res<crate::bughouse::BugView> {
    crate::bughouse::play(board, &uci)
}

#[tauri::command]
pub fn bug_resign() -> Res<crate::bughouse::BugView> {
    crate::bughouse::resign_local()
}

#[tauri::command]
pub fn bug_leave() -> crate::bughouse::BugView {
    crate::bughouse::leave("a player left the match")
}

#[tauri::command]
pub fn bug_state() -> crate::bughouse::BugView {
    crate::bughouse::state()
}

#[tauri::command]
pub fn lan_status(state: State<'_, AppState>) -> crate::lan::LanStatus {
    crate::lan::status(&state.0)
}

/// Host a LAN game: open the port and wait for one guest. `team`: None = random colours.
#[tauri::command]
pub fn lan_host(app: tauri::AppHandle, state: State<'_, AppState>, board_id: String, team: Option<u8>, name: String, port: Option<u16>, time_control: Option<TimeControl>) -> Res<crate::lan::LanStatus> {
    let cfg = crate::lan::HostConfig { board_id, team, name, port: port.unwrap_or(crate::lan::DEFAULT_PORT), time_control };
    crate::lan::host(&state.0, cfg, lan_emitter(&app))
}

/// Join a LAN game as the opponent, or (`watch`) as a spectator.
#[tauri::command]
pub async fn lan_join(app: tauri::AppHandle, state: State<'_, AppState>, address: String, name: String, watch: Option<bool>) -> Res<crate::lan::LanStatus> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || crate::lan::join(&inner, &address, &name, watch.unwrap_or(false), lan_emitter(&app))).await.map_err(|e| e.to_string())?
}

/// Offer a draw ("draw") or ask to take back your last move ("takeback").
#[tauri::command]
pub fn lan_offer(state: State<'_, AppState>, kind: String) -> Res<GameView> {
    let mut s = lock(&state.0.session);
    crate::lan::offer(&state.0, &mut s, &kind)?;
    Ok(game_view(&s))
}

/// A reaction to the other LAN player.
#[tauri::command]
pub fn lan_emote(state: State<'_, AppState>, code: String) -> Res<()> {
    let mut s = lock(&state.0.session);
    crate::lan::local_emote(&mut s, &code)?;
    drop(s);
    crate::challenges::used(&state.0, "emote");
    Ok(())
}

/// Voice chat set-up message to the other LAN player.
#[tauri::command]
pub fn lan_signal(state: State<'_, AppState>, kind: String, data: String) -> Res<()> {
    let mut s = lock(&state.0.session);
    crate::lan::local_signal(&mut s, &kind, &data)
}

#[tauri::command]
pub fn lan_answer(state: State<'_, AppState>, accept: bool) -> Res<GameView> {
    let mut s = lock(&state.0.session);
    crate::lan::answer(&state.0, &mut s, accept)?;
    Ok(game_view(&s))
}

#[tauri::command]
pub fn lan_leave(state: State<'_, AppState>) -> crate::lan::LanStatus {
    crate::lan::leave(&state.0, "the other player left the game")
}

#[tauri::command]
pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A throwaway instance on `dir` with the repo's mods (tests in other modules).
#[cfg(test)]
pub(crate) fn test_inner(dir: &std::path::Path) -> Inner {
    let _ = std::fs::remove_dir_all(dir);
    let user_mods = dir.join("mods");
    let mods = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
    Inner::new(Paths { data: dir.to_path_buf(), mod_dirs: vec![mods, user_mods.clone()], user_mods }).unwrap()
}

#[cfg(test)]
mod campaign_tests {
    use super::*;

    fn instance(tag: &str) -> Inner {
        let base = std::env::temp_dir().join(format!("cf-camp-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let user_mods = base.join("mods");
        let mods = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        Inner::new(Paths { data: base, mod_dirs: vec![mods, user_mods.clone()], user_mods }).unwrap()
    }

    /// Profiles keep their data apart and share the admin key (no new notice).
    #[test]
    fn profiles_keep_data_apart_and_share_the_key() {
        let inner = instance("profiles");
        lock(&inner.db).set_admin_unlocked(true).unwrap();
        lock(&inner.db).set("ui", r#"{"lang":"es"}"#).unwrap();
        lock(&inner.db).daily_add(10, "puzzles").unwrap();
        let data = inner.paths.data.clone();
        // Create (the commands' bodies without the Tauri state wrapper).
        let mut r = crate::profiles::Registry::load(&data);
        let id = r.add("Luis").unwrap();
        let path = crate::profiles::db_path(&data, &id);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        {
            let fresh = Db::open(&path).unwrap();
            let cur = lock(&inner.db);
            for k in crate::profiles::INHERITED {
                if let Some(v) = cur.get(k) {
                    fresh.set(k, &v).unwrap();
                }
            }
            fresh.license_init().unwrap();
            assert!(fresh.admin_unlocked(), "the admin unlock is inherited");
            assert_eq!(fresh.get("ui").as_deref(), Some(r#"{"lang":"es"}"#), "preferences come along");
            assert_eq!(fresh.daily_get(10).puzzles, 0, "but not your progress");
        }
        r.active = id.clone();
        r.save(&data).unwrap();
        // Starting the app again opens the active profile's database.
        let again = Inner::new(Paths { data: data.clone(), mod_dirs: inner.paths.mod_dirs.clone(), user_mods: inner.paths.user_mods.clone() }).unwrap();
        assert_eq!(lock(&again.db).daily_get(10).puzzles, 0);
        r.active = crate::profiles::MAIN.into();
        r.save(&data).unwrap();
        let main = Inner::new(Paths { data, mod_dirs: inner.paths.mod_dirs.clone(), user_mods: inner.paths.user_mods.clone() }).unwrap();
        assert_eq!(lock(&main.db).daily_get(10).puzzles, 1);
    }

    /// 2 v 2: partners take turns for their side; an extra move stays with the same player.
    #[test]
    fn two_versus_two_partners_take_turns() {
        let inner = instance("2v2");
        let rules = inner.rules_for("standard").unwrap();
        let human = Seat { human: true, engine: None, remote: None, partner: None };
        let bot = Seat { human: false, engine: Some(default_engine()), remote: None, partner: None };
        let lonely = vec![Seat { partner: Some(Box::new(bot.clone())), ..human.clone() }, human.clone()];
        assert!(validate_seats(&rules, &lonely).unwrap_err().contains("both sides"));
        let seats = vec![Seat { partner: Some(Box::new(bot.clone())), ..human.clone() }, Seat { partner: Some(Box::new(human.clone())), ..human.clone() }];
        validate_seats(&rules, &seats).unwrap();
        {
            let mut s = lock(&inner.session);
            s.game = Game::new(rules.clone());
            s.seats = seats;
        }
        // White's first turn: the first White player (human).
        play_local(&inner, "e2e4", false).unwrap();
        // Black's first turn: the first Black player (human).
        let v = play_local(&inner, "e7e5", false).unwrap();
        assert_eq!(v.partner_turn, vec![1, 1]);
        // White's second turn belongs to the partner, an engine.
        assert!(play_local(&inner, "g1f3", false).err().unwrap().contains("engine"));
        let s = lock(&inner.session);
        assert!(!active_seat(&s, 0).unwrap().human);
        assert_eq!(seat_label(&s.seats[0]), format!("Human & {}", seat_label(&bot)));
    }

    /// A correspondence file carries the game and its notes; a tampered file is refused.
    #[test]
    fn correspondence_files_round_trip_and_are_checked() {
        let inner = instance("corr");
        {
            let mut s = lock(&inner.session);
            s.game = Game::new(inner.rules_for("standard").unwrap());
            for m in ["e2e4", "c7c5", "g1f3"] {
                s.game.play_uci(m).unwrap();
            }
            s.notes.insert(3, crate::core::annot::Annotation { comment: "Open Sicilian next".into(), ..Default::default() });
        }
        let dir = std::env::temp_dir().join(format!("cf-corr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.cfcorr");
        let p = path.to_str().unwrap();
        assert!(corr_write(&inner, dir.join("x.txt").to_str().unwrap(), "A", "B").is_err(), "extension checked");
        corr_write(&inner, p, "Ana", "Luis").unwrap();
        let other = instance("corr2");
        let v = corr_read(&other, p).unwrap();
        assert_eq!((v.plies, v.white.as_str(), v.black.as_str()), (3, "Ana", "Luis"));
        let s = lock(&other.session);
        assert_eq!(s.game.moves.iter().map(|m| m.uci.as_str()).collect::<Vec<_>>(), ["e2e4", "c7c5", "g1f3"]);
        assert_eq!(s.notes[&3].comment, "Open Sicilian next");
        drop(s);
        // An illegal move in the file is reported by number; a foreign file is refused.
        let text = std::fs::read_to_string(&path).unwrap().replace("g1f3", "g1g3");
        std::fs::write(&path, text).unwrap();
        assert_eq!(corr_read(&other, p).err().as_deref(), Some("move 3 in the file is illegal (g1g3)"));
        std::fs::write(&path, r#"{"hello": 1}"#).unwrap();
        assert_eq!(corr_read(&other, p).err().as_deref(), Some("this is not a ChessForge correspondence file"));
    }

    /// Winning a level marks it done, opens the next and shows its reward theme;
    /// losing does not; switching seats abandons the level.
    #[test]
    fn winning_a_level_unlocks_the_next_and_its_reward() {
        let inner = instance("win");
        let progress = |inner: &Inner| crate::campaign::Progress::parse(lock(&inner.db).get("campaign").as_deref());
        let themes = |inner: &Inner| catalog_view(inner).themes.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert!(!themes(&inner).contains(&"bronze".to_string()), "reward hidden at first");
        let play = |inner: &Inner, level: &'static str, moves: &[&str]| {
            let mut s = lock(&inner.session);
            s.game = Game::new(inner.rules_for("standard").unwrap());
            s.seats = vec![Seat { human: true, engine: None, remote: None, partner: None }, Seat { human: false, engine: Some(default_engine()), remote: None, partner: None }];
            s.training = Training::default();
    s.notes.clear();
            s.training.campaign = Some(level);
            for m in moves {
                s.game.play_uci(m).unwrap();
            }
            endgame_done(inner, &mut s);
        };
        // Scholar's mate for White (you) in level 1: won.
        play(&inner, "first-steps", &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"]);
        assert!(progress(&inner).is_done("first-steps") && progress(&inner).unlocked("fortress"));
        // Level 2 you play Black: White mating you is a loss.
        play(&inner, "fortress", &["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"]);
        assert!(!progress(&inner).is_done("fortress"));
        // Fool's mate by Black: level 2 won, and its reward theme appears.
        play(&inner, "fortress", &["f2f3", "e7e5", "g2g4", "d8h4"]);
        assert!(progress(&inner).is_done("fortress"));
        assert!(themes(&inner).contains(&"bronze".to_string()), "reward unlocked");
        assert!(!themes(&inner).contains(&"gold".to_string()));
    }
}
