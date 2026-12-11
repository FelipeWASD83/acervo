//! Local SQLite database: play sessions counted by the watcher, what the person set per game (favourite, hidden,
//! chosen background, chosen .exe) and the collections they made. WAL journal, written by the tray watcher and the app at the same time; a dated copy is
//! kept every day so the hours are never lost.

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

/// Error type of the database calls, for crates that do not depend on rusqlite themselves.
pub type DbError = rusqlite::Error;

pub struct Db {
    conn: Connection,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub id: i64,
    pub game_id: String,
    pub start: i64,
    pub end: i64,
    pub closed: bool,
    /// Steam's own minutes for the game when the session began (the session stops counting once Steam's number grows).
    pub steam_baseline: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub favorite: bool,
    pub hidden: bool,
    pub background: Option<String>,
    pub exe: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub games: Vec<String>,
}

impl Db {
    pub fn open() -> rusqlite::Result<Db> {
        crate::paths::ensure_data_dir();
        Db::open_at(&crate::paths::db_file())
    }

    pub fn open_at(path: &Path) -> rusqlite::Result<Db> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sessions(
                id INTEGER PRIMARY KEY,
                game_id TEXT NOT NULL,
                start INTEGER NOT NULL,
                end INTEGER NOT NULL,
                closed INTEGER NOT NULL DEFAULT 0,
                steam_baseline INTEGER,
                exe TEXT
            );
            CREATE INDEX IF NOT EXISTS sessions_game ON sessions(game_id);
            CREATE TABLE IF NOT EXISTS meta(
                game_id TEXT PRIMARY KEY,
                favorite INTEGER NOT NULL DEFAULT 0,
                background TEXT,
                exe TEXT
            );
            CREATE TABLE IF NOT EXISTS collections(
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                created INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS collection_games(
                collection_id INTEGER NOT NULL,
                game_id TEXT NOT NULL,
                PRIMARY KEY(collection_id, game_id)
            );
            CREATE TABLE IF NOT EXISTS fps(
                session INTEGER PRIMARY KEY,
                game_id TEXT NOT NULL,
                avg REAL NOT NULL,
                low1 REAL NOT NULL,
                frames INTEGER NOT NULL,
                secs REAL NOT NULL,
                at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS fps_game ON fps(game_id);",
        )?;
        // 1.2.0 added "hidden"; the app and the tray watcher may both get here first
        let has_hidden = conn.prepare("SELECT 1 FROM pragma_table_info('meta') WHERE name = 'hidden'")?.exists([])?;
        if !has_hidden {
            if let Err(e) = conn.execute("ALTER TABLE meta ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0", []) {
                if !e.to_string().contains("duplicate column") {
                    return Err(e);
                }
            }
        }
        Ok(Db { conn })
    }

    pub fn start_session(&self, game_id: &str, start: i64, steam_baseline: Option<i64>, exe: &str) -> rusqlite::Result<i64> {
        self.conn.execute(
            "INSERT INTO sessions(game_id, start, end, closed, steam_baseline, exe) VALUES(?1, ?2, ?2, 0, ?3, ?4)",
            params![game_id, start, steam_baseline, exe],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Moves the end of an open session to now (called every minute while the game runs).
    pub fn touch(&self, id: i64, now: i64) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE sessions SET end = MAX(end, ?2) WHERE id = ?1 AND closed = 0", params![id, now])?;
        Ok(())
    }

    pub fn close(&self, id: i64, end: i64) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE sessions SET end = MAX(end, ?2), closed = 1 WHERE id = ?1", params![id, end])?;
        Ok(())
    }

    /// Sessions left open by a crash or power loss end at their last recorded minute.
    pub fn close_stale(&self) -> rusqlite::Result<usize> {
        self.conn.execute("UPDATE sessions SET closed = 1 WHERE closed = 0", [])
    }

    pub fn sessions(&self) -> rusqlite::Result<Vec<Session>> {
        let mut st = self.conn.prepare("SELECT id, game_id, start, end, closed, steam_baseline FROM sessions ORDER BY start")?;
        let rows = st.query_map([], |r| {
            Ok(Session {
                id: r.get(0)?,
                game_id: r.get(1)?,
                start: r.get(2)?,
                end: r.get(3)?,
                closed: r.get::<_, i64>(4)? != 0,
                steam_baseline: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// The frame rate measured in one session so far (the watcher rewrites it every minute and at the end).
    pub fn set_fps(&self, session: i64, game_id: &str, f: &crate::fps::FpsSummary, at: i64) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO fps(session, game_id, avg, low1, frames, secs, at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(session) DO UPDATE SET avg = ?3, low1 = ?4, frames = ?5, secs = ?6, at = ?7",
            params![session, game_id, f.avg, f.low1, f.frames as i64, f.secs, at],
        )?;
        Ok(())
    }

    /// Every measured session per game, oldest first: (when it was last written, what it got).
    pub fn fps_all(&self) -> rusqlite::Result<HashMap<String, Vec<(i64, crate::fps::FpsSummary)>>> {
        let mut st = self.conn.prepare("SELECT game_id, avg, low1, frames, secs, at FROM fps ORDER BY at")?;
        let rows = st.query_map([], |r| {
            let f = crate::fps::FpsSummary { avg: r.get(1)?, low1: r.get(2)?, frames: r.get::<_, i64>(3)?.max(0) as u64, secs: r.get(4)? };
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(5)?, f))
        })?;
        let mut m: HashMap<String, Vec<(i64, crate::fps::FpsSummary)>> = HashMap::new();
        for row in rows {
            let (g, at, f) = row?;
            m.entry(g).or_default().push((at, f));
        }
        Ok(m)
    }

    pub fn meta_all(&self) -> rusqlite::Result<HashMap<String, Meta>> {
        let mut st = self.conn.prepare("SELECT game_id, favorite, background, exe, hidden FROM meta")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Meta { favorite: r.get::<_, i64>(1)? != 0, background: r.get(2)?, exe: r.get(3)?, hidden: r.get::<_, i64>(4)? != 0 },
            ))
        })?;
        rows.collect()
    }

    pub fn meta(&self, game_id: &str) -> rusqlite::Result<Meta> {
        Ok(self
            .conn
            .query_row("SELECT favorite, background, exe, hidden FROM meta WHERE game_id = ?1", [game_id], |r| {
                Ok(Meta { favorite: r.get::<_, i64>(0)? != 0, background: r.get(1)?, exe: r.get(2)?, hidden: r.get::<_, i64>(3)? != 0 })
            })
            .optional()?
            .unwrap_or_default())
    }

    fn ensure(&self, game_id: &str) -> rusqlite::Result<()> {
        self.conn.execute("INSERT OR IGNORE INTO meta(game_id) VALUES(?1)", [game_id])?;
        Ok(())
    }

    pub fn set_favorite(&self, game_id: &str, on: bool) -> rusqlite::Result<()> {
        self.ensure(game_id)?;
        self.conn.execute("UPDATE meta SET favorite = ?2 WHERE game_id = ?1", params![game_id, on as i64])?;
        Ok(())
    }

    /// Hidden games stay out of the shelf (they still count hours); the library has a filter to bring them back.
    pub fn set_hidden(&self, game_id: &str, on: bool) -> rusqlite::Result<()> {
        self.ensure(game_id)?;
        self.conn.execute("UPDATE meta SET hidden = ?2 WHERE game_id = ?1", params![game_id, on as i64])?;
        Ok(())
    }

    /// Every collection with its games, by name.
    pub fn collections(&self) -> rusqlite::Result<Vec<Collection>> {
        let mut st = self.conn.prepare(
            "SELECT c.id, c.name, g.game_id FROM collections c LEFT JOIN collection_games g ON g.collection_id = c.id
             ORDER BY c.name COLLATE NOCASE, c.id, g.game_id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?;
        let mut out: Vec<Collection> = Vec::new();
        for row in rows {
            let (id, name, game) = row?;
            if out.last().map(|c| c.id) != Some(id) {
                out.push(Collection { id, name, games: vec![] });
            }
            if let Some(g) = game {
                out.last_mut().unwrap().games.push(g);
            }
        }
        Ok(out)
    }

    pub fn create_collection(&self, name: &str) -> rusqlite::Result<i64> {
        self.conn.execute("INSERT INTO collections(name, created) VALUES(?1, ?2)", params![name, crate::util::now_secs()])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> rusqlite::Result<()> {
        self.conn.execute("UPDATE collections SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    /// The collection goes; its games stay on the shelf.
    pub fn delete_collection(&self, id: i64) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM collection_games WHERE collection_id = ?1", [id])?;
        self.conn.execute("DELETE FROM collections WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn set_in_collection(&self, id: i64, game_id: &str, on: bool) -> rusqlite::Result<()> {
        if on {
            self.conn.execute("INSERT OR IGNORE INTO collection_games(collection_id, game_id) VALUES(?1, ?2)", params![id, game_id])?;
        } else {
            self.conn.execute("DELETE FROM collection_games WHERE collection_id = ?1 AND game_id = ?2", params![id, game_id])?;
        }
        Ok(())
    }

    pub fn set_background(&self, game_id: &str, choice: Option<&str>) -> rusqlite::Result<()> {
        self.ensure(game_id)?;
        self.conn.execute("UPDATE meta SET background = ?2 WHERE game_id = ?1", params![game_id, choice])?;
        Ok(())
    }

    pub fn set_exe(&self, game_id: &str, exe: Option<&str>) -> rusqlite::Result<()> {
        self.ensure(game_id)?;
        self.conn.execute("UPDATE meta SET exe = ?2 WHERE game_id = ?1", params![game_id, exe])?;
        Ok(())
    }

    /// One copy per day in `dir` (`acervo-AAAA-MM-DD.db`), keeping the newest `keep`.
    pub fn daily_backup(&self, dir: &Path, keep: usize) -> rusqlite::Result<Option<std::path::PathBuf>> {
        let _ = std::fs::create_dir_all(dir);
        let file = dir.join(format!("acervo-{}.db", date_string(crate::util::now_secs())));
        if file.exists() {
            return Ok(None);
        }
        self.conn.execute("VACUUM INTO ?1", [file.to_string_lossy()])?;
        let mut old: Vec<_> = std::fs::read_dir(dir)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "db")).collect())
            .unwrap_or_default();
        old.sort();
        while old.len() > keep {
            let _ = std::fs::remove_file(old.remove(0));
        }
        Ok(Some(file))
    }
}

/// `AAAA-MM-DD` (UTC) of a unix time.
pub fn date_string(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_and_meta() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Db::open_at(&tmp.path().join("t.db")).unwrap();
        let id = db.start_session("steam:1", 1000, Some(60), "x.exe").unwrap();
        db.touch(id, 1060).unwrap();
        db.touch(id, 1030).unwrap();
        let s = db.sessions().unwrap();
        assert_eq!((s[0].start, s[0].end, s[0].closed), (1000, 1060, false));
        db.close(id, 1200).unwrap();
        assert!(db.sessions().unwrap()[0].closed);
        db.set_favorite("steam:1", true).unwrap();
        db.set_background("steam:1", Some("sgdb:42")).unwrap();
        let m = db.meta("steam:1").unwrap();
        assert!(m.favorite);
        assert_eq!(m.background.as_deref(), Some("sgdb:42"));
        assert!(db.daily_backup(&tmp.path().join("b"), 3).unwrap().is_some());
        assert!(db.daily_backup(&tmp.path().join("b"), 3).unwrap().is_none());
    }

    #[test]
    fn hidden_and_collections() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("t.db");
        {
            // a 1.1 database without the "hidden" column gets it on open
            let c = Connection::open(&path).unwrap();
            c.execute_batch("CREATE TABLE meta(game_id TEXT PRIMARY KEY, favorite INTEGER NOT NULL DEFAULT 0, background TEXT, exe TEXT); INSERT INTO meta(game_id, favorite) VALUES('epic:a', 1);").unwrap();
        }
        let db = Db::open_at(&path).unwrap();
        let db2 = Db::open_at(&path).unwrap();
        assert!(db.meta("epic:a").unwrap().favorite);
        db.set_hidden("epic:a", true).unwrap();
        assert!(db2.meta_all().unwrap()["epic:a"].hidden);
        let b = db.create_collection("Zumbis").unwrap();
        let a = db.create_collection("aventura").unwrap();
        db.set_in_collection(b, "epic:a", true).unwrap();
        db.set_in_collection(b, "epic:a", true).unwrap();
        db.set_in_collection(b, "steam:2", true).unwrap();
        let cs = db.collections().unwrap();
        assert_eq!(cs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["aventura", "Zumbis"]);
        assert_eq!(cs[0].games.len(), 0);
        assert_eq!(cs[1].games, ["epic:a", "steam:2"]);
        db.set_in_collection(b, "steam:2", false).unwrap();
        db.rename_collection(a, "Aventura").unwrap();
        db.delete_collection(b).unwrap();
        let cs = db.collections().unwrap();
        assert_eq!((cs.len(), cs[0].name.as_str()), (1, "Aventura"));
        assert!(db.meta("epic:a").unwrap().hidden);
    }

    #[test]
    fn fps_per_session() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_at(&dir.path().join("a.db")).unwrap();
        let f = crate::fps::FpsSummary { avg: 100.0, low1: 70.0, frames: 6000, secs: 60.0 };
        db.set_fps(1, "steam:1", &f, 10).unwrap();
        db.set_fps(1, "steam:1", &crate::fps::FpsSummary { secs: 120.0, frames: 12000, ..f }, 20).unwrap();
        db.set_fps(2, "steam:1", &f, 30).unwrap();
        let all = db.fps_all().unwrap();
        let mine = &all["steam:1"];
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0], (20, crate::fps::FpsSummary { secs: 120.0, frames: 12000, ..f }));
    }

    #[test]
    fn dates() {
        assert_eq!(date_string(0), "1970-01-01");
        assert_eq!(date_string(1_796_860_800), "2026-12-10");
    }
}
