//! Acervo core: finds the installed games of each store by reading only the files the stores already keep,
//! stores play sessions, and builds the exact command that opens each game. Shared by the app and the tray watcher.

pub mod appinfo;
pub mod cartucho;
pub mod db;
pub mod epic;
pub mod fps;
pub mod hours;
pub mod launch;
pub mod library;
pub mod manual;
pub mod matcher;
pub mod model;
pub mod others;
pub mod paths;
pub mod settings;
pub mod steam;
pub mod util;
pub mod vdf;
pub mod xbox;

pub use model::{Game, Launch, Source};
