//! The interface texts, read from the same ui/i18n.js the WebView build uses, so both say exactly the same thing and a
//! text is changed in one place. The file is built into the program; only its `"key": "value",` lines are read.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

const SOURCE: &str = include_str!("../../../ui/i18n.js");

struct Tables {
    pt: HashMap<String, String>,
    en: HashMap<String, String>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| parse(SOURCE))
}

/// "pt" or "en", the language in use.
static LANG: RwLock<&'static str> = RwLock::new("pt");

fn parse(src: &str) -> Tables {
    let mut pt = HashMap::new();
    let mut en = HashMap::new();
    let mut cur: Option<&str> = None;
    for line in src.lines() {
        let l = line.trim();
        if l.starts_with("pt: {") {
            cur = Some("pt");
            continue;
        }
        if l.starts_with("en: {") {
            cur = Some("en");
            continue;
        }
        let Some(which) = cur else { continue };
        if l.starts_with("},") || l == "}" {
            cur = None;
            continue;
        }
        if let Some((k, v)) = entry(l) {
            if which == "pt" { pt.insert(k, v) } else { en.insert(k, v) };
        }
    }
    Tables { pt, en }
}

/// `"key": "value",` with JavaScript escapes in the value.
fn entry(l: &str) -> Option<(String, String)> {
    let rest = l.strip_prefix('"')?;
    let end = rest.find('"')?;
    let key = rest[..end].to_string();
    let rest = rest[end + 1..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                }
                other => out.push(other),
            },
            '"' => return Some((key, out)),
            c => out.push(c),
        }
    }
    None
}

/// "auto" follows Windows (Portuguese when its language is Portuguese, English otherwise), like the page did with the
/// browser's language.
pub fn set_language(pref: &str) {
    let lang = match pref {
        "pt" => "pt",
        "en" => "en",
        _ => {
            if system_is_portuguese() { "pt" } else { "en" }
        }
    };
    *LANG.write().unwrap() = lang;
}

pub fn lang() -> &'static str {
    *LANG.read().unwrap()
}

pub fn is_pt() -> bool {
    lang() == "pt"
}

fn system_is_portuguese() -> bool {
    use win::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if n <= 1 {
        return true;
    }
    String::from_utf16_lossy(&buf[..(n as usize - 1)]).to_lowercase().starts_with("pt")
}

/// The text for a key, with `{name}` style holes filled (the first of each, like the page's `t`).
pub fn t(key: &str) -> String {
    let tb = tables();
    let table = if is_pt() { &tb.pt } else { &tb.en };
    table.get(key).or_else(|| tb.pt.get(key)).cloned().unwrap_or_else(|| key.to_string())
}

pub fn tv(key: &str, vars: &[(&str, &str)]) -> String {
    let mut s = t(key);
    for (k, v) in vars {
        s = s.replacen(&format!("{{{k}}}"), v, 1);
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_both_languages() {
        let t = super::parse(super::SOURCE);
        assert!(t.pt.len() > 150 && t.en.len() > 150, "pt {} en {}", t.pt.len(), t.en.len());
        assert_eq!(t.pt.get("play").map(String::as_str), Some("Jogar"));
        assert_eq!(t.en.get("play").map(String::as_str), Some("Play"));
        assert_eq!(t.pt.get("coll.rename.title").map(String::as_str), Some("Renomear \"{name}\""));
        // every key exists in both
        for k in t.pt.keys() {
            assert!(t.en.contains_key(k), "missing in en: {k}");
        }
    }
}
