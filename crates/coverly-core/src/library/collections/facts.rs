//! Sheet facts for smart collection rules (tanda 3.3 spec K5): genre,
//! year, players and language of every game that has sheet rows, resolved
//! the way the sheet shows them. No gathering is triggered here (B4).
//! Tanda C (C15) adds each game's tag ids, resolved variant labels and
//! resolved player state.

use std::collections::BTreeMap;

use serde::Serialize;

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
    }
}

fn io<E: std::fmt::Display>(e: E) -> LibraryDbError {
    LibraryDbError::Io(e.to_string())
}

const FIELDS: [FieldId; 4] = [
    FieldId::Genres,
    FieldId::ReleaseDate,
    FieldId::Players,
    FieldId::Language,
];

impl LibraryDb {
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
        Ok(out)
    }
}
