//! What the page can ask the app to do.

use crate::art::{self, BgOption, BgSource};
use crate::state::{AppState, GameView};
use crate::{details, island, system, update, usage, watch};
use acervo_core::model::Source;
use acervo_core::settings::{self, Settings};
use acervo_core::{launch, others, paths, util};
use serde::Serialize;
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
            if !st.opts.is_test() {
                let _ = w.set_focus();
            }
        }
    }
    ms
}

fn view_or_err(st: &AppState, id: &str) -> Result<GameView, String> {
    st.view(id).ok_or_else(|| "game not found".to_string())
}

#[tauri::command]
pub fn play(st: St<'_>, id: String) -> Result<String, String> {
    let g = st.game(&id).ok_or("game not found")?;
    let exe = st.meta(&id).exe;
    let plan = launch::plan(&g, exe.as_deref())?;
    launch::run(&plan)?;
    paths::log_line("app", &format!("play {id}: {}", plan.display()));
    let mut s = st.settings.lock().unwrap();
    s.featured = id;
    let _ = s.save();
    Ok(plan.display())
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
