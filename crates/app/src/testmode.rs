//! Hidden tests. --plan writes what Play would run for each game without opening anything; --shots and --bench run
//! the real window off every monitor, the page drives itself (ui/test.js) and asks for photos here.

use crate::state::AppState;
use acervo_core::library;
use acervo_core::settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

/// One line per game: id, source, and the command (or address) Play would use. Opens nothing.
pub fn write_plans(out: &Path) -> i32 {
    let prev = library::load().unwrap_or_default();
    let (snap, _) = library::refresh(&prev, &Settings::load(), prev.games.is_empty());
    let db = acervo_core::db::Db::open().ok();
    let mut text = String::new();
    for g in &snap.games {
        let exe = db.as_ref().and_then(|d| d.meta(&g.id).ok()).and_then(|m| m.exe);
        let line = match acervo_core::launch::plan(g, exe.as_deref()) {
            Ok(p) => p.display(),
            Err(e) => format!("ERROR {e}"),
        };
        text.push_str(&format!("{}\t{}\t{}\n", g.id, g.source.map(|s| s.key()).unwrap_or("?"), line));
    }
    match std::fs::write(out, text) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

#[cfg(windows)]
fn capture(window: &tauri::WebviewWindow) -> Result<Vec<u8>, String> {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::System::Com::{IStream, STATSTG, STATFLAG_NONAME, STREAM_SEEK_SET};
    use windows::Win32::UI::Shell::SHCreateMemStream;

    let (tx, rx) = std::sync::mpsc::channel::<Result<Vec<u8>, String>>();
    window
        .with_webview(move |wv| unsafe {
            let tx2 = tx.clone();
            let run = || -> windows::core::Result<()> {
                let core = wv.controller().CoreWebView2()?;
                let stream: IStream = SHCreateMemStream(None).ok_or_else(windows::core::Error::empty)?;
                let s2 = stream.clone();
                let handler = CapturePreviewCompletedHandler::create(Box::new(move |r: windows::core::Result<()>| {
                    let out = r.map_err(|e| e.to_string()).and_then(|_| {
                        let mut stat = STATSTG::default();
                        s2.Stat(&mut stat, STATFLAG_NONAME).map_err(|e| e.to_string())?;
                        s2.Seek(0, STREAM_SEEK_SET, None).map_err(|e| e.to_string())?;
                        let mut buf = vec![0u8; stat.cbSize as usize];
                        let mut read = 0u32;
                        s2.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut read)).ok().map_err(|e| e.to_string())?;
                        buf.truncate(read as usize);
                        Ok(buf)
                    });
                    let _ = tx2.send(out);
                    Ok(())
                }));
                core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)
            };
            if let Err(e) = run() {
                let _ = tx.send(Err(e.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(20)).map_err(|e| e.to_string())?
}

#[cfg(not(windows))]
fn capture(_window: &tauri::WebviewWindow) -> Result<Vec<u8>, String> {
    Err("photos only on Windows".into())
}

fn out_dir(st: &AppState) -> Option<PathBuf> {
    st.opts.shots.clone().or_else(|| st.opts.out.clone())
}

/// Takes a photo of the window as it is now into the --shots folder.
#[tauri::command(async)]
pub fn shot(app: AppHandle, st: State<'_, Arc<AppState>>, name: String) -> Result<String, String> {
    let dir = out_dir(&st).ok_or("not in test mode")?;
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    let w = app.get_webview_window("main").ok_or("no window")?;
    let png = capture(&w)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(format!("{safe}.png"));
    std::fs::write(&p, png).map_err(|e| e.to_string())?;
    Ok(p.to_string_lossy().into_owned())
}

/// The page finished its test run: writes its report next to the photos and closes the app.
#[tauri::command]
pub fn test_done(app: AppHandle, st: State<'_, Arc<AppState>>, report: serde_json::Value) {
    if let Some(dir) = out_dir(&st) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("report.json"), serde_json::to_vec_pretty(&report).unwrap_or_default());
    }
    app.exit(0);
}
