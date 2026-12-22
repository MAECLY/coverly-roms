//! A game's sheet as the app and the CLI show it (tanda B spec §7.2):
//! every field resolved with its origin, every external id kind, the kept
//! art and what each source said last. Read from the library database
//! only; IGDB values are passed in live.

use std::collections::BTreeMap;

use serde::Serialize;

use super::fields::FieldValue;
use super::resolve::{resolve, ResolvePrefs, ResolvedField};
use super::source::{FieldRow, GameIdKind, SourceId, SourceNote};
use super::store::ExtIdRow;
use super::FieldId;
use crate::library::{LibraryDb, LibraryDbError};
use crate::profiles::Media;

/// Another source's value of a field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AlternativeView {
    pub source: SourceId,
    pub value: FieldValue,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SheetFieldView {
    pub field: FieldId,
    pub qualifier: String,
    pub value: Option<FieldValue>,
    pub origin: Option<SourceId>,
    pub edited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<i64>,
    pub alternatives: Vec<AlternativeView>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

impl From<ResolvedField> for SheetFieldView {
    fn from(r: ResolvedField) -> Self {
        SheetFieldView {
            field: r.field,
            qualifier: r.qualifier,
            value: r.value,
            origin: r.origin,
            edited: r.edited,
            fetched_at: r.fetched_at,
            alternatives: r
                .alternatives
                .into_iter()
                .map(|(source, value)| AlternativeView { source, value })
                .collect(),
            live: r.live,
        }
    }
}

/// One external id kind: the person's value first, else the best source's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExtIdView {
    pub kind: GameIdKind,
    pub value: Option<String>,
    pub origin: Option<SourceId>,
    pub edited: bool,
    /// The provider has a public game page Coverly may open.
    pub link: bool,
}

/// A slot's chosen image kept by the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeptArtView {
    pub slot: Media,
    pub source: String,
    /// SteamGridDB asset id: the gallery marks the very candidate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<(u32, u32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Size of the kept file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub animated: bool,
    /// The bytes are in the library store (shown even with the disk away).
    pub stored: bool,
}

/// Everything of a sheet the database knows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SheetData {
    pub fields: Vec<SheetFieldView>,
    pub ext_ids: Vec<ExtIdView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gathered_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refreshed_at: Option<i64>,
    pub notes: BTreeMap<SourceId, SourceNote>,
    pub kept_art: Vec<KeptArtView>,
}

/// Whether `kind` has a public game page (spec §6.4): not the Microsoft
/// Store id.
pub fn has_page(kind: GameIdKind) -> bool {
    !matches!(kind, GameIdKind::Store)
}

/// Rank of a source's id: the user's first, then the sources that gave it.
fn id_rank(s: SourceId) -> usize {
    match s {
        SourceId::User => 0,
        SourceId::Screenscraper => 1,
        SourceId::Igdb => 2,
        _ => 3,
    }
}

/// One view per kind of §6.4, in kind order.
pub fn ext_id_views(rows: &[ExtIdRow]) -> Vec<ExtIdView> {
    GameIdKind::ALL
        .into_iter()
        .map(|kind| {
            let best = rows
                .iter()
                .filter(|r| r.kind == kind && (r.source == SourceId::User || r.value.is_some()))
                .min_by_key(|r| id_rank(r.source));
            ExtIdView {
                kind,
                value: best.and_then(|r| r.value.clone()),
                origin: best.map(|r| r.source),
                edited: best.is_some_and(|r| r.source == SourceId::User),
                link: has_page(kind) && best.is_some_and(|r| r.value.is_some()),
            }
        })
        .collect()
}

/// The sheet of `game_id` from the database, with `live` IGDB values.
pub fn sheet_data(
    db: &LibraryDb,
    game_id: &str,
    live: &[FieldRow],
    prefs: &ResolvePrefs,
) -> Result<SheetData, LibraryDbError> {
    let rows = db.game_fields(game_id)?;
    let state = db.sheet_state(game_id)?;
    Ok(SheetData {
        fields: resolve(&rows, live, prefs)
            .into_iter()
            .map(SheetFieldView::from)
            .collect(),
        ext_ids: ext_id_views(&db.ext_ids(game_id)?),
        gathered_at: state.gathered_at,
        refreshed_at: state.refreshed_at,
        notes: state.notes,
        kept_art: db
            .chosen_art(game_id)?
            .into_iter()
            .map(|a| KeptArtView {
                slot: a.slot,
                stored: a.sha1.is_some(),
                source: a.source,
                asset_id: a.asset_id,
                author: a.author,
                size: a.size,
                chosen_at: a.chosen_at,
                language: a.language,
                bytes: a.bytes,
                animated: a.animated,
            })
            .collect(),
    })
}

/// The fields only (a game outside the library: the offline gather shown,
/// nothing stored).
pub fn fields_of(
    gathered: &[FieldRow],
    live: &[FieldRow],
    prefs: &ResolvePrefs,
) -> Vec<SheetFieldView> {
    resolve(gathered, live, prefs)
        .into_iter()
        .map(SheetFieldView::from)
        .collect()
}
