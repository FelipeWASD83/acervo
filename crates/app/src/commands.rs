//! What the page can ask the app to do.

use crate::art::{self, BgOption, BgSource};
use crate::state::{AppState, GameView};
use crate::{autoclose, details, island, system, update, usage, watch};
use acervo_core::model::Source;
use acervo_core::settings::{self, Settings};
use acervo_core::{launch, manual, others, paths, util};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

type St<'a> = State<'a, Arc<AppState>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    games: Vec<GameView>,
    collections: Vec<CollectionView>,
    settings: Settings,
    version: &'static str,
    has_cartucho: bool,
    has_key: bool,
    test: Option<&'static str>,
    /// The game the Play test presses Play on (--play-test).
    test_game: Option<String>,
    data_dir: String,
}

#[tauri::command]
pub fn boot(st: St<'_>) -> Boot {
    Boot {
        games: st.views(),
        collections: collection_views(&st),
        settings: st.settings.lock().unwrap().clone(),
        version: env!("CARGO_PKG_VERSION"),
        has_cartucho: acervo_core::cartucho::data_dir().is_some(),
        has_key: settings::sgdb_key().is_some(),
        test: st.opts.mode(),
        test_game: st.opts.play_test.clone(),
        data_dir: paths::data_dir().to_string_lossy().into_owned(),
    }
}

/// The page drew the library: show the window (it starts hidden so nothing flashes) and note how long it took.
#[tauri::command]
pub fn ready(app: AppHandle, st: St<'_>) -> f64 {
    let ms = st.started.elapsed().as_secs_f64() * 1000.0;
    if !st.window_ready.swap(true, Ordering::SeqCst) {
        paths::log_line("app", &format!("library on screen {ms:.0} ms after start"));
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            app.state::<Arc<island::Island>>().window_changed(&app, &w.as_ref().window());
            if !st.opts.hidden() {
                let _ = w.set_focus();
            }
        }
    }
    ms
}

fn view_or_err(st: &AppState, id: &str) -> Result<GameView, String> {
    st.view(id).ok_or_else(|| "game not found".to_string())
}

#[derive(Serialize)]
pub struct Played {
    command: String,
    /// The window closes by itself once the tray watcher sees the game (the "close on play" setting).
    closing: bool,
}

#[tauri::command]
pub fn play(app: AppHandle, st: St<'_>, id: String) -> Result<Played, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let exe = st.meta(&id).exe;
    let plan = launch::plan(&g, exe.as_deref())?;
    launch::run(&plan).inspect_err(|e| paths::log_line("app", &format!("play {id} failed: {e}")))?;
    paths::log_line("app", &format!("play {id}: {}", plan.display()));
    let closing = {
        let mut s = st.settings.lock().unwrap();
        s.featured = id.clone();
        if !st.opts.is_test() {
            let _ = s.save();
        }
        s.close_on_play && !st.opts.is_test()
    };
    if closing {
        autoclose::wait_for(app, st.inner().clone(), id);
    }
    Ok(Played { command: plan.display(), closing })
}

/// The page saved what it still had pending after "closing": the process ends now.
#[tauri::command]
pub fn close_app(app: AppHandle, st: St<'_>) {
    autoclose::quit(&app, &st);
}

#[tauri::command]
pub fn set_favorite(st: St<'_>, id: String, on: bool) -> Result<GameView, String> {
    st.with_db(|d| d.set_favorite(&id, on))?;
    view_or_err(&st, &id)
}

#[tauri::command]
pub fn set_hidden(st: St<'_>, id: String, on: bool) -> Result<GameView, String> {
    st.with_db(|d| d.set_hidden(&id, on))?;
    view_or_err(&st, &id)
}

#[derive(Serialize)]
pub struct CollectionView {
    id: i64,
    name: String,
}

fn collection_views(st: &AppState) -> Vec<CollectionView> {
    st.collections().into_iter().map(|c| CollectionView { id: c.id, name: c.name }).collect()
}

/// After any change to collections the page gets every collection and every game again (a few ms).
#[derive(Serialize)]
pub struct Shelf {
    collections: Vec<CollectionView>,
    games: Vec<GameView>,
    created: Option<i64>,
}

fn shelf(st: &AppState, created: Option<i64>) -> Shelf {
    Shelf { collections: collection_views(st), games: st.views(), created }
}

fn collection_name(st: &AppState, name: &str, except: Option<i64>) -> Result<String, String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("empty name".into());
    }
    let name: String = name.chars().take(60).collect();
    if st.collections().iter().any(|c| Some(c.id) != except && c.name.to_lowercase() == name.to_lowercase()) {
        return Err("exists".into());
    }
    Ok(name)
}

#[tauri::command]
pub fn create_collection(st: St<'_>, name: String, game: Option<String>) -> Result<Shelf, String> {
    let name = collection_name(&st, &name, None)?;
    let id = st.with_db(|d| d.create_collection(&name))?;
    if let Some(g) = game {
        st.with_db(|d| d.set_in_collection(id, &g, true))?;
    }
    Ok(shelf(&st, Some(id)))
}

#[tauri::command]
pub fn rename_collection(st: St<'_>, id: i64, name: String) -> Result<Shelf, String> {
    let name = collection_name(&st, &name, Some(id))?;
    st.with_db(|d| d.rename_collection(id, &name))?;
    Ok(shelf(&st, None))
}

#[tauri::command]
pub fn delete_collection(st: St<'_>, id: i64) -> Result<Shelf, String> {
    st.with_db(|d| d.delete_collection(id))?;
    Ok(shelf(&st, None))
}

#[tauri::command]
pub fn set_collection(st: St<'_>, id: i64, game: String, on: bool) -> Result<Shelf, String> {
    st.with_db(|d| d.set_in_collection(id, &game, on))?;
    Ok(shelf(&st, None))
}

#[derive(Serialize)]
pub struct Details {
    description: Option<String>,
}

#[tauri::command(async)]
pub fn details(st: St<'_>, id: String) -> Result<Details, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let pt = details::is_pt(&st.settings.lock().unwrap().language);
    Ok(Details { description: details::description(&g, pt) })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BgView {
    index: usize,
    thumb: String,
    kind: &'static str,
    current: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backgrounds {
    options: Vec<BgView>,
    has_key: bool,
    custom: bool,
}

fn files_with_prefix(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
        .collect();
    v.sort();
    v
}

/// Every background on offer for a game: the store's, SteamGridDB's (with the key), and the person's own pictures.
#[tauri::command(async)]
pub fn backgrounds(st: St<'_>, id: String) -> Result<Backgrounds, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let m = st.meta(&id);
    let dir = art::game_dir(&id);
    let alt = dir.join("alt");
    let mut opts: Vec<(BgOption, &'static str)> = Vec::new();
    let add_file = |p: PathBuf, kind: &'static str, opts: &mut Vec<(BgOption, &'static str)>| {
        if p.is_file() && !opts.iter().any(|(o, _)| matches!(&o.full, BgSource::File(f) if f == &p)) {
            opts.push((BgOption { key: p.to_string_lossy().into(), thumb: p.clone(), full: BgSource::File(p) }, kind));
        }
    };
    if let Some(h) = g.local_art.hero.as_ref() {
        add_file(PathBuf::from(h), "local", &mut opts);
    }
    for p in files_with_prefix(&dir, "store-hero") {
        add_file(p, "store", &mut opts);
    }
    for p in files_with_prefix(&dir, "sgdb-hero") {
        add_file(p, "sgdb", &mut opts);
    }
    for p in files_with_prefix(&alt, "hero-") {
        add_file(p, "sgdb", &mut opts);
    }
    for p in files_with_prefix(&dir, "custom-") {
        add_file(p, "custom", &mut opts);
    }
    if let Some(cover) = g.local_art.cover.as_ref() {
        add_file(PathBuf::from(cover), "cover", &mut opts);
    }
    let key = settings::sgdb_key();
    if let Some(key) = &key {
        if let Some(sid) = st.art.sgdb_id(&g, key) {
            for (hid, url, thumb) in art::sgdb_images(key, sid, "hero").into_iter().take(12) {
                let have = files_with_prefix(&alt, &format!("hero-{hid}.")).into_iter().next();
                if have.is_some() {
                    continue;
                }
                let t = files_with_prefix(&alt, &format!("thumb-{hid}.")).into_iter().next().or_else(|| art::download(&thumb, &alt, &format!("thumb-{hid}")));
                if let Some(t) = t {
                    opts.push((BgOption { key: format!("sgdb:{hid}"), thumb: t, full: BgSource::Remote(url) }, "sgdb"));
                }
            }
        }
    }
    let current = art::resolve(&g, &m, "hero");
    let views = opts
        .iter()
        .enumerate()
        .map(|(i, (o, kind))| BgView {
            index: i,
            thumb: format!("http://art.localhost/{}/opt/{}?v={}", urlencoding::encode(&id), i, util::mtime(&o.thumb).unwrap_or(0)),
            kind,
            current: matches!(&o.full, BgSource::File(f) if Some(f) == current.as_ref()),
        })
        .collect();
    st.art.set_options(&id, opts.into_iter().map(|(o, _)| o).collect());
    Ok(Backgrounds { options: views, has_key: key.is_some(), custom: m.background.is_some() })
}

/// `index` is a position in the last list `backgrounds` returned; None goes back to the default background.
#[tauri::command(async)]
pub fn set_background(app: AppHandle, st: St<'_>, id: String, index: Option<usize>) -> Result<GameView, String> {
    let choice = match index {
        None => None,
        Some(i) => {
            let o = st.art.options(&id).get(i).cloned().ok_or("option not found")?;
            let file = match o.full {
                BgSource::File(f) => f,
                BgSource::Remote(url) => {
                    let hid = o.key.trim_start_matches("sgdb:");
                    art::download(&url, &art::game_dir(&id).join("alt"), &format!("hero-{hid}")).ok_or("download failed")?
                }
            };
            Some(file.to_string_lossy().into_owned())
        }
    };
    st.with_db(|d| d.set_background(&id, choice.as_deref()))?;
    st.art.enqueue([id.clone()]);
    let v = view_or_err(&st, &id)?;
    let _ = app.emit("game", &v);
    Ok(v)
}

/// The person's own picture as background: copied into the app's art folder, so it survives the original moving.
#[tauri::command(async)]
pub fn pick_background(app: AppHandle, st: St<'_>, id: String) -> Result<Option<GameView>, String> {
    let Some(picked) = app.dialog().file().add_filter("Imagem", &["png", "jpg", "jpeg", "webp"]).blocking_pick_file() else { return Ok(None) };
    let src = picked.into_path().map_err(|e| e.to_string())?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
    let bytes = std::fs::read(&src).map_err(|e| e.to_string())?;
    let dir = art::game_dir(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!("custom-{}.{ext}", util::hash_hex(&format!("{}{}", src.display(), bytes.len()))));
    util::write_atomic(&dest, &bytes).map_err(|e| e.to_string())?;
    st.with_db(|d| d.set_background(&id, Some(&dest.to_string_lossy())))?;
    st.art.enqueue([id.clone()]);
    let v = view_or_err(&st, &id)?;
    let _ = app.emit("game", &v);
    Ok(Some(v))
}

#[tauri::command]
pub fn open_folder(st: St<'_>, id: String) -> Result<(), String> {
    let g = st.game(&id).ok_or("game not found")?;
    let dir = g.install_dir.filter(|d| Path::new(d).is_dir()).ok_or("folder not found")?;
    launch::shell_open(&dir)
}

#[tauri::command]
pub fn open_data_folder() -> Result<(), String> {
    launch::shell_open(&paths::ensure_data_dir().to_string_lossy())
}

#[derive(Serialize)]
pub struct ExeOption {
    path: String,
    name: String,
    chosen: bool,
}

/// Programs in the game's folder that could be the game, best guess first (only for "Outros").
#[tauri::command(async)]
pub fn exe_options(st: St<'_>, id: String) -> Result<Vec<ExeOption>, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let dir = g.install_dir.clone().ok_or("no folder")?;
    let chosen = st.meta(&id).exe.or_else(|| match &g.launch {
        Some(acervo_core::model::Launch::Exe { exe, .. }) => Some(exe.clone()),
        _ => None,
    });
    Ok(others::exe_candidates(Path::new(&dir))
        .into_iter()
        .take(12)
        .map(|(p, _)| {
            let path = p.to_string_lossy().into_owned();
            let name = p.strip_prefix(&dir).unwrap_or(&p).to_string_lossy().into_owned();
            ExeOption { chosen: chosen.as_deref().is_some_and(|c| util::norm_path(c) == util::norm_path(&path)), path, name }
        })
        .collect())
}

fn apply_exe(app: &AppHandle, st: &AppState, id: &str, exe: Option<String>) -> Result<GameView, String> {
    let g = st.game(id).ok_or("game not found")?;
    if let Some(e) = &exe {
        if !e.to_ascii_lowercase().ends_with(".exe") || !Path::new(e).is_file() {
            return Err("not a program".into());
        }
    }
    if g.source != Some(Source::Other) && g.source != Some(Source::Cartucho) && exe.is_some() {
        return Err("only for games outside the stores".into());
    }
    st.with_db(|d| d.set_exe(id, exe.as_deref()))?;
    let v = view_or_err(st, id)?;
    let _ = app.emit("game", &v);
    Ok(v)
}

#[tauri::command]
pub fn set_exe(app: AppHandle, st: St<'_>, id: String, path: Option<String>) -> Result<GameView, String> {
    apply_exe(&app, &st, &id, path)
}

#[tauri::command(async)]
pub fn pick_exe(app: AppHandle, st: St<'_>, id: String) -> Result<Option<GameView>, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let mut d = app.dialog().file().add_filter("Programa", &["exe"]);
    if let Some(dir) = g.install_dir.as_ref() {
        d = d.set_directory(dir);
    }
    let Some(p) = d.blocking_pick_file() else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    apply_exe(&app, &st, &id, Some(p.to_string_lossy().into_owned())).map(Some)
}

/// Saves the settings the page changed (only the keys it sent).
#[tauri::command(async)]
pub fn save_settings(app: AppHandle, st: St<'_>, patch: Value) -> Result<Settings, String> {
    let (before, after) = {
        let mut s = st.settings.lock().unwrap();
        let before = s.clone();
        let mut v = serde_json::to_value(&*s).map_err(|e| e.to_string())?;
        if let (Some(obj), Some(p)) = (v.as_object_mut(), patch.as_object()) {
            for (k, val) in p {
                obj.insert(k.clone(), val.clone());
            }
        }
        *s = serde_json::from_value(v).map_err(|e| e.to_string())?;
        if !st.opts.is_test() {
            s.save().map_err(|e| e.to_string())?;
        }
        (before, s.clone())
    };
    if before.start_with_windows != after.start_with_windows && !st.opts.is_test() {
        system::set_autostart(after.start_with_windows);
    }
    if before.other_enabled != after.other_enabled || before.other_folders != after.other_folders {
        watch::rewatch();
    }
    if before.sgdb_prefer != after.sgdb_prefer {
        // the order of the pictures changes now; what SteamGridDB still has to send comes from the worker, game by game
        art::set_prefer(&after.sgdb_prefer);
        st.art.forget_sgdb_tries();
        let ids: Vec<String> = st.snap.read().unwrap().games.iter().map(|g| g.id.clone()).collect();
        st.art.enqueue(ids);
        let _ = app.emit("games", st.views());
    }
    if before.language != after.language {
        let pt = details::is_pt(&after.language);
        let games = st.snap.read().unwrap().games.clone();
        *st.genres.write().unwrap() = details::load_genres(&games, pt);
        if !st.opts.is_bench() {
            details::start_genre_worker(app.clone(), st.inner().clone());
        }
        let _ = app.emit("games", st.views());
    }
    Ok(after)
}

#[tauri::command]
pub fn sgdb_key_state() -> bool {
    settings::sgdb_key().is_some()
}

/// Saves (or, empty, removes) the SteamGridDB key, then looks for the art that was missing.
#[tauri::command(async)]
pub fn set_sgdb_key(st: St<'_>, key: String) -> Result<bool, String> {
    let key = key.trim().to_string();
    if !key.is_empty() && (key.len() < 16 || key.len() > 128 || !key.chars().all(|c| c.is_ascii_alphanumeric())) {
        return Err("invalid key".into());
    }
    settings::set_sgdb_key(&key).map_err(|e| e.to_string())?;
    if !key.is_empty() {
        let ids: Vec<String> = st.snap.read().unwrap().games.iter().map(|g| g.id.clone()).collect();
        st.art.forget_sgdb_tries();
        st.art.enqueue(ids);
    }
    Ok(!key.is_empty())
}

#[tauri::command(async)]
pub fn add_other_folder(app: AppHandle, st: St<'_>) -> Result<Option<Settings>, String> {
    let Some(p) = app.dialog().file().blocking_pick_folder() else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    let mut folders = st.settings.lock().unwrap().other_folders.clone();
    if !folders.iter().any(|f| util::norm_path(f) == util::norm_path(&p)) {
        folders.push(p);
    }
    save_settings(app, st, serde_json::json!({ "otherFolders": folders, "otherEnabled": true })).map(Some)
}

#[tauri::command(async)]
pub fn remove_other_folder(app: AppHandle, st: St<'_>, path: String) -> Result<Settings, String> {
    let folders: Vec<String> = st.settings.lock().unwrap().other_folders.iter().filter(|f| **f != path).cloned().collect();
    save_settings(app, st, serde_json::json!({ "otherFolders": folders }))
}

#[tauri::command]
pub fn usage_visible(on: bool) {
    usage::VISIBLE.store(on, Ordering::Relaxed);
}

#[tauri::command(async)]
pub fn check_update() -> Result<update::Available, String> {
    update::check()
}

#[tauri::command(async)]
pub fn apply_update() -> Result<String, String> {
    update::download().map(|p| p.display().to_string())
}

/// The row of recent games the page shows in its top bar, for the island (see island.rs).
#[tauri::command]
pub fn bar_games(app: AppHandle, island: State<'_, Arc<island::Island>>, games: Vec<island::BarItem>) {
    island.set_items(&app, games);
}

// ---------------------------------------------------------------- games added by hand (see acervo_core::manual)

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picked {
    token: String,
    path: String,
    /// For a program: a name to start the field with.
    name: Option<String>,
    /// For a picture: its address, to show it before saving.
    preview: Option<String>,
}

fn remember_pick(st: &AppState, kind: &str, p: PathBuf) -> Result<Picked, String> {
    let exe = kind == "exe";
    if exe && !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return Err("not a program".into());
    }
    if !exe && !art::is_image(&p) {
        return Err("not a picture".into());
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let token = util::hash_hex(&format!("{}|{nanos}", p.display()));
    st.picked.lock().unwrap().insert(token.clone(), p.clone());
    Ok(Picked {
        name: exe.then(|| manual::suggest_name(&p)),
        preview: (!exe).then(|| format!("http://art.localhost/{}/{token}", art::PICK)),
        path: p.to_string_lossy().into_owned(),
        token,
    })
}

/// Opens the file dialog for the program ("exe") or one kind of picture (cover, hero, logo, icon).
#[tauri::command(async)]
pub fn pick_file(app: AppHandle, st: St<'_>, kind: String) -> Result<Option<Picked>, String> {
    let exe = kind == "exe";
    if !exe && !art::KINDS.contains(&kind.as_str()) {
        return Err("unknown kind".into());
    }
    let d = app.dialog().file();
    let d = if exe { d.add_filter("Programa", &["exe"]) } else { d.add_filter("Imagem", &art::IMAGE_EXTS) };
    let Some(p) = d.blocking_pick_file() else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    remember_pick(&st, &kind, p).map(Some)
}

/// What the edit sheet starts with.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualInfo {
    name: String,
    exe: String,
    args: String,
    exe_found: bool,
    art: HashMap<String, Option<String>>,
}

fn own_art(id: &str) -> HashMap<String, Option<String>> {
    art::KINDS.iter().map(|k| (k.to_string(), art::own_url(id, k))).collect()
}

#[tauri::command]
pub fn manual_game(id: String) -> Result<ManualInfo, String> {
    let m = manual::load().into_iter().find(|g| g.id == id).ok_or("game not found")?;
    Ok(ManualInfo {
        exe_found: Path::new(&m.exe).is_file(),
        art: own_art(&id),
        name: m.name,
        exe: m.exe,
        args: m.args,
    })
}

#[derive(Deserialize)]
pub struct ManualForm {
    name: String,
    /// Token of a picked program; None keeps the one there (edit).
    exe: Option<String>,
    #[serde(default)]
    args: String,
    /// Per kind: a picked picture's token, or "" to drop the one there. Kinds left out stay as they are.
    #[serde(default)]
    art: HashMap<String, String>,
}

fn picked_path(st: &AppState, token: &str) -> Result<PathBuf, String> {
    st.picked.lock().unwrap().get(token).cloned().ok_or_else(|| "pick again".to_string())
}

/// Checks every picked picture first (so a failure changes nothing), then copies or drops each one.
fn apply_art(st: &AppState, id: &str, form: &HashMap<String, String>) -> Result<(), String> {
    let mut todo = Vec::new();
    for (kind, v) in form {
        if !art::KINDS.contains(&kind.as_str()) {
            continue;
        }
        todo.push((kind.as_str(), if v.is_empty() { None } else { Some(picked_path(st, v)?) }));
    }
    for (kind, src) in todo {
        match src {
            Some(src) => {
                art::save_own(id, kind, &src)?;
            }
            None => art::remove_own(id, kind),
        }
        if kind == "hero" {
            // a new background of their own replaces one picked earlier in "Change background"
            st.with_db(|d| d.set_background(id, None))?;
        }
    }
    Ok(())
}

/// The pictures of their own a game has, for the art sheet (any game).
#[tauri::command]
pub fn game_art(st: St<'_>, id: String) -> Result<HashMap<String, Option<String>>, String> {
    st.game(&id).ok_or("game not found")?;
    Ok(own_art(&id))
}

/// Puts the person's own pictures on any game (they win over the store's), or drops them (the store's come back).
#[tauri::command(async)]
pub fn save_art(app: AppHandle, st: St<'_>, id: String, art: HashMap<String, String>) -> Result<GameView, String> {
    st.game(&id).ok_or("game not found")?;
    apply_art(&st, &id, &art)?;
    st.picked.lock().unwrap().clear();
    paths::log_line("app", &format!("own art saved: {id}"));
    st.art.enqueue([id.clone()]);
    let v = view_or_err(&st, &id)?;
    let _ = app.emit("game", &v);
    Ok(v)
}

/// Adds a game by hand (`id` None) or changes one that was added by hand.
#[tauri::command(async)]
pub fn save_manual(app: AppHandle, st: St<'_>, id: Option<String>, form: ManualForm) -> Result<GameView, String> {
    let name: String = form.name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    if name.is_empty() {
        return Err("empty name".into());
    }
    let exe = match &form.exe {
        Some(t) => Some(picked_path(&st, t)?),
        None => None,
    };
    if let Some(e) = &exe {
        if !e.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) || !e.is_file() {
            return Err("not a program".into());
        }
    }
    let mut list = manual::load();
    let exe_s = exe.as_ref().map(|e| e.to_string_lossy().into_owned());
    if let Some(e) = &exe_s {
        if list.iter().any(|g| Some(&g.id) != id.as_ref() && util::norm_path(&g.exe) == util::norm_path(e)) {
            return Err("exists".into());
        }
    }
    let args: String = form.args.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(500).collect();
    let id = match id {
        Some(id) => {
            let g = list.iter_mut().find(|g| g.id == id).ok_or("game not found")?;
            if g.name != name {
                // the hours and the score belong to the old name
                crate::ratings::forget(&id, &st);
            }
            g.name = name;
            g.args = args;
            if let Some(e) = exe_s {
                if util::norm_path(&e) != util::norm_path(&g.exe) {
                    art::forget_exe_icon(&id);
                }
                g.exe = e;
            }
            id
        }
        None => {
            let e = exe_s.ok_or("no program")?;
            let id = manual::new_id(&e, &list);
            // a program added again may have left the icon of an older one
            art::forget_exe_icon(&id);
            list.push(manual::ManualGame { id: id.clone(), name, exe: e, args, added: util::now_secs(), store: None });
            id
        }
    };
    apply_art(&st, &id, &form.art)?;
    manual::save(&list).map_err(|e| e.to_string())?;
    st.picked.lock().unwrap().clear();
    paths::log_line("app", &format!("game added by hand saved: {id}"));
    watch::refresh_now(&app, &st, false);
    st.art.enqueue([id.clone()]);
    crate::ratings::start_worker(app.clone(), st.inner().clone());
    let v = view_or_err(&st, &id)?;
    let _ = app.emit("game", &v);
    Ok(v)
}

/// Takes a game added by hand off the shelf, with the pictures the app copied for it (the hours stay in the database,
/// and come back if the same program is added again).
#[tauri::command(async)]
pub fn remove_manual(app: AppHandle, st: St<'_>, id: String) -> Result<Vec<GameView>, String> {
    let mut list = manual::load();
    let before = list.len();
    list.retain(|g| g.id != id);
    if list.len() == before {
        return Err("game not found".into());
    }
    manual::save(&list).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(art::game_dir(&id));
    {
        let mut s = st.settings.lock().unwrap();
        if s.featured == id {
            s.featured.clear();
            if !st.opts.is_test() {
                let _ = s.save();
            }
        }
    }
    paths::log_line("app", &format!("game added by hand removed: {id}"));
    watch::refresh_now(&app, &st, false);
    Ok(st.views())
}

/// Test runs only: makes an invented program and invented pictures in the test data folder and picks them, so the
/// sheet can be photographed without a file dialog. The program is never run.
#[tauri::command(async)]
pub fn test_pick(st: St<'_>, kind: String) -> Result<Picked, String> {
    if !st.opts.is_test() {
        return Err("not in test mode".into());
    }
    let dir = paths::data_dir().join("test-manual");
    let p = match kind.as_str() {
        "exe" => {
            let d = dir.join("Caverna de Teste");
            std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            let p = d.join("game.exe");
            // a copy of a program Windows itself ships, only so its icon can be read (it is never run)
            let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            if std::fs::copy(Path::new(&windir).join("explorer.exe"), &p).is_err() {
                std::fs::write(&p, b"MZ not a real program").map_err(|e| e.to_string())?;
            }
            p
        }
        k if art::KINDS.contains(&k) => {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let p = dir.join(format!("{k}.png"));
            test_picture(k).save(&p).map_err(|e| e.to_string())?;
            p
        }
        _ => return Err("unknown kind".into()),
    };
    remember_pick(&st, &kind, p)
}

/// Invented art: gradients and shapes in two colours, sized like each kind.
fn test_picture(kind: &str) -> image::RgbaImage {
    let (w, h) = match kind {
        "cover" => (600, 900),
        "hero" => (1920, 620),
        "logo" => (800, 260),
        _ => (256, 256),
    };
    let (a, b) = ([28.0f32, 92.0, 120.0], [214.0f32, 120.0, 64.0]);
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let (cx, cy) = (fx - 0.5, (fy - 0.5) * h as f32 / w as f32);
        let r = (cx * cx + cy * cy).sqrt();
        match kind {
            "logo" => {
                // three rounded bars, white, on nothing
                let bar = (0..3).any(|i| {
                    let x0 = 0.08 + i as f32 * 0.3;
                    fx > x0 && fx < x0 + 0.24 && fy > 0.28 && fy < 0.72
                });
                if bar { image::Rgba([245, 242, 236, 255]) } else { image::Rgba([0, 0, 0, 0]) }
            }
            "icon" => {
                if r < 0.46 {
                    let t = fy;
                    image::Rgba([(a[0] + (b[0] - a[0]) * t) as u8, (a[1] + (b[1] - a[1]) * t) as u8, (a[2] + (b[2] - a[2]) * t) as u8, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                }
            }
            _ => {
                let t = (fy * 0.7 + fx * 0.3).clamp(0.0, 1.0);
                let sun = if r < 0.18 { 1.0 } else { 0.0 };
                let mix = |i: usize| (a[i] + (b[i] - a[i]) * t + sun * 40.0).min(255.0) as u8;
                image::Rgba([mix(0), mix(1), mix(2), 255])
            }
        }
    })
}

// ---------------------------------------------------------------- choosing art on SteamGridDB

/// Id of the art address of the SteamGridDB picker's thumbnails: http://art.localhost/_sgdb/opt/<n>.
pub const SGDB_PICK: &str = "_sgdb";
/// Pictures per page of the picker.
const SGDB_PAGE: u32 = 24;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SgdbGameView {
    pub id: u64,
    pub name: String,
    pub year: Option<i32>,
}

impl From<art::SgdbGame> for SgdbGameView {
    fn from((id, name, year): art::SgdbGame) -> Self {
        SgdbGameView { id, name, year }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SgdbOptView {
    pub index: usize,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SgdbArt {
    pub has_key: bool,
    pub game: Option<SgdbGameView>,
    pub options: Vec<SgdbOptView>,
    /// how many pictures of this kind the game has in all
    pub total: u64,
}

/// One page of SteamGridDB pictures of a kind, for a game (`id`) or, for a game still being added, by its name.
/// `game` is a SteamGridDB game the person picked in the search: for a game in the library it becomes its match.
/// Thumbnails are downloaded here (six at a time) and served by position; page 0 starts the list again.
#[tauri::command(async)]
pub fn sgdb_art(st: St<'_>, id: Option<String>, name: String, kind: String, game: Option<u64>, page: u32) -> Result<SgdbArt, String> {
    if !art::KINDS.contains(&kind.as_str()) {
        return Err("unknown kind".into());
    }
    let Some(key) = settings::sgdb_key() else { return Ok(SgdbArt { has_key: false, game: None, options: vec![], total: 0 }) };
    let g = id.as_deref().and_then(|i| st.game(i));
    let sid = match game {
        Some(sid) => {
            if let Some(g) = &g {
                let keep = st.meta(&g.id).background.map(PathBuf::from);
                st.art.set_sgdb_id(&g.id, sid, keep.as_deref());
            }
            Some(sid)
        }
        None => match &g {
            Some(g) => st.art.sgdb_id(g, &key),
            None => art::sgdb_search(&key, &name).into_iter().next().map(|x| x.0),
        },
    };
    let Some(sid) = sid else { return Ok(SgdbArt { has_key: true, game: None, options: vec![], total: 0 }) };
    let info = art::sgdb_game(&key, sid).map(SgdbGameView::from);
    let (list, total) = art::sgdb_page(&key, sid, &kind, page, SGDB_PAGE).ok_or("SteamGridDB did not answer")?;
    let dir = paths::art_dir().join(SGDB_PICK).join(sid.to_string());
    let mut thumbs: Vec<Option<PathBuf>> = Vec::with_capacity(list.len());
    for chunk in list.chunks(6) {
        let got: Vec<Option<PathBuf>> = std::thread::scope(|s| {
            let hs: Vec<_> = chunk
                .iter()
                .map(|im| {
                    let dir = &dir;
                    let kind = &kind;
                    s.spawn(move || {
                        let stem = format!("{kind}-{}-t", im.id);
                        files_with_prefix(dir, &format!("{stem}.")).into_iter().next().or_else(|| art::download(&im.thumb, dir, &stem))
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        thumbs.extend(got);
    }
    let mut opts = if page == 0 { Vec::new() } else { st.art.options(SGDB_PICK) };
    let mut views = Vec::new();
    for (im, t) in list.iter().zip(thumbs) {
        let Some(t) = t else { continue };
        let index = opts.len();
        views.push(SgdbOptView {
            index,
            thumb: format!("http://art.localhost/{SGDB_PICK}/opt/{index}?v={}", util::mtime(&t).unwrap_or(0)),
            width: im.width,
            height: im.height,
        });
        opts.push(BgOption { key: format!("{kind}:{sid}:{}", im.id), thumb: t, full: BgSource::Remote(im.url.clone()) });
    }
    st.art.set_options(SGDB_PICK, opts);
    Ok(SgdbArt { has_key: true, game: info, options: views, total })
}

/// Downloads the full picture of a picker position and hands it back like a picked file (saved with the sheet).
#[tauri::command(async)]
pub fn sgdb_pick(st: St<'_>, index: usize) -> Result<Picked, String> {
    let o = st.art.options(SGDB_PICK).get(index).cloned().ok_or("option not found")?;
    let mut parts = o.key.splitn(3, ':');
    let (Some(kind), Some(sid), Some(img)) = (parts.next(), parts.next(), parts.next()) else { return Err("option not found".into()) };
    let BgSource::Remote(url) = &o.full else { return Err("option not found".into()) };
    let dir = paths::art_dir().join(SGDB_PICK).join(sid);
    let stem = format!("{kind}-{img}");
    let file = files_with_prefix(&dir, &format!("{stem}.")).into_iter().next().or_else(|| art::download(url, &dir, &stem)).ok_or("download failed")?;
    remember_pick(&st, kind, file)
}

/// SteamGridDB's own search, for "not this game?".
#[tauri::command(async)]
pub fn sgdb_search(term: String) -> Result<Vec<SgdbGameView>, String> {
    let key = settings::sgdb_key().ok_or("no key")?;
    Ok(art::sgdb_search(&key, &term).into_iter().map(SgdbGameView::from).collect())
}
