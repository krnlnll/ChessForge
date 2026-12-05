//! Opening books for the Engine Lab and for engines with "use book": the built-in
//! "Named lines" book (951 lines copied from the bundled CC0 opening data, with
//! the content creator or player each line is credited to), the editable main-lines
//! book (`book.rs`), and books the user creates. A book plan (which book, which
//! lines, how many plies) is part of a Lab configuration, so the same search
//! switches can be tried with different openings. Everything is stored locally.
use crate::book::{self, BookLine};
use crate::core::rules::{Position, Rules};
use crate::engines::styles::Rng;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

const NAMED: &str = include_str!("named_book.tsv");
const USER_KEY: &str = "openingBooks";
const ACTIVE_KEY: &str = "activeBookPlan";
pub const NAMED_ID: &str = "named";
pub const MAIN_ID: &str = "main";
pub const MAX_USER_BOOKS: usize = 40;
pub const MAX_USER_LINES: usize = 5000;
/// A line is sound when the engine sees at most this much for either side at its end.
pub const SOUND_CP: i32 = 50;

/// A user book (the two built-in books are not stored here).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: String,
    pub name: String,
    pub lines: Vec<BookLine>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookInfo {
    pub id: String,
    pub name: String,
    pub lines: usize,
    pub builtin: bool,
    pub editable: bool,
    /// Lines with a credited creator or player.
    pub credited: usize,
}

/// Which lines a configuration plays from a book.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Pick {
    /// Any line that continues from the position.
    #[default]
    Any,
    /// Only lines whose name says gambit.
    Gambits,
    /// Only lines credited to a content creator or a player.
    Credited,
    /// Only lines popularised by content creators.
    Creators,
    /// One line by name (its first moves are forced, then the search plays).
    Line,
    /// Only lines the engine judged level at the end (within half a pawn).
    Sound,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct BookPlan {
    pub book: String,
    pub pick: Pick,
    /// The line's name when `pick` is `Line`.
    pub line: Option<String>,
    /// Leave the book after this many plies of the game.
    pub max_plies: u32,
}

impl Default for BookPlan {
    fn default() -> Self {
        BookPlan { book: MAIN_ID.into(), pick: Pick::Any, line: None, max_plies: 30 }
    }
}

/// The built-in "Named lines" book.
pub fn named() -> &'static [BookLine] {
    static N: OnceLock<Vec<BookLine>> = OnceLock::new();
    N.get_or_init(|| {
        NAMED
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .filter_map(|l| {
                let mut p = l.split('\t');
                let (eco, name, moves) = (p.next()?, p.next()?, p.next()?);
                let by = p.next().filter(|s| !s.is_empty()).map(str::to_string);
                let role = p.next().filter(|s| !s.is_empty()).map(str::to_string);
                let eval = p.next().and_then(|s| s.trim().parse().ok());
                Some(BookLine { eco: eco.into(), name: name.into(), moves: moves.into(), by, role, eval })
            })
            .collect()
    })
}

fn user_books(db: &crate::data::Db) -> Vec<Book> {
    db.get(USER_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn put_user_books(db: &crate::data::Db, books: &[Book]) -> Result<(), String> {
    db.set(USER_KEY, &serde_json::to_string(books).map_err(|e| e.to_string())?)
}

fn credited(l: &BookLine) -> bool {
    l.by.is_some()
}

pub fn list(db: &crate::data::Db) -> Vec<BookInfo> {
    let info = |id: &str, name: &str, lines: &[BookLine], builtin: bool, editable: bool| BookInfo { id: id.into(), name: name.into(), lines: lines.len(), builtin, editable, credited: lines.iter().filter(|l| credited(l)).count() };
    let mut out = vec![info(NAMED_ID, "Named lines", named(), true, false), info(MAIN_ID, "Main lines", &book::load(db), true, true)];
    out.extend(user_books(db).iter().map(|b| info(&b.id, &b.name, &b.lines, false, true)));
    out
}

/// A book's lines (None for an unknown id).
pub fn lines(db: &crate::data::Db, id: &str) -> Option<Vec<BookLine>> {
    match id {
        NAMED_ID => Some(named().to_vec()),
        MAIN_ID => Some(book::load(db)),
        _ => user_books(db).into_iter().find(|b| b.id == id).map(|b| b.lines),
    }
}

fn check_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 60 {
        return Err("a book needs a name of 1 to 60 characters".into());
    }
    Ok(n.to_string())
}

/// A new user book, empty or a copy of another book's lines.
pub fn create(db: &crate::data::Db, name: &str, copy_of: Option<&str>) -> Result<BookInfo, String> {
    let name = check_name(name)?;
    let mut books = user_books(db);
    if books.len() >= MAX_USER_BOOKS {
        return Err(format!("at most {} books of your own", MAX_USER_BOOKS));
    }
    let lines = match copy_of {
        Some(id) => lines(db, id).ok_or("no such book to copy")?,
        None => vec![],
    };
    let id = format!("u{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    books.push(Book { id: id.clone(), name: name.clone(), lines });
    put_user_books(db, &books)?;
    list(db).into_iter().find(|b| b.id == id).ok_or_else(|| "book not saved".into())
}

pub fn rename(db: &crate::data::Db, id: &str, name: &str) -> Result<(), String> {
    let name = check_name(name)?;
    let mut books = user_books(db);
    let b = books.iter_mut().find(|b| b.id == id).ok_or("only your own books can be renamed")?;
    b.name = name;
    put_user_books(db, &books)
}

pub fn delete(db: &crate::data::Db, id: &str) -> Result<(), String> {
    let mut books = user_books(db);
    let n = books.len();
    books.retain(|b| b.id != id);
    if books.len() == n {
        return Err("only your own books can be deleted".into());
    }
    put_user_books(db, &books)?;
    // A plan that used it falls back to the main lines.
    if active(db).book == id {
        set_active(db, BookPlan::default())?;
    }
    Ok(())
}

/// Replace a book's lines (every line is checked: legal from the start, named).
pub fn put_lines(db: &crate::data::Db, id: &str, lines: Vec<BookLine>) -> Result<usize, String> {
    match id {
        NAMED_ID => Err("the Named lines book is built in: copy it to a book of your own to edit it".into()),
        MAIN_ID => book::save(db, lines).map(|l| l.len()),
        _ => {
            if lines.len() > MAX_USER_LINES {
                return Err(format!("at most {} lines in a book", MAX_USER_LINES));
            }
            let rules = Arc::new(crate::core::standard_rules());
            for l in &lines {
                book::check_line(&rules, l)?;
            }
            let mut books = user_books(db);
            let b = books.iter_mut().find(|b| b.id == id).ok_or("no such book")?;
            b.lines = lines;
            let n = b.lines.len();
            put_user_books(db, &books)?;
            Ok(n)
        }
    }
}

/// Lines from PGN text: one per game, named from its Opening or Event header, or
/// from the opening name of its last position. Illegal games are skipped and counted.
pub fn lines_from_pgn(text: &str, max_plies: usize) -> (Vec<BookLine>, usize) {
    let rules = Arc::new(crate::core::standard_rules());
    let mut out = vec![];
    let mut bad = 0;
    for g in crate::core::pgn::parse_pgn(text) {
        let Ok(game) = crate::core::pgn::replay(rules.clone(), &g) else {
            bad += 1;
            continue;
        };
        if game.moves.is_empty() {
            bad += 1;
            continue;
        }
        let n = game.moves.len().min(max_plies.max(1));
        let sans: Vec<String> = game.moves.iter().take(n).map(|m| m.san.clone()).collect();
        let moves = sans.iter().enumerate().map(|(i, s)| if i % 2 == 0 { format!("{}. {}", i / 2 + 1, s) } else { s.clone() }).collect::<Vec<_>>().join(" ");
        let header = |k: &str| g.tags.iter().find(|(h, _)| h == k).map(|(_, v)| v.clone()).filter(|v| !v.is_empty() && v != "?");
        let eco_name = crate::core::eco::opening_of(&game);
        let name = header("Opening").or_else(|| header("Event")).or_else(|| eco_name.as_ref().map(|o| o.name.clone())).unwrap_or_else(|| format!("Line {}", out.len() + 1));
        let eco = header("ECO").or_else(|| eco_name.map(|o| o.eco)).unwrap_or_default();
        out.push(BookLine { eco: eco.chars().take(8).collect(), name: name.chars().take(120).collect(), moves, by: None, role: None, eval: None });
    }
    (out, bad)
}

/// The book plan engines with "use book" follow in normal games.
pub fn active(db: &crate::data::Db) -> BookPlan {
    db.get(ACTIVE_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn set_active(db: &crate::data::Db, plan: BookPlan) -> Result<BookPlan, String> {
    let plan = sanitize(db, plan)?;
    db.set(ACTIVE_KEY, &serde_json::to_string(&plan).map_err(|e| e.to_string())?)?;
    Ok(plan)
}

/// Check a plan: its book exists, a named line exists, plies within 1..=60.
pub fn sanitize(db: &crate::data::Db, mut plan: BookPlan) -> Result<BookPlan, String> {
    let ls = lines(db, &plan.book).ok_or("no such book")?;
    plan.max_plies = plan.max_plies.clamp(1, 60);
    if plan.pick == Pick::Line {
        let name = plan.line.clone().unwrap_or_default();
        if !ls.iter().any(|l| l.name == name) {
            return Err(format!("the book has no line named {}", name));
        }
    } else {
        plan.line = None;
    }
    Ok(plan)
}

/// Lines of a plan that a move may come from.
pub fn eligible<'a>(lines: &'a [BookLine], plan: &BookPlan) -> Vec<(usize, &'a BookLine)> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| match plan.pick {
            Pick::Any => true,
            Pick::Gambits => l.name.to_lowercase().contains("gambit"),
            Pick::Credited => credited(l),
            Pick::Creators => l.role.as_deref() == Some("creator"),
            Pick::Line => plan.line.as_deref() == Some(l.name.as_str()),
            // Creator lines are tricks for fun (Bongcloud, Stafford…); a shallow search can rate them level.
            Pick::Sound => l.eval.is_some_and(|e| e.abs() <= SOUND_CP) && l.role.as_deref() != Some("creator"),
        })
        .collect()
}

/// A book move for `pos` under `plan` (ply = moves played so far in the game):
/// the uci move and the line it comes from, one continuing line at random.
pub fn pick(lines: &[BookLine], plan: &BookPlan, rules: &Arc<Rules>, pos: &Position, ply: usize, rng: &mut Rng) -> Option<(String, BookLine)> {
    if !rules.standard || ply >= plan.max_plies as usize {
        return None;
    }
    let pool: Vec<BookLine> = eligible(lines, plan).into_iter().map(|(_, l)| l.clone()).collect();
    let cont = book::continuations(&pool, rules, pos);
    if cont.is_empty() {
        return None;
    }
    let (uci, i) = cont[rng.below(cont.len())].clone();
    Some((uci, pool[i].clone()))
}

/// Starting moves (uci) for fair test games: `n` different lines from the plan's
/// book (cut at the plan's plies), in a fixed order for a given seed.
pub fn openings(lines: &[BookLine], plan: &BookPlan, n: usize, seed: u64) -> Vec<(String, Vec<String>)> {
    let rules = Arc::new(crate::core::standard_rules());
    let mut pool: Vec<(String, Vec<String>)> = eligible(lines, plan)
        .into_iter()
        .filter_map(|(_, l)| book::replay(&rules, l).ok().map(|g| (l.name.clone(), g.moves.iter().take(plan.max_plies as usize).map(|m| m.uci.clone()).collect::<Vec<_>>())))
        .filter(|(_, m)| !m.is_empty())
        .collect();
    pool.dedup_by(|a, b| a.1 == b.1);
    let mut rng = Rng::new(seed);
    // Fisher-Yates with the seeded generator, so a run can be repeated.
    for i in (1..pool.len()).rev() {
        let j = rng.below(i + 1);
        pool.swap(i, j);
    }
    pool.into_iter().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_named_book_has_951_legal_verbatim_lines_with_credits() {
        let eco = include_str!("core/eco.tsv");
        let lines = named();
        assert_eq!(lines.len(), 951);
        let rules = Arc::new(crate::core::standard_rules());
        for l in lines {
            assert!(eco.lines().any(|r| r == format!("{}\t{}\t{}", l.eco, l.name, l.moves)), "not verbatim: {}", l.name);
            book::replay(&rules, l).unwrap_or_else(|e| panic!("{}: {}", l.name, e));
            assert_eq!(l.by.is_some(), l.role.is_some(), "{}", l.name);
            assert!(l.eval.is_some(), "{} has no evaluation", l.name);
        }
        let alien = lines.iter().find(|l| l.name == "Caro-Kann Defense: Alien Gambit").expect("the Alien Gambit is in the book");
        assert_eq!((alien.by.as_deref(), alien.role.as_deref()), (Some("Witty Alien"), Some("creator")));
        assert!(alien.moves.ends_with("5. Ng5 h6 6. Nxf7"));
        let creators = eligible(lines, &BookPlan { pick: Pick::Creators, ..BookPlan::default() });
        assert!(creators.len() >= 5 && creators.iter().all(|(_, l)| l.role.as_deref() == Some("creator")));
        let sound = eligible(lines, &BookPlan { pick: Pick::Sound, ..BookPlan::default() });
        assert!(sound.len() >= 300 && sound.iter().all(|(_, l)| l.eval.unwrap().abs() <= SOUND_CP), "{} sound lines", sound.len());
        assert!(!sound.iter().any(|(_, l)| l.name.contains("Bongcloud")), "a joke opening is not sound");
    }

    /// Rebuilds `named_book.tsv`: the first 500 rows as they are, then up to 500 main
    /// lines (no gambits) of the big opening families, each copied verbatim from
    /// `core/eco.tsv`, credited when the line carries a player's name, and every row
    /// evaluated by the engine at depth 10 on one thread (reproducible).
    /// `cargo test --release --lib build_named_book -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn build_named_book() {
        use crate::engines::internal::{InternalEngine, Limits, SearchFeatures, MATE};
        const FAMILIES: [(&str, usize); 40] = [
            ("Sicilian Defense", 60), ("Ruy Lopez", 40), ("French Defense", 30), ("Queen's Gambit Declined", 30), ("Italian Game", 22),
            ("English Opening", 30), ("King's Indian Defense", 25), ("Caro-Kann Defense", 20), ("Nimzo-Indian Defense", 20), ("Semi-Slav Defense", 15),
            ("Slav Defense", 15), ("Queen's Gambit Accepted", 10), ("Grünfeld Defense", 15), ("Queen's Indian Defense", 12), ("Catalan Opening", 12),
            ("Scotch Game", 10), ("Petrov's Defense", 10), ("Four Knights Game", 8), ("Dutch Defense", 12), ("Benoni Defense", 10),
            ("Alekhine Defense", 8), ("Scandinavian Defense", 8), ("Pirc Defense", 8), ("Modern Defense", 6), ("Philidor Defense", 6),
            ("Réti Opening", 10), ("Vienna Game", 5), ("Tarrasch Defense", 8), ("Bogo-Indian Defense", 8), ("King's Indian Attack", 6),
            ("Trompowsky Attack", 5), ("Queen's Pawn Game", 10), ("Zukertort Opening", 6), ("Bishop's Opening", 4), ("Neo-Grünfeld Defense", 5),
            ("Old Indian Defense", 4), ("Nimzo-Larsen Attack", 5), ("Bird Opening", 4), ("Indian Defense", 6), ("Ponziani Opening", 3),
        ];
        // Players a line is named after (the name has to appear as a whole word).
        const PEOPLE: [(&str, &str); 44] = [
            ("Najdorf", "Miguel Najdorf"), ("Sveshnikov", "Evgeny Sveshnikov"), ("Taimanov", "Mark Taimanov"), ("Kan", "Ilya Kan"), ("Alekhine", "Alexander Alekhine"),
            ("Grünfeld", "Ernst Grünfeld"), ("Nimzo-Indian", "Aron Nimzowitsch"), ("Nimzowitsch", "Aron Nimzowitsch"), ("Petrov's", "Alexander Petrov"), ("Philidor", "François-André Philidor"),
            ("Pirc", "Vasja Pirc"), ("Larsen", "Bent Larsen"), ("Bird", "Henry Bird"), ("Réti", "Richard Réti"), ("Tarrasch", "Siegbert Tarrasch"),
            ("Rubinstein", "Akiba Rubinstein"), ("Botvinnik", "Mikhail Botvinnik"), ("Smyslov", "Vasily Smyslov"), ("Tal", "Mikhail Tal"), ("Petrosian", "Tigran Petrosian"),
            ("Karpov", "Anatoly Karpov"), ("Kasparov", "Garry Kasparov"), ("Spassky", "Boris Spassky"), ("Fischer", "Bobby Fischer"), ("Steinitz", "Wilhelm Steinitz"),
            ("Morphy", "Paul Morphy"), ("Marshall", "Frank Marshall"), ("Capablanca", "José Raúl Capablanca"), ("Lasker", "Emanuel Lasker"), ("Chigorin", "Mikhail Chigorin"),
            ("Keres", "Paul Keres"), ("Bronstein", "David Bronstein"), ("Geller", "Efim Geller"), ("Polugaevsky", "Lev Polugaevsky"), ("Sämisch", "Friedrich Sämisch"),
            ("Torre", "Carlos Torre"), ("Trompowsky", "Octávio Trompowsky"), ("Colle", "Edgard Colle"), ("Benko", "Pal Benko"), ("Zukertort", "Johannes Zukertort"),
            ("Anderssen", "Adolf Anderssen"), ("Breyer", "Gyula Breyer"), ("Zaitsev", "Igor Zaitsev"), ("Averbakh", "Yuri Averbakh"),
        ];
        let credit = |name: &str| -> Option<&'static str> {
            let words: Vec<&str> = name.split(|c: char| c == ' ' || c == ',' || c == ':' || c == '(' || c == ')').collect();
            PEOPLE.iter().find(|(w, _)| words.contains(w)).map(|(_, p)| *p)
        };
        let rules = Arc::new(crate::core::standard_rules());
        let mut rows: Vec<BookLine> = named().iter().take(500).cloned().collect();
        let mut have: std::collections::HashSet<String> = rows.iter().map(|l| l.name.clone()).collect();
        let eco: Vec<(String, String, String)> = include_str!("core/eco.tsv")
            .lines()
            .skip(1)
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some((p.next()?.to_string(), p.next()?.to_string(), p.next()?.to_string()))
            })
            .collect();
        for (fam, quota) in FAMILIES {
            let mut taken = 0;
            for (code, name, moves) in &eco {
                if taken >= quota || rows.len() >= 1000 {
                    break;
                }
                let in_family = name == fam || name.starts_with(&format!("{fam}:"));
                let plies = moves.split(' ').filter(|w| !w.ends_with('.')).count();
                if !in_family || name.contains("Gambit") || have.contains(name) || !(4..=20).contains(&plies) {
                    continue;
                }
                let by = credit(name);
                rows.push(BookLine { eco: code.clone(), name: name.clone(), moves: moves.clone(), by: by.map(str::to_string), role: by.map(|_| "named".to_string()), eval: None });
                have.insert(name.clone());
                taken += 1;
            }
        }
        // Evaluate every row on all cores, one search thread each.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let evals: Vec<std::sync::Mutex<Option<i32>>> = rows.iter().map(|_| std::sync::Mutex::new(None)).collect();
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= rows.len() {
                        return;
                    }
                    let g = book::replay(&rules, &rows[i]).unwrap_or_else(|e| panic!("{}: {}", rows[i].name, e));
                    let pos = *g.current();
                    let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, hash_mb: 32, ..SearchFeatures::default() });
                    let res = e.search(&pos, &g.history_hashes(), Limits { max_depth: 10, max_nodes: u64::MAX, move_time_ms: 120_000 }, false, None);
                    let s = res.moves.first().map_or(0, |m| m.score);
                    let s = if s.abs() >= MATE - 200 { s.signum() * 2000 } else { s };
                    *evals[i].lock().unwrap() = Some(if pos.side == 0 { s } else { -s });
                });
            }
        });
        let mut out = format!(
            "# The \"Named lines\" opening book: {} rows copied verbatim from the bundled lichess\n\
             # chess-openings data (CC0-1.0, src/core/eco.tsv), each with a credit where one is known.\n\
             # Columns: ECO, name, moves, person, role, eval. Roles: creator = popularised online by a content\n\
             # creator; played = made famous at the top level by the player(s); named = the opening carries\n\
             # the player's name; empty = no credit. Eval = the ChessForge engine's score after the line,\n\
             # centipawns for White (depth 10, one thread); Max plays only lines within +-50.\n",
            rows.len()
        );
        for (l, e) in rows.iter().zip(&evals) {
            let e = e.lock().unwrap().unwrap_or(0);
            out.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\n", l.eco, l.name, l.moves, l.by.clone().unwrap_or_default(), l.role.clone().unwrap_or_default(), e));
        }
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/named_book.tsv"), out).unwrap();
        println!("{} rows, {} sound", rows.len(), evals.iter().filter(|e| e.lock().unwrap().is_some_and(|v| v.abs() <= SOUND_CP)).count());
    }

    #[test]
    fn plans_pick_only_their_lines_and_books_are_kept() {
        let rules = Arc::new(crate::core::standard_rules());
        let start = *crate::core::game::Game::new(rules.clone()).current();
        let plan = BookPlan { book: NAMED_ID.into(), pick: Pick::Line, line: Some("Caro-Kann Defense: Alien Gambit".into()), max_plies: 40 };
        let mut rng = Rng::new(7);
        let (uci, line) = pick(named(), &plan, &rules, &start, 0, &mut rng).unwrap();
        assert_eq!((uci.as_str(), line.name.as_str()), ("e2e4", "Caro-Kann Defense: Alien Gambit"));
        assert!(pick(named(), &BookPlan { max_plies: 0, ..plan.clone() }, &rules, &start, 0, &mut rng).is_none());
        let o = openings(named(), &BookPlan { book: NAMED_ID.into(), pick: Pick::Gambits, line: None, max_plies: 6 }, 10, 3);
        assert_eq!(o.len(), 10);
        assert!(o.iter().all(|(n, m)| n.to_lowercase().contains("gambit") && m.len() <= 6));
        assert_eq!(o, openings(named(), &BookPlan { book: NAMED_ID.into(), pick: Pick::Gambits, line: None, max_plies: 6 }, 10, 3), "same seed, same openings");

        let db = crate::data::Db::memory().unwrap();
        let b = create(&db, "Mis gambitos", Some(NAMED_ID)).unwrap();
        assert_eq!((b.lines, b.builtin), (951, false));
        let (from_pgn, bad) = lines_from_pgn("[Opening \"Mine\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 *\n\n1. e4 e5 2. Ke3 *", 10);
        assert_eq!((from_pgn.len(), bad, from_pgn[0].name.as_str(), from_pgn[0].moves.as_str()), (1, 1, "Mine", "1. e4 e5 2. Nf3 Nc6 3. Bc4"));
        assert_eq!(put_lines(&db, &b.id, from_pgn).unwrap(), 1);
        assert!(put_lines(&db, NAMED_ID, vec![]).is_err());
        let plan = set_active(&db, BookPlan { book: b.id.clone(), pick: Pick::Line, line: Some("Mine".into()), max_plies: 99 }).unwrap();
        assert_eq!(plan.max_plies, 60);
        assert!(set_active(&db, BookPlan { book: b.id.clone(), pick: Pick::Line, line: Some("Nope".into()), max_plies: 9 }).is_err());
        rename(&db, &b.id, "Otro").unwrap();
        delete(&db, &b.id).unwrap();
        assert_eq!(active(&db).book, MAIN_ID, "deleting the active book falls back to the main lines");
        assert!(rename(&db, NAMED_ID, "x").is_err() && delete(&db, MAIN_ID).is_err());
    }
}
