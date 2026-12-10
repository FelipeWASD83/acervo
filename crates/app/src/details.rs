//! Game description for the game page. Epic and Xbox bring it in their own files; for Steam it comes from the public
//! store page data (store.steampowered.com/api/appdetails, no key and no account, never the Steam Web API), saved in
//! the game's art folder so it is asked once.

use crate::art::{agent, game_dir};
use acervo_core::model::Game;
use acervo_core::util;

pub fn description(g: &Game, portuguese: bool) -> Option<String> {
    if let Some(d) = g.description.as_ref().filter(|d| !d.trim().is_empty()) {
        return Some(clean(d));
    }
    let appid = g.steam_appid?;
    let lang = if portuguese { "brazilian" } else { "english" };
    let cache = game_dir(&g.id).join(format!("about-{lang}.txt"));
    if let Ok(t) = std::fs::read_to_string(&cache) {
        return Some(t).filter(|t| !t.is_empty());
    }
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&l={lang}&filters=basic");
    let v: serde_json::Value = agent().get(&url).call().ok()?.body_mut().read_json().ok()?;
    let d = v[appid.to_string()]["data"]["short_description"].as_str().map(clean).unwrap_or_default();
    let _ = std::fs::create_dir_all(game_dir(&g.id));
    // an empty file also means "asked already, the store has nothing"
    let _ = util::write_atomic(&cache, d.as_bytes());
    Some(d).filter(|d| !d.is_empty())
}

/// Store text comes with HTML tags and entities; the page shows plain text.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleans_store_text() {
        assert_eq!(super::clean("<b>Fast</b> &amp; <i>loud</i>&nbsp;game&quot;s"), "Fast & loud game\"s");
    }
}
