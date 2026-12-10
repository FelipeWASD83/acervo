//! Updating from the GitHub releases of the public repository (no token). The release carries
//! Acervo-<version>-win-x64.zip; its SHA-256 (GitHub's own "digest" of the asset, or a .sha256 file next to it) is
//! checked before anything is touched.
//!
//! Each version lives in its own folder (...\Programs\Acervo\<version>\). An update unpacks the new version into a
//! new folder next to the running one and starts it; nothing of the running version is renamed, overwritten or
//! deleted. (Replacing its own exe and deleting the old one right away is what malware does, and antivirus behaviour
//! detection flags exactly that.) The new version has 30 seconds to say it opened; if it does not, its folder goes and
//! the old version keeps running. The new version points the Start Menu shortcut at itself, and an old version folder
//! is removed only on a later start. The data folder (~/.acervo: hours, settings, art) is never touched.

use crate::system;
use acervo_core::{paths, util};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const REPO: &str = "FelipeWASD83/acervo";
const READY_WAIT: Duration = Duration::from_secs(30);

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub current: String,
    pub latest: Option<String>,
    pub newer: bool,
    pub notes: Option<String>,
    #[serde(skip)]
    zip_url: Option<String>,
    #[serde(skip)]
    sha256: Option<String>,
}

fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let mut it = s.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
}

/// ACERVO_UPDATE_FEED points to a local release JSON for the tests; normal use asks GitHub.
fn fetch(url_or_path: &str) -> Result<Vec<u8>, String> {
    if url_or_path.starts_with("https://") {
        crate::art::agent()
            .get(url_or_path)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| e.to_string())?
            .body_mut()
            .with_config()
            .limit(300 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| e.to_string())
    } else if std::env::var_os("ACERVO_UPDATE_FEED").is_some() {
        std::fs::read(url_or_path).map_err(|e| e.to_string())
    } else {
        Err("only https downloads".into())
    }
}

pub fn check() -> Result<Available, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let feed = std::env::var("ACERVO_UPDATE_FEED").unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"));
    let bytes = match fetch(&feed) {
        Ok(b) => b,
        // no release published yet answers 404: nothing to update to
        Err(e) if e.contains("404") => return Ok(Available { current, ..Default::default() }),
        Err(e) => return Err(e),
    };
    let rel: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let tag = rel["tag_name"].as_str().unwrap_or("").to_string();
    let latest = parse_version(&tag).map(|_| tag.trim_start_matches(['v', 'V']).to_string());
    let newer = matches!((parse_version(&tag), parse_version(&current)), (Some(a), Some(b)) if a > b);
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let zip = assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("Acervo-") && n.ends_with("-win-x64.zip")));
    let zip_url = zip.and_then(|a| a["browser_download_url"].as_str()).map(str::to_string);
    let mut sha256 = zip.and_then(|a| a["digest"].as_str()).and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase);
    if sha256.is_none() {
        let name = zip.and_then(|a| a["name"].as_str()).unwrap_or("");
        let side = assets.iter().find(|a| a["name"].as_str() == Some(&format!("{name}.sha256")));
        if let Some(u) = side.and_then(|a| a["browser_download_url"].as_str()) {
            sha256 = fetch(u).ok().and_then(|b| String::from_utf8(b).ok()).and_then(|t| t.split_whitespace().next().map(str::to_lowercase));
        }
    }
    let notes = rel["body"].as_str().map(str::to_string).filter(|s| !s.trim().is_empty());
    Ok(Available { current, latest, newer, notes, zip_url, sha256 })
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Unpacks only plain file names at the top of the zip (no folders, no "..") into `dest`.
fn unpack(zip_bytes: &[u8], dest: &Path) -> Result<Vec<String>, String> {
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let Some(name) = f.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())) else { continue };
        let mut out = std::fs::File::create(dest.join(&name)).map_err(|e| e.to_string())?;
        std::io::copy(&mut f, &mut out).map_err(|e| e.to_string())?;
        names.push(name);
    }
    if !names.iter().any(|n| n.eq_ignore_ascii_case("acervo.exe")) {
        return Err("the package has no acervo.exe".into());
    }
    Ok(names)
}

fn ready_marker(pid: u32) -> PathBuf {
    paths::update_dir().join(format!("ready-{pid}"))
}

/// Called by the new version once its window drew the library.
pub fn signal_ready(old_pid: u32) {
    let _ = std::fs::create_dir_all(paths::update_dir());
    let _ = std::fs::write(ready_marker(old_pid), b"ok");
}

pub fn apply(app: &AppHandle) -> Result<(), String> {
    let a = app.clone();
    apply_with(move || a.exit(0))
}

/// The update itself; `exit` closes this (old) process once the new one opened.
pub fn apply_with(exit: impl FnOnce()) -> Result<(), String> {
    let install = system::install_dir().ok_or("install folder unknown")?;
    let dev = install.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target"));
    if dev && std::env::var_os("ACERVO_UPDATE_FEED").is_none() {
        return Err("this is a build from the source folder; update it with git".into());
    }
    let root = system::versions_root().ok_or("Acervo is not installed in a version folder; install it again with install.ps1")?;
    let a = check()?;
    if !a.newer {
        return Err("already up to date".into());
    }
    let latest = a.latest.clone().ok_or("release without a version")?;
    let url = a.zip_url.ok_or("the release has no Windows package")?;
    let want = a.sha256.ok_or("the release has no SHA-256 to check the package")?;
    let bytes = fetch(&url)?;
    let got = sha256_hex(&bytes);
    if got != want {
        return Err(format!("package SHA-256 does not match ({got} instead of {want})"));
    }
    let target = root.join(&latest);
    let partial = root.join(format!("{latest}.partial"));
    let _ = std::fs::remove_dir_all(&partial);
    let names = unpack(&bytes, &partial)?;
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&partial, &target).map_err(|e| format!("{}: {e}", target.display()))?;
    paths::log_line("app", &format!("updating to {latest} ({} files)", names.len()));

    system::stop_tray();
    let me = std::process::id();
    let _ = std::fs::remove_file(ready_marker(me));
    let mut cmd = std::process::Command::new(target.join("acervo.exe"));
    cmd.args(["--after-update", &me.to_string()]);
    // tests only: the new version runs hidden too (for example "--shots <dir>")
    if let Ok(extra) = std::env::var("ACERVO_UPDATE_CHILD_ARGS") {
        cmd.args(extra.split('|').filter(|a| !a.is_empty()));
    }
    let give_up = |why: String| {
        let _ = std::fs::remove_dir_all(&target);
        system::ensure_tray();
        paths::log_line("app", &format!("update failed, kept {}: {why}", a.current));
        Err(why)
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return give_up(format!("the new version did not start ({e}); kept the current one")),
    };
    let deadline = Instant::now() + READY_WAIT;
    let ok = loop {
        if ready_marker(me).is_file() {
            break true;
        }
        if matches!(child.try_wait(), Ok(Some(_))) || Instant::now() > deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    let _ = std::fs::remove_file(ready_marker(me));
    if ok {
        paths::log_line("app", "new version opened; closing the old one");
        let _ = util::write_atomic(&paths::update_dir().join("last.txt"), format!("{} -> {latest}", a.current).as_bytes());
        exit();
        Ok(())
    } else {
        let _ = child.kill();
        let _ = child.wait();
        // the folder can stay locked for a moment after the kill
        std::thread::sleep(Duration::from_millis(500));
        give_up("the new version did not open in 30 seconds; went back to the current one".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(parse_version("v1.2.10") > parse_version("1.2.9"));
        assert_eq!(parse_version("2.0"), Some((2, 0, 0)));
        assert_eq!(parse_version("beta"), None);
    }

    #[test]
    fn unpack_refuses_paths_and_needs_the_app() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o: zip::write::SimpleFileOptions = Default::default();
            z.start_file("../evil.exe", o).unwrap();
            z.write_all(b"x").unwrap();
            z.start_file("acervo.exe", o).unwrap();
            z.write_all(b"app").unwrap();
            z.finish().unwrap();
        }
        let t = tempfile::tempdir().unwrap();
        let names = unpack(buf.get_ref(), &t.path().join("n")).unwrap();
        assert!(names.contains(&"acervo.exe".to_string()));
        assert!(!t.path().join("evil.exe").exists());
    }
}
