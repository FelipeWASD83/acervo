//! Local SQLite database: play sessions counted by the watcher and what the person set per game (favourite, chosen
//! background, chosen .exe). WAL journal, written by the tray watcher and the app at the same time; a dated copy is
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
    pub background: Option<String>,
    pub exe: Option<String>,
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
            );",
        )?;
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

    pub fn meta_all(&self) -> rusqlite::Result<HashMap<String, Meta>> {
        let mut st = self.conn.prepare("SELECT game_id, favorite, background, exe FROM meta")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, Meta { favorite: r.get::<_, i64>(1)? != 0, background: r.get(2)?, exe: r.get(3)? }))
        })?;
        rows.collect()
    }

    pub fn meta(&self, game_id: &str) -> rusqlite::Result<Meta> {
        Ok(self
            .conn
            .query_row("SELECT favorite, background, exe FROM meta WHERE game_id = ?1", [game_id], |r| {
                Ok(Meta { favorite: r.get::<_, i64>(0)? != 0, background: r.get(1)?, exe: r.get(2)? })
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
    fn dates() {
        assert_eq!(date_string(0), "1970-01-01");
        assert_eq!(date_string(1_796_860_800), "2026-12-10");
    }
}
