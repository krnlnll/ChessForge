//! Promo slot: your own ads (sponsors, your other games) from a local folder.
//! No network and no tracking: images are read from disk and shown as data
//! URLs; a link opens only when the person clicks it. The optional online mode
//! (an ad provider's page) is handled in the interface, off by default.
use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::State;

pub const MAX_ADS: usize = 20;
pub const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct Entry {
    image: String,
    #[serde(default)]
    alt: String,
    #[serde(default)]
    link: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ad {
    pub src: String,
    pub alt: String,
    pub link: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdsView {
    /// Folder for `ads.json` and the images.
    pub dir: String,
    pub ads: Vec<Ad>,
    /// Entries that were skipped: (file, reason code) for the interface to word.
    pub errors: Vec<(String, &'static str)>,
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

fn mime(name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// Read `<dir>/ads.json`: `[{ "image": "banner.png", "alt": "...", "link": "https://..." }]`.
pub fn load(dir: &Path) -> (Vec<Ad>, Vec<(String, &'static str)>) {
    let mut ads = Vec::new();
    let mut errors = Vec::new();
    let Ok(text) = std::fs::read_to_string(dir.join("ads.json")) else { return (ads, errors) };
    let entries: Vec<Entry> = match serde_json::from_str(&text) {
        Ok(e) => e,
        Err(_) => return (ads, vec![("ads.json".into(), "json")]),
    };
    for e in entries.into_iter().take(MAX_ADS) {
        // Only a plain file name inside the ads folder.
        if e.image.contains(['/', '\\', ':']) || e.image.starts_with('.') {
            errors.push((e.image, "name"));
            continue;
        }
        let Some(m) = mime(&e.image) else {
            errors.push((e.image, "type"));
            continue;
        };
        if let Some(l) = &e.link {
            if !(l.starts_with("https://") || l.starts_with("http://")) {
                errors.push((e.image, "link"));
                continue;
            }
        }
        let p = dir.join(&e.image);
        match std::fs::metadata(&p) {
            Ok(md) if md.len() > MAX_BYTES => errors.push((e.image, "size")),
            Ok(_) => match std::fs::read(&p) {
                Ok(b) => ads.push(Ad { src: format!("data:{m};base64,{}", base64(&b)), alt: e.alt.chars().take(120).collect(), link: e.link }),
                Err(_) => errors.push((e.image, "read")),
            },
            Err(_) => errors.push((e.image, "missing")),
        }
    }
    (ads, errors)
}

#[tauri::command]
pub fn ads_list(state: State<'_, crate::app::AppState>) -> AdsView {
    let dir = state.0.paths.data.join("ads");
    let _ = std::fs::create_dir_all(&dir);
    let (ads, errors) = load(&dir);
    AdsView { dir: dir.display().to_string(), ads, errors }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn local_ads_load_and_bad_entries_are_skipped() {
        let dir = std::env::temp_dir().join(format!("cf-ads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        std::fs::write(
            dir.join("ads.json"),
            r#"[{"image":"a.svg","alt":"My other game","link":"https://example.com"},
                {"image":"../secret.png"},{"image":"b.exe"},{"image":"missing.png"},
                {"image":"a.svg","link":"javascript:alert(1)"}]"#,
        )
        .unwrap();
        let (ads, errors) = load(&dir);
        assert_eq!(ads.len(), 1);
        assert!(ads[0].src.starts_with("data:image/svg+xml;base64,"));
        assert_eq!(ads[0].link.as_deref(), Some("https://example.com"));
        let codes: Vec<_> = errors.iter().map(|e| e.1).collect();
        assert_eq!(codes, vec!["name", "type", "missing", "link"], "{errors:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
