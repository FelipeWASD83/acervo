//! The window's state and what used to be the page's script (ui/app.js): data, navigation, clicks, keys, events from
//! the background threads. Each screen paints itself in its own file (chrome, home, game, library, settings, sheets,
//! menu) as more `impl App` blocks.

use crate::fmt;
use crate::gfx::{pal, Block, Gfx, Layer, C, R};
use crate::i18n::{t, tv};
use crate::images::{Images, Key};
use crate::island::Island;
use crate::state::{AppState, GameView};
use acervo_core::db::Collection;
use acervo_core::settings::Settings;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use win::UI::Composition::ContainerVisual;
use win::Win32::Foundation::HWND;
use windows_numerics::{Vector2, Vector3};

pub const BARRA: f32 = 72.0;
pub const TRILHO: f32 = 76.0;
pub const SHOWS: [&str; 7] = ["all", "favorites", "playing", "recent30", "never", "over10", "hidden"];
pub const STORES: [&str; 7] = ["steam", "epic", "xbox", "cartucho", "claude", "other", "manual"];
pub const SORTS: [&str; 5] = ["recent", "played", "az", "size", "score"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Home,
    Game,
    Library,
    Settings,
}

/// What a clickable place does.
#[derive(Clone, PartialEq, Debug)]
pub enum A {
    WinMin,
    WinMax,
    WinClose,
    Recent(String),
    Nav(View),
    NavSettings,
    /// play, fav, details, folder, bg, edit, art, organize
    Act(&'static str, String),
    Back,
    OpenInstall(String),
    Exe(Option<String>),
    ExeOther,
    // library
    AddGame,
    Field(Fid),
    Show(&'static str),
    Drop(&'static str),
    DropX(&'static str),
    SizeSlider,
    LibMode(&'static str),
    Card(String),
    Row(String),
    Head(&'static str),
    // menu
    MenuItem(usize),
    // settings
    Lang(&'static str),
    Switch(&'static str),
    /// a kind of art in "always use SteamGridDB"
    Prefer(&'static str),
    KeySave,
    FpsGrant,
    KeyRemove,
    FolderRemove(String),
    FolderAdd,
    UpdateCheck,
    UpdateInstall,
    OpenData,
    // sheets
    SheetClose,
    Scrim,
    BgPick(usize),
    BgDefault,
    BgOwn,
    ManualPickExe,
    ArtSlot(&'static str),
    ArtRemove(&'static str),
    /// the SteamGridDB picker of one kind, from the art sheet
    ArtSgdb(&'static str),
    SgdbPick(usize),
    SgdbMore,
    SgdbNotThis,
    SgdbSearchGo,
    SgdbGame(u64),
    SgdbBack,
    ManualSave,
    ManualRemove,
    SheetCancel,
    Confirm,
    CollSave,
    /// a place that only takes the mouse (the sheet itself), so clicks don't fall through
    Block,
}

/// Text fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Fid {
    Search,
    Key,
    CollName,
    ManualName,
    ManualArgs,
    SgdbSearch,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Chrome,
    Page,
    Sheet,
    Menu,
}

pub struct Hit {
    pub r: R,
    pub a: A,
}

pub struct HitSet {
    pub owner: &'static str,
    pub region: Region,
    /// in the scrolling content of the page (or of the sheet)
    pub scroll: bool,
    pub clip: Option<R>,
    pub hits: Vec<Hit>,
}

#[derive(Default, Clone, Copy)]
pub struct Dirty {
    pub chrome: bool,
    pub page: bool,
    pub sheet: bool,
    pub menu: bool,
    pub toasts: bool,
    pub usage: bool,
}

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub until: Instant,
    pub born: Instant,
}

/// A smooth scroll position.
#[derive(Default, Clone, Copy)]
pub struct Scroll {
    pub y: f32,
    pub target: f32,
    pub max: f32,
    /// speed in DIPs per second, for the spring
    pub v: f32,
}

/// Stiffness of the scroll spring (critically damped): a wheel notch settles in ~170 ms whatever the monitor's rate.
const SPRING_W: f32 = 28.0;

impl Scroll {
    pub fn clamp(&mut self) {
        let max = self.max.max(0.0);
        self.target = self.target.clamp(0.0, max);
        let y = self.y.clamp(0.0, max);
        if y != self.y {
            self.v = 0.0;
        }
        self.y = y;
    }

    /// Moves toward the target by `dt` seconds of a critically damped spring: starts and ends each notch gently and
    /// keeps the speed steady while the wheel turns, instead of jumping a fixed share of the gap every frame (which made
    /// it 4 times faster and jumpy at 250 Hz). True while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if (self.target - self.y).abs() < 0.25 && self.v.abs() < 8.0 {
            let moved = self.y != self.target || self.v != 0.0;
            self.y = self.target;
            self.v = 0.0;
            return moved;
        }
        let mut left = dt;
        while left > 0.0 {
            let h = left.min(0.002);
            let acc = SPRING_W * SPRING_W * (self.target - self.y) - 2.0 * SPRING_W * self.v;
            self.v += acc * h;
            self.y += self.v * h;
            left -= h;
        }
        let max = self.max.max(0.0);
        if self.y < 0.0 || self.y > max {
            self.y = self.y.clamp(0.0, max);
            self.v = 0.0;
        }
        true
    }
}

/// A one-line text field.
#[derive(Default, Clone)]
pub struct Field {
    pub text: String,
    /// caret and selection anchor, in chars
    pub caret: usize,
    pub anchor: usize,
    pub max: usize,
    pub password: bool,
}

impl Field {
    pub fn new(text: &str, max: usize) -> Field {
        let n = text.chars().count();
        Field { text: text.to_string(), caret: n, anchor: n, max, password: false }
    }
}

pub struct App {
    /// when the animation clock last ticked
    pub last_tick: Option<Instant>,
    /// the SteamGridDB game of a game was just changed in the picker: say so when its pictures arrive
    pub sgdb_fixed: bool,
    pub g: Gfx,
    pub hwnd: HWND,
    pub handle: AppHandle,
    pub st: Arc<AppState>,
    pub island: Arc<Island>,
    pub w: f32,
    pub h: f32,
    pub root: ContainerVisual,
    pub l_page: Layer,
    pub l_chrome: Layer,
    pub l_overlay: Layer,
    pub l_top: Layer,
    // data (the page's `state`)
    pub games: Vec<GameView>,
    pub by_id: HashMap<String, usize>,
    pub collections: Vec<Collection>,
    pub settings: Settings,
    pub version: &'static str,
    pub has_cartucho: bool,
    pub has_key: bool,
    pub data_dir: String,
    pub view: View,
    pub prev_view: View,
    pub featured: Option<String>,
    pub game_id: Option<String>,
    pub show: String,
    pub store: String,
    pub genre: String,
    pub collection: i64,
    pub sort: String,
    pub lib_view: String,
    pub query: String,
    pub cover_size: u32,
    pub arte: C,
    pub no_arte: C,
    /// the island over the bar: (center, height) in window DIP
    pub docked: Option<(f32, f32)>,
    pub usage: Option<(Option<u32>, Option<u32>)>,
    // interaction
    pub hover: Option<A>,
    pub press: Option<A>,
    pub mouse: (f32, f32),
    pub hits: Vec<HitSet>,
    pub focus: Option<Fid>,
    pub fields: HashMap<Fid, Field>,
    /// where each field's text starts inside its clickable box, its width and its text style
    pub field_geo: HashMap<Fid, (f32, f32, crate::gfx::T)>,
    pub caret_on: bool,
    pub dirty: Dirty,
    /// the monitor the window was last seen on (to read its HDR state again only when it changes)
    pub monitor: isize,
    pub images: Images,
    pub toasts: Vec<Toast>,
    pub scroll: Scroll,
    pub sheet_scroll: Scroll,
    pub dragging_size: bool,
    pub size_save_at: Option<Instant>,
    pub search_at: Option<Instant>,
    pub ui: crate::chrome::Ui,
    pub home: crate::home::Home,
    pub gp: crate::game::GamePage,
    pub lib: crate::library::Lib,
    pub setp: crate::settings::SetPage,
    pub sheet: Option<crate::sheets::Sheet>,
    pub menu: Option<crate::menu::Menu>,
    pub ready: bool,
    pub started: Instant,
    pub test: Option<crate::testmode::Test>,
    pub quitting: bool,
    pub frames: u64,
    pub bg: Block,
}

/// Runs `work` on a new thread and hands its result to the window.
pub fn spawn<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
    std::thread::spawn(move || {
        let v = work();
        crate::win::post(Box::new(move |a: &mut App| done(a, v)));
    });
}

impl App {
    /// `views` is the shelf, built by the loading thread while the window was created.
    pub fn new(g: Gfx, hwnd: HWND, handle: AppHandle, root: ContainerVisual, images: Images, views: Vec<GameView>) -> App {
        let st = handle.state::<Arc<AppState>>().inner().clone();
        let island = handle.state::<Arc<Island>>().inner().clone();
        let settings = st.settings.lock().unwrap().clone();
        let bg = Block::new(&g, &root);
        let l_page = Layer::new(&g, &root);
        let l_chrome = Layer::new(&g, &root);
        let l_overlay = Layer::new(&g, &root);
        let l_top = Layer::new(&g, &root);
        let ui = crate::chrome::Ui::new(&g, &l_chrome.0, &l_top.0);
        let mut a = App {
            ui,
            home: Default::default(),
            gp: Default::default(),
            lib: Default::default(),
            setp: Default::default(),
            g,
            hwnd,
            handle,
            st: st.clone(),
            island,
            w: 1000.0,
            h: 640.0,
            root,
            l_page,
            l_chrome,
            l_overlay,
            l_top,
            games: Vec::new(),
            by_id: HashMap::new(),
            collections: Vec::new(),
            version: env!("CARGO_PKG_VERSION"),
            has_cartucho: acervo_core::cartucho::data_dir().is_some(),
            has_key: acervo_core::settings::sgdb_key().is_some(),
            data_dir: acervo_core::paths::data_dir().to_string_lossy().into_owned(),
            view: View::Home,
            prev_view: View::Home,
            featured: None,
            game_id: None,
            show: "all".into(),
            store: String::new(),
            genre: String::new(),
            collection: 0,
            sort: "recent".into(),
            lib_view: "grid".into(),
            query: String::new(),
            cover_size: 176,
            arte: pal::DESTAQUE,
            no_arte: pal::NO_DESTAQUE,
            docked: None,
            usage: None,
            hover: None,
            press: None,
            mouse: (-1.0, -1.0),
            hits: Vec::new(),
            focus: None,
            fields: HashMap::new(),
            field_geo: HashMap::new(),
            caret_on: true,
            dirty: Dirty::default(),
            monitor: 0,
            images,
            toasts: Vec::new(),
            scroll: Scroll::default(),
            sheet_scroll: Scroll::default(),
            last_tick: None,
            sgdb_fixed: false,
            dragging_size: false,
            size_save_at: None,
            search_at: None,
            sheet: None,
            menu: None,
            ready: false,
            started: Instant::now(),
            test: None,
            quitting: false,
            frames: 0,
            bg,
            settings,
        };
        a.fields.insert(Fid::Search, Field::new("", 200));
        a.boot(views);
        a
    }

    /// The page's start(): data, the 1.1 filter migration, the library rows from the settings.
    fn boot(&mut self, views: Vec<GameView>) {
        self.set_games(views);
        self.collections = self.st.collections();
        crate::i18n::set_language(&self.settings.language);
        let old = self.settings.filter.clone();
        if !old.is_empty() && old != "all" {
            let mut patch = serde_json::Map::new();
            patch.insert("filter".into(), "all".into());
            if STORES.contains(&old.as_str()) {
                self.settings.store = old.clone();
            }
            if old == "favorites" {
                self.settings.show = "favorites".into();
            }
            patch.insert("store".into(), self.settings.store.clone().into());
            patch.insert("show".into(), self.settings.show.clone().into());
            self.save_settings(Value::Object(patch));
        }
        let s = &self.settings;
        self.show = if SHOWS.contains(&s.show.as_str()) { s.show.clone() } else { "all".into() };
        self.store = s.store.clone();
        self.genre = s.genre.clone();
        self.collection = s.collection;
        self.lib_view = if s.library_view == "list" { "list".into() } else { "grid".into() };
        self.cover_size = if s.cover_size == 0 { 176 } else { s.cover_size.clamp(120, 300) };
        self.sort = if SORTS.contains(&s.sort.as_str()) || s.sort == "source" { s.sort.clone() } else { "recent".into() };
    }

    // ------------------------------------------------------------ data

    pub fn set_games(&mut self, list: Vec<GameView>) {
        self.by_id = list.iter().enumerate().map(|(i, g)| (g.id.clone(), i)).collect();
        self.games = list;
    }

    pub fn update_game(&mut self, v: GameView) {
        if let Some(&i) = self.by_id.get(&v.id) {
            self.games[i] = v;
        } else {
            self.by_id.insert(v.id.clone(), self.games.len());
            self.games.push(v);
        }
    }

    pub fn game(&self, id: &str) -> Option<&GameView> {
        self.by_id.get(id).map(|&i| &self.games[i])
    }

    pub fn reload_shelf(&mut self) {
        self.collections = self.st.collections();
        self.set_games(self.st.views());
    }

    pub fn recent_games(&self) -> Vec<&GameView> {
        recent(&self.games)
    }

    pub fn pick_featured(&self) -> Option<&GameView> {
        if let Some(g) = self.featured.as_deref().and_then(|id| self.game(id)) {
            return Some(g);
        }
        featured_of(&self.games, &self.settings.featured)
    }

    /// The art colour of the game on screen; without one, the app's own white.
    pub fn set_accent(&mut self, color: Option<&str>) {
        let c = color.and_then(C::from_hex_str).unwrap_or(pal::DESTAQUE);
        let no = if fmt::luminance((c.0, c.1, c.2)) > 0.3 { pal::NO_DESTAQUE } else { pal::WHITE };
        if c != self.arte {
            self.arte = c;
            self.no_arte = no;
            self.dirty.chrome = true;
        }
    }

    pub fn save_settings(&mut self, patch: Value) {
        if let Value::Object(m) = &patch {
            // the change is on screen at once; the program's answer comes back after
            let mut cur = serde_json::to_value(&self.settings).unwrap_or(Value::Null);
            if let Value::Object(c) = &mut cur {
                for (k, v) in m {
                    c.insert(k.clone(), v.clone());
                }
            }
            if let Ok(s) = serde_json::from_value::<Settings>(cur) {
                self.settings = s;
            }
        }
        // one thread, in order: two quick clicks saved on two threads could finish the other way round and the older
        // answer would undo the newer click; and only the answer to the last save replaces what is on screen
        static SAVER: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>>> = std::sync::OnceLock::new();
        static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let tx = SAVER.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
            std::thread::Builder::new()
                .name("acervo-settings".into())
                .spawn(move || {
                    for job in rx {
                        job();
                    }
                })
                .expect("settings thread");
            std::sync::Mutex::new(tx)
        });
        PENDING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let h = self.handle.clone();
        let _ = tx.lock().unwrap().send(Box::new(move || {
            let r = crate::commands::save_settings(h.clone(), h.state(), patch);
            crate::win::post(Box::new(move |a: &mut App| {
                let last = PENDING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst) == 1;
                match r {
                    Ok(s) if last => a.settings = s,
                    Ok(_) => {}
                    Err(e) => a.toast(&tv("error", &[("e", &e)]), true, 3200),
                }
            }));
        }));
    }

    // ------------------------------------------------------------ layout helpers

    /// --lado: clamp(32px, 4.2vw, 120px)
    pub fn lado(&self) -> f32 {
        (self.w * 0.042).clamp(32.0, 120.0)
    }

    pub fn esq(&self) -> f32 {
        TRILHO + self.lado()
    }

    // ------------------------------------------------------------ navigation

    pub fn show(&mut self, view: View, swap: bool) {
        if view != View::Game && view != self.view && self.view != View::Game {
            self.prev_view = self.view;
        }
        if view == View::Game && self.view != View::Game {
            self.prev_view = self.view;
        }
        let changed = view != self.view;
        self.close_menu();
        self.view = view;
        if changed {
            self.leave_views();
            self.scroll = Scroll::default();
            self.enter_animation();
        }
        if view != View::Game {
            let c = self.pick_featured().and_then(|g| g.color.clone());
            self.set_accent(c.as_deref());
        }
        self.render_view(swap);
        self.dirty.chrome = true;
    }

    /// Drops the surfaces of screens not on view (memory goes back as soon as a screen is left).
    fn leave_views(&mut self) {
        if self.view != View::Home {
            self.home.clear();
        }
        if self.view != View::Game {
            self.gp.clear();
        }
        if self.view != View::Library {
            self.lib.clear();
        }
        if self.view != View::Settings {
            self.setp.clear();
        }
        self.drop_hits(Region::Page);
        if self.focus == Some(Fid::Search) && self.view != View::Library {
            self.focus = None;
        }
    }

    /// The page's "entrar" animation: opacity 0 and 6px lower, to place, in 240 ms.
    fn enter_animation(&mut self) {
        let v = self.l_page.visual();
        self.g.anim_scalar(&v, "Opacity", 0.0, 1.0, 240, 0);
        self.g.anim_vec3(&v, "Offset", Vector3::new(0.0, 6.0, 0.0), Vector3::new(0.0, 0.0, 0.0), 240);
    }

    pub fn render_view(&mut self, swap: bool) {
        match self.view {
            View::Home => self.render_home(swap),
            View::Game => self.render_game(),
            View::Library => self.render_library(),
            View::Settings => self.render_settings(),
        }
    }

    /// The page's refreshVisible(): new data for the screen on view, keeping what it already shows.
    pub fn refresh_visible(&mut self) {
        match self.view {
            View::Home => self.render_home(false),
            View::Library => self.render_library(),
            View::Game => {
                if let Some(c) = self.game_id.as_deref().and_then(|id| self.game(id)).map(|g| g.color.clone()) {
                    self.set_accent(c.as_deref());
                }
                self.render_game_keep();
            }
            View::Settings => self.render_settings(),
        }
        self.dirty.chrome = true;
    }

    pub fn feature(&mut self, id: &str) {
        if self.game(id).is_none() {
            return;
        }
        let changed = self.featured.as_deref() != Some(id);
        self.featured = Some(id.to_string());
        if self.view == View::Home {
            self.render_home(changed);
        }
        self.dirty.chrome = true;
    }

    pub fn open_game(&mut self, id: &str) {
        self.game_id = Some(id.to_string());
        self.featured = Some(id.to_string());
        self.show(View::Game, false);
    }

    pub fn go_back(&mut self) {
        let to = self.prev_view;
        self.show(if to == View::Game { View::Library } else { to }, false);
    }

    // ------------------------------------------------------------ actions on a game (the page's act())

    pub fn act(&mut self, action: &str, id: &str, anchor: Option<R>) {
        let Some(g) = self.game(id) else { return };
        let fav = g.favorite;
        match action {
            "play" => self.play_game(id),
            "fav" => {
                let h = self.handle.clone();
                let id = id.to_string();
                spawn(move || crate::commands::set_favorite(h.state(), id, !fav), |a, r| a.after_view(r));
            }
            "details" => {
                self.game_id = Some(id.to_string());
                self.show(View::Game, false);
            }
            "folder" => {
                if let Err(e) = crate::commands::open_folder(self.handle.state(), id.to_string()) {
                    self.toast(&tv("error", &[("e", &e)]), true, 3200);
                }
            }
            "bg" => self.open_backgrounds(id),
            "edit" => self.open_manual(Some(id.to_string())),
            "art" => self.open_art(id),
            "organize" => {
                let r = anchor.unwrap_or(R::new(self.mouse.0, self.mouse.1, 0.0, 0.0));
                self.open_game_menu(id, r.x, r.bottom() + 8.0, false);
            }
            _ => {}
        }
    }

    pub fn after_view(&mut self, r: Result<GameView, String>) {
        match r {
            Ok(v) => {
                self.update_game(v);
                self.refresh_visible();
            }
            Err(e) => self.toast(&tv("error", &[("e", &e)]), true, 3200),
        }
    }

    /// Play. With "close on play" on, the program waits for the tray watcher to see the game and then closes
    /// (events "closing" and "launch-timeout").
    pub fn play_game(&mut self, id: &str) {
        let name = self.game(id).map(|g| g.name.clone()).unwrap_or_default();
        let h = self.handle.clone();
        let id2 = id.to_string();
        spawn(
            move || {
                let r = crate::commands::play(h.clone(), h.state(), id2.clone());
                r.map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            },
            move |a, r| match r {
                Ok(v) => {
                    let closing = v.get("closing").and_then(Value::as_bool).unwrap_or(false);
                    a.toast(&tv(if closing { "opening.close" } else { "opening" }, &[("name", &name)]), false, if closing { 6000 } else { 3200 });
                    a.settings.featured = a.featured.clone().unwrap_or_default();
                    if let Some(t) = a.test.as_mut() {
                        t.played(Ok(closing));
                    }
                }
                Err(e) => {
                    a.toast(&tv("open.failed", &[("e", &e)]), true, 8000);
                    if let Some(t) = a.test.as_mut() {
                        t.played(Err(e));
                    }
                }
            },
        );
        self.settings.featured = id.to_string();
    }

    pub fn set_hidden(&mut self, id: &str, on: bool) {
        let h = self.handle.clone();
        let id = id.to_string();
        spawn(
            {
                let id = id.clone();
                move || crate::commands::set_hidden(h.state(), id, on)
            },
            move |a, r| match r {
                Ok(v) => {
                    let name = v.name.clone();
                    a.update_game(v);
                    if on && a.featured.as_deref() == Some(id.as_str()) {
                        a.featured = None;
                    }
                    a.toast(&tv(if on { "hidden.toast" } else { "shown.toast" }, &[("name", &name)]), false, 3200);
                    a.refresh_visible();
                }
                Err(e) => a.toast(&tv("error", &[("e", &e)]), true, 3200),
            },
        );
    }

    // ------------------------------------------------------------ toasts

    pub fn toast(&mut self, text: &str, bad: bool, ms: u64) {
        let now = Instant::now();
        self.toasts.push(Toast { text: text.to_string(), bad, until: now + Duration::from_millis(ms), born: now });
        self.dirty.toasts = true;
        crate::win::set_timer(crate::win::TIMER_TOAST, 100);
    }

    // ------------------------------------------------------------ hits

    pub fn set_hits(&mut self, owner: &'static str, region: Region, scroll: bool, clip: Option<R>, hits: Vec<Hit>) {
        self.hits.retain(|h| h.owner != owner);
        self.hits.push(HitSet { owner, region, scroll, clip, hits });
    }

    pub fn drop_hits(&mut self, region: Region) {
        self.hits.retain(|h| h.region != region);
    }

    pub fn drop_owner(&mut self, owner: &'static str) {
        self.hits.retain(|h| h.owner != owner);
    }

    fn region_z(r: Region) -> u8 {
        match r {
            Region::Page => 0,
            Region::Chrome => 1,
            Region::Sheet => 2,
            Region::Menu => 3,
        }
    }

    /// What is under the mouse, and in which region.
    pub fn hit_at(&self, x: f32, y: f32) -> Option<(A, Region, R)> {
        let mut best: Option<(u8, usize, &Hit, Region, f32)> = None;
        let sheet_open = self.sheet.is_some();
        for (si, set) in self.hits.iter().enumerate() {
            let z = Self::region_z(set.region);
            if sheet_open && z < 2 {
                continue;
            }
            if let Some(c) = set.clip {
                if !c.contains(x, y) {
                    continue;
                }
            }
            let dy = if set.scroll {
                if set.region == Region::Sheet { self.sheet_scroll.y } else { self.scroll.y }
            } else {
                0.0
            };
            for h in set.hits.iter().rev() {
                if h.r.contains(x, y + dy) {
                    if best.as_ref().is_none_or(|b| (z, si) > (b.0, b.1)) {
                        best = Some((z, si, h, set.region, dy));
                    }
                    break;
                }
            }
        }
        best.map(|(_, _, h, r, dy)| (h.a.clone(), r, h.r.moved(0.0, -dy)))
    }

    pub fn region_of(&self, a: &A) -> Option<Region> {
        self.hits.iter().find(|s| s.hits.iter().any(|h| &h.a == a)).map(|s| s.region)
    }

    fn mark(&mut self, r: Option<Region>) {
        match r {
            Some(Region::Chrome) => self.dirty.chrome = true,
            Some(Region::Page) => self.dirty.page = true,
            Some(Region::Sheet) => self.dirty.sheet = true,
            Some(Region::Menu) => self.dirty.menu = true,
            None => {}
        }
    }

    pub fn is_hover(&self, a: &A) -> bool {
        self.hover.as_ref() == Some(a)
    }

    // ------------------------------------------------------------ input

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        if self.dragging_size {
            self.size_drag(x);
            return;
        }
        let now = self.hit_at(x, y).map(|h| h.0);
        if now != self.hover {
            let old = std::mem::replace(&mut self.hover, now.clone());
            if let Some(o) = &old {
                if !self.hover_handled(o, false) {
                    let r = self.region_of(o);
                    self.mark(r);
                }
            }
            if let Some(n) = &now {
                if !self.hover_handled(n, true) {
                    let r = self.region_of(n);
                    self.mark(r);
                }
            }
        }
    }

    /// Hovers that move a visual instead of repainting (the library cards).
    fn hover_handled(&mut self, a: &A, on: bool) -> bool {
        match a {
            A::Card(id) => {
                let id = id.clone();
                self.card_hover(&id, on);
                true
            }
            A::Row(_) => {
                self.dirty.page = true;
                true
            }
            _ => false,
        }
    }

    pub fn mouse_leave(&mut self) {
        self.mouse_move(-100.0, -100.0);
    }

    /// Which cursor goes over the current place.
    pub fn cursor(&self) -> crate::win::Cursor {
        match &self.hover {
            Some(A::Field(_)) => crate::win::Cursor::Text,
            Some(A::Block) | Some(A::Scrim) | None => crate::win::Cursor::Arrow,
            Some(_) => crate::win::Cursor::Hand,
        }
    }

    /// Whether the point is free top bar (the window is dragged from there).
    pub fn is_caption(&self, x: f32, y: f32) -> bool {
        if self.sheet.is_some() || self.menu.is_some() {
            return false;
        }
        y < BARRA && self.hit_at(x, y).is_none() && x > 0.0
    }

    pub fn mouse_down(&mut self, x: f32, y: f32, right: bool) {
        self.mouse = (x, y);
        let hit = self.hit_at(x, y);
        // the menu closes on a press outside it (and outside the pill that opened it)
        if self.menu.is_some() {
            let inside = matches!(hit, Some((_, Region::Menu, _)));
            let on_opener = matches!(&hit, Some((A::Drop(k), _, _)) if self.menu.as_ref().is_some_and(|m| m.opener.as_deref() == Some(*k)));
            if !inside && !on_opener {
                self.close_menu();
            }
        }
        let hit = self.hit_at(x, y);
        if right {
            if let Some((A::Card(id) | A::Row(id), _, _)) = &hit {
                let id = id.clone();
                self.open_game_menu(&id, x, y, true);
            }
            return;
        }
        // a click on a field puts the caret there; anywhere else takes the focus away
        match &hit {
            Some((A::Field(f), _, r)) => {
                let f = *f;
                self.focus_field(f);
                self.field_click(f, x - r.x);
            }
            _ => {
                if self.focus.is_some() {
                    self.focus = None;
                    self.dirty.page = true;
                    self.dirty.sheet = true;
                }
            }
        }
        if let Some((A::SizeSlider, _, r)) = &hit {
            self.dragging_size = true;
            self.lib.slider = Some(*r);
            self.size_drag(x);
            return;
        }
        self.press = hit.map(|h| h.0);
        if let Some(A::Card(id)) = &self.press {
            let id = id.clone();
            self.card_press(&id, true);
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32) {
        if self.dragging_size {
            self.dragging_size = false;
            return;
        }
        let pressed = self.press.take();
        if let Some(A::Card(id)) = &pressed {
            let id = id.clone();
            self.card_press(&id, false);
        }
        let Some(p) = pressed else { return };
        let Some((a, _, r)) = self.hit_at(x, y) else { return };
        if a == p {
            self.click(a, r);
        }
    }

    pub fn wheel(&mut self, delta: f32) {
        self.close_menu();
        let step = -delta / 120.0 * 100.0;
        if self.sheet.is_some() {
            let s = &mut self.sheet_scroll;
            if s.max > 0.0 {
                s.target = (s.target + step).clamp(0.0, s.max);
                crate::win::animate(true);
            }
            return;
        }
        let s = &mut self.scroll;
        if s.max > 0.0 {
            s.target = (s.target + step).clamp(0.0, s.max);
            crate::win::animate(true);
        }
    }

    /// Smooth scrolling and everything that follows the clock; true while something still moves.
    pub fn tick(&mut self) -> bool {
        let mut moving = false;
        // real time since the last tick; the first tick of a new movement counts as one frame
        let now = Instant::now();
        let dt = match self.last_tick {
            Some(t) if now.duration_since(t).as_secs_f32() < 0.1 => now.duration_since(t).as_secs_f32().min(0.034),
            _ => 0.004,
        };
        self.last_tick = Some(now);
        for (sheet, s) in [(false, self.scroll), (true, self.sheet_scroll)] {
            let mut s = s;
            if !s.step(dt) {
                continue;
            }
            if s.y != s.target || s.v != 0.0 {
                moving = true;
            }
            if sheet {
                self.sheet_scroll = s;
                self.sheet_scrolled();
            } else {
                self.scroll = s;
                self.page_scrolled();
            }
        }
        if let Some(t) = self.test.as_mut() {
            t.traced(self.scroll.y);
            if t.wants_ticks() {
                moving = true;
            }
        }
        moving
    }

    pub fn page_scrolled(&mut self) {
        match self.view {
            View::Library => self.library_scrolled(),
            View::Game => self.game_scrolled(),
            View::Settings => self.settings_scrolled(),
            View::Home => {}
        }
    }

    pub fn key_down(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        const VK_ESCAPE: u32 = 0x1B;
        if vk == VK_ESCAPE {
            if self.menu.is_some() {
                self.close_menu();
            } else if self.sheet.as_ref().is_some_and(|s| matches!(s.body, crate::sheets::Body::Sgdb(_))) {
                // the SteamGridDB picker goes back to the art sheet, keeping what was picked there
                self.sgdb_back();
            } else if self.sheet.is_some() {
                self.close_sheet();
            } else if self.view == View::Game {
                let to = if self.prev_view == View::Game { View::Library } else { self.prev_view };
                self.show(to, false);
            } else if self.view == View::Settings {
                self.show(self.prev_view, false);
            } else if self.focus.is_some() {
                self.focus = None;
                self.dirty.page = true;
            }
            return true;
        }
        if let Some(f) = self.focus {
            if self.field_key(f, vk, ctrl, shift) {
                return true;
            }
        }
        if self.sheet.is_some() {
            return false;
        }
        // "/" (when not typing) or Ctrl+F: the library search
        if ctrl && vk == 0x46 {
            if self.view != View::Library {
                self.show(View::Library, false);
            }
            self.focus_field(Fid::Search);
            return true;
        }
        false
    }

    pub fn char_in(&mut self, ch: char) {
        if let Some(f) = self.focus {
            self.field_char(f, ch);
            return;
        }
        if ch == '/' && self.sheet.is_none() {
            if self.view != View::Library {
                self.show(View::Library, false);
            }
            self.focus_field(Fid::Search);
        }
    }

    /// A click on a place: what each button of the page did.
    pub fn click(&mut self, a: A, r: R) {
        match a {
            A::WinMin => crate::win::effect(crate::win::Effect::Minimize),
            A::WinMax => crate::win::effect(crate::win::Effect::ToggleMax),
            A::WinClose => crate::win::effect(crate::win::Effect::Close),
            A::Recent(id) => {
                self.feature(&id);
                if self.view != View::Home {
                    self.show(View::Home, false);
                }
            }
            A::Nav(v) => self.show(v, false),
            A::NavSettings => {
                let to = if self.view == View::Settings { self.prev_view } else { View::Settings };
                self.show(to, false);
            }
            A::Act(act, id) => self.act(act, &id, Some(r)),
            A::Back => self.go_back(),
            A::OpenInstall(id) => self.act("folder", &id, None),
            A::Exe(p) => self.set_exe(p),
            A::ExeOther => self.pick_exe(),
            A::AddGame => self.open_manual(None),
            A::Field(_) => {}
            A::Show(s) => {
                self.show = s.to_string();
                self.save_filters();
                self.render_library();
            }
            A::Drop(k) => {
                if self.menu.as_ref().is_some_and(|m| m.opener.as_deref() == Some(k)) {
                    self.close_menu();
                } else {
                    self.open_drop(k, r);
                }
            }
            A::DropX(k) => {
                match k {
                    "store" => self.store.clear(),
                    "genre" => self.genre.clear(),
                    "collection" => self.collection = 0,
                    _ => {}
                }
                self.save_filters();
                self.render_library();
            }
            A::SizeSlider => {}
            A::LibMode(m) => {
                self.lib_view = m.to_string();
                self.save_settings(serde_json::json!({ "libraryView": m }));
                self.scroll = Scroll::default();
                self.render_library();
            }
            A::Card(id) | A::Row(id) => self.open_game(&id),
            A::Head(k) => {
                self.sort = k.to_string();
                self.save_settings(serde_json::json!({ "sort": k }));
                self.render_library();
            }
            A::MenuItem(i) => self.menu_click(i),
            A::Lang(_) | A::Switch(_) | A::Prefer(_) | A::KeySave | A::KeyRemove | A::FolderRemove(_) | A::FolderAdd | A::UpdateCheck | A::UpdateInstall | A::OpenData | A::FpsGrant => self.settings_click(a),
            A::Scrim if self.sheet.as_ref().is_some_and(|s| matches!(s.body, crate::sheets::Body::Sgdb(_))) => self.sgdb_back(),
            A::SheetClose | A::Scrim | A::SheetCancel => self.close_sheet(),
            A::BgPick(_) | A::BgDefault | A::BgOwn | A::ManualPickExe | A::ArtSlot(_) | A::ArtRemove(_) | A::ArtSgdb(_) | A::SgdbPick(_) | A::SgdbMore | A::SgdbNotThis | A::SgdbSearchGo | A::SgdbGame(_) | A::SgdbBack | A::ManualSave | A::ManualRemove | A::Confirm | A::CollSave => self.sheet_click(a),
            A::Block => {}
        }
    }

    // ------------------------------------------------------------ events from the background threads

    pub fn event(&mut self, name: &str, v: Value) {
        match name {
            "games" => {
                self.set_games(self.st.views());
                self.refresh_visible();
            }
            "game" => {
                let id = v.get("id").and_then(Value::as_str).map(str::to_string).or_else(|| v.as_str().map(str::to_string));
                if let Some(gv) = id.and_then(|id| self.st.view(&id)) {
                    self.update_game(gv);
                    self.refresh_visible();
                }
            }
            "usage" => {
                let n = |k: &str| v.get(k).and_then(Value::as_u64).map(|x| x as u32);
                self.usage = Some((n("cpu"), n("gpu")));
                self.dirty.usage = true;
            }
            "bar" => {
                let docked = v.get("docked").and_then(Value::as_bool).unwrap_or(false);
                let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                self.docked = if docked { Some((f("center"), f("height"))) } else { None };
                self.dirty.chrome = true;
            }
            "bar-open" => {
                if let Some(id) = v.as_str() {
                    let id = id.to_string();
                    self.feature(&id);
                    if self.view != View::Home {
                        self.show(View::Home, false);
                    }
                }
            }
            "closing" => {
                // the game is up: what still waits to be saved goes now, then the process ends
                if self.size_save_at.take().is_some() {
                    let st = self.st.clone();
                    let cs = self.cover_size;
                    let mut s = st.settings.lock().unwrap();
                    s.cover_size = cs;
                    let _ = s.save();
                }
                let h = self.handle.clone();
                std::thread::spawn(move || crate::commands::close_app(h.clone(), h.state()));
            }
            "launch-timeout" => {
                let id = v.get("id").and_then(Value::as_str).unwrap_or("");
                let secs = v.get("secs").and_then(Value::as_u64).unwrap_or(0);
                let name = self.game(id).map(|g| g.name.clone()).unwrap_or_default();
                let time = if secs >= 60 && secs % 60 == 0 { format!("{} min", secs / 60) } else { format!("{secs} s") };
                self.toast(&tv("launch.timeout", &[("name", &name), ("time", &time)]), true, 20000);
                if let Some(t) = self.test.as_mut() {
                    t.timed_out();
                }
            }
            _ => {}
        }
    }

    pub fn image_arrived(&mut self, key: Key, px: Option<crate::gfx::Pix>) {
        self.images.arrived(key.clone(), px);
        self.picture_ready(&key);
        self.images.release_once();
    }

    /// A picture arrived: the screens that wait for it paint it.
    fn picture_ready(&mut self, key: &Key) {
        self.home_picture(key);
        self.chrome_picture(key);
        match self.view {
            View::Game => self.game_picture(key),
            View::Library => self.library_picture(key),
            _ => {}
        }
        if self.sheet.is_some() {
            self.sheet_picture(key);
        }
        if self.menu.is_some() {
            self.dirty.menu = true;
        }
    }

    // ------------------------------------------------------------ timers

    pub fn timer(&mut self, id: usize) {
        match id {
            crate::win::TIMER_CARET => {
                if self.focus.is_some() {
                    self.caret_on = !self.caret_on;
                    self.dirty.page = true;
                    self.dirty.sheet = true;
                }
            }
            crate::win::TIMER_TOAST => {
                let now = Instant::now();
                let before = self.toasts.len();
                self.toasts.retain(|t| t.until > now);
                if self.toasts.len() != before {
                    self.dirty.toasts = true;
                }
                if let Some(at) = self.size_save_at {
                    if now >= at {
                        self.size_save_at = None;
                        let cs = self.cover_size;
                        self.save_settings(serde_json::json!({ "coverSize": cs }));
                    }
                }
                if let Some(at) = self.search_at {
                    if now >= at {
                        self.search_at = None;
                        self.query = self.fields.get(&Fid::Search).map(|f| f.text.clone()).unwrap_or_default();
                        self.scroll = Scroll::default();
                        self.render_library();
                    }
                }
                if self.toasts.is_empty() && self.size_save_at.is_none() && self.search_at.is_none() {
                    crate::win::kill_timer(crate::win::TIMER_TOAST);
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ size and painting

    pub fn resize(&mut self, wpx: i32, hpx: i32, scale: f32) {
        let scale_changed = (scale - self.g.scale()).abs() > 0.001;
        self.g.scale.set(scale);
        if scale_changed {
            self.g.forget_caches();
            self.images.forget();
        }
        let _ = self.root.SetScale(Vector3::new(scale, scale, 1.0));
        let (w, h) = (wpx as f32 / scale, hpx as f32 / scale);
        let changed = (w - self.w).abs() > 0.1 || (h - self.h).abs() > 0.1 || scale_changed;
        self.w = w;
        self.h = h;
        let _ = self.bg.vis.SetSize(Vector2::new(w, h));
        let _ = self.bg.vis.SetBrush(&self.g.color_brush(pal::FUNDO));
        if changed {
            self.dirty = Dirty { chrome: true, page: true, sheet: true, menu: true, toasts: true, usage: true };
            self.render_view(false);
        }
    }

    /// The window moved to another monitor or a screen changed (HDR on or off): when the way Windows blends the
    /// see-through layers changed, everything is painted again.
    pub fn screen_changed(&mut self, force: bool) {
        use win::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
        let mon = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        if !force && mon.0 as isize == self.monitor {
            return;
        }
        self.monitor = mon.0 as isize;
        if crate::gfx::set_linear_blend(crate::gfx::monitor_hdr(mon)) && self.w > 0.0 {
            self.dirty = Dirty { chrome: true, page: true, sheet: true, menu: true, toasts: true, usage: true };
            self.render_view(false);
        }
    }

    /// Repaints what changed since the last time.
    pub fn render(&mut self) {
        let d = std::mem::take(&mut self.dirty);
        if d.page {
            match self.view {
                View::Home => self.paint_home_feature(),
                View::Game => self.paint_game(),
                View::Library => self.paint_library(),
                View::Settings => self.paint_settings(),
            }
        }
        if d.chrome {
            self.paint_chrome();
        }
        if d.sheet && self.sheet.is_some() {
            self.paint_sheet();
        }
        if d.menu && self.menu.is_some() {
            self.paint_menu();
        }
        if d.toasts {
            self.paint_toasts();
        }
        if d.usage || d.chrome {
            self.paint_usage();
        }
        self.frames += 1;
    }

    /// The first screen is ready: the window shows (the page's "ready").
    pub fn ready_now(&mut self) {
        if self.ready {
            return;
        }
        self.ready = true;
        crate::startup::mark("ready");
        if let Some(out) = self.st.opts.startup.clone() {
            let marks: Vec<serde_json::Value> = crate::startup::marks().iter().map(|(n, ms)| serde_json::json!({ "step": n, "ms": (ms * 10.0).round() / 10.0 })).collect();
            let _ = std::fs::write(out, serde_json::to_string_pretty(&marks).unwrap_or_default());
            std::process::exit(0);
        }
        if self.settings.maximized && !self.st.opts.hidden() {
            unsafe {
                let _ = win::Win32::UI::WindowsAndMessaging::ShowWindow(self.hwnd, win::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED);
            }
        }
        let ms = crate::commands::ready(self.handle.clone(), self.handle.state());
        if let Some(t) = self.test.as_mut() {
            t.ready_ms = ms;
        }
        crate::win::animate(true);
    }
}

pub fn recent(games: &[GameView]) -> Vec<&GameView> {
    let mut v: Vec<&GameView> = games.iter().filter(|g| g.last_played.is_some_and(|t| t > 0) && !g.hidden).collect();
    v.sort_by(|a, b| b.last_played.unwrap_or(0).cmp(&a.last_played.unwrap_or(0)));
    v
}

/// The game the Home shows when none was picked in this run: the one chosen in the settings, else the last played,
/// else the first by name.
pub fn featured_of<'a>(games: &'a [GameView], chosen: &str) -> Option<&'a GameView> {
    if let Some(g) = Some(chosen).filter(|s| !s.is_empty()).and_then(|id| games.iter().find(|g| g.id == id)) {
        return Some(g);
    }
    if let Some(g) = recent(games).first() {
        return Some(g);
    }
    games.iter().filter(|g| !g.hidden).min_by(|a, b| cmp_name(&a.sort_name, &b.sort_name))
}

/// Names compare like the page's localeCompare: the language's own order ("Ação" before "Acesso" in Portuguese),
/// through Windows' linguistic comparison.
pub fn cmp_name(a: &str, b: &str) -> std::cmp::Ordering {
    use win::Win32::Globalization::{CompareStringEx, CSTR_GREATER_THAN, CSTR_LESS_THAN};
    let wa: Vec<u16> = a.encode_utf16().collect();
    let wb: Vec<u16> = b.encode_utf16().collect();
    let loc = if crate::i18n::is_pt() { windows_core::w!("pt-BR") } else { windows_core::w!("en-US") };
    let r = unsafe { CompareStringEx(loc, win::Win32::Globalization::COMPARE_STRING_FLAGS(0), &wa, &wb, None, None, None) };
    match r {
        CSTR_LESS_THAN => std::cmp::Ordering::Less,
        CSTR_GREATER_THAN => std::cmp::Ordering::Greater,
        _ if r.0 == 0 => a.to_lowercase().cmp(&b.to_lowercase()),
        _ => std::cmp::Ordering::Equal,
    }
}

/// The game's colour or the page's grey (#5b6270).
pub fn game_color(g: &GameView) -> C {
    g.color.as_deref().and_then(C::from_hex_str).unwrap_or(C::hex(0x5b6270))
}

pub fn source_label(g: &GameView) -> String {
    let s = t(&format!("src.{}", g.source));
    match &g.platform {
        Some(p) => format!("{s} · {p}"),
        None => s,
    }
}

pub fn beat_text(g: &GameView) -> String {
    g.beat.as_ref().filter(|b| b.main > 0).map(|b| fmt::played(b.main as i64)).unwrap_or_default()
}
