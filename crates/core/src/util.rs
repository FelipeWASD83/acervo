use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Modification time in milliseconds since the epoch, or None when the path is missing.
pub fn mtime(p: &Path) -> Option<i64> {
    let m = fs::metadata(p).ok()?;
    let t = m.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Lower-case path with forward slashes turned into backslashes and no trailing separator, for comparisons.
pub fn norm_path(p: &str) -> String {
    let mut s = p.replace('/', "\\").to_lowercase();
    while s.ends_with('\\') && s.len() > 3 {
        s.pop();
    }
    s
}

/// True when `child` is `dir` itself or lies under it (both already normalised by `norm_path`).
pub fn is_under(child: &str, dir: &str) -> bool {
    child == dir || (child.len() > dir.len() && child.starts_with(dir) && child.as_bytes()[dir.len()] == b'\\')
}

/// Writes through a temporary file and a rename, so a crash never leaves half a file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("")
    ));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

/// Reads a JSON file; a file that exists but does not parse is renamed to `.broken` instead of being overwritten later.
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            log::warn!("{} did not parse: {e}", path.display());
            let _ = fs::rename(path, path.with_extension("broken"));
            None
        }
    }
}

/// Text that may hold invalid UTF-8 (the Epic launcher writes some names in the ANSI code page).
pub fn lossy_text(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

fn cp1252(c: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    match c {
        0x80..=0x9F => HIGH[(c - 0x80) as usize],
        _ => c as char,
    }
}

/// Game names without trademark signs and doubled spaces.
pub fn clean_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©' | '\u{FFFD}'))
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sort key: lower case, leading "the " dropped, digits kept.
pub fn sort_key(name: &str) -> String {
    let l = name.to_lowercase();
    l.strip_prefix("the ").map(str::to_string).unwrap_or(l)
}

/// Total size of the files under a folder (used only for a known game folder, never to search the disk).
pub fn folder_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
    }
    total
}

/// Short stable hash (FNV-1a, 64 bit) as 16 hex digits.
pub fn hash_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Safe file name for a game id (`steam:730` becomes `steam_730`).
pub fn safe_id(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under() {
        assert!(is_under(&norm_path("D:/Games/Foo/bin/x.exe"), &norm_path("d:\\games\\foo\\")));
        assert!(!is_under(&norm_path("D:/Games/Foobar/x.exe"), &norm_path("d:\\games\\foo")));
    }

    #[test]
    fn names() {
        assert_eq!(clean_name("Lantern Hollow\u{FFFD}"), "Lantern Hollow");
        assert_eq!(clean_name("Some  Game™ "), "Some Game");
        assert_eq!(lossy_text(b"Game\xAE"), "Game®");
    }
}

/// A REG_SZ value from HKCU (`user = true`) or HKLM, or None.
#[cfg(windows)]
pub fn reg_string(user: bool, subkey: &str, value: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let hive = if user { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            hive,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1);
    let s = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    let s = s.trim_end_matches('\0').to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(not(windows))]
pub fn reg_string(_user: bool, _subkey: &str, _value: &str) -> Option<String> {
    None
}
