//! Games without a store, from folders the person chose: each subfolder (one level in) is a candidate, unless a store
//! already brought that folder. The main .exe is guessed and can be changed on the game page.

use crate::model::{Game, Launch, Source};
use crate::util::{clean_name, hash_hex, mtime, norm_path};
use std::fs;
use std::path::{Path, PathBuf};

/// Name parts that mark an .exe as something other than the game.
const NOT_THE_GAME: &[&str] = &[
    "unins", "setup", "install", "redist", "vcredist", "vc_redist", "dxsetup", "directx", "dotnet", "crash", "report",
    "helper", "updater", "update", "uninstall", "easyanticheat_setup", "be_service", "cefprocess", "webhelper",
    "unitycrashhandler", "notification", "prereq", "touchup", "launcherpatcher", "benchmark",
];
const SKIP_DIRS: &[&str] = &["_commonredist", "redist", "redistributables", "directx", "vcredist", "__installer", "support", "_redist", "dotnet"];

pub fn signature(folders: &[String]) -> String {
    let mut s = String::new();
    for f in folders {
        if let Ok(rd) = fs::read_dir(f) {
            let mut v: Vec<String> = rd.flatten().map(|e| format!("{}:{}", e.path().display(), mtime(&e.path()).unwrap_or(0))).collect();
            v.sort();
            s += &v.join("|");
        }
        s += "#";
    }
    s
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Scores an .exe as the likely game program: bigger and named like the folder wins; helpers lose.
pub fn score(exe: &Path, size: u64, folder_name: &str, depth: usize) -> i64 {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    if NOT_THE_GAME.iter().any(|w| stem.contains(w)) {
        return i64::MIN / 2;
    }
    let mut s = (size / 1_000_000).min(500) as i64; // up to 500 points for size
    let fw = words(folder_name);
    let ew = words(&stem);
    let common = ew.iter().filter(|w| fw.contains(w)).count() as i64;
    s += common * 300;
    let compact_f: String = fw.concat();
    let compact_e: String = ew.concat();
    if !compact_e.is_empty() && (compact_f.contains(&compact_e) || compact_e.contains(&compact_f)) {
        s += 400;
    }
    if stem.ends_with("-win64-shipping") || stem.ends_with("_shipping") {
        s += 100;
    }
    if stem.contains("launcher") {
        s -= 150;
    }
    s - depth as i64 * 60
}

/// The .exe files of a game folder, up to three levels down, best guess first.
pub fn exe_candidates(dir: &Path) -> Vec<(PathBuf, i64)> {
    let folder_name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if depth < 3 && !SKIP_DIRS.contains(&n.as_str()) {
                    stack.push((p, depth + 1));
                }
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                let sc = score(&p, size, &folder_name, depth);
                if sc > i64::MIN / 4 {
                    found.push((p, sc));
                }
            }
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found
}

pub fn game_id(dir: &str) -> String {
    format!("other:{}", hash_hex(&norm_path(dir)))
}

/// Candidates from the chosen folders, minus the folders a store already brought (`known_dirs`, normalised).
pub fn read(folders: &[String], known_dirs: &[String], prev: &[Game]) -> Vec<Game> {
    let mut out = Vec::new();
    for f in folders {
        let Ok(rd) = fs::read_dir(f) else { continue };
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let dir = e.path();
            let ds = dir.to_string_lossy().into_owned();
            let nd = norm_path(&ds);
            if known_dirs.iter().any(|k| crate::util::is_under(&nd, k) || crate::util::is_under(k, &nd)) {
                continue;
            }
            let id = game_id(&ds);
            let m = mtime(&dir);
            if let Some(p) = prev.iter().find(|g| g.id == id && g.src_mtime == m) {
                out.push(p.clone());
                continue;
            }
            let cands = exe_candidates(&dir);
            let Some((exe, _)) = cands.first() else { continue };
            let name = clean_name(&e.file_name().to_string_lossy());
            let mut g = Game::new(id, Source::Other, name);
            g.install_dir = Some(ds.clone());
            g.match_dirs = vec![ds.clone()];
            let cwd = exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or(ds.clone());
            g.launch = Some(Launch::Exe { exe: exe.to_string_lossy().into_owned(), args: vec![], cwd });
            g.exe_guessed = true;
            g.src = Some(ds);
            g.src_mtime = m;
            out.push(g);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_game_exe() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Hollow Fake");
        fs::create_dir_all(root.join("_CommonRedist")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("_CommonRedist").join("vcredist_x64.exe"), vec![0u8; 3_000_000]).unwrap();
        fs::write(root.join("UnityCrashHandler64.exe"), vec![0u8; 2_000_000]).unwrap();
        fs::write(root.join("unins000.exe"), vec![0u8; 3_000_000]).unwrap();
        fs::write(root.join("HollowFake.exe"), vec![0u8; 700_000]).unwrap();
        fs::write(root.join("bin").join("tool.exe"), vec![0u8; 1_000_000]).unwrap();
        let c = exe_candidates(&root);
        assert_eq!(c[0].0.file_name().unwrap(), "HollowFake.exe");
        assert!(c.iter().all(|(p, _)| !p.to_string_lossy().contains("unins")));
    }

    #[test]
    fn skips_store_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("Store Game");
        let b = tmp.path().join("Loose Game");
        for d in [&a, &b] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join("game.exe"), b"x").unwrap();
        }
        let games = read(&[tmp.path().to_string_lossy().into_owned()], &[norm_path(&a.to_string_lossy())], &[]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].name, "Loose Game");
        assert!(games[0].exe_guessed);
    }
}
