//! Commands for the engine-and-AI wave: your double (mirror.rs), teaching the
//! engine (lessons), rivals with memory (rivalmem.rs), the nightly tournament
//! (nightly.rs), Forge Net training (engines/internal/net.rs), finding engines
//! already installed (detect.rs) and the move commentator (explain.rs + the
//! optional LOCAL language model in llm.rs). Everything stays on this computer.
use crate::app::{default_engine, game_view, interrupt, lan_live, lock, persist_last, AppState, GameView, Inner, Session};
use crate::core::game::Outcome;
use crate::core::notation::{san, to_fen};
use crate::engines::explain::{self, Reason};
use crate::engines::internal::net;
use crate::engines::styles::{Rng, Style};
use crate::engines::{Decision, EngineHost, EngineSpec, RankedMove, SearchInput};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{Emitter, State};

type Res<T> = Result<T, String>;

fn book_decision(uci: String, engine: &str, note: String) -> Decision {
    Decision { uci: uci.clone(), score: 0, best_score: 0, mate: false, ranked: vec![RankedMove { uci: uci.clone(), score: 0 }], pv: vec![uci], depth: 0, nodes: 0, millis: 0, resign: false, engine: engine.into(), note, stats: None }
}

// ---------------- your double ----------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorView {
    games: usize,
    positions: usize,
    rating: u32,
    traits: crate::mirror::Traits,
    words: Vec<String>,
}

fn mirror_view(m: &crate::mirror::Mirror) -> MirrorView {
    MirrorView { games: m.games, positions: m.positions(), rating: m.rating, traits: m.traits.clone(), words: m.words.clone() }
}

fn load_mirror(inner: &Inner) -> Option<crate::mirror::Mirror> {
    lock(&inner.db).get("mirror").and_then(|j| serde_json::from_str(&j).ok())
}

/// (Re)build your double from all your stored standard games.
#[tauri::command]
pub fn mirror_build(state: State<'_, AppState>) -> Res<MirrorView> {
    let inner = &state.0;
    let games: Vec<_> = crate::app::my_games(inner)?.into_iter().map(|(_, g, me, _)| (g, me)).collect();
    let (rated, unrated) = crate::app::rated_games(&lock(&inner.db));
    let m = crate::mirror::build(&games, crate::profile::rate(&rated, unrated).rating);
    lock(&inner.db).set("mirror", &serde_json::to_string(&m).map_err(|e| e.to_string())?)?;
    Ok(mirror_view(&m))
}

#[tauri::command]
pub fn mirror_get(state: State<'_, AppState>) -> Option<MirrorView> {
    load_mirror(&state.0).map(|m| mirror_view(&m))
}

/// The engine seat for your double (built first if needed).
#[tauri::command]
pub fn mirror_spec(state: State<'_, AppState>) -> Res<EngineSpec> {
    let m = match load_mirror(&state.0) {
        Some(m) => m,
        None => {
            mirror_build(state.clone())?;
            load_mirror(&state.0).ok_or("could not build your double")?
        }
    };
    let mut spec = default_engine();
    spec.id = "mirror".into();
    spec.name = "Your double".into();
    spec.style = Style::Human;
    spec.elo = Some(m.rating);
    spec.params = Some(m.params);
    spec.imitate = true;
    Ok(spec)
}

/// Your move in this position, if your double knows one.
pub(crate) fn mirror_pick(inner: &Inner, input: &SearchInput) -> Option<Decision> {
    if !input.rules.standard {
        return None;
    }
    let m = load_mirror(inner)?;
    let r = &input.rules;
    let legal: Vec<String> = r.legal_moves(&input.pos).into_iter().map(|x| r.uci(x)).collect();
    let (uci, n, total) = crate::mirror::pick(&m, input.pos.hash, &legal, &mut Rng::from_time())?;
    Some(book_decision(uci, "Your double", format!("Your move here in {} of {} games", n, total)))
}

// ---------------- teaching the engine ----------------

/// A move you taught for this exact position (engines that play to win only).
pub(crate) fn lesson_pick(inner: &Inner, spec: &EngineSpec, input: &SearchInput) -> Option<Decision> {
    let joke = matches!(spec.style, Style::Endgame | Style::Unpredictable) || matches!(spec.tier.as_deref(), Some("random" | "stupid"));
    if joke {
        return None;
    }
    let r = &input.rules;
    let uci = lock(&inner.db).lesson_get(&r.board.id, input.pos.hash)?;
    r.legal_moves(&input.pos).iter().any(|&m| r.uci(m) == uci).then(|| book_decision(uci, "Your lesson", "You taught this move for this position".into()))
}

/// Take back the engine's last move so you can show it a better one.
#[tauri::command]
pub fn teach_start(state: State<'_, AppState>) -> Res<GameView> {
    teach_start_in(&state.0)
}

pub(crate) fn teach_start_in(inner: &Inner) -> Res<GameView> {
    let mut s = lock(&inner.session);
    if s.lan.is_some() || s.clock.is_some() {
        return Err("teaching is available in untimed games on this computer".into());
    }
    if !s.game.at_tip() {
        return Err("go to the latest move to teach".into());
    }
    let last = s.game.moves.last().ok_or("no move to correct yet")?.team as usize;
    if s.seats.get(last).is_none_or(|x| x.human || x.partner.is_some()) {
        return Err("the last move was not an engine's (teaching is off in 2 v 2)".into());
    }
    interrupt(inner, &mut s);
    s.game.undo_last();
    s.recorded = false;
    s.teaching = Some(last as u8);
    persist_last(inner, &s);
    Ok(game_view(&s))
}

/// Your correction: saved as a lesson and played as the engine's move.
#[tauri::command]
pub fn teach_move(state: State<'_, AppState>, uci: String) -> Res<GameView> {
    teach_move_in(&state.0, &uci)
}

pub(crate) fn teach_move_in(inner: &Inner, uci: &str) -> Res<GameView> {
    let mut s = lock(&inner.session);
    let team = s.teaching.ok_or("not teaching")?;
    if s.game.current().side != team {
        return Err("not the engine's turn".into());
    }
    let r = s.game.rules.clone();
    let pos = *s.game.current();
    let legal = r.legal_moves(&pos);
    let mv = legal.iter().copied().find(|&m| r.uci(m) == uci).ok_or("illegal move")?;
    let fen = to_fen(&r, &pos).unwrap_or_default();
    lock(&inner.db).lesson_put(&r.board.id, pos.hash, uci, &san(&r, &pos, mv, &legal), &fen)?;
    s.game.play_uci(uci)?;
    s.teaching = None;
    crate::app::maybe_record(inner, &mut s);
    persist_last(inner, &s);
    Ok(game_view(&s))
}

#[tauri::command]
pub fn teach_cancel(state: State<'_, AppState>) -> GameView {
    let mut s = lock(&state.0.session);
    s.teaching = None;
    game_view(&s)
}

#[tauri::command]
pub fn lessons_list(state: State<'_, AppState>) -> Vec<crate::data::Lesson> {
    lock(&state.0.db).lessons()
}

#[tauri::command]
pub fn lesson_delete(state: State<'_, AppState>, board_id: String, pos: String) -> Res<Vec<crate::data::Lesson>> {
    let p = u64::from_str_radix(&pos, 16).map_err(|_| "bad position key")?;
    let db = lock(&state.0.db);
    db.lesson_delete(&board_id, p)?;
    Ok(db.lessons())
}

// ---------------- rivals with memory ----------------

/// After a finished game against a rival bot, update its memory of you.
pub(crate) fn remember_rival(inner: &Inner, s: &Session) {
    if s.seats.len() != 2 || s.lan.is_some() || s.seats.iter().filter(|x| x.human).count() != 1 || s.seats.iter().any(|x| x.partner.is_some()) {
        return;
    }
    let me = s.seats.iter().position(|x| x.human).expect("one human");
    let Some(id) = s.seats[1 - me].engine.as_ref().and_then(|e| e.persona.clone()) else { return };
    let score = match s.game.outcome() {
        Outcome::Win { team, .. } => if team as usize == me { 1.0 } else { 0.0 },
        Outcome::Draw { .. } => 0.5,
        Outcome::Ongoing => return,
    };
    let opening = crate::core::eco::opening_of(&s.game).map(|o| o.name);
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let db = lock(&inner.db);
    let mut mem = crate::rivalmem::load(db.get(crate::rivalmem::KEY));
    crate::rivalmem::update(mem.entry(id).or_default(), score, opening, ts);
    if let Ok(j) = serde_json::to_string(&mem) {
        let _ = db.set(crate::rivalmem::KEY, &j);
    }
}

#[tauri::command]
pub fn rival_memory(state: State<'_, AppState>) -> crate::rivalmem::Memory {
    crate::rivalmem::load(lock(&state.0.db).get(crate::rivalmem::KEY))
}

/// The rival's greeting at the start of a game, from your shared history.
#[tauri::command]
pub fn rival_hello(state: State<'_, AppState>) -> Vec<crate::roundtable::Line> {
    let inner = &state.0;
    let (persona, lang, mem) = {
        let s = lock(&inner.session);
        let Some(id) = s.seats.iter().find_map(|x| x.engine.as_ref().and_then(|e| e.persona.clone())) else { return vec![] };
        let db = lock(&inner.db);
        (id, crate::app::ui_lang(&db), crate::rivalmem::load(db.get(crate::rivalmem::KEY)))
    };
    let Some(p) = lock(&inner.catalog).personalities.iter().find(|p| p.id == persona).cloned() else { return vec![] };
    let line = crate::roundtable::Line {
        persona: p.id.clone(),
        name: p.name_in(&lang),
        kind: "greet",
        text: crate::rivalmem::greeting(mem.get(&persona), &lang),
        uci: None,
        san: None,
        eval: None,
        llm: false,
    };
    crate::llm::maybe_rephrase(inner, vec![line], &lang)
}

// ---------------- nightly tournament ----------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NightlyView {
    config: crate::nightly::Config,
    /// Local day number of the last run (None = never).
    last_day: Option<i64>,
}

fn nightly_config(inner: &Inner) -> crate::nightly::Config {
    lock(&inner.db).get(crate::nightly::KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

#[tauri::command]
pub fn nightly_get(state: State<'_, AppState>) -> NightlyView {
    let inner = &state.0;
    NightlyView { config: nightly_config(inner), last_day: lock(&inner.db).get(crate::nightly::LAST_KEY).and_then(|v| v.parse().ok()) }
}

#[tauri::command]
pub fn nightly_set(state: State<'_, AppState>, config: crate::nightly::Config) -> Res<NightlyView> {
    crate::nightly::validate(&config)?;
    lock(&state.0.db).set(crate::nightly::KEY, &serde_json::to_string(&config).map_err(|e| e.to_string())?)?;
    Ok(nightly_get(state))
}

/// Start tonight's round-robin now.
#[tauri::command]
pub fn nightly_run_now(app: tauri::AppHandle, state: State<'_, AppState>) -> Res<crate::tournament::TournamentState> {
    run_nightly(app, state.0.clone())
}

fn run_nightly(app: tauri::AppHandle, inner: Arc<Inner>) -> Res<crate::tournament::TournamentState> {
    let c = nightly_config(&inner);
    let all: Vec<EngineSpec> = inner.saved_engines().into_iter().chain(lock(&inner.catalog).engines.clone()).collect();
    let entrants: Vec<EngineSpec> = c
        .engines
        .iter()
        .filter_map(|id| all.iter().find(|e| &e.id == id).cloned())
        .map(|mut e| {
            e.move_time_ms = c.move_time_ms;
            e
        })
        .collect();
    if entrants.len() < 2 {
        return Err("pick at least two engines for the nightly tournament".into());
    }
    let (day, _) = crate::nightly::local(now_secs(), c.tz_offset_min);
    let cfg: crate::tournament::TournamentConfig = serde_json::from_value(serde_json::json!({
        "name": format!("Nightly {}", crate::nightly::ymd(day)),
        "boardId": "standard",
        "format": "roundRobin",
        "entrants": entrants,
        "gamesPerPair": 2,
        "maxPlies": 300,
        "concurrency": (crate::tournament::max_concurrency() / 2).max(1),
    }))
    .map_err(|e| e.to_string())?;
    let st = crate::app::start_tournament(app, inner.clone(), cfg)?;
    lock(&inner.db).set(crate::nightly::LAST_KEY, &day.to_string())?;
    Ok(st)
}

/// Background scheduler: sleeps until the next check (never polls in a tight loop).
pub fn start_scheduler(app: tauri::AppHandle, inner: Arc<Inner>) {
    std::thread::spawn(move || {
        // Let the app finish starting first.
        std::thread::sleep(std::time::Duration::from_secs(90));
        loop {
            let c = nightly_config(&inner);
            let last = lock(&inner.db).get(crate::nightly::LAST_KEY).and_then(|v| v.parse().ok());
            if crate::nightly::due(&c, now_secs(), last) && !lock(&inner.tourney).running {
                if let Err(e) = run_nightly(app.clone(), inner.clone()) {
                    eprintln!("nightly tournament: {}", e);
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(crate::nightly::wait_secs(&c, now_secs())));
        }
    });
}

// ---------------- Forge Net ----------------

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetStatus {
    running: bool,
    /// idle, games, training, done, stopped, error
    phase: String,
    games_done: u32,
    games_total: u32,
    samples: usize,
    epoch: u32,
    epochs: u32,
    loss: f32,
    /// A trained network is installed (from this run or a saved file).
    trained: bool,
    error: Option<String>,
}

fn net_state() -> &'static Mutex<NetStatus> {
    static S: OnceLock<Mutex<NetStatus>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(NetStatus { phase: "idle".into(), ..Default::default() }))
}

fn net_stop_flag() -> &'static Mutex<Arc<AtomicBool>> {
    static S: OnceLock<Mutex<Arc<AtomicBool>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Arc::new(AtomicBool::new(false))))
}

fn net_file(inner: &Inner) -> std::path::PathBuf {
    inner.paths.data.join("forge-net.bin")
}

/// Load a saved network at start (a damaged file is ignored and reported).
pub fn load_net(inner: &Inner) {
    let f = net_file(inner);
    if f.is_file() {
        match net::Net::load(&f) {
            Ok(n) => {
                net::install(Some(n));
                lock(net_state()).trained = true;
            }
            Err(e) => eprintln!("Forge Net: {}", e),
        }
    }
}

#[tauri::command]
pub fn net_status() -> NetStatus {
    let mut st = lock(net_state()).clone();
    st.trained = net::current().is_some();
    st
}

/// Train a new Forge Net: `games` self-play games, then `epochs` passes. Progress in "net" events.
#[tauri::command]
pub fn net_train(app: tauri::AppHandle, state: State<'_, AppState>, games: u32, epochs: u32) -> Res<NetStatus> {
    if !(10..=2000).contains(&games) || !(1..=60).contains(&epochs) {
        return Err("games must be 10-2000 and passes 1-60".into());
    }
    {
        let mut st = lock(net_state());
        if st.running {
            return Err("Forge Net is already training".into());
        }
        *st = NetStatus { running: true, phase: "games".into(), games_total: games, epochs, trained: net::current().is_some(), ..Default::default() };
    }
    let stop = Arc::new(AtomicBool::new(false));
    *lock(net_stop_flag()) = stop.clone();
    let file = net_file(&state.0);
    let emit = move |app: &tauri::AppHandle| {
        let _ = app.emit("net", net_status());
    };
    std::thread::spawn(move || {
        let seed = Rng::from_time().next_u64();
        let mut data = net::self_play_samples(games, seed, &stop, &mut |done, samples| {
            {
                let mut st = lock(net_state());
                st.games_done = done;
                st.samples = samples;
            }
            emit(&app);
        });
        if stop.load(Ordering::Relaxed) || data.len() < 100 {
            let mut st = lock(net_state());
            st.running = false;
            st.phase = if stop.load(Ordering::Relaxed) { "stopped" } else { "error" }.into();
            if !stop.load(Ordering::Relaxed) {
                st.error = Some("not enough positions to learn from".into());
            }
            drop(st);
            emit(&app);
            return;
        }
        lock(net_state()).phase = "training".into();
        let trained = net::train(net::Net::random(seed ^ 0x5EED), &mut data, epochs, seed, &mut |e, loss| {
            {
                let mut st = lock(net_state());
                st.epoch = e;
                st.loss = loss;
            }
            emit(&app);
            !stop.load(Ordering::Relaxed)
        });
        let saved = trained.save(&file);
        {
            let mut st = lock(net_state());
            st.running = false;
            match saved {
                Ok(()) => {
                    net::install(Some(trained));
                    st.phase = "done".into();
                }
                Err(e) => {
                    st.phase = "error".into();
                    st.error = Some(e);
                }
            }
        }
        emit(&app);
    });
    Ok(net_status())
}

#[tauri::command]
pub fn net_stop() {
    lock(net_stop_flag()).store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn net_delete(state: State<'_, AppState>) -> Res<NetStatus> {
    if lock(net_state()).running {
        return Err("stop the training first".into());
    }
    let f = net_file(&state.0);
    if f.is_file() {
        std::fs::remove_file(&f).map_err(|e| e.to_string())?;
    }
    net::install(None);
    *lock(net_state()) = NetStatus { phase: "idle".into(), ..Default::default() };
    Ok(net_status())
}

// ---------------- engines already on this computer ----------------

#[tauri::command]
pub async fn detect_engines(state: State<'_, AppState>) -> Res<Vec<crate::detect::Found>> {
    let known: Vec<String> = state
        .0
        .saved_engines()
        .into_iter()
        .filter_map(|e| match e.backend {
            crate::engines::Backend::Uci { path } => Some(path),
            _ => None,
        })
        .collect();
    tauri::async_runtime::spawn_blocking(move || crate::detect::scan(&crate::detect::default_roots(), &known)).await.map_err(|e| e.to_string())
}

// ---------------- commentator ----------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commentary {
    ply: usize,
    team: u8,
    san: String,
    /// brilliant, good, inaccuracy, mistake, blunder, miss
    class: String,
    best_san: Option<String>,
    why: Vec<Reason>,
    best_why: Vec<Reason>,
    /// The same, said by the local language model (None when none is set up).
    text: Option<String>,
}

fn commentator_host() -> &'static Mutex<EngineHost> {
    static H: OnceLock<Mutex<EngineHost>> = OnceLock::new();
    H.get_or_init(|| Mutex::new(EngineHost::default()))
}

/// Comment on the move just before the cursor: what it does, how good it was,
/// and what was better. Off in LAN games and fog of war, like analysis.
#[tauri::command]
pub async fn comment_last(state: State<'_, AppState>) -> Res<Commentary> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (input, rec, lang) = {
            let s = lock(&inner.session);
            if lan_live(&s) {
                return Err("the commentator is off during LAN and fog-of-war games".to_string());
            }
            let ply = s.game.cursor;
            let rec = s.game.moves.get(ply.checked_sub(1).ok_or("no move yet")?).cloned().ok_or("no move yet")?;
            let g = &s.game;
            let input = SearchInput { rules: g.rules.clone(), pos: g.positions[ply - 1], history: g.positions[..ply].iter().map(|p| p.hash).collect(), start_fen: None, moves: vec![] };
            (input, (ply, rec), crate::app::ui_lang(&lock(&inner.db)))
        };
        let (ply, rec) = rec;
        let mut spec = default_engine();
        spec.move_time_ms = 300;
        let d = lock(commentator_host()).think(&spec, &input, true, None)?;
        let r = &input.rules;
        let legal = r.legal_moves(&input.pos);
        let find = |u: &str| legal.iter().copied().find(|&m| r.uci(m) == u);
        let played = find(&rec.uci).ok_or("move not found")?;
        let after = d.ranked.iter().find(|m| m.uci == rec.uci).map(|m| m.score).unwrap_or(d.best_score);
        let is_best = d.uci == rec.uci;
        let (class, _) = crate::review::classify(d.best_score, after, is_best, false);
        let class = format!("{:?}", class).to_lowercase();
        let why = explain::explain(r, &input.pos, played, None);
        let (best_san, best_why) = match find(&d.uci).filter(|_| !is_best && class != "good" && class != "brilliant") {
            Some(b) => (Some(san(r, &input.pos, b, &legal)), explain::explain(r, &input.pos, b, None)),
            None => (None, vec![]),
        };
        let mut facts = format!("{} was played ({}): {}.", rec.san, class, explain::sentence(&why));
        if let Some(b) = &best_san {
            facts += &format!(" Better was {}: {}.", b, explain::sentence(&best_why));
        }
        let mut keep = vec![rec.san.clone()];
        keep.extend(best_san.clone());
        let text = crate::llm::commentate(&inner, &facts, &keep, &lang);
        Ok(Commentary { ply, team: rec.team, san: rec.san, class, best_san, why, best_why, text })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Seat;

    fn engine_seat(persona: Option<&str>) -> Seat {
        let mut e = default_engine();
        e.persona = persona.map(String::from);
        Seat { human: false, engine: Some(e), remote: None, partner: None }
    }

    #[test]
    fn a_taught_move_is_remembered_and_replayed() {
        let dir = std::env::temp_dir().join(format!("cf-teach-{}", std::process::id()));
        let inner = crate::app::test_inner(&dir);
        {
            let mut s = lock(&inner.session);
            *s = Session::fresh(s.game.rules.clone(), vec![Seat { human: true, engine: None, remote: None, partner: None }, engine_seat(None)]);
            s.game.play_uci("e2e4").unwrap();
            s.game.play_uci("a7a6").unwrap(); // the engine's move we do not like
        }
        assert!(teach_move_in(&inner, "e7e5").is_err(), "not teaching yet");
        let v = teach_start_in(&inner).unwrap();
        assert_eq!(v.teaching, Some(1));
        assert!(teach_move_in(&inner, "e7e6e5").is_err());
        teach_move_in(&inner, "e7e5").unwrap();
        let (spec, input) = {
            let mut s = lock(&inner.session);
            assert_eq!(s.teaching, None);
            assert_eq!(s.game.moves.last().unwrap().uci, "e7e5");
            s.game.undo_last();
            (s.seats[1].engine.clone().unwrap(), crate::app::search_input(&s.game))
        };
        assert_eq!(lesson_pick(&inner, &spec, &input).unwrap().uci, "e7e5");
        // Joke engines ignore lessons; the list shows it and it can be deleted.
        let joke = EngineSpec { style: Style::Endgame, ..spec.clone() };
        assert!(lesson_pick(&inner, &joke, &input).is_none());
        let l = lock(&inner.db).lessons();
        assert_eq!((l.len(), l[0].san.as_str()), (1, "e5"));
        lock(&inner.db).lesson_delete("standard", input.pos.hash).unwrap();
        assert!(lesson_pick(&inner, &spec, &input).is_none());
        // Human moves cannot be "corrected".
        {
            let mut s = lock(&inner.session);
            s.game.play_uci("e7e5").unwrap();
            s.game.play_uci("g1f3").unwrap();
        }
        assert!(teach_start_in(&inner).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rival_remembers_the_game_you_won() {
        let dir = std::env::temp_dir().join(format!("cf-rival-{}", std::process::id()));
        let inner = crate::app::test_inner(&dir);
        let id = lock(&inner.catalog).personalities.iter().find(|p| p.elo.is_some()).map(|p| p.id.clone()).expect("a rival bot");
        {
            let mut s = lock(&inner.session);
            *s = Session::fresh(s.game.rules.clone(), vec![Seat { human: true, engine: None, remote: None, partner: None }, engine_seat(Some(&id))]);
            for m in ["e2e4", "e7e5", "f1c4", "b8c6", "d1h5", "g8f6", "h5f7"] {
                s.game.play_uci(m).unwrap();
            }
            crate::app::maybe_record(&inner, &mut s);
        }
        let mem = crate::rivalmem::load(lock(&inner.db).get(crate::rivalmem::KEY));
        let r = &mem[&id];
        assert_eq!((r.games, r.wins, r.last_result.as_str()), (1, 1, "win"));
        assert!(r.last_opening.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
