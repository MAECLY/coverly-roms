//! Player state per game (tanda C spec C7, C8, C12): status, own rating,
//! notes, play time, last played and play count, one row per field and
//! source with the person's edits winning; and the read-only imports of
//! play data from RetroArch and ES-DE (C9–C11).

use super::collections::CollectionError;
use super::LibraryDbError;

/// Why a player-state, variant or play-import operation failed. No
/// user-facing text: the app and the CLI render [`PlayError::code`].
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("invalid value")]
    BadValue,
    #[error("unknown variant")]
    BadVariant,
    #[error("unknown game {0}")]
    UnknownGame(String),
    #[error("{0} is not connected")]
    LocationOffline(String),
    #[error("the file is not in the chosen format: {0}")]
    ImportFormat(String),
    #[error("that preview has expired")]
    ImportExpired,
    #[error("that change can no longer be undone")]
    UndoExpired,
    #[error("there is no library")]
    NoLibrary,
    #[error(transparent)]
    Db(#[from] LibraryDbError),
}

impl PlayError {
    /// The stable error code shared by the app and the CLI.
    pub fn code(&self) -> &'static str {
        match self {
            PlayError::BadValue => "bad-play-value",
            PlayError::BadVariant => "bad-variant",
            PlayError::UnknownGame(_) => "unknown-game",
            PlayError::LocationOffline(_) => "location-offline",
            PlayError::ImportFormat(_) => "import-format",
            PlayError::ImportExpired => "import-expired",
            PlayError::UndoExpired => "undo-expired",
            PlayError::NoLibrary => "no-library",
            PlayError::Db(LibraryDbError::Busy) => "library-busy",
            PlayError::Db(_) => "io",
        }
    }
}

impl From<rusqlite::Error> for PlayError {
    fn from(e: rusqlite::Error) -> Self {
        PlayError::Db(e.into())
    }
}

impl From<serde_json::Error> for PlayError {
    fn from(e: serde_json::Error) -> Self {
        PlayError::Db(e.into())
    }
}

impl From<CollectionError> for PlayError {
    fn from(e: CollectionError) -> Self {
        match e {
            CollectionError::LocationOffline(v) => PlayError::LocationOffline(v),
            CollectionError::UnknownGame(g) => PlayError::UnknownGame(g),
            CollectionError::NoLibrary => PlayError::NoLibrary,
            CollectionError::ImportFormat(m) => PlayError::ImportFormat(m),
            CollectionError::Db(d) => PlayError::Db(d),
            other => PlayError::Db(LibraryDbError::Io(other.to_string())),
        }
    }
}

pub mod import;
pub mod time;

use std::collections::HashMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::LibraryDb;
use crate::volumes::VolumeResolver;

/// One player-state field (C7). Wire names match the SQL CHECK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayField {
    Status,
    Rating,
    Notes,
    PlayTime,
    LastPlayed,
    PlayCount,
}

impl PlayField {
    pub const ALL: [PlayField; 6] = [
        PlayField::Status,
        PlayField::Rating,
        PlayField::Notes,
        PlayField::PlayTime,
        PlayField::LastPlayed,
        PlayField::PlayCount,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PlayField::Status => "status",
            PlayField::Rating => "rating",
            PlayField::Notes => "notes",
            PlayField::PlayTime => "play_time",
            PlayField::LastPlayed => "last_played",
            PlayField::PlayCount => "play_count",
        }
    }

    pub fn parse(s: &str) -> Option<PlayField> {
        PlayField::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

/// Where a player-state value comes from (C7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaySource {
    /// «Editado por ti».
    User,
    /// RetroArch runtime logs (`.lrtl`).
    Retroarch,
    /// RetroArch `content_history.lpl`.
    RetroarchHistory,
    /// ES-DE / EmulationStation `gamelist.xml`.
    Esde,
}

impl PlaySource {
    pub const ALL: [PlaySource; 4] = [
        PlaySource::User,
        PlaySource::Retroarch,
        PlaySource::RetroarchHistory,
        PlaySource::Esde,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PlaySource::User => "user",
            PlaySource::Retroarch => "retroarch",
            PlaySource::RetroarchHistory => "retroarch-history",
            PlaySource::Esde => "esde",
        }
    }

    pub fn parse(s: &str) -> Option<PlaySource> {
        PlaySource::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

/// Whether a game was played (C7; Q-C7: only these three).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum PlayStatus {
    #[default]
    NotPlayed,
    Played,
    Completed,
}

impl PlayStatus {
    pub const ALL: [PlayStatus; 3] = [
        PlayStatus::NotPlayed,
        PlayStatus::Played,
        PlayStatus::Completed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PlayStatus::NotPlayed => "not-played",
            PlayStatus::Played => "played",
            PlayStatus::Completed => "completed",
        }
    }

    pub fn parse(s: &str) -> Option<PlayStatus> {
        PlayStatus::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

/// One value: a status, an integer (rating, seconds, Unix time, count) or
/// the notes' text. Serialised as the bare JSON value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PlayValue {
    Status(PlayStatus),
    Int(i64),
    Text(String),
}

impl PlayValue {
    /// Reads a JSON value as `field` expects it (never guessed across
    /// fields: a note that reads «played» stays text).
    pub fn from_json(field: PlayField, v: &Value) -> Option<PlayValue> {
        match field {
            PlayField::Status => v
                .as_str()
                .and_then(PlayStatus::parse)
                .map(PlayValue::Status),
            PlayField::Notes => v.as_str().map(|s| PlayValue::Text(s.to_string())),
            _ => v.as_i64().map(PlayValue::Int),
        }
    }

    fn as_int(&self) -> Option<i64> {
        match self {
            PlayValue::Int(n) => Some(*n),
            _ => None,
        }
    }
}

/// Another source's value of a field (the sheet's «Otros valores»).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayOther {
    pub source: PlaySource,
    pub value: Value,
}

/// One field of the player section as the app and the CLI show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlayerField {
    pub field: PlayField,
    /// `null` when nothing says anything, or the person emptied it.
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PlaySource>,
    pub others: Vec<PlayOther>,
}

fn json_of(v: &PlayValue) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The player view of one game's stored rows.
pub fn player_fields(rows: &[PlayRow]) -> Vec<PlayerField> {
    let resolved = resolve_play(rows);
    PlayField::ALL
        .into_iter()
        .map(|field| {
            let user = rows
                .iter()
                .find(|r| r.field == field && r.source == PlaySource::User);
            let (value, source) = match field {
                PlayField::Status => (
                    Value::from(resolved.status.as_str()),
                    resolved.status_source,
                ),
                PlayField::Rating => match resolved.rating {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::Notes => match &resolved.notes {
                    Some((v, s)) => (Value::from(v.clone()), Some(*s)),
                    None => (Value::Null, None),
                },
                PlayField::PlayTime => match resolved.play_time {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::LastPlayed => match resolved.last_played {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
                PlayField::PlayCount => match resolved.play_count {
                    Some((v, s)) => (Value::from(v), Some(s)),
                    None => (Value::Null, None),
                },
            };
            // «Empty by choice» is the person's.
            let source = if user.is_some() {
                Some(PlaySource::User)
            } else {
                source
            };
            let others = rows
                .iter()
                .filter(|r| r.field == field && Some(r.source) != source)
                .filter_map(|r| {
                    r.value.as_ref().map(|v| PlayOther {
                        source: r.source,
                        value: json_of(v),
                    })
                })
                .collect();
            PlayerField {
                field,
                value,
                source,
                others,
            }
        })
        .collect()
}

/// The longest note, in characters (C7).
pub const MAX_NOTES_CHARS: usize = 4000;
/// The largest play time, in seconds (100 000 h).
pub const MAX_PLAY_TIME: i64 = 360_000_000;
/// The latest last played: 2100-01-01.
pub const MAX_LAST_PLAYED: i64 = 4_102_444_800;
/// The largest play count.
pub const MAX_PLAY_COUNT: i64 = 1_000_000;

/// Notes as kept: `\r\n` folded to `\n`, other control characters
/// dropped, trimmed.
fn clean_notes(s: &str) -> String {
    s.replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Checks a value against its field's bounds (C7).
pub fn validate_play(field: PlayField, value: PlayValue) -> Result<PlayValue, PlayError> {
    let int_in = |v: &PlayValue, lo: i64, hi: i64| -> Result<PlayValue, PlayError> {
        match v.as_int() {
            Some(n) if (lo..=hi).contains(&n) => Ok(PlayValue::Int(n)),
            _ => Err(PlayError::BadValue),
        }
    };
    match field {
        PlayField::Status => match value {
            PlayValue::Status(s) => Ok(PlayValue::Status(s)),
            PlayValue::Text(t) => PlayStatus::parse(&t)
                .map(PlayValue::Status)
                .ok_or(PlayError::BadValue),
            PlayValue::Int(_) => Err(PlayError::BadValue),
        },
        PlayField::Rating => int_in(&value, 1, 5),
        PlayField::Notes => match value {
            PlayValue::Text(t) => {
                let t = clean_notes(&t);
                let n = t.chars().count();
                if n == 0 || n > MAX_NOTES_CHARS {
                    Err(PlayError::BadValue)
                } else {
                    Ok(PlayValue::Text(t))
                }
            }
            _ => Err(PlayError::BadValue),
        },
        PlayField::PlayTime => int_in(&value, 0, MAX_PLAY_TIME),
        PlayField::LastPlayed => int_in(&value, 0, MAX_LAST_PLAYED),
        PlayField::PlayCount => int_in(&value, 0, MAX_PLAY_COUNT),
    }
}

/// One stored value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayRow {
    pub field: PlayField,
    pub source: PlaySource,
    /// `None` only for a `user` row: «empty by choice».
    pub value: Option<PlayValue>,
    pub updated_at: i64,
}

/// The player state as shown (C8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedPlay {
    pub status: PlayStatus,
    /// `None` when nothing says anything (not played by default).
    pub status_source: Option<PlaySource>,
    pub rating: Option<(u8, PlaySource)>,
    pub notes: Option<(String, PlaySource)>,
    pub play_time: Option<(u64, PlaySource)>,
    pub last_played: Option<(i64, PlaySource)>,
    pub play_count: Option<(u32, PlaySource)>,
}

/// The person's row of `field`: `Some(Some(v))` a value, `Some(None)`
/// «empty by choice», `None` no row.
fn user_of(rows: &[PlayRow], field: PlayField) -> Option<Option<&PlayValue>> {
    rows.iter()
        .find(|r| r.field == field && r.source == PlaySource::User)
        .map(|r| r.value.as_ref())
}

/// The largest imported integer of `field` and its source (the first source
/// in [`PlaySource::ALL`] order on a tie). Never summed (C8, Q-C3).
fn largest(rows: &[PlayRow], field: PlayField) -> Option<(i64, PlaySource)> {
    let mut best: Option<(i64, PlaySource)> = None;
    for s in PlaySource::ALL.into_iter().skip(1) {
        for r in rows.iter().filter(|r| r.field == field && r.source == s) {
            if let Some(n) = r.value.as_ref().and_then(PlayValue::as_int) {
                if best.is_none_or(|(b, _)| n > b) {
                    best = Some((n, s));
                }
            }
        }
    }
    best
}

fn int_field(rows: &[PlayRow], field: PlayField) -> Option<(i64, PlaySource)> {
    match user_of(rows, field) {
        Some(v) => v.and_then(PlayValue::as_int).map(|n| (n, PlaySource::User)),
        None => largest(rows, field),
    }
}

/// Resolves one game's rows (C8): the person's row wins per field;
/// otherwise the latest last played, the largest play time and count;
/// the status is «played» on any evidence of play.
pub fn resolve_play(rows: &[PlayRow]) -> ResolvedPlay {
    let mut out = ResolvedPlay {
        rating: int_field(rows, PlayField::Rating)
            .and_then(|(n, s)| u8::try_from(n).ok().map(|n| (n, s))),
        play_time: int_field(rows, PlayField::PlayTime)
            .and_then(|(n, s)| u64::try_from(n).ok().map(|n| (n, s))),
        last_played: int_field(rows, PlayField::LastPlayed),
        play_count: int_field(rows, PlayField::PlayCount)
            .and_then(|(n, s)| u32::try_from(n).ok().map(|n| (n, s))),
        ..ResolvedPlay::default()
    };
    out.notes = match user_of(rows, PlayField::Notes) {
        Some(Some(PlayValue::Text(t))) => Some((t.clone(), PlaySource::User)),
        _ => None,
    };
    match user_of(rows, PlayField::Status) {
        Some(v) => {
            out.status = match v {
                Some(PlayValue::Status(s)) => *s,
                _ => PlayStatus::NotPlayed,
            };
            out.status_source = Some(PlaySource::User);
        }
        None => {
            let imported = PlaySource::ALL.into_iter().skip(1).find(|s| {
                rows.iter().any(|r| {
                    r.field == PlayField::Status
                        && r.source == *s
                        && matches!(
                            r.value,
                            Some(PlayValue::Status(
                                PlayStatus::Played | PlayStatus::Completed
                            ))
                        )
                })
            });
            let evidence = imported
                .or(out.last_played.map(|(_, s)| s))
                .or(out.play_time.filter(|(n, _)| *n > 0).map(|(_, s)| s))
                .or(out.play_count.filter(|(n, _)| *n > 0).map(|(_, s)| s));
            if let Some(s) = evidence {
                out.status = PlayStatus::Played;
                out.status_source = Some(s);
            }
        }
    }
    out
}

fn read_rows(
    st: &mut rusqlite::CachedStatement<'_>,
    params: impl rusqlite::Params,
) -> Result<Vec<(String, PlayRow)>, PlayError> {
    let rows = st
        .query_map(params, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(game, field, source, value, updated_at)| {
            let field = PlayField::parse(&field)?;
            let source = PlaySource::parse(&source)?;
            let value = match value {
                Some(json) => Some(PlayValue::from_json(
                    field,
                    &serde_json::from_str::<Value>(&json).ok()?,
                )?),
                None if source == PlaySource::User => None,
                None => return None,
            };
            Some((
                game,
                PlayRow {
                    field,
                    source,
                    value,
                    updated_at,
                },
            ))
        })
        .collect())
}

impl LibraryDb {
    /// Every stored player-state row of one game.
    pub fn play_rows(&self, game_id: &str) -> Result<Vec<PlayRow>, PlayError> {
        let mut st = self.conn.prepare_cached(
            "SELECT game_id, field, source, value, updated_at FROM game_play WHERE game_id = ?1",
        )?;
        Ok(read_rows(&mut st, [game_id])?
            .into_iter()
            .map(|(_, r)| r)
            .collect())
    }

    /// The resolved player state of every game that has rows.
    pub fn all_play(&self) -> Result<HashMap<String, ResolvedPlay>, PlayError> {
        let mut st = self
            .conn
            .prepare_cached("SELECT game_id, field, source, value, updated_at FROM game_play")?;
        let mut by_game: HashMap<String, Vec<PlayRow>> = HashMap::new();
        for (g, r) in read_rows(&mut st, [])? {
            by_game.entry(g).or_default().push(r);
        }
        Ok(by_game
            .into_iter()
            .map(|(g, rows)| (g, resolve_play(&rows)))
            .collect())
    }

    /// `unknown-game` unless the library has `game_id`.
    pub fn require_game(&self, game_id: &str) -> Result<(), PlayError> {
        let exists = self
            .conn
            .prepare_cached("SELECT 1 FROM games WHERE id = ?1")?
            .exists([game_id])?;
        if exists {
            Ok(())
        } else {
            Err(PlayError::UnknownGame(game_id.to_string()))
        }
    }

    /// The person's value of `field` («Editado por ti», C12); `None` writes
    /// «empty by choice», which hides the imported values. Refused for a
    /// game whose location is not connected (C13).
    pub fn set_user_play(
        &mut self,
        game_id: &str,
        field: PlayField,
        value: Option<PlayValue>,
        r: &dyn VolumeResolver,
        now: i64,
    ) -> Result<(), PlayError> {
        self.require_game(game_id)?;
        let value = value.map(|v| validate_play(field, v)).transpose()?;
        self.check_games_online(&[game_id.to_string()], r)?;
        let json = value.as_ref().map(serde_json::to_string).transpose()?;
        self.backup_daily()?;
        self.conn.execute(
            "INSERT INTO game_play (game_id, field, source, value, updated_at)
             VALUES (?1, ?2, 'user', ?3, ?4)
             ON CONFLICT (game_id, field, source) DO UPDATE SET value = excluded.value,
               updated_at = excluded.updated_at",
            params![game_id, field.as_str(), json, now],
        )?;
        Ok(())
    }

    /// «Volver a {fuente}»: drops the person's row of `field`.
    pub fn revert_user_play(
        &mut self,
        game_id: &str,
        field: PlayField,
        r: &dyn VolumeResolver,
    ) -> Result<(), PlayError> {
        self.require_game(game_id)?;
        self.check_games_online(&[game_id.to_string()], r)?;
        self.backup_daily()?;
        self.conn.execute(
            "DELETE FROM game_play WHERE game_id = ?1 AND field = ?2 AND source = 'user'",
            params![game_id, field.as_str()],
        )?;
        Ok(())
    }
}
