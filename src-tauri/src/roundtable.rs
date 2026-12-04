//! Engine roundtable: several engine "voices" analyse the same position and talk.
//!
//! Every line is GENERATED FROM ENGINE SIGNALS + PERSONALITY PHRASE BANKS:
//! the best move (SAN), its evaluation, the reply the engine expects, and how
//! one voice rates another voice's move, slotted into templated phrases. It is
//! deterministic and local; it is NOT a language model. An optional local LLM
//! may rephrase lines (see `llm.rs`), off by default.
//!
//! Personalities (name, avatar, style, phrase banks per language) come from mods,
//! so a mod can add its own voices.
use crate::core::game::Game;
use crate::core::notation::san;
use crate::engines::styles::Style;
use crate::engines::{Decision, EngineHost, EngineSpec, SearchInput};
use crate::engines::internal::MATE;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Placeholders a phrase may use.
pub const VARS: [&str; 6] = ["san", "eval", "other", "otherSan", "otherEval", "reply"];
/// Phrase kinds and the ones every personality must provide in English.
pub const KINDS: [&str; 10] = ["open", "agree", "disagree", "retort", "mate", "winning", "losing", "move", "expected", "surprised"];
const REQUIRED: [&str; 3] = ["open", "agree", "disagree"];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonaFile {
    pub id: String,
    /// Display name per language ("en" required).
    pub name: HashMap<String, String>,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub elo: Option<u32>,
    /// Avatar SVG file inside the mod folder.
    pub avatar: String,
    /// language -> kind -> templates
    pub phrases: HashMap<String, HashMap<String, Vec<String>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Persona {
    pub id: String,
    pub name: HashMap<String, String>,
    pub style: Style,
    pub elo: Option<u32>,
    /// Sanitized SVG markup.
    pub avatar: String,
    pub source: String,
    #[serde(skip)]
    pub phrases: HashMap<String, HashMap<String, Vec<String>>>,
}

impl Persona {
    pub fn name_in(&self, lang: &str) -> String {
        self.name.get(lang).or_else(|| self.name.get("en")).cloned().unwrap_or_else(|| self.id.clone())
    }
}

fn placeholders(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find('{') {
        let Some(j) = rest[i..].find('}') else { break };
        out.push(&rest[i + 1..i + j]);
        rest = &rest[i + j + 1..];
    }
    out
}

/// Check a personality file from a mod.
pub fn validate(p: &PersonaFile) -> Result<(), String> {
    if !p.name.contains_key("en") {
        return Err(format!("personality '{}': a name in \"en\" is required", p.id));
    }
    let en = p.phrases.get("en").ok_or_else(|| format!("personality '{}': phrases in \"en\" are required", p.id))?;
    for k in REQUIRED {
        if en.get(k).is_none_or(|v| v.is_empty()) {
            return Err(format!("personality '{}': needs at least one \"{}\" phrase in \"en\"", p.id, k));
        }
    }
    let mut total = 0;
    for (lang, bank) in &p.phrases {
        for (kind, list) in bank {
            if !KINDS.contains(&kind.as_str()) {
                return Err(format!("personality '{}': unknown phrase kind \"{}\" ({})", p.id, kind, lang));
            }
            for t in list {
                total += 1;
                if t.chars().count() > 240 {
                    return Err(format!("personality '{}': a phrase is longer than 240 characters", p.id));
                }
                if let Some(bad) = placeholders(t).into_iter().find(|v| !VARS.contains(v)) {
                    return Err(format!("personality '{}': unknown placeholder {{{}}} in \"{}\"", p.id, bad, t));
                }
            }
        }
    }
    if total > 600 {
        return Err(format!("personality '{}': too many phrases (max 600)", p.id));
    }
    Ok(())
}

/// One line in the roundtable feed.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub persona: String,
    pub name: String,
    pub kind: &'static str,
    pub text: String,
    /// The move the line is about (for an arrow), and its evaluation (speaker's view, cp).
    pub uci: Option<String>,
    pub san: Option<String>,
    pub eval: Option<i32>,
    /// True when a local language model rephrased the templated line.
    pub llm: bool,
}

pub fn fmt_eval(cp: i32) -> String {
    if cp.abs() >= MATE - 1000 {
        let n = ((MATE - cp.abs()) as f32 / 2.0).ceil().max(1.0) as i32;
        return format!("{}M{}", if cp > 0 { "" } else { "-" }, n);
    }
    format!("{:+.2}", cp as f32 / 100.0)
}

fn seed(parts: &[&str]) -> u64 {
    // FNV-1a: stable across runs, so the same position gives the same lines.
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for b in p.bytes().chain([0u8]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

/// Fill a phrase of `kind` from the persona's bank (language, then English),
/// using only templates whose placeholders are all available.
pub fn say(p: &Persona, lang: &str, kind: &'static str, vars: &HashMap<&str, String>, salt: &str) -> Option<String> {
    let pick = |bank: &HashMap<String, Vec<String>>| -> Option<String> {
        let ok: Vec<&String> = bank.get(kind)?.iter().filter(|t| placeholders(t).iter().all(|v| vars.contains_key(v))).collect();
        if ok.is_empty() {
            return None;
        }
        let t = ok[(seed(&[&p.id, kind, salt]) % ok.len() as u64) as usize];
        let mut s = t.clone();
        for (k, v) in vars {
            s = s.replace(&format!("{{{}}}", k), v);
        }
        Some(s)
    };
    p.phrases.get(lang).and_then(&pick).or_else(|| p.phrases.get("en").and_then(&pick))
}

fn line(p: &Persona, lang: &str, kind: &'static str, vars: HashMap<&str, String>, salt: &str, uci: Option<String>, eval: Option<i32>) -> Option<Line> {
    let text = say(p, lang, kind, &vars, salt)?;
    Some(Line { persona: p.id.clone(), name: p.name_in(lang), kind, text, uci, san: vars.get("san").cloned(), eval, llm: false })
}

/// The engine settings a persona analyses with (full strength, its style).
pub fn spec_for(p: &Persona, move_time_ms: u64) -> EngineSpec {
    let mut s = crate::app::default_engine();
    s.id = format!("persona:{}", p.id);
    s.name = p.id.clone();
    s.style = p.style;
    s.move_time_ms = move_time_ms;
    s
}

/// SAN of `uci` in the input position, and of `reply` after it.
fn sans(input: &SearchInput, uci: &str, reply: Option<&String>) -> (Option<String>, Option<String>) {
    let mut g = Game::from_position(input.rules.clone(), input.pos);
    let legal = g.legal();
    let r = &input.rules;
    let Some(&mv) = legal.iter().find(|&&m| r.uci(m) == uci) else { return (None, None) };
    let first = san(r, &input.pos, mv, &legal);
    let second = reply.and_then(|rep| {
        g.play(mv).ok()?;
        let after = *g.current();
        let legal2 = g.legal();
        legal2.iter().find(|&&m| r.uci(m) == *rep).map(|&m| san(r, &after, m, &legal2))
    });
    (Some(first), second)
}

struct Opinion {
    persona: usize,
    uci: String,
    san: String,
    score: i32,
    mate: bool,
    ranked: HashMap<String, i32>,
}

/// The council: each voice analyses the position and posts its best move; later
/// voices agree or disagree with the previous speaker; then a short argument
/// where the majority answers each dissenter with its own evaluation of their move.
/// `post` gets every line as soon as it exists (for a live feed).
pub fn council(voices: &[Persona], input: &SearchInput, lang: &str, ms: u64, stop: Arc<AtomicBool>, post: &mut dyn FnMut(&Line)) -> Result<Vec<Line>, String> {
    let mut host = EngineHost::default();
    let mut ops: Vec<Opinion> = Vec::new();
    let mut out = Vec::new();
    let salt = format!("{:x}", input.pos.hash);
    let mut emit = |l: Option<Line>, out: &mut Vec<Line>| {
        if let Some(l) = l {
            post(&l);
            out.push(l);
        }
    };
    for (i, p) in voices.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let d: Decision = host.think_in_style(&spec_for(p, ms), input, Some(stop.clone()))?;
        let (Some(s), reply) = sans(input, &d.uci, d.pv.get(1)) else { continue };
        let op = Opinion { persona: i, uci: d.uci.clone(), san: s.clone(), score: d.best_score, mate: d.mate, ranked: d.ranked.iter().map(|m| (m.uci.clone(), m.score)).collect() };
        let mut vars = HashMap::from([("san", s), ("eval", fmt_eval(op.score))]);
        if let Some(r) = reply {
            vars.insert("reply", r);
        }
        let kind = match ops.last() {
            _ if op.mate && op.score > 0 => "mate",
            None => "open",
            Some(prev) => {
                vars.insert("other", voices[prev.persona].name_in(lang));
                vars.insert("otherSan", prev.san.clone());
                if prev.uci == op.uci { "agree" } else { "disagree" }
            }
        };
        emit(line(p, lang, kind, vars, &salt, Some(op.uci.clone()), Some(op.score)), &mut out);
        ops.push(op);
    }
    // The argument: the majority's first voice answers up to two dissenters,
    // quoting its own evaluation of the dissenter's move.
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for o in &ops {
        match counts.iter_mut().find(|(u, _)| *u == o.uci) {
            Some(c) => c.1 += 1,
            None => counts.push((&o.uci, 1)),
        }
    }
    if let Some(&(major, n)) = counts.iter().max_by_key(|(_, n)| *n) {
        if n >= 1 && counts.len() > 1 {
            let lead = ops.iter().find(|o| o.uci == major).expect("majority exists");
            for diss in ops.iter().filter(|o| o.uci != major).take(2) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let Some(&their) = lead.ranked.get(&diss.uci) else { continue };
                let vars = HashMap::from([
                    ("san", lead.san.clone()),
                    ("eval", fmt_eval(lead.score)),
                    ("other", voices[diss.persona].name_in(lang)),
                    ("otherSan", diss.san.clone()),
                    ("otherEval", fmt_eval(their)),
                ]);
                emit(line(&voices[lead.persona], lang, "retort", vars, &format!("{}{}", salt, diss.uci), Some(diss.uci.clone()), Some(their)), &mut out);
            }
        }
    }
    // A mood line when someone sees a decisive advantage either way.
    if let Some(o) = ops.iter().find(|o| !o.mate && o.score.abs() >= 300) {
        let kind = if o.score > 0 { "winning" } else { "losing" };
        let vars = HashMap::from([("san", o.san.clone()), ("eval", fmt_eval(o.score))]);
        emit(line(&voices[o.persona], lang, kind, vars, &salt, Some(o.uci.clone()), Some(o.score)), &mut out);
    }
    Ok(out)
}

/// The voice for an engine seat: the first persona with that style, else the
/// default-style one, else the first.
pub fn persona_for(personas: &[Persona], style: Style) -> Option<&Persona> {
    personas.iter().find(|p| p.style == style).or_else(|| personas.iter().find(|p| p.style == Style::Default)).or_else(|| personas.first())
}

/// Live banter state for one game (engine vs engine, or a tournament game).
#[derive(Default)]
pub struct Banter {
    /// Each team's last principal variation (its move, then the reply it expects).
    last_pv: HashMap<u8, Vec<String>>,
    last_score: HashMap<u8, i32>,
    said: Vec<(u8, &'static str)>,
    last_line_ply: usize,
    /// Alternates between the mover speaking and the opponent reacting.
    flip: bool,
}

/// At most ONE line after `mover` played `d` (the game already contains the move):
/// a mood change (mate found, winning, losing — each said once), or, on a notable
/// move at least a few plies after the last line, either the mover's comment or
/// the opponent's reaction (did it predict this move?), taking turns.
pub fn banter(b: &mut Banter, personas: &[Persona], g: &Game, mover: u8, mover_style: Style, opponent: Option<(u8, Style)>, d: &Decision, lang: &str) -> Vec<Line> {
    let mp = persona_for(personas, mover_style);
    let op = opponent.and_then(|(t, st)| persona_for(personas, st).map(|p| (t, p)));
    banter_as(b, g, mover, mp, op, d, lang)
}

/// The same with explicit voices (a rival bot speaks as its own personality).
pub fn banter_as(b: &mut Banter, g: &Game, mover: u8, mover_p: Option<&Persona>, opponent: Option<(u8, &Persona)>, d: &Decision, lang: &str) -> Vec<Line> {
    let ply = g.moves.len();
    if ply <= 1 || b.last_line_ply > ply {
        *b = Banter::default(); // a new game
    }
    let Some(last) = g.moves.last() else { return vec![] };
    let san = last.san.clone();
    let swing = b.last_score.get(&mover).map_or(0, |s| (d.score - s).abs());
    let sharp = san.contains('x') || san.contains('+') || san.contains('#');
    let gap = ply.saturating_sub(b.last_line_ply);
    let spaced = gap >= 4 || (sharp && gap >= 2);
    let notable = sharp || swing >= 70 || gap >= 6;
    let salt = format!("{}{}", ply, last.uci);
    let predicted = opponent.and_then(|(o, _)| b.last_pv.get(&o)).and_then(|pv| pv.get(1)).map(|u| *u == last.uci);
    let opponent: Option<(u8, &Persona)> = opponent;
    b.last_pv.insert(mover, d.pv.clone());
    b.last_score.insert(mover, d.score);

    let mood = if d.mate && d.score > 0 {
        Some("mate")
    } else if d.score >= 300 && !b.said.contains(&(mover, "winning")) {
        Some("winning")
    } else if d.score <= -300 && !b.said.contains(&(mover, "losing")) {
        Some("losing")
    } else {
        None
    };
    let mover_line = |kind: &'static str| -> Option<Line> {
        let p = mover_p?;
        let mut vars = HashMap::from([("san", san.clone()), ("eval", fmt_eval(d.score))]);
        if let Some(r) = d.pv.get(1).and_then(|next| reply_san(g, next)) {
            vars.insert("reply", r);
        }
        line(p, lang, kind, vars, &salt, Some(last.uci.clone()), Some(d.score))
    };
    let out = if let Some(k) = mood {
        if k != "mate" {
            b.said.push((mover, k));
        }
        mover_line(k)
    } else if spaced && notable {
        let react = match (opponent, predicted) {
            (Some((_, p)), Some(hit)) if !b.flip => {
                let mp = mover_p.map(|p| p.name_in(lang)).unwrap_or_default();
                line(p, lang, if hit { "expected" } else { "surprised" }, HashMap::from([("san", san.clone()), ("other", mp)]), &salt, Some(last.uci.clone()), None)
            }
            _ => None,
        };
        b.flip = !b.flip;
        react.or_else(|| mover_line("move"))
    } else {
        None
    };
    if out.is_some() {
        b.last_line_ply = ply;
    }
    out.into_iter().collect()
}

fn reply_san(g: &Game, uci: &str) -> Option<String> {
    let legal = g.legal();
    let r = &g.rules;
    legal.iter().find(|&&m| r.uci(m) == uci).map(|&m| san(r, g.current(), m, &legal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::Catalog;

    fn personas() -> Vec<Persona> {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let c = Catalog::load(&[dir]);
        assert!(c.mods.iter().all(|m| m.errors.is_empty()), "{:?}", c.mods.iter().flat_map(|m| m.errors.clone()).collect::<Vec<_>>());
        c.personalities
    }

    fn input_of(moves: &[&str]) -> SearchInput {
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules.clone());
        for m in moves {
            g.play_uci(m).unwrap();
        }
        SearchInput { rules, pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: moves.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn bundled_personalities_load_and_validate() {
        let ps = personas();
        assert!(ps.len() >= 5, "{}", ps.len());
        for p in &ps {
            assert!(p.avatar.contains("<svg"), "{} avatar", p.id);
            for lang in ["en", "es"] {
                for k in KINDS {
                    assert!(p.phrases[lang].get(k).is_some_and(|v| !v.is_empty()), "{} {} {}", p.id, lang, k);
                }
            }
        }
    }

    #[test]
    fn validation_rejects_bad_phrase_banks() {
        let base = || PersonaFile {
            id: "x".into(),
            name: HashMap::from([("en".into(), "X".into())]),
            style: Style::Default,
            elo: None,
            avatar: "a.svg".into(),
            phrases: HashMap::from([("en".into(), HashMap::from([("open".into(), vec!["{san}".into()]), ("agree".into(), vec!["ok".into()]), ("disagree".into(), vec!["no".into()])]))]),
        };
        assert!(validate(&base()).is_ok());
        let mut p = base();
        p.phrases.get_mut("en").unwrap().insert("open".into(), vec!["{password}".into()]);
        assert!(validate(&p).unwrap_err().contains("unknown placeholder"));
        let mut p = base();
        p.phrases.get_mut("en").unwrap().remove("agree");
        assert!(validate(&p).is_err());
        let mut p = base();
        p.phrases.get_mut("en").unwrap().insert("shout".into(), vec!["!".into()]);
        assert!(validate(&p).is_err());
    }

    /// Three voices on a position: each line cites a real legal move and its
    /// eval; agree/disagree match the moves actually chosen.
    #[test]
    fn council_lines_cite_real_moves_and_react_correctly() {
        let ps = personas();
        let voices: Vec<Persona> = ps.iter().take(3).cloned().collect();
        let input = input_of(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"]);
        let mut live = Vec::new();
        let lines = council(&voices, &input, "es", 250, Arc::new(AtomicBool::new(false)), &mut |l| live.push(l.clone())).unwrap();
        assert_eq!(live, lines, "every line is posted as it is made");
        assert!(lines.len() >= 3);
        let legal: Vec<String> = input.rules.legal_moves(&input.pos).iter().map(|&m| input.rules.uci(m)).collect();
        let firsts: Vec<&Line> = lines.iter().take(3).collect();
        for (i, l) in firsts.iter().enumerate() {
            let uci = l.uci.clone().unwrap();
            assert!(legal.contains(&uci), "{}", uci);
            assert!(l.text.contains(l.san.as_ref().unwrap()), "line cites its move: {}", l.text);
            if i > 0 {
                let same = firsts[i - 1].uci == l.uci;
                assert_eq!(l.kind, if same { "agree" } else { "disagree" }, "{:?}", l);
            } else {
                assert_eq!(l.kind, "open");
            }
            assert!(!l.text.contains('{'), "all placeholders filled: {}", l.text);
        }
        for r in lines.iter().filter(|l| l.kind == "retort") {
            assert!(legal.contains(r.uci.as_ref().unwrap()));
        }
        // Spanish names and phrases were used.
        assert!(lines.iter().any(|l| l.name != voices.iter().find(|p| p.id == l.persona).unwrap().name["en"]) || voices.iter().all(|p| p.name.get("es") == p.name.get("en")));
    }

    /// Voices really analyse in their own style: their evaluations differ.
    #[test]
    fn voices_keep_their_style_when_analysing() {
        let ps = personas();
        let (agg, pos) = (persona_for(&ps, Style::Aggressive).unwrap(), persona_for(&ps, Style::Positional).unwrap());
        let mut host = EngineHost::default();
        let mut differ = 0;
        for moves in [&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6"][..], &["d2d4", "d7d5", "c2c4", "e7e6"][..], &["e2e4", "c7c5", "g1f3", "d7d6", "d2d4"][..]] {
            let input = input_of(moves);
            let a = host.think_in_style(&spec_for(agg, 200), &input, None).unwrap();
            let p = host.think_in_style(&spec_for(pos, 200), &input, None).unwrap();
            if (a.uci.clone(), a.best_score) != (p.uci.clone(), p.best_score) {
                differ += 1;
            }
        }
        assert!(differ >= 1, "styles produced identical analyses");
    }

    fn dec(uci: &str, score: i32, pv: &[&str]) -> Decision {
        Decision {
            uci: uci.into(), score, best_score: score, mate: false, ranked: vec![], pv: pv.iter().map(|s| s.to_string()).collect(),
            depth: 1, nodes: 1, millis: 1, resign: false, engine: "t".into(), note: String::new(), stats: None,
        }
    }

    /// Two real engines play: banter speaks at most one line per move and
    /// stays well under one line every two plies, but does speak.
    #[test]
    fn banter_is_readable_during_an_engine_game() {
        let ps = personas();
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules.clone());
        let mut host = EngineHost::default();
        let mut b = Banter::default();
        let styles = [Style::Aggressive, Style::Positional];
        let mut total = 0;
        while g.moves.len() < 40 && g.outcome() == crate::core::game::Outcome::Ongoing {
            let side = g.current().side as usize;
            let mut spec = spec_for(&ps[0], 40);
            spec.style = styles[side];
            let input = SearchInput { rules: rules.clone(), pos: *g.current(), history: g.history_hashes(), start_fen: None, moves: g.moves.iter().map(|m| m.uci.clone()).collect() };
            let d = host.think(&spec, &input, false, None).unwrap();
            g.play_uci(&d.uci).unwrap();
            let lines = banter(&mut b, &ps, &g, side as u8, styles[side], Some(((1 - side) as u8, styles[1 - side])), &d, "es");
            assert!(lines.len() <= 1);
            for l in &lines {
                assert!(!l.text.contains('{'), "{}", l.text);
            }
            total += lines.len();
        }
        let plies = g.moves.len();
        assert!(total >= 1 && total * 2 <= plies, "{} lines in {} plies", total, plies);
    }

    #[test]
    fn banter_reacts_to_predictions_and_says_moods_once() {
        let ps = personas();
        let rules = Arc::new(crate::core::standard_rules());
        let mut g = Game::new(rules);
        let mut b = Banter::default();
        let (w, k) = (Style::Aggressive, Style::Positional);
        g.play_uci("d2d4").unwrap();
        assert!(banter(&mut b, &ps, &g, 0, w, Some((1, k)), &dec("d2d4", 20, &["d2d4", "e7e5"]), "en").is_empty());
        g.play_uci("e7e5").unwrap();
        assert!(banter(&mut b, &ps, &g, 1, k, Some((0, w)), &dec("e7e5", -20, &["e7e5", "d4e5"]), "en").is_empty(), "quiet and too soon");
        // dxe5 is a capture Black predicted: Black's voice reacts.
        g.play_uci("d4e5").unwrap();
        let l = banter(&mut b, &ps, &g, 0, w, Some((1, k)), &dec("d4e5", 60, &["d4e5", "b8c6"]), "en");
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].kind, l[0].persona.as_str()), ("expected", persona_for(&ps, k).unwrap().id.as_str()), "{:?}", l);
        assert!(l[0].text.contains("dxe5"));
        // A decisive score is announced once, not on every move.
        g.play_uci("b8c6").unwrap();
        banter(&mut b, &ps, &g, 1, k, Some((0, w)), &dec("b8c6", -400, &["b8c6"]), "en");
        g.play_uci("g1f3").unwrap();
        let l = banter(&mut b, &ps, &g, 0, w, Some((1, k)), &dec("g1f3", 400, &["g1f3"]), "en");
        assert_eq!(l.first().map(|x| x.kind), Some("winning"));
        g.play_uci("d8e7").unwrap();
        banter(&mut b, &ps, &g, 1, k, Some((0, w)), &dec("d8e7", -400, &["d8e7"]), "en");
        g.play_uci("c1f4").unwrap();
        let l = banter(&mut b, &ps, &g, 0, w, Some((1, k)), &dec("c1f4", 420, &["c1f4"]), "en");
        assert!(l.iter().all(|x| x.kind != "winning"), "{:?}", l);
    }
}
