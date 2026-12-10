//! The island channel (docs/canal-da-ilha.md). "ilha" is a Dynamic Island for Windows: a black pill at the top of the
//! main monitor. With Acervo's window under it, the pill covered the middle of Acervo's top bar; now the island turns
//! into that part of the bar. Acervo serves the named pipe `\\.\pipe\Acervo.Bar`, one JSON object per line both ways:
//! the island says where its pill sits, Acervo answers with its row of recent games and whether the window is under
//! the pill, and the island says when it is drawing the row (then the page hides its own and lines the other pills up
//! with the island) and which game was clicked.

use crate::state::AppState;
use acervo_core::{paths, util};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

pub const PIPE: &str = r"\\.\pipe\Acervo.Bar";
/// The page's top bar height in CSS pixels (`--barra` in app.css): the pill has to sit inside it.
const BAR_CSS: f64 = 72.0;
/// The island draws the games at 24 DIP; 96 px stays sharp up to 400% scale.
const IMAGE_SIDE: u32 = 96;
const MAX_GAMES: usize = 9;

/// One game of the row, as the page sends it.
#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct BarItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub playing: bool,
}

/// The window's client area in physical pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Geo {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
    pub visible: bool,
}

/// Where the island's compact pill sits, in physical pixels: its center x, its top and its height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pill {
    pub x: i32,
    pub top: i32,
    pub height: i32,
}

/// What the page gets: whether to hide its own row, and where the island's pill is (CSS pixels from the window top).
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub struct UiBar {
    pub docked: bool,
    pub center: f64,
    pub height: f64,
}

/// True when the pill sits over the window's top bar, so the island can be that part of the bar.
pub fn under_pill(pill: Option<Pill>, geo: Geo, games: usize) -> bool {
    let Some(p) = pill else { return false };
    if !geo.visible || games == 0 || geo.scale <= 0.0 || geo.w <= 0 || geo.h <= 0 {
        return false;
    }
    let band = ((BAR_CSS * geo.scale).round() as i32).min(geo.h);
    let cy = p.top + p.height / 2;
    p.x >= geo.x && p.x < geo.x + geo.w && cy >= geo.y && cy < geo.y + band
}

pub fn ui_bar(docked: bool, pill: Option<Pill>, geo: Geo) -> UiBar {
    match pill {
        Some(p) if docked && geo.scale > 0.0 => UiBar {
            docked: true,
            center: ((p.top as f64 + p.height as f64 / 2.0) - geo.y as f64) / geo.scale,
            height: p.height as f64 / geo.scale,
        },
        _ => UiBar { docked: false, center: BAR_CSS / 2.0, height: 48.0 },
    }
}

#[derive(Default)]
struct Inner {
    out: Option<mpsc::UnboundedSender<String>>,
    pill: Option<Pill>,
    showing: bool,
    items: Vec<BarItem>,
    images: HashMap<String, PathBuf>,
    geo: Geo,
    last_bar: Option<String>,
    last_ui: Option<UiBar>,
}

#[derive(Default)]
pub struct Island {
    inner: Mutex<Inner>,
    images_busy: Mutex<()>,
}

impl Island {
    /// The page's row changed (it sends it on every redraw; the same row again does nothing).
    pub fn set_items(&self, app: &AppHandle, mut items: Vec<BarItem>) {
        items.truncate(MAX_GAMES);
        let connected = {
            let mut i = self.inner.lock().unwrap();
            if i.items == items {
                return;
            }
            i.items = items;
            i.out.is_some()
        };
        if connected {
            self.make_images(app);
        }
        self.refresh(app);
    }

    /// The window moved, changed size or scale, was minimized, restored or shown.
    pub fn window_changed(&self, app: &AppHandle, w: &tauri::Window) {
        let geo = geo_of(w);
        {
            let mut i = self.inner.lock().unwrap();
            if i.geo == geo {
                return;
            }
            i.geo = geo;
        }
        self.refresh(app);
    }

    /// Sends the row to the island and the docked state to the page, each only when it changed.
    fn refresh(&self, app: &AppHandle) {
        let (line, ui, out) = {
            let mut i = self.inner.lock().unwrap();
            let show = i.out.is_some() && under_pill(i.pill, i.geo, i.items.len());
            let games: Vec<Value> = i
                .items
                .iter()
                .map(|g| {
                    json!({
                        "id": g.id, "name": g.name, "color": g.color.clone().unwrap_or_default(),
                        "image": i.images.get(&g.id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                        "current": g.current, "playing": g.playing,
                    })
                })
                .collect();
            let line = json!({ "type": "bar", "show": show, "games": games }).to_string();
            let line = (i.last_bar.as_deref() != Some(line.as_str())).then(|| {
                i.last_bar = Some(line.clone());
                line
            });
            let ui = ui_bar(show && i.showing, i.pill, i.geo);
            let ui = (i.last_ui != Some(ui)).then(|| {
                if i.last_ui.map(|u| u.docked) != Some(ui.docked) {
                    paths::log_line("app", &format!("island: docked {}", ui.docked));
                }
                i.last_ui = Some(ui);
                ui
            });
            (line, ui, i.out.clone())
        };
        if let (Some(l), Some(tx)) = (line, out) {
            let _ = tx.send(l);
        }
        if let Some(u) = ui {
            let _ = app.emit("bar", u);
        }
    }

    /// Round pictures of the row's games, on a background thread; the row goes out again when they are ready.
    fn make_images(&self, app: &AppHandle) {
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<Arc<AppState>>();
            let island = app.state::<Arc<Island>>();
            let _busy = island.images_busy.lock().unwrap();
            let ids: Vec<String> = island.inner.lock().unwrap().items.iter().map(|g| g.id.clone()).collect();
            let mut made = HashMap::new();
            for id in ids {
                if let Some(p) = bar_image(&st, &id) {
                    made.insert(id, p);
                }
            }
            {
                let mut i = island.inner.lock().unwrap();
                if i.images == made {
                    return;
                }
                i.images = made;
            }
            island.refresh(&app);
        });
    }

    fn on_line(&self, app: &AppHandle, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        match v["cmd"].as_str() {
            Some("island") => {
                let (Some(x), Some(top), Some(height)) = (v["x"].as_i64(), v["top"].as_i64(), v["height"].as_i64()) else { return };
                self.inner.lock().unwrap().pill = Some(Pill { x: x as i32, top: top as i32, height: height as i32 });
                self.refresh(app);
            }
            Some("showing") => {
                self.inner.lock().unwrap().showing = v["on"].as_bool().unwrap_or(false);
                self.refresh(app);
            }
            Some("open") => {
                if let Some(id) = v["id"].as_str() {
                    paths::log_line("app", &format!("island: open {id}"));
                    let _ = app.emit("bar-open", id);
                }
            }
            _ => {}
        }
    }

    fn connected(&self, app: &AppHandle, tx: mpsc::UnboundedSender<String>) {
        {
            let mut i = self.inner.lock().unwrap();
            i.out = Some(tx.clone());
            i.last_bar = None;
            i.pill = None;
            i.showing = false;
        }
        let hello = json!({ "type": "hello", "app": "acervo", "version": env!("CARGO_PKG_VERSION") }).to_string();
        let _ = tx.send(hello);
        self.make_images(app);
        self.refresh(app);
    }

    fn disconnected(&self, app: &AppHandle) {
        {
            let mut i = self.inner.lock().unwrap();
            i.out = None;
            i.pill = None;
            i.showing = false;
        }
        self.refresh(app);
    }
}

fn geo_of(w: &tauri::Window) -> Geo {
    let minimized = w.is_minimized().unwrap_or(false);
    let visible = w.is_visible().unwrap_or(false);
    match (w.inner_position(), w.inner_size(), w.scale_factor()) {
        (Ok(p), Ok(s), Ok(scale)) => Geo { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32, scale, visible: visible && !minimized },
        _ => Geo::default(),
    }
}

/// Opens the pipe and serves one island at a time while the app runs. The pipe name can be changed with
/// ACERVO_BAR_PIPE (the tests use their own, so the real island never meets a test window); test runs without it
/// serve nothing.
pub fn start(app: AppHandle, test: bool) {
    let name = match std::env::var("ACERVO_BAR_PIPE") {
        Ok(n) if !n.trim().is_empty() => format!(r"\\.\pipe\{}", n.trim()),
        _ if test => return,
        _ => PIPE.to_string(),
    };
    tauri::async_runtime::spawn(async move {
        use tokio::net::windows::named_pipe::ServerOptions;
        // first_pipe_instance: another program already serving this name is not joined
        let mut server = match ServerOptions::new().first_pipe_instance(true).create(&name) {
            Ok(s) => s,
            Err(e) => {
                paths::log_line("app", &format!("island: the pipe did not open: {e}"));
                return;
            }
        };
        loop {
            if let Err(e) = server.connect().await {
                paths::log_line("app", &format!("island: connection failed: {e}"));
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                match ServerOptions::new().create(&name) {
                    Ok(s) => server = s,
                    Err(_) => continue,
                }
                continue;
            }
            let conn = server;
            // the next instance exists before this one is served, so the name never disappears
            server = match ServerOptions::new().create(&name) {
                Ok(s) => s,
                Err(e) => {
                    paths::log_line("app", &format!("island: the pipe did not reopen: {e}"));
                    return;
                }
            };
            serve(&app, conn).await;
        }
    });
}

async fn serve(app: &AppHandle, conn: tokio::net::windows::named_pipe::NamedPipeServer) {
    let island = app.state::<Arc<Island>>().inner().clone();
    paths::log_line("app", "island: connected");
    let (rd, mut wr) = tokio::io::split(conn);
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    island.connected(app, tx);
    let writer = async {
        while let Some(line) = rx.recv().await {
            wr.write_all(line.as_bytes()).await?;
            wr.write_all(b"\n").await?;
            wr.flush().await?;
        }
        Ok::<(), std::io::Error>(())
    };
    let reader = async {
        let mut lines = BufReader::new(rd).lines();
        while let Some(l) = lines.next_line().await? {
            island.on_line(app, l.trim());
        }
        Ok::<(), std::io::Error>(())
    };
    tokio::select! {
        _ = writer => {}
        _ = reader => {}
    }
    island.disconnected(app);
    paths::log_line("app", "island: disconnected");
}

// ------------------------------------------------------------------ pictures

/// The game's icon (or, without one, its cover) as a round picture in the game's art folder. The file name follows
/// the source and its date: the island keeps every picture it loaded, so a changed picture needs a new name.
pub fn bar_image(st: &AppState, id: &str) -> Option<PathBuf> {
    let g = st.game(id)?;
    let m = st.meta(id);
    let dir = crate::art::game_dir(id);
    for kind in ["icon", "cover"] {
        let Some(src) = crate::art::resolve(&g, &m, kind) else { continue };
        let stamp = util::mtime(&src).unwrap_or(0);
        let key = util::hash_hex(&format!("{}|{stamp}|{IMAGE_SIDE}", src.to_string_lossy()));
        let out = dir.join(format!("bar-{}.png", &key[..key.len().min(12)]));
        if out.is_file() {
            return Some(out);
        }
        let Ok(img) = image::open(&src) else { continue };
        let round = round_picture(&img, IMAGE_SIDE);
        let mut bytes = Vec::new();
        if round.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).is_err() {
            continue;
        }
        let _ = std::fs::create_dir_all(&dir);
        remove_old(&dir, &out);
        if util::write_atomic(&out, &bytes).is_ok() {
            return Some(out);
        }
    }
    None
}

fn remove_old(dir: &Path, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if n.starts_with("bar-") && n.ends_with(".png") && p != keep {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Center crop to a square (like the page's `background-size: cover`), scaled to `side`, outside the circle clear,
/// with a half pixel of soft edge.
pub fn round_picture(img: &image::DynamicImage, side: u32) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    let s = w.min(h).max(1);
    let sq = img.crop_imm((w - s) / 2, (h - s) / 2, s, s);
    let mut out = sq.resize_exact(side, side, image::imageops::FilterType::Lanczos3).to_rgba8();
    let r = side as f32 / 2.0;
    for (x, y, px) in out.enumerate_pixels_mut() {
        let dx = x as f32 + 0.5 - r;
        let dy = y as f32 + 0.5 - r;
        let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
        px[3] = (px[3] as f32 * cover).round() as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geo() -> Geo {
        Geo { x: 0, y: 0, w: 3440, h: 1400, scale: 1.25, visible: true }
    }
    const PILL: Pill = Pill { x: 1720, top: 10, height: 45 };

    #[test]
    fn docks_only_with_the_pill_over_the_bar() {
        assert!(under_pill(Some(PILL), geo(), 5));
        assert!(!under_pill(None, geo(), 5), "no island");
        assert!(!under_pill(Some(PILL), geo(), 0), "no games");
        assert!(!under_pill(Some(PILL), Geo { visible: false, ..geo() }, 5), "minimized or hidden");
        assert!(!under_pill(Some(PILL), Geo { y: 200, ..geo() }, 5), "window lower than the pill");
        assert!(!under_pill(Some(PILL), Geo { y: -100, ..geo() }, 5), "pill below the bar (72 css = 90 px)");
        assert!(under_pill(Some(PILL), Geo { y: -50, ..geo() }, 5), "pill still inside the bar");
        assert!(!under_pill(Some(PILL), Geo { x: 1800, ..geo() }, 5), "window right of the pill");
        assert!(!under_pill(Some(PILL), Geo { x: -3500, ..geo() }, 5), "window on another monitor");
    }

    #[test]
    fn page_gets_the_pill_in_css_pixels() {
        let u = ui_bar(true, Some(PILL), geo());
        assert!(u.docked);
        assert!((u.center - 26.0).abs() < 0.01, "{}", u.center);
        assert!((u.height - 36.0).abs() < 0.01);
        assert!(!ui_bar(false, Some(PILL), geo()).docked);
        assert!(!ui_bar(true, None, geo()).docked);
    }

    #[test]
    fn round_picture_is_a_soft_circle() {
        let src = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(300, 450, image::Rgba([200, 40, 40, 255])));
        let r = round_picture(&src, 96);
        assert_eq!(r.dimensions(), (96, 96));
        assert_eq!(r.get_pixel(0, 0)[3], 0, "corner clear");
        assert_eq!(r.get_pixel(95, 95)[3], 0);
        assert_eq!(r.get_pixel(48, 48)[3], 255, "middle solid");
        assert_eq!(r.get_pixel(48, 1)[3], 255, "top edge inside");
        let edge = r.get_pixel(48, 0)[3];
        assert!(edge > 0, "the outermost row is soft, not cut ({edge})");
        assert_eq!(r.get_pixel(48, 48)[0], 200);
    }

    #[test]
    fn row_from_the_page() {
        let v: Vec<BarItem> = serde_json::from_str(r##"[{"id":"steam_1","name":"Um","color":"#ff0000","current":true},{"id":"x","name":"Dois"}]"##).unwrap();
        assert_eq!(v.len(), 2);
        assert!(v[0].current && !v[0].playing && v[1].color.is_none());
    }
}
