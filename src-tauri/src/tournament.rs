//! Tournament manager: round-robin, knockout, Swiss or gauntlet between configured engines.
//! Runs unattended on a background thread, saves every game as PGN and in the
//! learning database, and reports progress through a callback.
use crate::core::game::{Game, Outcome};
use crate::core::rules::Rules;
use crate::data::{Db, GameRecord};
use crate::engines::{Backend, Decision, EngineHost, EngineSpec, SearchInput, VARIANT_NOTICE};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    RoundRobin,
    Knockout,
    /// Pair by score each round, no repeat pairings while avoidable, one bye per player.
    Swiss,
    /// The first entrant plays everyone else.
    Gauntlet,
}

fn two() -> u32 {
    2
}
fn plies() -> u32 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TournamentConfig {
    pub name: String,
    pub board_id: String,
    pub format: Format,
    pub entrants: Vec<EngineSpec>,
    /// Round-robin: games per pairing (colours alternate).
    #[serde(default = "two")]
    pub games_per_pair: u32,
    /// Adjudicate a draw after this many plies.
    #[serde(default = "plies")]
    pub max_plies: u32,
    /// Swiss: number of rounds (default: enough to separate the field).
    #[serde(default)]
    pub rounds: Option<u32>,
    /// Games played at the same time (1 = one after another). Capped at the
    /// machine's CPU threads; each game gets its own engine instances.
    #[serde(default)]
    pub concurrency: u32,
}

/// Most games at once: the CPU threads this machine reports (at least 1, at most 16).
pub fn max_concurrency() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(2).clamp(1, 16)
}

/// One Swiss round: pairs (white, black) and the player with a bye.
/// Players are ranked by score, then seed; the lowest-ranked player without a
/// bye sits out an odd round; each player is paired with the best-ranked
/// opponent it has not met (a rematch only when nothing else is possible);
/// the player with fewer whites gets White.
pub fn swiss_pairings(scores: &[f32], met: &[Vec<bool>], whites: &[i32], had_bye: &[bool]) -> (Vec<(usize, usize)>, Option<usize>) {
    let n = scores.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    // Bye candidates: lowest-ranked first, players without a bye before the rest.
    let byes: Vec<Option<usize>> = if n % 2 == 1 {
        let mut c: Vec<usize> = order.iter().rev().copied().filter(|&p| !had_bye[p]).collect();
        c.extend(order.iter().rev().copied().filter(|&p| had_bye[p]));
        c.into_iter().map(Some).collect()
    } else {
        vec![None]
    };
    let colour = |(a, b): (usize, usize)| if whites[a] <= whites[b] { (a, b) } else { (b, a) };
    for &bye in &byes {
        let free: Vec<usize> = order.iter().copied().filter(|&p| Some(p) != bye).collect();
        if let Some(pairs) = pair_without_rematch(&free, met) {
            return (pairs.into_iter().map(colour).collect(), bye);
        }
    }
    // Every pairing repeats a game: pair neighbours in ranking order.
    let bye = byes[0];
    let free: Vec<usize> = order.into_iter().filter(|&p| Some(p) != bye).collect();
    (free.chunks(2).map(|c| colour((c[0], c[1]))).collect(), bye)
}

/// Pair the ranked list top-down, backtracking so no pair has met before.
fn pair_without_rematch(free: &[usize], met: &[Vec<bool>]) -> Option<Vec<(usize, usize)>> {
    let Some((&a, rest)) = free.split_first() else { return Some(vec![]) };
    for (j, &b) in rest.iter().enumerate() {
        if met[a][b] {
            continue;
        }
        let others: Vec<usize> = rest.iter().enumerate().filter(|&(k, _)| k != j).map(|(_, &x)| x).collect();
        if let Some(mut pairs) = pair_without_rematch(&others, met) {
            pairs.insert(0, (a, b));
            return Some(pairs);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub name: String,
    pub played: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub points: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub round: String,
    pub white: String,
    pub black: String,
    pub result: String,
    pub reason: String,
    pub plies: usize,
    pub pgn_file: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TournamentState {
    pub running: bool,
    pub name: String,
    pub format: Option<Format>,
    pub board_id: String,
    pub standings: Vec<Standing>,
    pub games: Vec<GameSummary>,
    /// Entrants who sat out a Swiss round (1 point each).
    pub byes: Vec<String>,
    pub current: Option<String>,
    /// Games being played right now (several when games run at the same time).
    pub playing: Vec<String>,
    pub total_games: u32,
    pub winner: Option<String>,
    pub error: Option<String>,
    pub out_dir: String,
}

pub fn validate(cfg: &TournamentConfig, rules: &Rules) -> Result<(), String> {
    if cfg.entrants.len() < 2 {
        return Err("a tournament needs at least 2 engines".into());
    }
    if rules.n_teams() != 2 {
        return Err("tournaments are for 2-team boards".into());
    }
    if rules.board.humans_only() {
        return Err(crate::engines::HUMANS_ONLY.into());
    }
    if !rules.standard && cfg.entrants.iter().any(|e| matches!(e.backend, Backend::Uci { .. })) {
        return Err(VARIANT_NOTICE.into());
    }
    Ok(())
}

/// Called after every move of a tournament game (for live viewing).
/// Live hook: the game after the move, the round, both players, and the mover's decision.
pub type OnMove<'a> = &'a dyn Fn(&Game, &str, &EngineSpec, &EngineSpec, &Decision);

/// Plays one game; returns it (adjudicated if it hits the ply limit or is stopped).
pub fn play_game(host: &mut EngineHost, white: &EngineSpec, black: &EngineSpec, rules: Arc<Rules>, max_plies: u32, stop: &Arc<AtomicBool>) -> Result<Game, String> {
    play_game_live(host, white, black, rules, max_plies, stop, "", &|_, _, _, _, _| {}, None)
}

#[allow(clippy::too_many_arguments)]
pub fn play_game_live(host: &mut EngineHost, white: &EngineSpec, black: &EngineSpec, rules: Arc<Rules>, max_plies: u32, stop: &Arc<AtomicBool>, round: &str, on_move: OnMove, god: Option<&GodCtl>) -> Result<Game, String> {
    let mut g = Game::new(rules);
    while g.outcome() == Outcome::Ongoing {
        if stop.load(Ordering::Relaxed) {
            g.adjudicate_draw("tournament stopped");
            break;
        }
        if g.moves.len() as u32 >= max_plies {
            g.adjudicate_draw("ply limit");
            break;
        }
        let spec = if g.current().side == 0 { white } else { black };
        if let Some(gc) = god {
            let legal: Vec<String> = g.legal().iter().map(|&m| g.rules.uci(m)).collect();
            gc.update(|s| {
                s.legal.insert(round.to_string(), legal);
            });
            gc.hold(stop);
            if stop.load(Ordering::Relaxed) {
                continue; // adjudicated at the top of the loop
            }
            // A move forced from God Mode replaces the engine's (if it is legal here).
            if let Some(uci) = gc.take(round).filter(|u| g.legal().iter().any(|&m| g.rules.uci(m) == *u)) {
                g.play_uci(&uci)?;
                let d = Decision { uci: uci.clone(), score: 0, best_score: 0, mate: false, ranked: vec![], pv: vec![uci], depth: 0, nodes: 0, millis: 0, resign: false, engine: "God Mode".into(), note: "Move forced from God Mode".into() };
                on_move(&g, round, white, black, &d);
                continue;
            }
        }
        let input = SearchInput { rules: g.rules.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: g.moves.iter().map(|m| m.uci.clone()).collect() };
        let d = host.think(spec, &input, false, None)?;
        if d.resign {
            let side = g.current().side;
            g.resign(side);
            break;
        }
        g.play_uci(&d.uci)?;
        on_move(&g, round, white, black, &d);
    }
    Ok(g)
}

/// God Mode for running tournaments: pause every game, force the next move of a
/// game (by its round label), or lock manual intervention. Admin only (checked
/// by the commands). Waiting while paused blocks on a condition variable.
#[derive(Default)]
pub struct GodCtl {
    state: Mutex<GodState>,
    wake: std::sync::Condvar,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GodState {
    pub paused: bool,
    pub locked: bool,
    /// Round label -> the move to play next in that game instead of the engine's.
    pub forced: std::collections::HashMap<String, String>,
    /// Round label -> legal moves (UCI) in that game right now (games being played).
    pub legal: std::collections::HashMap<String, Vec<String>>,
}

impl GodCtl {
    pub fn get(&self) -> GodState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn update(&self, f: impl FnOnce(&mut GodState)) -> GodState {
        let out = match self.state.lock() {
            Ok(mut g) => {
                f(&mut g);
                g.clone()
            }
            Err(_) => GodState::default(),
        };
        self.wake.notify_all();
        out
    }

    /// Blocks while paused; wakes on resume, and checks `stop` twice a second.
    fn hold(&self, stop: &AtomicBool) {
        let Ok(mut g) = self.state.lock() else { return };
        while g.paused && !stop.load(Ordering::Relaxed) {
            g = match self.wake.wait_timeout(g, std::time::Duration::from_millis(500)) {
                Ok((g, _)) => g,
                Err(_) => return,
            };
        }
    }

    fn take(&self, round: &str) -> Option<String> {
        self.state.lock().ok()?.forced.remove(round)
    }
}

/// Progress callback, shared by the game threads.
pub type Upd<'a> = &'a (dyn Fn(&TournamentState) + Sync);

pub struct Runner {
    pub cfg: TournamentConfig,
    pub rules: Arc<Rules>,
    pub db: Arc<Mutex<Db>>,
    pub out_dir: PathBuf,
    pub state: Arc<Mutex<TournamentState>>,
    pub stop: Arc<AtomicBool>,
    /// Live viewing hook (no-op when nobody watches).
    pub on_move: Option<Box<dyn Fn(&Game, &str, &EngineSpec, &EngineSpec, &Decision) + Send + Sync>>,
    /// God Mode controls for this tournament.
    pub god: Arc<GodCtl>,
}

impl Runner {
    fn update(&self, f: impl FnOnce(&mut TournamentState)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
    }

    /// Play `a` (white) vs `b`; returns points for a (1, 0.5, 0).
    fn game(&self, host: &mut EngineHost, a: usize, b: usize, round: &str, n: &AtomicU32, on_update: Upd) -> Result<f32, String> {
        let (wa, wb) = (&self.cfg.entrants[a], &self.cfg.entrants[b]);
        self.update(|s| {
            s.current = Some(format!("{}: {} vs {}", round, wa.name, wb.name));
            s.playing.push(round.to_string());
        });
        if let Ok(s) = self.state.lock() {
            on_update(&s);
        }
        let noop = |_: &Game, _: &str, _: &EngineSpec, _: &EngineSpec, _: &Decision| {};
        let live: OnMove = match &self.on_move {
            Some(f) => f.as_ref(),
            None => &noop,
        };
        let g = play_game_live(host, wa, wb, self.rules.clone(), self.cfg.max_plies, &self.stop, round, live, Some(&self.god));
        self.god.update(|s| {
            s.legal.remove(round);
            s.forced.remove(round);
        });
        self.update(|s| s.playing.retain(|r| r != round));
        let g = g?;
        let n = n.fetch_add(1, Ordering::SeqCst) + 1;
        let tags = [("Event", self.cfg.name.clone()), ("Round", round.to_string()), ("White", wa.name.clone()), ("Black", wb.name.clone())];
        let pgn = g.pgn(&tags);
        let file = self.out_dir.join(format!("game-{:03}.pgn", n));
        std::fs::write(&file, &pgn).map_err(|e| format!("could not save PGN: {}", e))?;
        use std::io::Write;
        if let Ok(mut all) = std::fs::OpenOptions::new().create(true).append(true).open(self.out_dir.join("all.pgn")) {
            let _ = writeln!(all, "{}", pgn);
        }
        let rec = GameRecord::from_game(&g, vec![wa.name.clone(), wb.name.clone()], serde_json::to_string(&(wa, wb)).unwrap_or_default(), &tags);
        if let Ok(mut db) = self.db.lock() {
            db.record_game(&rec)?;
        }
        let (pa, reason) = match g.outcome() {
            Outcome::Win { team: 0, reason } => (1.0, reason),
            Outcome::Win { reason, .. } => (0.0, reason),
            Outcome::Draw { reason } => (0.5, reason),
            Outcome::Ongoing => (0.5, "unfinished".into()),
        };
        self.update(|s| {
            for (idx, p) in [(a, pa), (b, 1.0 - pa)] {
                let st = &mut s.standings[idx];
                st.played += 1;
                st.points += p;
                match p {
                    x if x > 0.75 => st.wins += 1,
                    x if x < 0.25 => st.losses += 1,
                    _ => st.draws += 1,
                }
            }
            s.games.push(GameSummary { round: round.into(), white: wa.name.clone(), black: wb.name.clone(), result: g.result_tag(), reason, plies: g.moves.len(), pgn_file: file.display().to_string() });
        });
        if let Ok(s) = self.state.lock() {
            on_update(&s);
        }
        Ok(pa)
    }

    /// Run `f` over `items` on up to `concurrency` threads (each with its own
    /// engine host); results come back in item order. Stops early on stop/error.
    fn par<T: Send, R: Send>(&self, items: Vec<T>, f: impl Fn(&mut EngineHost, T) -> Result<R, String> + Sync) -> Result<Vec<R>, String> {
        let workers = (self.cfg.concurrency.clamp(1, max_concurrency()) as usize).min(items.len().max(1));
        let queue = Mutex::new(items.into_iter().enumerate().collect::<std::collections::VecDeque<_>>());
        let done: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
        let failed: Mutex<Option<String>> = Mutex::new(None);
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| {
                    let mut host = EngineHost::default();
                    loop {
                        if self.stop.load(Ordering::Relaxed) || failed.lock().map(|e| e.is_some()).unwrap_or(true) {
                            break;
                        }
                        let Some((i, item)) = queue.lock().ok().and_then(|mut q| q.pop_front()) else { break };
                        match f(&mut host, item) {
                            Ok(r) => {
                                if let Ok(mut d) = done.lock() {
                                    d.push((i, r));
                                }
                            }
                            Err(e) => {
                                if let Ok(mut x) = failed.lock() {
                                    x.get_or_insert(e);
                                }
                                break;
                            }
                        }
                    }
                });
            }
        });
        if let Some(e) = failed.into_inner().map_err(|e| e.to_string())? {
            return Err(e);
        }
        let mut d = done.into_inner().map_err(|e| e.to_string())?;
        d.sort_by_key(|x| x.0);
        Ok(d.into_iter().map(|x| x.1).collect())
    }

    pub fn run(&self, on_update: Upd) {
        let res = self.run_inner(on_update);
        self.update(|s| {
            s.running = false;
            s.current = None;
            if let Err(e) = res {
                s.error = Some(e);
            }
        });
        if let Ok(s) = self.state.lock() {
            on_update(&s);
        }
    }

    /// Swiss rounds: as configured, else ceil(log2(n)) + 1, capped at n - 1.
    fn swiss_rounds(&self) -> u32 {
        let n = self.cfg.entrants.len() as u32;
        self.cfg.rounds.unwrap_or_else(|| (32 - (n.max(2) - 1).leading_zeros()) + 1).clamp(1, n.saturating_sub(1).max(1))
    }

    fn run_inner(&self, on_update: Upd) -> Result<(), String> {
        validate(&self.cfg, &self.rules)?;
        std::fs::create_dir_all(&self.out_dir).map_err(|e| e.to_string())?;
        let n = self.cfg.entrants.len();
        self.update(|s| {
            *s = TournamentState {
                running: true,
                name: self.cfg.name.clone(),
                format: Some(self.cfg.format),
                board_id: self.cfg.board_id.clone(),
                standings: self.cfg.entrants.iter().map(|e| Standing { name: e.name.clone(), ..Default::default() }).collect(),
                total_games: match self.cfg.format {
                    Format::RoundRobin => (n * (n - 1) / 2) as u32 * self.cfg.games_per_pair.max(1),
                    Format::Knockout => (n.saturating_sub(1) * 2) as u32,
                    Format::Gauntlet => (n - 1) as u32 * self.cfg.games_per_pair.max(1),
                    Format::Swiss => self.swiss_rounds() * (n / 2) as u32,
                },
                out_dir: self.out_dir.display().to_string(),
                ..Default::default()
            }
        });
        let count = AtomicU32::new(0);
        let play = |host: &mut EngineHost, (w, b, label): (usize, usize, String)| self.game(host, w, b, &label, &count, on_update);
        match self.cfg.format {
            Format::RoundRobin => {
                let mut jobs = Vec::new();
                for i in 0..n {
                    for j in i + 1..n {
                        for k in 0..self.cfg.games_per_pair.max(1) {
                            let (w, b) = if k % 2 == 0 { (i, j) } else { (j, i) };
                            jobs.push((w, b, format!("RR {}-{} g{}", i + 1, j + 1, k + 1)));
                        }
                    }
                }
                self.par(jobs, play)?;
                if self.stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                self.update(|s| {
                    let best = s.standings.iter().cloned().max_by(|a, b| a.points.total_cmp(&b.points));
                    s.winner = best.map(|b| b.name);
                });
            }
            Format::Gauntlet => {
                let mut jobs = Vec::new();
                for j in 1..n {
                    for k in 0..self.cfg.games_per_pair.max(1) {
                        let (w, b) = if k % 2 == 0 { (0, j) } else { (j, 0) };
                        jobs.push((w, b, format!("G 1-{} g{}", j + 1, k + 1)));
                    }
                }
                self.par(jobs, play)?;
                if self.stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                self.update(|s| {
                    let best = s.standings.iter().cloned().max_by(|a, b| a.points.total_cmp(&b.points));
                    s.winner = best.map(|b| b.name);
                });
            }
            Format::Swiss => {
                let mut met = vec![vec![false; n]; n];
                let mut whites = vec![0i32; n];
                let mut had_bye = vec![false; n];
                for round in 1..=self.swiss_rounds() {
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    let scores: Vec<f32> = self.state.lock().map(|s| s.standings.iter().map(|x| x.points).collect()).unwrap_or_else(|_| vec![0.0; n]);
                    let (pairs, bye) = swiss_pairings(&scores, &met, &whites, &had_bye);
                    if let Some(p) = bye {
                        had_bye[p] = true;
                        let name = self.cfg.entrants[p].name.clone();
                        self.update(|s| {
                            s.standings[p].points += 1.0;
                            s.byes.push(format!("R{}: {}", round, name));
                        });
                    }
                    let mut jobs = Vec::new();
                    for (w, b) in pairs {
                        met[w][b] = true;
                        met[b][w] = true;
                        whites[w] += 1;
                        whites[b] -= 1;
                        jobs.push((w, b, format!("SW R{} {}v{}", round, w + 1, b + 1)));
                    }
                    // Games of one round are independent; the next round needs their scores.
                    self.par(jobs, play)?;
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                }
                self.update(|s| {
                    // Ties: the earlier seed wins.
                    let best = s.standings.iter().enumerate().max_by(|(i, a), (j, b)| a.points.total_cmp(&b.points).then(j.cmp(i)));
                    s.winner = best.map(|(_, b)| b.name.clone());
                });
            }
            Format::Knockout => {
                // Seeds in entry order. Odd field: top seed gets a bye.
                // Match = 2 games (colours swapped); tie -> up to 2 sudden-death
                // games; still tied -> the higher seed advances.
                let mut alive: Vec<usize> = (0..n).collect();
                let mut round = 1;
                while alive.len() > 1 {
                    let mut next = Vec::new();
                    let mut field = alive.clone();
                    if field.len() % 2 == 1 {
                        next.push(field.remove(0));
                    }
                    let half = field.len() / 2;
                    let matches: Vec<(usize, usize)> = (0..half).map(|m| (field[m], field[field.len() - 1 - m])).collect();
                    // Matches of a round run at the same time; games inside a match stay in order.
                    let winners = self.par(matches, |host, (a, b)| {
                        let label = |k: u32| format!("KO R{} {}v{} g{}", round, a + 1, b + 1, k);
                        let mut sa = self.game(host, a, b, &label(1), &count, on_update)?;
                        sa += 1.0 - self.game(host, b, a, &label(2), &count, on_update)?;
                        let mut games = 2u32;
                        // Sudden death while tied (max 2 extra games).
                        while (sa - games as f32 / 2.0).abs() < 0.01 && games < 4 && !self.stop.load(Ordering::Relaxed) {
                            games += 1;
                            sa += if games % 2 == 1 { self.game(host, a, b, &label(games), &count, on_update)? } else { 1.0 - self.game(host, b, a, &label(games), &count, on_update)? };
                        }
                        let half = games as f32 / 2.0;
                        Ok(if sa > half + 0.01 {
                            a
                        } else if sa < half - 0.01 {
                            b
                        } else {
                            a.min(b) // still tied: higher seed advances
                        })
                    })?;
                    if self.stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    next.extend(winners);
                    next.sort();
                    alive = next;
                    round += 1;
                }
                let w = alive.first().map(|&i| self.cfg.entrants[i].name.clone());
                self.update(|s| s.winner = w);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::standard_rules;

    fn eng(name: &str, depth: u32) -> EngineSpec {
        serde_json::from_value(serde_json::json!({ "id": name, "name": name, "backend": { "type": "internal" }, "depth": depth, "moveTimeMs": 30 })).unwrap()
    }

    #[test]
    fn three_engine_round_robin_and_knockout() {
        let dir = std::env::temp_dir().join(format!("cf-tourney-{}", std::process::id()));
        for format in [Format::RoundRobin, Format::Knockout] {
            let cfg = TournamentConfig { name: "mini".into(), board_id: "standard".into(), format, entrants: vec![eng("A", 2), eng("B", 1), eng("C", 1)], games_per_pair: 2, max_plies: 60, rounds: None, concurrency: 1 };
            let r = Runner { cfg, rules: Arc::new(standard_rules()), db: Arc::new(Mutex::new(Db::memory().unwrap())), out_dir: dir.join(format!("{:?}", format)), state: Default::default(), stop: Default::default(), on_move: None, god: Default::default() };
            r.run(&|_| {});
            let s = r.state.lock().unwrap().clone();
            assert!(s.error.is_none(), "{:?}", s.error);
            assert!(s.winner.is_some());
            match format {
                Format::RoundRobin => assert_eq!(s.games.len(), 6),
                Format::Knockout => assert!(s.games.len() >= 2),
                Format::Swiss | Format::Gauntlet => unreachable!("covered by their own test"),
            }
            assert!(std::path::Path::new(&s.games[0].pgn_file).is_file());
            assert_eq!(r.db.lock().unwrap().stats().total_games as usize, s.games.len());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// With concurrency on, several games really overlap; off, never more than one.
    #[test]
    fn concurrent_games_overlap_only_when_asked() {
        for (conc, want_overlap) in [(1u32, false), (3, true)] {
            let dir = std::env::temp_dir().join(format!("cf-par-{}-{}", conc, std::process::id()));
            let entrants = vec![eng("A", 2), eng("B", 2), eng("C", 2), eng("D", 2)];
            let cfg = TournamentConfig { name: "p".into(), board_id: "standard".into(), format: Format::RoundRobin, entrants, games_per_pair: 1, max_plies: 30, rounds: None, concurrency: conc };
            let r = Runner { cfg, rules: Arc::new(standard_rules()), db: Arc::new(Mutex::new(Db::memory().unwrap())), out_dir: dir.clone(), state: Default::default(), stop: Default::default(), on_move: None, god: Default::default() };
            let most = Mutex::new(0usize);
            r.run(&|st| {
                let mut m = most.lock().unwrap();
                *m = (*m).max(st.playing.len());
            });
            let st = r.state.lock().unwrap().clone();
            assert!(st.error.is_none(), "{:?}", st.error);
            assert_eq!(st.games.len(), 6);
            assert_eq!(st.standings.iter().map(|x| x.played).sum::<u32>(), 12);
            let m = *most.lock().unwrap();
            assert_eq!(m > 1, want_overlap, "concurrency {conc}: at most {m} at once");
            let files: std::collections::HashSet<_> = st.games.iter().map(|g| g.pgn_file.clone()).collect();
            assert_eq!(files.len(), 6, "every game gets its own PGN file");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// God Mode: a paused game waits; a forced move is played instead of the engine's.
    #[test]
    fn god_mode_pauses_and_forces_a_move() {
        let god = Arc::new(GodCtl::default());
        god.update(|g| {
            g.paused = true;
            g.forced.insert("R1".into(), "a2a3".into());
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (g2, s2) = (god.clone(), stop.clone());
        let t = std::thread::spawn(move || {
            let mut host = EngineHost::default();
            play_game_live(&mut host, &eng("W", 1), &eng("B", 1), Arc::new(standard_rules()), 4, &s2, "R1", &|_, _, _, _, _| {}, Some(&g2)).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!t.is_finished(), "paused: no move yet");
        god.update(|g| g.paused = false);
        let g = t.join().unwrap();
        assert_eq!(g.moves[0].uci, "a2a3", "the forced move was played");
        assert_eq!(g.moves.len(), 4);
        assert!(god.get().forced.is_empty());
    }

    #[test]
    fn swiss_pairings_avoid_rematches_and_give_one_bye_each() {
        let n = 5;
        let mut met = vec![vec![false; n]; n];
        let mut whites = vec![0; n];
        let mut bye = vec![false; n];
        let mut scores = vec![0.0f32; n];
        for round in 0..4 {
            let (pairs, b) = swiss_pairings(&scores, &met, &whites, &bye);
            assert_eq!(pairs.len(), 2);
            let p = b.expect("odd field");
            assert!(!bye[p], "round {round}: {p} already had a bye");
            bye[p] = true;
            for (w, k) in pairs {
                assert!(!met[w][k], "round {round}: rematch {w}-{k}");
                met[w][k] = true;
                met[k][w] = true;
                whites[w] += 1;
                whites[k] -= 1;
                scores[w] += 1.0; // white wins, to shuffle the ranking
            }
        }
        assert!(whites.iter().all(|w| w.abs() <= 2), "{whites:?}");
    }

    #[test]
    fn swiss_and_gauntlet_run_and_rate_engines() {
        let dir = std::env::temp_dir().join(format!("cf-swiss-{}", std::process::id()));
        let db = Arc::new(Mutex::new(Db::memory().unwrap()));
        for (format, expect) in [(Format::Swiss, 6usize), (Format::Gauntlet, 4)] {
            let entrants = vec![eng("A", 2), eng("B", 1), eng("C", 1), eng("D", 1), eng("E", 1)];
            let cfg = TournamentConfig { name: "t".into(), board_id: "standard".into(), format, entrants, games_per_pair: 1, max_plies: 40, rounds: Some(3), concurrency: 3 };
            let seen = Arc::new(Mutex::new(0usize));
            let s2 = seen.clone();
            let r = Runner { cfg, rules: Arc::new(standard_rules()), db: db.clone(), out_dir: dir.join(format!("{:?}", format)), state: Default::default(), stop: Default::default(), on_move: Some(Box::new(move |_, _, _, _, _| *s2.lock().unwrap() += 1)), god: Default::default() };
            r.run(&|_| {});
            let st = r.state.lock().unwrap().clone();
            assert!(st.error.is_none(), "{:?}", st.error);
            assert_eq!(st.games.len(), expect, "{format:?}");
            assert!(st.winner.is_some());
            assert!(*seen.lock().unwrap() > 0, "live hook fired");
            if format == Format::Swiss {
                assert_eq!(st.byes.len(), 3);
                let total: f32 = st.standings.iter().map(|s| s.points).sum();
                assert_eq!(total, 6.0 + 3.0, "games plus byes");
            } else {
                assert_eq!(st.standings[0].played, 4, "the gauntlet runner plays everyone");
            }
        }
        let board = db.lock().unwrap().leaderboard();
        assert_eq!(board.len(), 5);
        assert!(board.iter().all(|r| r.history.len() as i64 == r.games));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn elo_update_is_zero_sum_for_equal_k() {
        let (a, b) = crate::data::elo_update(1500.0, 1500.0, 1.0, 0, 0);
        assert_eq!((a, b), (1516.0, 1484.0));
        let (a, b) = crate::data::elo_update(1700.0, 1500.0, 0.5, 30, 30);
        assert!((a + b - 3200.0).abs() < 1e-9 && a < 1700.0);
    }
}
