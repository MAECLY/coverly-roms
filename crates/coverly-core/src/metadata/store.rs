//! The sheet's rows in the library DB (tanda B spec §6.5, §7.1): one row
//! per (game, field, qualifier, source), external ids, the gather state.
//! Every write takes the daily backup first and runs in one transaction;
//! a refresh replaces only its own source's rows and never `user` rows
//! (B2). IGDB values are never written (B10).

use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::fields::{FieldId, FieldValue};
use super::source::{FieldRow, GameIdKind, SourceId, SourceNote};
use crate::library::{LibraryDb, LibraryDbError};

/// One external id row. `value: None` only for `user`: «no id, do not
/// guess».
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExtIdRow {
    pub kind: GameIdKind,
    pub source: SourceId,
    pub value: Option<String>,
    pub updated_at: i64,
}

/// When the sheet was last gathered and what each source said.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetState {
    pub gathered_at: Option<i64>,
    pub refreshed_at: Option<i64>,
    pub notes: BTreeMap<SourceId, SourceNote>,
}

/// A game of the snapshot, as the sheet needs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameRow {
    pub id: String,
    pub root_id: String,
    pub system_id: String,
    pub title: String,
    pub rel_path: String,
    pub title_id: Option<String>,
    pub content_key: Option<String>,
    pub missing: bool,
}

const GAME_COLUMNS: &str =
    "id, root_id, system_id, title, rel_path, title_id, content_key, missing_since IS NOT NULL";

fn game_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GameRow> {
    Ok(GameRow {
        id: r.get(0)?,
        root_id: r.get(1)?,
        system_id: r.get(2)?,
        title: r.get(3)?,
        rel_path: r.get(4)?,
        title_id: r.get(5)?,
        content_key: r.get(6)?,
        missing: r.get(7)?,
    })
}

fn not_storable() -> LibraryDbError {
    LibraryDbError::Io("source not storable".into())
}

impl LibraryDb {
    /// Every stored row of `game_id`. Rows whose field, source or JSON this
    /// build cannot read are skipped, never fatal.
    pub fn game_fields(&self, game_id: &str) -> Result<Vec<FieldRow>, LibraryDbError> {
        let mut stmt = self.conn().prepare(
            "SELECT field, qualifier, source, value, fetched_at FROM game_fields
             WHERE game_id = ?1 ORDER BY field, qualifier, source",
        )?;
        let rows = stmt
            .query_map([game_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .filter_map(Result::ok)
            .filter_map(|(field, qualifier, source, value, fetched_at)| {
                let field = FieldId::parse(&field)?;
                let source = SourceId::parse(&source)?;
                let value = match value {
                    Some(json) => Some(serde_json::from_str::<FieldValue>(&json).ok()?),
                    None if source == SourceId::User => None,
                    None => return None,
                };
                Some(FieldRow {
                    field,
                    qualifier,
                    source,
                    value,
                    fetched_at,
                })
            })
            .collect();
        Ok(rows)
    }

    /// Replaces every row of `source` for `game_id` with `rows` (rows of
    /// another source, or without a value, are ignored). Refuses `user`
    /// and `igdb`.
    pub fn replace_source_fields(
        &mut self,
        game_id: &str,
        source: SourceId,
        rows: &[FieldRow],
        now: i64,
    ) -> Result<(), LibraryDbError> {
        if !source.storable() {
            return Err(not_storable());
        }
        self.backup_daily()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM game_fields WHERE game_id = ?1 AND source = ?2",
            params![game_id, source.as_str()],
        )?;
        for row in rows.iter().filter(|r| r.source == source) {
            let Some(value) = &row.value else { continue };
            tx.execute(
                "INSERT OR REPLACE INTO game_fields (game_id, field, qualifier, source, value, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    game_id,
                    row.field.as_str(),
                    row.qualifier,
                    source.as_str(),
                    serde_json::to_string(value)?,
                    if row.fetched_at > 0 { row.fetched_at } else { now }
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The person's own value for a field (`None` = «empty by choice»).
    /// The caller validates it first ([`super::validate`]).
    pub fn set_user_field(
        &mut self,
        game_id: &str,
        field: FieldId,
        qualifier: &str,
        value: Option<FieldValue>,
        now: i64,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        let json = value.as_ref().map(serde_json::to_string).transpose()?;
        self.conn().execute(
            "INSERT INTO game_fields (game_id, field, qualifier, source, value, fetched_at)
             VALUES (?1, ?2, ?3, 'user', ?4, ?5)
             ON CONFLICT (game_id, field, qualifier, source)
             DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
            params![game_id, field.as_str(), qualifier, json, now],
        )?;
        Ok(())
    }

    /// Deletes the person's own value; `false` when there was none.
    pub fn revert_user_field(
        &mut self,
        game_id: &str,
        field: FieldId,
        qualifier: &str,
    ) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "DELETE FROM game_fields WHERE game_id = ?1 AND field = ?2 AND qualifier = ?3 AND source = 'user'",
            params![game_id, field.as_str(), qualifier],
        )?;
        Ok(n > 0)
    }

    /// Every external id row of `game_id` (unknown kinds skipped).
    pub fn ext_ids(&self, game_id: &str) -> Result<Vec<ExtIdRow>, LibraryDbError> {
        let mut stmt = self.conn().prepare(
            "SELECT kind, source, value, updated_at FROM game_ext_ids WHERE game_id = ?1
             ORDER BY kind, source",
        )?;
        let rows = stmt
            .query_map([game_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .filter_map(Result::ok)
            .filter_map(|(kind, source, value, updated_at)| {
                Some(ExtIdRow {
                    kind: GameIdKind::parse(&kind)?,
                    source: SourceId::parse(&source)?,
                    value,
                    updated_at,
                })
            })
            .collect();
        Ok(rows)
    }

    /// Replaces the ids `source` found for `game_id` (invalid ids
    /// dropped). `igdb` may store ids (identifiers, not content, B10);
    /// `user` is refused.
    pub fn replace_source_ext_ids(
        &mut self,
        game_id: &str,
        source: SourceId,
        ids: &[(GameIdKind, String)],
        now: i64,
    ) -> Result<(), LibraryDbError> {
        if source == SourceId::User {
            return Err(not_storable());
        }
        self.backup_daily()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM game_ext_ids WHERE game_id = ?1 AND source = ?2",
            params![game_id, source.as_str()],
        )?;
        for (kind, raw) in ids {
            let Some(value) = kind.validate(raw) else {
                continue;
            };
            tx.execute(
                "INSERT OR REPLACE INTO game_ext_ids (game_id, kind, source, value, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![game_id, kind.as_str(), source.as_str(), value, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The person's own id of `kind` (`None` = «no id»). The caller
    /// validates it first ([`GameIdKind::validate`]).
    pub fn set_user_ext_id(
        &mut self,
        game_id: &str,
        kind: GameIdKind,
        value: Option<String>,
        now: i64,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        self.conn().execute(
            "INSERT INTO game_ext_ids (game_id, kind, source, value, updated_at)
             VALUES (?1, ?2, 'user', ?3, ?4)
             ON CONFLICT (game_id, kind, source)
             DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![game_id, kind.as_str(), value, now],
        )?;
        Ok(())
    }

    /// Deletes the person's own id of `kind`; `false` when there was none.
    pub fn revert_user_ext_id(
        &mut self,
        game_id: &str,
        kind: GameIdKind,
    ) -> Result<bool, LibraryDbError> {
        self.backup_daily()?;
        let n = self.conn().execute(
            "DELETE FROM game_ext_ids WHERE game_id = ?1 AND kind = ?2 AND source = 'user'",
            params![game_id, kind.as_str()],
        )?;
        Ok(n > 0)
    }

    /// The gather state of `game_id` (default when never gathered).
    pub fn sheet_state(&self, game_id: &str) -> Result<SheetState, LibraryDbError> {
        let row: Option<(Option<i64>, Option<i64>, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT gathered_at, refreshed_at, refresh_note FROM game_sheet_state WHERE game_id = ?1",
                [game_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((gathered_at, refreshed_at, note)) = row else {
            return Ok(SheetState::default());
        };
        Ok(SheetState {
            gathered_at,
            refreshed_at,
            notes: note
                .and_then(|n| serde_json::from_str(&n).ok())
                .unwrap_or_default(),
        })
    }

    pub fn set_sheet_state(
        &mut self,
        game_id: &str,
        state: &SheetState,
    ) -> Result<(), LibraryDbError> {
        self.backup_daily()?;
        let note = serde_json::to_string(&state.notes)?;
        self.conn().execute(
            "INSERT INTO game_sheet_state (game_id, gathered_at, refreshed_at, refresh_note)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (game_id) DO UPDATE SET gathered_at = excluded.gathered_at,
                refreshed_at = excluded.refreshed_at, refresh_note = excluded.refresh_note",
            params![game_id, state.gathered_at, state.refreshed_at, note],
        )?;
        Ok(())
    }

    /// The game whose primary path in root `root_id` is `rel_path`, present
    /// or missing. Exact first; on Windows also ignoring ASCII case.
    pub fn game_by_location_path(
        &self,
        root_id: &str,
        rel_path: &str,
    ) -> Result<Option<GameRow>, LibraryDbError> {
        let exact = self
            .conn()
            .query_row(
                &format!("SELECT {GAME_COLUMNS} FROM games WHERE root_id = ?1 AND rel_path = ?2"),
                params![root_id, rel_path],
                game_row,
            )
            .optional()?;
        if exact.is_some() || !cfg!(windows) {
            return Ok(exact);
        }
        Ok(self
            .conn()
            .query_row(
                &format!(
                    "SELECT {GAME_COLUMNS} FROM games WHERE root_id = ?1 AND rel_path = ?2 COLLATE NOCASE
                     ORDER BY id LIMIT 1"
                ),
                params![root_id, rel_path],
                game_row,
            )
            .optional()?)
    }

    /// The game `id`, present or missing.
    pub fn game(&self, id: &str) -> Result<Option<GameRow>, LibraryDbError> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {GAME_COLUMNS} FROM games WHERE id = ?1"),
                [id],
                game_row,
            )
            .optional()?)
    }
}
