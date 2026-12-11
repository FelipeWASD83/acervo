//! Frame rate of the games being played. Windows publishes an event each time a program hands a frame over (its
//! "Present"): the DXGI one for Direct3D 10 to 12 and the graphics kernel's for everything (Vulkan, OpenGL,
//! Direct3D 9). The watcher listens to those events through a real-time trace session, the same way PresentMon and
//! FrameView do: nothing goes into the game's process and nothing runs in the kernel. The session only exists while a
//! game is open, and only the games' process ids are counted.
//!
//! The same frame can show up in more than one of those events, so each kind is counted apart and the one that
//! counted the most frames for a process is what that process got.
//!
//! Windows lets a program start a trace session only when it runs as administrator or its user is in the
//! "Performance Log Users" group; without that the session is refused once and the watcher counts hours as before.

use acervo_core::fps::{FpsSummary, Frames};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use windows::Win32::System::Diagnostics::Etw::*;

const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const DXGKRNL: GUID = GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d);
/// DXGI "Events" keyword; the graphics kernel's "Present" keyword.
const DXGI_EVENTS: u64 = 0x2;
const DXGKRNL_PRESENT: u64 = 0x800_0000;
const LEVEL_VERBOSE: u8 = 5;

/// The event kinds that each mark one frame handed over.
const KINDS: usize = 7;
fn kind(provider: &GUID, id: u16) -> Option<usize> {
    if *provider == DXGI {
        return (id == 42).then_some(0); // Present start
    }
    if *provider == DXGKRNL {
        return match id {
            184 => Some(1), // Present
            168 => Some(2), // Flip
            252 => Some(3), // FlipMultiPlaneOverlay
            166 => Some(4), // Blit
            215 => Some(5), // PresentHistoryDetailed start
            171 => Some(6), // PresentHistory start
            _ => None,
        };
    }
    None
}

#[derive(Default)]
struct Kind {
    /// last event, in 100 ns ticks
    last: i64,
    frames: Frames,
}

#[derive(Default)]
struct Proc {
    kinds: [Kind; KINDS],
}

impl Proc {
    fn add(&mut self, k: usize, ts: i64) {
        let kd = &mut self.kinds[k];
        if kd.last != 0 && ts > kd.last {
            kd.frames.add((ts - kd.last) as f64 / 10_000.0);
        }
        kd.last = ts;
    }

    fn best(&self) -> &Frames {
        self.kinds.iter().map(|k| &k.frames).max_by_key(|f| f.frames()).unwrap()
    }
}

static PROCS: Mutex<Option<HashMap<u32, Proc>>> = Mutex::new(None);
/// Session handle while one runs (0 = none).
static SESSION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u8)]
pub enum Status {
    Idle = 0,
    Running = 1,
    /// Windows refused the session: the user needs the Performance Log Users group (or the watcher as admin).
    Denied = 2,
    Failed = 3,
}
static STATUS: AtomicU8 = AtomicU8::new(Status::Idle as u8);

pub fn status() -> Status {
    match STATUS.load(Ordering::Relaxed) {
        1 => Status::Running,
        2 => Status::Denied,
        3 => Status::Failed,
        _ => Status::Idle,
    }
}

fn session_name() -> Vec<u16> {
    format!("Acervo FPS{}\0", acervo_core::paths::instance_suffix()).encode_utf16().collect()
}

/// Starts counting a game's process (and the trace session, if this is the first one).
pub fn watch(pid: u32, log: fn(&str)) {
    {
        let mut g = PROCS.lock().unwrap();
        g.get_or_insert_with(HashMap::new).entry(pid).or_default();
    }
    if SESSION.load(Ordering::SeqCst) == 0 && matches!(status(), Status::Idle | Status::Failed) {
        start(log);
    }
}

/// What the best-counted of these processes got so far.
pub fn summary(pids: &[u32]) -> Option<FpsSummary> {
    let g = PROCS.lock().unwrap();
    let m = g.as_ref()?;
    pids.iter().filter_map(|p| m.get(p)).map(Proc::best).max_by_key(|f| f.frames())?.summary()
}

/// Stops counting these processes; the session ends with the last one.
pub fn forget(pids: &[u32]) {
    let empty = {
        let mut g = PROCS.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        for p in pids {
            m.remove(p);
        }
        m.is_empty()
    };
    if empty {
        stop();
    }
}

fn props_buffer() -> Vec<u64> {
    let name = session_name();
    let size = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2 + 16;
    let mut buf = vec![0u64; size.div_ceil(8)];
    let p = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = (buf.len() * 8) as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1; // QueryPerformanceCounter clock
        (*p).BufferSize = 64;
        (*p).MinimumBuffers = 4;
        (*p).MaximumBuffers = 16;
        (*p).FlushTimer = 1;
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    }
    buf
}

fn stop_by_name() {
    let name = session_name();
    let mut buf = props_buffer();
    unsafe {
        let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut _, EVENT_TRACE_CONTROL_STOP);
    }
}

fn start(log: fn(&str)) {
    let name = session_name();
    let mut buf = props_buffer();
    let mut handle = CONTROLTRACE_HANDLE::default();
    let mut err = unsafe { StartTraceW(&mut handle, PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut _) };
    if err == ERROR_ALREADY_EXISTS {
        // left over by a watcher that did not get to close it
        stop_by_name();
        buf = props_buffer();
        err = unsafe { StartTraceW(&mut handle, PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut _) };
    }
    if err != ERROR_SUCCESS {
        let st = if err == ERROR_ACCESS_DENIED { Status::Denied } else { Status::Failed };
        STATUS.store(st as u8, Ordering::Relaxed);
        log(&format!("fps: trace session refused ({}), frame rate not measured", err.0));
        return;
    }
    for (guid, kw) in [(DXGI, DXGI_EVENTS), (DXGKRNL, DXGKRNL_PRESENT)] {
        let e = unsafe { EnableTraceEx2(handle, &guid, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, LEVEL_VERBOSE, kw, 0, 0, None) };
        if e != ERROR_SUCCESS {
            log(&format!("fps: provider {guid:?} not enabled ({})", e.0));
        }
    }
    SESSION.store(handle.Value, Ordering::SeqCst);
    STATUS.store(Status::Running as u8, Ordering::Relaxed);
    log("fps: trace session started");
    std::thread::spawn(move || consume(name, log));
}

fn consume(name: Vec<u16>, log: fn(&str)) {
    let mut name = name;
    let mut lf = EVENT_TRACE_LOGFILEW { LoggerName: windows::core::PWSTR(name.as_mut_ptr()), ..Default::default() };
    lf.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    lf.Anonymous2.EventRecordCallback = Some(on_event);
    run(&mut lf, log);
}

/// Opens a trace (the live session, or a file in the tests) and feeds every event to the counters until it ends.
fn run(lf: &mut EVENT_TRACE_LOGFILEW, log: fn(&str)) {
    let h = unsafe { OpenTraceW(lf) };
    if h.Value == u64::MAX {
        log("fps: could not open the trace");
        return;
    }
    let e = unsafe { ProcessTrace(&[h], None, None) };
    if e != ERROR_SUCCESS {
        log(&format!("fps: trace ended ({})", e.0));
    }
    unsafe {
        let _ = CloseTrace(h);
    }
}

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let h = unsafe { &(*rec).EventHeader };
    let Some(k) = kind(&h.ProviderId, h.EventDescriptor.Id) else { return };
    let mut g = PROCS.lock().unwrap();
    if let Some(p) = g.as_mut().and_then(|m| m.get_mut(&h.ProcessId)) {
        p.add(k, h.TimeStamp);
    }
}

fn stop() {
    let h = SESSION.swap(0, Ordering::SeqCst);
    if h == 0 {
        return;
    }
    let name = session_name();
    let mut buf = props_buffer();
    unsafe {
        let _ = ControlTraceW(CONTROLTRACE_HANDLE { Value: h }, PCWSTR(name.as_ptr()), buf.as_mut_ptr() as *mut _, EVENT_TRACE_CONTROL_STOP);
    }
    if status() == Status::Running {
        STATUS.store(Status::Idle as u8, Ordering::Relaxed);
    }
}

/// A session left by a watcher that was killed (no one reads it any more) goes away when the next one starts.
pub fn cleanup() {
    stop_by_name();
}

/// Shutting down: the session goes with the watcher.
pub fn shutdown() {
    stop();
}

/// Test only: counts one process's frames from a trace file (written by the fake game) through the same code the
/// live session uses, and prints what it got.
pub fn from_file(path: &str, pid: u32) -> Option<FpsSummary> {
    PROCS.lock().unwrap().get_or_insert_with(HashMap::new).insert(pid, Proc::default());
    let mut file: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    let mut lf = EVENT_TRACE_LOGFILEW { LogFileName: windows::core::PWSTR(file.as_mut_ptr()), ..Default::default() };
    lf.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD;
    lf.Anonymous2.EventRecordCallback = Some(on_event);
    run(&mut lf, |m| eprintln!("{m}"));
    summary(&[pid])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_with_most_frames_wins() {
        let mut p = Proc::default();
        let tick = |ms: f64| (ms * 10_000.0) as i64;
        for i in 1..=1201 {
            p.add(0, tick(i as f64 * 1000.0 / 120.0));
        }
        // the kernel saw every other frame only
        for i in 1..=601 {
            p.add(1, tick(i as f64 * 1000.0 / 60.0));
        }
        let s = p.best().summary().unwrap();
        assert_eq!(s.frames, 1200);
        assert!((s.avg - 120.0).abs() < 0.1, "{s:?}");
        assert_eq!(kind(&DXGI, 42), Some(0));
        assert_eq!(kind(&DXGI, 43), None);
        assert_eq!(kind(&DXGKRNL, 215), Some(5));
        assert_eq!(kind(&GUID::zeroed(), 42), None);
    }
}
