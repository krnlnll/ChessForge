//! Engine Lab test positions: EPD suites the user loads (solved rate against
//! thinking time), suites made from your own games where two configurations
//! disagree, and a hunt for the moves in your games where the evaluation fell.
use super::jobs::Ctx;
use crate::core::notation::{from_fen, san, to_fen};
use crate::core::rules::{Position, Rules};
use crate::engines::internal::{InternalEngine, Limits, SearchFeatures};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const SUITES_KEY: &str = "labSuites";
pub const MAX_SUITE_POSITIONS: usize = 1000;

/// One EPD record: the position and the moves that solve it (bm) or must be avoided (am).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EpdPos {
    pub fen: String,
    pub id: String,
    pub bm: Vec<String>,
    pub am: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suite {
    pub id: String,
    pub name: String,
    pub epd: String,
}

/// Parse EPD text (one position per line: 4 FEN fields, then `op args;` pairs).
/// Lines without bm/am, or with an illegal position, are reported by line number.
pub fn parse_epd(rules: &Arc<Rules>, text: &str) -> (Vec<EpdPos>, Vec<String>) {
    let mut out = vec![];
    let mut bad = vec![];
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.splitn(5, ' ').collect();
        if fields.len() < 5 {
            bad.push(format!("line {}: not an EPD record", n + 1));
            continue;
        }
        let fen = format!("{} {} {} {} 0 1", fields[0], fields[1], fields[2], fields[3]);
        let Ok(pos) = from_fen(rules, &fen) else {
            bad.push(format!("line {}: illegal position", n + 1));
            continue;
        };
        let (mut bm, mut am, mut id) = (vec![], vec![], format!("#{}", n + 1));
        for op in fields[4].split(';') {
            let op = op.trim();
            let (name, args) = op.split_once(' ').unwrap_or((op, ""));
            let args = args.trim().trim_matches('"');
            match name {
                "bm" => bm = args.split_whitespace().map(|m| canon(rules, &pos, m)).collect(),
                "am" => am = args.split_whitespace().map(|m| canon(rules, &pos, m)).collect(),
                "id" => id = args.chars().take(60).collect(),
                _ => {}
            }
        }
        if bm.is_empty() && am.is_empty() {
            bad.push(format!("line {}: no bm or am", n + 1));
            continue;
        }
        if out.len() >= MAX_SUITE_POSITIONS {
            bad.push(format!("only the first {} positions are used", MAX_SUITE_POSITIONS));
            break;
        }
        out.push(EpdPos { fen, id, bm, am });
    }
    (out, bad)
}

/// A move written in SAN (with or without check marks) or UCI, as this app's SAN.
fn canon(rules: &Rules, pos: &Position, m: &str) -> String {
    let legal = rules.legal_moves(pos);
    let plain = |s: &str| s.trim_end_matches(['+', '#', '!', '?']).to_string();
    for &mv in &legal {
        let s = san(rules, pos, mv, &legal);
        if plain(&s) == plain(m) || rules.uci(mv) == m {
            return plain(&s);
        }
    }
    plain(m)
}

pub fn suites(db: &crate::data::Db) -> Vec<Suite> {
    db.get(SUITES_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_suite(db: &crate::data::Db, mut s: Suite) -> Result<Suite, String> {
    let rules = Arc::new(crate::core::standard_rules());
    let name = s.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("a suite needs a name of 1 to 60 characters".into());
    }
    let (pos, _) = parse_epd(&rules, &s.epd);
    if pos.is_empty() {
        return Err("the suite has no usable position (each needs bm or am)".into());
    }
    s.name = name;
    let mut all = suites(db);
    if s.id.is_empty() {
        if all.len() >= 30 {
            return Err("at most 30 suites".into());
        }
        s.id = format!("s{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
        all.push(s.clone());
    } else {
        let slot = all.iter_mut().find(|x| x.id == s.id).ok_or("no such suite")?;
        *slot = s.clone();
    }
    db.set(SUITES_KEY, &serde_json::to_string(&all).map_err(|e| e.to_string())?)?;
    Ok(s)
}

pub fn delete_suite(db: &crate::data::Db, id: &str) -> Result<(), String> {
    let mut all = suites(db);
    all.retain(|s| s.id != id);
    db.set(SUITES_KEY, &serde_json::to_string(&all).map_err(|e| e.to_string())?)
}

/// Solve every position at each thinking time; a position counts as solved when the
/// chosen move is a bm move (or, with only am, not an am move).
pub fn run_epd(ctx: &Ctx, rules: &Arc<Rules>, positions: &[EpdPos], features: SearchFeatures, times: &[u64], workers: usize) -> Result<serde_json::Value, String> {
    let times: Vec<u64> = times.iter().map(|t| (*t).clamp(20, 20_000)).take(4).collect();
    if times.is_empty() || positions.is_empty() {
        return Err("choose at least one time and one position".into());
    }
    let total = positions.len() * times.len();
    let done = AtomicUsize::new(0);
    // [time index][position] -> (move, solved)
    let results: Mutex<Vec<Vec<Option<(String, bool)>>>> = Mutex::new(vec![vec![None; positions.len()]; times.len()]);
    let next = AtomicUsize::new(0);
    let report = |r: &[Vec<Option<(String, bool)>>]| {
        let per_time: Vec<_> = times.iter().zip(r).map(|(t, row)| json!({ "ms": t, "solved": row.iter().filter(|x| matches!(x, Some((_, true)))).count(), "tried": row.iter().filter(|x| x.is_some()).count() })).collect();
        let rows: Vec<_> = positions.iter().enumerate().map(|(i, p)| json!({ "id": p.id, "fen": p.fen, "bm": p.bm, "am": p.am, "found": r.iter().map(|row| row[i].clone()).collect::<Vec<_>>() })).collect();
        json!({ "total": positions.len(), "times": per_time, "positions": rows })
    };
    std::thread::scope(|sc| {
        for _ in 0..workers.clamp(1, 16) {
            sc.spawn(|| {
                let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..features });
                loop {
                    if ctx.cancelled() {
                        return;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= total {
                        return;
                    }
                    let (ti, pi) = (k / positions.len(), k % positions.len());
                    let p = &positions[pi];
                    let Ok(pos) = from_fen(rules, &p.fen) else { continue };
                    e.clear();
                    let res = e.search(&pos, &[pos.hash], Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: times[ti] }, false, Some(ctx.stop_flag()));
                    let Some(best) = res.moves.first() else { continue };
                    let mv = canon(rules, &pos, &rules.uci(best.mv));
                    let ok = if p.bm.is_empty() { !p.am.contains(&mv) } else { p.bm.contains(&mv) && !p.am.contains(&mv) };
                    let mut r = results.lock().unwrap_or_else(|e| e.into_inner());
                    r[ti][pi] = Some((mv, ok));
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if d % 4 == 0 || d == total {
                        ctx.progress(d as f32 / total as f32, report(&r));
                    }
                }
            });
        }
    });
    let r = results.into_inner().unwrap_or_else(|e| e.into_inner());
    Ok(report(&r))
}

/// Positions from your stored standard games: from move 8, every fourth ply.
fn game_positions(db: &crate::data::Db, rules: &Arc<Rules>, games: i64) -> Vec<(String, Position, String)> {
    let mut out = vec![];
    for (pgn, _) in db.standard_games(games) {
        let Some(g) = crate::core::pgn::parse_pgn(&pgn).into_iter().next() else { continue };
        let label = format!("{} - {}", tag(&g, "White"), tag(&g, "Black"));
        let Ok(game) = crate::core::pgn::replay(rules.clone(), &g) else { continue };
        for (i, p) in game.positions.iter().enumerate().skip(16).step_by(4).take(20) {
            if rules.legal_moves(p).len() > 1 {
                out.push((label.clone(), *p, format!("{}", i / 2 + 1)));
            }
        }
    }
    out
}

fn tag(g: &crate::core::pgn::PgnGame, k: &str) -> String {
    g.tags.iter().find(|(t, _)| t == k).map(|(_, v)| v.clone()).unwrap_or_else(|| "?".into())
}

/// Positions where configurations A and B choose different moves at `depth`; a deeper
/// search with the default switches (the referee) says which move it prefers.
pub fn disagreements(ctx: &Ctx, db_positions: Vec<(String, Position, String)>, rules: &Arc<Rules>, a: SearchFeatures, b: SearchFeatures, depth: u32, limit: usize) -> Result<serde_json::Value, String> {
    let depth = depth.clamp(3, 9);
    let mut ea = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..a });
    let mut eb = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..b });
    let mut referee = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..SearchFeatures::default() });
    let lim = |d: u32| Limits { max_depth: d, max_nodes: u64::MAX, move_time_ms: 20_000 };
    let mut found = vec![];
    let n = db_positions.len();
    for (i, (label, pos, mv)) in db_positions.iter().enumerate() {
        if ctx.cancelled() || found.len() >= limit {
            break;
        }
        let ra = ea.search(pos, &[pos.hash], lim(depth), false, Some(ctx.stop_flag()));
        let rb = eb.search(pos, &[pos.hash], lim(depth), false, Some(ctx.stop_flag()));
        let (Some(x), Some(y)) = (ra.moves.first(), rb.moves.first()) else { continue };
        if x.mv != y.mv {
            let rr = referee.search(pos, &[pos.hash], lim(depth + 2), false, Some(ctx.stop_flag()));
            let legal = rules.legal_moves(pos);
            let s = |m| san(rules, pos, m, &legal);
            let refm = rr.moves.first().map(|m| s(m.mv)).unwrap_or_default();
            found.push(json!({ "game": label, "move": mv, "fen": to_fen(rules, pos).unwrap_or_default(), "a": s(x.mv), "aScore": x.score, "b": s(y.mv), "bScore": y.score, "referee": refm, "refereeScore": rr.moves.first().map(|m| m.score) }));
        }
        ctx.progress((i + 1) as f32 / n.max(1) as f32, json!({ "found": found, "checked": i + 1, "of": n, "depth": depth }));
    }
    Ok(json!({ "found": found, "checked": n, "of": n, "depth": depth }))
}

/// EPD text from found disagreements: the referee's move is the solution.
pub fn disagreements_epd(found: &[serde_json::Value]) -> String {
    found
        .iter()
        .filter_map(|f| {
            let fen = f["fen"].as_str()?;
            let four: Vec<&str> = fen.split(' ').take(4).collect();
            let bm = f["referee"].as_str().filter(|s| !s.is_empty())?;
            Some(format!("{} bm {}; id \"{} move {}\";", four.join(" "), bm, f["game"].as_str().unwrap_or("").replace('"', "'"), f["move"].as_str().unwrap_or("")))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Moves in your games after which the evaluation fell by `drop_cp` or more for the
/// side that moved; each is searched again with `features` for a better move.
pub fn blunders(ctx: &Ctx, list: Vec<(String, String)>, rules: &Arc<Rules>, features: SearchFeatures, drop_cp: i32, recheck_ms: u64) -> Result<serde_json::Value, String> {
    let mut quick = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..SearchFeatures::default() });
    let mut deep = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..features });
    let mut found = vec![];
    let n = list.len();
    for (gi, (pgn, _)) in list.iter().enumerate() {
        if ctx.cancelled() {
            break;
        }
        let Some(g) = crate::core::pgn::parse_pgn(pgn).into_iter().next() else { continue };
        let Ok(game) = crate::core::pgn::replay(rules.clone(), &g) else { continue };
        let label = format!("{} - {}", tag(&g, "White"), tag(&g, "Black"));
        // White-relative quick evaluation of every position (depth 5).
        let evals: Vec<i32> = game
            .positions
            .iter()
            .map(|p| {
                let r = quick.search(p, &[p.hash], Limits { max_depth: 5, max_nodes: u64::MAX, move_time_ms: 2000 }, false, Some(ctx.stop_flag()));
                let s = r.moves.first().map(|m| m.score).unwrap_or(0).clamp(-3000, 3000);
                if p.side == 0 { s } else { -s }
            })
            .collect();
        for (i, m) in game.moves.iter().enumerate() {
            if i + 1 >= evals.len() || ctx.cancelled() {
                break;
            }
            let sign = if m.team == 0 { 1 } else { -1 };
            let (before, after) = (evals[i] * sign, evals[i + 1] * sign);
            if before - after >= drop_cp && before > -600 {
                let p = &game.positions[i];
                let r = deep.search(p, &[p.hash], Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: recheck_ms.clamp(100, 10_000) }, false, Some(ctx.stop_flag()));
                let legal = rules.legal_moves(p);
                let better = r.moves.first().map(|b| san(rules, p, b.mv, &legal)).unwrap_or_default();
                found.push(json!({ "game": label, "ply": i + 1, "fen": to_fen(rules, p).unwrap_or_default(), "played": m.san, "before": before, "after": after, "better": better, "betterScore": r.moves.first().map(|b| b.score) }));
            }
        }
        ctx.progress((gi + 1) as f32 / n.max(1) as f32, json!({ "found": found, "games": gi + 1, "of": n, "drop": drop_cp }));
    }
    Ok(json!({ "found": found, "games": n, "of": n, "drop": drop_cp }))
}

pub fn positions_for_disagreements(db: &crate::data::Db, rules: &Arc<Rules>, games: i64) -> Vec<(String, Position, String)> {
    game_positions(db, rules, games.clamp(1, 200))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epd_parses_and_a_mate_in_one_is_solved() {
        let rules = Arc::new(crate::core::standard_rules());
        let text = "6k1/5ppp/8/8/8/8/8/R5K1 w - - bm Ra8#; id \"back rank\";\nnonsense\n8/8/8/8/8/8/8/8 w - - bm e4;\n6k1/5ppp/8/8/8/8/8/R5K1 w - - am Ra2; id \"avoid\";";
        let (p, bad) = parse_epd(&rules, text);
        assert_eq!(p.len(), 2, "{:?}", bad);
        assert_eq!(bad.len(), 2);
        assert_eq!((p[0].id.as_str(), p[0].bm.clone()), ("back rank", vec!["Ra8".to_string()]));
        let v = run_epd(&super::super::jobs::detached(), &rules, &p, SearchFeatures::default(), &[200], 2).unwrap();
        assert_eq!(v["times"][0]["solved"], 2);
        let epd = disagreements_epd(&[json!({ "fen": "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", "referee": "Ra8", "game": "A - B", "move": "30" })]);
        assert_eq!(parse_epd(&rules, &epd).0[0].bm, vec!["Ra8".to_string()]);
        let db = crate::data::Db::memory().unwrap();
        assert!(save_suite(&db, Suite { id: String::new(), name: "x".into(), epd: "nothing".into() }).is_err());
        let s = save_suite(&db, Suite { id: String::new(), name: "Mine".into(), epd: text.into() }).unwrap();
        assert_eq!(suites(&db).len(), 1);
        delete_suite(&db, &s.id).unwrap();
        assert!(suites(&db).is_empty());
    }
}
