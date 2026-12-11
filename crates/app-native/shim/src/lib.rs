//! Stand-in for the parts of Tauri that the modules shared with the WebView build use (art, island, watch, usage,
//! details, ratings, state). Those files are compiled as they are into acervo-native; this crate gives them an
//! `AppHandle` whose events go to the native window instead of a page, a type map for `state`, a background runtime
//! for `async_runtime::spawn`, and a `Window` read straight from the Win32 window.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub use http;
pub use acervo_tauri_shim_macros::command;

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Where the events go: the window drains this queue on its own thread after `wake` is called.
type Sink = Arc<dyn Fn(String, serde_json::Value) + Send + Sync>;

struct Inner {
    states: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
    sink: Mutex<Option<Sink>>,
    window: Mutex<Option<isize>>,
    exit: Mutex<Option<Arc<dyn Fn(i32) + Send + Sync>>>,
}

/// Cheap to clone; every clone sees the same managed values and the same event sink.
#[derive(Clone)]
pub struct AppHandle {
    inner: Arc<Inner>,
}

/// Collects the managed values before the handle exists (like Tauri's `Builder::manage`).
#[derive(Default)]
pub struct Builder {
    states: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Builder {
    pub fn manage<T: Send + Sync + 'static>(mut self, value: T) -> Self {
        self.states.insert(TypeId::of::<T>(), Box::new(value));
        self
    }

    pub fn build(self) -> AppHandle {
        AppHandle { inner: Arc::new(Inner { states: self.states, sink: Mutex::new(None), window: Mutex::new(None), exit: Mutex::new(None) }) }
    }
}

impl AppHandle {
    /// Events emitted before a sink is set are dropped (nothing is on screen yet to take them).
    pub fn set_sink(&self, sink: impl Fn(String, serde_json::Value) + Send + Sync + 'static) {
        *self.inner.sink.lock().unwrap() = Some(Arc::new(sink));
    }

    /// The native window, once it exists.
    pub fn set_window(&self, hwnd: isize) {
        *self.inner.window.lock().unwrap() = Some(hwnd);
    }

    pub fn hwnd(&self) -> Option<isize> {
        *self.inner.window.lock().unwrap()
    }

    /// What `exit` does (the window saves nothing more by then: the caller already did).
    pub fn set_exit(&self, f: impl Fn(i32) + Send + Sync + 'static) {
        *self.inner.exit.lock().unwrap() = Some(Arc::new(f));
    }

    pub fn exit(&self, code: i32) {
        let f = self.inner.exit.lock().unwrap().clone();
        match f {
            Some(f) => f(code),
            None => std::process::exit(code),
        }
    }

    /// The window, under the name the shared code asks for ("main").
    pub fn get_webview_window(&self, _label: &str) -> Option<WebviewWindow> {
        self.hwnd().map(|h| WebviewWindow(Window(h)))
    }
}

/// The main window as the shared code reaches it (`w.as_ref().window()`).
#[derive(Clone, Copy, Debug)]
pub struct WebviewWindow(Window);

impl AsRef<WebviewWindow> for WebviewWindow {
    fn as_ref(&self) -> &WebviewWindow {
        self
    }
}

impl WebviewWindow {
    pub fn window(&self) -> Window {
        self.0
    }

    /// Shows without taking the focus (a hidden test window must never steal it); `set_focus` takes it.
    pub fn show(&self) -> Result<()> {
        unsafe { ShowWindow(self.0 .0, 8) };
        Ok(())
    }

    pub fn set_focus(&self) -> Result<()> {
        unsafe { SetForegroundWindow(self.0 .0) };
        Ok(())
    }
}

/// A managed value borrowed from the handle.
pub struct State<'a, T: Send + Sync + 'static>(&'a T);

impl<'a, T: Send + Sync + 'static> State<'a, T> {
    pub fn inner(&self) -> &'a T {
        self.0
    }
}

impl<T: Send + Sync + 'static> std::ops::Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

pub trait Manager {
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T>;
}

impl Manager for AppHandle {
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        let v = self.inner.states.get(&TypeId::of::<T>()).unwrap_or_else(|| panic!("state not managed: {}", std::any::type_name::<T>()));
        State(v.downcast_ref::<T>().expect("managed type"))
    }
}

pub trait Emitter {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<()>;
}

impl Emitter for AppHandle {
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<()> {
        let sink = self.inner.sink.lock().unwrap().clone();
        if let Some(sink) = sink {
            let v = serde_json::to_value(payload).map_err(|e| Error(e.to_string()))?;
            sink(event.to_string(), v);
        }
        Ok(())
    }
}

pub mod async_runtime {
    use super::*;

    fn runtime() -> &'static tokio::runtime::Runtime {
        static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("acervo-rt").build().expect("tokio runtime"))
    }

    pub fn spawn<F>(f: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: std::future::Future + Send + 'static,
        F::Output: Send + 'static,
    {
        runtime().spawn(f)
    }
}

// ---------------------------------------------------------------- the window, read from Win32

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicalSize<T> {
    pub width: T,
    pub height: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LogicalSize<T> {
    pub width: T,
    pub height: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicalPosition<T> {
    pub x: T,
    pub y: T,
}

impl PhysicalSize<u32> {
    pub fn to_logical<T: From<f64>>(&self, scale: f64) -> LogicalSize<T> {
        LogicalSize { width: T::from(self.width as f64 / scale), height: T::from(self.height as f64 / scale) }
    }
}

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn IsZoomed(h: isize) -> i32;
    fn IsIconic(h: isize) -> i32;
    fn IsWindowVisible(h: isize) -> i32;
    fn GetClientRect(h: isize, r: *mut Rect) -> i32;
    fn ClientToScreen(h: isize, p: *mut Point) -> i32;
    fn GetDpiForWindow(h: isize) -> u32;
    fn ShowWindow(h: isize, cmd: i32) -> i32;
    fn SetForegroundWindow(h: isize) -> i32;
}

/// The native window, by its handle.
#[derive(Clone, Copy, Debug)]
pub struct Window(pub isize);

impl Window {
    pub fn is_maximized(&self) -> Result<bool> {
        Ok(unsafe { IsZoomed(self.0) } != 0)
    }

    pub fn is_minimized(&self) -> Result<bool> {
        Ok(unsafe { IsIconic(self.0) } != 0)
    }

    pub fn is_visible(&self) -> Result<bool> {
        Ok(unsafe { IsWindowVisible(self.0) } != 0)
    }

    pub fn inner_size(&self) -> Result<PhysicalSize<u32>> {
        let mut r = Rect::default();
        if unsafe { GetClientRect(self.0, &mut r) } == 0 {
            return Err(Error("GetClientRect".into()));
        }
        Ok(PhysicalSize { width: (r.right - r.left).max(0) as u32, height: (r.bottom - r.top).max(0) as u32 })
    }

    pub fn inner_position(&self) -> Result<PhysicalPosition<i32>> {
        let mut p = Point::default();
        if unsafe { ClientToScreen(self.0, &mut p) } == 0 {
            return Err(Error("ClientToScreen".into()));
        }
        Ok(PhysicalPosition { x: p.x, y: p.y })
    }

    pub fn scale_factor(&self) -> Result<f64> {
        let dpi = unsafe { GetDpiForWindow(self.0) };
        Ok(if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 })
    }
}
