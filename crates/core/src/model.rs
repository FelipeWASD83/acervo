use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Epic,
    Xbox,
    Cartucho,
    Other,
    /// Added by hand: the person picked the program (see manual.rs).
    Manual,
    /// A game Claude Code made for the person: an entry of the hand-added list marked with `"store": "claude"`.
    Claude,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Steam => "steam",
            Source::Epic => "epic",
            Source::Xbox => "xbox",
            Source::Cartucho => "cartucho",
            Source::Other => "other",
            Source::Manual => "manual",
            Source::Claude => "claude",
        }
    }

    /// The source whose reader produces games of this one (Claude Code's games live in the hand-added list).
    pub fn reader(self) -> Source {
        match self {
            Source::Claude => Source::Manual,
            other => other,
        }
    }

    /// True for the key of a game that lives in the hand-added list, so it can be edited and removed there.
    pub fn is_hand_added(key: &str) -> bool {
        key == Source::Manual.key() || key == Source::Claude.key()
    }
}

/// How a game is opened.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Launch {
    /// A link the store's own launcher handles (steam://rungameid/..., com.epicgames.launcher://...).
    Uri { uri: String },
    /// A packaged app, opened through `explorer.exe shell:AppsFolder\<AUMID>`.
    Apps { aumid: String },
    /// A program started directly, from its own folder.
    Exe { exe: String, args: Vec<String>, cwd: String },
}

/// An emulator game: the session belongs to this game when the emulator's command line names its file.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct EmulatorMatch {
    pub emulator_exe: String,
    pub game_path: String,
}

/// Local art files, already on disk (Steam's library cache, the Cartucho cover, a packaged game's logo).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LocalArt {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
    pub icon: Option<String>,
    /// Square art (the Cartucho cover) shown inside a vertical card.
    pub square: Option<String>,
}

/// Art the store itself publishes on the web (Epic's catalog, the Microsoft Store), used when there is no
/// SteamGridDB key.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct StoreArt {
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub logo: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Game {
    pub id: String,
    pub source: Option<Source>,
    pub name: String,
    pub install_dir: Option<String>,
    pub size_bytes: Option<u64>,
    pub launch: Option<Launch>,
    /// Folders whose processes count as this game.
    pub match_dirs: Vec<String>,
    /// Executable file names (lower case) that count as this game anywhere (packaged games run from a mount).
    pub match_exes: Vec<String>,
    pub emulator: Option<EmulatorMatch>,
    pub steam_appid: Option<u32>,
    /// Minutes Steam itself recorded (localconfig.vdf).
    pub steam_minutes: Option<i64>,
    /// Last time the store saw the game played, unix seconds.
    pub store_last_played: Option<i64>,
    pub local_art: LocalArt,
    pub store_art: StoreArt,
    pub description: Option<String>,
    /// Store product id (Microsoft Store) for the public catalog lookup.
    pub store_id: Option<String>,
    /// Console label of an emulator game ("Wii U", "Switch 2", "PC").
    pub platform: Option<String>,
    /// For "other" games: the executable was guessed and may be wrong.
    pub exe_guessed: bool,
    /// File this entry was read from, and its modification time, so an unchanged file is not parsed again.
    pub src: Option<String>,
    pub src_mtime: Option<i64>,
}

impl Game {
    pub fn new(id: String, source: Source, name: String) -> Self {
        Game { id, source: Some(source), name, ..Default::default() }
    }
}
