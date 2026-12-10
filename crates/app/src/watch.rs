//! Following the stores without scanning: Windows tells us when a file changes in the folders the stores keep their
//! manifests in (and in the app's own data folder, where the tray writes live.json). Changes are gathered for a
//! moment, then only what changed is reread.

use crate::state::AppState;
use acervo_core::{library, paths};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

enum Msg {
    Paths(Vec<PathBuf>),
    Rewatch,
}

static TX: Mutex<Option<mpsc::Sender<Msg>>> = Mutex::new(None);

/// Rereads the stores (only changed files unless `force`), saves and tells the page when something changed.
pub fn refresh_now(app: &AppHandle, st: &AppState, force: bool) {
    let settings = st.settings.lock().unwrap().clone();
    let prev = st.snap.read().unwrap().clone();
    let (snap, rep) = library::refresh(&prev, &settings, force || prev.games.is_empty());
    paths::log_line("app", &format!("library check {:.1} ms, changed: {}", rep.ms, rep.changed));
    if rep.changed {
        let _ = library::save(&snap);
        let new_ids: Vec<String> = snap.games.iter().filter(|g| !prev.games.iter().any(|p| p.id == g.id)).map(|g| g.id.clone()).collect();
        *st.snap.write().unwrap() = snap;
        let added = !new_ids.is_empty();
        st.art.enqueue(new_ids);
        let _ = app.emit("games", st.views());
        if added && !st.opts.is_bench() {
            use tauri::Manager;
            crate::ratings::start_worker(app.clone(), app.state::<Arc<AppState>>().inner().clone());
        }
    }
}

/// The settings changed which folders matter ("Outros" folders): watch the new set.
pub fn rewatch() {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(Msg::Rewatch);
    }
}

fn watch_set(st: &AppState) -> Vec<PathBuf> {
    let settings = st.settings.lock().unwrap().clone();
    let mut dirs = library::watch_dirs(&settings);
    dirs.push(paths::data_dir());
    dirs.sort();
    dirs.dedup();
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

fn make_watcher(tx: mpsc::Sender<Msg>, dirs: &[PathBuf]) -> Option<RecommendedWatcher> {
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            let _ = tx.send(Msg::Paths(ev.paths));
        }
    })
    .map_err(|e| paths::log_line("app", &format!("file notifications unavailable: {e}")))
    .ok()?;
    for d in dirs {
        if let Err(e) = w.watch(d, RecursiveMode::NonRecursive) {
            paths::log_line("app", &format!("not watching {}: {e}", d.display()));
        }
    }
    Some(w)
}

pub fn start(app: AppHandle, st: Arc<AppState>) {
    let (tx, rx) = mpsc::channel::<Msg>();
    *TX.lock().unwrap() = Some(tx.clone());
    std::thread::spawn(move || {
        let mut watcher = make_watcher(tx.clone(), &watch_set(&st));
        let data = paths::data_dir();
        let live = paths::live_file();
        let lib = paths::library_file();
        loop {
            let Ok(first) = rx.recv() else { return };
            let mut batch = vec![first];
            // gather what arrives together (a store writes several files when it installs a game)
            let until = Instant::now() + Duration::from_millis(600);
            while let Ok(m) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                batch.push(m);
            }
            let (mut stores, mut live_changed, mut lib_changed, mut rewatch) = (false, false, false, false);
            for m in batch {
                match m {
                    Msg::Rewatch => {
                        rewatch = true;
                        stores = true;
                    }
                    Msg::Paths(ps) => {
                        for p in ps {
                            if p == live {
                                live_changed = true;
                            } else if p == lib {
                                lib_changed = true;
                            } else if p.parent() == Some(data.as_path()) || p.starts_with(&data) {
                                // our own database, logs, art: not a store change
                            } else {
                                stores = true;
                            }
                        }
                    }
                }
            }
            if rewatch {
                drop(watcher.take());
                watcher = make_watcher(tx.clone(), &watch_set(&st));
            }
            if stores {
                refresh_now(&app, &st, false);
            } else if lib_changed {
                // the tray saved a newer library (it found a game when it opened)
                if let Some(snap) = library::load() {
                    let newer = snap.updated > st.snap.read().unwrap().updated;
                    if newer {
                        *st.snap.write().unwrap() = snap;
                        let _ = app.emit("games", st.views());
                    }
                }
            }
            if live_changed && st.reload_live() {
                let _ = app.emit("games", st.views());
            } else if live_changed {
                // a session ended or the minute tick: hours moved
                let running = st.live.lock().unwrap().running.clone();
                if !running.is_empty() {
                    let _ = app.emit("games", st.views());
                }
            }
        }
    });
}
