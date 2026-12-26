//! Hidden test runs (--shots, --bench, --play-test): the same walk as the WebView build's ui/test.js, with the same
//! photo names and report fields. The script runs on its own thread and hands each step to the window thread; the
//! window is off every monitor. --plan writes what Play would run for each game, without opening anything.

use crate::app::{App, Scroll, View};
use crate::state::AppState;
use acervo_core::library;
use acervo_core::settings::Settings;
use serde_json::{json, Map, Value};
use tauri::Manager;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// What the window thread keeps for the script.
#[derive(Default)]
pub struct Test {
    pub ready_ms: f64,
    pub played: Option<Result<bool, String>>,
    pub timeout: bool,
    pub notes: Map<String, Value>,
    pub saved: Vec<String>,
    /// scroll position at every animation tick (seconds since start, y), while the wheel test records
    pub trace: Option<(Instant, Vec<(f64, f32)>)>,
}

impl Test {
    pub fn played(&mut self, r: Result<bool, String>) {
        self.played = Some(r);
    }
    pub fn timed_out(&mut self) {
        self.timeout = true;
    }
    pub fn wants_ticks(&self) -> bool {
        false
    }
    pub fn note(&mut self, k: &str, v: Value) {
        self.notes.insert(k.to_string(), v);
    }
    pub fn traced(&mut self, y: f32) {
        if let Some((t0, v)) = self.trace.as_mut() {
            v.push((t0.elapsed().as_secs_f64(), y));
        }
    }
    pub fn saved(&mut self, id: &str) {
        self.saved.push(id.to_string());
    }
}

/// One line per game: id, source, and the command (or address) Play would use. Opens nothing.
pub fn write_plans(out: &Path) -> i32 {
    let prev = library::load().unwrap_or_default();
    let (snap, _) = library::refresh(&prev, &Settings::load(), prev.games.is_empty());
    let db = acervo_core::db::Db::open().ok();
    let mut text = String::new();
    for g in &snap.games {
        let exe = db.as_ref().and_then(|d| d.meta(&g.id).ok()).and_then(|m| m.exe);
        let line = match acervo_core::launch::plan(g, exe.as_deref()) {
            Ok(p) => p.display(),
            Err(e) => format!("ERROR {e}"),
        };
        text.push_str(&format!("{}\t{}\t{}\n", g.id, g.source.map(|s| s.key()).unwrap_or("?"), line));
    }
    match std::fs::write(out, text) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

/// Runs `f` on the window thread and waits for its result.
fn ui<T: Send + 'static>(f: impl FnOnce(&mut App) -> T + Send + 'static) -> T {
    let (tx, rx) = channel();
    crate::win::post(Box::new(move |a: &mut App| {
        let _ = tx.send(f(a));
    }));
    rx.recv().expect("window thread")
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

struct Run {
    out: PathBuf,
    report: Map<String, Value>,
    shots: Vec<Value>,
    errors: Vec<Value>,
}

impl Run {
    /// Waits for the pictures on screen and the transitions, then photographs the window.
    fn shot(&mut self, name: &str) {
        acervo_core::paths::log_line("test", &format!("shot {name}"));
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end && ui(|a| a.images.busy()) {
            sleep(100);
        }
        sleep(450);
        let path = self.out.join(format!("{name}.png"));
        let p2 = path.clone();
        match ui(move |a| {
            a.render();
            let hwnd = a.hwnd;
            let d3d = a.g.d3d.clone();
            crate::gfx::capture(hwnd, &d3d, &p2, &|| {
                crate::win::pump_once();
            })
        }) {
            Ok(()) => self.shots.push(Value::String(path.to_string_lossy().into_owned())),
            Err(e) => {
                acervo_core::paths::log_line("test", &format!("shot {name} failed: {e}"));
                self.errors.push(Value::String(format!("{name}: {e}")))
            }
        }
    }
}

/// Starts the script for the mode; the window is already up.
pub fn start(mode: &'static str, out: PathBuf, bench_s: u64, play_id: Option<String>) {
    std::thread::Builder::new()
        .name("acervo-test".into())
        .spawn(move || {
            acervo_core::paths::log_line("test", "script started");
            // the first screen
            let t0 = Instant::now();
            while !ui(|a| a.ready) && t0.elapsed() < Duration::from_secs(30) {
                sleep(50);
            }
            sleep(300);
            let mut run = Run { out: out.clone(), report: Map::new(), shots: Vec::new(), errors: Vec::new() };
            run.report.insert("mode".into(), json!(mode));
            let (ready, games) = ui(|a| (a.test.as_ref().map(|t| t.ready_ms).unwrap_or(0.0), a.games.len()));
            run.report.insert("readyMs".into(), json!(ready));
            run.report.insert("games".into(), json!(games));
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match mode {
                "shots" => shots(&mut run),
                "bench" => bench(&mut run, bench_s),
                "play" => play(&mut run, play_id.unwrap_or_default()),
                _ => {}
            }));
            if let Err(e) = &r {
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                acervo_core::paths::log_line("test", &format!("panic: {msg}"));
                run.errors.push(json!(format!("the test script panicked: {msg}")));
            }
            let notes = ui(|a| a.test.as_ref().map(|t| t.notes.clone()).unwrap_or_default());
            for (k, v) in notes {
                run.report.entry(k).or_insert(v);
            }
            let size = ui(|a| (a.w, a.h, a.g.scale()));
            run.report.insert("size".into(), json!([size.0, size.1, size.2]));
            run.report.insert("shots".into(), Value::Array(run.shots.clone()));
            run.report.insert("errors".into(), Value::Array(run.errors.clone()));
            let _ = std::fs::create_dir_all(&out);
            let _ = std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&Value::Object(run.report)).unwrap_or_default());
            ui(|a| {
                a.st.save_settings_now();
                crate::win::effect(crate::win::Effect::Exit(0));
            });
        })
        .expect("test thread");
}

fn lib_shot(run: &mut Run, name: &str, set: impl FnOnce(&mut App) + Send + 'static) {
    ui(move |a| {
        a.show = "all".into();
        a.store.clear();
        a.genre.clear();
        a.collection = 0;
        a.lib_view = "grid".into();
        set(a);
        if a.view != View::Library {
            a.show(View::Library, false);
        }
        a.scroll = Scroll::default();
        a.render_library();
    });
    run.shot(&format!("4-library-{name}"));
}

fn shots(run: &mut Run) {
    // the featured game: one with background and logo among the recent ones
    let with_art = ui(|a| {
        let recent: Vec<String> = a.recent_games().iter().filter(|g| g.art.hero.is_some() && g.art.logo.is_some()).map(|g| g.id.clone()).collect();
        recent.first().cloned().or_else(|| a.games.iter().find(|g| g.art.hero.is_some()).map(|g| g.id.clone())).or_else(|| a.pick_featured().map(|g| g.id.clone()))
    });
    if let Some(id) = with_art.clone() {
        ui(move |a| a.feature(&id));
    }
    ui(|a| a.show(View::Home, false));
    run.shot("1-home");
    // the island over the bar (what the app sends at 125%: pill 36 css px tall, centered 26 px from the top)
    ui(|a| a.event("bar", json!({ "docked": true, "center": 26, "height": 36 })));
    sleep(400);
    run.shot("1-home-ilha");
    ui(|a| a.event("bar", json!({ "docked": false })));
    sleep(400);
    if let Some(id) = with_art.clone() {
        let i2 = id.clone();
        ui(move |a| {
            a.game_id = Some(i2);
            a.show(View::Game, false);
        });
        sleep(1200);
        run.shot("2-game");
        let i3 = id.clone();
        ui(move |a| a.open_backgrounds(&i3));
        sleep(1500);
        run.shot("3-game-backgrounds");
        ui(|a| a.close_sheet());
        // frame rate: two invented sessions in the test data folder's database (the watcher writes them for real)
        if std::env::var_os("ACERVO_HOME").is_some() {
            let i4 = id.clone();
            let fps = ui(move |a| {
                let now = acervo_core::util::now_secs();
                let put = |sid: i64, avg: f64, low1: f64, secs: f64, at: i64| {
                    let f = acervo_core::fps::FpsSummary { avg, low1, frames: (avg * secs) as u64, secs };
                    let id = i4.clone();
                    a.st.with_db(move |d| d.set_fps(sid, &id, &f, at))
                };
                let r = put(-1, 141.6, 97.2, 3600.0, now - 86_400).and_then(|_| put(-2, 158.3, 112.8, 1800.0, now));
                a.set_games(a.st.views());
                a.render_game();
                r.map(|_| a.game(&i4).and_then(|g| serde_json::to_value(&g.fps).ok())).map_err(|e| e.to_string())
            });
            match fps {
                Ok(v) => {
                    run.report.insert("gameFps".into(), v.unwrap_or(Value::Null));
                    sleep(1200);
                    run.shot("2-game-fps");
                }
                Err(e) => run.errors.push(json!(format!("fps: {e}"))),
            }
        }
    }
    lib_shot(run, "all", |_| {});
    let covers = ui(|a| a.lib_cover_stats());
    run.report.insert("coverImgs".into(), covers);
    let stores: Vec<&'static str> = ui(|a| a.available_stores());
    for s in stores {
        lib_shot(run, s, move |a| a.store = s.to_string());
    }
    for sh in ["favorites", "never", "over10"] {
        lib_shot(run, sh, move |a| a.show = sh.to_string());
    }
    let genres: Vec<String> = ui(|a| a.all_genres());
    run.report.insert("genres".into(), json!(genres));
    if let Some(g0) = genres.first().cloned() {
        let g1 = g0.clone();
        lib_shot(run, "genre", move |a| a.genre = g1);
        let g2 = g0.clone();
        lib_shot(run, "genre-store", move |a| {
            a.genre = g2;
            a.store = "steam".into();
            a.show = "over10".into();
        });
        ui(|a| {
            let r = a.lib_drop_rect("genre");
            a.open_drop("genre", r);
        });
        run.shot("4-library-genre-menu");
        ui(|a| a.close_menu());
    }
    // a narrower window (about 2000 px wide), where the bar has to wrap: the page's zoom 1.72
    let (wpx, hpx, sc) = ui(|a| ((a.w * a.g.scale()) as i32, (a.h * a.g.scale()) as i32, a.g.scale()));
    ui(move |a| a.resize(wpx, hpx, 1.72 * sc));
    lib_shot(run, "narrow", |_| {});
    ui(move |a| a.resize(wpx, hpx, sc));
    lib_shot(run, "list", |a| a.lib_view = "list".into());
    // hours to beat and critics' score (invented in the test data folder; the worker never runs in tests)
    let prev_sort = ui(|a| a.sort.clone());
    lib_shot(run, "score", |a| a.sort = "score".into());
    let badges = ui(|a| a.games_in_view().iter().filter(|g| g.score.is_some_and(|s| s > 0)).count());
    run.report.insert("scoreBadges".into(), json!(badges));
    lib_shot(run, "score-list", |a| {
        a.sort = "score".into();
        a.lib_view = "list".into();
    });
    let order: Vec<u8> = ui(|a| a.games_in_view().iter().map(|g| g.score.unwrap_or(0)).collect());
    let scored = order.iter().filter(|v| **v > 0).count();
    let desc = order.windows(2).all(|w| w[1] <= w[0]);
    run.report.insert("scoreOrder".into(), json!({ "scored": scored, "descending": desc, "first": order.iter().take(5).collect::<Vec<_>>() }));
    run.report.insert("listCells".into(), json!(scored));
    let ps = prev_sort.clone();
    ui(move |a| a.sort = ps);
    let rated = ui(|a| a.games.iter().find(|g| g.beat.as_ref().is_some_and(|b| b.main > 0) && g.score.is_some() && g.art.hero.is_some()).map(|g| g.id.clone()));
    if let Some(id) = rated.or(with_art.clone()) {
        let i2 = id.clone();
        let gr = ui(move |a| a.game(&i2).map(|g| json!({ "score": g.score, "beat": g.beat.as_ref().map(|b| json!({ "main": b.main, "plus": b.plus, "all": b.all })) })));
        run.report.insert("gameRatings".into(), gr.unwrap_or(Value::Null));
        let i3 = id.clone();
        ui(move |a| {
            a.game_id = Some(i3);
            a.show(View::Game, false);
        });
        sleep(1200);
        run.shot("2-game-ratings");
        let i4 = id.clone();
        let rows = ui(move |a| a.game(&i4).map(|g| g.score.is_some() as u32 + g.beat.is_some() as u32).unwrap_or(0));
        run.report.insert("gameRatingRows".into(), json!(rows));
        let i5 = id.clone();
        ui(move |a| {
            a.feature(&i5);
            a.show(View::Home, false);
        });
        sleep(800);
        run.shot("1-home-ratings");
        let i6 = id.clone();
        let facts = ui(move |a| a.game(&i6).map(|g| crate::home::facts(g).iter().map(|f| match f {
            crate::home::Fact::Text(_, s) => s.clone(),
            crate::home::Fact::Score(_) => "Metacritic".to_string(),
        }).collect::<Vec<_>>()).unwrap_or_default());
        run.report.insert("homeFacts".into(), json!(facts));
        let i7 = id.clone();
        let col = ui(move |a| a.game(&i7).and_then(|g| g.score).map(|s| crate::widgets::score_color(s).svg()));
        run.report.insert("homeScoreColor".into(), json!(col));
        ui(|a| a.show(View::Library, false));
    }
    ui(|a| a.cover_size = 264);
    lib_shot(run, "big-covers", |_| {});
    ui(|a| a.cover_size = 176);
    // a throwaway collection with three games, shown and then deleted (test data folder only)
    let three: Vec<String> = ui(|a| a.games.iter().filter(|g| g.art.cover.is_some()).take(3).map(|g| g.id.clone()).collect());
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let made = {
        let three = three.clone();
        ui(move |a| -> Result<i64, String> {
            let st = a.handle.state();
            let shelf = crate::commands::create_collection(st, format!("Teste {stamp}"), three.first().cloned())?;
            let id = serde_json::to_value(&shelf).ok().and_then(|v| v.get("created").and_then(Value::as_i64)).ok_or("no id")?;
            for g in three.iter().skip(1) {
                crate::commands::set_collection(a.handle.state(), id, g.clone(), true)?;
            }
            a.reload_shelf();
            a.set_games(a.st.views());
            Ok(id)
        })
    };
    match made {
        Ok(cid) => {
            lib_shot(run, "collection", move |a| a.collection = cid);
            let first = ui(|a| a.lib.items.first().cloned().map(|id| (id, a.lib.geo)));
            if let Some((id, geo)) = first {
                ui(move |a| {
                    let y = geo.y0 - a.scroll.y + 80.0;
                    a.open_game_menu(&id, geo.x0 + geo.cw / 2.0, y, true);
                });
                run.shot("7-menu");
                ui(|a| a.close_menu());
            }
            ui(|a| a.ask_collection_name(None, None));
            run.shot("8-new-collection");
            ui(|a| a.close_sheet());
            let left = ui(move |a| {
                let _ = crate::commands::delete_collection(a.handle.state(), cid);
                a.reload_shelf();
                a.set_games(a.st.views());
                a.collections.len()
            });
            run.report.insert("collectionsLeft".into(), json!(left));
        }
        Err(e) => run.errors.push(json!(format!("collection: {e}"))),
    }
    ui(|a| a.show(View::Settings, false));
    sleep(600);
    run.shot("5-settings");
    let acc = ui(|a| serde_json::to_value(a.setp.fps).unwrap_or(Value::Null));
    run.report.insert("fpsAccess".into(), acc);
    // the "Outros" game page shows the executable chooser
    if let Some(id) = ui(|a| a.games.iter().find(|g| g.source == "other").map(|g| g.id.clone())) {
        ui(move |a| {
            a.game_id = Some(id);
            a.show(View::Game, false);
        });
        sleep(800);
        run.shot("6-game-other");
    }
    // a game added by hand, with an invented program and invented pictures in the test data folder (never run)
    ui(|a| a.open_manual(None));
    sleep(300);
    run.shot("9-add-empty");
    for k in ["exe", "cover", "hero", "logo", "icon"] {
        acervo_core::paths::log_line("test", &format!("pick {k}"));
        ui(move |a| match crate::commands::test_pick(a.handle.state(), k.to_string()) {
            Ok(p) => {
                let v = serde_json::to_value(p).unwrap_or(Value::Null);
                a.manual_picked(k, &v);
            }
            Err(e) => a.toast(&e, true, 3000),
        });
    }
    run.shot("9-add-filled");
    let before = ui(|a| a.test.as_ref().map(|t| t.saved.len()).unwrap_or(0));
    ui(|a| a.save_manual());
    wait_saved(before);
    sleep(1200);
    let mine = ui(|a| a.games.iter().find(|g| g.source == "manual").map(|g| (g.id.clone(), json!({ "name": g.name, "art": { "cover": g.art.cover.is_some(), "hero": g.art.hero.is_some(), "logo": g.art.logo.is_some(), "icon": g.art.icon.is_some() }, "color": g.color }))));
    run.report.insert("manual".into(), mine.as_ref().map(|m| m.1.clone()).unwrap_or(Value::Null));
    if let Some((mid, _)) = mine {
        run.shot("9-manual-game");
        let m2 = mid.clone();
        ui(move |a| {
            a.feature(&m2);
            a.show(View::Home, false);
        });
        run.shot("9-manual-home");
        lib_shot(run, "manual", |a| a.store = "manual".into());
        let m3 = mid.clone();
        ui(move |a| a.open_manual(Some(m3)));
        run.shot("9-manual-edit");
        // drop the logo and the icon (the icon then comes from the program), and give it arguments
        ui(|a| {
            if let Some(crate::sheets::Sheet { body: crate::sheets::Body::Form(f), .. }) = a.sheet.as_mut() {
                for k in ["logo", "icon"] {
                    f.art.insert(k.to_string(), String::new());
                    f.preview.insert(k.to_string(), None);
                }
            }
            a.fields.insert(crate::app::Fid::ManualName, crate::app::Field::new("Caverna Renomeada", 120));
            a.fields.insert(crate::app::Fid::ManualArgs, crate::app::Field::new("-windowed -path \"X:\\Meus Saves\"", 500));
        });
        let before = ui(|a| a.test.as_ref().map(|t| t.saved.len()).unwrap_or(0));
        ui(|a| a.save_manual());
        wait_saved(before);
        for _ in 0..40 {
            let m4 = mid.clone();
            if ui(move |a| a.game(&m4).is_some_and(|g| g.art.icon.is_some())) {
                break;
            }
            sleep(100);
        }
        let m5 = mid.clone();
        let edited = ui(move |a| {
            let g = a.game(&m5).cloned();
            let info = crate::commands::manual_game(m5.clone()).ok().map(|i| serde_json::to_value(i).unwrap_or(Value::Null)).unwrap_or(Value::Null);
            g.map(|g| json!({ "name": g.name, "logo": g.art.logo.is_some(), "cover": g.art.cover.is_some(), "icon": g.art.icon.is_some(), "ownIcon": info.get("art").and_then(|x| x.get("icon")).is_some_and(|x| !x.is_null()), "args": info.get("args") }))
        });
        run.report.insert("manualEdited".into(), edited.unwrap_or(Value::Null));
        let m6 = mid.clone();
        ui(move |a| a.open_manual(Some(m6)));
        run.shot("9-manual-edit2");
        ui(|a| a.click(crate::app::A::ManualRemove, crate::gfx::R::default()));
        run.shot("9-manual-remove");
        ui(|a| a.click(crate::app::A::Confirm, crate::gfx::R::default()));
        sleep(1200);
        let left = ui(|a| a.games.iter().filter(|g| g.source == "manual").count());
        run.report.insert("manualLeft".into(), json!(left));
    }
    if ui(|a| a.games.iter().any(|g| g.source == "claude")) {
        lib_shot(run, "claude", |a| a.store = "claude".into());
    }
    // own pictures on a store game, then taken off again (the store's come back)
    if let Some((sid, sname)) = ui(|a| a.games.iter().find(|g| g.source == "steam" && g.art.cover.is_some()).map(|g| (g.id.clone(), g.name.clone()))) {
        let s1 = sid.clone();
        ui(move |a| a.open_art(&s1));
        run.shot("9-art-empty");
        for k in ["cover", "hero"] {
            ui(move |a| {
                if let Ok(p) = crate::commands::test_pick(a.handle.state(), k.to_string()) {
                    let v = serde_json::to_value(p).unwrap_or(Value::Null);
                    a.manual_picked(k, &v);
                }
            });
        }
        run.shot("9-art-filled");
        ui(|a| a.save_manual());
        wait_sheet_closed();
        sleep(600);
        let s2 = sid.clone();
        let own = ui(move |a| crate::commands::game_art(a.handle.state(), s2).unwrap_or_default());
        let has = |k: &str| own.get(k).is_some_and(|v| v.is_some());
        run.report.insert("storeArt".into(), json!({ "name": sname, "cover": has("cover"), "hero": has("hero"), "logo": has("logo") }));
        let s3 = sid.clone();
        ui(move |a| {
            a.game_id = Some(s3);
            a.show(View::Game, false);
        });
        sleep(800);
        run.shot("9-art-game");
        let s4 = sid.clone();
        ui(move |a| {
            a.open_art(&s4);
            if let Some(crate::sheets::Sheet { body: crate::sheets::Body::Form(f), .. }) = a.sheet.as_mut() {
                for k in ["cover", "hero"] {
                    f.art.insert(k.to_string(), String::new());
                    f.preview.insert(k.to_string(), None);
                }
            }
            a.save_manual();
        });
        wait_sheet_closed();
        sleep(300);
        let s5 = sid.clone();
        let left = ui(move |a| crate::commands::game_art(a.handle.state(), s5.clone()).unwrap_or_default().values().filter(|v| v.is_some()).count());
        run.report.insert("storeArtLeft".into(), json!(left));
        let s6 = sid.clone();
        run.report.insert("storeCoverBack".into(), json!(ui(move |a| a.game(&s6).is_some_and(|g| g.art.cover.is_some()))));
    }
    sgdb(run);
    clicks(run);
    let no_cover: Vec<String> = ui(|a| a.games.iter().filter(|g| g.art.cover.is_none()).map(|g| g.source.to_string()).collect());
    if let Some(e) = no_cover.first() {
        run.report.insert("example".into(), json!(e));
    }
    run.report.insert("noCover".into(), json!(no_cover));
}

fn wait_saved(before: usize) {
    for _ in 0..100 {
        if ui(move |a| a.test.as_ref().map(|t| t.saved.len()).unwrap_or(0) > before || a.sheet.is_none()) {
            break;
        }
        sleep(50);
    }
}

/// The SteamGridDB options: the picker of a kind inside the art sheet (it asks the site, so with no key in the
/// test folder it only shows the "paste a key" line), the search for another game, a pick that comes back to the
/// sheet as a preview, and "always SteamGridDB" in the settings.
fn sgdb(run: &mut Run) {
    use crate::app::A;
    use crate::sheets::{Body, Sheet};
    // (loading, has key, shown, total, game, results, form preview of the kind)
    fn state() -> Option<(bool, bool, usize, u64, Option<String>, Option<usize>, bool)> {
        ui(|a| match a.sheet.as_ref() {
            Some(Sheet { body: Body::Sgdb(pk), .. }) => Some((pk.loading || pk.getting.is_some(), pk.has_key, pk.opts.len(), pk.total, pk.game.as_ref().map(|g| g.1.clone()), if pk.searching { None } else { pk.results.as_ref().map(|r| r.len()) }, false)),
            // the art sheet counts as "still loading" so a wait for the picker does not stop on it
            Some(Sheet { body: Body::Form(f), .. }) => Some((true, false, 0, 0, None, None, f.preview.values().any(|v| v.is_some()))),
            _ => None,
        })
    }
    fn settle(pred: impl Fn(&(bool, bool, usize, u64, Option<String>, Option<usize>, bool)) -> bool) {
        for _ in 0..600 {
            if state().is_some_and(|s| pred(&s)) {
                return;
            }
            sleep(100);
        }
    }
    // the most played Steam game: the one most likely to have many pictures there
    let Some(sid) = ui(|a| a.games.iter().filter(|g| g.source == "steam").max_by_key(|g| g.minutes).map(|g| g.id.clone())) else { return };
    let mut rep = Map::new();
    let s1 = sid.clone();
    ui(move |a| a.open_art(&s1));
    sleep(300);
    run.shot("9-art-sgdb-links");
    ui(|a| a.click(A::ArtSgdb("cover"), Default::default()));
    settle(|s| !s.0);
    run.shot("9-sgdb-cover");
    let st = state().unwrap_or_default();
    rep.insert("hasKey".into(), json!(st.1));
    rep.insert("cover".into(), json!({ "shown": st.2, "total": st.3, "game": st.4 }));
    if st.1 && (st.2 as u64) < st.3 {
        let before = st.2;
        ui(|a| a.click(A::SgdbMore, Default::default()));
        settle(move |s| !s.0 && s.2 > before);
        let st = state().unwrap_or_default();
        rep.insert("more".into(), json!({ "before": before, "after": st.2 }));
        run.shot("9-sgdb-more");
    }
    if st.1 {
        // "not this game?": the search lists games by name; picking the first one loads its pictures
        let name = st.4.clone().unwrap_or_default();
        ui(|a| a.click(A::SgdbNotThis, Default::default()));
        let field = ui(|a| a.fields.get(&crate::app::Fid::SgdbSearch).map(|f| f.text.clone()).unwrap_or_default());
        rep.insert("searchPrefilled".into(), json!(field == name));
        ui(|a| a.click(A::SgdbSearchGo, Default::default()));
        settle(|s| s.5.is_some());
        let found = state().and_then(|s| s.5).unwrap_or(0);
        rep.insert("searchResults".into(), json!(found));
        run.shot("9-sgdb-search");
        let first = ui(|a| match a.sheet.as_ref() {
            Some(Sheet { body: Body::Sgdb(pk), .. }) => pk.results.as_ref().and_then(|r| r.first().map(|g| g.0)),
            _ => None,
        });
        if let Some(gid) = first {
            ui(move |a| a.click(A::SgdbGame(gid), Default::default()));
            settle(|s| !s.0);
            let st = state().unwrap_or_default();
            rep.insert("afterGame".into(), json!({ "shown": st.2, "game": st.4 }));
            let s2 = sid.clone();
            rep.insert("matchKept".into(), json!(ui(move |a| a.st.art.known_sgdb_id(&s2)) == Some(gid)));
        }
        let s3 = sid.clone();
        ui(move |a| {
            a.close_sheet();
            a.open_art(&s3);
        });
        sleep(300);
        // a pick comes back to the art sheet as a preview, saved only with the sheet (the first kind that has pictures)
        let mut picked = false;
        for k in ["logo", "hero", "icon", "cover"] {
            ui(move |a| a.click(A::ArtSgdb(k), Default::default()));
            settle(|s| !s.0);
            // the hidden window's capture can hand back a frame from before a change that came in a moment ago
            sleep(1500);
            run.shot(&format!("9-sgdb-{k}"));
            let st = state().unwrap_or_default();
            rep.insert(k.into(), json!({ "shown": st.2, "total": st.3 }));
            if !picked && st.2 > 0 {
                ui(|a| a.click(A::SgdbPick(0), Default::default()));
                settle(|s| s.6);
                picked = state().is_some_and(|s| s.6);
                rep.insert("picked".into(), json!({ "kind": k, "ok": picked }));
                run.shot("9-sgdb-picked");
            } else {
                ui(|a| a.click(A::SgdbBack, Default::default()));
                sleep(200);
            }
        }
    }
    // Esc in the picker goes back to the art sheet instead of closing it
    ui(|a| {
        a.close_sheet();
        a.open_art(&a.games.iter().filter(|g| g.source == "steam").max_by_key(|g| g.minutes).map(|g| g.id.clone()).unwrap_or_default());
        a.click(A::ArtSgdb("icon"), Default::default());
        a.key_down(0x1B, false, false);
    });
    rep.insert("escBack".into(), json!(ui(|a| matches!(a.sheet.as_ref().map(|s| &s.body), Some(Body::Form(_))))));
    ui(|a| a.close_sheet());
    wait_sheet_closed();
    // always SteamGridDB: two kinds on, one off again; the setting and the order of the pictures follow
    ui(|a| a.save_settings(json!({ "sgdbPrefer": [] })));
    sleep(300);
    ui(|a| {
        a.show(View::Settings, false);
        a.click(A::Prefer("cover"), Default::default());
        a.click(A::Prefer("logo"), Default::default());
    });
    sleep(500);
    run.shot("5-settings-prefer");
    let on = ui(|a| a.settings.sgdb_prefer.clone());
    ui(|a| a.click(A::Prefer("logo"), Default::default()));
    sleep(500);
    let after = ui(|a| a.st.settings.lock().unwrap().sgdb_prefer.clone());
    rep.insert("prefer".into(), json!({ "on": on, "after": after }));
    // with a key, the worker fetches SteamGridDB's cover for the game and it becomes the one in use
    if rep.get("hasKey").and_then(Value::as_bool) == Some(true) {
        let mut file = String::new();
        for _ in 0..200 {
            let s4 = sid.clone();
            file = ui(move |a| {
                let st = a.st.clone();
                st.game(&s4).and_then(|g| crate::art::resolve(&g, &st.meta(&s4), "cover")).and_then(|p| p.file_stem().map(|f| f.to_string_lossy().into_owned())).unwrap_or_default()
            });
            if file == "sgdb-cover" || file == "own-cover" {
                break;
            }
            sleep(100);
        }
        rep.insert("preferCover".into(), json!(file));
    }
    run.report.insert("sgdb".into(), Value::Object(rep));
}

fn wait_sheet_closed() {
    for _ in 0..100 {
        if ui(|a| a.sheet.is_none()) {
            break;
        }
        sleep(50);
    }
}

/// Frame rate: each frame applies one step, paints, and waits for the compositor (DwmFlush), like the page's
/// requestAnimationFrame. Also keeps how long our own work took per frame.
fn measure(label: &str, seconds: f64, mut step: impl FnMut(Instant) -> Option<Box<dyn FnOnce(&mut App) + Send>>) -> Value {
    let mut deltas = Vec::new();
    let mut work = Vec::new();
    let end = Instant::now() + Duration::from_secs_f64(seconds);
    let mut last = Instant::now();
    loop {
        let now = Instant::now();
        let f = step(now);
        let w = ui(move |a| {
            let t = Instant::now();
            if let Some(f) = f {
                f(a);
            }
            a.render();
            t.elapsed().as_secs_f64() * 1000.0
        });
        work.push(w);
        unsafe {
            let _ = win::Win32::Graphics::Dwm::DwmFlush();
        }
        let now = Instant::now();
        deltas.push(now.duration_since(last).as_secs_f64() * 1000.0);
        last = now;
        if now >= end {
            break;
        }
    }
    deltas.remove(0);
    let mut s = deltas.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = s[s.len() / 2];
    let p99 = s[((s.len() as f64) * 0.99) as usize].min(s[s.len() - 1]);
    work.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let r = |v: f64| (v * 10.0).round() / 10.0;
    let _ = label;
    json!({
        "frames": s.len(),
        "medianFps": r(1000.0 / med),
        "low1Fps": r(1000.0 / p99),
        "worstMs": r(s[s.len() - 1]),
        "workMedianMs": (work[work.len() / 2] * 100.0).round() / 100.0,
        "workP99Ms": (work[((work.len() as f64) * 0.99) as usize] * 100.0).round() / 100.0,
    })
}

fn bench(run: &mut Run, total: u64) {
    let total = if total == 0 { 12 } else { total } as f64;
    let ids: Vec<String> = ui(|a| a.recent_games().iter().filter(|g| g.art.hero.is_some()).take(8).map(|g| g.id.clone()).collect());
    ui(|a| a.show(View::Home, false));
    sleep(500);
    let mut k = 0usize;
    let mut next = Instant::now();
    let home = measure("home", total / 2.0, |now| {
        if now >= next && !ids.is_empty() {
            let id = ids[k % ids.len()].clone();
            k += 1;
            next = now + Duration::from_millis(900);
            Some(Box::new(move |a: &mut App| a.feature(&id)))
        } else {
            Some(Box::new(|a: &mut App| {
                a.tick();
            }))
        }
    });
    run.report.insert("home".into(), home);
    ui(|a| {
        a.show = "all".into();
        a.store.clear();
        a.genre.clear();
        a.collection = 0;
        a.lib_view = "grid".into();
        a.show(View::Library, false);
        a.render_library();
    });
    sleep(800);
    let dir = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(1));
    let lib = measure("library", total / 2.0, |_| {
        let dir = dir.clone();
        Some(Box::new(move |a: &mut App| {
            use std::sync::atomic::Ordering;
            let d = dir.load(Ordering::Relaxed) as f32;
            let max = a.scroll.max;
            let y = (a.scroll.y + 24.0 * d).clamp(0.0, max);
            if y >= max - 2.0 {
                dir.store(-1, Ordering::Relaxed);
            }
            if y <= 0.0 {
                dir.store(1, Ordering::Relaxed);
            }
            a.scroll.y = y;
            a.scroll.target = y;
            a.page_scrolled();
        }))
    });
    run.report.insert("library".into(), lib);
    run.report.insert("wheel".into(), wheel());
    let mem = ui(|a| a.images.bytes());
    run.report.insert("imageCacheBytes".into(), json!(mem));
}

fn play(run: &mut Run, id: String) {
    run.report.insert("game".into(), json!(id));
    let close = ui(|a| a.settings.close_on_play);
    run.report.insert("closeOnPlay".into(), json!(close));
    // a setting changed just before (the cover size waits 300 ms to be saved): it must be on disk after closing
    ui(|a| {
        a.cover_size = 200;
        a.size_save_at = Some(Instant::now() + Duration::from_millis(300));
        crate::win::set_timer(crate::win::TIMER_TOAST, 100);
    });
    let i2 = id.clone();
    if ui(move |a| a.by_id.contains_key(&i2)) {
        let i3 = id.clone();
        ui(move |a| {
            a.game_id = Some(i3);
            a.show(View::Game, false);
        });
        sleep(600);
    }
    let i4 = id.clone();
    ui(move |a| a.play_game(&i4));
    let r = loop {
        if let Some(r) = ui(|a| a.test.as_ref().and_then(|t| t.played.clone())) {
            break r;
        }
        sleep(100);
    };
    let toasts = || ui(|a| a.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>());
    match r {
        Err(e) => {
            run.report.insert("play".into(), json!({ "ok": false, "error": e }));
            sleep(3000);
            run.report.insert("toasts".into(), json!(toasts()));
            run.shot("play-failed");
            run.report.insert("result".into(), json!("failed"));
        }
        Ok(true) => {
            run.report.insert("play".into(), json!({ "ok": true, "closing": true }));
            while !ui(|a| a.test.as_ref().is_some_and(|t| t.timeout)) {
                sleep(200);
            }
            sleep(2500);
            run.report.insert("toasts".into(), json!(toasts()));
            run.shot("play-timeout");
            run.report.insert("result".into(), json!("timeout"));
        }
        Ok(false) => {
            run.report.insert("play".into(), json!({ "ok": true, "closing": false }));
            let until = Instant::now() + Duration::from_secs(30);
            let mut saw = false;
            while Instant::now() < until {
                let i5 = id.clone();
                if ui(move |a| a.game(&i5).is_some_and(|g| g.running)) {
                    saw = true;
                    break;
                }
                sleep(200);
            }
            run.report.insert("sawRunning".into(), json!(saw));
            sleep(4000);
            run.shot("play-stayed");
            run.report.insert("result".into(), json!("stayed"));
        }
    }
}

impl AppState {
    /// The settings as they are, written now (the test ends the process right after).
    pub fn save_settings_now(&self) {
        let _ = self.settings.lock().unwrap().save();
    }
}

/// Real input: mouse and keyboard messages posted to the hidden window, the way Windows delivers them, so the hit
/// regions, the drag strip and the keys are tested, not only the functions behind them.
fn clicks(run: &mut Run) {
    use crate::app::A;
    use win::Win32::Foundation::{LPARAM, POINT, WPARAM};
    use win::Win32::Graphics::Gdi::ClientToScreen;
    use win::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageW, HTCAPTION, HTCLIENT, WM_CHAR, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCHITTEST, WM_RBUTTONDOWN, WM_RBUTTONUP};
    let hwnd = ui(|a| a.hwnd.0 as isize);
    let h = || win::Win32::Foundation::HWND(hwnd as *mut _);
    // the middle of the first hit whose action matches, in client DIPs, checked against hit_at
    fn find(a: &App, pred: &dyn Fn(&A) -> bool) -> Option<(f32, f32)> {
        for set in &a.hits {
            let dy = if set.scroll { if set.region == crate::app::Region::Sheet { a.sheet_scroll.y } else { a.scroll.y } } else { 0.0 };
            for hit in &set.hits {
                if pred(&hit.a) {
                    let (x, y) = (hit.r.x + hit.r.w / 2.0, hit.r.y + hit.r.h / 2.0 - dy);
                    if y < 0.0 || y > a.h || x < 0.0 || x > a.w {
                        continue;
                    }
                    if a.hit_at(x, y).is_some_and(|(b, _, _)| pred(&b)) {
                        return Some((x, y));
                    }
                }
            }
        }
        None
    }
    let mut results = Map::new();
    let mut check = |name: &str, ok: bool| {
        results.insert(name.into(), json!(ok));
        if !ok {
            acervo_core::paths::log_line("test", &format!("click test failed: {name}"));
        }
    };
    let lp = |x: f32, y: f32, sc: f32| LPARAM((((y * sc) as i32 as isize) << 16) | ((x * sc) as i32 as isize & 0xffff));
    let click = |pred: Box<dyn Fn(&A) -> bool + Send>, right: bool| -> bool {
        let Some((x, y, sc)) = ui(move |a| find(a, &*pred).map(|(x, y)| (x, y, a.g.scale()))) else { return false };
        let (d, u) = if right { (WM_RBUTTONDOWN, WM_RBUTTONUP) } else { (WM_LBUTTONDOWN, WM_LBUTTONUP) };
        unsafe {
            let _ = PostMessageW(Some(h()), d, WPARAM(0), lp(x, y, sc));
            let _ = PostMessageW(Some(h()), u, WPARAM(0), lp(x, y, sc));
        }
        sleep(350);
        true
    };
    let key = |vk: usize| {
        unsafe {
            let _ = PostMessageW(Some(h()), WM_KEYDOWN, WPARAM(vk), LPARAM(0));
        }
        sleep(250);
    };
    let typed = |s: &str| {
        for c in s.chars() {
            unsafe {
                let _ = PostMessageW(Some(h()), WM_CHAR, WPARAM(c as usize), LPARAM(0));
            }
        }
        sleep(400);
    };
    ui(|a| {
        a.sheet = None;
        a.close_menu();
        a.show(View::Home, false);
    });
    sleep(500);
    check("railLibrary", click(Box::new(|a| *a == A::Nav(View::Library)), false) && ui(|a| a.view == View::Library));
    sleep(400);
    let first = ui(|a| a.lib.items.first().cloned()).unwrap_or_default();
    let f2 = first.clone();
    check("cardOpensGame", click(Box::new(move |a| *a == A::Card(f2.clone())), false) && ui(move |a| a.view == View::Game && a.game_id.as_deref() == Some(first.as_str())));
    key(0x1B);
    check("escBack", ui(|a| a.view == View::Library));
    sleep(300);
    let first = ui(|a| a.lib.items.first().cloned()).unwrap_or_default();
    check("rightClickMenu", click(Box::new(move |a| *a == A::Card(first.clone())), true) && ui(|a| a.menu.is_some()));
    key(0x1B);
    check("escClosesMenu", ui(|a| a.menu.is_none() && a.view == View::Library));
    // "/" goes to the search, typing filters by name
    let (name, total) = ui(|a| (a.lib.items.first().and_then(|id| a.game(id)).map(|g| g.name.clone()).unwrap_or_default(), a.lib.items.len()));
    typed("/");
    check("slashFocusesSearch", ui(|a| a.focus == Some(crate::app::Fid::Search)));
    let part: String = name.chars().take(5).collect();
    typed(&part);
    sleep(300);
    let p2 = part.clone();
    check("searchFilters", ui(move |a| a.query == p2 && !a.lib.items.is_empty() && a.lib.items.len() < total));
    key(0x1B);
    ui(|a| {
        if let Some(f) = a.fields.get_mut(&crate::app::Fid::Search) {
            f.text.clear();
            f.caret = 0;
            f.anchor = 0;
        }
        a.query.clear();
        a.render_library();
    });
    sleep(300);
    check("settingsAndBack", click(Box::new(|a| *a == A::NavSettings), false) && ui(|a| a.view == View::Settings) && click(Box::new(|a| *a == A::NavSettings), false) && ui(|a| a.view == View::Library));
    check("showFilter", click(Box::new(|a| *a == A::Show("never")), false) && ui(|a| a.show == "never"));
    let _ = click(Box::new(|a| *a == A::Show("all")), false);
    // the top strip drags the window, the buttons on it do not
    let (strip, button) = ui(|a| ((a.w * 0.3, 20.0), find(a, &|b| *b == A::WinMin)));
    let nc = |x: f32, y: f32| unsafe {
        let mut pt = POINT { x: x as i32, y: y as i32 };
        let _ = ClientToScreen(h(), &mut pt);
        SendMessageW(h(), WM_NCHITTEST, Some(WPARAM(0)), Some(LPARAM(((pt.y as isize) << 16) | (pt.x as isize & 0xffff)))).0 as u32
    };
    let ok_strip = nc(strip.0, strip.1) == HTCAPTION;
    let ok_btn = button.is_some_and(|(x, y)| nc(x, y) == HTCLIENT);
    check("dragStrip", ok_strip && ok_btn);
    let all = results.values().all(|v| v.as_bool() == Some(true));
    run.report.insert("clicks".into(), Value::Object(results));
    if !all {
        run.errors.push(json!("a click test failed (see clicks)"));
    }
}

/// Real mouse wheel: notches posted to the window every 60 ms (a quick, steady turn of the wheel), down then up, with
/// the app's own animation clock. Reports how far the page moves at each tick: a smooth scroll moves a little every
/// frame; a jumpy one moves in bursts and stands still in between ("pauseTicks").
fn wheel() -> Value {
    use win::Win32::Foundation::{LPARAM, WPARAM};
    use win::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEWHEEL};
    let hwnd = ui(|a| {
        a.scroll.y = 0.0;
        a.scroll.target = 0.0;
        a.page_scrolled();
        a.hwnd.0 as isize
    });
    sleep(400);
    ui(|a| {
        if let Some(t) = a.test.as_mut() {
            t.trace = Some((Instant::now(), Vec::new()));
        }
    });
    let t0 = Instant::now();
    let mut notches = Vec::new();
    for i in 0..60 {
        let d: i16 = if i < 30 { -120 } else { 120 };
        unsafe {
            let _ = PostMessageW(Some(win::Win32::Foundation::HWND(hwnd as *mut _)), WM_MOUSEWHEEL, WPARAM(((d as u16 as usize) << 16) as usize), LPARAM(0));
        }
        notches.push(t0.elapsed().as_secs_f64());
        sleep(60);
    }
    sleep(600);
    let trace = ui(|a| a.test.as_mut().and_then(|t| t.trace.take()).map(|(_, v)| v).unwrap_or_default());
    let (first, last) = (notches[0], notches[notches.len() - 1]);
    let mut steps = Vec::new();
    let mut dts = Vec::new();
    let mut pauses = 0;
    for w in trace.windows(2) {
        let (dt, dy) = (w[1].0 - w[0].0, (w[1].1 - w[0].1).abs());
        if w[1].0 > first + 0.05 && w[1].0 < last {
            steps.push(dy as f64);
            dts.push(dt * 1000.0);
            if dy < 0.5 {
                pauses += 1;
            }
        }
    }
    if steps.is_empty() {
        return json!({"error": "no ticks"});
    }
    let pct = |v: &mut Vec<f64>, q: f64| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[((v.len() as f64 - 1.0) * q) as usize]
    };
    let r = |v: f64| (v * 10.0).round() / 10.0;
    let n = steps.len();
    json!({
        "ticks": n,
        "tickMedianMs": r(pct(&mut dts.clone(), 0.5)),
        "tickP99Ms": r(pct(&mut dts.clone(), 0.99)),
        "stepMedianPx": r(pct(&mut steps.clone(), 0.5)),
        "stepP95Px": r(pct(&mut steps.clone(), 0.95)),
        "stepMaxPx": r(pct(&mut steps.clone(), 1.0)),
        "pauseTicks": pauses,
    })
}
