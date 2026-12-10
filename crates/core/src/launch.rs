//! Turns a game's launch rule into the exact command, and runs it. `plan` never runs anything (the tests and the
//! `--plan` switch print it).

use crate::model::{Game, Launch};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Plan {
    /// Program to start, or the link to open through the shell when `shell` is true.
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub shell: bool,
}

impl Plan {
    /// The command as one line, the way it would be typed.
    pub fn display(&self) -> String {
        let mut parts = vec![quote(&self.program)];
        parts.extend(self.args.iter().map(|a| quote(a)));
        parts.join(" ")
    }
}

fn quote(s: &str) -> String {
    if s.contains(' ') || s.is_empty() {
        format!("\"{s}\"")
    } else {
        s.to_string()
    }
}

/// The command for a game, using the person's chosen .exe when there is one.
pub fn plan(game: &Game, exe_override: Option<&str>) -> Result<Plan, String> {
    if let Some(exe) = exe_override.filter(|e| !e.is_empty()) {
        let cwd = std::path::Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned());
        return Ok(Plan { program: exe.to_string(), args: vec![], cwd, shell: false });
    }
    match game.launch.as_ref().ok_or("no launch rule")? {
        Launch::Uri { uri } => Ok(Plan { program: uri.clone(), args: vec![], cwd: None, shell: true }),
        Launch::Apps { aumid } => Ok(Plan {
            program: "explorer.exe".into(),
            args: vec![format!("shell:AppsFolder\\{aumid}")],
            cwd: None,
            shell: false,
        }),
        Launch::Exe { exe, args, cwd } => {
            Ok(Plan { program: exe.clone(), args: args.clone(), cwd: Some(cwd.clone()).filter(|c| !c.is_empty()), shell: false })
        }
    }
}

/// Starts the plan. Errors are written for the person to read.
pub fn run(p: &Plan) -> Result<(), String> {
    if p.shell {
        return shell_open(&p.program);
    }
    if p.program != "explorer.exe" && !std::path::Path::new(&p.program).is_file() {
        return Err(format!("not found: {}", p.program));
    }
    let mut cmd = std::process::Command::new(&p.program);
    cmd.args(&p.args);
    if let Some(c) = &p.cwd {
        cmd.current_dir(c);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn shell_open(target: &str) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute failed ({})", r.0 as isize))
    }
}

#[cfg(not(windows))]
pub fn shell_open(_target: &str) -> Result<(), String> {
    Err("not supported".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    #[test]
    fn plans() {
        let mut g = Game::new("steam:9".into(), Source::Steam, "G".into());
        g.launch = Some(Launch::Uri { uri: "steam://rungameid/9".into() });
        let p = plan(&g, None).unwrap();
        assert!(p.shell);
        assert_eq!(p.display(), "steam://rungameid/9");

        g.launch = Some(Launch::Apps { aumid: "Pub.Game_abc!App".into() });
        assert_eq!(plan(&g, None).unwrap().display(), r"explorer.exe shell:AppsFolder\Pub.Game_abc!App");

        g.launch = Some(Launch::Exe { exe: r"X:\Emu\Cemu.exe".into(), args: vec!["-f".into(), "-g".into(), r"X:\My Roms\a.wua".into()], cwd: r"X:\Emu".into() });
        let p = plan(&g, None).unwrap();
        assert_eq!(p.display(), r#"X:\Emu\Cemu.exe -f -g "X:\My Roms\a.wua""#);
        assert_eq!(p.cwd.as_deref(), Some(r"X:\Emu"));

        let p = plan(&g, Some(r"X:\Other\game.exe")).unwrap();
        assert_eq!((p.program.as_str(), p.cwd.as_deref()), (r"X:\Other\game.exe", Some(r"X:\Other")));
    }
}
