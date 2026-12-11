//! How long the window takes to open, counted from the moment Windows created the process (so the loading of the exe
//! counts too). `--startup <file>` opens the hidden window, writes the marks there when the first screen is drawn and
//! exits.

use std::sync::Mutex;

static MARKS: Mutex<Vec<(&'static str, f64)>> = Mutex::new(Vec::new());

/// Milliseconds since the process was created.
pub fn since_start() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.is_err() {
        return 0.0;
    }
    let created = ((c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64) as f64 / 10_000.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let now = (now.as_secs_f64() + 11_644_473_600.0) * 1000.0;
    now - created
}

pub fn mark(name: &'static str) {
    if let Ok(mut m) = MARKS.lock() {
        m.push((name, since_start()));
    }
}

pub fn marks() -> Vec<(&'static str, f64)> {
    MARKS.lock().map(|m| m.clone()).unwrap_or_default()
}
