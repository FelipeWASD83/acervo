//! Acervo with a native interface: Windows.UI.Composition and Direct2D on a WARP device, no WebView.
//! The library, hours, art, island channel and updater are the same code as the WebView build (included below by
//! path, compiled as they are); only the window and what used to be the page are new.
#![windows_subsystem = "windows"]

#[allow(dead_code)]
#[path = "../../app/src/art.rs"]
mod art;
#[allow(dead_code)]
#[path = "../../app/src/autoclose.rs"]
mod autoclose;
#[allow(dead_code)]
#[path = "../../app/src/commands.rs"]
mod commands;
#[allow(dead_code)]
#[path = "../../app/src/cli.rs"]
mod cli;
#[allow(dead_code)]
#[path = "../../app/src/details.rs"]
mod details;
#[allow(dead_code)]
#[path = "../../app/src/island.rs"]
mod island;
#[allow(dead_code)]
#[path = "../../app/src/ratings.rs"]
mod ratings;
#[allow(dead_code)]
#[path = "../../app/src/state.rs"]
mod state;
#[allow(dead_code)]
#[path = "../../app/src/system.rs"]
mod system;
#[allow(dead_code)]
#[path = "../../app/src/update.rs"]
mod update;
#[allow(dead_code)]
#[path = "../../app/src/usage.rs"]
mod usage;
#[allow(dead_code)]
#[path = "../../app/src/watch.rs"]
mod watch;

mod app;
mod chrome;
mod fields;
mod fmt;
mod game;
#[allow(dead_code)]
mod gfx;
mod home;
mod i18n;
mod images;
mod library;
mod menu;
mod settings;
mod sheets;
mod startup;
mod testmode;
mod widgets;
mod win;

use acervo_core::paths;
use state::AppState;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use ::win::System::DispatcherQueueController;
use ::win::UI::Composition::Compositor;
use ::win::UI::Composition::Desktop::DesktopWindowTarget;
use ::win::Win32::Foundation::{HWND, RECT};
use ::win::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use ::win::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use ::win::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT};
use ::win::Win32::UI::HiDpi::GetDpiForWindow;
use ::win::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_core::Interface;

/// The code the process ends with (set by the test runs and autoclose through `Effect::Exit`).
pub static EXIT_CODE: AtomicI32 = AtomicI32::new(0);

fn main() {
    startup::mark("main");
    let opts = cli::Opts::parse();
    paths::ensure_data_dir();

    if let Some(out) = &opts.plan_out {
        std::process::exit(testmode::write_plans(out));
    }
    if opts.update_now {
        match update::download() {
            Ok(_) => std::process::exit(0),
            Err(e) => {
                paths::log_line("app", &format!("update: {e}"));
                std::process::exit(1)
            }
        }
    }
    if !opts.hidden() && system::focus_running_instance() {
        return;
    }
    let _instance = system::hold_instance_mutex();

    let code = match run(opts) {
        Ok(()) => EXIT_CODE.load(Ordering::SeqCst),
        Err(e) => {
            paths::log_line("app", &format!("native window: {e}"));
            1
        }
    };
    std::process::exit(code);
}

/// What the loading thread hands over: the data, the shelf, and the Home's background already decoded at the size
/// of the window (when it guessed the same picture and size the Home asks for; otherwise it is just not used).
type Loaded = (AppState, Vec<state::GameView>, Option<(images::Key, gfx::Pix)>);

/// Reads the data and the shelf, then decodes the Home's background, while the window and the drawing device are being
/// created on the window thread (the client size in pixels comes through `size`).
fn load(opts: cli::Opts, size: std::sync::mpsc::Receiver<(i32, i32)>) -> Loaded {
    let st = AppState::load(opts);
    startup::mark("state");
    let settings = st.settings.lock().unwrap().clone();
    i18n::set_language(&settings.language);
    let views = st.views();
    startup::mark("shelf");
    let pic = (|| {
        let (w, h) = size.recv().ok()?;
        let g = app::featured_of(&views, &settings.featured)?;
        let src = g.art.hero.clone().or_else(|| g.art.cover.clone())?;
        let key = images::Key::new(&src, w as u32, h as u32, true, 0.3);
        let px = images::art_file(&st, &src).and_then(|p| gfx::decode(&p, key.w, key.h, true, 0.3))?;
        startup::mark("background");
        Some((key, px))
    })();
    (st, views, pic)
}

fn run(opts: cli::Opts) -> windows_core::Result<()> {
    let hidden = opts.hidden();
    let (size_tx, size_rx) = std::sync::mpsc::channel();
    let loader = {
        let opts = opts.clone();
        std::thread::Builder::new().name("acervo-load".into()).spawn(move || load(opts, size_rx)).expect("loading thread")
    };
    let s = acervo_core::settings::Settings::load();
    // the composition runs on this thread's dispatcher queue
    let _queue: DispatcherQueueController = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?
    };
    // where and how big: tests off every monitor at the asked physical size; otherwise the saved size, centred
    let (x, y, w, h) = if hidden {
        let left = system::virtual_screen_left();
        (left - opts.width as i32 - 4000, 0, opts.width as i32, opts.height as i32)
    } else {
        let work = primary_work_area();
        let sc = primary_scale();
        let w = ((s.width.max(1000.0)) as f32 * sc).round() as i32;
        let h = ((s.height.max(640.0)) as f32 * sc).round() as i32;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let (w, h) = (w.min(ww), h.min(wh));
        (work.left + (ww - w) / 2, work.top + (wh - h) / 2, w, h)
    };
    let hwnd = win::create(x, y, w, h, hidden)?;
    startup::mark("window");
    let (cw, ch, sc) = client_size(hwnd);
    let _ = size_tx.send((cw, ch));

    let comp = Compositor::new()?;
    let interop: ICompositorDesktopInterop = comp.cast()?;
    let target: DesktopWindowTarget = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
    let root = comp.CreateContainerVisual()?;
    target.SetRoot(&root)?;
    let g = gfx::Gfx::new(comp)?;
    startup::mark("gfx");
    let (st, views, pic) = loader.join().map_err(|_| windows_core::Error::from(::win::Win32::Foundation::E_FAIL))?;
    startup::mark("loaded");
    let st = Arc::new(st);
    let handle = tauri::Builder::default().manage(st.clone()).manage(Arc::new(island::Island::default())).build();
    handle.set_sink(|name, v| crate::win::post(Box::new(move |a: &mut app::App| a.event(&name, v))));
    handle.set_exit(|code| crate::win::effect(crate::win::Effect::Exit(code)));
    handle.set_window(hwnd.0 as isize);
    let mut images = images::Images::new(st.clone(), |k, px| crate::win::post(Box::new(move |a: &mut app::App| a.image_arrived(k, px))));
    if let Some((key, px)) = pic {
        images.arrived(key, Some(px));
    }
    let mut a = app::App::new(g, hwnd, handle.clone(), root, images, views);
    if hidden && (opts.is_test() || opts.play_test.is_some()) {
        a.test = Some(testmode::Test::default());
    }
    startup::mark("app");
    a.screen_changed(true);
    a.resize(cw, ch, sc);
    startup::mark("first paint");
    win::APP.with(|c| *c.borrow_mut() = Some(a));

    // a run on a copy of the data (ACERVO_HOME) never touches the real tray watcher nor the start with Windows
    if !hidden && std::env::var_os("ACERVO_HOME").is_none() {
        system::ensure_tray();
        system::set_autostart(s.start_with_windows);
    }
    watch::start(handle.clone(), st.clone());
    island::start(handle.clone(), hidden);
    usage::start(handle.clone(), st.clone());
    art::start_worker(handle.clone(), st.clone());
    if !opts.is_bench() {
        details::start_genre_worker(handle.clone(), st.clone());
        ratings::start_worker(handle.clone(), st.clone());
    }
    {
        let h = handle.clone();
        let st = st.clone();
        std::thread::spawn(move || watch::refresh_now(&h, &st, false));
    }
    // the window shows when the first screen is drawn; if a picture takes long, it shows anyway
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(600));
        crate::win::post(Box::new(|a: &mut app::App| a.ready_now()));
    });
    if let Some(mode) = opts.mode() {
        let out = opts.shots.clone().or_else(|| opts.out.clone()).unwrap_or_else(|| paths::data_dir().join("test-out"));
        testmode::start(mode, out, opts.bench.unwrap_or(12), opts.play_test.clone());
    }
    win::run();
    // tear down in order: the interface (its visuals and surfaces), then the window's target; the dispatcher queue
    // stays alive until the process ends (dropping it under a live compositor ends the process with 0xC000000D)
    drop(win::APP.with(|c| c.borrow_mut().take()));
    drop(target);
    std::mem::forget(_queue);
    Ok(())
}

fn client_size(hwnd: HWND) -> (i32, i32, f32) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let dpi = GetDpiForWindow(hwnd);
        (r.right - r.left, r.bottom - r.top, if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 })
    }
}

fn primary_work_area() -> RECT {
    unsafe {
        let m = MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        mi.rcWork
    }
}

fn primary_scale() -> f32 {
    use ::win::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let m = MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        x as f32 / 96.0
    }
}
