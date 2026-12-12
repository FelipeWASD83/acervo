//! Epic Games, two launchers:
//! - the new one (0.13x, December 2026) keeps its data in %LOCALAPPDATA%\com.epicgames.eglv2 (the path is also in
//!   HKCU\Software\Epic Games\EpicGamesLauncher, AppDataPath): `installations.jsonl` has one line per install
//!   (folder, namespace, item, app name) and `cache\prod\catalog-cache.json` the store side (name, categories,
//!   description, pictures); `cache\disk-size-cache.json` the size on disk. Moving to it removed the old folder below.
//! - the old one: one JSON manifest per install in ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item, and the
//!   catalog cache (Data\Catalog\catcache.bin, base64 JSON) for description and store art.
//! Both give the same game id (`epic:<app name>`), so hours and pictures carry over from one to the other.

use crate::model::{Game, Launch, Source, StoreArt};
use crate::util::{clean_name, lossy_text, mtime};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const V2_LIST: &str = "installations.jsonl";

/// Where each launcher keeps its data: (new launcher's folder, old launcher's Data folder). `ACERVO_EPIC_DIR` (tests)
/// stands for one of them, told apart by what is inside.
fn dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    if let Ok(p) = std::env::var("ACERVO_EPIC_DIR") {
        if p.is_empty() {
            return (None, None);
        }
        let d = PathBuf::from(p);
        return if d.join(V2_LIST).is_file() { (Some(d), None) } else { (None, Some(d)) };
    }
    let v2 = crate::util::reg_string(true, r"Software\Epic Games\EpicGamesLauncher", "AppDataPath")
        .map(PathBuf::from)
        .into_iter()
        .chain(std::env::var("LOCALAPPDATA").ok().map(|l| PathBuf::from(l).join("com.epicgames.eglv2")))
        .find(|d| d.join(V2_LIST).is_file());
    let pd = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    let d = PathBuf::from(pd).join("Epic").join("EpicGamesLauncher").join("Data");
    (v2, d.join("Manifests").is_dir().then_some(d))
}

pub fn data_dir() -> Option<PathBuf> {
    dirs().1
}

fn items(dir: &Path) -> Vec<(PathBuf, i64)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir.join("Manifests")) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("item")) {
                out.push((p.clone(), mtime(&p).unwrap_or(0)));
            }
        }
    }
    out.sort();
    out
}

pub fn signature() -> String {
    let (v2, v1) = dirs();
    let mut s = String::new();
    if let Some(d) = &v2 {
        s += &format!("v2:{}:{}|", mtime(&d.join(V2_LIST)).unwrap_or(0), mtime(&v2_catalog_file(d)).unwrap_or(0));
    }
    if let Some(d) = &v1 {
        s += &items(d).iter().map(|(p, m)| format!("{}:{m}|", p.display())).collect::<String>();
        s += &format!("cat{}", mtime(&d.join("Catalog").join("catcache.bin")).unwrap_or(0));
    }
    if s.is_empty() {
        "none".into()
    } else {
        s
    }
}

pub fn watch_dirs() -> Vec<PathBuf> {
    let (v2, v1) = dirs();
    // the new launcher's list sits at the top of its folder (watched without going inside)
    v2.into_iter().chain(v1.map(|d| d.join("Manifests"))).collect()
}

/// The launch link: namespace, catalog item and app name joined by encoded colons.
pub fn launch_uri(namespace: &str, item: &str, app: &str) -> String {
    format!("com.epicgames.launcher://apps/{namespace}%3A{item}%3A{app}?action=launch&silent=true")
}

pub struct CatalogEntry {
    pub description: Option<String>,
    pub art: StoreArt,
}

/// (namespace, item id) to description and key images, from catcache.bin.
pub fn catalog(dir: &Path) -> HashMap<(String, String), CatalogEntry> {
    use base64::Engine;
    let mut out = HashMap::new();
    let Ok(raw) = fs::read(dir.join("Catalog").join("catcache.bin")) else { return out };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(raw.trim_ascii()) else { return out };
    let Ok(Value::Array(list)) = serde_json::from_slice::<Value>(&bytes) else { return out };
    for it in list {
        let (Some(ns), Some(id)) = (it["namespace"].as_str(), it["id"].as_str()) else { continue };
        let art = key_art(it["keyImages"].as_array());
        let description = it["description"].as_str().filter(|d| !d.trim().is_empty()).map(str::to_string);
        out.insert((ns.to_string(), id.to_string()), CatalogEntry { description, art });
    }
    out
}

/// Parses one manifest; None for plugins, engines, DLC and installs still in progress.
pub fn parse_item(text: &str) -> Option<Game> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["bIsIncompleteInstall"].as_bool() == Some(true) {
        return None;
    }
    let cats: Vec<&str> = v["AppCategories"].as_array()?.iter().filter_map(Value::as_str).collect();
    if !cats.contains(&"games") {
        return None;
    }
    if v["MainGameAppName"].as_str().is_some_and(|m| !m.is_empty()) {
        return None;
    }
    let app = v["AppName"].as_str()?;
    let ns = v["CatalogNamespace"].as_str().unwrap_or("");
    let item = v["CatalogItemId"].as_str().unwrap_or("");
    let dir = v["InstallLocation"].as_str()?;
    let name = clean_name(v["DisplayName"].as_str().unwrap_or(app));
    let mut g = Game::new(format!("epic:{app}"), Source::Epic, name);
    g.install_dir = Some(dir.to_string());
    g.match_dirs = vec![dir.to_string()];
    for key in ["ProcessNames", "BackgroundProcessNames"] {
        if let Some(list) = v[key].as_array() {
            g.match_exes.extend(list.iter().filter_map(Value::as_str).map(|s| s.to_lowercase()));
        }
    }
    g.size_bytes = v["InstallSize"].as_u64().filter(|s| *s > 0);
    g.launch = Some(Launch::Uri { uri: launch_uri(ns, item, app) });
    g.store_id = Some(format!("{ns}:{item}"));
    Some(g)
}

// ---------------------------------------------------------------- the new launcher

fn v2_catalog_file(dir: &Path) -> PathBuf {
    dir.join("cache").join("prod").join("catalog-cache.json")
}

/// What the new launcher's catalog says of one item.
#[derive(Default)]
pub struct V2Item {
    pub title: Option<String>,
    pub is_game: bool,
    pub description: Option<String>,
    pub art: StoreArt,
}

fn key_art(imgs: Option<&Vec<Value>>) -> StoreArt {
    let mut art = StoreArt::default();
    for k in imgs.into_iter().flatten() {
        let url = k["url"].as_str().map(str::to_string);
        match k["type"].as_str().unwrap_or("") {
            "DieselGameBoxTall" => art.cover = url,
            "DieselGameBox" => art.hero = url,
            "DieselGameBoxLogo" => art.logo = url,
            _ => {}
        }
    }
    art
}

/// Item id to what the catalog cache knows of it.
pub fn v2_catalog(text: &str) -> HashMap<String, V2Item> {
    let mut out = HashMap::new();
    let Ok(v) = serde_json::from_str::<Value>(text) else { return out };
    let Some(items) = v["items"].as_object() else { return out };
    for (id, e) in items {
        let it = &e["item"];
        let cats: Vec<&str> = it["categories"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).collect();
        // an add-on points at its game
        let addon = it["mainGameItem"].is_object();
        out.insert(
            id.clone(),
            V2Item {
                title: it["title"].as_str().map(str::to_string),
                is_game: cats.contains(&"games") && !addon,
                description: it["description"].as_str().filter(|d| !d.trim().is_empty()).map(str::to_string),
                art: key_art(it["keyImages"].as_array()),
            },
        );
    }
    out
}

/// (namespace, item) to the size on disk the launcher measured.
fn v2_sizes(text: &str) -> HashMap<(String, String), u64> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return HashMap::new() };
    v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let id = &e["app_id"];
            Some(((id["namespaceId"].as_str()?.to_string(), id["itemId"].as_str()?.to_string()), e["bytes"].as_f64()? as u64))
        })
        .collect()
}

/// The games in `installations.jsonl`: finished installs only, no engine, plugin, Fab asset or add-on (those name a
/// parent install, or the catalog does not list them as games).
pub fn parse_installations(text: &str, cat: &HashMap<String, V2Item>, sizes: &HashMap<(String, String), u64>) -> Vec<Game> {
    let mut games = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        if v["installationId"].as_str().is_none() || v["complete"].as_bool() != Some(true) {
            continue;
        }
        if v["isFab"].as_bool() == Some(true) || v["parentInstallationId"].as_str().is_some_and(|p| !p.is_empty()) {
            continue;
        }
        let (Some(app), Some(dir)) = (v["artifactId"].as_str(), v["dir"].as_str()) else { continue };
        let ns = v["namespace"].as_str().unwrap_or("");
        let item = v["itemId"].as_str().unwrap_or("");
        let info = cat.get(item);
        match info {
            Some(i) if !i.is_game => continue,
            // not in the catalog cache yet: the engine is known by its namespace, the rest counts as a game
            None if ns == "ue" => continue,
            _ => {}
        }
        let folder = Path::new(dir).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| app.to_string());
        let name = clean_name(info.and_then(|i| i.title.as_deref()).unwrap_or(&folder));
        let mut g = Game::new(format!("epic:{app}"), Source::Epic, name);
        g.install_dir = Some(dir.to_string());
        g.match_dirs = vec![dir.to_string()];
        if let Some(exe) = v["launchExecutable"].as_str().and_then(|e| Path::new(e).file_name()).map(|f| f.to_string_lossy().to_lowercase()) {
            g.match_exes.push(exe);
        }
        g.size_bytes = sizes.get(&(ns.to_string(), item.to_string())).copied().filter(|s| *s > 0);
        g.launch = Some(Launch::Uri { uri: launch_uri(ns, item, app) });
        g.store_id = Some(format!("{ns}:{item}"));
        if let Some(i) = info {
            g.description = i.description.clone();
            g.store_art = i.art.clone();
        }
        if !games.iter().any(|x: &Game| x.id == g.id) {
            games.push(g);
        }
    }
    games
}

fn read_v2(dir: &Path) -> Vec<Game> {
    let Ok(list) = fs::read(dir.join(V2_LIST)) else { return vec![] };
    let cat = fs::read(v2_catalog_file(dir)).map(|b| v2_catalog(&lossy_text(&b))).unwrap_or_default();
    let sizes = fs::read(dir.join("cache").join("disk-size-cache.json")).map(|b| v2_sizes(&lossy_text(&b))).unwrap_or_default();
    parse_installations(&lossy_text(&list), &cat, &sizes)
}

pub fn read(prev: &[Game]) -> Vec<Game> {
    let (v2, v1) = dirs();
    let mut games = v2.as_deref().map(read_v2).unwrap_or_default();
    if let Some(dir) = v1 {
        for g in read_v1(&dir, prev) {
            if !games.iter().any(|x| x.id == g.id) {
                games.push(g);
            }
        }
    }
    games
}

// ---------------------------------------------------------------- the old launcher

fn read_v1(dir: &Path, prev: &[Game]) -> Vec<Game> {
    let dir = dir.to_path_buf();
    let prev_by_src: HashMap<&str, &Game> = prev.iter().filter_map(|g| Some((g.src.as_deref()?, g))).collect();
    let mut games = Vec::new();
    for (path, m) in items(&dir) {
        let key = path.to_string_lossy().into_owned();
        let g = match prev_by_src.get(key.as_str()) {
            Some(p) if p.src_mtime == Some(m) => Some((*p).clone()),
            _ => fs::read(&path).ok().and_then(|b| parse_item(&lossy_text(&b))).map(|mut g| {
                g.src = Some(key.clone());
                g.src_mtime = Some(m);
                g
            }),
        };
        if let Some(g) = g {
            if !games.iter().any(|x: &Game| x.id == g.id) {
                games.push(g);
            }
        }
    }
    if games.iter().any(|g| g.description.is_none() && g.store_art == StoreArt::default()) {
        let cat = catalog(&dir);
        for g in &mut games {
            if let Some((ns, item)) = g.store_id.as_deref().and_then(|s| s.split_once(':')) {
                if let Some(c) = cat.get(&(ns.to_string(), item.to_string())) {
                    g.description = c.description.clone();
                    g.store_art = c.art.clone();
                }
            }
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_builds_uri() {
        let game = r#"{"AppName":"Fennel","CatalogNamespace":"ns1","CatalogItemId":"it1","DisplayName":"Fake Game",
            "InstallLocation":"X:\\Games\\Fake","AppCategories":["public","games","applications"],
            "bIsIncompleteInstall":false,"MainGameAppName":"","ProcessNames":["Fake.exe"],"InstallSize":1234}"#;
        let g = parse_item(game).unwrap();
        assert_eq!(g.id, "epic:Fennel");
        assert_eq!(
            g.launch,
            Some(Launch::Uri { uri: "com.epicgames.launcher://apps/ns1%3Ait1%3AFennel?action=launch&silent=true".into() })
        );
        assert_eq!(g.match_exes, vec!["fake.exe"]);
        let plugin = r#"{"AppName":"P","InstallLocation":"X:\\P","AppCategories":["plugins"],"MainGameAppName":""}"#;
        assert!(parse_item(plugin).is_none());
        let dlc = game.replace(r#""MainGameAppName":"""#, r#""MainGameAppName":"Base""#);
        assert!(parse_item(&dlc).is_none());
    }

    #[test]
    fn reads_the_new_launchers_list() {
        let list = [
            r#"{"version": 1, "writtenAt": "2026-01-01T00:00:00Z", "entries": 5}"#,
            r#"{"installationId":"A1","complete":true,"dir":"X:\\Games\\Fennel","namespace":"ns1","itemId":"it1","artifactId":"Fennel","launchExecutable":"Bin/Win64/Fennel.exe"}"#,
            r#"{"installationId":"A2","complete":true,"dir":"X:\\Engine","namespace":"ue","itemId":"eng","artifactId":"UE_9.9","launchExecutable":"Engine/Editor.exe"}"#,
            r#"{"installationId":"A3","complete":true,"dir":"X:\\Engine","namespace":"ue","itemId":"plug","artifactId":"Plug_9.9","parentInstallationId":"A2"}"#,
            r#"{"installationId":"A4","complete":false,"dir":"X:\\Games\\Half","namespace":"ns2","itemId":"it2","artifactId":"Half"}"#,
            r#"{"installationId":"A5","complete":true,"dir":"X:\\Games\\Uncached Game","namespace":"ns3","itemId":"it3","artifactId":"Unc"}"#,
            r#"{"installationId":"A6","complete":true,"dir":"X:\\Games\\Fennel","namespace":"ns1","itemId":"dlc1","artifactId":"FennelDlc"}"#,
        ]
        .join("\n");
        let catalog = r#"{"items":{
            "it1":{"item":{"title":"Fake Game™","categories":[{"path":"public"},{"path":"games"}],"description":"A game.",
                "keyImages":[{"type":"DieselGameBoxTall","url":"https://x/tall.jpg"},{"type":"DieselGameBox","url":"https://x/wide.jpg"}]}},
            "eng":{"item":{"title":"Engine","categories":[{"path":"engines"}]}},
            "dlc1":{"item":{"title":"Fake Game: More","categories":[{"path":"games"}],"mainGameItem":{"id":"it1"}}}
        },"schemaVersion":1}"#;
        let sizes = v2_sizes(r#"{"entries":[{"app_id":{"namespaceId":"ns1","itemId":"it1","appName":"Fennel"},"bytes":1234.0}]}"#);
        let games = parse_installations(&list, &v2_catalog(catalog), &sizes);
        let ids: Vec<&str> = games.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["epic:Fennel", "epic:Unc"]);
        let g = &games[0];
        assert_eq!(g.name, "Fake Game");
        assert_eq!(g.size_bytes, Some(1234));
        assert_eq!(g.match_exes, vec!["fennel.exe"]);
        assert_eq!(g.store_art.cover.as_deref(), Some("https://x/tall.jpg"));
        assert_eq!(g.description.as_deref(), Some("A game."));
        assert_eq!(g.launch, Some(Launch::Uri { uri: launch_uri("ns1", "it1", "Fennel") }));
        assert_eq!(games[1].name, "Uncached Game");
    }
}
