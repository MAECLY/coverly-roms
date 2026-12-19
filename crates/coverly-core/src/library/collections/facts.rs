//! Sheet facts for smart collection rules (tanda 3.3 spec K5): genre,
//! year, players and language of every game that has sheet rows, resolved
//! the way the sheet shows them. No gathering is triggered here (B4).

use std::collections::BTreeMap;

use serde::Serialize;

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
}

impl GameFacts {
    fn is_empty(&self) -> bool {
        self.genres.is_empty()
            && self.year.is_none()
            && self.players_max.is_none()
            && self.languages.is_empty()
    }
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
        let mut out = BTreeMap::new();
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
        Ok(out)
    }
}
