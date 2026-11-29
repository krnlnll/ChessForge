//! Player chat for games between people: hotseat (two humans on one PC) and LAN.
//! Messages live with the session game; over LAN they travel through the same
//! peer connection (no server, no accounts). Quick phrases travel as keys so
//! each side shows them in its own language.
use serde::{Deserialize, Serialize};

/// Quick phrases the UI offers (rendered from i18n on each side).
pub const QUICK: [&str; 6] = ["gg", "gl", "takeback", "draw", "thanks", "wow"];
pub const MAX_TEXT: usize = 280;
const MAX_KEPT: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMsg {
    /// The sender's team (None = not seated).
    pub team: Option<u8>,
    pub name: String,
    /// The text as the sender wrote it (for quick phrases: in the sender's language).
    pub text: String,
    /// Quick-phrase key, shown localized by the reader.
    pub quick: Option<String>,
    /// Unix seconds.
    pub ts: u64,
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Clean and check a message; Err = nothing to send.
pub fn make(team: Option<u8>, name: &str, text: &str, quick: Option<&str>) -> Result<ChatMsg, String> {
    let quick = quick.filter(|q| QUICK.contains(q)).map(str::to_string);
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect::<String>().trim().to_string();
    if text.is_empty() {
        return Err("the message is empty".into());
    }
    let name: String = name.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string();
    Ok(ChatMsg { team, name: if name.is_empty() { "?".into() } else { name }, text, quick, ts: now_secs() })
}

pub fn push(log: &mut Vec<ChatMsg>, m: ChatMsg) {
    log.push(m);
    if log.len() > MAX_KEPT {
        log.remove(0);
    }
}

/// The chat as one PGN comment, placed before the first move.
pub fn into_pgn(pgn: &str, log: &[ChatMsg]) -> String {
    if log.is_empty() {
        return pgn.to_string();
    }
    let lines: Vec<String> = log
        .iter()
        .map(|m| {
            let hm = m.ts % 86_400;
            format!("[{:02}:{:02} UTC] {}: {}", hm / 3600, hm % 3600 / 60, m.name, m.text).replace(['{', '}'], "")
        })
        .collect();
    let comment = format!("{{Chat: {}}}", lines.join(" | "));
    match pgn.find("\n\n") {
        Some(i) => format!("{}\n\n{} {}", &pgn[..i], comment, &pgn[i + 2..]),
        None => format!("{} {}", comment, pgn),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_cleaned_and_capped() {
        assert!(make(Some(0), "Ana", "   ", None).is_err());
        let m = make(Some(0), "Ana\u{7}", &format!("hi\nthere{}", "x".repeat(400)), Some("not-a-phrase")).unwrap();
        assert_eq!(m.name, "Ana");
        assert!(m.text.starts_with("hi there") && m.text.chars().count() <= MAX_TEXT);
        assert_eq!(m.quick, None);
        assert_eq!(make(None, "", "Good game", Some("gg")).unwrap().quick.as_deref(), Some("gg"));
        let mut log = vec![];
        for i in 0..(MAX_KEPT + 5) {
            push(&mut log, make(None, "a", &i.to_string(), None).unwrap());
        }
        assert_eq!(log.len(), MAX_KEPT);
        assert_eq!(log[0].text, "5");
    }

    #[test]
    fn chat_goes_into_the_pgn_and_still_parses() {
        let rules = std::sync::Arc::new(crate::core::standard_rules());
        let mut g = crate::core::game::Game::new(rules.clone());
        for m in ["e2e4", "e7e5"] {
            g.play_uci(m).unwrap();
        }
        let mut a = make(Some(0), "Ana", "Good luck {and} have fun", Some("gl")).unwrap();
        a.ts = 3600 * 13 + 60 * 5;
        let pgn = into_pgn(&g.pgn(&[("White", "Ana".into())]), &[a]);
        assert!(pgn.contains("{Chat: [13:05 UTC] Ana: Good luck and have fun}"), "{}", pgn);
        let parsed = crate::core::pgn::parse_pgn(&pgn);
        assert_eq!(parsed[0].sans, ["e4", "e5"]);
    }
}
