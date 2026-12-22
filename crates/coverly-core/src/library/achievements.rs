//! RetroAchievements state per library game (tanda D spec T5–T7, §6.1):
//! the resolution (hash → RA game, or why not), the person's progress and
//! the last unlock, in `game_achievements`.
//!
//! The progress columns are personal: «Olvidar credenciales» clears them
//! ([`LibraryDb::clear_progress`]) and keeps the hash and the game id.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use super::{LibraryDb, LibraryDbError};
use crate::identify::names::compare_key;
use crate::identify::rahash::{RaConsole, RaHash};
use crate::sources::retroachievements::{RaGame, RaProgress};

/// Version names kept for «Versión no compatible» (T6).
pub const MAX_COMPATIBLE: usize = 5;

/// Why a game has (or has not) achievements (§6.1 CHECK values).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RaState {
    HasAchievements,
    NoAchievements,
    UnsupportedVersion,
    NotHashed,
    Unsupported,
    UnknownSystem,
}

impl RaState {
    pub const ALL: [RaState; 6] = [
        RaState::HasAchievements,
        RaState::NoAchievements,
        RaState::UnsupportedVersion,
        RaState::NotHashed,
        RaState::Unsupported,
        RaState::UnknownSystem,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RaState::HasAchievements => "has-achievements",
            RaState::NoAchievements => "no-achievements",
            RaState::UnsupportedVersion => "unsupported-version",
            RaState::NotHashed => "not-hashed",
            RaState::Unsupported => "unsupported",
            RaState::UnknownSystem => "unknown-system",
        }
    }

    pub fn parse(s: &str) -> Option<RaState> {
        RaState::ALL.into_iter().find(|v| v.as_str() == s)
    }
}

/// Where the RA game id came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResSource {
    Hash,
    /// The person's own id («puesto por ti»), which wins over the hash.
    User,
}

/// What [`resolve_game`] found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    pub state: RaState,
    pub ra_hash: Option<String>,
    pub ra_game_id: Option<u32>,
    pub ra_title: Option<String>,
    pub total: Option<u32>,
    pub points_total: Option<u32>,
    pub compatible: Vec<String>,
    pub source: ResSource,
}

/// One `game_achievements` row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchRow {
    pub game_id: String,
    pub state: Option<RaState>,
    pub ra_hash: Option<String>,
    pub ra_game_id: Option<u32>,
    pub ra_title: Option<String>,
    pub total: Option<u32>,
    pub points_total: Option<u32>,
    pub earned: Option<u32>,
    pub earned_hardcore: Option<u32>,
    pub points_earned: Option<u32>,
    pub points_earned_hardcore: Option<u32>,
    pub last_unlock_title: Option<String>,
    pub last_unlock_badge: Option<String>,
    pub last_unlock_at: Option<i64>,
    pub compatible: Vec<String>,
    pub resolved_at: i64,
    pub progress_at: Option<i64>,
}

impl AchRow {
    /// Has achievements and some are still to earn.
    /// Without progress yet, nothing counts as earned.
    pub fn pending(&self) -> bool {
        self.state == Some(RaState::HasAchievements)
            && match self.total {
                Some(t) => self.earned.unwrap_or(0) < t,
                None => true,
            }
    }

    /// Has achievements and every one is earned.
    pub fn complete(&self) -> bool {
        self.state == Some(RaState::HasAchievements)
            && matches!((self.earned, self.total), (Some(e), Some(t)) if t > 0 && e >= t)
    }
}

/// RA titles and No-Intro names put the article last («Legend of Zelda,
/// The»): both sides are compared without it.
fn ra_key(title: &str) -> String {
    let key = compare_key(title);
    match key.strip_suffix(" the") {
        Some(k) if !k.is_empty() => k.to_string(),
        _ => key,
    }
}

/// The RA state of one game (T5): the person's own id first, then the
/// hash against the console list, then a unique title match among the
/// games with achievements («versión no compatible»).
pub fn resolve_game(
    hash: Option<&RaHash>,
    console: Option<RaConsole>,
    list: &[RaGame],
    title_key: &str,
    user_id: Option<u32>,
) -> Resolution {
    let ra_hash = hash.and_then(|h| h.hash()).map(str::to_string);
    let base = |state: RaState| Resolution {
        state,
        ra_hash: ra_hash.clone(),
        ra_game_id: None,
        ra_title: None,
        total: None,
        points_total: None,
        compatible: Vec::new(),
        source: ResSource::Hash,
    };
    let with_game = |state: RaState, g: &RaGame| Resolution {
        ra_game_id: Some(g.id),
        ra_title: Some(g.title.clone()),
        total: Some(g.achievements),
        points_total: Some(g.points),
        ..base(state)
    };
    if let Some(id) = user_id.filter(|&i| i > 0) {
        let mut r = match list.iter().find(|g| g.id == id) {
            Some(g) => with_game(RaState::HasAchievements, g),
            None => Resolution {
                ra_game_id: Some(id),
                ..base(RaState::HasAchievements)
            },
        };
        r.source = ResSource::User;
        return r;
    }
    if console.is_none() {
        return base(RaState::UnknownSystem);
    }
    let h = match hash {
        None => return base(RaState::NotHashed),
        Some(RaHash::Unsupported | RaHash::NotConsoleRom) => return base(RaState::Unsupported),
        Some(RaHash::Hashed(h)) => h.to_ascii_lowercase(),
    };
    if let Some(g) = list.iter().find(|g| g.hashes.contains(&h)) {
        let state = if g.achievements > 0 {
            RaState::HasAchievements
        } else {
            RaState::NoAchievements
        };
        return with_game(state, g);
    }
    let key = ra_key(title_key.trim());
    if !key.is_empty() {
        let mut matches = list
            .iter()
            .filter(|g| g.achievements > 0 && ra_key(&g.title) == key);
        if let (Some(g), None) = (matches.next(), matches.next()) {
            return with_game(RaState::UnsupportedVersion, g);
        }
    }
    base(RaState::NoAchievements)
}

const COLUMNS: &str = "game_id, state, ra_hash, ra_game_id, ra_title, total, points_total, earned,
    earned_hardcore, points_earned, points_earned_hardcore, last_unlock_title, last_unlock_badge,
    last_unlock_at, compatible, resolved_at, progress_at";

fn u32_of(v: Option<i64>) -> Option<u32> {
    v.and_then(|n| u32::try_from(n).ok())
}

fn row_of(r: &Row<'_>) -> rusqlite::Result<AchRow> {
    let compatible: Option<String> = r.get(14)?;
    Ok(AchRow {
        game_id: r.get(0)?,
        state: RaState::parse(&r.get::<_, String>(1)?),
        ra_hash: r.get(2)?,
        ra_game_id: u32_of(r.get(3)?),
        ra_title: r.get(4)?,
        total: u32_of(r.get(5)?),
        points_total: u32_of(r.get(6)?),
        earned: u32_of(r.get(7)?),
        earned_hardcore: u32_of(r.get(8)?),
        points_earned: u32_of(r.get(9)?),
        points_earned_hardcore: u32_of(r.get(10)?),
        last_unlock_title: r.get(11)?,
        last_unlock_badge: r.get(12)?,
        last_unlock_at: r.get(13)?,
        compatible: compatible
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or_default(),
        resolved_at: r.get(15)?,
        progress_at: r.get(16)?,
    })
}

fn compatible_json(names: &[String]) -> Option<String> {
    let kept: Vec<&String> = names.iter().take(MAX_COMPATIBLE).collect();
    (!kept.is_empty()).then(|| serde_json::to_string(&kept).unwrap_or_default())
}

impl LibraryDb {
    /// The RA row of `game_id`, if it was ever resolved.
    pub fn achievements(&self, game_id: &str) -> Result<Option<AchRow>, LibraryDbError> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {COLUMNS} FROM game_achievements WHERE game_id = ?1"),
                [game_id],
                row_of,
            )
            .optional()?)
    }

    /// Every RA row, by game id.
    pub fn all_achievements(&self) -> Result<HashMap<String, AchRow>, LibraryDbError> {
        let mut stmt = self
            .conn()
            .prepare(&format!("SELECT {COLUMNS} FROM game_achievements"))?;
        let rows = stmt
            .query_map([], row_of)?
            .filter_map(Result::ok)
            .map(|r| (r.game_id.clone(), r))
            .collect();
        Ok(rows)
    }

    /// Stores a resolution. The progress stays when the RA game is the
    /// same and is cleared when it changed; the compatible version names
    /// stay while the same version of the same game is not supported.
    pub fn put_resolution(
        &mut self,
        game_id: &str,
        r: &Resolution,
        now: i64,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        let tx = self.conn_mut().transaction()?;
        let before: Option<Option<i64>> = tx
            .query_row(
                "SELECT ra_game_id FROM game_achievements WHERE game_id = ?1",
                [game_id],
                |row| row.get(0),
            )
            .optional()?;
        let new_id = r.ra_game_id.map(i64::from);
        tx.execute(
            "INSERT INTO game_achievements (game_id, state, ra_hash, ra_game_id, ra_title, total,
                 points_total, compatible, resolved_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (game_id) DO UPDATE SET state = excluded.state,
                 ra_hash = excluded.ra_hash, ra_game_id = excluded.ra_game_id,
                 ra_title = excluded.ra_title, total = excluded.total,
                 points_total = excluded.points_total,
                 compatible = CASE
                     WHEN excluded.compatible IS NULL AND excluded.state = 'unsupported-version'
                          AND state = excluded.state AND ra_game_id IS excluded.ra_game_id
                     THEN compatible ELSE excluded.compatible END,
                 resolved_at = excluded.resolved_at",
            params![
                game_id,
                r.state.as_str(),
                r.ra_hash,
                new_id,
                r.ra_title,
                r.total.map(i64::from),
                r.points_total.map(i64::from),
                compatible_json(&r.compatible),
                now
            ],
        )?;
        if matches!(before, Some(old) if old != new_id) {
            clear_progress_of(&tx, Some(game_id))?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Stores the person's progress (earned never above total); `false`
    /// when the game was never resolved.
    pub fn put_progress(
        &mut self,
        game_id: &str,
        p: &RaProgress,
        now: i64,
    ) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "UPDATE game_achievements SET total = ?2, points_total = ?3, earned = ?4,
                 earned_hardcore = ?5, points_earned = ?6, points_earned_hardcore = ?7,
                 progress_at = ?8
             WHERE game_id = ?1",
            params![
                game_id,
                i64::from(p.total),
                i64::from(p.points_total),
                i64::from(p.earned.min(p.total)),
                i64::from(p.earned_hardcore.min(p.total)),
                i64::from(p.points_earned.min(p.points_total)),
                i64::from(p.points_earned_hardcore.min(p.points_total)),
                now
            ],
        )?;
        Ok(n > 0)
    }

    /// The last achievement the person earned in `game_id`.
    pub fn put_last_unlock(
        &mut self,
        game_id: &str,
        title: &str,
        badge: &str,
        at: i64,
    ) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "UPDATE game_achievements SET last_unlock_title = ?2, last_unlock_badge = ?3,
                 last_unlock_at = ?4 WHERE game_id = ?1",
            params![game_id, title, badge, at],
        )?;
        Ok(n > 0)
    }

    /// The compatible version names of an «unsupported version» game (at
    /// most [`MAX_COMPATIBLE`] kept).
    pub fn put_compatible(
        &mut self,
        game_id: &str,
        names: &[String],
    ) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "UPDATE game_achievements SET compatible = ?2 WHERE game_id = ?1",
            params![game_id, compatible_json(names)],
        )?;
        Ok(n > 0)
    }

    /// Clears every personal column (progress, last unlock); hashes, ids
    /// and states stay. How many rows held progress.
    pub fn clear_progress(&mut self) -> Result<usize, LibraryDbError> {
        self.backup_daily()?;
        let tx = self.conn_mut().transaction()?;
        let n = clear_progress_of(&tx, None)?;
        tx.commit()?;
        Ok(n)
    }
}

fn clear_progress_of(
    tx: &rusqlite::Transaction<'_>,
    game_id: Option<&str>,
) -> Result<usize, LibraryDbError> {
    let sql = "UPDATE game_achievements SET earned = NULL, earned_hardcore = NULL,
        points_earned = NULL, points_earned_hardcore = NULL, last_unlock_title = NULL,
        last_unlock_badge = NULL, last_unlock_at = NULL, progress_at = NULL
        WHERE (?1 IS NULL OR game_id = ?1)
          AND (progress_at IS NOT NULL OR earned IS NOT NULL OR last_unlock_at IS NOT NULL)";
    Ok(tx.execute(sql, params![game_id])?)
}
