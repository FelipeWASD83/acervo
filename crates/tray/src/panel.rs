//! `\\.\pipe\Acervo.Panel.<session>`: how a control panel of the same person (Leme) sees the last games and the one
//! being played, and opens one of them. One JSON per line; the contract is in leme/docs/contrato-dos-apps.md. It is
//! not `Acervo.Bar`, which belongs to the island's bar. Nothing runs here while nobody asks: one thread sleeps until
//! somebody connects.

use acervo_core::db::{Db, Meta, Session};
use acervo_core::model::Game;
use acervo_core::settings::Settings;
use acervo_core::{hours, launch, library, paths, util};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const VERSION: i64 = 1;
const PLACES: u32 = 6;
const LONGEST: usize = 64 * 1024;
const LINE: Duration = Duration::from_secs(3);
const STEP: Duration = Duration::from_millis(10);
const MOST: usize = 12;

/// The games open now, each with when it started, and how many times something changed.
static NOW: Mutex<(Vec<(String, i64)>, u64)> = Mutex::new((Vec::new(), 0));
static CHANGED: Condvar = Condvar::new();

/// The watcher tells what is open, every time it may have changed.
pub fn changed(open: Vec<(String, i64)>) {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    now.0 = open;
    now.1 += 1;
    CHANGED.notify_all();
}

pub fn start(log: fn(&str)) {
    let mut session = 0;
    unsafe {
        let _ = ProcessIdToSessionId(std::process::id(), &mut session);
    }
    // tests use a name of their own, so nobody meets them
    let name = match std::env::var("ACERVO_PANEL_PIPE") {
        Ok(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => format!("Acervo.Panel.{session}{}", paths::instance_suffix()),
    };
    std::thread::spawn(move || accept(&format!(r"\\.\pipe\{name}"), log));
}

struct Conn(HANDLE);
unsafe impl Send for Conn {}

impl Drop for Conn {
    fn drop(&mut self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Only this person, and never through the network.
fn rules() -> windows::core::Result<PSECURITY_DESCRIPTOR> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut size = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
        let mut all = vec![0u64; (size as usize).div_ceil(8).max(1)];
        let got = GetTokenInformation(token, TokenUser, Some(all.as_mut_ptr() as *mut _), size, &mut size);
        let _ = CloseHandle(token);
        got?;
        let mut text = PWSTR::null();
        ConvertSidToStringSidW((*(all.as_ptr() as *const TOKEN_USER)).User.Sid, &mut text)?;
        let me = text.to_string().unwrap_or_default();
        let _ = LocalFree(Some(HLOCAL(text.0 as *mut _)));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let sddl = HSTRING::from(format!("O:{me}D:P(D;;GA;;;NU)(A;;GA;;;{me})"));
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None)?;
        Ok(sd)
    }
}

fn make(name: &str, sd: PSECURITY_DESCRIPTOR, first: bool) -> windows::core::Result<Conn> {
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
    // the first one makes sure nobody took the name before
    let open = FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | if first { FILE_FLAG_FIRST_PIPE_INSTANCE.0 } else { 0 });
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let h = unsafe { CreateNamedPipeW(&HSTRING::from(name), open, mode, PLACES, 64 * 1024, 4096, 0, Some(&sa)) };
    if h.is_invalid() {
        return Err(windows::core::Error::from_thread());
    }
    Ok(Conn(h))
}

fn accept(name: &str, log: fn(&str)) {
    let sd = match rules() {
        Ok(sd) => sd,
        Err(e) => return log(&format!("panel: no rules for the pipe: {e}")),
    };
    let (mut first, mut failures) = (true, 0);
    loop {
        match make(name, sd, first) {
            Ok(c) => {
                (first, failures) = (false, 0);
                let ok = unsafe { ConnectNamedPipe(c.0, None) };
                if ok.is_ok() || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
                    std::thread::spawn(move || {
                        let _ = serve(&c);
                    });
                }
            }
            Err(e) => {
                // all the places taken is normal for a moment; anything else is told once
                failures += 1;
                if failures == 5 {
                    log(&format!("panel: the pipe did not open: {e}"));
                }
                std::thread::sleep(if failures < 5 { Duration::from_millis(200) } else { Duration::from_secs(10) });
            }
        }
    }
}

fn say(c: &Conn, line: &str) -> windows::core::Result<()> {
    let bytes = format!("{line}\n").into_bytes();
    let mut from = 0;
    while from < bytes.len() {
        let mut n = 0;
        unsafe { WriteFile(c.0, Some(&bytes[from..]), Some(&mut n), None) }?;
        from += n as usize;
    }
    Ok(())
}

/// How many bytes wait to be read; an error when the other side left.
fn waiting(c: &Conn) -> windows::core::Result<u32> {
    let mut ready = 0;
    unsafe { PeekNamedPipe(c.0, None, 0, None, Some(&mut ready), None) }?;
    Ok(ready)
}

/// One line, or nothing when it did not come in time, or is too long.
fn hear(c: &Conn) -> windows::core::Result<Option<String>> {
    let start = Instant::now();
    let mut all: Vec<u8> = Vec::new();
    while start.elapsed() < LINE {
        let ready = waiting(c)?;
        if ready == 0 {
            std::thread::sleep(STEP);
            continue;
        }
        let mut some = vec![0u8; ready.min(16 * 1024) as usize];
        let mut n = 0;
        unsafe { ReadFile(c.0, Some(&mut some), Some(&mut n), None) }?;
        all.extend_from_slice(&some[..n as usize]);
        if let Some(end) = all.iter().position(|b| *b == b'\n').filter(|e| *e <= LONGEST) {
            return Ok(Some(String::from_utf8_lossy(&all[..end]).into_owned()));
        }
        if all.len() > LONGEST {
            break;
        }
    }
    Ok(None)
}

fn serve(c: &Conn) -> windows::core::Result<()> {
    let Some(line) = hear(c)? else { return Ok(()) };
    let mut seen = NOW.lock().unwrap_or_else(|e| e.into_inner()).1;
    let asked = understand(&line);
    let mut last = match &asked {
        Ok(Asked::Watch) => tell(Ok(state())),
        Ok(Asked::Play(id)) => tell(play(id).map(|()| state())),
        Err(why) => tell(Err(why)),
    };
    say(c, &last)?;
    if !matches!(asked, Ok(Asked::Watch)) {
        // closing first would throw away what was not read yet: the other side closes
        let start = Instant::now();
        while start.elapsed() < LINE && waiting(c).is_ok() {
            std::thread::sleep(STEP);
        }
        return Ok(());
    }
    loop {
        let news = {
            let now = NOW.lock().unwrap_or_else(|e| e.into_inner());
            let (now, _) = CHANGED.wait_timeout_while(now, Duration::from_secs(1), |n| n.1 == seen).unwrap_or_else(|e| e.into_inner());
            let news = now.1 != seen;
            seen = now.1;
            news
        };
        // nothing else is expected on this line: anything that comes, or its end, ends it
        if waiting(c)? > 0 {
            return Ok(());
        }
        if news {
            let line = tell(Ok(state()));
            if line != last {
                say(c, &line)?;
                last = line;
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Asked {
    Watch,
    Play(String),
}

/// Only what is on this list does anything.
fn understand(line: &str) -> Result<Asked, &'static str> {
    let v: Value = serde_json::from_str(line).map_err(|_| "bad")?;
    if !v.is_object() {
        return Err("bad");
    }
    if v["v"].as_i64() != Some(VERSION) {
        return Err("unknown");
    }
    match v["do"].as_str() {
        Some("watch") => Ok(Asked::Watch),
        Some("play") => v["id"].as_str().filter(|i| !i.is_empty()).map(|i| Asked::Play(i.into())).ok_or("bad"),
        _ => Err("unknown"),
    }
}

fn tell(what: Result<Value, &str>) -> String {
    let mut v = what.unwrap_or_else(|why| json!({ "why": why, "ok": false }));
    v["v"] = json!(VERSION);
    if v["ok"].is_null() {
        v["ok"] = json!(true);
    }
    v.to_string()
}

struct Shelf {
    games: Vec<Game>,
    meta: HashMap<String, Meta>,
    sessions: Vec<Session>,
}

fn shelf() -> Shelf {
    let db = Db::open().ok();
    Shelf {
        games: library::load().map(|l| l.games).unwrap_or_default(),
        meta: db.as_ref().and_then(|d| d.meta_all().ok()).unwrap_or_default(),
        sessions: db.as_ref().and_then(|d| d.sessions().ok()).unwrap_or_default(),
    }
}

fn state() -> Value {
    let open = NOW.lock().unwrap_or_else(|e| e.into_inner()).0.clone();
    let prefer = Settings::load().sgdb_prefer.iter().any(|k| k == "cover");
    describe(&shelf(), &open, util::now_secs(), prefer, &paths::art_dir())
}

fn describe(s: &Shelf, open: &[(String, i64)], now: i64, prefer: bool, art: &Path) -> Value {
    let mut of: HashMap<&str, Vec<&Session>> = HashMap::new();
    for x in &s.sessions {
        of.entry(&x.game_id).or_default().push(x);
    }
    // a hidden game is not on the shelf, not even while it is played
    let shown = |g: &&Game| !s.meta.get(&g.id).is_some_and(|m| m.hidden);
    let mut recent: Vec<(i64, &Game)> = s
        .games
        .iter()
        .filter(shown)
        .filter_map(|g| {
            let running = open.iter().any(|(id, _)| *id == g.id);
            let last = hours::stats(g, of.get(g.id.as_str()).map(Vec::as_slice).unwrap_or_default(), running, now).last_played;
            let last = if running { Some(now) } else { last };
            last.filter(|t| *t > 0).map(|t| (t, g))
        })
        .collect();
    recent.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
    let games: Vec<Value> = recent
        .iter()
        .take(MOST)
        .map(|(_, g)| json!({ "id": g.id, "name": g.name, "cover": cover(g, prefer, art).map(|p| p.to_string_lossy().into_owned()) }))
        .collect();
    let playing = open
        .iter()
        .filter_map(|(id, since)| s.games.iter().filter(shown).find(|g| g.id == *id).map(|g| (since, g)))
        .max_by_key(|(since, _)| **since)
        .map(|(since, g)| json!({ "id": g.id, "name": g.name, "since": since }));
    json!({ "recent": games, "playing": playing })
}

/// The picture the shelf shows for the game, in the same order as `resolve_in` of the app's art.rs.
fn cover(g: &Game, prefer: bool, art: &Path) -> Option<PathBuf> {
    let files: Vec<PathBuf> = std::fs::read_dir(art.join(util::safe_id(&g.id))).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let find = |stem: &str| files.iter().find(|p| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem))).cloned();
    let local = |p: &Option<String>| p.as_ref().map(PathBuf::from).filter(|p| p.is_file());
    find("own-cover")
        .or_else(|| if prefer { find("sgdb-cover") } else { None })
        .or_else(|| local(&g.local_art.cover))
        .or_else(|| find("sgdb-cover"))
        .or_else(|| find("store-cover"))
        .or_else(|| local(&g.local_art.square))
}

/// Opens a game of the shelf, by the same plan as the app's button. What comes from outside is only which one.
fn play(id: &str) -> Result<(), &'static str> {
    let s = shelf();
    let exe = s.meta.get(id).and_then(|m| m.exe.clone());
    let g = s.games.iter().find(|g| g.id == id && !s.meta.get(id).is_some_and(|m| m.hidden)).ok_or("none")?;
    let plan = launch::plan(g, exe.as_deref()).map_err(|_| "no")?;
    launch::run(&plan).map_err(|e| {
        paths::log_line("tray", &format!("panel: play {id} failed: {e}"));
        "none"
    })?;
    paths::log_line("tray", &format!("panel: play {id}: {}", plan.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acervo_core::model::Source;

    fn session(game: &str, start: i64, end: i64) -> Session {
        Session { id: 0, game_id: game.into(), start, end, closed: true, steam_baseline: None }
    }

    #[test]
    fn only_what_is_on_the_list() {
        assert_eq!(understand(r#"{"v":1,"do":"watch"}"#), Ok(Asked::Watch));
        assert_eq!(understand(r#"{"v":1,"do":"play","id":"steam:1","more":2}"#), Ok(Asked::Play("steam:1".into())));
        for (line, why) in [("junk", "bad"), ("[1]", "bad"), (r#"{"v":1,"do":"play"}"#, "bad"), (r#"{"v":1,"do":"run","id":"cmd"}"#, "unknown"), (r#"{"v":2,"do":"watch"}"#, "unknown"), ("{}", "unknown")] {
            assert_eq!(understand(line), Err(why), "{line}");
        }
        assert_eq!(serde_json::from_str::<Value>(&tell(Err("none"))).unwrap(), json!({ "v": 1, "ok": false, "why": "none" }));
    }

    #[test]
    fn the_last_ones_first_and_nothing_hidden() {
        let art = std::env::temp_dir().join(format!("acervo-panel-{}", std::process::id()));
        std::fs::create_dir_all(art.join("b")).unwrap();
        for f in ["sgdb-cover.png", "own-cover.jpg", "store-cover.jpg"] {
            std::fs::write(art.join("b").join(f), b"x").unwrap();
        }
        let game = |id: &str| Game::new(id.into(), Source::Steam, id.to_uppercase());
        let mut s = Shelf { games: ["a", "b", "never", "secret"].map(game).into(), meta: HashMap::new(), sessions: vec![session("a", 10, 20), session("b", 30, 40), session("secret", 50, 60)] };
        s.meta.insert("secret".into(), Meta { hidden: true, ..Default::default() });
        let v = describe(&s, &[], 100, false, &art);
        let ids = |v: &Value| v["recent"].as_array().unwrap().iter().map(|g| g["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&v), ["b", "a"]);
        assert!(v["recent"][0]["cover"].as_str().unwrap().ends_with("own-cover.jpg"));
        assert!(v["recent"][1]["cover"].is_null() && v["playing"].is_null());
        let v = describe(&s, &[("a".into(), 90), ("secret".into(), 95)], 100, false, &art);
        assert_eq!(ids(&v), ["a", "b"]);
        assert_eq!(v["playing"], json!({ "id": "a", "name": "A", "since": 90 }));
        std::fs::remove_dir_all(&art).unwrap();
    }
}
