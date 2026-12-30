//! Steam: libraryfolders.vdf lists the libraries; each library's steamapps\appmanifest_*.acf gives id, name, folder
//! and size; the user's localconfig.vdf gives minutes played and last time; appcache\appinfo tells games from tools
//! (appinfo.rs); appcache\librarycache\<id>\ holds the official art. Never the Steam Web API.

use crate::model::{Game, LocalArt, Source};
use crate::util::{clean_name, mtime};
use crate::{appinfo, vdf};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Steam's own tools and runtimes that appinfo.vdf may not label (when it is missing or from an unknown version).
const NOT_GAMES: &[u32] = &[
    228980, 1070560, 1391110, 1628350, 1493710, 2180100, 961940, 1054830, 1113280, 1245040, 1420170, 1580130,
    1887720, 2348590, 2805730, 3658110,
    // SteamVR and Wallpaper Engine: they stay open for hours, so a miss here counts the most
    250820, 431960,
];

/// A Valve text file, tolerating bytes that are not UTF-8.
fn read_text(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|b| crate::util::lossy_text(&b))
}

pub fn root() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ACERVO_STEAM_DIR") {
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    let p = crate::util::reg_string(true, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| crate::util::reg_string(false, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"))?;
    let p = PathBuf::from(p.replace('/', "\\"));
    p.join("steamapps").is_dir().then_some(p)
}

/// The library folders (the Steam folder itself is always one).
pub fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    if let Some(text) = read_text(&root.join("steamapps").join("libraryfolders.vdf")) {
        let v = vdf::parse(&text);
        if let Some(lf) = v.get("libraryfolders") {
            for (_, lib) in lf.entries() {
                if let Some(p) = lib.get_str("path") {
                    let p = PathBuf::from(p);
                    if !out.iter().any(|o| crate::util::norm_path(&o.to_string_lossy()) == crate::util::norm_path(p.to_string_lossy().as_ref())) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn manifests(lib: &Path) -> Vec<(PathBuf, i64)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(lib.join("steamapps")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("appmanifest_") && name.ends_with(".acf") {
                let m = e.metadata().ok().and_then(|m| m.modified().ok()).map(|t| {
                    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
                });
                out.push((e.path(), m.unwrap_or(0)));
            }
        }
    }
    out.sort();
    out
}

/// The localconfig.vdf of the user who logged in last (loginusers.vdf), or the newest one under userdata.
pub fn localconfig(root: &Path) -> Option<PathBuf> {
    let userdata = root.join("userdata");
    if let Some(text) = read_text(&root.join("config").join("loginusers.vdf")) {
        let v = vdf::parse(&text);
        let mut best: Option<(i64, u64)> = None;
        if let Some(users) = v.get("users") {
            for (id, u) in users.entries() {
                let Ok(id64) = id.parse::<u64>() else { continue };
                let score = if u.get_str("MostRecent") == Some("1") { i64::MAX } else { u.get_i64("timestamp").unwrap_or(0) };
                if best.map_or(true, |(s, _)| score > s) {
                    best = Some((score, id64));
                }
            }
        }
        if let Some((_, id64)) = best {
            let account = id64.wrapping_sub(76561197960265728);
            let p = userdata.join(account.to_string()).join("config").join("localconfig.vdf");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut newest: Option<(i64, PathBuf)> = None;
    for e in fs::read_dir(&userdata).ok()?.flatten() {
        let p = e.path().join("config").join("localconfig.vdf");
        if let Some(m) = mtime(&p) {
            if newest.as_ref().map_or(true, |(n, _)| m > *n) {
                newest = Some((m, p));
            }
        }
    }
    newest.map(|(_, p)| p)
}

/// (minutes, last played) per app from a localconfig.vdf text.
pub fn playtimes(text: &str) -> HashMap<u32, (i64, i64)> {
    let v = vdf::parse(text);
    let mut out = HashMap::new();
    let apps = v
        .path(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
        .or_else(|| v.path(&["UserLocalConfigStore", "Software", "Valve", "Steam", "Apps"]));
    if let Some(apps) = apps {
        for (id, a) in apps.entries() {
            if let Ok(id) = id.parse::<u32>() {
                out.insert(id, (a.get_i64("Playtime").unwrap_or(0), a.get_i64("LastPlayed").unwrap_or(0)));
            }
        }
    }
    out
}

/// Stat signature of everything Steam reading depends on: if it did not change, nothing needs to be read.
pub fn signature() -> String {
    let Some(root) = root() else { return "none".into() };
    let mut s = String::new();
    let lf = root.join("steamapps").join("libraryfolders.vdf");
    s += &format!("{}|", mtime(&lf).unwrap_or(0));
    for lib in libraries(&root) {
        for (p, m) in manifests(&lib) {
            s += &format!("{}:{m}|", p.display());
        }
    }
    if let Some(lc) = localconfig(&root) {
        s += &format!("lc{}|", mtime(&lc).unwrap_or(0));
    }
    // a file until December 2026, a folder since then (its time changes when Steam writes any of the files in it)
    for name in ["appinfo.vdf", "appinfo"] {
        s += &format!("ai{}|", mtime(&root.join("appcache").join(name)).unwrap_or(0));
    }
    s += &format!("lcache{}", mtime(&root.join("appcache").join("librarycache")).unwrap_or(0));
    s
}

/// The folders Steam's files live in, for the change watcher.
pub fn watch_dirs() -> Vec<PathBuf> {
    let Some(root) = root() else { return vec![] };
    let mut out: Vec<PathBuf> = libraries(&root).into_iter().map(|l| l.join("steamapps")).filter(|p| p.is_dir()).collect();
    if let Some(lc) = localconfig(&root) {
        if let Some(d) = lc.parent() {
            out.push(d.to_path_buf());
        }
    }
    out
}

/// Official art of one app from the library cache (and the person's own custom art from userdata\...\grid).
pub fn art(root: &Path, appid: u32, grid: Option<&Path>) -> LocalArt {
    let mut a = LocalArt::default();
    let dir = root.join("appcache").join("librarycache").join(appid.to_string());
    let mut stack = vec![(dir, 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 2 {
                    stack.push((p, depth + 1));
                }
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            let ps = Some(p.to_string_lossy().into_owned());
            match name.as_str() {
                // the vertical cover: library_600x900 in the older cache layout, library_capsule in the newer one
                "library_600x900.jpg" | "library_600x900.png" | "library_capsule.jpg" | "library_capsule.png" if a.cover.is_none() => a.cover = ps,
                "library_hero.jpg" | "library_hero.png" if a.hero.is_none() => a.hero = ps,
                "logo.png" | "logo.jpg" if a.logo.is_none() => a.logo = ps,
                n if depth == 0 && a.icon.is_none() && n.len() == 44 && n.ends_with(".jpg") => a.icon = ps,
                _ => {}
            }
        }
    }
    if let Some(grid) = grid {
        for ext in ["png", "jpg", "jpeg", "webp"] {
            let pick = |suffix: &str| {
                let p = grid.join(format!("{appid}{suffix}.{ext}"));
                p.is_file().then(|| p.to_string_lossy().into_owned())
            };
            if let Some(p) = pick("p") {
                a.cover = Some(p);
            }
            if let Some(p) = pick("_hero") {
                a.hero = Some(p);
            }
            if let Some(p) = pick("_logo") {
                a.logo = Some(p);
            }
            if let Some(p) = pick("_icon") {
                a.icon = Some(p);
            }
        }
    }
    a
}

/// Reads one appmanifest; None when it is not an installed app.
fn read_manifest(path: &Path, lib: &Path) -> Option<Game> {
    let text = read_text(path)?;
    let v = vdf::parse(&text);
    let app = v.get("AppState")?;
    let appid: u32 = app.get_str("appid")?.parse().ok()?;
    let installdir = app.get_str("installdir")?;
    let dir = lib.join("steamapps").join("common").join(installdir);
    let flags = app.get_i64("StateFlags").unwrap_or(0);
    if flags & 4 == 0 && !dir.is_dir() {
        return None;
    }
    let name = clean_name(app.get_str("name").unwrap_or(installdir));
    let mut g = Game::new(format!("steam:{appid}"), Source::Steam, name);
    g.steam_appid = Some(appid);
    g.install_dir = Some(dir.to_string_lossy().into_owned());
    g.match_dirs = vec![dir.to_string_lossy().into_owned()];
    g.size_bytes = app.get_i64("SizeOnDisk").filter(|s| *s > 0).map(|s| s as u64);
    g.store_last_played = app.get_i64("LastPlayed").filter(|t| *t > 0);
    g.launch = Some(crate::model::Launch::Uri { uri: format!("steam://rungameid/{appid}") });
    g.src = Some(path.to_string_lossy().into_owned());
    g.src_mtime = mtime(path);
    Some(g)
}

/// By what Steam says of it; when it says nothing, everything but the known tools is a game.
fn is_game(id: u32, kind: Option<&str>) -> bool {
    match kind {
        Some(k) if !k.is_empty() => matches!(k, "game" | "demo" | "mod" | "beta"),
        _ => !NOT_GAMES.contains(&id),
    }
}

/// All installed Steam games. Manifests whose file did not change are taken from `prev` without parsing.
pub fn read(prev: &[Game]) -> Vec<Game> {
    let Some(root) = root() else { return vec![] };
    let prev_by_src: HashMap<&str, &Game> = prev.iter().filter_map(|g| Some((g.src.as_deref()?, g))).collect();
    let mut games: Vec<Game> = Vec::new();
    let mut seen = HashSet::new();
    for lib in libraries(&root) {
        for (path, m) in manifests(&lib) {
            let key = path.to_string_lossy().into_owned();
            let g = match prev_by_src.get(key.as_str()) {
                Some(p) if p.src_mtime == Some(m) => Some((*p).clone()),
                _ => read_manifest(&path, &lib),
            };
            if let Some(g) = g {
                if seen.insert(g.steam_appid) {
                    games.push(g);
                }
            }
        }
    }

    let ids: HashSet<u32> = games.iter().filter_map(|g| g.steam_appid).collect();
    let info = appinfo::load(&root.join("appcache"), &ids);
    games.retain(|g| {
        let id = g.steam_appid.unwrap_or(0);
        is_game(id, info.get(&id).map(|i| i.kind.as_str()))
    });

    let lc = localconfig(&root);
    let times = lc.as_ref().and_then(|p| read_text(p)).map(|t| playtimes(&t)).unwrap_or_default();
    let grid = lc.as_ref().and_then(|p| p.parent()).map(|c| c.join("grid"));
    for g in &mut games {
        let id = g.steam_appid.unwrap_or(0);
        if let Some((min, last)) = times.get(&id) {
            g.steam_minutes = Some(*min);
            if *last > 0 {
                g.store_last_played = Some(g.store_last_played.unwrap_or(0).max(*last));
            }
        } else {
            g.steam_minutes = Some(0);
        }
        g.local_art = art(&root, id, grid.as_deref());
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_not_games() {
        assert!(is_game(10, Some("game")) && is_game(10, Some("demo")) && is_game(10, None) && is_game(10, Some("")));
        assert!(!is_game(10, Some("application")) && !is_game(10, Some("tool")));
        assert!(!is_game(431960, None) && !is_game(228980, Some("")));
    }

    #[test]
    fn localconfig_minutes() {
        let t = r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" {
            "10" { "LastPlayed" "1700000000" "Playtime" "125" }
            "20" { "Playtime" "7" }
        } } } } }"#;
        let m = playtimes(t);
        assert_eq!(m[&10], (125, 1700000000));
        assert_eq!(m[&20], (7, 0));
    }
}
