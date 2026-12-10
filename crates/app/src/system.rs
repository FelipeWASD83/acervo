//! Windows bits: one window at a time, the tray watcher (started here when it is not running, and at sign-in through
//! the Run key when the setting is on) and the integrated GPU used for the hidden test photos.

use acervo_core::paths;
use std::path::{Path, PathBuf};

const APP_MUTEX: &str = "Local\\AcervoApp";
const TRAY_MUTEX: &str = "Local\\AcervoTray";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Folder of acervo.exe (where acervo-tray.exe also lives).
pub fn install_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.split('.');
    let v = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    it.next().is_none().then_some(v)
}

/// The folder that holds one subfolder per version (...\Programs\Acervo), when this exe runs from such a subfolder.
pub fn versions_root() -> Option<PathBuf> {
    let dir = install_dir()?;
    parse_version(&dir.file_name()?.to_string_lossy())?;
    dir.parent().map(Path::to_path_buf)
}

/// Version folders next to `mine` that are older than it.
pub fn older_version_dirs(root: &Path, mine: &str) -> Vec<PathBuf> {
    let Some(me) = parse_version(mine) else { return Vec::new() };
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter(|e| parse_version(&e.file_name().to_string_lossy()).is_some_and(|v| v < me))
        .map(|e| e.path())
        .collect()
}

/// After an update: older version folders go, on a later normal start (never right after the update). A folder that is
/// still in use just stays for the next time.
pub fn remove_old_versions() {
    if is_dev_or_test() {
        return;
    }
    let (Some(root), Some(dir)) = (versions_root(), install_dir()) else { return };
    let mine = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        for old in older_version_dirs(&root, &mine) {
            if std::fs::remove_dir_all(&old).is_ok() {
                acervo_core::paths::log_line("app", &format!("removed old version {}", old.display()));
            }
        }
    });
}

/// Points the Start Menu shortcut "Acervo" at this version when it opens an Acervo from another version folder.
#[cfg(windows)]
pub fn repoint_shortcut() {
    use windows::core::{Interface, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE};
    use windows::Win32::UI::Shell::{FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KNOWN_FOLDER_FLAG};
    if is_dev_or_test() {
        return;
    }
    let (Some(root), Some(dir)) = (versions_root(), install_dir()) else { return };
    let me = dir.join("acervo.exe");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Programs, KNOWN_FOLDER_FLAG(0), None) else { return };
        let programs = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        let lnk = PathBuf::from(programs).join("Acervo.lnk");
        if !lnk.is_file() {
            return;
        }
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return };
        let Ok(file) = link.cast::<IPersistFile>() else { return };
        let lnk_h = HSTRING::from(lnk.to_string_lossy().as_ref());
        if file.Load(&lnk_h, STGM_READWRITE).is_err() {
            return;
        }
        let mut buf = [0u16; 1024];
        if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
            return;
        }
        let cur = PathBuf::from(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]));
        let same_root = cur.parent().and_then(Path::parent).is_some_and(|r| acervo_core::util::norm_path(&r.to_string_lossy()) == acervo_core::util::norm_path(&root.to_string_lossy()));
        if !same_root || acervo_core::util::norm_path(&cur.to_string_lossy()) == acervo_core::util::norm_path(&me.to_string_lossy()) {
            return;
        }
        let exe = HSTRING::from(me.to_string_lossy().as_ref());
        let _ = link.SetPath(&exe);
        let _ = link.SetWorkingDirectory(&HSTRING::from(dir.to_string_lossy().as_ref()));
        let _ = link.SetIconLocation(&exe, 0);
        if file.Save(PCWSTR::null(), true).is_ok() {
            acervo_core::paths::log_line("app", &format!("Start Menu shortcut now opens {}", me.display()));
        }
    }
}
#[cfg(not(windows))]
pub fn repoint_shortcut() {}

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
    let n = wide(APP_MUTEX);
    InstanceGuard(unsafe { CreateMutexW(None, false, PCWSTR(n.as_ptr())) }.ok().map(|h| h.0 as isize))
}

/// When another Acervo window is open, brings it to the front and returns true (this process then exits).
#[cfg(windows)]
pub fn focus_running_instance() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW};
    if !mutex_exists(APP_MUTEX) {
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
        if String::from_utf16_lossy(&class[..n]) != "AcervoTrayWindow" {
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

/// Starts the tray watcher next to this exe when it is not running.
pub fn ensure_tray() {
    if std::env::var_os("ACERVO_NO_TRAY").is_some() || mutex_exists(TRAY_MUTEX) {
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

/// Asks the tray watcher to stop (the updater replaces its exe) and waits for it.
pub fn stop_tray() {
    let Some(exe) = install_dir().map(|d| d.join("acervo-tray.exe")).filter(|p| p.is_file()) else { return };
    let _ = std::process::Command::new(exe).arg("--quit").status();
}

/// Turns "start with Windows" on or off: the Run key starts the tray watcher at sign-in, quietly.
#[cfg(windows)]
pub fn set_autostart(on: bool) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ};
    if is_dev_or_test() {
        return;
    }
    let Some(tray) = install_dir().map(|d| d.join("acervo-tray.exe")).filter(|p| p.is_file()) else { return };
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
pub fn set_autostart(_on: bool) {}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_older_version_folders() {
        let t = tempfile::tempdir().unwrap();
        for d in ["1.0.0", "1.0.1", "1.2.0", "1.0.1.partial", "notes", "0.9.9"] {
            std::fs::create_dir(t.path().join(d)).unwrap();
        }
        let mut old: Vec<String> = older_version_dirs(t.path(), "1.0.1").iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        old.sort();
        assert_eq!(old, ["0.9.9", "1.0.0"]);
        assert!(older_version_dirs(t.path(), "dev").is_empty());
    }
}
