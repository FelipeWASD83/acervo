//! The window: a Win32 window without the system frame (the top bar drags it, the edges resize it), the message
//! loop, timers, a vsync clock for smooth scrolling, and the queue that brings work back from other threads.

use crate::app::App;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use win::Win32::Foundation::*;
use win::Win32::Graphics::Dwm::*;
use win::Win32::Graphics::Gdi::*;
use win::Win32::System::LibraryLoader::GetModuleHandleW;
use win::Win32::UI::HiDpi::*;
use win::Win32::UI::Input::KeyboardAndMouse::*;
use win::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

const WM_MOUSELEAVE: u32 = 0x02A3;

pub const WM_APP_CALL: u32 = WM_APP + 1;
pub const WM_APP_TICK: u32 = WM_APP + 2;
pub const WM_APP_EFFECT: u32 = WM_APP + 3;
pub const TIMER_CARET: usize = 1;
pub const TIMER_TOAST: usize = 2;

pub const CLASS: windows_core::PCWSTR = w!("AcervoNative");

static HWND_V: AtomicIsize = AtomicIsize::new(0);
static ANIMATING: AtomicBool = AtomicBool::new(false);
static TICK_PENDING: AtomicBool = AtomicBool::new(false);
type Call = Box<dyn FnOnce(&mut App) + Send>;
static CALLS: Mutex<VecDeque<Call>> = Mutex::new(VecDeque::new());
static EFFECTS: Mutex<VecDeque<Effect>> = Mutex::new(VecDeque::new());

thread_local! {
    pub static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub enum Effect {
    Minimize,
    ToggleMax,
    Close,
    Exit(i32),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Cursor {
    Arrow,
    Hand,
    Text,
}

pub fn hwnd() -> HWND {
    HWND(HWND_V.load(Ordering::SeqCst) as *mut _)
}

/// Hands work to the window thread (from any thread).
pub fn post(f: Call) {
    CALLS.lock().unwrap().push_back(f);
    unsafe {
        let _ = PostMessageW(Some(hwnd()), WM_APP_CALL, WPARAM(0), LPARAM(0));
    }
}

/// Things that make the window send messages to itself run after the current handler is done.
pub fn effect(e: Effect) {
    EFFECTS.lock().unwrap().push_back(e);
    unsafe {
        let _ = PostMessageW(Some(hwnd()), WM_APP_EFFECT, WPARAM(0), LPARAM(0));
    }
}

pub fn set_timer(id: usize, ms: u32) {
    unsafe {
        SetTimer(Some(hwnd()), id, ms, None);
    }
}

pub fn kill_timer(id: usize) {
    unsafe {
        let _ = KillTimer(Some(hwnd()), id);
    }
}

/// Turns the vsync clock on (it stops by itself when nothing moves).
pub fn animate(on: bool) {
    if on && !ANIMATING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            while ANIMATING.load(Ordering::SeqCst) {
                unsafe {
                    if DwmFlush().is_err() {
                        std::thread::sleep(std::time::Duration::from_millis(8));
                    }
                    // one tick waiting at most: ticks piling up behind a slow frame would run back to back and jump
                    if !TICK_PENDING.swap(true, Ordering::SeqCst) {
                        let _ = PostMessageW(Some(hwnd()), WM_APP_TICK, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
    } else if !on {
        ANIMATING.store(false, Ordering::SeqCst);
    }
}

fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| {
        let mut b = a.try_borrow_mut().ok()?;
        let app = b.as_mut()?;
        let r = f(app);
        app.render();
        drop(b);
        // calls that arrived while this one was busy (a nested message loop) run now
        if !CALLS.lock().unwrap().is_empty() {
            unsafe {
                let _ = PostMessageW(Some(hwnd()), WM_APP_CALL, WPARAM(0), LPARAM(0));
            }
        }
        Some(r)
    })
}

fn scale_of(h: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(h) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn pos(h: HWND, l: LPARAM) -> (f32, f32) {
    let s = scale_of(h);
    let x = (l.0 & 0xffff) as i16 as f32;
    let y = ((l.0 >> 16) & 0xffff) as i16 as f32;
    (x / s, y / s)
}

fn run_calls() {
    loop {
        let Some(f) = CALLS.lock().unwrap().pop_front() else { break };
        let mut f = Some(f);
        let done = with_app(|a| (f.take().unwrap())(a));
        if done.is_none() {
            // the app is busy (a nested message loop): it posts again when it is done. Posting here would make
            // the nested loop spin on this message forever.
            if let Some(f) = f {
                CALLS.lock().unwrap().push_front(f);
            }
            break;
        }
    }
}

fn run_effects(h: HWND) {
    loop {
        let Some(e) = EFFECTS.lock().unwrap().pop_front() else { break };
        unsafe {
            match e {
                Effect::Minimize => {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                Effect::ToggleMax => {
                    let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
                Effect::Close => {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                Effect::Exit(code) => {
                    crate::EXIT_CODE.store(code, Ordering::SeqCst);
                    let _ = DestroyWindow(h);
                }
            }
        }
    }
}

fn set_cursor(c: Cursor) {
    unsafe {
        let id = match c {
            Cursor::Arrow => IDC_ARROW,
            Cursor::Hand => IDC_HAND,
            Cursor::Text => IDC_IBEAM,
        };
        if let Ok(cur) = LoadCursorW(None, id) {
            SetCursor(Some(cur));
        }
    }
}

pub extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCCALCSIZE if wp.0 != 0 => {
                // the client area is the whole window; maximized, it stops at the screen's work area
                if IsZoomed(h).as_bool() {
                    let p = lp.0 as *mut NCCALCSIZE_PARAMS;
                    let dpi = GetDpiForWindow(h);
                    let fx = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let fy = GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let r = &mut (*p).rgrc[0];
                    r.left += fx;
                    r.right -= fx;
                    r.top += fy;
                    r.bottom -= fy;
                }
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let x = (lp.0 & 0xffff) as i16 as i32;
                let y = ((lp.0 >> 16) & 0xffff) as i16 as i32;
                let mut wr = RECT::default();
                let _ = GetWindowRect(h, &mut wr);
                let s = scale_of(h);
                let edge = (6.0 * s) as i32;
                if !IsZoomed(h).as_bool() {
                    let (l, r, t, b) = (x < wr.left + edge, x >= wr.right - edge, y < wr.top + edge, y >= wr.bottom - edge);
                    let code = match (l, r, t, b) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => HTCLIENT,
                    };
                    if code != HTCLIENT {
                        return LRESULT(code as isize);
                    }
                }
                let mut pt = POINT { x, y };
                let _ = ScreenToClient(h, &mut pt);
                let (cx, cy) = (pt.x as f32 / s, pt.y as f32 / s);
                let cap = APP.with(|a| a.try_borrow().ok().and_then(|b| b.as_ref().map(|a| a.is_caption(cx, cy)))).unwrap_or(false);
                LRESULT(if cap { HTCAPTION as isize } else { HTCLIENT as isize })
            }
            WM_GETMINMAXINFO => {
                let mi = lp.0 as *mut MINMAXINFO;
                let s = scale_of(h);
                (*mi).ptMinTrackSize = POINT { x: (1000.0 * s) as i32, y: (640.0 * s) as i32 };
                LRESULT(0)
            }
            WM_SIZE => {
                let (wpx, hpx) = ((lp.0 & 0xffff) as i32, ((lp.0 >> 16) & 0xffff) as i32);
                if wpx > 0 && hpx > 0 {
                    let s = scale_of(h);
                    if with_app(|a| a.resize(wpx, hpx, s)).is_none() {
                        // busy: the size is read again from the window right after
                        let _ = PostMessageW(Some(h), WM_APP_EFFECT, WPARAM(0), LPARAM(1));
                    }
                }
                with_app(|a| a.window_changed());
                crate::usage::VISIBLE.store(!IsIconic(h).as_bool() && IsWindowVisible(h).as_bool(), Ordering::Relaxed);
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                with_app(|a| a.screen_changed(true));
                DefWindowProcW(h, m, wp, lp)
            }
            WM_MOVE | WM_SHOWWINDOW | WM_ACTIVATE => {
                with_app(|a| {
                    a.window_changed();
                    a.screen_changed(false);
                });
                if m == WM_ACTIVATE && (wp.0 & 0xffff) == 0 {
                    with_app(|a| a.close_menu());
                }
                DefWindowProcW(h, m, wp, lp)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = pos(h, lp);
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                if let Some(c) = with_app(|a| {
                    a.mouse_move(x, y);
                    a.cursor()
                }) {
                    set_cursor(c);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with_app(|a| a.mouse_leave());
                LRESULT(0)
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                if let Some(c) = APP.with(|a| a.try_borrow().ok().and_then(|b| b.as_ref().map(|a| a.cursor()))) {
                    set_cursor(c);
                    return LRESULT(1);
                }
                DefWindowProcW(h, m, wp, lp)
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                let (x, y) = pos(h, lp);
                SetCapture(h);
                with_app(|a| a.mouse_down(x, y, m == WM_RBUTTONDOWN));
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = pos(h, lp);
                with_app(|a| a.double_click(x, y));
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let (x, y) = pos(h, lp);
                let _ = ReleaseCapture();
                if m == WM_LBUTTONUP {
                    with_app(|a| a.mouse_up(x, y));
                }
                run_effects(h);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xffff) as i16 as f32;
                with_app(|a| a.wheel(d));
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let used = with_app(|a| a.key_down(wp.0 as u32, ctrl, shift)).unwrap_or(false);
                run_effects(h);
                if used { LRESULT(0) } else { DefWindowProcW(h, m, wp, lp) }
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wp.0 as u32) {
                    if !c.is_control() {
                        with_app(|a| a.char_in(c));
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                with_app(|a| a.timer(wp.0));
                run_effects(h);
                LRESULT(0)
            }
            WM_APP_CALL => {
                run_calls();
                run_effects(h);
                LRESULT(0)
            }
            WM_APP_TICK => {
                TICK_PENDING.store(false, Ordering::SeqCst);
                let more = with_app(|a| a.tick()).unwrap_or(true);
                if !more {
                    animate(false);
                }
                run_effects(h);
                LRESULT(0)
            }
            WM_APP_EFFECT => {
                if lp.0 == 1 {
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let s = scale_of(h);
                    with_app(|a| a.resize(r.right, r.bottom, s));
                }
                run_effects(h);
                LRESULT(0)
            }
            WM_CLOSE => {
                with_app(|a| a.closing_window());
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                animate(false);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// Creates the window (hidden): `x`, `y`, `w`, `h` in physical pixels.
pub fn create(x: i32, y: i32, w: i32, h: i32, test: bool) -> windows_core::Result<HWND> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(inst.into()), windows_core::PCWSTR(1 as *const u16)).ok();
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: CLASS,
            hIcon: icon.unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        });
        let ex = WS_EX_NOREDIRECTIONBITMAP | if test { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WINDOW_EX_STYLE(0) };
        let hwnd = CreateWindowExW(ex, CLASS, w!("Acervo"), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(inst.into()), None)?;
        HWND_V.store(hwnd.0 as isize, Ordering::SeqCst);
        // the frame stays (for the snap layouts and the shadow); only its drawing is gone
        let margins = win::Win32::UI::Controls::MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        Ok(hwnd)
    }
}

pub fn pump_once() -> bool {
    unsafe {
        let mut msg = MSG::default();
        let mut n = 0;
        while n < 256 && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            n += 1;
            if msg.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

pub fn run() {
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

