//! "Close Acervo when a game starts" (Settings, on by default). After Play the window waits until the tray watcher sees
//! the game (live.json lists it), then saves what is pending and the process ends, WebView2 with it: a hidden window
//! would keep ~500 MB. A launch that never shows up (a store updating the game first, a login screen) leaves the
//! window open and the page says why. The watcher is not touched: it keeps counting as always.

use crate::state::AppState;
use crate::system;
use acervo_core::{paths, util};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// How long the window waits for the game to appear (ACERVO_LAUNCH_WAIT, in seconds, shortens it for the tests).
fn wait_time() -> Duration {
    let secs = std::env::var("ACERVO_LAUNCH_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    Duration::from_secs(secs)
}

/// The latest Play: an older wait stops when a newer one starts.
static ROUND: AtomicU64 = AtomicU64::new(0);
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Starts waiting for the game just launched.
pub fn wait_for(app: AppHandle, st: Arc<AppState>, id: String) {
    let round = ROUND.fetch_add(1, Ordering::SeqCst) + 1;
    if !st.opts.hidden() {
        // the watcher is what tells that the game is up
        system::ensure_tray();
    }
    let started = Instant::now();
    std::thread::spawn(move || {
        let until = started + wait_time();
        loop {
            if ROUND.load(Ordering::SeqCst) != round || QUITTING.load(Ordering::SeqCst) {
                return;
            }
            if is_running(&id) {
                paths::log_line("app", &format!("closing: {id} is running ({:.1} s after Play)", started.elapsed().as_secs_f64()));
                let _ = app.emit("closing", &id);
                // the page saves what it still holds and calls close_app; if it does not answer, close anyway
                std::thread::sleep(Duration::from_secs(3));
                quit(&app, &st);
                return;
            }
            if Instant::now() >= until {
                paths::log_line("app", &format!("{id} did not show up in {} s: the window stays open", wait_time().as_secs()));
                let _ = app.emit("launch-timeout", serde_json::json!({ "id": id, "secs": wait_time().as_secs() }));
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// The watcher of this data folder is running and lists the game as open.
fn is_running(id: &str) -> bool {
    let Some(v) = util::read_json::<serde_json::Value>(&paths::live_file()) else { return false };
    let listed = v["running"].as_array().into_iter().flatten().any(|r| r["id"].as_str() == Some(id));
    listed && system::tray_running()
}

/// Saves the window size and the settings, then ends the process (once).
pub fn quit(app: &AppHandle, st: &AppState) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        st.save_on_exit(&w.as_ref().window());
    }
    if let (Some(id), Some(dir)) = (&st.opts.play_test, &st.opts.out) {
        // the Play test: proof that the window closed by itself
        let _ = std::fs::create_dir_all(dir);
        let v = serde_json::json!({ "result": "closed", "game": id, "ms": st.started.elapsed().as_millis() as u64 });
        let _ = std::fs::write(dir.join("closed.json"), v.to_string());
    }
    paths::log_line("app", "closed after Play");
    app.exit(0);
}
