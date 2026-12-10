//! Time played per game: Steam's own history plus what the watcher counted that Steam has not written yet; for every
//! other game, only what the watcher counted.

use crate::db::Session;
use crate::model::Game;

#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayStats {
    pub minutes: i64,
    pub last_played: Option<i64>,
}

/// `running` is true when the watcher sees the game open now (an open session then counts up to `now`).
pub fn stats(game: &Game, sessions: &[&Session], running: bool, now: i64) -> PlayStats {
    let steam = game.steam_minutes;
    let mut seconds: i64 = 0;
    let mut last = game.store_last_played.filter(|t| *t > 0);
    for s in sessions {
        let end = if running && !s.closed { now.max(s.end) } else { s.end };
        let len = (end - s.start).max(0);
        let absorbed = match (steam, s.steam_baseline) {
            (Some(now_min), Some(base)) => now_min > base,
            _ => false,
        };
        if !absorbed {
            seconds += len;
        }
        last = Some(last.unwrap_or(0).max(end));
    }
    PlayStats { minutes: steam.unwrap_or(0) + seconds / 60, last_played: last }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn s(start: i64, end: i64, closed: bool, base: Option<i64>) -> Session {
        Session { id: 0, game_id: "g".into(), start, end, closed, steam_baseline: base }
    }

    #[test]
    fn steam_session_counts_until_steam_writes_it() {
        let mut g = Game::new("steam:1".into(), Source::Steam, "G".into());
        g.steam_minutes = Some(100);
        let live = s(0, 600, false, Some(100));
        assert_eq!(stats(&g, &[&live], true, 1200).minutes, 120);
        // Steam wrote the session: its own number already has it
        g.steam_minutes = Some(120);
        assert_eq!(stats(&g, &[&live], false, 1200).minutes, 120);
    }

    #[test]
    fn other_games_sum_sessions() {
        let g = Game::new("xbox:x".into(), Source::Xbox, "X".into());
        let a = s(1000, 1000 + 3600, true, None);
        let b = s(9000, 9000 + 1800, true, None);
        let st = stats(&g, &[&a, &b], false, 20000);
        assert_eq!(st.minutes, 90);
        assert_eq!(st.last_played, Some(10800));
    }
}
