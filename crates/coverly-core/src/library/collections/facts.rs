//! Sheet facts for smart collection rules (tanda 3.3 spec K5): genre,
//! year, players and language of every game that has sheet rows, resolved
//! the way the sheet shows them. No gathering is triggered here (B4).
//! Tanda C (C15) adds each game's tag ids, resolved variant labels and
//! resolved player state.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;

use crate::library::integrity::is_stale;
use crate::library::play::ResolvedPlay;
use crate::library::variants::{resolve_variants, scan_variants};
use crate::library::{LibraryDb, LibraryDbError};
use crate::metadata::{resolve, FieldId, FieldRow, FieldValue, ResolvePrefs, SourceId};

/// What a rule can read from one game's sheet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GameFacts {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(rename = "players", skip_serializing_if = "Option::is_none")]
    pub players_max: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    /// Tag ids (tanda C).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Resolved variant keys.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    /// Resolved player state, when the game has any row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play: Option<PlayFacts>,
    /// RetroAchievements state, when the game was ever resolved (tanda D).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ra: Option<RaFacts>,
    /// Dump status and file marks, when known (tanda D).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity: Option<IntegrityFacts>,
}

/// What a rule or a filter reads of a game's achievements (tanda D T11).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RaFacts {
    /// [`crate::library::achievements::RaState`] wire value.
    pub state: String,
    /// Has achievements and some are still to earn.
    pub pending: bool,
    /// Has achievements and every one is earned.
    pub complete: bool,
}

impl RaFacts {
    /// The rule values (`ACHIEVEMENT_VALUES`) that hold.
    pub fn values(&self) -> Vec<String> {
        let mut out: Vec<&str> = match self.state.as_str() {
            "has-achievements" => vec!["has"],
            "unsupported-version" => vec!["unsupported-version"],
            "not-hashed" => vec!["unchecked"],
            // Known to RetroAchievements without achievements, or a system
            // or format it does not cover.
            _ => vec!["none"],
        };
        if self.pending {
            out.push("pending");
        }
        if self.complete {
            out.push("complete");
        }
        out.into_iter().map(str::to_string).collect()
    }
}

/// What a rule or a filter reads of a game's dump status (tanda D T11).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct IntegrityFacts {
    /// `good` / `bad` / `unknown`; absent when never checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The stored check no longer speaks for the files.
    pub stale: bool,
    pub missing: usize,
    pub changed: usize,
}

impl IntegrityFacts {
    /// The rule values (`INTEGRITY_VALUES`) that hold.
    pub fn values(&self) -> Vec<String> {
        let mut out: Vec<String> = match (&self.status, self.stale) {
            (Some(s), false) => vec![s.clone()],
            _ => vec!["unchecked".to_string()],
        };
        if self.missing > 0 {
            out.push("missing".into());
        }
        if self.changed > 0 {
            out.push("changed".into());
        }
        out
    }
}

/// What a rule, a filter, a sort or the Vitrina reads of a game's player
/// state (tanda C C15).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PlayFacts {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_played: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_time: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<u32>,
}

impl PlayFacts {
    pub fn of(r: &ResolvedPlay) -> PlayFacts {
        PlayFacts {
            status: r.status.as_str().to_string(),
            rating: r.rating.map(|(v, _)| v),
            last_played: r.last_played.map(|(v, _)| v),
            play_time: r.play_time.map(|(v, _)| v),
            play_count: r.play_count.map(|(v, _)| v),
        }
    }
}

impl GameFacts {
    fn is_empty(&self) -> bool {
        self.genres.is_empty()
            && self.year.is_none()
            && self.players_max.is_none()
            && self.languages.is_empty()
            && self.tags.is_empty()
            && self.variants.is_empty()
            && self.play.is_none()
            && self.ra.is_none()
            && self.integrity.is_none()
    }
}

fn io<E: std::fmt::Display>(e: E) -> LibraryDbError {
    LibraryDbError::Io(e.to_string())
}

/// `(rel_path, size, mtime_ns, changed_at)` of one file row.
type FileStamp = (String, u64, i64, Option<i64>);

const FIELDS: [FieldId; 4] = [
    FieldId::Genres,
    FieldId::ReleaseDate,
    FieldId::Players,
    FieldId::Language,
];

impl LibraryDb {
    /// It changes when what [`LibraryDb::game_facts`] answers may have
    /// changed without a read of a location: a tag, a state, a sheet. It is
    /// worth something only while the app is open.
    pub fn facts_mark(&self) -> Result<u64, LibraryDbError> {
        let mut hash = DefaultHasher::new();
        for sql in [
            // What a person changes by hand, whole: twice in a second counts.
            "SELECT game_id, tag_id, '' FROM game_tags ORDER BY game_id, tag_id",
            "SELECT game_id || field || source, value, updated_at FROM game_play
              ORDER BY game_id, field, source",
            "SELECT game_id, source, value FROM game_variants ORDER BY game_id, source",
            "SELECT count(*), total(fetched_at), total(length(value)) FROM game_fields
              WHERE field IN ('genres', 'release-date', 'players', 'language')",
            "SELECT count(*), total(checked_at), max(checked_at) FROM game_integrity",
            "SELECT count(*), total(resolved_at), total(progress_at) FROM game_achievements",
        ] {
            let mut query = self.conn.prepare_cached(sql)?;
            let mut rows = query.query([])?;
            while let Some(r) = rows.next()? {
                for i in 0..3 {
                    let value: rusqlite::types::Value = r.get(i)?;
                    format!("{value:?}").hash(&mut hash);
                }
            }
            sql.hash(&mut hash);
        }
        Ok(hash.finish())
    }

    /// The facts of every game with sheet rows for the four rule fields,
    /// by game id. A game whose resolved values are all empty is absent.
    pub fn game_facts(
        &self,
        prefs: &ResolvePrefs,
    ) -> Result<BTreeMap<String, GameFacts>, LibraryDbError> {
        let mut st = self.conn.prepare(
            "SELECT game_id, field, qualifier, source, value, fetched_at FROM game_fields
             WHERE field IN ('genres', 'release-date', 'players', 'language')
             ORDER BY game_id",
        )?;
        let mut by_game: BTreeMap<String, Vec<FieldRow>> = BTreeMap::new();
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for (game, field, qualifier, source, value, fetched_at) in rows.flatten() {
            let (Some(field), Some(source)) = (FieldId::parse(&field), SourceId::parse(&source))
            else {
                continue;
            };
            let value = match value {
                Some(json) => match serde_json::from_str::<FieldValue>(&json) {
                    Ok(v) => Some(v),
                    Err(_) => continue,
                },
                None if source == SourceId::User => None,
                None => continue,
            };
            by_game.entry(game).or_default().push(FieldRow {
                field,
                qualifier,
                source,
                value,
                fetched_at,
            });
        }
        let mut out: BTreeMap<String, GameFacts> = BTreeMap::new();
        for (game, rows) in by_game {
            let mut facts = GameFacts::default();
            for r in resolve(&rows, &[], prefs) {
                if !FIELDS.contains(&r.field) {
                    continue;
                }
                match (r.field, r.value) {
                    (FieldId::Genres, Some(FieldValue::List { items })) => facts.genres = items,
                    (FieldId::Language, Some(FieldValue::List { items })) => {
                        facts.languages = items
                    }
                    (FieldId::Players, Some(FieldValue::Players { max, .. })) => {
                        facts.players_max = Some(max)
                    }
                    (FieldId::ReleaseDate, Some(FieldValue::Date { date })) => {
                        let y = i32::from(date.year);
                        facts.year = Some(facts.year.map_or(y, |old| old.min(y)));
                    }
                    _ => {}
                }
            }
            if !facts.is_empty() {
                out.insert(game, facts);
            }
        }
        // Tanda C: tags, variants (the scan's for every game) and play.
        let tags = self.game_tags().map_err(io)?;
        let mut variant_rows = self.all_variant_rows().map_err(io)?;
        let play = self.all_play().map_err(io)?;
        let mut st = self
            .conn
            .prepare_cached("SELECT id, rel_path, kind FROM games")?;
        let games = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, rel, kind) in games {
            let rows = variant_rows.remove(&id).unwrap_or_default();
            let (variants, _) = resolve_variants(&rows, &scan_variants(&rel, &kind));
            let mut extra = GameFacts {
                tags: tags.get(&id).cloned().unwrap_or_default(),
                variants: variants.iter().map(|v| v.as_str().to_string()).collect(),
                play: play.get(&id).map(PlayFacts::of),
                ..GameFacts::default()
            };
            if extra.is_empty() {
                continue;
            }
            let entry = out.entry(id).or_default();
            entry.tags = std::mem::take(&mut extra.tags);
            entry.variants = std::mem::take(&mut extra.variants);
            entry.play = extra.play;
        }
        // Tanda D: achievements and integrity.
        for (id, row) in self.all_achievements()? {
            out.entry(id).or_default().ra = Some(RaFacts {
                state: row
                    .state
                    .map(|s| s.as_str())
                    .unwrap_or("not-hashed")
                    .to_string(),
                pending: row.pending(),
                complete: row.complete(),
            });
        }
        let checks = self.all_integrity()?;
        let marks = self.file_marks()?;
        let mut files: HashMap<String, Vec<FileStamp>> = HashMap::new();
        if !checks.is_empty() {
            let mut st = self.conn.prepare(
                // As the check's stamp: the files that are there.
                "SELECT game_id, rel_path, size, mtime_ns, changed_at FROM files
                     WHERE missing_since IS NULL",
            )?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            })?;
            for (g, rel, size, mtime, changed) in rows.flatten() {
                files
                    .entry(g)
                    .or_default()
                    .push((rel, size.max(0) as u64, mtime, changed));
            }
        }
        let ids: BTreeSet<&String> = checks.keys().chain(marks.keys()).collect();
        for id in ids {
            let check = checks.get(id);
            let (missing, changed) = marks.get(id).copied().unwrap_or((0, 0));
            let stale =
                check.is_some_and(|c| is_stale(c, files.get(id).map(Vec::as_slice).unwrap_or(&[])));
            out.entry(id.clone()).or_default().integrity = Some(IntegrityFacts {
                status: check.map(|c| c.verdict.status.as_str().to_string()),
                stale,
                missing,
                changed,
            });
        }
        Ok(out)
    }
}
