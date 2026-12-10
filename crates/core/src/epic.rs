//! Epic Games: one JSON manifest per install in ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item, and the
//! launcher's catalog cache (Data\Catalog\catcache.bin, base64 JSON) for description and store art.

use crate::model::{Game, Launch, Source, StoreArt};
use crate::util::{clean_name, lossy_text, mtime};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn data_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ACERVO_EPIC_DIR") {
        return (!p.is_empty()).then(|| PathBuf::from(p));
    }
    let pd = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    let d = PathBuf::from(pd).join("Epic").join("EpicGamesLauncher").join("Data");
    d.join("Manifests").is_dir().then_some(d)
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
    let Some(d) = data_dir() else { return "none".into() };
    let mut s: String = items(&d).iter().map(|(p, m)| format!("{}:{m}|", p.display())).collect();
    s += &format!("cat{}", mtime(&d.join("Catalog").join("catcache.bin")).unwrap_or(0));
    s
}

pub fn watch_dirs() -> Vec<PathBuf> {
    data_dir().map(|d| vec![d.join("Manifests")]).unwrap_or_default()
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
        let mut art = StoreArt::default();
        if let Some(imgs) = it["keyImages"].as_array() {
            for k in imgs {
                let url = k["url"].as_str().map(str::to_string);
                match k["type"].as_str().unwrap_or("") {
                    "DieselGameBoxTall" => art.cover = url,
                    "DieselGameBox" => art.hero = url,
                    "DieselGameBoxLogo" => art.logo = url,
                    _ => {}
                }
            }
        }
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

pub fn read(prev: &[Game]) -> Vec<Game> {
    let Some(dir) = data_dir() else { return vec![] };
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
}
