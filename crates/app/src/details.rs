//! Game description for the game page. Epic and Xbox bring it in their own files; for Steam it comes from the public
//! store page data (store.steampowered.com/api/appdetails, no key and no account, never the Steam Web API), saved in
//! the game's art folder so it is asked once.

use crate::art::{agent, game_dir};
use crate::state::AppState;
use acervo_core::model::Game;
use acervo_core::{paths, util};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

/// "pt", "en" or "auto" (follows Windows) to "the page is in Portuguese".
pub fn is_pt(language: &str) -> bool {
    match language {
        "pt" => true,
        "en" => false,
        _ => is_portuguese_system(),
    }
}

fn is_portuguese_system() -> bool {
    #[cfg(windows)]
    {
        (unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3ff) == 0x16
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn store_lang(pt: bool) -> &'static str {
    if pt {
        "brazilian"
    } else {
        "english"
    }
}

fn genre_file(id: &str, pt: bool) -> std::path::PathBuf {
    game_dir(id).join(format!("genres-{}.json", store_lang(pt)))
}

/// Genres already saved for the Steam games (only Steam has them: from the public store page, never the Web API).
/// Falls back to the other language's names when this one was not asked yet.
pub fn load_genres(games: &[Game], pt: bool) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    for g in games.iter().filter(|g| g.steam_appid.is_some()) {
        let v = util::read_json::<Vec<String>>(&genre_file(&g.id, pt)).or_else(|| util::read_json::<Vec<String>>(&genre_file(&g.id, !pt)));
        if let Some(v) = v {
            out.insert(g.id.clone(), v);
        }
    }
    out
}

/// None when the store could not be reached (asked again later); an empty list when it has no genres.
fn fetch_genres(appid: u32, pt: bool) -> Option<Vec<String>> {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&l={}&filters=genres", store_lang(pt));
    let v: serde_json::Value = agent().get(&url).call().ok()?.body_mut().read_json().ok()?;
    let data = &v[appid.to_string()];
    if data["success"].as_bool() != Some(true) {
        return Some(vec![]);
    }
    Some(
        data["data"]["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| g["description"].as_str().map(|s| clean(s)))
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

/// Asks the store, one game at a time and slowly, for the genres not saved yet in the page's language. A language
/// change starts a new round (the old one stops by itself).
pub fn start_genre_worker(app: AppHandle, st: Arc<AppState>) {
    let round = st.genre_round.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        let pt = is_pt(&st.settings.lock().unwrap().language);
        let todo: Vec<(String, u32)> = st
            .snap
            .read()
            .unwrap()
            .games
            .iter()
            .filter_map(|g| g.steam_appid.map(|a| (g.id.clone(), a)))
            .filter(|(id, _)| !genre_file(id, pt).exists())
            .collect();
        if todo.is_empty() {
            return;
        }
        let (mut done, mut failures) = (0, 0);
        for (id, appid) in todo {
            if st.genre_round.load(Ordering::SeqCst) != round {
                return;
            }
            match fetch_genres(appid, pt) {
                Some(list) => {
                    failures = 0;
                    let _ = std::fs::create_dir_all(game_dir(&id));
                    if let Ok(bytes) = serde_json::to_vec(&list) {
                        let _ = util::write_atomic(&genre_file(&id, pt), &bytes);
                    }
                    st.genres.write().unwrap().insert(id, list);
                    done += 1;
                    if done % 15 == 0 {
                        let _ = app.emit("games", st.views());
                    }
                }
                None => {
                    failures += 1;
                    if failures >= 3 {
                        paths::log_line("app", "genres: the store did not answer three times; trying again next start");
                        break;
                    }
                }
            }
            // the store page allows a few hundred asks per five minutes; this stays far below
            std::thread::sleep(std::time::Duration::from_millis(1200));
        }
        if done > 0 {
            paths::log_line("app", &format!("genres: {done} games asked to the store"));
            let _ = app.emit("games", st.views());
        }
    });
}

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
