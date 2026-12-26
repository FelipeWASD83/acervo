//! How long a game takes to beat (HowLongToBeat) and its critics' score (Metacritic), saved per game in
//! `art/<id>/ratings.json` and asked again only after weeks. Neither site has an open API (see
//! docs/pesquisa-hltb-e-metacritic.md): the score comes first from Steam's public store page (`appdetails`, no key,
//! never the Steam Web API), then from the search Metacritic's own site uses; the times from the search
//! HowLongToBeat's site uses. One game at a time, slowly; a 429 stops that site until the next start.

use crate::art::{agent, game_dir};
use crate::state::AppState;
use acervo_core::model::Game;
use acervo_core::{paths, util};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Hours to beat, in minutes (0 when HowLongToBeat has no times for that kind).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Beat {
    pub main: u32,
    pub plus: u32,
    pub all: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Ratings {
    #[serde(default)]
    pub score: Option<u8>,
    /// "steam" or "metacritic": where the score was read
    #[serde(default)]
    pub score_from: String,
    /// when the score was last asked (0 = never)
    #[serde(default)]
    pub score_at: i64,
    #[serde(default)]
    pub beat: Option<Beat>,
    #[serde(default)]
    pub beat_at: i64,
}

/// A found value is asked again after this long; a game a site did not know, after the shorter one.
const FOUND_SECS: i64 = 60 * 24 * 3600;
const MISSING_SECS: i64 = 14 * 24 * 3600;
const PAUSE: Duration = Duration::from_millis(1500);

fn file(id: &str) -> std::path::PathBuf {
    game_dir(id).join("ratings.json")
}

pub fn load_all(games: &[Game]) -> HashMap<String, Ratings> {
    games.iter().filter_map(|g| util::read_json::<Ratings>(&file(&g.id)).map(|r| (g.id.clone(), r))).collect()
}

pub fn save(id: &str, r: &Ratings) {
    let _ = std::fs::create_dir_all(game_dir(id));
    if let Ok(bytes) = serde_json::to_vec_pretty(r) {
        let _ = util::write_atomic(&file(id), &bytes);
    }
}

/// A game added by hand got a new name: ask again.
pub fn forget(id: &str, st: &AppState) {
    let _ = std::fs::remove_file(file(id));
    st.ratings.write().unwrap().remove(id);
}

fn due(at: i64, found: bool, now: i64) -> bool {
    at == 0 || now - at > if found { FOUND_SECS } else { MISSING_SECS }
}

// ---------------------------------------------------------------- names

/// Lower case, letters and digits only, "&" read as "and", marks (™ ® ©) and region tags in brackets dropped.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.replace('&', " and ").chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth > 0 => {}
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => out.push(' '),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words that name an edition, not a different game.
const EDITION: &[&str] = &[
    "edition", "remastered", "definitive", "goty", "game", "of", "the", "year", "complete", "deluxe", "enhanced",
    "directors", "director", "cut", "ultimate", "anniversary", "standard", "gold", "premium",
];

fn core(n: &str) -> String {
    n.split(' ').filter(|w| !EDITION.contains(w)).collect::<Vec<_>>().join(" ")
}

/// The name to search with: the store's, without marks and bracketed tags.
fn query(name: &str) -> String {
    let n = norm(name);
    if n.is_empty() { name.trim().to_string() } else { n }
}

/// Index of the candidate that is the same game: equal names (or one of its other names), else equal once edition
/// words are left out. Nothing loose: a wrong score is worse than none.
pub fn best_match<'a>(name: &str, candidates: impl Iterator<Item = Vec<&'a str>>) -> Option<usize> {
    let want = norm(name);
    if want.is_empty() {
        return None;
    }
    let want_core = core(&want);
    let cands: Vec<Vec<String>> = candidates.map(|names| names.iter().map(|n| norm(n)).filter(|n| !n.is_empty()).collect()).collect();
    cands
        .iter()
        .position(|names| names.iter().any(|n| *n == want))
        .or_else(|| (!want_core.is_empty()).then(|| cands.iter().position(|names| names.iter().any(|n| core(n) == want_core))).flatten())
}

// ---------------------------------------------------------------- Steam store page

enum Ask<T> {
    Found(T),
    /// the site answered and does not have it
    Missing,
    /// no answer, or an answer that is not what was expected: try again next time
    Failed,
    /// the site asked to slow down (429): leave it alone until the next start
    Slow,
}

fn status_of(e: &ureq::Error) -> Option<u16> {
    match e {
        ureq::Error::StatusCode(c) => Some(*c),
        _ => None,
    }
}

fn steam_score(appid: u32) -> Ask<u8> {
    let url = format!("https://store.steampowered.com/api/appdetails?appids={appid}&filters=metacritic");
    let v: serde_json::Value = match agent().get(&url).call() {
        Ok(mut r) => match r.body_mut().read_json() {
            Ok(v) => v,
            Err(_) => return Ask::Failed,
        },
        Err(e) if status_of(&e) == Some(429) => return Ask::Slow,
        Err(_) => return Ask::Failed,
    };
    match v[appid.to_string()]["data"]["metacritic"]["score"].as_u64() {
        Some(s) if (1..=100).contains(&s) => Ask::Found(s as u8),
        _ => Ask::Missing,
    }
}

// ---------------------------------------------------------------- Metacritic

fn metacritic_score(name: &str) -> Ask<u8> {
    let q = urlencoding::encode(&query(name)).into_owned();
    let url = format!("https://backend.metacritic.com/finder/metacritic/search/{q}/web?offset=0&limit=10&mcoTypeId=13");
    let v: serde_json::Value = match agent().get(&url).call() {
        Ok(mut r) => match r.body_mut().read_json() {
            Ok(v) => v,
            Err(_) => return Ask::Failed,
        },
        Err(e) if status_of(&e) == Some(429) => return Ask::Slow,
        Err(_) => return Ask::Failed,
    };
    let Some(items) = v["data"]["items"].as_array() else { return Ask::Failed };
    pick_metacritic(name, items).map_or(Ask::Missing, Ask::Found)
}

pub fn pick_metacritic(name: &str, items: &[serde_json::Value]) -> Option<u8> {
    let i = best_match(name, items.iter().map(|it| vec![it["title"].as_str().unwrap_or("")]))?;
    items[i]["criticScoreSummary"]["score"].as_u64().filter(|s| (1..=100).contains(s)).map(|s| s as u8)
}

// ---------------------------------------------------------------- HowLongToBeat

const HLTB: &str = "https://howlongtobeat.com";
/// Where the search lives today; it moves now and then (it was /api/bleed until October 2026).
const HLTB_PATH: &str = "/api/search/site";

struct Hltb {
    path: String,
    token: Option<String>,
    /// the path was looked up in the site's scripts already this round
    rediscovered: bool,
}

fn hltb_get(url: &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    agent().get(url).header("Referer", &format!("{HLTB}/")).header("Origin", HLTB).call()
}

impl Hltb {
    fn new() -> Hltb {
        let path = std::fs::read_to_string(paths::data_dir().join("hltb-path.txt")).ok().map(|s| s.trim().to_string()).filter(|s| s.starts_with("/api/"));
        Hltb { path: path.unwrap_or_else(|| HLTB_PATH.into()), token: None, rediscovered: false }
    }

    fn token(&mut self) -> Result<String, Option<u16>> {
        if let Some(t) = &self.token {
            return Ok(t.clone());
        }
        let url = format!("{HLTB}{}/init?t={}", self.path, util::now_secs() * 1000);
        let mut r = hltb_get(&url).map_err(|e| status_of(&e))?;
        let v: serde_json::Value = r.body_mut().read_json().map_err(|_| None)?;
        let t = v["token"].as_str().filter(|t| !t.is_empty()).ok_or(None)?.to_string();
        self.token = Some(t.clone());
        Ok(t)
    }

    fn post(&mut self, name: &str) -> Result<serde_json::Value, Option<u16>> {
        let token = self.token()?;
        let body = search_body(&query(name));
        let url = format!("{HLTB}{}", self.path);
        let mut r = agent()
            .post(&url)
            .header("Referer", &format!("{HLTB}/"))
            .header("Origin", HLTB)
            .header("Accept", "*/*")
            .header("x-auth-token", &token)
            .send_json(&body)
            .map_err(|e| status_of(&e))?;
        r.body_mut().read_json().map_err(|_| None)
    }

    fn search(&mut self, name: &str) -> Ask<Beat> {
        let mut tries = 0;
        loop {
            tries += 1;
            match self.post(name) {
                Ok(v) => {
                    let Some(data) = v["data"].as_array() else { return Ask::Failed };
                    return pick_hltb(name, data).map_or(Ask::Missing, Ask::Found);
                }
                Err(Some(429)) => return Ask::Slow,
                // an old token: a new one, once
                Err(Some(401 | 403)) if tries == 1 => self.token = None,
                // the search moved: find where in the site's own scripts, once a round
                Err(Some(404)) if tries == 1 && !self.rediscovered => {
                    self.rediscovered = true;
                    self.token = None;
                    match discover_path() {
                        Some(p) if p != self.path => {
                            paths::log_line("app", &format!("howlongtobeat: search moved to {p}"));
                            let _ = std::fs::write(paths::data_dir().join("hltb-path.txt"), &p);
                            self.path = p;
                        }
                        _ => return Ask::Failed,
                    }
                }
                Err(_) => return Ask::Failed,
            }
        }
    }
}

fn search_body(q: &str) -> serde_json::Value {
    let any = || serde_json::json!({ "mode": "include", "values": [] });
    serde_json::json!({
        "searchType": "games",
        "searchTerms": q.split_whitespace().collect::<Vec<_>>(),
        "searchPage": 1,
        "size": 10,
        "searchOptions": {
            "games": {
                "userId": 0,
                "platform": any(),
                "sortCategory": "popular",
                "rangeCategory": "main",
                "rangeTime": { "min": null, "max": null },
                "gameplay": { "perspective": any(), "flow": any(), "genre": any() },
                "year": any(),
                "modifier": ""
            },
            "users": { "sortCategory": "postcount" },
            "lists": { "sortCategory": "follows" },
            "filter": "",
            "sort": 0,
            "randomizer": 0
        },
        "useCache": true
    })
}

pub fn pick_hltb(name: &str, data: &[serde_json::Value]) -> Option<Beat> {
    let i = best_match(
        name,
        data.iter().map(|g| {
            let mut names = vec![g["game_name"].as_str().unwrap_or("")];
            names.extend(g["game_alias"].as_str().unwrap_or("").split(',').map(str::trim));
            names
        }),
    )?;
    let min = |k: &str| (data[i][k].as_u64().unwrap_or(0) as f64 / 60.0).round() as u32;
    let b = Beat { main: min("comp_main"), plus: min("comp_plus"), all: min("comp_100") };
    (b.main + b.plus + b.all > 0).then_some(b)
}

/// The search path, read from the scripts of HowLongToBeat's own home page (they fetch the token from
/// `<path>/init?t=...`).
fn discover_path() -> Option<String> {
    let html = hltb_get(&format!("{HLTB}/")).ok()?.body_mut().read_to_string().ok()?;
    for chunk in script_chunks(&html).into_iter().take(60) {
        let Ok(mut r) = hltb_get(&format!("{HLTB}{chunk}")) else { continue };
        let Ok(js) = r.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string() else { continue };
        if let Some(p) = find_init_path(&js) {
            return Some(p);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

pub fn script_chunks(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in html.match_indices("/_next/static/chunks/") {
        let rest = &html[i..];
        let end = rest.find(['"', '\'']).unwrap_or(rest.len());
        let c = &rest[..end];
        if c.ends_with(".js") && !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    }
    out
}

pub fn find_init_path(js: &str) -> Option<String> {
    for (i, _) in js.match_indices("/init?t=") {
        let before = &js[..i];
        let start = before.rfind(['"', '\'', '`'])?;
        let p = &before[start + 1..];
        if p.starts_with("/api/") && p.len() < 80 && p.chars().all(|c| c.is_ascii_alphanumeric() || "/_-".contains(c)) {
            return Some(p.to_string());
        }
    }
    None
}

// ---------------------------------------------------------------- worker

static RUNNING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
static SLOW: Mutex<(bool, bool)> = Mutex::new((false, false));

/// Asks what is missing or old, one game at a time. Called at start and when games are added; a call while a round
/// runs makes it look again at the end.
pub fn start_worker(app: AppHandle, st: Arc<AppState>) {
    if st.opts.hidden() {
        return;
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    std::thread::spawn(move || {
        loop {
            AGAIN.store(false, Ordering::SeqCst);
            round(&app, &st);
            if !AGAIN.load(Ordering::SeqCst) {
                break;
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

fn round(app: &AppHandle, st: &AppState) {
    let now = util::now_secs();
    let games: Vec<Game> = st.snap.read().unwrap().games.clone();
    let todo: Vec<Game> = {
        let have = st.ratings.read().unwrap();
        games
            .into_iter()
            // Claude Code's games are on neither site: a match by name would be another game's score
            .filter(|g| g.source != Some(acervo_core::model::Source::Claude))
            .filter(|g| {
                let r = have.get(&g.id).cloned().unwrap_or_default();
                due(r.score_at, r.score.is_some(), now) || due(r.beat_at, r.beat.is_some(), now)
            })
            .collect()
    };
    if todo.is_empty() {
        return;
    }
    let mut hltb = Hltb::new();
    let (mut done, mut failures) = (0, 0);
    for g in todo {
        let mut r = st.ratings.read().unwrap().get(&g.id).cloned().unwrap_or_default();
        let before = r.clone();
        let (mut slow_mc, mut slow_hltb) = *SLOW.lock().unwrap();
        let mut failed = false;

        if due(r.score_at, r.score.is_some(), now) {
            let mut got = None;
            if let Some(appid) = g.steam_appid {
                match steam_score(appid) {
                    Ask::Found(s) => got = Some((s, "steam")),
                    Ask::Missing => {}
                    Ask::Failed | Ask::Slow => failed = true,
                }
                std::thread::sleep(PAUSE);
            }
            if got.is_none() && !failed && !slow_mc {
                match metacritic_score(&g.name) {
                    Ask::Found(s) => got = Some((s, "metacritic")),
                    Ask::Missing => {}
                    Ask::Failed => failed = true,
                    Ask::Slow => {
                        slow_mc = true;
                        failed = true;
                        paths::log_line("app", "metacritic: asked to slow down; trying again next start");
                    }
                }
                std::thread::sleep(PAUSE);
            }
            if !failed {
                r.score = got.map(|(s, _)| s);
                r.score_from = got.map(|(_, f)| f.to_string()).unwrap_or_default();
                r.score_at = now;
            }
        }

        if due(r.beat_at, r.beat.is_some(), now) && !slow_hltb {
            match hltb.search(&g.name) {
                Ask::Found(b) => {
                    r.beat = Some(b);
                    r.beat_at = now;
                }
                Ask::Missing => {
                    r.beat = None;
                    r.beat_at = now;
                }
                Ask::Failed => failed = true,
                Ask::Slow => {
                    slow_hltb = true;
                    failed = true;
                    paths::log_line("app", "howlongtobeat: asked to slow down; trying again next start");
                }
            }
            std::thread::sleep(PAUSE);
        }
        *SLOW.lock().unwrap() = (slow_mc, slow_hltb);

        if r != before {
            save(&g.id, &r);
            st.ratings.write().unwrap().insert(g.id.clone(), r);
            done += 1;
            if done % 10 == 0 {
                let _ = app.emit("games", st.views());
            }
        }
        failures = if failed { failures + 1 } else { 0 };
        if failures >= 5 || (slow_mc && slow_hltb) {
            paths::log_line("app", "ratings: the sites did not answer; trying again next start");
            break;
        }
    }
    if done > 0 {
        paths::log_line("app", &format!("ratings: {done} games updated"));
        let _ = app.emit("games", st.views());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names() {
        assert_eq!(norm("CAVERNA FALSA™"), "caverna falsa");
        assert_eq!(norm("Ponte-Rio 2"), "ponte rio 2");
        assert_eq!(norm("Super Caverna (USA) [!]"), "super caverna");
        assert_eq!(norm("Ponte & Rio"), "ponte and rio");
        let cands = || vec![vec!["Caverna Falsa 2"], vec!["Caverna Falsa", "Caverna: Edição Extra"], vec!["Rio de Teste"]].into_iter();
        assert_eq!(best_match("Caverna Falsa™", cands()), Some(1));
        assert_eq!(best_match("Caverna Falsa 2", cands()), Some(0));
        assert_eq!(best_match("Rio de Teste: Definitive Edition", cands()), Some(2));
        // nothing close enough: no guess
        assert_eq!(best_match("Caverna", cands()), None);
        assert_eq!(best_match("Caverna Falsa 3", cands()), None);
    }

    #[test]
    fn picks() {
        let hltb = [
            json!({"game_name": "Caverna Falsa: Expansão", "game_alias": "", "comp_main": 3600, "comp_plus": 0, "comp_100": 0}),
            json!({"game_name": "Caverna Falsa", "game_alias": "Caverna Velha, Caverna Antiga", "comp_main": 97151, "comp_plus": 149902, "comp_100": 236398}),
        ];
        assert_eq!(pick_hltb("Caverna Falsa", &hltb), Some(Beat { main: 1619, plus: 2498, all: 3940 }));
        assert_eq!(pick_hltb("Caverna Antiga", &hltb).map(|b| b.main), Some(1619));
        let empty = [json!({"game_name": "Rio", "game_alias": "", "comp_main": 0, "comp_plus": 0, "comp_100": 0})];
        assert_eq!(pick_hltb("Rio", &empty), None);

        let mc = [json!({"title": "Rio de Teste II", "criticScoreSummary": {"score": 95}}), json!({"title": "Rio de Teste", "criticScoreSummary": {"score": 93}}), json!({"title": "Ponte", "criticScoreSummary": {"score": null}})];
        assert_eq!(pick_metacritic("Rio de Teste", &mc), Some(93));
        assert_eq!(pick_metacritic("Ponte", &mc), None);
    }

    #[test]
    fn finds_the_search_path() {
        let html = r#"<script src="/_next/static/chunks/pages/_app-abc.js" defer></script><script src='/_next/static/chunks/main-1.js'></script><script src="/_next/static/chunks/main-1.js"></script>"#;
        assert_eq!(script_chunks(html), ["/_next/static/chunks/pages/_app-abc.js", "/_next/static/chunks/main-1.js"]);
        let js = r#"x.get("/api/other"),fetch(`/api/search/site/init?t=${Date.now()}`)"#;
        assert_eq!(find_init_path(js).as_deref(), Some("/api/search/site"));
        assert_eq!(find_init_path(r#"fetch("/static/init?t=1")"#), None);
    }

    #[test]
    fn old_file_reads() {
        let r: Ratings = serde_json::from_str(r#"{"score": 90}"#).unwrap();
        assert_eq!((r.score, r.beat, r.score_at), (Some(90), None, 0));
        assert!(due(0, false, 1000));
        assert!(!due(1000, true, 1000 + FOUND_SECS - 1));
        assert!(due(1000, false, 1000 + MISSING_SECS + 1));
    }

    /// Asks the real sites for one well-known game. Not run by default: `cargo test -p acervo -- --ignored live`.
    #[test]
    #[ignore]
    fn live() {
        let mut h = Hltb::new();
        match h.search("Hades") {
            Ask::Found(b) => assert!(b.main > 600 && b.main < 6000, "{b:?}"),
            _ => panic!("howlongtobeat did not answer"),
        }
        assert!(matches!(metacritic_score("Hades"), Ask::Found(90..=99)));
        assert!(matches!(steam_score(1145360), Ask::Found(90..=99)));
        assert_eq!(discover_path().as_deref(), Some(HLTB_PATH));
    }
}
