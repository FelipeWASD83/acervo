//! Xbox app and Game Pass games: the packages installed for this user (Windows' package list), kept only when the
//! package folder has a MicrosoftGame.config (that file is what separates a game from an ordinary app). The XboxGames
//! folders listed in each drive's .GamingRoot give the real game folder, where the game's .exe runs from.

use crate::model::{Game, Launch, LocalArt, Source};
use crate::util::{clean_name, mtime, norm_path};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq)]
pub struct GameConfig {
    pub identity: String,
    pub display_name: String,
    pub exes: Vec<String>,
    pub store_id: Option<String>,
    pub logo: Option<String>,
    pub description: Option<String>,
}

/// Reads the fields Acervo uses from a MicrosoftGame.config.
pub fn parse_config(xml: &str) -> GameConfig {
    use quick_xml::events::Event;
    let mut c = GameConfig::default();
    let mut r = quick_xml::Reader::from_str(xml);
    let mut in_store_id = false;
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_lowercase();
                let attr = |name: &str| {
                    e.attributes().flatten().find(|a| a.key.local_name().as_ref().eq_ignore_ascii_case(name.as_bytes()))
                        .map(|a| a.unescape_value().map(|v| v.into_owned()).unwrap_or_default())
                };
                match tag.as_str() {
                    "identity" => c.identity = attr("Name").unwrap_or_default(),
                    "executable" => {
                        if let Some(n) = attr("Name") {
                            c.exes.push(Path::new(&n).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or(n.to_lowercase()));
                        }
                        if c.display_name.is_empty() {
                            c.display_name = attr("OverrideDisplayName").unwrap_or_default();
                        }
                    }
                    "shellvisuals" => {
                        if let Some(n) = attr("DefaultDisplayName").filter(|n| !n.starts_with("ms-resource:")) {
                            c.display_name = n;
                        }
                        c.logo = attr("Square150x150Logo").or_else(|| attr("StoreLogo"));
                        c.description = attr("Description").filter(|d| !d.starts_with("ms-resource:"));
                    }
                    "storeid" => in_store_id = true,
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if in_store_id => {
                let s = String::from_utf8_lossy(&t).trim().to_string();
                if !s.is_empty() {
                    c.store_id = Some(s);
                }
                in_store_id = false;
            }
            Ok(Event::End(_)) => in_store_id = false,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    c
}

/// The XboxGames folders named by the .GamingRoot file at the root of each drive.
pub fn gaming_roots() -> Vec<PathBuf> {
    if let Ok(p) = std::env::var("ACERVO_XBOX_ROOTS") {
        return p.split(';').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
    }
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let drive = format!("{}:\\", letter as char);
        let Ok(b) = fs::read(Path::new(&drive).join(".GamingRoot")) else { continue };
        if b.len() < 10 || &b[0..4] != b"RGBX" {
            continue;
        }
        let count = u32::from_le_bytes(b[4..8].try_into().unwrap()).clamp(1, 16);
        let words: Vec<u16> = b[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        for part in words.split(|w| *w == 0).filter(|p| !p.is_empty()).take(count as usize) {
            let rel = String::from_utf16_lossy(part);
            let p = Path::new(&drive).join(rel.trim_start_matches('\\'));
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}

fn config_in(dir: &Path) -> Option<PathBuf> {
    for sub in ["Content", ""] {
        let d = if sub.is_empty() { dir.to_path_buf() } else { dir.join(sub) };
        let p = d.join("MicrosoftGame.config");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Identity name to (real game folder, its config) for each game under the XboxGames folders.
pub fn folder_games() -> HashMap<String, (PathBuf, GameConfig)> {
    let mut out = HashMap::new();
    for root in gaming_roots() {
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let Some(cfg) = config_in(&e.path()) else { continue };
            let Ok(text) = fs::read(&cfg) else { continue };
            let c = parse_config(&crate::util::lossy_text(&text));
            if !c.identity.is_empty() {
                let content = cfg.parent().unwrap().to_path_buf();
                out.insert(c.identity.to_lowercase(), (content, c));
            }
        }
    }
    out
}

pub fn signature() -> String {
    let mut s = String::new();
    for root in gaming_roots() {
        if let Ok(rd) = fs::read_dir(&root) {
            let mut names: Vec<String> = rd.flatten().map(|e| format!("{}:{}", e.path().display(), mtime(&e.path()).unwrap_or(0))).collect();
            names.sort();
            s += &names.join("|");
        }
    }
    let pd = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
    let repo = Path::new(&pd).join(r"Microsoft\Windows\AppRepository\StateRepository-Machine.srd");
    s += &format!("|repo{}", mtime(&repo).unwrap_or(0));
    s
}

pub fn watch_dirs() -> Vec<PathBuf> {
    gaming_roots()
}

/// One installed package that is a game.
#[derive(Debug, Clone)]
pub struct PackageGame {
    pub name: String,
    pub identity: String,
    pub family: String,
    pub aumid: String,
    pub installed: PathBuf,
}

#[cfg(windows)]
pub fn packages() -> Vec<PackageGame> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    let mut out = Vec::new();
    let Ok(pm) = PackageManager::new() else { return out };
    // Main packages only: frameworks, resource packs and optional packages (game expansions) stay out
    let Ok(list) = pm.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main) else { return out };
    for p in list {
        let skip = p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true) || p.IsBundle().unwrap_or(false);
        if skip {
            continue;
        }
        let Ok(path) = p.InstalledPath() else { continue };
        let installed = PathBuf::from(path.to_string());
        if config_in(&installed).is_none() {
            continue;
        }
        let Ok(entries) = p.GetAppListEntries() else { continue };
        let Some(entry) = entries.into_iter().next() else { continue };
        let Ok(aumid) = entry.AppUserModelId() else { continue };
        let (identity, family) = match p.Id() {
            Ok(id) => (id.Name().map(|s| s.to_string()).unwrap_or_default(), id.FamilyName().map(|s| s.to_string()).unwrap_or_default()),
            Err(_) => continue,
        };
        let name = entry.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string())
            .or_else(|_| p.DisplayName().map(|s| s.to_string()))
            .unwrap_or_default();
        out.push(PackageGame { name, identity, family, aumid: aumid.to_string(), installed });
    }
    out
}

#[cfg(not(windows))]
pub fn packages() -> Vec<PackageGame> {
    vec![]
}

/// Builds the game list from the packages and the XboxGames folders.
pub fn combine(pkgs: Vec<PackageGame>, folders: &HashMap<String, (PathBuf, GameConfig)>) -> Vec<Game> {
    let mut games = Vec::new();
    for p in pkgs {
        let cfg_from_pkg = config_in(&p.installed)
            .and_then(|c| fs::read(c).ok())
            .map(|b| parse_config(&crate::util::lossy_text(&b)))
            .unwrap_or_default();
        let (content, cfg) = match folders.get(&p.identity.to_lowercase()) {
            Some((dir, c)) => (dir.clone(), c.clone()),
            None => (config_in(&p.installed).and_then(|c| c.parent().map(Path::to_path_buf)).unwrap_or(p.installed.clone()), cfg_from_pkg),
        };
        let name = if !p.name.is_empty() && !p.name.starts_with("ms-resource:") { p.name.clone() } else { cfg.display_name.clone() };
        if name.is_empty() {
            continue;
        }
        let mut g = Game::new(format!("xbox:{}", p.family), Source::Xbox, clean_name(&name));
        let game_dir = if content.file_name().is_some_and(|n| n.eq_ignore_ascii_case("content")) {
            content.parent().map(Path::to_path_buf).unwrap_or(content.clone())
        } else {
            content.clone()
        };
        g.install_dir = Some(game_dir.to_string_lossy().into_owned());
        g.match_dirs = vec![game_dir.to_string_lossy().into_owned()];
        if norm_path(&p.installed.to_string_lossy()) != norm_path(&game_dir.to_string_lossy()) {
            g.match_dirs.push(p.installed.to_string_lossy().into_owned());
        }
        g.match_exes = cfg.exes.clone();
        g.launch = Some(Launch::Apps { aumid: p.aumid.clone() });
        g.store_id = cfg.store_id.clone();
        g.description = cfg.description.clone().filter(|d| !d.eq_ignore_ascii_case(&name));
        let logo = cfg.logo.as_ref().map(|l| content.join(l)).filter(|p| p.is_file());
        g.local_art = LocalArt { icon: logo.map(|p| p.to_string_lossy().into_owned()), ..Default::default() };
        games.push(g);
    }
    games.sort_by(|a, b| a.id.cmp(&b.id));
    games.dedup_by(|a, b| a.id == b.id);
    games
}

pub fn read(prev: &[Game]) -> Vec<Game> {
    let _ = prev;
    combine(packages(), &folder_games())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Game configVersion="1">
  <Identity Name="Studio.FakeRacer" Publisher="CN=Studio" Version="1.0.0.0" />
  <ExecutableList><Executable Name="bin\FakeRacer.exe" Id="Game" OverrideDisplayName="Fake Racer" /></ExecutableList>
  <ShellVisuals DefaultDisplayName="Fake Racer" Square150x150Logo="Logo.png" StoreLogo="Store.png" Description="Drive fast" />
  <StoreId>9ABCDEF12345</StoreId>
</Game>"#;
        let c = parse_config(xml);
        assert_eq!(c.identity, "Studio.FakeRacer");
        assert_eq!(c.exes, vec!["fakeracer.exe"]);
        assert_eq!(c.display_name, "Fake Racer");
        assert_eq!(c.store_id.as_deref(), Some("9ABCDEF12345"));
        assert_eq!(c.logo.as_deref(), Some("Logo.png"));
    }
}
