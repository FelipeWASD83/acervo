use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// "auto" follows Windows; "pt" or "en".
    pub language: String,
    /// Start the tray watcher with Windows.
    pub start_with_windows: bool,
    /// Folders of games without a store (looked at one level deep). Off unless turned on.
    pub other_enabled: bool,
    pub other_folders: Vec<String>,
    pub sort: String,
    pub filter: String,
    pub show_usage: bool,
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
    /// Game in the spotlight on the home screen ("" = the last one played).
    pub featured: String,
    /// Library: "grid" or "list", and the smallest cover width in the grid (px).
    pub library_view: String,
    pub cover_size: u32,
    /// Library filters, one per row: what to show, which store, which genre, which collection (0 = none).
    pub show: String,
    pub store: String,
    pub genre: String,
    pub collection: i64,
    /// Close the window (and WebView2 with it) once a game started from it is running; the tray keeps counting.
    pub close_on_play: bool,
    /// Kinds of art ("cover", "hero", "logo", "icon") taken from SteamGridDB even when the store has its own.
    pub sgdb_prefer: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "auto".into(),
            start_with_windows: true,
            other_enabled: false,
            other_folders: vec![],
            sort: "recent".into(),
            filter: "all".into(),
            show_usage: true,
            width: 1600.0,
            height: 960.0,
            maximized: false,
            featured: String::new(),
            library_view: "grid".into(),
            cover_size: 176,
            show: "all".into(),
            store: String::new(),
            genre: String::new(),
            collection: 0,
            close_on_play: true,
            sgdb_prefer: vec![],
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        crate::util::read_json(&crate::paths::settings_file()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        crate::util::write_atomic(&crate::paths::settings_file(), &bytes)
    }
}

/// The SteamGridDB key the person pasted (kept in its own file in the data folder, never in the code or the repo).
pub fn sgdb_key() -> Option<String> {
    std::fs::read_to_string(crate::paths::sgdb_key_file()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn set_sgdb_key(key: &str) -> std::io::Result<()> {
    let k = key.trim();
    if k.is_empty() {
        let _ = std::fs::remove_file(crate::paths::sgdb_key_file());
        Ok(())
    } else {
        crate::util::write_atomic(&crate::paths::sgdb_key_file(), k.as_bytes())
    }
}
