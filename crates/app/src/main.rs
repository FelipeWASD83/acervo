#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Acervo: the window. Shows the saved library at once, rereads the store files that changed in the background,
//! follows them with Windows file notifications, and talks to the tray watcher through files in the data folder.

mod art;
mod autoclose;
mod cli;
mod commands;
mod details;
mod ratings;
mod island;
mod state;
mod system;
mod testmode;
mod update;
mod usage;
mod watch;

use acervo_core::{paths, settings::Settings};
use state::AppState;
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

fn main() {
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

    let state = Arc::new(AppState::load(opts.clone()));
    let st = state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state.clone())
        .manage(Arc::new(island::Island::default()))
        .register_asynchronous_uri_scheme_protocol("art", move |_ctx, req, responder| {
            let st = st.clone();
            std::thread::spawn(move || responder.respond(art::serve(&st, req.uri().path())));
        })
        .invoke_handler(tauri::generate_handler![
            commands::boot,
            commands::ready,
            commands::play,
            commands::close_app,
            commands::set_favorite,
            commands::set_hidden,
            commands::create_collection,
            commands::rename_collection,
            commands::delete_collection,
            commands::set_collection,
            commands::details,
            commands::backgrounds,
            commands::set_background,
            commands::pick_background,
            commands::open_folder,
            commands::exe_options,
            commands::set_exe,
            commands::pick_exe,
            commands::save_settings,
            commands::sgdb_key_state,
            commands::set_sgdb_key,
            commands::add_other_folder,
            commands::remove_other_folder,
            commands::open_data_folder,
            commands::usage_visible,
            commands::check_update,
            commands::apply_update,
            commands::bar_games,
            commands::pick_file,
            commands::manual_game,
            commands::save_manual,
            commands::remove_manual,
            commands::game_art,
            commands::save_art,
            commands::test_pick,
            testmode::shot,
            testmode::test_done,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let st = state.clone();
            let s = st.settings.lock().unwrap().clone();
            build_window(app, &st, &s)?;
            if !st.opts.hidden() {
                system::ensure_tray();
                system::set_autostart(s.start_with_windows);
            }
            watch::start(handle.clone(), st.clone());
            island::start(handle.clone(), st.opts.hidden());
            usage::start(handle.clone(), st.clone());
            art::start_worker(handle.clone(), st.clone());
            if !st.opts.is_bench() {
                details::start_genre_worker(handle.clone(), st.clone());
                ratings::start_worker(handle.clone(), st.clone());
            }
            // the saved list is already on screen; now the real reread, only of the store files that changed
            let h = handle.clone();
            std::thread::spawn(move || watch::refresh_now(&h, &st, false));
            Ok(())
        })
        .on_window_event(|window, event| {
            let st = window.state::<Arc<AppState>>();
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    st.remember_window(window);
                    island_changed(window);
                }
                WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Focused(_) => island_changed(window),
                WindowEvent::CloseRequested { .. } => st.save_on_exit(window),
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("Acervo could not start the window");
}

fn island_changed(window: &tauri::Window) {
    let island = window.state::<Arc<island::Island>>();
    island.window_changed(window.app_handle(), window);
}

fn build_window(app: &tauri::App, st: &AppState, s: &Settings) -> tauri::Result<()> {
    let test = st.opts.hidden();
    let (w, h) = if test { (st.opts.width as f64, st.opts.height as f64) } else { (s.width.max(1000.0), s.height.max(640.0)) };
    let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection");
    if test {
        // hidden test window: keep painting while off every monitor, and take photos on the integrated GPU
        args.push_str(",CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --disable-renderer-backgrounding --force-device-scale-factor=1");
        if st.opts.shots.is_some() || st.opts.play_test.is_some() {
            if let Some(luid) = system::integrated_gpu_luid() {
                args.push_str(&format!(" --use-adapter-luid={luid}"));
            }
        }
        if st.opts.bench.is_some() {
            args.push_str(" --disable-gpu-vsync --disable-frame-rate-limit");
        }
    }
    let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Acervo")
        .decorations(false)
        .visible(false)
        .inner_size(w, h)
        .min_inner_size(1000.0, 640.0)
        .background_color(tauri::window::Color(11, 12, 14, 255))
        .additional_browser_args(&args);
    if std::env::var_os("ACERVO_HOME").is_some() {
        // a run with its own data folder keeps its own WebView2 profile too: the installed Acervo, open at the same
        // time with other browser switches, would otherwise refuse to share one
        b = b.data_directory(paths::data_dir().join("webview"));
    }
    if test {
        b = b.skip_taskbar(true).focused(false);
    } else {
        b = b.center();
    }
    let win = b.build()?;
    if test {
        // left of every monitor (the virtual screen can start at a negative x when a screen sits on the left), at
        // the exact pixel size asked for
        let left = system::virtual_screen_left();
        let _ = win.set_size(tauri::PhysicalSize::new(st.opts.width, st.opts.height));
        let _ = win.set_position(tauri::PhysicalPosition::new(left - st.opts.width as i32 - 4000, 0));
    }
    if !test && s.maximized {
        let _ = win.maximize();
    }
    Ok(())
}
