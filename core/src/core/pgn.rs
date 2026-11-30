//! PGN reading: tags + movetext, replayed through the rules by matching each
//! SAN token against the SAN of the legal moves (so any board/piece set that
//! can produce SAN can also read it back).
use super::game::Game;
use super::notation::{from_fen, san};
use super::rules::Rules;
use std::sync::Arc;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PgnGame {
    pub tags: Vec<(String, String)>,
    pub sans: Vec<String>,
    pub result: String,
    /// Annotations by ply (0 = before the first move): comments, symbols, drawings.
    pub notes: crate::core::annot::Notes,
}

impl PgnGame {
    pub fn tag(&self, k: &str) -> Option<&str> {
        self.tags.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

const RESULTS: [&str; 4] = ["1-0", "0-1", "1/2-1/2", "*"];

/// Split a PGN file into games (comments, variations and NAGs are skipped).
pub fn parse_pgn(text: &str) -> Vec<PgnGame> {
    let mut games = Vec::new();
    let mut cur = PgnGame::default();
    let mut in_moves = false;
    let mut chars = text.chars().peekable();
    let mut token = String::new();
    let mut depth = 0; // variation depth
    let flush = |tok: &mut String, cur: &mut PgnGame, depth: i32| {
        if tok.is_empty() {
            return;
        }
        let t = std::mem::take(tok);
        if depth > 0 {
            return;
        }
        if let Some(n) = t.strip_prefix('$') {
            if let Some(sym) = n.parse::<u8>().ok().and_then(crate::core::annot::nag_symbol) {
                cur.notes.entry(cur.sans.len()).or_default().nag = Some(sym.to_string());
            }
            return;
        }
        if RESULTS.contains(&t.as_str()) {
            cur.result = t;
            return;
        }
        // Strip move numbers like "12." or "12..." (also glued: "12.e4"), not "0-0".
        let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
        let t = if digits > 0 && t[digits..].starts_with('.') { t[digits..].trim_start_matches('.') } else { t.as_str() };
        if t.is_empty() {
            return;
        }
        // A symbol glued to the move ("e4!?") is an annotation too.
        let body = t.trim_end_matches(['!', '?']);
        let sym = &t[body.len()..];
        cur.sans.push(t.to_string());
        if crate::core::annot::nag_number(sym).is_some() {
            cur.notes.entry(cur.sans.len()).or_default().nag = Some(sym.to_string());
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '[' if depth == 0 && token.is_empty() => {
                if in_moves {
                    games.push(std::mem::take(&mut cur));
                    in_moves = false;
                }
                let mut line = String::new();
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                    line.push(d);
                }
                let line = line.trim();
                if let Some((k, v)) = line.split_once(char::is_whitespace) {
                    cur.tags.push((k.to_string(), v.trim().trim_matches('"').replace("\\\"", "\"")));
                }
            }
            '{' => {
                flush(&mut token, &mut cur, depth);
                let mut body = String::new();
                for d in chars.by_ref() {
                    if d == '}' {
                        break;
                    }
                    body.push(d);
                }
                if depth == 0 && (in_moves || !cur.tags.is_empty()) {
                    cur.notes.entry(cur.sans.len()).or_default().read_comment(&body);
                }
            }
            ';' => {
                flush(&mut token, &mut cur, depth);
                for d in chars.by_ref() {
                    if d == '\n' {
                        break;
                    }
                }
            }
            '(' => {
                flush(&mut token, &mut cur, depth);
                depth += 1;
            }
            ')' => {
                flush(&mut token, &mut cur, depth);
                depth -= 1;
            }
            c if c.is_whitespace() => {
                let was = !token.is_empty();
                flush(&mut token, &mut cur, depth);
                if was && depth == 0 {
                    in_moves = true;
                }
                if !cur.result.is_empty() && depth == 0 {
                    games.push(std::mem::take(&mut cur));
                    in_moves = false;
                }
            }
            c => token.push(c),
        }
    }
    flush(&mut token, &mut cur, depth);
    if !cur.sans.is_empty() || !cur.tags.is_empty() {
        games.push(cur);
    }
    games
}

fn norm(s: &str) -> String {
    s.replace("0-0-0", "O-O-O")
        .replace("0-0", "O-O")
        .trim_end_matches(['+', '#', '!', '?'])
        .replace("e.p.", "")
        .replace('=', "")
}

/// Replay a PGN game on `rules` (from its FEN tag when present).
pub fn replay(rules: Arc<Rules>, g: &PgnGame) -> Result<Game, String> {
    let mut game = match g.tag("FEN") {
        Some(fen) => Game::from_position(rules.clone(), from_fen(&rules, fen)?),
        None => Game::new(rules.clone()),
    };
    for (i, tok) in g.sans.iter().enumerate() {
        let want = norm(tok);
        let pos = *game.current();
        let legal = game.legal();
        let mv = legal
            .iter()
            .copied()
            .find(|&m| norm(&san(&rules, &pos, m, &legal)) == want || rules.uci(m) == tok.as_str())
            .ok_or_else(|| format!("move {} ({}) is not legal here", i / 2 + 1, tok))?;
        game.play(mv)?;
    }
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tags_comments_variations_and_replays() {
        let text = r#"[Event "Test"]
[White "A"]
[Black "B"]
[Result "1-0"]

1. e4 {best by test} e5 2. Nf3 (2. f4 exf4) Nc6 3. Bb5 a6 $1 4. Ba4 Nf6 5. O-O Be7 1-0

[Event "Second"]
[FEN "4k3/8/8/8/8/8/8/R3K3 w Q - 0 1"]

1. O-O-O+ Kf7 *
"#;
        let games = parse_pgn(text);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].tag("White"), Some("A"));
        assert_eq!(games[0].sans, ["e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7"]);
        assert_eq!(games[0].result, "1-0");
        let rules = Arc::new(crate::core::standard_rules());
        let g = replay(rules.clone(), &games[0]).unwrap();
        assert_eq!(g.moves.len(), 10);
        assert_eq!(g.moves[8].uci, "e1g1");
        let g2 = replay(rules.clone(), &games[1]).unwrap();
        assert_eq!(g2.moves[0].uci, "e1c1");
        // Round trip with our own PGN export.
        let pgn = g.pgn(&[("Event", "x".to_string())]);
        let back = replay(rules, &parse_pgn(&pgn)[0]).unwrap();
        assert_eq!(back.moves.iter().map(|m| m.uci.clone()).collect::<Vec<_>>(), g.moves.iter().map(|m| m.uci.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn rejects_illegal_moves_with_their_number() {
        let rules = Arc::new(crate::core::standard_rules());
        let games = parse_pgn("1. e4 e5 2. Ke3 *");
        let err = replay(rules, &games[0]).err().unwrap();
        assert!(err.starts_with("move 2 (Ke3)"), "{err}");
    }
}
