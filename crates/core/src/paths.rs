use std::path::PathBuf;

/// Where Acervo keeps its own data: `%USERPROFILE%\.acervo`, or `ACERVO_HOME` (the tests point it at a temp folder).
/// Not AppData on purpose: a process started from inside an MSIX-packaged app sees a private copy of AppData.
pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("ACERVO_HOME") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".acervo")
}

pub fn ensure_data_dir() -> PathBuf {
    let d = data_dir();
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn library_file() -> PathBuf {
    data_dir().join("library.json")
}
pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}
pub fn sgdb_key_file() -> PathBuf {
    data_dir().join("steamgriddb-key.txt")
}
pub fn db_file() -> PathBuf {
    data_dir().join("acervo.db")
}
pub fn live_file() -> PathBuf {
    data_dir().join("live.json")
}
pub fn manual_file() -> PathBuf {
    data_dir().join("manual.json")
}
pub fn art_dir() -> PathBuf {
    data_dir().join("art")
}
pub fn log_file() -> PathBuf {
    data_dir().join("acervo.log")
}
pub fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}
pub fn update_dir() -> PathBuf {
    data_dir().join("update")
}

/// Appends one line to the log (kept under 1 MB by rotating to `.old`).
pub fn log_line(who: &str, msg: &str) {
    use std::io::Write;
    let f = log_file();
    if let Ok(m) = std::fs::metadata(&f) {
        if m.len() > 1_000_000 {
            let _ = std::fs::rename(&f, f.with_extension("log.old"));
        }
    }
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
        let _ = writeln!(file, "{} [{who}] {msg}", crate::util::now_secs());
    }
}
