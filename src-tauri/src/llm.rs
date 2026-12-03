//! OPTIONAL local language-model hook for roundtable lines. OFF by default:
//! it only runs when the user sets a model address in Settings.
//!
//! - Only an address on this computer is accepted (127.0.0.1 / localhost / [::1]),
//!   given as an IP and port (no DNS), so nothing leaves the machine.
//! - It speaks the Ollama `/api/generate` format (`stream: false`) and also reads
//!   OpenAI-style `choices` replies, which other local servers use.
//! - The model only rephrases a line that was already built from engine data.
//!   If it is unreachable, slow, or drops the move or evaluation the line is
//!   about, the templated line is kept.
use crate::app::{lock, Inner};
use crate::roundtable::Line;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Check a model address; returns where to connect and the request path.
pub fn check_endpoint(url: &str) -> Result<(SocketAddr, String), String> {
    let rest = url.trim().strip_prefix("http://").ok_or("the local model address must start with http://")?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/api/generate".to_string()),
    };
    let hp = hostport.replace("localhost", "127.0.0.1");
    let addr: SocketAddr = hp
        .parse()
        .or_else(|_| format!("{}:11434", hp).parse())
        .map_err(|_| "only a model on this computer (localhost) is allowed".to_string())?;
    if !addr.ip().is_loopback() {
        return Err("only a model on this computer (localhost) is allowed".into());
    }
    Ok((addr, path))
}

fn post(addr: SocketAddr, path: &str, body: &str) -> Result<String, String> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let req = format!("POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", path, addr, body.len(), body);
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.take(1 << 20).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("bad reply")?;
    if !head.lines().next().is_some_and(|l| l.contains(" 200")) {
        return Err(head.lines().next().unwrap_or("bad reply").to_string());
    }
    if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        // Minimal chunked decoding.
        let mut out = String::new();
        let mut rest = body;
        while let Some((size, after)) = rest.split_once("\r\n") {
            let n = usize::from_str_radix(size.trim(), 16).map_err(|_| "bad chunk")?;
            if n == 0 || after.len() < n {
                break;
            }
            out.push_str(&after[..n]);
            rest = after[n..].trim_start_matches("\r\n");
        }
        return Ok(out);
    }
    Ok(body.to_string())
}

fn language(lang: &str) -> &'static str {
    if lang == "es" { "Spanish" } else { "English" }
}

/// Ask the model to say `line` in character. Ok(text) only if it kept the facts.
pub fn rephrase_with(addr: SocketAddr, path: &str, model: &str, line: &Line, lang: &str) -> Result<String, String> {
    let eval = line.eval.map(crate::roundtable::fmt_eval);
    let mut keep = Vec::new();
    if let Some(s) = &line.san {
        keep.push(format!("the move \"{}\"", s));
    }
    if let Some(e) = &eval {
        keep.push(format!("the number \"{}\"", e));
    }
    let prompt = format!(
        "You are {}, a chess engine with a strong personality. Rewrite this line in {}, in character, in at most 25 words. Keep {} exactly as written. Line: \"{}\". Reply with the new line only.",
        line.name,
        language(lang),
        if keep.is_empty() { "the meaning".to_string() } else { keep.join(" and ") },
        line.text
    );
    let body = serde_json::json!({ "model": model, "prompt": prompt, "stream": false }).to_string();
    let reply = post(addr, path, &body)?;
    let v: serde_json::Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
    let text = v["response"]
        .as_str()
        .or_else(|| v["choices"][0]["text"].as_str())
        .or_else(|| v["choices"][0]["message"]["content"].as_str())
        .ok_or("no text in the reply")?;
    let text: String = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").trim_matches('"').chars().take(240).collect();
    let kept = line.san.as_ref().is_none_or(|s| text.contains(s.as_str())) && eval.as_ref().is_none_or(|e| text.contains(e.as_str()));
    if text.is_empty() || !kept {
        return Err("the model changed the facts".into());
    }
    Ok(text)
}

/// Say `facts` as a short commentator line through the local model, if one is
/// configured. Some(text) only when it kept every string in `keep`.
pub fn commentate(inner: &Inner, facts: &str, keep: &[String], lang: &str) -> Option<String> {
    let (url, model) = {
        let db = lock(&inner.db);
        (db.get("llmEndpoint").unwrap_or_default(), db.get("llmModel").unwrap_or_default())
    };
    let (addr, path) = check_endpoint(&url).ok()?;
    let model = if model.trim().is_empty() { "llama3.2".to_string() } else { model };
    let prompt = format!(
        "You are a lively chess commentator. Say this in {}, in at most 35 words, as one or two sentences. Keep {} exactly as written. Facts: \"{}\". Reply with the commentary only.",
        language(lang),
        keep.iter().map(|k| format!("\"{}\"", k)).collect::<Vec<_>>().join(" and "),
        facts
    );
    let body = serde_json::json!({ "model": model, "prompt": prompt, "stream": false }).to_string();
    let v: serde_json::Value = serde_json::from_str(&post(addr, &path, &body).ok()?).ok()?;
    let text = v["response"].as_str().or_else(|| v["choices"][0]["text"].as_str()).or_else(|| v["choices"][0]["message"]["content"].as_str())?;
    let text: String = text.trim().trim_matches('"').chars().take(300).collect();
    (!text.is_empty() && keep.iter().all(|k| text.contains(k.as_str()))).then_some(text)
}

/// Rephrase lines when a local model is configured; otherwise (or on any
/// failure) return them unchanged.
pub fn maybe_rephrase(inner: &Inner, mut lines: Vec<Line>, lang: &str) -> Vec<Line> {
    let (url, model) = {
        let db = lock(&inner.db);
        (db.get("llmEndpoint").unwrap_or_default(), db.get("llmModel").unwrap_or_default())
    };
    if url.trim().is_empty() || lines.is_empty() {
        return lines;
    }
    let Ok((addr, path)) = check_endpoint(&url) else { return lines };
    let model = if model.trim().is_empty() { "llama3.2".to_string() } else { model };
    for l in lines.iter_mut() {
        match rephrase_with(addr, &path, &model, l, lang) {
            Ok(t) => {
                l.text = t;
                l.llm = true;
            }
            Err(e) => eprintln!("local model: {} (kept the templated line)", e),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn fake_model(reply: &'static str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut buf = [0u8; 8192];
                let _ = s.read(&mut buf);
                let body = serde_json::json!({ "response": reply }).to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
            }
        });
        addr
    }

    fn line() -> Line {
        Line { persona: "x".into(), name: "Blaze".into(), kind: "open", text: "Nf3! (+0.25)".into(), uci: Some("g1f3".into()), san: Some("Nf3".into()), eval: Some(25), llm: false }
    }

    #[test]
    fn only_local_endpoints_are_accepted() {
        assert!(check_endpoint("http://127.0.0.1:11434/api/generate").is_ok());
        assert_eq!(check_endpoint("http://localhost").unwrap().0.port(), 11434);
        assert!(check_endpoint("http://[::1]:8080/v1/completions").is_ok());
        for bad in ["https://api.example.com/v1", "http://192.168.1.5:11434", "http://example.com", "ftp://127.0.0.1"] {
            assert!(check_endpoint(bad).is_err(), "{}", bad);
        }
    }

    #[test]
    fn a_rephrase_must_keep_the_move_and_eval() {
        let ok = fake_model("Nf3 at +0.25, and I'm just getting started!");
        assert_eq!(rephrase_with(ok, "/api/generate", "m", &line(), "en").unwrap(), "Nf3 at +0.25, and I'm just getting started!");
        let liar = fake_model("Let's play e4 instead!");
        assert!(rephrase_with(liar, "/api/generate", "m", &line(), "en").is_err());
        // Nothing listening: an error, never a hang.
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(rephrase_with(dead, "/api/generate", "m", &line(), "en").is_err());
    }
}
