//! Engine Lab, part two: matches and SPRT, leagues, SPSA auto-tune, test suites,
//! the search tree explorer, table and time probes, opening books, saved
//! configurations (also as mods) and the history of every measurement.
pub mod jobs;
pub mod play;
pub mod probe;
pub mod suites;

use crate::app::{lock, AppState, Inner};
use crate::book::BookLine;
use crate::books::{self, BookInfo, BookPlan};
use crate::engines::internal::{tune, SearchFeatures};
use play::{Contender, MatchSettings, SpsaSettings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::State;

type Res<T> = Result<T, String>;

const PROFILES_KEY: &str = "labProfiles";

/// A saved Lab configuration: search switches and margins plus an opening plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub features: SearchFeatures,
    #[serde(default)]
    pub book: Option<BookPlan>,
    /// "you" for your own, or the id of the mod it came from.
    #[serde(default)]
    pub source: String,
}

fn standard() -> Arc<crate::core::rules::Rules> {
    Arc::new(crate::core::standard_rules())
}

/// Resolve contenders: their anchors' programs come from your installed engines only.
fn resolve(inner: &Inner, mut cs: Vec<Contender>) -> Res<(Vec<Contender>, Vec<Vec<BookLine>>)> {
    let engines = inner.saved_engines();
    let db = lock(&inner.db);
    let mut lines = vec![];
    for c in cs.iter_mut() {
        c.name = c.name.trim().chars().take(40).collect();
        if c.name.is_empty() {
            return Err("every configuration needs a name".into());
        }
        c.features = c.features.sanitized();
        if let Some(id) = &c.anchor {
            let spec = engines.iter().find(|e| &e.id == id).ok_or("the anchor engine is not installed")?;
            match &spec.backend {
                crate::engines::Backend::Uci { path } => c.anchor_path = Some(path.clone()),
                _ => return Err("the anchor must be an installed UCI engine".into()),
            }
        }
        lines.push(play::book_lines(&db, c)?);
    }
    Ok((cs, lines))
}

#[tauri::command]
pub fn lab_jobs() -> Vec<jobs::JobView> {
    jobs::list()
}

#[tauri::command]
pub fn lab_job_cancel(id: u64) -> bool {
    jobs::cancel(id)
}

#[tauri::command]
pub fn lab_jobs_clear() {
    jobs::clear_finished()
}

/// Start an SPRT match: `a` is the candidate, `b` the reference (or the anchor).
#[tauri::command]
pub fn lab_sprt(app: tauri::AppHandle, state: State<'_, AppState>, a: Contender, b: Contender, settings: MatchSettings) -> Res<u64> {
    let inner = state.0.clone();
    let s = settings.sanitized();
    let (cs, lines) = resolve(&inner, vec![a, b])?;
    let openings = play::match_openings(&lock(&inner.db), &s)?;
    let title = format!("SPRT {} vs {}", cs[0].name, cs[1].name);
    let kind = if cs.iter().any(|c| c.anchor.is_some()) { "anchor" } else { "sprt" };
    jobs::submit(&inner, &app, kind, &title, move |ctx| play::sprt_match(ctx, &standard(), &cs[0], &cs[1], &lines[0], &lines[1], &openings, &s))
}

#[tauri::command]
pub fn lab_league(app: tauri::AppHandle, state: State<'_, AppState>, players: Vec<Contender>, settings: MatchSettings, pairs_each: u32) -> Res<u64> {
    if !(3..=8).contains(&players.len()) {
        return Err("a league needs 3 to 8 configurations".into());
    }
    let inner = state.0.clone();
    let s = settings.sanitized();
    let (cs, lines) = resolve(&inner, players)?;
    let pairs = pairs_each.clamp(1, 200) as usize;
    let openings = play::match_openings(&lock(&inner.db), &MatchSettings { max_games: (pairs * 2) as u32, ..s.clone() })?;
    let title = format!("League of {}", cs.len());
    jobs::submit(&inner, &app, "league", &title, move |ctx| play::league(ctx, &standard(), &cs, &lines, &openings, &s, pairs))
}

#[tauri::command]
pub fn lab_spsa(app: tauri::AppHandle, state: State<'_, AppState>, base: SearchFeatures, settings: MatchSettings, spsa: SpsaSettings) -> Res<u64> {
    let inner = state.0.clone();
    let s = settings.sanitized();
    let base = base.sanitized();
    let openings = play::match_openings(&lock(&inner.db), &MatchSettings { max_games: 400, ..s.clone() })?;
    let title = format!("Auto-tune: {}", spsa.keys.join(", "));
    jobs::submit(&inner, &app, "spsa", &title, move |ctx| play::spsa(ctx, &standard(), &base, &openings, &s, &spsa))
}

/// Run an EPD suite (stored, by id, or pasted text) at up to four thinking times.
#[tauri::command]
pub fn lab_epd_run(app: tauri::AppHandle, state: State<'_, AppState>, suite: Option<String>, epd: Option<String>, features: SearchFeatures, times: Vec<u64>) -> Res<u64> {
    let inner = state.0.clone();
    let (name, text) = match (suite, epd) {
        (Some(id), _) => {
            let s = suites::suites(&lock(&inner.db)).into_iter().find(|s| s.id == id).ok_or("no such suite")?;
            (s.name, s.epd)
        }
        (None, Some(t)) => ("pasted positions".to_string(), t),
        _ => return Err("choose a suite or paste EPD".into()),
    };
    let rules = standard();
    let (positions, _) = suites::parse_epd(&rules, &text);
    if positions.is_empty() {
        return Err("no usable position (each needs bm or am)".into());
    }
    let features = features.sanitized();
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).saturating_sub(1).max(1);
    jobs::submit(&inner, &app, "epd", &format!("Suite: {}", name), move |ctx| suites::run_epd(ctx, &rules, &positions, features, &times, workers))
}

#[tauri::command]
pub fn lab_epd_check(epd: String) -> Value {
    let (p, bad) = suites::parse_epd(&standard(), &epd);
    json!({ "positions": p.len(), "problems": bad })
}

#[tauri::command]
pub fn lab_disagree(app: tauri::AppHandle, state: State<'_, AppState>, a: SearchFeatures, b: SearchFeatures, depth: u32, games: i64, limit: u32) -> Res<u64> {
    let inner = state.0.clone();
    let rules = standard();
    let positions = suites::positions_for_disagreements(&lock(&inner.db), &rules, games);
    if positions.is_empty() {
        return Err("no stored standard games to look at yet".into());
    }
    let (a, b) = (a.sanitized(), b.sanitized());
    jobs::submit(&inner, &app, "disagree", &format!("depth {}, {} positions", depth.clamp(3, 9), positions.len()), move |ctx| suites::disagreements(ctx, positions, &rules, a, b, depth, limit.clamp(1, 200) as usize))
}

#[tauri::command]
pub fn lab_blunders(app: tauri::AppHandle, state: State<'_, AppState>, features: SearchFeatures, games: i64, drop_cp: i32, recheck_ms: u64) -> Res<u64> {
    let inner = state.0.clone();
    let list = lock(&inner.db).standard_games(games.clamp(1, 200));
    if list.is_empty() {
        return Err("no stored standard games to look at yet".into());
    }
    let features = features.sanitized();
    jobs::submit(&inner, &app, "blunders", &format!("{} games, {} cp", list.len(), drop_cp.clamp(80, 2000)), move |ctx| suites::blunders(ctx, list, &standard(), features, drop_cp.clamp(80, 2000), recheck_ms))
}

#[tauri::command]
pub async fn lab_tree(fen: String, depth: u32, features: SearchFeatures) -> Res<probe::TreeView> {
    tauri::async_runtime::spawn_blocking(move || probe::tree(&standard(), &fen, depth, features.sanitized())).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn lab_tt(fen: String, features: SearchFeatures, move_ms: u64) -> Res<probe::TtView> {
    tauri::async_runtime::spawn_blocking(move || probe::tt(&standard(), &fen, features.sanitized(), move_ms)).await.map_err(|e| e.to_string())?
}

/// The benchmark with the time profile switched on.
#[tauri::command]
pub async fn lab_profile_run(features: SearchFeatures, depth: u32) -> Res<crate::lab::BenchRow> {
    let depth = depth.clamp(3, 9);
    tauri::async_runtime::spawn_blocking(move || crate::lab::bench_with(SearchFeatures { threads: 1, ..features.sanitized() }, depth, 6000, true)).await.map_err(|e| e.to_string())
}

/// Evaluation terms of each position (the tuned Texel weights when they are in use).
#[tauri::command]
pub fn lab_eval_split(fens: Vec<String>) -> Res<Vec<probe::EvalSplit>> {
    let rules = standard();
    let params = tune::texel().unwrap_or_default();
    fens.iter().take(4).map(|f| probe::eval_split(&rules, f, params)).collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub title: String,
    pub data: Value,
}

#[tauri::command]
pub fn lab_history(state: State<'_, AppState>, limit: i64) -> Vec<RunView> {
    lock(&state.0.db)
        .lab_runs(limit.clamp(1, 500))
        .into_iter()
        .map(|(id, ts, kind, title, json)| RunView { id, ts, kind, title, data: serde_json::from_str(&json).unwrap_or(Value::Null) })
        .collect()
}

/// Save a measurement made outside the queue (a benchmark, a sweep...).
#[tauri::command]
pub fn lab_history_add(state: State<'_, AppState>, kind: String, title: String, data: Value) -> Res<i64> {
    let text = data.to_string();
    if text.len() > 2_000_000 || kind.len() > 20 || title.len() > 120 {
        return Err("that measurement is too large to keep".into());
    }
    lock(&state.0.db).lab_run_add(&kind, &title, &text)
}

/// The app's database file in its usual place (for the command-line tools, which
/// record their results in the Lab's history). None when the app was never run.
pub fn default_db_path() -> Option<std::path::PathBuf> {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(std::path::PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
    }?;
    let p = base.join("dev.chessforge.app").join("chessforge.db");
    p.exists().then_some(p)
}

/// Add a command-line result to the Lab's history (kind "match" or "pipeline").
pub fn record_cli(kind: &str, title: &str, data: &Value) -> Result<i64, String> {
    let path = default_db_path().ok_or("no app database found (run the app once)")?;
    crate::data::Db::open(&path)?.lab_run_add(kind, title, &data.to_string())
}

/// The mind view's timeline: compact snapshots of searches (and later of the net),
/// each stamped with the app version and the time, newest last.
const MIND_KEY: &str = "mind.timeline";
const MIND_MAX: usize = 150;

#[tauri::command]
pub fn mind_timeline(state: State<'_, AppState>) -> Vec<Value> {
    lock(&state.0.db).get(MIND_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Keep one snapshot (at most 24 KB; the oldest go past 150).
#[tauri::command]
pub fn mind_timeline_add(state: State<'_, AppState>, snap: Value) -> Res<usize> {
    if !snap.is_object() || snap.to_string().len() > 24_000 {
        return Err("that snapshot is too large to keep".into());
    }
    let db = lock(&state.0.db);
    let mut all: Vec<Value> = db.get(MIND_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut snap = snap;
    snap["version"] = Value::from(env!("CARGO_PKG_VERSION"));
    snap["ts"] = Value::from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    all.push(snap);
    let drop = all.len().saturating_sub(MIND_MAX);
    all.drain(..drop);
    db.set(MIND_KEY, &Value::from(all.clone()).to_string())?;
    Ok(all.len())
}

#[tauri::command]
pub fn mind_timeline_clear(state: State<'_, AppState>) -> Res<()> {
    lock(&state.0.db).set(MIND_KEY, "[]")
}

/// What ForgeMAX's built-in net does in a position (None: no net in this build, or
/// not a standard-chess position). Read-only, outside any search.
#[tauri::command]
pub fn mind_net(fen: String) -> Option<crate::engines::forgemax::nnue::NetView> {
    let net = crate::engines::forgemax::nnue::embedded()?;
    let b = crate::engines::forgemax::Board::from_fen(&fen).ok()?;
    Some(net.view(&b, 24))
}

#[tauri::command]
pub fn lab_history_delete(state: State<'_, AppState>, id: i64) -> Res<()> {
    lock(&state.0.db).lab_run_delete(id)
}

/// Save a report or suite the user asked for (.md, .html, .epd or .json only).
#[tauri::command]
pub fn lab_save_text(path: String, text: String) -> Res<()> {
    let lower = path.to_ascii_lowercase();
    if ![".md", ".html", ".epd", ".json"].iter().any(|e| lower.ends_with(e)) {
        return Err("only .md, .html, .epd and .json files can be saved here".into());
    }
    if text.len() > 20 * 1024 * 1024 {
        return Err("the file is too large".into());
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn lab_suites(state: State<'_, AppState>) -> Vec<suites::Suite> {
    suites::suites(&lock(&state.0.db))
}

#[tauri::command]
pub fn lab_suite_save(state: State<'_, AppState>, suite: suites::Suite) -> Res<suites::Suite> {
    suites::save_suite(&lock(&state.0.db), suite)
}

#[tauri::command]
pub fn lab_suite_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    suites::delete_suite(&lock(&state.0.db), &id)
}

/// Turn found disagreements into a stored suite (the referee's moves are the answers).
#[tauri::command]
pub fn lab_suite_from_found(state: State<'_, AppState>, name: String, found: Vec<Value>) -> Res<suites::Suite> {
    let epd = suites::disagreements_epd(&found);
    suites::save_suite(&lock(&state.0.db), suites::Suite { id: String::new(), name, epd })
}

// ---------- Opening books ----------

#[tauri::command]
pub fn books_list(state: State<'_, AppState>) -> Vec<BookInfo> {
    books::list(&lock(&state.0.db))
}

#[tauri::command]
pub fn books_lines(state: State<'_, AppState>, id: String) -> Res<Vec<BookLine>> {
    books::lines(&lock(&state.0.db), &id).ok_or_else(|| "no such book".into())
}

#[tauri::command]
pub fn books_create(state: State<'_, AppState>, name: String, copy_of: Option<String>) -> Res<BookInfo> {
    books::create(&lock(&state.0.db), &name, copy_of.as_deref())
}

#[tauri::command]
pub fn books_rename(state: State<'_, AppState>, id: String, name: String) -> Res<()> {
    books::rename(&lock(&state.0.db), &id, &name)
}

#[tauri::command]
pub fn books_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    books::delete(&lock(&state.0.db), &id)
}

#[tauri::command]
pub fn books_put_lines(state: State<'_, AppState>, id: String, lines: Vec<BookLine>) -> Res<usize> {
    books::put_lines(&lock(&state.0.db), &id, lines)
}

/// Add the games of a PGN text to a book (one line per game, cut at `max_plies`).
#[tauri::command]
pub fn books_import_pgn(state: State<'_, AppState>, id: String, pgn: String, max_plies: u32) -> Res<Value> {
    if pgn.len() > 10 * 1024 * 1024 {
        return Err("the PGN is too large (10 MB at most)".into());
    }
    let (new, bad) = books::lines_from_pgn(&pgn, max_plies.clamp(1, 60) as usize);
    let db = lock(&state.0.db);
    let mut lines = books::lines(&db, &id).ok_or("no such book")?;
    let added = new.len();
    lines.extend(new);
    let total = books::put_lines(&db, &id, lines)?;
    Ok(json!({ "added": added, "skipped": bad, "total": total }))
}

#[tauri::command]
pub fn books_active(state: State<'_, AppState>) -> BookPlan {
    books::active(&lock(&state.0.db))
}

#[tauri::command]
pub fn books_set_active(state: State<'_, AppState>, plan: BookPlan) -> Res<BookPlan> {
    books::set_active(&lock(&state.0.db), plan)
}

// ---------- Saved configurations ----------

fn own_profiles(db: &crate::data::Db) -> Vec<LabProfile> {
    db.get(PROFILES_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Your saved configurations, then those that came with mods.
#[tauri::command]
pub fn lab_profiles(state: State<'_, AppState>) -> Vec<LabProfile> {
    let mut out = own_profiles(&lock(&state.0.db));
    out.extend(lock(&state.0.catalog).lab_profiles.iter().cloned());
    out
}

#[tauri::command]
pub fn lab_profile_save(state: State<'_, AppState>, mut profile: LabProfile) -> Res<LabProfile> {
    let db = lock(&state.0.db);
    profile.name = profile.name.trim().chars().take(40).collect();
    profile.description = profile.description.chars().take(300).collect();
    if profile.name.is_empty() {
        return Err("a configuration needs a name".into());
    }
    profile.features = profile.features.sanitized();
    if let Some(plan) = profile.book.take() {
        profile.book = Some(books::sanitize(&db, plan)?);
    }
    profile.source = "you".into();
    let mut all = own_profiles(&db);
    match all.iter_mut().find(|p| p.id == profile.id && !profile.id.is_empty()) {
        Some(slot) => *slot = profile.clone(),
        None => {
            if all.len() >= 60 {
                return Err("at most 60 saved configurations".into());
            }
            profile.id = format!("p{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
            all.push(profile.clone());
        }
    }
    db.set(PROFILES_KEY, &serde_json::to_string(&all).map_err(|e| e.to_string())?)?;
    Ok(profile)
}

#[tauri::command]
pub fn lab_profile_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    let db = lock(&state.0.db);
    let mut all = own_profiles(&db);
    all.retain(|p| p.id != id);
    db.set(PROFILES_KEY, &serde_json::to_string(&all).map_err(|e| e.to_string())?)
}

/// Write a saved configuration as a mod in your mods folder (shareable from the
/// Mods hub as a .zip); returns the folder.
#[tauri::command]
pub fn lab_profile_mod(state: State<'_, AppState>, id: String) -> Res<String> {
    let inner = state.0.clone();
    let p = own_profiles(&lock(&inner.db)).into_iter().find(|p| p.id == id).ok_or("no such configuration")?;
    let dir = write_profile_mod(&inner.paths.user_mods, &p)?;
    *lock(&inner.catalog) = crate::mods::Catalog::load(&inner.paths.mod_dirs);
    Ok(dir.display().to_string())
}

pub fn write_profile_mod(user_mods: &std::path::Path, p: &LabProfile) -> Res<std::path::PathBuf> {
    let slug: String = p.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    let slug = if slug.is_empty() { "profile".to_string() } else { slug.chars().take(40).collect() };
    let id = format!("lab-{}", slug);
    let dir = user_mods.join(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let manifest = json!({ "id": id, "name": format!("Engine configuration: {}", p.name), "version": "1.0.0", "author": "", "description": p.description, "labProfiles": ["profile.json"] });
    let file = LabProfile { id: slug, source: String::new(), ..p.clone() };
    std::fs::write(dir.join("mod.json"), serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("profile.json"), serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_mod_loads_back_with_its_switches() {
        let dir = std::env::temp_dir().join(format!("cf-labmod-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut f = SearchFeatures { singular: false, ..SearchFeatures::default() };
        f.margins.set("rfp", 120);
        let p = LabProfile { id: "p1".into(), name: "Gambit hunter!".into(), description: "Plays gambits".into(), features: f, book: Some(BookPlan { book: books::NAMED_ID.into(), pick: books::Pick::Gambits, line: None, max_plies: 12 }), source: "you".into() };
        let out = write_profile_mod(&dir, &p).unwrap();
        assert!(out.ends_with("lab-gambit-hunter"));
        let cat = crate::mods::Catalog::load(&[dir.clone()]);
        assert_eq!(cat.lab_profiles.len(), 1, "{:?}", cat.mods);
        let back = &cat.lab_profiles[0];
        assert_eq!((back.features.singular, back.features.margins.rfp, back.source.as_str()), (false, 120, "lab-gambit-hunter"));
        assert_eq!(back.book.as_ref().unwrap().pick, books::Pick::Gambits);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
