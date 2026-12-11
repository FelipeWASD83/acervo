//! Windows bits: one window at a time, the tray watcher (started here when it is not running, and at sign-in through
//! the Run key when the setting is on) and the integrated GPU used for the hidden test photos.

use acervo_core::paths;
use std::path::{Path, PathBuf};

/// Per-session names; a test run with its own data folder gets its own (paths::instance_suffix).
fn app_mutex() -> String {
    format!("Local\\AcervoApp{}", paths::instance_suffix())
}
fn tray_mutex() -> String {
    format!("Local\\AcervoTray{}", paths::instance_suffix())
}
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Folder of acervo.exe (where acervo-tray.exe also lives).
pub fn install_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

/// The person's Downloads folder.
#[cfg(windows)]
pub fn downloads_dir() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}
#[cfg(not(windows))]
pub fn downloads_dir() -> Option<PathBuf> {
    None
}

/// Opens Explorer with the file selected (not in tests).
pub fn show_in_explorer(file: &Path) {
    if is_dev_or_test() {
        return;
    }
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", file.display())).spawn();
}

/// A build running from the source tree (target\debug or target\release) never registers itself to start with
/// Windows, and neither does a run with its own data folder (tests).
fn is_dev_or_test() -> bool {
    let in_target = install_dir().is_some_and(|d| d.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")));
    in_target || std::env::var_os("ACERVO_HOME").is_some()
}

#[cfg(windows)]
fn mutex_exists(name: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    let n = wide(name);
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(n.as_ptr())) } {
        Ok(h) => {
            unsafe {
                let _ = CloseHandle(h);
            }
            true
        }
        Err(_) => false,
    }
}

/// Kept alive for the whole run so a second Acervo finds it.
pub struct InstanceGuard(#[allow(dead_code)] Option<isize>);

#[cfg(windows)]
pub fn hold_instance_mutex() -> InstanceGuard {
    use windows::core::PCWSTR;
    use windows::Win32::System::Threading::CreateMutexW;
    let n = wide(&app_mutex());
    InstanceGuard(unsafe { CreateMutexW(None, false, PCWSTR(n.as_ptr())) }.ok().map(|h| h.0 as isize))
}

/// When another Acervo window is open, brings it to the front and returns true (this process then exits).
#[cfg(windows)]
pub fn focus_running_instance() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    if !mutex_exists(&app_mutex()) {
        return false;
    }
    let title = wide("Acervo");
    let mut after = None;
    loop {
        let Ok(h) = (unsafe { FindWindowExW(None, after, PCWSTR::null(), PCWSTR(title.as_ptr())) }) else { break };
        if h.0.is_null() {
            break;
        }
        let mut class = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut class) } as usize;
        if !String::from_utf16_lossy(&class[..n]).starts_with("AcervoTrayWindow") {
            unsafe {
                let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(h);
            }
            return true;
        }
        after = Some(h);
    }
    true
}

/// The tray watcher of this data folder is running.
pub fn tray_running() -> bool {
    mutex_exists(&tray_mutex())
}

/// Starts the tray watcher next to this exe when it is not running.
pub fn ensure_tray() {
    if std::env::var_os("ACERVO_NO_TRAY").is_some() || tray_running() {
        return;
    }
    let Some(exe) = install_dir().map(|d| d.join("acervo-tray.exe")).filter(|p| p.is_file()) else { return };
    let mut cmd = std::process::Command::new(&exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    if let Err(e) = cmd.spawn() {
        paths::log_line("app", &format!("tray watcher did not start: {e}"));
    }
}

/// Turns "start with Windows" on or off: the Run key starts the tray watcher at sign-in, quietly.
pub fn set_autostart(on: bool) {
    if let Some(dir) = install_dir() {
        set_autostart_at(&dir, on);
    }
}

/// The Run key entry pointing at <dir>\acervo-tray.exe (or removed).
#[cfg(windows)]
pub fn set_autostart_at(dir: &Path, on: bool) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
    if is_dev_or_test() {
        return;
    }
    let tray = dir.join("acervo-tray.exe");
    if !tray.is_file() {
        return;
    }
    let sub = wide(RUN_KEY);
    let name = wide("Acervo");
    let mut key = HKEY::default();
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None).is_err() {
            return;
        }
        if on {
            let value = wide(&format!("\"{}\"", tray.display()));
            let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2);
            let _ = RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(key, PCWSTR(name.as_ptr()));
        }
        let _ = RegCloseKey(key);
    }
}

/// LUID of the integrated GPU (Intel or AMD integrated), as "<high>,<low>" for WebView2's --use-adapter-luid.
#[cfg(windows)]
pub fn integrated_gpu_luid() -> Option<String> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut i = 0;
    while let Ok(a) = unsafe { factory.EnumAdapters1(i) } {
        i += 1;
        let Ok(d) = (unsafe { a.GetDesc1() }) else { continue };
        if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_string();
        // integrated parts share system memory and have little or no memory of their own
        let integrated = d.VendorId == 0x8086 || (d.DedicatedVideoMemory < 512 * 1024 * 1024 && d.VendorId != 0x10DE);
        if integrated {
            paths::log_line("app", &format!("test photos on {name}"));
            return Some(format!("{},{}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart));
        }
    }
    None
}

/// Leftmost x of all monitors together, in pixels.
#[cfg(windows)]
pub fn virtual_screen_left() -> i32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_XVIRTUALSCREEN};
    unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) }
}
#[cfg(not(windows))]
pub fn virtual_screen_left() -> i32 {
    0
}

#[cfg(not(windows))]
pub fn integrated_gpu_luid() -> Option<String> {
    None
}
#[cfg(not(windows))]
pub fn set_autostart_at(_dir: &Path, _on: bool) {}
#[cfg(not(windows))]
pub fn focus_running_instance() -> bool {
    false
}
#[cfg(not(windows))]
pub fn hold_instance_mutex() -> InstanceGuard {
    InstanceGuard(None)
}
#[cfg(not(windows))]
fn mutex_exists(_name: &str) -> bool {
    false
}
