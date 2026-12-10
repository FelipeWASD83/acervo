//! Cartucho (an emulator launcher): its game list and covers live in %USERPROFILE%\.cartucho (or CARTUCHO_HOME).
//! Read only, never written. Each game opens the way Cartucho opens it: the emulator of its kind with
//! `-f -g "<game>"` from the emulator's folder, or a native PC game's own .exe from its folder.

use crate::model::{EmulatorMatch, Game, Launch, LocalArt, Source};
use crate::util::mtime;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct CGame {
    id: String,
    name: String,
    emulator: String,
    path: String,
    cover: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct CLibrary {
    games: Vec<CGame>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct CSettings {
    emulator_paths: HashMap<String, String>,
}

pub fn data_dir() -> Option<PathBuf> {
    let d = match std::env::var("ACERVO_CARTUCHO_DIR").or_else(|_| std::env::var("CARTUCHO_HOME")) {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => dirs::home_dir()?.join(".cartucho"),
    };
    d.join("library.json").is_file().then_some(d)
}

pub fn signature() -> String {
    match data_dir() {
        Some(d) => format!(
            "{}|{}|{}",
            mtime(&d.join("library.json")).unwrap_or(0),
            mtime(&d.join("settings.json")).unwrap_or(0),
            mtime(&d.join("covers")).unwrap_or(0)
        ),
        None => "none".into(),
    }
}

pub fn watch_dirs() -> Vec<PathBuf> {
    data_dir().into_iter().collect()
}

/// The same command line Cartucho builds (its Emulator.Arguments): `-f -g "<game>"`.
pub fn emulator_args(game: &str) -> Vec<String> {
    vec!["-f".into(), "-g".into(), game.into()]
}

fn platform(emulator: &str, path: &str) -> &'static str {
    match emulator {
        "cemu" => "Wii U",
        "native" => "PC",
        "fritchii" => {
            if Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("nup")) || switch2_extracted(path) {
                "Switch 2"
            } else {
                "Switch"
            }
        }
        _ => "",
    }
}

/// An extracted Switch game (`...\exefs\main`) is Switch 2 when its shaders are built for NVN2 (what Cartucho checks).
fn switch2_extracted(path: &str) -> bool {
    let p = Path::new(path);
    if !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("main")) {
        return false;
    }
    let Some(root) = p.parent().and_then(Path::parent) else { return false };
    std::fs::read_dir(root.join("romfs").join("Shader"))
        .map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().contains("NVN2")))
        .unwrap_or(false)
}

pub fn read(_prev: &[Game]) -> Vec<Game> {
    let Some(dir) = data_dir() else { return vec![] };
    let Some(lib) = std::fs::read(dir.join("library.json")).ok().and_then(|b| serde_json::from_slice::<CLibrary>(crate::util::lossy_text(&b).as_bytes()).ok()) else {
        return vec![];
    };
    let settings: CSettings = std::fs::read(dir.join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(crate::util::lossy_text(&b).as_bytes()).ok())
        .unwrap_or_default();
    let mut out = Vec::new();
    for c in lib.games {
        if c.id.is_empty() || c.path.is_empty() {
            continue;
        }
        let mut g = Game::new(format!("cartucho:{}", c.id), Source::Cartucho, c.name.clone());
        g.platform = Some(platform(&c.emulator, &c.path).to_string()).filter(|p| !p.is_empty());
        if !c.cover.is_empty() {
            let cover = dir.join("covers").join(&c.cover);
            if cover.is_file() {
                g.local_art = LocalArt { square: Some(cover.to_string_lossy().into_owned()), ..Default::default() };
            }
        }
        let game_path = Path::new(&c.path);
        if c.emulator == "native" {
            let cwd = game_path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            g.launch = Some(Launch::Exe { exe: c.path.clone(), args: vec![], cwd: cwd.clone() });
            g.install_dir = Some(cwd.clone());
            g.match_dirs = vec![cwd];
        } else {
            let exe = settings.emulator_paths.get(&c.emulator).cloned().unwrap_or_default();
            if !exe.is_empty() {
                let cwd = Path::new(&exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                g.launch = Some(Launch::Exe { exe: exe.clone(), args: emulator_args(&c.path), cwd });
                g.emulator = Some(EmulatorMatch { emulator_exe: exe, game_path: c.path.clone() });
            }
            let folder = if game_path.is_dir() { Some(game_path) } else { game_path.parent() };
            g.install_dir = folder.map(|p| p.to_string_lossy().into_owned());
            if game_path.is_file() {
                g.size_bytes = std::fs::metadata(game_path).ok().map(|m| m.len());
            }
        }
        out.push(g);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_library() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        std::fs::create_dir_all(d.join("covers")).unwrap();
        std::fs::write(d.join("covers").join("a.png"), b"png").unwrap();
        std::fs::write(
            d.join("library.json"),
            r#"{"Games":[
                {"Id":"aaa","Name":"Fake Wii U Game","Emulator":"cemu","Path":"X:\\roms\\fake.wua","Cover":"a.png"},
                {"Id":"bbb","Name":"Fake Port","Emulator":"native","Path":"X:\\ports\\fake\\fake.exe","Cover":""},
                {"Id":"ccc","Name":"Fake Switch 2","Emulator":"fritchii","Path":"X:\\roms\\fake2.nup","Cover":""}
            ]}"#,
        )
        .unwrap();
        std::fs::write(d.join("settings.json"), r#"{"EmulatorPaths":{"cemu":"X:\\emus\\Cemu\\Cemu.exe"}}"#).unwrap();
        std::env::set_var("ACERVO_CARTUCHO_DIR", d);
        let g = read(&[]);
        std::env::remove_var("ACERVO_CARTUCHO_DIR");
        assert_eq!(g.len(), 3);
        assert_eq!(
            g[0].launch,
            Some(Launch::Exe {
                exe: "X:\\emus\\Cemu\\Cemu.exe".into(),
                args: vec!["-f".into(), "-g".into(), "X:\\roms\\fake.wua".into()],
                cwd: "X:\\emus\\Cemu".into()
            })
        );
        assert!(g[0].local_art.square.is_some());
        assert_eq!(g[1].launch, Some(Launch::Exe { exe: "X:\\ports\\fake\\fake.exe".into(), args: vec![], cwd: "X:\\ports\\fake".into() }));
        assert_eq!(g[2].platform.as_deref(), Some("Switch 2"));
        assert!(g[2].launch.is_none(), "no emulator path known: no launch");
    }
}
