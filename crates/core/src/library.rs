//! The combined game list, saved between runs so it shows at once, and refreshed by re-reading only the sources whose
//! files changed (each source has a cheap stat signature of the files it depends on).

use crate::model::{Game, Source};
use crate::settings::Settings;
use crate::util::norm_path;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Snapshot {
    pub version: u32,
    pub games: Vec<Game>,
    pub signatures: HashMap<String, String>,
    pub updated: i64,
}

#[derive(Serialize, Debug, Default, Clone)]
pub struct SourceReport {
    pub source: String,
    pub reread: bool,
    pub ms: f64,
    pub games: usize,
}

#[derive(Serialize, Debug, Default, Clone)]
pub struct Report {
    pub changed: bool,
    pub ms: f64,
    pub sources: Vec<SourceReport>,
}

pub fn load() -> Option<Snapshot> {
    let s: Snapshot = crate::util::read_json(&crate::paths::library_file())?;
    (s.version == VERSION).then_some(s)
}

pub fn save(s: &Snapshot) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(s).map_err(std::io::Error::other)?;
    crate::util::write_atomic(&crate::paths::library_file(), &bytes)
}

fn of(prev: &Snapshot, src: Source) -> Vec<Game> {
    prev.games.iter().filter(|g| g.source.is_some_and(|s| s.reader() == src)).cloned().collect()
}

fn run(
    key: &str,
    src: Source,
    prev: &Snapshot,
    force: bool,
    sig: impl FnOnce() -> String,
    read: impl FnOnce(&[Game]) -> Vec<Game>,
) -> (String, Vec<Game>, SourceReport) {
    let t = Instant::now();
    let signature = sig();
    let old = of(prev, src);
    let unchanged = !force && prev.signatures.get(key) == Some(&signature);
    let games = if unchanged { old } else { read(&old) };
    let rep = SourceReport { source: key.into(), reread: !unchanged, ms: t.elapsed().as_secs_f64() * 1000.0, games: games.len() };
    (signature, games, rep)
}

/// Re-reads what changed since `prev` (everything when `force`). Returns the new snapshot and what was done.
pub fn refresh(prev: &Snapshot, settings: &Settings, force: bool) -> (Snapshot, Report) {
    let t = Instant::now();
    let results = std::thread::scope(|s| {
        let steam = s.spawn(|| run("steam", Source::Steam, prev, force, crate::steam::signature, crate::steam::read));
        let epic = s.spawn(|| run("epic", Source::Epic, prev, force, crate::epic::signature, crate::epic::read));
        let xbox = s.spawn(|| run("xbox", Source::Xbox, prev, force, crate::xbox::signature, crate::xbox::read));
        let cart = s.spawn(|| run("cartucho", Source::Cartucho, prev, force, crate::cartucho::signature, crate::cartucho::read));
        [steam, epic, xbox, cart].into_iter().map(|h| h.join().unwrap_or_default()).collect::<Vec<_>>()
    });
    let mut games: Vec<Game> = Vec::new();
    let mut signatures = HashMap::new();
    let mut sources = Vec::new();
    for (sig, g, rep) in results {
        signatures.insert(rep.source.clone(), sig);
        games.extend(g);
        sources.push(rep);
    }

    let (sig, manual, rep) = run("manual", Source::Manual, prev, force, crate::manual::signature, crate::manual::read);
    signatures.insert("manual".into(), sig);
    games.extend(manual);
    sources.push(rep);

    let folders: Vec<String> = if settings.other_enabled { settings.other_folders.clone() } else { vec![] };
    let known: Vec<String> = games.iter().flat_map(|g| g.match_dirs.iter().map(|d| norm_path(d))).collect();
    let known_sig = crate::util::hash_hex(&known.join("|"));
    let (sig, others, rep) = run(
        "other",
        Source::Other,
        prev,
        force,
        || format!("{known_sig}#{}", crate::others::signature(&folders)),
        |old| crate::others::read(&folders, &known, old),
    );
    signatures.insert("other".into(), sig);
    games.extend(others);
    sources.push(rep);

    games.sort_by(|a, b| crate::util::sort_key(&a.name).cmp(&crate::util::sort_key(&b.name)));
    let changed = games != prev.games;
    let snap = Snapshot { version: VERSION, games, signatures, updated: crate::util::now_secs() };
    (snap, Report { changed, ms: t.elapsed().as_secs_f64() * 1000.0, sources })
}

/// Every folder the stores keep their lists in, for the change watcher (no polling).
pub fn watch_dirs(settings: &Settings) -> Vec<std::path::PathBuf> {
    let mut v = crate::steam::watch_dirs();
    v.extend(crate::epic::watch_dirs());
    v.extend(crate::xbox::watch_dirs());
    v.extend(crate::cartucho::watch_dirs());
    if settings.other_enabled {
        v.extend(settings.other_folders.iter().map(std::path::PathBuf::from).filter(|p| p.is_dir()));
    }
    v.sort();
    v.dedup();
    v
}
