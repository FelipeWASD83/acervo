//! Updating from the GitHub releases of the public repository (no token). The release carries
//! Acervo-<version>-win-x64.zip; its SHA-256 (GitHub's own "digest" of the asset, or a .sha256 file next to it) is
//! checked before anything else.
//!
//! The update is assisted: Acervo downloads the package, checks it, saves it in the Downloads folder and shows it in
//! Explorer. The person unzips it and runs its install.ps1, which closes Acervo, installs the new version folder,
//! moves the shortcut and the hour counter to it and removes the old one. Acervo never unpacks or starts an exe
//! itself: antivirus behaviour detection (a PDM:Trojan.Win32.Generic alert, tested 09/12/2026) flags any exe that
//! an unsigned program unpacked, whoever starts it later, and it flagged replacing the running exe too. Files that
//! Explorer unpacks and PowerShell copies are treated like a normal install. The data folder (~/.acervo) is never
//! touched.

use crate::system;
use acervo_core::{paths, util};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

const REPO: &str = "FelipeWASD83/acervo";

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

/// Names at the top of the package; it has to carry the app, the watcher and the installer.
fn package_names(zip_bytes: &[u8]) -> Result<Vec<String>, String> {
    let z = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let names: Vec<String> = z.file_names().flatten().filter(|n| !n.contains('/') && !n.contains('\\')).map(|n| n.into_owned()).collect();
    for need in ["acervo.exe", "acervo-tray.exe", "install.ps1"] {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(need)) {
            return Err(format!("the package has no {need}"));
        }
    }
    Ok(names)
}

/// Downloads and checks the newest release and saves it in the Downloads folder (ACERVO_DOWNLOAD_DIR in tests).
/// Returns the saved file; the window then tells the person to unzip it and run install.ps1.
pub fn download() -> Result<PathBuf, String> {
    let install = system::install_dir().ok_or("install folder unknown")?;
    let dev = install.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target"));
    if dev && std::env::var_os("ACERVO_UPDATE_FEED").is_none() {
        return Err("this is a build from the source folder; update it with git".into());
    }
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
    package_names(&bytes)?;
    let dir = std::env::var_os("ACERVO_DOWNLOAD_DIR").map(PathBuf::from).or_else(system::downloads_dir).ok_or("Downloads folder not found")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("Acervo-{latest}-win-x64.zip"));
    util::write_atomic(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    paths::log_line("app", &format!("version {latest} downloaded and checked: {}", file.display()));
    system::show_in_explorer(&file);
    Ok(file)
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
    fn package_needs_app_watcher_and_installer() {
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
        assert!(package_names(buf.get_ref()).unwrap_err().contains("acervo-tray.exe"));
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o: zip::write::SimpleFileOptions = Default::default();
            for n in ["acervo.exe", "acervo-tray.exe", "install.ps1", "LICENSE"] {
                z.start_file(n, o).unwrap();
                z.write_all(b"x").unwrap();
            }
            z.finish().unwrap();
        }
        assert_eq!(package_names(buf.get_ref()).unwrap().len(), 4);
    }
}
