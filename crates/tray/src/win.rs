use acervo_core::db::Db;
use acervo_core::library;
use acervo_core::matcher::Matcher;
use acervo_core::model::Game;
use acervo_core::settings::Settings;
use acervo_core::{paths, steam, util};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The watcher's window class ("AcervoTrayWindow", plus the test suffix of paths::instance_suffix).
fn class() -> PCWSTR {
    static NAME: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    PCWSTR(NAME.get_or_init(|| format!("AcervoTrayWindow{}\0", paths::instance_suffix()).encode_utf16().collect()).as_ptr())
}
const WM_TRAY: u32 = WM_APP + 1;
const WM_PID_EXIT: u32 = WM_APP + 2;
const WM_RECHECK: u32 = WM_APP + 3;
const TIMER_MINUTE: usize = 1;
const TIMER_REFRESH: usize = 2;
/// Smallest gap between two rereads asked by unknown programs.
const REFRESH_GAP_MS: u64 = 5_000;
const COPYDATA_PID: usize = 0xACE0;
const MENU_OPEN: usize = 10;
const MENU_QUIT: usize = 11;

struct Active {
    session: i64,
    pids: HashSet<u32>,
    /// every process of the session, also the ones that already ended (their frames still count)
    seen: Vec<u32>,
    since: i64,
}

struct State {
    hwnd: HWND,
    db: Option<Db>,
    lib_mtime: Option<i64>,
    games: Vec<Game>,
    matcher: Matcher,
    last_refresh: Option<Instant>,
    refreshing: bool,
    pid_game: HashMap<u32, String>,
    ignored: HashSet<u32>,
    /// Unknown processes seen while the store files are being re-read: checked again afterwards.
    pending: Vec<u32>,
    active: HashMap<String, Active>,
    portuguese: bool,
    taskbar_created: u32,
    last_backup_check: Instant,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

fn log(msg: &str) {
    paths::log_line("tray", msg);
}

pub fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--quit") {
        quit_running();
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--fps-file") {
        // test: --fps-file <trace.etl> <pid> <out.json>
        let pid = args.get(i + 2).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
        let got = args.get(i + 1).and_then(|f| crate::fps::from_file(f, pid));
        if let Some(out) = args.get(i + 3) {
            let _ = std::fs::write(out, serde_json::json!({ "pid": pid, "fps": got }).to_string());
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--simulate-foreground") {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse::<u32>().ok()) {
            simulate(pid);
        }
        return;
    }

    // one watcher per user session
    let mutex = unsafe { CreateMutexW(None, true, &HSTRING::from(format!("Local\\AcervoTray{}", paths::instance_suffix()))) };
    if mutex.is_err() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    paths::ensure_data_dir();
    log("watcher started");
    crate::fps::cleanup();

    let settings = Settings::load();
    let portuguese = match settings.language.as_str() {
        "pt" => true,
        "en" => false,
        _ => (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == 0x16,
    };

    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class(), ..Default::default() };
    unsafe { RegisterClassW(&wc) };
    let hwnd = match unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), class(), w!("Acervo"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(hinst.into()), None) } {
        Ok(h) => h,
        Err(e) => {
            log(&format!("window failed: {e}"));
            return;
        }
    };

    let db = match Db::open() {
        Ok(db) => {
            let _ = db.close_stale();
            let _ = db.daily_backup(&paths::backups_dir(), 14);
            Some(db)
        }
        Err(e) => {
            log(&format!("database failed: {e}"));
            None
        }
    };

    let state = State {
        hwnd,
        db,
        lib_mtime: None,
        games: vec![],
        matcher: Matcher::new(&[]),
        last_refresh: None,
        refreshing: false,
        pid_game: HashMap::new(),
        ignored: HashSet::new(),
        pending: Vec::new(),
        active: HashMap::new(),
        portuguese,
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        last_backup_check: Instant::now(),
    };
    STATE.with(|s| *s.borrow_mut() = Some(state));

    // the library as it is now (only the store files that changed are read; everything when the app never ran)
    {
        let prev = library::load().unwrap_or_default();
        let (snap, rep) = library::refresh(&prev, &settings, prev.games.is_empty());
        if rep.changed || util::mtime(&paths::library_file()).is_none() {
            let _ = library::save(&snap);
        }
    }
    with(reload_library);
    add_icon(hwnd, false);
    write_live();

    let hook = unsafe { SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
    unsafe { SetTimer(Some(hwnd), TIMER_MINUTE, 60_000, None) };

    // games already open when the watcher starts (one look, not a loop)
    scan_running();
    crate::panel::start(log);

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    unsafe {
        let _ = UnhookWinEvent(hook);
    }
    crate::fps::shutdown();
    log("watcher stopped");
}

/// Closes the watcher running from this exe's own folder (another install or version keeps its watcher).
fn quit_running() {
    let mine = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| util::norm_path(&d.to_string_lossy())));
    let mut prev: Option<HWND> = None;
    loop {
        let Ok(h) = (unsafe { FindWindowExW(None, prev, class(), PCWSTR::null()) }) else { break };
        if h.0.is_null() {
            break;
        }
        prev = Some(h);
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let Ok(p) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { continue };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let dir = unsafe { QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }
            .ok()
            .and_then(|_| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])).parent().map(|d| util::norm_path(&d.to_string_lossy())));
        if dir.is_some() && dir == mine {
            unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                WaitForSingleObject(p, 5000);
            }
        }
        unsafe {
            let _ = CloseHandle(p);
        }
    }
}

fn simulate(pid: u32) {
    if let Ok(h) = unsafe { FindWindowW(class(), PCWSTR::null()) } {
        let mut v = pid;
        let cds = COPYDATASTRUCT { dwData: COPYDATA_PID, cbData: 4, lpData: &mut v as *mut u32 as *mut _ };
        unsafe { SendMessageW(h, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(&cds as *const _ as isize))) };
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _event: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if hwnd.0.is_null() {
        return;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid != 0 {
        handle_pid(pid);
    }
}

fn scan_running() {
    // processes already open: matched against the library just read, without asking for more refreshes
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return };
    let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut pids = Vec::new();
    if unsafe { Process32FirstW(snap, &mut e) }.is_ok() {
        loop {
            pids.push(e.th32ProcessID);
            if unsafe { Process32NextW(snap, &mut e) }.is_err() {
                break;
            }
        }
    }
    unsafe {
        let _ = CloseHandle(snap);
    }
    for pid in pids {
        if pid > 4 {
            handle(pid, false);
        }
    }
}

fn image_path(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// The command line of another process (ProcessCommandLineInformation; works with limited query rights).
fn command_line(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u8; 8192];
    let mut ret = 0u32;
    let st = unsafe { NtQueryInformationProcess(h, PROCESSINFOCLASS(60), buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut ret) };
    if st.is_err() {
        return None;
    }
    #[repr(C)]
    struct Us {
        len: u16,
        max: u16,
        buf: *const u16,
    }
    let us = unsafe { &*(buf.as_ptr() as *const Us) };
    if us.buf.is_null() || us.len == 0 {
        return None;
    }
    let s = unsafe { std::slice::from_raw_parts(us.buf, us.len as usize / 2) };
    Some(String::from_utf16_lossy(s))
}

struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}

fn handle_pid(pid: u32) {
    handle(pid, true);
}

fn handle(pid: u32, may_refresh: bool) {
    if pid == std::process::id() {
        return;
    }
    let known = with(|s| s.pid_game.contains_key(&pid) || s.ignored.contains(&pid)).unwrap_or(true);
    if known {
        return;
    }
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) }) else {
        with(|s| s.ignored.insert(pid));
        return;
    };
    let Some(path) = image_path(h) else {
        unsafe {
            let _ = CloseHandle(h);
        }
        with(|s| s.ignored.insert(pid));
        return;
    };
    with(reload_library);
    let found = with(|s| {
        let cl = if s.matcher.is_emulator(&path) { command_line(h) } else { None };
        s.matcher.find(&path, cl.as_deref())
    })
    .flatten();
    let Some(game_id) = found else {
        unsafe {
            let _ = CloseHandle(h);
        }
        with(|s| {
            s.ignored.insert(pid);
            if may_refresh && s.pending.len() < 32 && !s.pending.contains(&pid) {
                s.pending.push(pid);
            }
        });
        if may_refresh {
            maybe_refresh();
        }
        return;
    };

    let now = util::now_secs();
    with(|s| {
        s.pid_game.insert(pid, game_id.clone());
        if let Some(a) = s.active.get_mut(&game_id) {
            a.pids.insert(pid);
            a.seen.push(pid);
            return;
        }
        let baseline = s.games.iter().find(|g| g.id == game_id).and_then(|g| g.steam_appid).map(steam_minutes_now);
        let session = s.db.as_ref().and_then(|db| db.start_session(&game_id, now, baseline, &path).ok()).unwrap_or(-1);
        s.active.insert(game_id.clone(), Active { session, pids: [pid].into_iter().collect(), seen: vec![pid], since: now });
        log(&format!("session {session} started: {game_id} ({path})"));
    });
    crate::fps::watch(pid, log);
    write_live();
    update_tip();

    let hwnd = with(|s| s.hwnd.0 as isize).unwrap_or(0);
    let handle = SendHandle(h);
    std::thread::spawn(move || {
        let handle = handle;
        unsafe {
            WaitForSingleObject(handle.0, INFINITE);
            let _ = CloseHandle(handle.0);
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_PID_EXIT, WPARAM(pid as usize), LPARAM(0));
        }
    });
}

/// Steam's minutes for one app, read now (so a session never starts from an old number).
fn steam_minutes_now(appid: u32) -> i64 {
    steam::root()
        .and_then(|r| steam::localconfig(&r))
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| steam::playtimes(&util::lossy_text(&b)))
        .and_then(|m| m.get(&appid).map(|(min, _)| *min))
        .unwrap_or(0)
}

fn pid_exited(pid: u32) {
    let now = util::now_secs();
    with(|s| {
        let Some(game) = s.pid_game.remove(&pid) else { return };
        let done = match s.active.get_mut(&game) {
            Some(a) => {
                a.pids.remove(&pid);
                a.pids.is_empty()
            }
            None => false,
        };
        if done {
            if let Some(a) = s.active.remove(&game) {
                let fps = crate::fps::summary(&a.seen);
                if let Some(db) = &s.db {
                    let _ = db.close(a.session, now);
                    if let Some(f) = &fps {
                        let _ = db.set_fps(a.session, &game, f, now);
                    }
                }
                crate::fps::forget(&a.seen);
                let fps = fps.map(|f| format!(", {:.0} fps ({:.0} 1% low, {:.0} s)", f.avg, f.low1, f.secs)).unwrap_or_default();
                log(&format!("session {} ended: {game}, {} min{fps}", a.session, (now - a.since) / 60));
            }
        }
    });
    write_live();
    update_tip();
}

fn reload_library(s: &mut State) {
    let m = util::mtime(&paths::library_file());
    if m.is_none() || m == s.lib_mtime {
        return;
    }
    if let Some(snap) = library::load() {
        let mut games = snap.games;
        // the .exe the person chose for a game counts too
        if let Some(meta) = s.db.as_ref().and_then(|d| d.meta_all().ok()) {
            for g in &mut games {
                if let Some(exe) = meta.get(&g.id).and_then(|m| m.exe.clone()) {
                    if let Some(dir) = std::path::Path::new(&exe).parent() {
                        g.match_dirs.push(dir.to_string_lossy().into_owned());
                    }
                }
            }
        }
        s.matcher = Matcher::new(&games);
        s.games = games;
        s.lib_mtime = m;
        s.ignored.clear();
    }
}

/// An unknown program came to the front: maybe a game was just installed. Re-checks the store files (cheap, only
/// what changed is read, about 2 ms), at most every few seconds, off the window thread.
fn maybe_refresh() {
    let go = with(|s| {
        if s.refreshing {
            return false;
        }
        let waited = s.last_refresh.map_or(u64::MAX, |t| t.elapsed().as_millis() as u64);
        if waited >= REFRESH_GAP_MS {
            s.refreshing = true;
            s.last_refresh = Some(Instant::now());
            true
        } else {
            // too soon: try again when the gap is over, so a game opened now is not left uncounted
            unsafe { SetTimer(Some(s.hwnd), TIMER_REFRESH, (REFRESH_GAP_MS - waited + 50) as u32, None) };
            false
        }
    })
    .unwrap_or(false);
    if !go {
        return;
    }
    let hwnd = with(|s| s.hwnd.0 as isize).unwrap_or(0);
    std::thread::spawn(move || {
        let settings = Settings::load();
        let prev = library::load().unwrap_or_default();
        let (snap, rep) = library::refresh(&prev, &settings, false);
        if rep.changed {
            let _ = library::save(&snap);
        }
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_RECHECK, WPARAM(rep.changed as usize), LPARAM(0));
        }
    });
}

fn write_live() {
    let running = with(|s| {
        s.active.iter().map(|(id, a)| serde_json::json!({ "id": id, "since": a.since })).collect::<Vec<_>>()
    })
    .unwrap_or_default();
    let v = serde_json::json!({ "running": running, "updated": util::now_secs(), "pid": std::process::id() });
    let _ = util::write_atomic(&paths::live_file(), v.to_string().as_bytes());
    crate::panel::changed(with(|s| s.active.iter().map(|(id, a)| (id.clone(), a.since)).collect()).unwrap_or_default());
}

fn tip_text(s: &State) -> String {
    let names: Vec<String> = s.active.keys().map(|id| s.games.iter().find(|g| &g.id == id).map(|g| g.name.clone()).unwrap_or(id.clone())).collect();
    if names.is_empty() {
        "Acervo".into()
    } else if s.portuguese {
        format!("Acervo · jogando {}", names.join(", "))
    } else {
        format!("Acervo · playing {}", names.join(", "))
    }
}

fn icon_data(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let hinst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let icon = unsafe { LoadImageW(Some(hinst.into()), PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) }
        .map(|h| HICON(h.0))
        .unwrap_or_default();
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let t: Vec<u16> = tip.encode_utf16().take(127).collect();
    nid.szTip[..t.len()].copy_from_slice(&t);
    nid
}

fn add_icon(hwnd: HWND, modify: bool) {
    let tip = with(|s| tip_text(s)).unwrap_or("Acervo".into());
    let nid = icon_data(hwnd, &tip);
    unsafe {
        let _ = Shell_NotifyIconW(if modify { NIM_MODIFY } else { NIM_ADD }, &nid);
    }
}

fn update_tip() {
    if let Some(h) = with(|s| s.hwnd.0 as isize) {
        add_icon(HWND(h as *mut _), true);
    }
}

fn open_app() {
    if let Ok(exe) = std::env::current_exe() {
        let app = exe.with_file_name("acervo.exe");
        if app.is_file() {
            let _ = std::process::Command::new(app).spawn();
        }
    }
}

fn show_menu(hwnd: HWND) {
    let pt = with(|s| s.portuguese).unwrap_or(true);
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let open = HSTRING::from(if pt { "Abrir o Acervo" } else { "Open Acervo" });
        let quit = HSTRING::from(if pt { "Sair (para de contar as horas)" } else { "Quit (stops counting hours)" });
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, &open);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, &quit);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match cmd.0 as usize {
            MENU_OPEN => open_app(),
            MENU_QUIT => {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
    }
}

fn on_minute() {
    let now = util::now_secs();
    with(|s| {
        if let Some(db) = &s.db {
            for (game, a) in &s.active {
                let _ = db.touch(a.session, now);
                if let Some(f) = crate::fps::summary(&a.seen) {
                    let _ = db.set_fps(a.session, game, &f, now);
                }
            }
            if s.last_backup_check.elapsed().as_secs() >= 3600 {
                s.last_backup_check = Instant::now();
                let _ = db.daily_backup(&paths::backups_dir(), 14);
            }
        }
    });
    if with(|s| !s.active.is_empty()).unwrap_or(false) {
        write_live();
    }
}

fn shutdown(hwnd: HWND) {
    let now = util::now_secs();
    with(|s| {
        if let Some(db) = &s.db {
            for (game, a) in &s.active {
                let _ = db.close(a.session, now);
                if let Some(f) = crate::fps::summary(&a.seen) {
                    let _ = db.set_fps(a.session, game, &f, now);
                }
            }
        }
        s.active.clear();
        s.pid_game.clear();
    });
    write_live();
    let nid = icon_data(hwnd, "");
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        let _ = KillTimer(Some(hwnd), TIMER_MINUTE);
        let _ = DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lp.0 as u32) & 0xffff {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => open_app(),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_PID_EXIT => {
            pid_exited(wp.0 as u32);
            LRESULT(0)
        }
        WM_RECHECK => {
            with(|s| {
                s.refreshing = false;
                s.lib_mtime = None;
                reload_library(s);
            });
            let pending = with(|s| std::mem::take(&mut s.pending)).unwrap_or_default();
            for pid in pending {
                with(|s| s.ignored.remove(&pid));
                // still unknown after the reread: it is not a game, stays ignored without asking for another refresh
                handle(pid, false);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_REFRESH => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_REFRESH);
            }
            maybe_refresh();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_MINUTE => {
            on_minute();
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
            if cds.dwData == COPYDATA_PID && cds.cbData == 4 {
                let pid = unsafe { *(cds.lpData as *const u32) };
                handle_pid(pid);
                return LRESULT(1);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            shutdown(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        m if with(|s| s.taskbar_created == m).unwrap_or(false) => {
            add_icon(hwnd, false);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
