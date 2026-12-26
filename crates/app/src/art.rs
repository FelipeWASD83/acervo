//! Art for every game: what the stores keep on disk comes first (Steam's library cache, the cartucho cover, the Xbox
//! logo), then SteamGridDB (only with the person's key) and the store's own pictures (Epic catalog), saved in
//! ~/.acervo/art/<game>/. Images reach the page through the art:// protocol, which only serves files this module
//! resolved for a game id, never a path that comes from the page. The accent colour of each game is taken from its
//! background here and kept in colors.json.

use crate::state::{AppState, ArtView};
use acervo_core::db::Meta;
use acervo_core::model::{Game, Source};
use acervo_core::{paths, settings, util};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const KINDS: [&str; 4] = ["cover", "hero", "logo", "icon"];
const SGDB: &str = "https://www.steamgriddb.com/api/v2";
/// A game SteamGridDB did not know is asked again only after this long.
const RETRY_SECS: i64 = 7 * 24 * 3600;

/// Kinds whose SteamGridDB picture comes before the store's (a bit per kind, in KINDS order): the setting
/// `sgdbPrefer`, kept here so `resolve` doesn't read the settings file for every picture.
static PREFER: AtomicU8 = AtomicU8::new(0);

pub fn set_prefer(kinds: &[String]) {
    let bits = KINDS.iter().enumerate().filter(|(_, k)| kinds.iter().any(|x| x == *k)).fold(0u8, |b, (i, _)| b | 1 << i);
    PREFER.store(bits, Ordering::Relaxed);
}

fn prefers(kind: &str) -> bool {
    KINDS.iter().position(|k| *k == kind).is_some_and(|i| PREFER.load(Ordering::Relaxed) & (1 << i) != 0)
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Tried {
    #[serde(default)]
    sgdb_id: Option<u64>,
    #[serde(default)]
    sgdb_at: i64,
    #[serde(default)]
    store_at: i64,
    /// the automatic SteamGridDB pictures were checked against the biggest one the site has (2.2.2: before, the
    /// first by votes came, often the 1920 x 620 background when a 3840 x 1240 one existed)
    #[serde(default)]
    sgdb_sized: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    tried: HashMap<String, Tried>,
    /// path -> (mtime, "#rrggbb")
    #[serde(default)]
    colors: HashMap<String, (i64, String)>,
}

/// Background choices offered on the game page, by key, kept so a choice can be applied by key only.
#[derive(Clone, Debug)]
pub struct BgOption {
    pub key: String,
    pub thumb: PathBuf,
    /// file to use, or the SteamGridDB address to download when chosen
    pub full: BgSource,
}

#[derive(Clone, Debug)]
pub enum BgSource {
    File(PathBuf),
    Remote(String),
}

pub struct ArtStore {
    index: Mutex<Index>,
    options: Mutex<HashMap<String, Vec<BgOption>>>,
    queue: Mutex<VecDeque<String>>,
    queued: Mutex<HashSet<String>>,
    wake: Condvar,
}

fn index_file() -> PathBuf {
    paths::art_dir().join("index.json")
}

pub fn game_dir(id: &str) -> PathBuf {
    paths::art_dir().join(util::safe_id(id))
}

/// First file in `dir` whose name (without extension) is `stem`.
fn find_file(dir: &Path, stem: &str) -> Option<PathBuf> {
    Listing::read(dir).find(stem)
}

/// The files of a game's art folder, read once. (The kind of each entry comes with the folder listing on Windows, so
/// this is one read of the folder and no look at each file: resolving the four kinds of 130 games one file check at a
/// time took ~100 ms of the app's opening.)
struct Listing(Vec<PathBuf>);

impl Listing {
    fn read(dir: &Path) -> Listing {
        let Ok(rd) = std::fs::read_dir(dir) else { return Listing(Vec::new()) };
        let files: Vec<(PathBuf, Option<i64>)> = rd
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| (e.path(), e.metadata().ok().and_then(|m| millis(&m))))
            .collect();
        // inside a batch the listing already answers what each of these files is (Windows hands the dates with it)
        MEMO.with(|c| {
            if let Some(map) = c.borrow_mut().as_mut() {
                for (p, t) in &files {
                    map.insert(p.clone(), Some(t.unwrap_or(0)));
                }
            }
        });
        Listing(files.into_iter().map(|(p, _)| p).collect())
    }

    fn find(&self, stem: &str) -> Option<PathBuf> {
        self.0.iter().find(|p| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem))).cloned()
    }
}

fn existing(p: &Option<String>) -> Option<PathBuf> {
    p.as_ref().map(PathBuf::from).filter(|p| file_stamp(p).is_some())
}

thread_local! {
    /// While a whole shelf is resolved (`batch`): each file looked at, with its modified time (None: not a file), so
    /// the same file is never asked about twice.
    static MEMO: RefCell<Option<HashMap<PathBuf, Option<i64>>>> = const { RefCell::new(None) };
}

fn millis(m: &std::fs::Metadata) -> Option<i64> {
    Some(m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// The modified time of a file, None when it is not a file.
fn file_stamp(p: &Path) -> Option<i64> {
    let look = || std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| millis(&m).unwrap_or(0));
    MEMO.with(|c| match c.borrow_mut().as_mut() {
        Some(map) => *map.entry(p.to_path_buf()).or_insert_with(look),
        None => look(),
    })
}

/// Runs `f` (the art of many games at once) remembering what each file is, for this thread, until it returns.
pub fn batch<T>(f: impl FnOnce() -> T) -> T {
    MEMO.with(|c| *c.borrow_mut() = Some(HashMap::new()));
    let r = f();
    MEMO.with(|c| *c.borrow_mut() = None);
    r
}

/// The file for one kind of art, in order of preference.
pub fn resolve(g: &Game, m: &Meta, kind: &str) -> Option<PathBuf> {
    resolve_in(&Listing::read(&game_dir(&g.id)), g, m, kind)
}

fn resolve_in(dir: &Listing, g: &Game, m: &Meta, kind: &str) -> Option<PathBuf> {
    let local = match kind {
        "cover" => existing(&g.local_art.cover),
        "hero" => existing(&g.local_art.hero),
        "logo" => existing(&g.local_art.logo),
        "icon" => existing(&g.local_art.icon),
        _ => None,
    };
    let chosen_bg = if kind == "hero" { m.background.as_ref().map(PathBuf::from).filter(|p| file_stamp(p).is_some()) } else { None };
    // the person's own pictures win over everything but a background chosen later; a game added by hand gets the
    // icon of its own program before anything downloaded
    // with "always SteamGridDB" on for this kind, its picture comes before what the store keeps
    let sgdb_first = if prefers(kind) { dir.find(&format!("sgdb-{kind}")) } else { None };
    chosen_bg
        .or_else(|| dir.find(&format!("own-{kind}")))
        .or(sgdb_first)
        .or(local)
        .or_else(|| if kind == "icon" { dir.find(EXE_ICON) } else { None })
        .or_else(|| dir.find(&format!("sgdb-{kind}")))
        .or_else(|| dir.find(&format!("store-{kind}")))
        .or_else(|| match kind {
            // the cartucho keeps one square cover; it stands in for the icon and, without anything else, the cover
            "cover" | "icon" => existing(&g.local_art.square),
            "hero" => dir.find("own-cover").or_else(|| existing(&g.local_art.cover)).or_else(|| dir.find("sgdb-cover")).or_else(|| dir.find("store-cover")),
            _ => None,
        })
}

fn stamp(p: &Path) -> i64 {
    file_stamp(p).unwrap_or(0)
}

fn url(id: &str, kind: &str, p: &Path) -> String {
    format!("http://art.localhost/{}/{}?v={}", urlencoding::encode(id), kind, stamp(p))
}

impl ArtStore {
    pub fn load() -> ArtStore {
        ArtStore {
            index: Mutex::new(util::read_json(&index_file()).unwrap_or_default()),
            options: Default::default(),
            queue: Default::default(),
            queued: Default::default(),
            wake: Condvar::new(),
        }
    }

    fn save_index(&self) {
        let idx = self.index.lock().unwrap();
        if let Ok(bytes) = serde_json::to_vec(&*idx) {
            let _ = std::fs::create_dir_all(paths::art_dir());
            let _ = util::write_atomic(&index_file(), &bytes);
        }
    }

    pub fn view(&self, g: &Game, m: &Meta) -> (ArtView, Option<String>) {
        let mut v = ArtView::default();
        let mut hero_or_cover = None;
        let dir = Listing::read(&game_dir(&g.id));
        for kind in KINDS {
            if let Some(p) = resolve_in(&dir, g, m, kind) {
                let u = Some(url(&g.id, kind, &p));
                match kind {
                    "cover" => v.cover = u,
                    "hero" => v.hero = u,
                    "logo" => v.logo = u,
                    _ => v.icon = u,
                }
                if kind == "hero" || (kind == "cover" && hero_or_cover.is_none()) {
                    hero_or_cover = Some(p);
                }
            }
        }
        let color = hero_or_cover.and_then(|p| self.cached_color(&p));
        (v, color)
    }

    fn cached_color(&self, p: &Path) -> Option<String> {
        // (keyed with the rule's version: "most used colour" replaced "most saturated pixels" in 1.1.0)
        let key = color_key(p);
        let idx = self.index.lock().unwrap();
        idx.colors.get(&key).filter(|(m, _)| *m == stamp(p)).map(|(_, c)| c.clone())
    }

    /// Computes and keeps the colour of a picture. Returns true when it was not known yet.
    fn ensure_color(&self, p: &Path) -> bool {
        if self.cached_color(p).is_some() {
            return false;
        }
        let Some(c) = dominant_color(p) else { return false };
        self.index.lock().unwrap().colors.insert(color_key(p), (stamp(p), c));
        true
    }

    pub fn enqueue(&self, ids: impl IntoIterator<Item = String>) {
        let mut q = self.queue.lock().unwrap();
        let mut seen = self.queued.lock().unwrap();
        for id in ids {
            if seen.insert(id.clone()) {
                q.push_back(id);
            }
        }
        self.wake.notify_all();
    }

    /// A new SteamGridDB key: games it did not find before are asked again.
    pub fn forget_sgdb_tries(&self) {
        for t in self.index.lock().unwrap().tried.values_mut() {
            t.sgdb_at = 0;
        }
        self.save_index();
    }

    pub fn options(&self, id: &str) -> Vec<BgOption> {
        self.options.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    pub fn set_options(&self, id: &str, opts: Vec<BgOption>) {
        self.options.lock().unwrap().insert(id.to_string(), opts);
    }

    /// The person said which SteamGridDB game this is (the automatic match was wrong): kept, and what came from the
    /// wrong game goes away so the worker fetches it again (a background chosen from it stays).
    pub fn set_sgdb_id(&self, id: &str, sid: u64, keep: Option<&Path>) {
        {
            let mut idx = self.index.lock().unwrap();
            let t = idx.tried.entry(id.to_string()).or_default();
            if t.sgdb_id == Some(sid) {
                return;
            }
            t.sgdb_id = Some(sid);
            t.sgdb_at = 0;
        }
        self.save_index();
        let dir = game_dir(id);
        for kind in KINDS {
            while let Some(p) = find_file(&dir, &format!("sgdb-{kind}")) {
                if std::fs::remove_file(&p).is_err() {
                    break;
                }
            }
        }
        if let Ok(rd) = std::fs::read_dir(dir.join("alt")) {
            for p in rd.flatten().map(|e| e.path()) {
                if Some(p.as_path()) != keep {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        self.enqueue([id.to_string()]);
    }

    /// The SteamGridDB game this one was matched to, without asking the site.
    pub fn known_sgdb_id(&self, id: &str) -> Option<u64> {
        self.index.lock().unwrap().tried.get(id).and_then(|t| t.sgdb_id)
    }

    pub fn sgdb_id(&self, g: &Game, key: &str) -> Option<u64> {
        if let Some(id) = self.index.lock().unwrap().tried.get(&g.id).and_then(|t| t.sgdb_id) {
            return Some(id);
        }
        let id = sgdb_game_id(key, g)?;
        self.index.lock().unwrap().tried.entry(g.id.clone()).or_default().sgdb_id = Some(id);
        self.save_index();
        Some(id)
    }
}

/// art://<id>/<kind> and art://<id>/opt/<n> (background choices). Anything else is a 404.
pub fn serve(st: &AppState, path: &str) -> tauri::http::Response<Vec<u8>> {
    let not_found = || tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
    let mut parts = path.trim_start_matches('/').splitn(3, '/');
    let (Some(id), Some(kind)) = (parts.next(), parts.next()) else { return not_found() };
    let id = urlencoding::decode(id).map(|s| s.into_owned()).unwrap_or_default();
    let file = if id == PICK {
        // a picture just picked in the add/edit sheet, by its token (never a path from the page)
        st.picked.lock().unwrap().get(kind).filter(|p| is_image(p)).cloned()
    } else if kind == "opt" {
        let n: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
        st.art.options(&id).get(n).map(|o| o.thumb.clone())
    } else if KINDS.contains(&kind) {
        st.game(&id).and_then(|g| resolve(&g, &st.meta(&id), kind))
    } else {
        None
    };
    let Some(file) = file else { return not_found() };
    let Ok(bytes) = std::fs::read(&file) else { return not_found() };
    tauri::http::Response::builder()
        .header("Content-Type", mime_of(&file))
        .header("Cache-Control", "max-age=31536000, immutable")
        .body(bytes)
        .unwrap()
}

/// Id used in art://_pick/<token> for pictures picked but not saved yet.
pub const PICK: &str = "_pick";
pub const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Copies the person's picture into the game's art folder as `own-<kind>.<ext>` (so it survives the original moving),
/// replacing the one there. The picture must open as an image.
pub fn save_own(id: &str, kind: &str, src: &Path) -> Result<PathBuf, String> {
    if !KINDS.contains(&kind) || !is_image(src) {
        return Err("not a picture".into());
    }
    let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
    image::load_from_memory(&bytes).map_err(|_| "not a picture".to_string())?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    let dir = game_dir(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    remove_own(id, kind);
    let dest = dir.join(format!("own-{kind}.{ext}"));
    util::write_atomic(&dest, &bytes).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn remove_own(id: &str, kind: &str) {
    while let Some(p) = find_file(&game_dir(id), &format!("own-{kind}")) {
        if std::fs::remove_file(&p).is_err() {
            break;
        }
    }
}

/// File stem of the icon taken from a game's own program (games added by hand).
const EXE_ICON: &str = "exe-icon";

/// Drops the icon taken from the program, so the worker takes it again (the program changed).
pub fn forget_exe_icon(id: &str) {
    while let Some(p) = find_file(&game_dir(id), EXE_ICON) {
        if std::fs::remove_file(&p).is_err() {
            break;
        }
    }
}

/// The program's own icon, read from its resources (the program is never run), as a 256 px picture with its
/// transparency. None when it has no icon.
#[cfg(windows)]
pub fn exe_icon(exe: &Path) -> Option<image::RgbaImage> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};
    const SIZE: i32 = 256;
    let wide: Vec<u16> = exe.as_os_str().encode_wide().collect();
    if wide.len() >= 260 {
        return None;
    }
    let mut name = [0u16; 260];
    name[..wide.len()].copy_from_slice(&wide);
    let mut icons = [HICON::default(); 1];
    let mut ids = [0u32; 1];
    let n = unsafe { PrivateExtractIconsW(&name, 0, SIZE, SIZE, Some(&mut icons), Some(ids.as_mut_ptr()), 0) };
    if n == 0 || n == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    let icon = icons[0];
    let mut info = ICONINFO::default();
    let got = unsafe { GetIconInfo(icon, &mut info) }.is_ok();
    // reads a bitmap as top-down 32-bit BGRA
    let read = |bmp: HBITMAP| -> Option<(u32, u32, Vec<u8>)> {
        if bmp.is_invalid() {
            return None;
        }
        let mut b = BITMAP::default();
        if unsafe { GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _)) } == 0 {
            return None;
        }
        let (w, h) = (b.bmWidth, b.bmHeight);
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let dc = unsafe { CreateCompatibleDC(None) };
        let lines = unsafe { GetDIBits(dc, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) };
        unsafe {
            let _ = DeleteDC(dc);
        }
        (lines == h).then_some((w as u32, h as u32, buf))
    };
    let color = if got { read(info.hbmColor) } else { None };
    let mask = if got { read(info.hbmMask) } else { None };
    unsafe {
        if got {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
        let _ = DestroyIcon(icon);
    }
    let (w, h, mut px) = color?;
    // old icons keep the transparency in the mask (white = see-through) and leave alpha at 0
    if px.chunks(4).all(|c| c[3] == 0) {
        let (mw, _, m) = mask?;
        if mw != w {
            return None;
        }
        for (c, mk) in px.chunks_mut(4).zip(m.chunks(4)) {
            c[3] = if mk[0] == 0 { 255 } else { 0 };
        }
    }
    for c in px.chunks_mut(4) {
        c.swap(0, 2);
    }
    let img = image::RgbaImage::from_raw(w, h, px)?;
    img.pixels().any(|p| p.0[3] > 0).then_some(img)
}

#[cfg(not(windows))]
pub fn exe_icon(_exe: &Path) -> Option<image::RgbaImage> {
    None
}

/// The game's own picture of one kind, as an address for the page (None when it has none).
pub fn own_url(id: &str, kind: &str) -> Option<String> {
    find_file(&game_dir(id), &format!("own-{kind}")).map(|p| url(id, kind, &p))
}

fn mime_of(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("gif") => "image/gif",
        _ => "image/jpeg",
    }
}

// ---------------------------------------------------------------- colour

fn color_key(p: &Path) -> String {
    format!("2|{}", p.to_string_lossy())
}

/// The colour the picture uses the most (shadows and blown-out white left out), moved to a lightness that reads well
/// on near-black. Grey pictures give none, and the app stays black and white.
pub fn dominant_color(p: &Path) -> Option<String> {
    let img = image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = img.thumbnail(96, 96).to_rgb8();
    // 4 bits per channel: 4096 boxes of similar colour
    let mut count = vec![0u32; 4096];
    let mut sum = vec![[0f32; 3]; 4096];
    for p in small.pixels() {
        let [r, g, b] = p.0;
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        if mx < 40 || mn > 235 {
            continue;
        }
        let i = ((r as usize >> 4) << 8) | ((g as usize >> 4) << 4) | (b as usize >> 4);
        count[i] += 1;
        for (k, v) in [r, g, b].into_iter().enumerate() {
            sum[i][k] += v as f32 / 255.0;
        }
    }
    // a box and its neighbours together, so a gradient of one colour beats a flat patch of another
    let mut best = (0u32, 0usize);
    for i in 0..4096 {
        if count[i] == 0 {
            continue;
        }
        let (r, g, b) = ((i >> 8) as i32, ((i >> 4) & 15) as i32, (i & 15) as i32);
        let mut n = 0;
        for dr in -1..=1 {
            for dg in -1..=1 {
                for db in -1..=1 {
                    let (rr, gg, bb) = (r + dr, g + dg, b + db);
                    if (0..16).contains(&rr) && (0..16).contains(&gg) && (0..16).contains(&bb) {
                        n += count[((rr << 8) | (gg << 4) | bb) as usize];
                    }
                }
            }
        }
        if n > best.0 {
            best = (n, i);
        }
    }
    let i = best.1;
    if count[i] == 0 {
        return None;
    }
    let c = sum[i].map(|v| v / count[i] as f32);
    let (h, s, _) = rgb_to_hsl(c);
    if s < 0.15 {
        return None;
    }
    let rgb = hsl_to_rgb(h, s.clamp(0.45, 0.9), 0.62);
    Some(format!("#{:02x}{:02x}{:02x}", (rgb[0] * 255.0) as u8, (rgb[1] * 255.0) as u8, (rgb[2] * 255.0) as u8))
}

fn rgb_to_hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if mx == mn {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

// ---------------------------------------------------------------- downloads

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("Acervo/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn sgdb_get(key: &str, path: &str) -> Option<serde_json::Value> {
    let v: serde_json::Value = agent().get(&format!("{SGDB}{path}")).header("Authorization", &format!("Bearer {key}")).call().ok()?.body_mut().read_json().ok()?;
    v["success"].as_bool().filter(|ok| *ok).map(|_| v)
}

fn sgdb_game_id(key: &str, g: &Game) -> Option<u64> {
    if let Some(appid) = g.steam_appid {
        if let Some(v) = sgdb_get(key, &format!("/games/steam/{appid}")) {
            if let Some(id) = v["data"]["id"].as_u64() {
                return Some(id);
            }
        }
    }
    let q = urlencoding::encode(&g.name).into_owned();
    sgdb_get(key, &format!("/search/autocomplete/{q}"))?["data"].as_array()?.first()?["id"].as_u64()
}

fn sgdb_query(kind: &str) -> &'static str {
    match kind {
        "cover" => "/grids/game/{id}?dimensions=600x900,342x482,660x930&types=static&nsfw=false&humor=false&epilepsy=false&mimes=image/png,image/jpeg,image/webp",
        "hero" => "/heroes/game/{id}?types=static&nsfw=false&humor=false&epilepsy=false&mimes=image/png,image/jpeg,image/webp",
        "logo" => "/logos/game/{id}?types=static&nsfw=false&humor=false&epilepsy=false&mimes=image/png,image/webp",
        _ => "/icons/game/{id}?types=static&nsfw=false&humor=false&epilepsy=false&mimes=image/png",
    }
}

/// One picture on SteamGridDB, as the picker shows it.
#[derive(Clone, Debug)]
pub struct SgdbImage {
    pub id: u64,
    pub url: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
}

/// One page of pictures of a kind (`limit` up to 50), and how many there are in all.
pub fn sgdb_page(key: &str, sgdb_id: u64, kind: &str, page: u32, limit: u32) -> Option<(Vec<SgdbImage>, u64)> {
    let path = format!("{}&limit={}&page={page}", sgdb_query(kind).replace("{id}", &sgdb_id.to_string()), limit.min(50));
    let v = sgdb_get(key, &path)?;
    let list = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let url = i["url"].as_str()?.to_string();
            Some(SgdbImage {
                id: i["id"].as_u64().unwrap_or(0),
                thumb: i["thumb"].as_str().unwrap_or(&url).to_string(),
                url,
                width: i["width"].as_u64().unwrap_or(0) as u32,
                height: i["height"].as_u64().unwrap_or(0) as u32,
            })
        })
        .collect::<Vec<_>>();
    let total = v["total"].as_u64().unwrap_or(list.len() as u64);
    Some((list, total))
}

/// A SteamGridDB game: id, name and release year.
pub type SgdbGame = (u64, String, Option<i32>);

fn year_of(v: &serde_json::Value) -> Option<i32> {
    let secs = v["release_date"].as_i64()?;
    // days since 1970 to a year (good enough for a label)
    Some(1970 + (secs as f64 / 31_556_952.0).floor() as i32)
}

pub fn sgdb_game(key: &str, sgdb_id: u64) -> Option<SgdbGame> {
    let v = sgdb_get(key, &format!("/games/id/{sgdb_id}"))?;
    Some((sgdb_id, v["data"]["name"].as_str()?.to_string(), year_of(&v["data"])))
}

/// Games whose name matches, as SteamGridDB's own search box lists them.
pub fn sgdb_search(key: &str, term: &str) -> Vec<SgdbGame> {
    let q = urlencoding::encode(term.trim()).into_owned();
    if q.is_empty() {
        return vec![];
    }
    let Some(v) = sgdb_get(key, &format!("/search/autocomplete/{q}")) else { return vec![] };
    v["data"].as_array().into_iter().flatten().filter_map(|g| Some((g["id"].as_u64()?, g["name"].as_str()?.to_string(), year_of(g)))).take(12).collect()
}

/// How big a picture counts, in pixels: past the most a kind is ever shown at, bigger is not better (a 10000 px wide
/// logo is decoded whole for nothing), so those tie and the votes decide. Covers stop at 600 x 900, the size of nearly
/// all of them: the 660 x 930 ones are another shape and would be cropped.
fn rank(kind: &str, w: u32, h: u32) -> u64 {
    let cap: u64 = match kind {
        "hero" => 3840 * 1240,
        "cover" => 600 * 900,
        "logo" => 4000 * 1000,
        _ => 1024 * 1024,
    };
    (w as u64 * h as u64).min(cap)
}

/// Image list of one kind for a SteamGridDB game, the biggest first (up to `rank`'s cap) and, among the same size, in
/// the site's order (votes): (image id, full url, thumb url).
pub fn sgdb_images(key: &str, sgdb_id: u64, kind: &str) -> Vec<(u64, String, String)> {
    sgdb_ranked(key, sgdb_id, kind).into_iter().map(|(id, url, thumb, _)| (id, url, thumb)).collect()
}

fn sgdb_ranked(key: &str, sgdb_id: u64, kind: &str) -> Vec<(u64, String, String, u64)> {
    let path = sgdb_query(kind).replace("{id}", &sgdb_id.to_string());
    let Some(v) = sgdb_get(key, &path) else { return vec![] };
    let mut list: Vec<(u64, String, String, u64)> = v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let url = i["url"].as_str()?.to_string();
            let thumb = i["thumb"].as_str().unwrap_or(&url).to_string();
            let r = rank(kind, i["width"].as_u64().unwrap_or(0) as u32, i["height"].as_u64().unwrap_or(0) as u32);
            Some((i["id"].as_u64().unwrap_or(0), url, thumb, r))
        })
        .collect();
    list.sort_by(|a, b| b.3.cmp(&a.3));
    list
}

/// Downloads an automatic SteamGridDB picture over the one there was (a new type of file leaves no old one behind).
fn download_sgdb(url: &str, dir: &Path, kind: &str) -> bool {
    let stem = format!("sgdb-{kind}");
    let Some(new) = download(url, dir, &stem) else { return false };
    for old in Listing::read(dir).0 {
        if old != new && old.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(&stem)) {
            let _ = std::fs::remove_file(old);
        }
    }
    true
}

fn ext_of(url: &str) -> &'static str {
    let lower = url.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    if path.ends_with(".png") {
        "png"
    } else if path.ends_with(".webp") {
        "webp"
    } else {
        "jpg"
    }
}

/// Downloads `url` to `<dir>/<stem>.<ext>` (atomically) and returns the file.
pub fn download(url: &str, dir: &Path, stem: &str) -> Option<PathBuf> {
    if !url.starts_with("https://") {
        return None;
    }
    let bytes = agent().get(url).call().ok()?.body_mut().with_config().limit(40 * 1024 * 1024).read_to_vec().ok()?;
    if bytes.len() < 64 {
        return None;
    }
    std::fs::create_dir_all(dir).ok()?;
    let p = dir.join(format!("{stem}.{}", ext_of(url)));
    util::write_atomic(&p, &bytes).ok()?;
    Some(p)
}

// ---------------------------------------------------------------- worker

/// Kinds a game still has no picture for (the cover counts as missing when only the cartucho square exists, since
/// SteamGridDB has proper vertical covers).
fn missing(g: &Game, m: &Meta) -> Vec<&'static str> {
    KINDS
        .into_iter()
        .filter(|k| match *k {
            "cover" => resolve(g, m, "cover").is_none() || (g.local_art.cover.is_none() && g.source == Some(Source::Cartucho) && find_file(&game_dir(&g.id), "sgdb-cover").is_none()),
            "hero" => existing(&g.local_art.hero).is_none() && find_file(&game_dir(&g.id), "own-hero").is_none() && find_file(&game_dir(&g.id), "sgdb-hero").is_none() && find_file(&game_dir(&g.id), "store-hero").is_none(),
            k => resolve(g, m, k).is_none(),
        } || (prefers(k) && find_file(&game_dir(&g.id), &format!("own-{k}")).is_none() && find_file(&game_dir(&g.id), &format!("sgdb-{k}")).is_none()))
        .collect()
}

/// One game: store pictures (no key needed), then SteamGridDB for what is still missing, then the accent colour.
/// Returns true when something new was saved.
fn work(st: &AppState, id: &str) -> bool {
    let Some(g) = st.game(id) else { return false };
    let m = st.meta(id);
    let dir = game_dir(id);
    let now = util::now_secs();
    let mut changed = false;
    let tried = st.art.index.lock().unwrap().tried.get(id).cloned().unwrap_or_default();

    // a game added by hand: the icon of its own program, unless the person picked one
    if g.source.is_some_and(|s| s.reader() == Source::Manual) && find_file(&dir, "own-icon").is_none() && find_file(&dir, EXE_ICON).is_none() {
        if let Some(img) = g.src.as_deref().map(Path::new).filter(|p| p.is_file()).and_then(exe_icon) {
            let mut png = Vec::new();
            if img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok()
                && std::fs::create_dir_all(&dir).is_ok()
                && util::write_atomic(&dir.join(format!("{EXE_ICON}.png")), &png).is_ok()
            {
                changed = true;
            }
        }
    }

    let store = [("cover", &g.store_art.cover), ("hero", &g.store_art.hero), ("logo", &g.store_art.logo)];
    if store.iter().any(|(_, u)| u.is_some()) && now - tried.store_at > RETRY_SECS {
        for (kind, u) in store {
            if let Some(u) = u {
                if find_file(&dir, &format!("store-{kind}")).is_none() && download(u, &dir, &format!("store-{kind}")).is_some() {
                    changed = true;
                }
            }
        }
        st.art.index.lock().unwrap().tried.entry(id.to_string()).or_default().store_at = now;
    }

    // Claude Code's games exist on no site: a match by name would be some other game's picture
    let online = g.source != Some(Source::Claude);
    let need = missing(&g, &m);
    if online && !need.is_empty() && now - tried.sgdb_at > RETRY_SECS {
        if let Some(key) = settings::sgdb_key() {
            if let Some(sid) = st.art.sgdb_id(&g, &key) {
                for kind in need {
                    if let Some((_, url, _)) = sgdb_images(&key, sid, kind).into_iter().next() {
                        if download_sgdb(&url, &dir, kind) {
                            changed = true;
                        }
                    }
                }
            }
            st.art.index.lock().unwrap().tried.entry(id.to_string()).or_default().sgdb_at = now;
        }
    }

    // pictures that came automatically before 2.2.2: swapped for the biggest the site has, once
    if online && !tried.sgdb_sized {
        if let Some(key) = settings::sgdb_key() {
            let have: Vec<(&str, PathBuf)> = KINDS.iter().filter_map(|k| find_file(&dir, &format!("sgdb-{k}")).map(|p| (*k, p))).collect();
            if !have.is_empty() {
                if let Some(sid) = st.art.sgdb_id(&g, &key) {
                    for (kind, p) in have {
                        let now_rank = image::image_dimensions(&p).map(|(w, h)| rank(kind, w, h)).unwrap_or(0);
                        if let Some((_, url, _, best)) = sgdb_ranked(&key, sid, kind).into_iter().next() {
                            if best > now_rank && download_sgdb(&url, &dir, kind) {
                                changed = true;
                            }
                        }
                    }
                }
            }
            st.art.index.lock().unwrap().tried.entry(id.to_string()).or_default().sgdb_sized = true;
        }
    }

    let m = st.meta(id);
    let pic = resolve(&g, &m, "hero").or_else(|| resolve(&g, &m, "cover"));
    if let Some(p) = pic {
        if st.art.ensure_color(&p) {
            changed = true;
        }
    }
    st.art.save_index();
    changed
}

pub fn start_worker(app: AppHandle, st: Arc<AppState>) {
    let ids: Vec<String> = st.snap.read().unwrap().games.iter().map(|g| g.id.clone()).collect();
    st.art.enqueue(ids);
    std::thread::spawn(move || loop {
        let id = {
            let mut q = st.art.queue.lock().unwrap();
            loop {
                if let Some(id) = q.pop_front() {
                    break id;
                }
                q = st.art.wake.wait(q).unwrap();
            }
        };
        st.art.queued.lock().unwrap().remove(&id);
        if work(&st, &id) {
            if let Some(v) = st.view(&id) {
                let _ = app.emit("game", &v);
            }
        }
    });
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::Path;

    #[test]
    fn bigger_pictures_rank_higher_up_to_what_is_shown() {
        use super::rank;
        assert!(rank("hero", 3840, 1240) > rank("hero", 1920, 620));
        assert_eq!(rank("hero", 7680, 2480), rank("hero", 3840, 1240));
        // covers: 600 x 900 is the top, the 660 x 930 shape does not win over it
        assert_eq!(rank("cover", 660, 930), rank("cover", 600, 900));
        assert!(rank("logo", 5000, 1200) > rank("logo", 600, 215));
        assert_eq!(rank("logo", 10000, 4919), rank("logo", 5000, 1000));
        assert!(rank("icon", 512, 512) > rank("icon", 0, 0));
    }

    #[test]
    fn prefer_bits_follow_the_setting() {
        super::set_prefer(&["logo".into(), "cover".into(), "nonsense".into()]);
        assert!(super::prefers("cover") && super::prefers("logo"));
        assert!(!super::prefers("hero") && !super::prefers("icon") && !super::prefers("nonsense"));
        super::set_prefer(&[]);
        assert!(super::KINDS.iter().all(|k| !super::prefers(k)));
    }

    #[test]
    fn icon_from_a_program() {
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let img = super::exe_icon(&Path::new(&windir).join("explorer.exe")).expect("explorer.exe has an icon");
        assert_eq!(img.dimensions(), (256, 256));
        assert!(img.pixels().any(|p| p.0[3] == 0) && img.pixels().any(|p| p.0[3] == 255));

        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("game.exe");
        std::fs::write(&fake, b"MZ not a real program").unwrap();
        assert!(super::exe_icon(&fake).is_none());
    }
}
