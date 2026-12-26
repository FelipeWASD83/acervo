//! Games the person added by hand: a program (.exe) and a name, kept in `manual.json` in the data folder. Their own
//! pictures are copied by the app into the art folder (`art/<id>/own-<kind>.<ext>`). Nothing here searches the disk:
//! the only paths are the ones the person picked.

use crate::model::{Game, Launch, Source};
use crate::util::{clean_name, hash_hex, norm_path};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ManualGame {
    pub id: String,
    pub name: String,
    pub exe: String,
    /// Launch arguments as typed (split by `split_args` when the game starts).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(default)]
    pub added: i64,
    /// Shelf the game shows under when it is not "added by you": `"claude"` for games Claude Code made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<String>,
}

/// Splits arguments the way a shortcut's target line reads: spaces separate, double quotes keep spaces inside one
/// argument (`-path "X:\My Saves"` gives two).
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

#[derive(Serialize, Deserialize, Default)]
struct ManualFile {
    #[serde(default)]
    games: Vec<ManualGame>,
}

pub fn load() -> Vec<ManualGame> {
    crate::util::read_json::<ManualFile>(&crate::paths::manual_file()).map(|f| f.games).unwrap_or_default()
}

pub fn save(games: &[ManualGame]) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&ManualFile { games: games.to_vec() }).map_err(std::io::Error::other)?;
    crate::util::write_atomic(&crate::paths::manual_file(), &bytes)
}

/// Changes whenever the list changes (the content itself: two saves in the same second still differ).
pub fn signature() -> String {
    std::fs::read(crate::paths::manual_file()).map(|b| hash_hex(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

pub fn to_game(m: &ManualGame) -> Game {
    let source = if m.store.as_deref() == Some(Source::Claude.key()) { Source::Claude } else { Source::Manual };
    let mut g = Game::new(m.id.clone(), source, m.name.clone());
    let dir = Path::new(&m.exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !dir.is_empty() {
        g.install_dir = Some(dir.clone());
        // like the "Outros" games: a program started from the game's folder counts as playing it
        g.match_dirs = vec![dir.clone()];
    }
    g.launch = Some(Launch::Exe { exe: m.exe.clone(), args: split_args(&m.args), cwd: dir });
    g.src = Some(m.exe.clone());
    g
}

pub fn read(_prev: &[Game]) -> Vec<Game> {
    load().iter().map(to_game).collect()
}

/// The id for a new entry: the same program gets the same id back (so its hours return if it is added again), and an
/// id still in use gets a number after it.
pub fn new_id(exe: &str, taken: &[ManualGame]) -> String {
    let base = format!("manual:{}", hash_hex(&norm_path(exe)));
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|g| g.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Program names that say nothing about the game; the folder name is used instead.
const GENERIC: &[&str] = &["game", "launcher", "start", "play", "main", "app", "run", "client", "bin", "win64", "x64"];
/// Folders a game keeps its program in, skipped when looking for the game's own folder.
const BUILD_DIRS: &[&str] = &["bin", "binaries", "win64", "win32", "x64", "x86", "64", "32", "game", "release", "shipping"];

/// A name to start the field with: the program's own name, or its folder's when the program is called "game.exe" or
/// is an Unreal build ("Name-Win64-Shipping.exe").
pub fn suggest_name(exe: &Path) -> String {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let low = stem.to_lowercase();
    let shipping = low.ends_with("-win64-shipping") || low.ends_with("_shipping") || low.ends_with("-shipping");
    if !shipping && low.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !GENERIC.contains(&low.as_str()) {
        return clean_name(&stem.replace(['_'], " "));
    }
    for dir in exe.ancestors().skip(1) {
        let Some(n) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { break };
        if !BUILD_DIRS.contains(&n.to_lowercase().as_str()) {
            return clean_name(&n);
        }
    }
    // only build folders up to the drive: the program's name without the build suffix
    let cut = ["-win64-shipping", "_shipping", "-shipping"].iter().find_map(|s| low.strip_suffix(s)).map(str::len).unwrap_or(stem.len());
    clean_name(&stem[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(suggest_name(Path::new(r"X:\Jogos\Caverna Falsa\CavernaFalsa.exe")), "CavernaFalsa");
        assert_eq!(suggest_name(Path::new(r"X:\Jogos\Caverna Falsa\game.exe")), "Caverna Falsa");
        assert_eq!(suggest_name(Path::new(r"X:\Jogos\Ponte Inventada\Binaries\Win64\Ponte-Win64-Shipping.exe")), "Ponte Inventada");
        assert_eq!(suggest_name(Path::new(r"X:\Jogos\Rio_de_Teste.exe")), "Rio de Teste");
    }

    #[test]
    fn game_and_ids() {
        let m = ManualGame { id: "manual:1".into(), name: "Caverna".into(), exe: r"X:\Jogos\Caverna\caverna.exe".into(), args: String::new(), added: 0, store: None };
        let g = to_game(&m);
        assert_eq!(g.source, Some(Source::Manual));
        assert_eq!(g.install_dir.as_deref(), Some(r"X:\Jogos\Caverna"));
        assert_eq!(g.match_dirs, [r"X:\Jogos\Caverna"]);
        let p = crate::launch::plan(&g, None).unwrap();
        assert_eq!((p.program.as_str(), p.cwd.as_deref()), (r"X:\Jogos\Caverna\caverna.exe", Some(r"X:\Jogos\Caverna")));

        let a = new_id(r"X:\Jogos\Caverna\caverna.exe", &[]);
        assert_eq!(a, new_id(r"x:\jogos\caverna\CAVERNA.EXE", &[]));
        let taken = [ManualGame { id: a.clone(), ..m.clone() }];
        assert_eq!(new_id(r"X:\Jogos\Caverna\caverna.exe", &taken), format!("{a}-2"));

        let with_args = ManualGame { args: r#"-windowed  -path "X:\Meus Saves" -lang=pt"#.into(), ..m.clone() };
        let p = crate::launch::plan(&to_game(&with_args), None).unwrap();
        assert_eq!(p.args, ["-windowed", "-path", r"X:\Meus Saves", "-lang=pt"]);
        assert_eq!(p.display(), r#"X:\Jogos\Caverna\caverna.exe -windowed -path "X:\Meus Saves" -lang=pt"#);
        // an old file without the field reads as no arguments
        let old: ManualGame = serde_json::from_str(r#"{"id":"manual:1","name":"C","exe":"X:\\c.exe","added":1}"#).unwrap();
        assert!(old.args.is_empty() && old.store.is_none());

        let made = ManualGame { store: Some("claude".into()), ..m.clone() };
        assert_eq!(to_game(&made).source, Some(Source::Claude));
        assert_eq!(to_game(&made).match_dirs, to_game(&m).match_dirs);
    }

    #[test]
    fn args() {
        assert_eq!(split_args(""), Vec::<String>::new());
        assert_eq!(split_args("  -a   -b "), ["-a", "-b"]);
        assert_eq!(split_args(r#"-x="a b" "" c"#), ["-x=a b", "", "c"]);
    }
}
