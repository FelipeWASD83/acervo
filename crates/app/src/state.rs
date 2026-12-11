//! Everything the window shows, kept in memory: the library, the settings, the hours database and what the tray
//! watcher says is running now. `views()` turns it into the list the page draws.

use crate::cli::Opts;
use acervo_core::db::{Collection, Db, Meta, Session};
use acervo_core::library::{self, Snapshot};
use acervo_core::model::Game;
use acervo_core::settings::Settings;
use acervo_core::{hours, paths, util};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, RwLock};

#[derive(Default, Clone)]
pub struct Live {
    /// game id -> unix time the current session began
    pub running: HashMap<String, i64>,
}

pub struct AppState {
    pub snap: RwLock<Snapshot>,
    pub settings: Mutex<Settings>,
    pub db: Mutex<Option<Db>>,
    pub live: Mutex<Live>,
    pub art: crate::art::ArtStore,
    pub opts: Opts,
    pub started: std::time::Instant,
    pub window_ready: std::sync::atomic::AtomicBool,
    /// Steam genres by game id, in the page's language (see details.rs).
    pub genres: RwLock<HashMap<String, Vec<String>>>,
    pub genre_round: AtomicU64,
    /// Files picked in the add/edit sheet, by token: the page only ever sends the token back, never a path.
    pub picked: Mutex<HashMap<String, std::path::PathBuf>>,
    /// Hours to beat and critics' score by game id (see ratings.rs).
    pub ratings: RwLock<HashMap<String, crate::ratings::Ratings>>,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ArtView {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub id: String,
    pub name: String,
    pub source: &'static str,
    pub platform: Option<String>,
    pub size_bytes: Option<u64>,
    pub install_dir: Option<String>,
    pub minutes: i64,
    pub last_played: Option<i64>,
    pub favorite: bool,
    pub hidden: bool,
    pub collections: Vec<i64>,
    pub genres: Vec<String>,
    /// Metacritic score, 1 to 100
    pub score: Option<u8>,
    /// hours to beat, in minutes
    pub beat: Option<crate::ratings::Beat>,
    pub running: bool,
    /// frame rate the watcher measured over the sessions
    pub fps: Option<FpsView>,
    pub exe_guessed: bool,
    pub exe: Option<String>,
    pub art: ArtView,
    pub color: Option<String>,
    pub sort_name: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FpsView {
    pub avg: f64,
    pub low1: f64,
    /// sessions that count (long enough)
    pub sessions: usize,
    /// the last of them
    pub last: f64,
}

fn fps_view(list: &[(i64, acervo_core::fps::FpsSummary)]) -> Option<FpsView> {
    let all: Vec<acervo_core::fps::FpsSummary> = list.iter().map(|(_, f)| *f).filter(|f| f.secs >= acervo_core::fps::MIN_SECS).collect();
    let c = acervo_core::fps::combine(&all)?;
    Some(FpsView { avg: c.avg, low1: c.low1, sessions: all.len(), last: all.last()?.avg })
}

impl AppState {
    fn fps_all(&self) -> HashMap<String, Vec<(i64, acervo_core::fps::FpsSummary)>> {
        self.db.lock().unwrap().as_ref().and_then(|d| d.fps_all().ok()).unwrap_or_default()
    }

    pub fn load(opts: Opts) -> AppState {
        let snap = library::load().unwrap_or_default();
        let settings = Settings::load();
        crate::art::set_prefer(&settings.sgdb_prefer);
        // the SteamGridDB picker's downloads are only for the open sheet: what was not saved goes away on the next start
        std::thread::spawn(|| {
            let _ = std::fs::remove_dir_all(acervo_core::paths::art_dir().join(crate::commands::SGDB_PICK));
        });
        let genres = crate::details::load_genres(&snap.games, crate::details::is_pt(&settings.language));
        let ratings = crate::ratings::load_all(&snap.games);
        let db = Db::open().map_err(|e| paths::log_line("app", &format!("hours database did not open: {e}"))).ok();
        let st = AppState {
            snap: RwLock::new(snap),
            settings: Mutex::new(settings),
            db: Mutex::new(db),
            live: Mutex::new(Live::default()),
            art: crate::art::ArtStore::load(),
            opts,
            started: std::time::Instant::now(),
            window_ready: Default::default(),
            genres: RwLock::new(genres),
            genre_round: AtomicU64::new(0),
            picked: Mutex::new(HashMap::new()),
            ratings: RwLock::new(ratings),
        };
        st.reload_live();
        st
    }

    /// Reads live.json, written by the tray watcher. Trusted only while the tray keeps it fresh (it rewrites the file
    /// every minute and whenever a game opens or closes).
    pub fn reload_live(&self) -> bool {
        let mut live = Live::default();
        if let Some(v) = util::read_json::<serde_json::Value>(&paths::live_file()) {
            let fresh = v["updated"].as_i64().is_some_and(|t| util::now_secs() - t < 150);
            if fresh {
                for r in v["running"].as_array().into_iter().flatten() {
                    if let (Some(id), Some(since)) = (r["id"].as_str(), r["since"].as_i64()) {
                        live.running.insert(id.to_string(), since);
                    }
                }
            }
        }
        let mut cur = self.live.lock().unwrap();
        let changed = cur.running != live.running;
        *cur = live;
        changed
    }

    pub fn meta_all(&self) -> HashMap<String, Meta> {
        self.db.lock().unwrap().as_ref().and_then(|d| d.meta_all().ok()).unwrap_or_default()
    }

    pub fn meta(&self, id: &str) -> Meta {
        self.db.lock().unwrap().as_ref().and_then(|d| d.meta(id).ok()).unwrap_or_default()
    }

    pub fn collections(&self) -> Vec<Collection> {
        self.db.lock().unwrap().as_ref().and_then(|d| d.collections().ok()).unwrap_or_default()
    }

    fn memberships(&self) -> HashMap<String, Vec<i64>> {
        let mut m: HashMap<String, Vec<i64>> = HashMap::new();
        for c in self.collections() {
            for g in c.games {
                m.entry(g).or_default().push(c.id);
            }
        }
        m
    }

    pub fn with_db<T>(&self, f: impl FnOnce(&Db) -> rusqlite_result::Result<T>) -> Result<T, String> {
        let g = self.db.lock().unwrap();
        let db = g.as_ref().ok_or("hours database is not open")?;
        f(db).map_err(|e| e.to_string())
    }

    pub fn game(&self, id: &str) -> Option<Game> {
        self.snap.read().unwrap().games.iter().find(|g| g.id == id).cloned()
    }

    pub fn views(&self) -> Vec<GameView> {
        let sessions: Vec<Session> = self.db.lock().unwrap().as_ref().and_then(|d| d.sessions().ok()).unwrap_or_default();
        let mut by_game: HashMap<&str, Vec<&Session>> = HashMap::new();
        for s in &sessions {
            by_game.entry(s.game_id.as_str()).or_default().push(s);
        }
        let meta = self.meta_all();
        let fps = self.fps_all();
        let colls = self.memberships();
        let live = self.live.lock().unwrap().clone();
        let now = util::now_secs();
        let snap = self.snap.read().unwrap();
        crate::art::batch(|| {
            snap.games
                .iter()
                .map(|g| {
                    let m = meta.get(&g.id).cloned().unwrap_or_default();
                    let running = live.running.contains_key(&g.id);
                    let st = hours::stats(g, by_game.get(g.id.as_str()).map(|v| v.as_slice()).unwrap_or(&[]), running, now);
                    let f = fps.get(&g.id).and_then(|l| fps_view(l));
                    self.view_of(g, &m, running, st, colls.get(&g.id).cloned().unwrap_or_default(), f)
                })
                .collect()
        })
    }

    pub fn view(&self, id: &str) -> Option<GameView> {
        let g = self.game(id)?;
        let sessions: Vec<Session> = self.db.lock().unwrap().as_ref().and_then(|d| d.sessions().ok()).unwrap_or_default();
        let mine: Vec<&Session> = sessions.iter().filter(|s| s.game_id == id).collect();
        let running = self.live.lock().unwrap().running.contains_key(id);
        let st = hours::stats(&g, &mine, running, util::now_secs());
        let colls = self.memberships().remove(id).unwrap_or_default();
        let f = self.fps_all().get(id).and_then(|l| fps_view(l));
        Some(self.view_of(&g, &self.meta(id), running, st, colls, f))
    }

    fn view_of(&self, g: &Game, m: &Meta, running: bool, st: hours::PlayStats, collections: Vec<i64>, fps: Option<FpsView>) -> GameView {
        let (art, color) = self.art.view(g, m);
        GameView {
            id: g.id.clone(),
            name: g.name.clone(),
            source: g.source.map(|s| s.key()).unwrap_or("other"),
            platform: g.platform.clone(),
            size_bytes: g.size_bytes,
            install_dir: g.install_dir.clone(),
            minutes: st.minutes,
            last_played: st.last_played,
            favorite: m.favorite,
            hidden: m.hidden,
            collections,
            genres: self.genres.read().unwrap().get(&g.id).cloned().unwrap_or_default(),
            score: self.ratings.read().unwrap().get(&g.id).and_then(|r| r.score),
            beat: self.ratings.read().unwrap().get(&g.id).and_then(|r| r.beat),
            running,
            fps,
            exe_guessed: g.exe_guessed,
            exe: m.exe.clone(),
            art,
            color,
            sort_name: util::sort_key(&g.name),
        }
    }

    /// Window size and every setting on disk before the process ends (closing the window, or closing after Play).
    pub fn save_on_exit(&self, w: &tauri::Window) {
        self.remember_window(w);
        if !self.opts.is_test() {
            let _ = self.settings.lock().unwrap().save();
        }
    }

    pub fn remember_window(&self, w: &tauri::Window) {
        if self.opts.is_test() {
            return;
        }
        let maximized = w.is_maximized().unwrap_or(false);
        let mut s = self.settings.lock().unwrap();
        s.maximized = maximized;
        if !maximized && !w.is_minimized().unwrap_or(false) {
            if let (Ok(size), Ok(scale)) = (w.inner_size(), w.scale_factor()) {
                let l = size.to_logical::<f64>(scale);
                if l.width >= 1000.0 && l.height >= 640.0 {
                    s.width = l.width.round();
                    s.height = l.height.round();
                }
            }
        }
    }
}

/// rusqlite is a dependency of the core crate; its Result type is reached through the core's re-export.
pub mod rusqlite_result {
    pub type Result<T> = std::result::Result<T, acervo_core::db::DbError>;
}
