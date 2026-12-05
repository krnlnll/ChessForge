//! Local learning database (SQLite, app data folder).
//! Stores compact game records, a personal opening book (position -> move ->
//! results) and per-engine / per-opening stats. "Self-improvement" here means
//! data-driven opening choices and statistics — NOT training a neural network.
//! Raw games beyond a cap are pruned; the aggregated book and stats are kept.
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;

pub const BOOK_PLIES: usize = 16;

/// SHA-256 of ADMIN_SALT + the global admin code (letters and digits, upper case).
const ADMIN_HASH: &str = "af32177102c22dd0b7b2ed68018db4d6a78a549d2162293be4c0f3b9889dce35";
const ADMIN_SALT: &str = "chessforge-admin-v1:";
const ADMIN_KEY: &str = "admin.unlocked";

pub struct Db {
    conn: Connection,
}

/// A stored game row, as exchanged by folder sync.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncGame {
    pub ts: i64,
    pub board_id: Option<String>,
    pub result: Option<String>,
    pub seats: Option<String>,
    pub plies: Option<i64>,
    pub pgn: Option<String>,
    pub settings: Option<String>,
    pub eco: Option<String>,
    pub opening: Option<String>,
    pub clocks: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GameRecord {
    pub board_id: String,
    pub pgn: String,
    pub moves_uci: Vec<String>,
    /// Position hash BEFORE each move, same length as `moves_uci`.
    pub hashes: Vec<u64>,
    /// Team that made each move.
    pub movers: Vec<u8>,
    pub sans: Vec<String>,
    /// Winning team, None = draw.
    pub winner: Option<u8>,
    pub result: String,
    /// Seat labels per team (engine name or "Human").
    pub seats: Vec<String>,
    pub settings_json: String,
    /// ECO code and opening name (standard chess).
    pub eco: Option<String>,
    pub opening: Option<String>,
    /// Imported from a PGN file: kept for search, but not learned (no book,
    /// stats or ratings from other people's games).
    pub imported: bool,
    /// JSON array: the mover's remaining clock (ms) after each ply, or null (timed games only).
    pub clocks: Option<String>,
}

/// One of your stored games (a Human seat), for the profile.
pub struct HumanGame {
    pub id: i64,
    pub ts: i64,
    pub board_id: String,
    pub result: String,
    pub settings: String,
    pub pgn: String,
    pub clocks: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFilter {
    pub text: Option<String>,
    pub result: Option<String>,
    pub board_id: Option<String>,
    pub from_ts: Option<i64>,
    pub to_ts: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRow {
    pub id: i64,
    pub ts: i64,
    pub board_id: String,
    pub result: String,
    pub seats: String,
    pub plies: i64,
    pub eco: String,
    pub opening: String,
}

pub const START_ELO: f64 = 1500.0;

/// Standard Elo update. K = 32 for each player's first 20 games, then 16.
pub fn elo_update(ra: f64, rb: f64, score_a: f64, games_a: i64, games_b: i64) -> (f64, f64) {
    let expected_a = 1.0 / (1.0 + 10f64.powf((rb - ra) / 400.0));
    let k = |g: i64| if g < 20 { 32.0 } else { 16.0 };
    (ra + k(games_a) * (score_a - expected_a), rb + k(games_b) * ((1.0 - score_a) - (1.0 - expected_a)))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingRow {
    pub name: String,
    pub rating: i32,
    pub games: i64,
    /// Rating after each game, oldest first.
    pub history: Vec<i32>,
}

/// A training position taken from one of your games.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Puzzle {
    pub id: i64,
    pub game_id: i64,
    pub board_id: String,
    pub fen: String,
    pub solution: String,
    pub solution_san: String,
    pub played: String,
    pub played_san: String,
    /// Engine score of the solution, mover's perspective (centipawns).
    pub best_score: i32,
    pub class: String,
    pub side: u8,
    pub solved: bool,
    pub attempts: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub board_id: String,
    pub pos: String,
    pub uci: String,
    pub san: String,
    pub fen: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookMove {
    pub uci: String,
    pub games: i64,
    pub wins: i64,
    pub draws: i64,
    pub losses: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatRow {
    pub key: String,
    pub board_id: String,
    pub games: i64,
    pub wins: i64,
    pub draws: i64,
    pub losses: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub stored_games: i64,
    pub total_games: i64,
    pub book_entries: i64,
    pub engines: Vec<StatRow>,
    pub openings: Vec<StatRow>,
    pub recent: Vec<RecentGame>,
    pub db_bytes: i64,
    pub prune_cap: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentGame {
    pub id: i64,
    pub ts: i64,
    pub board_id: String,
    pub result: String,
    pub seats: String,
    pub plies: i64,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> Result<Db, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        Self::init(conn)
    }

    /// Consistent copy of the whole database into a new file.
    pub fn backup_to(&self, path: &Path) -> Result<(), String> {
        self.conn.backup(rusqlite::MAIN_DB, path, None::<fn(rusqlite::backup::Progress)>).map_err(|e| e.to_string())?;
        // Compact the copy (free pages left by deleted games are dropped).
        Connection::open(path).and_then(|c| c.execute_batch("PRAGMA journal_mode=DELETE; VACUUM;")).map_err(|e| e.to_string())
    }

    /// Counter value (challenges and other tallies); 0 when never set.
    pub fn counter(&self, key: &str) -> i64 {
        self.conn.query_row("SELECT value FROM counters WHERE key=?1", [key], |r| r.get(0)).unwrap_or(0)
    }

    /// Add `n` to a counter and return the new value.
    pub fn add_counter(&self, key: &str, n: i64) -> Result<i64, String> {
        self.conn
            .execute("INSERT INTO counters(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=value+?2", params![key, n])
            .map_err(|e| e.to_string())?;
        Ok(self.counter(key))
    }

    /// Raise a counter to at least `v` (records such as "best streak").
    pub fn max_counter(&self, key: &str, v: i64) -> Result<(), String> {
        self.conn
            .execute("INSERT INTO counters(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=MAX(value,?2)", params![key, v])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Every counter whose key starts with `prefix`.
    pub fn counters_with(&self, prefix: &str) -> Vec<(String, i64)> {
        let Ok(mut st) = self.conn.prepare("SELECT key,value FROM counters WHERE substr(key,1,length(?1))=?1") else { return vec![] };
        st.query_map([prefix], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    /// Store the first plies of a self-play game in the per-variant self book.
    pub fn selfbook_add(&mut self, board_id: &str, hashes: &[u64], moves: &[String], movers: &[u8], winner: Option<u8>) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        for i in 0..moves.len().min(hashes.len()).min(movers.len()).min(BOOK_PLIES) {
            let (w, d, l) = match winner {
                None => (0, 1, 0),
                Some(t) if t == movers[i] => (1, 0, 0),
                Some(_) => (0, 0, 1),
            };
            tx.execute(
                "INSERT INTO selfbook(board_id,pos,mv,games,wins,draws,losses) VALUES(?1,?2,?3,1,?4,?5,?6)
                 ON CONFLICT(board_id,pos,mv) DO UPDATE SET games=games+1, wins=wins+?4, draws=draws+?5, losses=losses+?6",
                params![board_id, hashes[i] as i64, moves[i], w, d, l],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn selfbook_moves(&self, board_id: &str, pos: u64) -> Vec<BookMove> {
        let Ok(mut st) = self.conn.prepare("SELECT mv,games,wins,draws,losses FROM selfbook WHERE board_id=?1 AND pos=?2 ORDER BY games DESC") else { return vec![] };
        st.query_map(params![board_id, pos as i64], |r| Ok(BookMove { uci: r.get(0)?, games: r.get(1)?, wins: r.get(2)?, draws: r.get(3)?, losses: r.get(4)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    /// Positions stored in the self book of one board.
    pub fn selfbook_size(&self, board_id: &str) -> i64 {
        self.conn.query_row("SELECT COUNT(DISTINCT pos) FROM selfbook WHERE board_id=?1", [board_id], |r| r.get(0)).unwrap_or(0)
    }

    pub fn selfbook_clear(&self, board_id: &str) -> Result<(), String> {
        self.conn.execute("DELETE FROM selfbook WHERE board_id=?1", [board_id]).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Replace the live database contents with those of `path`.
    pub fn restore_from(&mut self, path: &Path) -> Result<(), String> {
        self.conn.restore(rusqlite::MAIN_DB, path, None::<fn(rusqlite::backup::Progress)>).map_err(|e| e.to_string())
    }

    pub fn memory() -> Result<Db, String> {
        Self::init(Connection::open_in_memory().map_err(|e| e.to_string())?)
    }

    fn init(conn: Connection) -> Result<Db, String> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS games (id INTEGER PRIMARY KEY, ts INTEGER, board_id TEXT, result TEXT, seats TEXT, plies INTEGER, pgn TEXT, settings TEXT);
             CREATE TABLE IF NOT EXISTS book (board_id TEXT, pos INTEGER, mv TEXT, games INTEGER, wins INTEGER, draws INTEGER, losses INTEGER, PRIMARY KEY(board_id, pos, mv));
             CREATE TABLE IF NOT EXISTS stats (kind TEXT, key TEXT, board_id TEXT, games INTEGER, wins INTEGER, draws INTEGER, losses INTEGER, PRIMARY KEY(kind, key, board_id));
             CREATE TABLE IF NOT EXISTS counters (key TEXT PRIMARY KEY, value INTEGER);
             CREATE TABLE IF NOT EXISTS reviews (key TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS puzzles (id INTEGER PRIMARY KEY, game_id INTEGER, board_id TEXT, fen TEXT, solution TEXT, solution_san TEXT, played TEXT, played_san TEXT,
                 best_score INTEGER, class TEXT, side INTEGER, solved INTEGER DEFAULT 0, attempts INTEGER DEFAULT 0, ts INTEGER, UNIQUE(game_id, fen));
             CREATE TABLE IF NOT EXISTS puzzle_scan (game_id INTEGER PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS ratings (name TEXT PRIMARY KEY, rating REAL NOT NULL, games INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS rating_history (id INTEGER PRIMARY KEY, ts INTEGER, name TEXT, rating REAL);
             CREATE TABLE IF NOT EXISTS srs (kind TEXT, item TEXT, ease REAL, interval REAL, due INTEGER, reps INTEGER, lapses INTEGER, PRIMARY KEY(kind, item));
             CREATE TABLE IF NOT EXISTS daily (day INTEGER PRIMARY KEY, puzzles INTEGER DEFAULT 0, opening INTEGER DEFAULT 0, endgame INTEGER DEFAULT 0);
             CREATE TABLE IF NOT EXISTS repertoire (side INTEGER, pos INTEGER, mv TEXT, san TEXT, note TEXT, PRIMARY KEY(side, pos, mv));
             CREATE TABLE IF NOT EXISTS lessons (board_id TEXT, pos INTEGER, mv TEXT, san TEXT, fen TEXT, ts INTEGER, PRIMARY KEY(board_id, pos));
             CREATE TABLE IF NOT EXISTS selfbook (board_id TEXT, pos INTEGER, mv TEXT, games INTEGER, wins INTEGER, draws INTEGER, losses INTEGER, PRIMARY KEY(board_id, pos, mv));
             CREATE TABLE IF NOT EXISTS lab_runs (id INTEGER PRIMARY KEY, ts INTEGER, kind TEXT, title TEXT, json TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS idx_games_board ON games(board_id, ts);
             CREATE INDEX IF NOT EXISTS idx_games_ts ON games(ts);
             CREATE INDEX IF NOT EXISTS idx_puzzles_open ON puzzles(board_id, solved);
             CREATE INDEX IF NOT EXISTS idx_rating_history ON rating_history(name, ts);",
        )
        .map_err(|e| e.to_string())?;
        // Columns added after the first release: opening name / ECO per game.
        let cols: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('games')")
            .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0)).map(|it| it.filter_map(|x| x.ok()).collect()))
            .map_err(|e| e.to_string())?;
        for (col, ty) in [("eco", "TEXT"), ("opening", "TEXT"), ("clocks", "TEXT")] {
            if !cols.iter().any(|c| c == col) {
                conn.execute_batch(&format!("ALTER TABLE games ADD COLUMN {} {};", col, ty)).map_err(|e| e.to_string())?;
            }
        }
        Ok(Db { conn })
    }

    // ---------- settings ----------
    /// Cached post-game review (JSON) for a game key.
    pub fn review(&self, key: &str) -> Option<String> {
        self.conn.query_row("SELECT json FROM reviews WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn put_review(&self, key: &str, json: &str) -> Result<(), String> {
        self.conn.execute("INSERT OR REPLACE INTO reviews(key, json) VALUES(?1, ?2)", [key, json]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value]).map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn delete(&self, key: &str) -> Result<(), String> {
        self.conn.execute("DELETE FROM settings WHERE key=?1", [key]).map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn prune_cap(&self) -> i64 {
        self.get("pruneCap").and_then(|v| v.parse().ok()).unwrap_or(500)
    }

    // ---------- games / book / stats ----------
    fn bump(&self, kind: &str, key: &str, board: &str, w: i64, d: i64, l: i64) -> rusqlite::Result<usize> {
        self.conn.execute(
            "INSERT INTO stats(kind,key,board_id,games,wins,draws,losses) VALUES(?1,?2,?3,1,?4,?5,?6)
             ON CONFLICT(kind,key,board_id) DO UPDATE SET games=games+1, wins=wins+?4, draws=draws+?5, losses=losses+?6",
            params![kind, key, board, w, d, l],
        )
    }

    pub fn record_game(&mut self, g: &GameRecord) -> Result<i64, String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO games(ts,board_id,result,seats,plies,pgn,settings,eco,opening,clocks) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![now(), g.board_id, g.result, g.seats.join(" vs "), g.moves_uci.len() as i64, g.pgn, g.settings_json, g.eco, g.opening, g.clocks],
        )
        .map_err(|e| e.to_string())?;
        let id = tx.last_insert_rowid();
        if g.imported {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(id);
        }
        let wdl = |team: u8| match g.winner {
            None => (0, 1, 0),
            Some(w) if w == team => (1, 0, 0),
            Some(_) => (0, 0, 1),
        };
        for i in 0..g.moves_uci.len().min(BOOK_PLIES) {
            let (w, d, l) = wdl(g.movers[i]);
            tx.execute(
                "INSERT INTO book(board_id,pos,mv,games,wins,draws,losses) VALUES(?1,?2,?3,1,?4,?5,?6)
                 ON CONFLICT(board_id,pos,mv) DO UPDATE SET games=games+1, wins=wins+?4, draws=draws+?5, losses=losses+?6",
                params![g.board_id, g.hashes[i] as i64, g.moves_uci[i], w, d, l],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute("INSERT INTO counters(key,value) VALUES('total',1) ON CONFLICT(key) DO UPDATE SET value=value+1", []).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        // Internal Elo among engines (human seats are not rated).
        if g.seats.len() == 2 && g.seats.iter().all(|s| s != "Human") && g.seats[0] != g.seats[1] {
            let score = match g.winner {
                Some(0) => 1.0,
                Some(_) => 0.0,
                None => 0.5,
            };
            self.rate(&g.seats[0], &g.seats[1], score)?;
        }
        // Opening = first 6 plies in SAN (no ECO database bundled).
        let opening = if g.sans.is_empty() { "(no moves)".to_string() } else { g.sans.iter().take(6).cloned().collect::<Vec<_>>().join(" ") };
        // Opening stats from team 0's perspective.
        let (w, d, l) = wdl(0);
        self.bump("opening", &opening, &g.board_id, w, d, l).map_err(|e| e.to_string())?;
        for (team, label) in g.seats.iter().enumerate() {
            let (w, d, l) = wdl(team as u8);
            self.bump("engine", label, &g.board_id, w, d, l).map_err(|e| e.to_string())?;
        }
        self.prune()?;
        Ok(id)
    }

    /// Keep only the newest `pruneCap` raw games (book/stats aggregates stay).
    pub fn prune(&self) -> Result<usize, String> {
        let cap = self.prune_cap();
        self.conn.execute("DELETE FROM games WHERE id NOT IN (SELECT id FROM games ORDER BY id DESC LIMIT ?1)", [cap]).map_err(|e| e.to_string())
    }

    pub fn book_moves(&self, board_id: &str, pos: u64) -> Vec<BookMove> {
        let Ok(mut st) = self.conn.prepare("SELECT mv,games,wins,draws,losses FROM book WHERE board_id=?1 AND pos=?2 ORDER BY games DESC") else { return vec![] };
        st.query_map(params![board_id, pos as i64], |r| Ok(BookMove { uci: r.get(0)?, games: r.get(1)?, wins: r.get(2)?, draws: r.get(3)?, losses: r.get(4)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    fn rows(&self, kind: &str) -> Vec<StatRow> {
        let Ok(mut st) = self.conn.prepare("SELECT key,board_id,games,wins,draws,losses FROM stats WHERE kind=?1 ORDER BY games DESC LIMIT 50") else { return vec![] };
        st.query_map([kind], |r| Ok(StatRow { key: r.get(0)?, board_id: r.get(1)?, games: r.get(2)?, wins: r.get(3)?, draws: r.get(4)?, losses: r.get(5)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn stats(&self) -> Stats {
        let one = |sql: &str| -> i64 { self.conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
        let recent = self
            .conn
            .prepare("SELECT id,ts,board_id,result,seats,plies FROM games ORDER BY id DESC LIMIT 20")
            .and_then(|mut st| {
                st.query_map([], |r| Ok(RecentGame { id: r.get(0)?, ts: r.get(1)?, board_id: r.get(2)?, result: r.get(3)?, seats: r.get(4)?, plies: r.get(5)? }))
                    .map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>())
            })
            .unwrap_or_default();
        Stats {
            stored_games: one("SELECT COUNT(*) FROM games"),
            total_games: one("SELECT value FROM counters WHERE key='total'"),
            book_entries: one("SELECT COUNT(*) FROM book"),
            engines: self.rows("engine"),
            openings: self.rows("opening"),
            recent,
            db_bytes: one("SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()"),
            prune_cap: self.prune_cap(),
        }
    }

    // ---------- puzzles from your own games ----------

    /// Stored games not yet scanned for puzzles: (id, board_id, seats, pgn), newest first.
    pub fn unscanned_games(&self, limit: i64) -> Vec<(i64, String, String, String)> {
        let Ok(mut st) = self.conn.prepare(
            "SELECT id, board_id, seats, pgn FROM games WHERE id NOT IN (SELECT game_id FROM puzzle_scan) ORDER BY id DESC LIMIT ?1",
        ) else {
            return vec![];
        };
        st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    pub fn mark_scanned(&self, game_id: i64) -> Result<(), String> {
        self.conn.execute("INSERT OR IGNORE INTO puzzle_scan(game_id) VALUES(?1)", [game_id]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn add_puzzle(&self, p: &Puzzle) -> Result<bool, String> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO puzzles(game_id,board_id,fen,solution,solution_san,played,played_san,best_score,class,side,ts) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![p.game_id, p.board_id, p.fen, p.solution, p.solution_san, p.played, p.played_san, p.best_score, p.class, p.side, now()],
            )
            .map(|n| n > 0)
            .map_err(|e| e.to_string())
    }

    // ---------- training: spaced repetition, daily plan, repertoire ----------

    pub fn srs_get(&self, kind: &str, item: &str) -> Option<crate::training::Card> {
        self.conn
            .query_row("SELECT kind,item,ease,interval,due,reps,lapses FROM srs WHERE kind=?1 AND item=?2", [kind, item], |r| {
                Ok(crate::training::Card { kind: r.get(0)?, item: r.get(1)?, ease: r.get(2)?, interval_days: r.get(3)?, due: r.get(4)?, reps: r.get(5)?, lapses: r.get(6)? })
            })
            .optional()
            .ok()
            .flatten()
    }

    pub fn srs_put(&self, c: &crate::training::Card) -> Result<(), String> {
        self.conn
            .execute("INSERT OR REPLACE INTO srs(kind,item,ease,interval,due,reps,lapses) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![c.kind, c.item, c.ease, c.interval_days, c.due, c.reps, c.lapses])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Cards due at `now`, oldest first, and how many cards exist in total.
    pub fn srs_due(&self, now: i64, limit: i64) -> (Vec<crate::training::Card>, i64) {
        let total = self.conn.query_row("SELECT COUNT(*) FROM srs", [], |r| r.get(0)).unwrap_or(0);
        let Ok(mut st) = self.conn.prepare("SELECT kind,item,ease,interval,due,reps,lapses FROM srs WHERE due<=?1 ORDER BY due LIMIT ?2") else { return (vec![], total) };
        let due = st
            .query_map(params![now, limit], |r| Ok(crate::training::Card { kind: r.get(0)?, item: r.get(1)?, ease: r.get(2)?, interval_days: r.get(3)?, due: r.get(4)?, reps: r.get(5)?, lapses: r.get(6)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default();
        (due, total)
    }

    pub fn daily_add(&self, day: i64, kind: &str) -> Result<(), String> {
        let col = match kind {
            "puzzles" => "puzzles",
            "opening" => "opening",
            "endgame" => "endgame",
            _ => return Err("unknown daily task".into()),
        };
        self.conn
            .execute(&format!("INSERT INTO daily(day,{col}) VALUES(?1,1) ON CONFLICT(day) DO UPDATE SET {col}={col}+1"), [day])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn daily_get(&self, day: i64) -> crate::training::DayProgress {
        self.conn
            .query_row("SELECT puzzles,opening,endgame FROM daily WHERE day=?1", [day], |r| Ok(crate::training::DayProgress { puzzles: r.get(0)?, opening: r.get(1)?, endgame: r.get(2)? }))
            .unwrap_or_default()
    }

    /// Days on which the whole daily plan was done.
    pub fn daily_complete_days(&self) -> Vec<i64> {
        use crate::training::{GOAL_ENDGAME, GOAL_OPENING, GOAL_PUZZLES};
        let Ok(mut st) = self.conn.prepare("SELECT day FROM daily WHERE puzzles>=?1 AND opening>=?2 AND endgame>=?3") else { return vec![] };
        st.query_map(params![GOAL_PUZZLES, GOAL_OPENING, GOAL_ENDGAME], |r| r.get(0)).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    pub fn rep_add(&self, side: u8, pos: u64, mv: &str, san: &str, note: &str) -> Result<(), String> {
        self.conn
            .execute("INSERT INTO repertoire(side,pos,mv,san,note) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(side,pos,mv) DO UPDATE SET note=?5", params![side, pos as i64, mv, san, note])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn rep_delete(&self, side: u8, pos: u64, mv: &str) -> Result<(), String> {
        self.conn.execute("DELETE FROM repertoire WHERE side=?1 AND pos=?2 AND mv=?3", params![side, pos as i64, mv]).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Repertoire moves (uci, san, note) stored for `side` at a position.
    pub fn rep_moves(&self, side: u8, pos: u64) -> Vec<(String, String, String)> {
        let Ok(mut st) = self.conn.prepare("SELECT mv,san,note FROM repertoire WHERE side=?1 AND pos=?2 ORDER BY san") else { return vec![] };
        st.query_map(params![side, pos as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    pub fn rep_count(&self, side: u8) -> i64 {
        self.conn.query_row("SELECT COUNT(*) FROM repertoire WHERE side=?1", [side], |r| r.get(0)).unwrap_or(0)
    }

    /// A random stored standard game with at least `min_plies` (id, pgn).
    /// Newest stored standard games: (PGN, result).
    /// Engine Lab history: one finished measurement (benchmark, SPRT, league...).
    pub fn lab_run_add(&self, kind: &str, title: &str, json: &str) -> Result<i64, String> {
        self.conn.execute("INSERT INTO lab_runs (ts, kind, title, json) VALUES (?1, ?2, ?3, ?4)", rusqlite::params![now(), kind, title, json]).map_err(|e| e.to_string())?;
        // Keep the newest 500.
        self.conn.execute("DELETE FROM lab_runs WHERE id NOT IN (SELECT id FROM lab_runs ORDER BY id DESC LIMIT 500)", []).map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first: (id, ts, kind, title, json).
    pub fn lab_runs(&self, limit: i64) -> Vec<(i64, i64, String, String, String)> {
        let Ok(mut st) = self.conn.prepare("SELECT id, ts, kind, title, json FROM lab_runs ORDER BY id DESC LIMIT ?1") else { return vec![] };
        st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    pub fn lab_run_delete(&self, id: i64) -> Result<(), String> {
        self.conn.execute("DELETE FROM lab_runs WHERE id=?1", [id]).map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn standard_games(&self, limit: i64) -> Vec<(String, String)> {
        let Ok(mut st) = self.conn.prepare("SELECT pgn, result FROM games WHERE board_id='standard' ORDER BY id DESC LIMIT ?1") else { return vec![] };
        st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default()
    }

    /// The "White vs Black" seat labels of a stored game.
    pub fn game_seats(&self, id: i64) -> Option<String> {
        self.conn.query_row("SELECT seats FROM games WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn random_game(&self, min_plies: i64) -> Option<(i64, String)> {
        self.conn.query_row("SELECT id, pgn FROM games WHERE board_id='standard' AND plies>=?1 ORDER BY RANDOM() LIMIT 1", [min_plies], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()
    }

    pub fn puzzles(&self) -> Vec<Puzzle> {
        let Ok(mut st) = self.conn.prepare(
            "SELECT id,game_id,board_id,fen,solution,solution_san,played,played_san,best_score,class,side,solved,attempts FROM puzzles ORDER BY solved ASC, id DESC",
        ) else {
            return vec![];
        };
        st.query_map([], |r| {
            Ok(Puzzle {
                id: r.get(0)?,
                game_id: r.get(1)?,
                board_id: r.get(2)?,
                fen: r.get(3)?,
                solution: r.get(4)?,
                solution_san: r.get(5)?,
                played: r.get(6)?,
                played_san: r.get(7)?,
                best_score: r.get(8)?,
                class: r.get(9)?,
                side: r.get(10)?,
                solved: r.get::<_, i64>(11)? != 0,
                attempts: r.get(12)?,
            })
        })
        .map(|it| it.filter_map(|x| x.ok()).collect())
        .unwrap_or_default()
    }

    pub fn puzzle_result(&self, id: i64, solved: bool) -> Result<(), String> {
        self.conn
            .execute("UPDATE puzzles SET attempts=attempts+1, solved=MAX(solved, ?2) WHERE id=?1", params![id, solved as i64])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    // ---------- internal Elo ----------

    fn rating_of(&self, name: &str) -> (f64, i64) {
        self.conn.query_row("SELECT rating, games FROM ratings WHERE name=?1", [name], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten().unwrap_or((START_ELO, 0))
    }

    /// Update both ratings after a game; `score_a` is 1, 0.5 or 0 for `a`.
    pub fn rate(&self, a: &str, b: &str, score_a: f64) -> Result<(), String> {
        let (ra, ga) = self.rating_of(a);
        let (rb, gb) = self.rating_of(b);
        let (na, nb) = elo_update(ra, rb, score_a, ga, gb);
        let ts = now();
        for (name, r, g) in [(a, na, ga + 1), (b, nb, gb + 1)] {
            self.conn
                .execute("INSERT INTO ratings(name,rating,games) VALUES(?1,?2,?3) ON CONFLICT(name) DO UPDATE SET rating=?2, games=?3", params![name, r, g])
                .map_err(|e| e.to_string())?;
            self.conn.execute("INSERT INTO rating_history(ts,name,rating) VALUES(?1,?2,?3)", params![ts, name, r]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Leaderboard, best first, with each engine's rating history.
    pub fn leaderboard(&self) -> Vec<RatingRow> {
        let Ok(mut st) = self.conn.prepare("SELECT name, rating, games FROM ratings ORDER BY rating DESC") else { return vec![] };
        let rows: Vec<(String, f64, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|it| it.filter_map(|x| x.ok()).collect()).unwrap_or_default();
        rows.into_iter()
            .map(|(name, rating, games)| {
                let history = self
                    .conn
                    .prepare("SELECT rating FROM rating_history WHERE name=?1 ORDER BY id")
                    .and_then(|mut st| st.query_map([&name], |r| r.get::<_, f64>(0)).map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>()))
                    .unwrap_or_default();
                RatingRow { name, rating: rating.round() as i32, games, history: history.into_iter().map(|x| x.round() as i32).collect() }
            })
            .collect()
    }

    // ---------- lessons you taught the engine ----------
    /// Remember `mv` as the move to play in position `pos` (replaces an older lesson there).
    pub fn lesson_put(&self, board_id: &str, pos: u64, mv: &str, san: &str, fen: &str) -> Result<(), String> {
        self.conn
            .execute("INSERT OR REPLACE INTO lessons(board_id,pos,mv,san,fen,ts) VALUES(?1,?2,?3,?4,?5,?6)", params![board_id, pos as i64, mv, san, fen, now()])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    pub fn lesson_get(&self, board_id: &str, pos: u64) -> Option<String> {
        self.conn.query_row("SELECT mv FROM lessons WHERE board_id=?1 AND pos=?2", params![board_id, pos as i64], |r| r.get(0)).optional().ok().flatten()
    }
    /// Newest first: (board, pos as hex, move, SAN, FEN, time).
    pub fn lessons(&self) -> Vec<Lesson> {
        let Ok(mut st) = self.conn.prepare("SELECT board_id, pos, mv, san, fen, ts FROM lessons ORDER BY ts DESC") else { return vec![] };
        st.query_map([], |r| Ok(Lesson { board_id: r.get(0)?, pos: format!("{:016x}", r.get::<_, i64>(1)? as u64), uci: r.get(2)?, san: r.get(3)?, fen: r.get(4)?, ts: r.get(5)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }
    pub fn lesson_delete(&self, board_id: &str, pos: u64) -> Result<(), String> {
        self.conn.execute("DELETE FROM lessons WHERE board_id=?1 AND pos=?2", params![board_id, pos as i64]).map(|_| ()).map_err(|e| e.to_string())
    }

    // ---------- searchable game database ----------

    /// Fill in opening names for stored standard games that lack one.
    pub fn backfill_openings(&self, rules: std::sync::Arc<crate::core::rules::Rules>, limit: i64) -> Result<usize, String> {
        let rows: Vec<(i64, String)> = self
            .conn
            .prepare("SELECT id, pgn FROM games WHERE eco IS NULL AND board_id='standard' ORDER BY id DESC LIMIT ?1")
            .and_then(|mut st| st.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?))).map(|it| it.filter_map(|x| x.ok()).collect()))
            .map_err(|e| e.to_string())?;
        let mut n = 0;
        for (id, pgn) in rows {
            let op = crate::core::pgn::parse_pgn(&pgn).first().and_then(|g| crate::core::pgn::replay(rules.clone(), g).ok()).and_then(|g| crate::core::eco::opening_of(&g));
            let (eco, name) = op.map(|o| (o.eco, o.name)).unwrap_or_else(|| ("-".into(), String::new()));
            self.conn.execute("UPDATE games SET eco=?2, opening=?3 WHERE id=?1", params![id, eco, name]).map_err(|e| e.to_string())?;
            n += 1;
        }
        Ok(n)
    }

    pub fn search_games(&self, f: &GameFilter) -> Vec<GameRow> {
        let mut sql = String::from("SELECT id,ts,board_id,result,seats,plies,COALESCE(eco,''),COALESCE(opening,'') FROM games WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![];
        if let Some(t) = f.text.as_ref().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            sql += " AND (seats LIKE ?{n} OR opening LIKE ?{n} OR eco LIKE ?{n} OR pgn LIKE ?{n})";
            let n = args.len() + 1;
            sql = sql.replace("{n}", &n.to_string());
            args.push(Box::new(format!("%{}%", t)));
        }
        for (col, val) in [("result", &f.result), ("board_id", &f.board_id)] {
            if let Some(v) = val.as_ref().filter(|v| !v.is_empty()) {
                sql += &format!(" AND {} = ?{}", col, args.len() + 1);
                args.push(Box::new(v.clone()));
            }
        }
        if let Some(from) = f.from_ts {
            sql += &format!(" AND ts >= ?{}", args.len() + 1);
            args.push(Box::new(from));
        }
        if let Some(to) = f.to_ts {
            sql += &format!(" AND ts <= ?{}", args.len() + 1);
            args.push(Box::new(to));
        }
        sql += &format!(" ORDER BY id DESC LIMIT {}", f.limit.unwrap_or(200).clamp(1, 1000));
        let Ok(mut st) = self.conn.prepare(&sql) else { return vec![] };
        let params: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        st.query_map(params.as_slice(), |r| {
            Ok(GameRow { id: r.get(0)?, ts: r.get(1)?, board_id: r.get(2)?, result: r.get(3)?, seats: r.get(4)?, plies: r.get(5)?, eco: r.get(6)?, opening: r.get(7)? })
        })
        .map(|it| it.filter_map(|x| x.ok()).collect())
        .unwrap_or_default()
    }

    /// Your games (a seat labelled "Human"), oldest first.
    /// Every stored game as plain rows (folder sync).
    pub fn games_export(&self) -> Vec<SyncGame> {
        let Ok(mut st) = self.conn.prepare("SELECT ts, board_id, result, seats, plies, pgn, settings, eco, opening, clocks FROM games ORDER BY id") else { return vec![] };
        st.query_map([], |r| {
            Ok(SyncGame { ts: r.get(0)?, board_id: r.get(1)?, result: r.get(2)?, seats: r.get(3)?, plies: r.get(4)?, pgn: r.get(5)?, settings: r.get(6)?, eco: r.get(7)?, opening: r.get(8)?, clocks: r.get(9)? })
        })
        .map(|it| it.filter_map(|x| x.ok()).collect())
        .unwrap_or_default()
    }

    /// Add games from another device that are not here yet (same time, board
    /// and moves = the same game). They are stored as they are: not learned again.
    pub fn games_import(&mut self, games: &[SyncGame]) -> Result<usize, String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        let mut added = 0;
        for g in games {
            let have: bool = tx
                .query_row("SELECT EXISTS(SELECT 1 FROM games WHERE ts = ?1 AND board_id IS ?2 AND pgn IS ?3)", params![g.ts, g.board_id, g.pgn], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if !have {
                tx.execute(
                    "INSERT INTO games(ts,board_id,result,seats,plies,pgn,settings,eco,opening,clocks) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![g.ts, g.board_id, g.result, g.seats, g.plies, g.pgn, g.settings, g.eco, g.opening, g.clocks],
                )
                .map_err(|e| e.to_string())?;
                added += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(added)
    }

    pub fn human_games(&self) -> Vec<HumanGame> {
        let Ok(mut st) = self.conn.prepare("SELECT id, ts, board_id, result, settings, pgn, clocks FROM games WHERE seats LIKE '%Human%' ORDER BY id") else { return vec![] };
        st.query_map([], |r| Ok(HumanGame { id: r.get(0)?, ts: r.get(1)?, board_id: r.get(2)?, result: r.get(3)?, settings: r.get::<_, Option<String>>(4)?.unwrap_or_default(), pgn: r.get(5)?, clocks: r.get(6)? }))
            .map(|it| it.filter_map(|x| x.ok()).collect())
            .unwrap_or_default()
    }

    pub fn game_pgn(&self, id: i64) -> Option<String> {
        self.conn.query_row("SELECT pgn FROM games WHERE id=?1", [id], |r| r.get(0)).optional().ok().flatten()
    }

    /// Admin: wipe learning data (keeps settings and the license).
    pub fn reset_learning(&self) -> Result<(), String> {
        self.conn.execute_batch("DELETE FROM games; DELETE FROM book; DELETE FROM stats; DELETE FROM counters; DELETE FROM reviews; DELETE FROM puzzles; DELETE FROM puzzle_scan; DELETE FROM ratings; DELETE FROM rating_history; DELETE FROM lessons; DELETE FROM selfbook; DELETE FROM settings WHERE key IN ('mirror','rivalMemory'); VACUUM;").map_err(|e| e.to_string())
    }

    // ---------- admin code ----------
    // SOFT UNLOCK ONLY: one global admin code for every install. Only its SHA-256
    // hash is in the program, never the code itself, but a check that runs on the
    // user's own machine can always be found and patched by someone who digs into
    // the binary. It hides admin tools (God Mode, resets); it is not anti-crack
    // protection, which would need a server.

    /// Drop the per-install key of older versions (replaced by the global code).
    pub fn license_init(&self) -> Result<(), String> {
        for k in ["license.salt", "license.hash", "license.reveal"] {
            self.delete(k)?;
        }
        Ok(())
    }

    /// Does `code` match the global admin code? Case, spaces and dashes do not matter.
    pub fn license_verify(code: &str) -> bool {
        let norm: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
        let got = hex(&Sha256::digest(format!("{}{}", ADMIN_SALT, norm).as_bytes()));
        // Length-constant comparison.
        got.len() == ADMIN_HASH.len() && got.bytes().zip(ADMIN_HASH.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
    }

    /// Remembered unlock for this profile (same soft gate: editable on disk).
    pub fn admin_unlocked(&self) -> bool {
        self.get(ADMIN_KEY).as_deref() == Some("1")
    }

    pub fn set_admin_unlocked(&self, on: bool) -> Result<(), String> {
        if on {
            self.set(ADMIN_KEY, "1")
        } else {
            self.delete(ADMIN_KEY)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(winner: Option<u8>, first: &str) -> GameRecord {
        GameRecord {
            board_id: "standard".into(),
            pgn: "[Event \"t\"]".into(),
            moves_uci: vec![first.into(), "e7e5".into()],
            hashes: vec![111, 222],
            movers: vec![0, 1],
            sans: vec!["e4".into(), "e5".into()],
            winner,
            result: "1-0".into(),
            seats: vec!["Human".into(), "ChessForge Internal".into()],
            settings_json: "{}".into(),
            eco: None,
            opening: None,
            imported: false,
            clocks: None,
        }
    }

    #[test]
    fn records_book_stats_and_prunes() {
        let mut db = Db::memory().unwrap();
        db.set("pruneCap", "2").unwrap();
        db.record_game(&rec(Some(0), "e2e4")).unwrap();
        db.record_game(&rec(None, "e2e4")).unwrap();
        db.record_game(&rec(Some(1), "d2d4")).unwrap();
        let b = db.book_moves("standard", 111);
        let e4 = b.iter().find(|m| m.uci == "e2e4").unwrap();
        assert_eq!((e4.games, e4.wins, e4.draws, e4.losses), (2, 1, 1, 0));
        let s = db.stats();
        assert_eq!(s.stored_games, 2, "pruned to cap");
        assert_eq!(s.total_games, 3, "aggregates survive pruning");
        let human = s.engines.iter().find(|r| r.key == "Human").unwrap();
        assert_eq!((human.games, human.wins, human.draws, human.losses), (3, 1, 1, 1));
    }

    #[test]
    fn global_admin_code_verifies_and_old_keys_go() {
        let db = Db::memory().unwrap();
        assert!(Db::license_verify("MTKZ-73D5-MPHC-KC8Q-AGHX-5QPJ"));
        assert!(Db::license_verify("mtkz73d5mphckc8qaghx5qpj"), "case and dashes do not matter");
        assert!(!Db::license_verify("MTKZ-73D5-MPHC-KC8Q-AGHX-5QPK"));
        assert!(!Db::license_verify(""));
        db.set("license.hash", "old").unwrap();
        db.license_init().unwrap();
        assert!(db.get("license.hash").is_none(), "the per-install key is gone");
        assert!(!db.admin_unlocked());
        db.set_admin_unlocked(true).unwrap();
        assert!(db.admin_unlocked());
        db.set_admin_unlocked(false).unwrap();
        assert!(!db.admin_unlocked());
    }

    #[test]
    fn training_tables_round_trip() {
        use crate::training::{streak, Card};
        let db = Db::memory().unwrap();
        // Spaced repetition: a missed card is due soon, a known one later.
        let mut c = Card::new("puzzle", "3", 1_000);
        c.review(false, 1_000);
        db.srs_put(&c).unwrap();
        let mut o = Card::new("opening", "fen|0", 1_000);
        o.review(true, 1_000);
        db.srs_put(&o).unwrap();
        let (due, total) = db.srs_due(1_000 + 700, 10);
        assert_eq!((due.len(), total), (1, 2));
        assert_eq!(db.srs_get("puzzle", "3").unwrap(), c);
        // Daily plan: two puzzles + one opening + one endgame completes the day.
        for k in ["puzzles", "puzzles", "opening", "endgame"] {
            db.daily_add(500, k).unwrap();
        }
        db.daily_add(499, "puzzles").unwrap();
        assert!(db.daily_add(500, "x; DROP TABLE daily").is_err());
        assert!(db.daily_get(500).complete() && !db.daily_get(499).complete());
        assert_eq!(streak(&db.daily_complete_days(), 501), 1);
        // Repertoire: add, note update, list, delete.
        db.rep_add(0, 42, "e2e4", "e4", "main line").unwrap();
        db.rep_add(0, 42, "e2e4", "e4", "best by test").unwrap();
        db.rep_add(0, 42, "d2d4", "d4", "").unwrap();
        assert_eq!(db.rep_moves(0, 42), vec![("d2d4".into(), "d4".into(), "".into()), ("e2e4".into(), "e4".into(), "best by test".into())]);
        assert!(db.rep_moves(1, 42).is_empty(), "sides are separate");
        db.rep_delete(0, 42, "d2d4").unwrap();
        assert_eq!(db.rep_count(0), 1);
    }

    #[test]
    fn search_filters_openings_and_imported_games_are_not_learned() {
        use std::sync::Arc;
        let rules = Arc::new(crate::core::standard_rules());
        let mut db = Db::memory().unwrap();
        let play = |moves: &[&str]| {
            let mut g = crate::core::game::Game::new(rules.clone());
            for m in moves {
                g.play_uci(m).unwrap();
            }
            g
        };
        let ruy = play(&["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"]);
        db.record_game(&GameRecord::from_game(&ruy, vec!["Alpha".into(), "Beta".into()], "{}".into(), &[])).unwrap();
        let sic = play(&["e2e4", "c7c5"]);
        let mut rec = GameRecord::from_game(&sic, vec!["Kasparov".into(), "Karpov".into()], "{}".into(), &[]);
        rec.imported = true;
        db.record_game(&rec).unwrap();
        let all = db.search_games(&GameFilter::default());
        assert_eq!(all.len(), 2);
        let f = |text: &str| db.search_games(&GameFilter { text: Some(text.into()), ..Default::default() });
        assert_eq!(f("Ruy Lopez").len(), 1);
        assert_eq!(f("C60")[0].seats, "Alpha vs Beta");
        assert_eq!(f("Kasparov")[0].opening, "Sicilian Defense");
        assert_eq!(db.search_games(&GameFilter { board_id: Some("other".into()), ..Default::default() }).len(), 0);
        // Only the played game fed the learning data.
        assert_eq!(db.stats().total_games, 1);
        assert_eq!(db.leaderboard().len(), 2, "Alpha and Beta rated; the imported players not");
        // Backfill fills games stored before openings were recorded.
        db.conn.execute("UPDATE games SET eco=NULL, opening=NULL", []).unwrap();
        assert_eq!(db.backfill_openings(rules.clone(), 10).unwrap(), 2);
        assert_eq!(f("Sicilian").len(), 1);
    }
}

impl GameRecord {
    pub fn from_game(g: &crate::core::game::Game, seats: Vec<String>, settings_json: String, tags: &[(&str, String)]) -> GameRecord {
        use crate::core::game::Outcome;
        let n = g.moves.len();
        let opening = crate::core::eco::opening_of(g);
        GameRecord {
            board_id: g.rules.board.id.clone(),
            pgn: g.pgn(tags),
            moves_uci: g.moves[..n].iter().map(|m| m.uci.clone()).collect(),
            hashes: g.positions[..n].iter().map(|p| p.hash).collect(),
            movers: g.moves[..n].iter().map(|m| m.team).collect(),
            sans: g.moves[..n].iter().map(|m| m.san.clone()).collect(),
            winner: match g.outcome() {
                Outcome::Win { team, .. } => Some(team),
                _ => None,
            },
            result: match g.outcome() {
                Outcome::Win { team, reason } => format!("{} wins ({})", g.rules.teams[team as usize].name, reason),
                Outcome::Draw { reason } => format!("Draw ({})", reason),
                Outcome::Ongoing => "*".into(),
            },
            seats,
            settings_json,
            eco: opening.as_ref().map(|o| o.eco.clone()),
            opening: opening.map(|o| o.name),
            imported: false,
            clocks: None,
        }
    }
}
