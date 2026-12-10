//! Which game a running process belongs to: its .exe inside a game's folder, a packaged game's own .exe name, or an
//! emulator whose command line names a game file.

use crate::model::Game;
use crate::util::{is_under, norm_path};

pub struct Matcher {
    dirs: Vec<(String, String)>,
    exes: Vec<(String, String)>,
    emulators: Vec<(String, String, String)>,
}

impl Matcher {
    pub fn new(games: &[Game]) -> Matcher {
        let mut dirs = Vec::new();
        let mut exes = Vec::new();
        let mut emulators = Vec::new();
        for g in games {
            for d in &g.match_dirs {
                let n = norm_path(d);
                // a drive root or a very short path would swallow everything
                if n.len() > 4 {
                    dirs.push((n, g.id.clone()));
                }
            }
            for e in &g.match_exes {
                exes.push((e.to_lowercase(), g.id.clone()));
            }
            if let Some(em) = &g.emulator {
                emulators.push((norm_path(&em.emulator_exe), norm_path(&em.game_path), g.id.clone()));
            }
        }
        // deepest folder first, so a game inside another game's folder wins
        dirs.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Matcher { dirs, exes, emulators }
    }

    pub fn is_empty(&self) -> bool {
        self.dirs.is_empty() && self.exes.is_empty() && self.emulators.is_empty()
    }

    /// True when the .exe is one of the emulators (its command line is then needed).
    pub fn is_emulator(&self, exe_path: &str) -> bool {
        let n = norm_path(exe_path);
        self.emulators.iter().any(|(e, _, _)| *e == n)
    }

    /// The game id of a process, given its full .exe path and (for emulators) its command line.
    pub fn find(&self, exe_path: &str, command_line: Option<&str>) -> Option<String> {
        let n = norm_path(exe_path);
        let emus: Vec<_> = self.emulators.iter().filter(|(e, _, _)| *e == n).collect();
        if !emus.is_empty() {
            let cl = norm_path(command_line?);
            // the longest game path that appears in the command line
            return emus.iter().filter(|(_, g, _)| cl.contains(g.as_str())).max_by_key(|(_, g, _)| g.len()).map(|(_, _, id)| id.clone());
        }
        if let Some((_, id)) = self.dirs.iter().find(|(d, _)| is_under(&n, d)) {
            return Some(id.clone());
        }
        let file = n.rsplit('\\').next().unwrap_or(&n);
        self.exes.iter().find(|(e, _)| e == file).map(|(_, id)| id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EmulatorMatch, Source};

    fn g(id: &str, dirs: &[&str], exes: &[&str]) -> Game {
        let mut g = Game::new(id.into(), Source::Steam, id.into());
        g.match_dirs = dirs.iter().map(|s| s.to_string()).collect();
        g.match_exes = exes.iter().map(|s| s.to_string()).collect();
        g
    }

    #[test]
    fn matches() {
        let mut emu1 = Game::new("cartucho:a".into(), Source::Cartucho, "A".into());
        emu1.emulator = Some(EmulatorMatch { emulator_exe: r"X:\Emu\Cemu.exe".into(), game_path: r"X:\Roms\A.wua".into() });
        let mut emu2 = Game::new("cartucho:b".into(), Source::Cartucho, "B".into());
        emu2.emulator = Some(EmulatorMatch { emulator_exe: r"X:\Emu\Cemu.exe".into(), game_path: r"X:\Roms\B.wua".into() });
        let m = Matcher::new(&[
            g("steam:1", &[r"D:\SteamLibrary\steamapps\common\Big"], &[]),
            g("steam:2", &[r"D:\SteamLibrary\steamapps\common\Big\Tools\Editor"], &[]),
            g("xbox:x", &[r"C:\XboxGames\Racer"], &["racer.exe"]),
            emu1,
            emu2,
        ]);
        assert_eq!(m.find(r"d:\steamlibrary\steamapps\common\big\bin\big.exe", None).as_deref(), Some("steam:1"));
        assert_eq!(m.find(r"D:\SteamLibrary\steamapps\common\Big\Tools\Editor\e.exe", None).as_deref(), Some("steam:2"));
        assert_eq!(m.find(r"D:\SteamLibrary\steamapps\common\Bigger\b.exe", None), None);
        assert_eq!(m.find(r"C:\Program Files\WindowsApps\Pkg\Racer.exe", None).as_deref(), Some("xbox:x"));
        assert_eq!(m.find(r"X:\Emu\Cemu.exe", Some(r#""X:\Emu\Cemu.exe" -f -g "X:\Roms\B.wua""#)).as_deref(), Some("cartucho:b"));
        assert_eq!(m.find(r"X:\Emu\Cemu.exe", Some(r#""X:\Emu\Cemu.exe""#)), None);
        assert!(m.is_emulator(r"x:\emu\cemu.exe"));
    }
}
