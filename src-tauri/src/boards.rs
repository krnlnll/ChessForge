//! Several games at once. One game is "open" (the app's session, full board);
//! the others are parked as small tiles. A parked game whose turn belongs to an
//! engine keeps playing on its own thread (one per board, each with its own
//! engine host), so minimised engine games stay live. Human turns just wait.
use crate::app::{book_pick as book_pick_pub, clock_after_move, game_view, lock, maybe_record, now_ms, search_input, settle_clock, AppState, GameView, Inner, Session};
use crate::core::game::Outcome;
use crate::engines::EngineHost;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;
use tauri::{Emitter, State};

/// Most boards one person can follow; engines in parked boards use one thread each.
pub const MAX_BOARDS: usize = 9;

pub struct Parked {
    pub id: u32,
    pub session: Session,
}

pub struct Boards {
    pub list: Vec<Parked>,
    /// Id of the board that is open right now (the session).
    pub active: u32,
    next: u32,
    /// Boards whose engine thread is running.
    driving: HashSet<u32>,
}

impl Default for Boards {
    fn default() -> Self {
        Boards { list: vec![], active: 1, next: 2, driving: HashSet::new() }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub id: u32,
    pub active: bool,
    pub view: GameView,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BoardsView {
    pub active: u32,
    pub tiles: Vec<Tile>,
}

fn snapshot(inner: &Inner) -> BoardsView {
    let open = game_view(&lock(&inner.session));
    let b = lock(&inner.boards);
    let mut tiles = vec![Tile { id: b.active, active: true, view: open }];
    tiles.extend(b.list.iter().map(|p| Tile { id: p.id, active: false, view: game_view(&p.session) }));
    tiles.sort_by_key(|t| t.id);
    BoardsView { active: b.active, tiles }
}

fn parkable(s: &Session) -> Result<(), String> {
    if s.lan.is_some() {
        return Err("a LAN game cannot be minimised".into());
    }
    Ok(())
}

/// One engine move for parked board `id`. Ok(true) = call again.
fn step(inner: &Inner, id: u32, host: &mut EngineHost) -> Result<bool, String> {
    let (spec, input, gen0, side) = {
        let mut b = lock(&inner.boards);
        let Some(p) = b.list.iter_mut().find(|p| p.id == id) else { return Ok(false) };
        let s = &mut p.session;
        settle_clock(inner, s);
        if s.game.outcome() != Outcome::Ongoing || !s.game.at_tip() || s.trainer.is_some() {
            return Ok(false);
        }
        let side = s.game.current().side as usize;
        let Some(seat) = s.seats.get(side) else { return Ok(false) };
        if seat.human || seat.remote.is_some() {
            return Ok(false);
        }
        let Some(mut spec) = seat.engine.clone() else { return Ok(false) };
        let ply = s.game.cursor;
        if let Some(c) = s.clock.as_mut() {
            c.resume(now_ms());
            spec.move_time_ms = spec.move_time_ms.min(c.engine_budget(side, now_ms(), ply));
        }
        (spec, search_input(&s.game), s.gen, side)
    };
    let d = match (spec.use_book, book_pick_pub(inner, &input)) {
        (true, Some(d)) => d,
        _ => host.think(&spec, &input, false, None)?,
    };
    let mut b = lock(&inner.boards);
    let Some(p) = b.list.iter_mut().find(|p| p.id == id) else { return Ok(false) };
    let s = &mut p.session;
    if s.gen != gen0 {
        return Ok(true); // changed while thinking: think again
    }
    settle_clock(inner, s);
    if s.game.outcome() != Outcome::Ongoing {
        return Ok(false);
    }
    if d.resign {
        s.game.resign(side as u8);
        if let Some(c) = s.clock.as_mut() {
            c.finish(now_ms());
        }
    } else {
        s.game.play_uci(&d.uci)?;
        clock_after_move(s, side);
    }
    s.recorded = false;
    maybe_record(inner, s);
    Ok(true)
}

/// Keep a parked engine game playing until it waits for a human, ends, or is opened.
fn drive(inner: Arc<Inner>, app: tauri::AppHandle, id: u32) {
    if !lock(&inner.boards).driving.insert(id) {
        return; // already driven
    }
    std::thread::spawn(move || {
        let mut host = EngineHost::default();
        loop {
            let more = step(&inner, id, &mut host);
            let _ = app.emit("boards", snapshot(&inner));
            match more {
                Ok(true) => continue,
                Ok(false) => break,
                Err(e) => {
                    eprintln!("board {id}: {e}");
                    break;
                }
            }
        }
        lock(&inner.boards).driving.remove(&id);
        // A move could have landed between the last step and leaving the set.
        let again = {
            let b = lock(&inner.boards);
            b.list.iter().any(|p| p.id == id && engine_to_move(&p.session))
        };
        if again {
            drive(inner, app, id);
        }
    });
}

fn engine_to_move(s: &Session) -> bool {
    s.game.outcome() == Outcome::Ongoing && s.game.at_tip() && s.seats.get(s.game.current().side as usize).is_some_and(|x| !x.human && x.remote.is_none())
}

#[tauri::command]
pub fn boards_list(state: State<'_, AppState>) -> BoardsView {
    snapshot(&state.0)
}

/// Minimise the open game into a tile and open a fresh board in its place (the
/// UI then starts a new game there).
#[tauri::command]
pub fn board_add(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<BoardsView, String> {
    let inner = state.0.clone();
    let parked_id = {
        let mut s = lock(&inner.session);
        parkable(&s)?;
        let mut b = lock(&inner.boards);
        if b.list.len() + 1 >= MAX_BOARDS {
            return Err("too many boards".into());
        }
        crate::app::interrupt(&inner, &mut s);
        let fresh = Session::fresh(s.game.rules.clone(), s.seats.clone());
        let old = std::mem::replace(&mut *s, fresh);
        let id = b.active;
        b.list.push(Parked { id, session: old });
        b.active = b.next;
        b.next += 1;
        id
    };
    drive(inner.clone(), app, parked_id);
    Ok(snapshot(&inner))
}

/// Open tile `id` full size; the game that was open becomes a tile.
#[tauri::command]
pub fn board_open(app: tauri::AppHandle, state: State<'_, AppState>, id: u32) -> Result<BoardsView, String> {
    let inner = state.0.clone();
    let parked_id = {
        let mut s = lock(&inner.session);
        let mut b = lock(&inner.boards);
        if b.active == id {
            drop((s, b));
            return Ok(snapshot(&inner));
        }
        parkable(&s)?;
        let i = b.list.iter().position(|p| p.id == id).ok_or("no such board")?;
        let mut chosen = b.list.remove(i);
        crate::app::interrupt(&inner, &mut s);
        chosen.session.gen += 1; // an engine thought for the tile is discarded
        let old = std::mem::replace(&mut *s, chosen.session);
        let old_id = b.active;
        b.list.push(Parked { id: old_id, session: old });
        b.active = id;
        old_id
    };
    drive(inner.clone(), app, parked_id);
    Ok(snapshot(&inner))
}

/// Close a minimised board (a finished game was already saved to your games).
#[tauri::command]
pub fn board_close(state: State<'_, AppState>, id: u32) -> Result<BoardsView, String> {
    let inner = &state.0;
    {
        let mut b = lock(&inner.boards);
        let i = b.list.iter().position(|p| p.id == id).ok_or("no such board")?;
        b.list.remove(i);
    }
    Ok(snapshot(inner))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parking keeps several games; engine boards keep playing while minimised.
    #[test]
    fn parked_engine_games_keep_playing() {
        let dir = std::env::temp_dir().join(format!("cf-boards-{}", std::process::id()));
        let inner = crate::app::test_inner(&dir);
        let mut spec = crate::app::default_engine();
        spec.move_time_ms = 20;
        spec.depth = Some(2);
        let rules = Arc::new(crate::core::standard_rules());
        let engines = vec![crate::app::Seat { human: false, engine: Some(spec.clone()), remote: None, partner: None }, crate::app::Seat { human: false, engine: Some(spec), remote: None, partner: None }];
        // Park two engine games and step them by hand (the thread does the same).
        for id in [10, 11] {
            lock(&inner.boards).list.push(Parked { id, session: Session::fresh(rules.clone(), engines.clone()) });
        }
        let mut host = EngineHost::default();
        for _ in 0..6 {
            assert!(step(&inner, 10, &mut host).unwrap());
        }
        assert!(step(&inner, 11, &mut host).unwrap());
        let b = lock(&inner.boards);
        assert_eq!(b.list[0].session.game.moves.len(), 6);
        assert_eq!(b.list[1].session.game.moves.len(), 1);
        drop(b);
        // A human-to-move board waits.
        let human = vec![crate::app::Seat { human: true, engine: None, remote: None, partner: None }; 2];
        lock(&inner.boards).list.push(Parked { id: 12, session: Session::fresh(rules, human) });
        assert!(!step(&inner, 12, &mut host).unwrap());
        assert!(!step(&inner, 99, &mut host).unwrap(), "a board that is gone stops its thread");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
