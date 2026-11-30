//! Move annotations: a comment, a symbol (!, ?, !!, ??, !?, ?!), and arrows and
//! circles drawn on the board. Stored per ply (0 = before the first move) and
//! written to PGN the common way: NAGs ($1..$6) and `[%cal ...]` / `[%csl ...]`
//! commands inside the move's comment, so other programs read them too.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const NAGS: [(&str, u8); 6] = [("!", 1), ("?", 2), ("!!", 3), ("??", 4), ("!?", 5), ("?!", 6)];
pub const COLORS: [char; 4] = ['G', 'R', 'B', 'Y'];
const MAX_COMMENT: usize = 2_000;
const MAX_MARKS: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub nag: Option<String>,
    /// (from, to, colour) with squares like "e2" and colours G/R/B/Y.
    #[serde(default)]
    pub arrows: Vec<(String, String, char)>,
    /// (square, colour).
    #[serde(default)]
    pub circles: Vec<(String, char)>,
}

pub type Notes = BTreeMap<usize, Annotation>;

impl Annotation {
    pub fn is_empty(&self) -> bool {
        self.comment.trim().is_empty() && self.nag.is_none() && self.arrows.is_empty() && self.circles.is_empty()
    }

    /// Clean user input: known symbol only, braces removed (they end PGN
    /// comments), limited sizes, valid squares and colours.
    pub fn cleaned(mut self, square_ok: impl Fn(&str) -> bool) -> Annotation {
        self.nag = self.nag.filter(|n| NAGS.iter().any(|(s, _)| s == n));
        self.comment = self.comment.chars().filter(|c| *c != '{' && *c != '}' && (!c.is_control() || *c == '\n')).take(MAX_COMMENT).collect::<String>().trim().to_string();
        self.arrows.retain(|(a, b, c)| a != b && square_ok(a) && square_ok(b) && COLORS.contains(c));
        self.arrows.truncate(MAX_MARKS);
        self.circles.retain(|(a, c)| square_ok(a) && COLORS.contains(c));
        self.circles.truncate(MAX_MARKS);
        self
    }

    /// The PGN comment body (text plus drawing commands), if any.
    pub fn comment_pgn(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.arrows.is_empty() {
            parts.push(format!("[%cal {}]", self.arrows.iter().map(|(a, b, c)| format!("{}{}{}", c, a, b)).collect::<Vec<_>>().join(",")));
        }
        if !self.circles.is_empty() {
            parts.push(format!("[%csl {}]", self.circles.iter().map(|(a, c)| format!("{}{}", c, a)).collect::<Vec<_>>().join(",")));
        }
        if !self.comment.trim().is_empty() {
            parts.push(self.comment.replace(['{', '}'], ""));
        }
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// Read a PGN comment body into this annotation (drawing commands and text).
    pub fn read_comment(&mut self, body: &str) {
        let mut text = String::new();
        let mut rest = body;
        while let Some(i) = rest.find("[%") {
            text.push_str(&rest[..i]);
            let Some(j) = rest[i..].find(']') else { break };
            let cmd = &rest[i + 2..i + j];
            if let Some(list) = cmd.strip_prefix("cal ") {
                for item in list.split(',').map(str::trim) {
                    let ch: Vec<char> = item.chars().collect();
                    if ch.len() >= 5 && COLORS.contains(&ch[0]) {
                        let sq: String = ch[1..].iter().collect();
                        let (a, b) = sq.split_at(sq.len() / 2);
                        self.arrows.push((a.to_string(), b.to_string(), ch[0]));
                    }
                }
            } else if let Some(list) = cmd.strip_prefix("csl ") {
                for item in list.split(',').map(str::trim) {
                    let mut ch = item.chars();
                    if let Some(c) = ch.next().filter(|c| COLORS.contains(c)) {
                        self.circles.push((ch.collect(), c));
                    }
                }
            }
            rest = &rest[i + j + 1..];
        }
        text.push_str(rest);
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            self.comment = if self.comment.is_empty() { t } else { format!("{} {}", self.comment, t) };
        }
    }
}

pub fn nag_number(sym: &str) -> Option<u8> {
    NAGS.iter().find(|(s, _)| *s == sym).map(|(_, n)| *n)
}

pub fn nag_symbol(n: u8) -> Option<&'static str> {
    NAGS.iter().find(|(_, k)| *k == n).map(|(s, _)| *s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotations_clean_and_round_trip_through_comments() {
        let a = Annotation {
            comment: "Good {idea}\u{7}".into(),
            nag: Some("!?".into()),
            arrows: vec![("e2".into(), "e4".into(), 'G'), ("e2".into(), "e2".into(), 'G'), ("z9".into(), "e4".into(), 'R'), ("d1".into(), "h5".into(), 'X')],
            circles: vec![("f7".into(), 'R')],
        }
        .cleaned(|s| s.len() == 2 && ('a'..='h').contains(&s.chars().next().unwrap()) && ('1'..='8').contains(&s.chars().nth(1).unwrap()));
        assert_eq!(a.comment, "Good idea");
        assert_eq!(a.arrows, vec![("e2".to_string(), "e4".to_string(), 'G')]);
        let body = a.comment_pgn().unwrap();
        assert_eq!(body, "[%cal Ge2e4] [%csl Rf7] Good idea");
        let mut back = Annotation::default();
        back.read_comment(&body);
        assert_eq!((back.comment.as_str(), back.arrows.clone(), back.circles.clone()), ("Good idea", a.arrows.clone(), a.circles.clone()));
        assert_eq!(Annotation { nag: Some("??".into()), ..Default::default() }.cleaned(|_| true).nag.as_deref(), Some("??"));
        assert_eq!(Annotation { nag: Some("!!!".into()), ..Default::default() }.cleaned(|_| true).nag, None);
        assert_eq!((nag_number("!?"), nag_symbol(4)), (Some(5), Some("??")));
    }

    /// Annotated PGN out, the same annotations back in (and other programs' style).
    #[test]
    fn annotated_pgn_round_trips() {
        let rules = std::sync::Arc::new(crate::core::standard_rules());
        let mut g = crate::core::game::Game::new(rules.clone());
        for m in ["e2e4", "e7e5", "g1f3", "b8c6"] {
            g.play_uci(m).unwrap();
        }
        let mut notes = Notes::new();
        notes.insert(0, Annotation { comment: "A classic start".into(), ..Default::default() });
        notes.insert(1, Annotation { nag: Some("!".into()), arrows: vec![("g1".into(), "f3".into(), 'G')], ..Default::default() });
        notes.insert(2, Annotation { comment: "Black answers".into(), circles: vec![("e5".into(), 'R')], ..Default::default() });
        notes.insert(4, Annotation { nag: Some("?!".into()), ..Default::default() });
        let pgn = g.pgn_with(&[("White", "A".into())], &notes);
        assert!(pgn.contains("{A classic start} 1. e4 $1 {[%cal Gg1f3]} 1... e5 {[%csl Re5] Black answers} 2. Nf3 Nc6 $6"), "{}", pgn);
        let back = crate::core::pgn::parse_pgn(&pgn).remove(0);
        assert_eq!(back.sans, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!(back.notes, notes);
        // Suffix symbols written by other programs are read as annotations too.
        let other = crate::core::pgn::parse_pgn("1. e4!? e5 2. Qh5?! *").remove(0);
        assert_eq!((other.notes[&1].nag.as_deref(), other.notes[&3].nag.as_deref()), (Some("!?"), Some("?!")));
        assert!(crate::core::pgn::replay(rules, &other).is_ok());
    }
}
