//! The value a sheet shows for each field: the person's own row first,
//! always; then the first source with a value in the field's fixed order
//! (tanda B spec §6.3, B1, B2). Every other source's value stays
//! available as an alternative, so «Volver a GameTDB» needs no refetch.

use std::collections::BTreeMap;

use serde::Serialize;

use super::fields::{FieldId, FieldValue};
use super::source::{FieldRow, SourceId};

use SourceId::{Gametdb, Igdb, Libretro, Nointro, Scan, Screenscraper, Titledb, Wikidata, X360db};

/// The sources of `field`, best first, after `user` (§6.3). Code, not a
/// setting, in tanda B (Q-B6).
pub fn priority(field: FieldId) -> &'static [SourceId] {
    match field {
        FieldId::Title => &[
            Nointro,
            Screenscraper,
            Titledb,
            Gametdb,
            Wikidata,
            X360db,
            Scan,
        ],
        FieldId::SortTitle => &[],
        FieldId::Description => &[Screenscraper, Gametdb, Igdb],
        FieldId::Developer | FieldId::Publisher => &[
            Gametdb,
            Libretro,
            Screenscraper,
            Titledb,
            Wikidata,
            X360db,
            Igdb,
        ],
        FieldId::ReleaseDate => &[Screenscraper, Titledb, Gametdb, Wikidata, Igdb, Libretro],
        FieldId::Genres => &[Screenscraper, Libretro, Gametdb, X360db, Igdb],
        FieldId::Players => &[Screenscraper, Libretro, Gametdb, Igdb],
        FieldId::Rating => &[Screenscraper, Igdb],
        FieldId::AgeRating => &[Gametdb, Screenscraper, Igdb, Libretro],
        FieldId::Series => &[Screenscraper, Libretro, Igdb],
        FieldId::Region => &[Screenscraper, Gametdb, Scan],
        FieldId::Language => &[Screenscraper, Gametdb],
    }
}

/// What the person prefers, for the fields that have one value per
/// language or region.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvePrefs {
    /// The UI language (`es`, `en`).
    pub ui_lang: String,
    /// Release regions in the person's order (`eu`, `us`…).
    pub regions: Vec<String>,
}

/// One field + qualifier as the sheet shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResolvedField {
    pub field: FieldId,
    pub qualifier: String,
    pub value: Option<FieldValue>,
    pub origin: Option<SourceId>,
    /// The value is the person's own (B2).
    pub edited: bool,
    pub fetched_at: Option<i64>,
    /// Every other source's value, best first.
    pub alternatives: Vec<(SourceId, FieldValue)>,
    /// The value is an IGDB value shown live, not stored (B10).
    pub live: bool,
}

/// Rank of `source` for `field`: listed sources by their order, then any
/// other source (never lost), `user` before all.
fn rank(field: FieldId, source: SourceId) -> usize {
    if source == SourceId::User {
        return 0;
    }
    priority(field)
        .iter()
        .position(|s| *s == source)
        .map_or(100 + source as usize, |p| p + 1)
}

/// Resolves stored `rows` plus `live` rows (IGDB) into one entry per
/// (field, qualifier) present, and one empty entry (qualifier `''`) per
/// field that has no row at all. Ordered like [`FieldId::ALL`], then by
/// qualifier; release dates go in the person's region order, one they
/// wrote themselves first.
pub fn resolve(rows: &[FieldRow], live: &[FieldRow], prefs: &ResolvePrefs) -> Vec<ResolvedField> {
    let mut groups: BTreeMap<(FieldId, String), Vec<(&FieldRow, bool)>> = BTreeMap::new();
    for r in rows {
        groups
            .entry((r.field, r.qualifier.clone()))
            .or_default()
            .push((r, false));
    }
    for r in live.iter().filter(|r| r.source != SourceId::User) {
        groups
            .entry((r.field, r.qualifier.clone()))
            .or_default()
            .push((r, true));
    }
    let mut out = Vec::new();
    for field in FieldId::ALL {
        let mut any = false;
        let first = out.len();
        for ((f, q), members) in groups.range_mut((field, String::new())..) {
            if *f != field {
                break;
            }
            any = true;
            members.sort_by_key(|(r, is_live)| (rank(field, r.source), *is_live));
            out.push(pick(field, q, members));
        }
        if field == FieldId::ReleaseDate {
            out[first..]
                .sort_by_key(|f: &ResolvedField| (!f.edited, release_rank(prefs, &f.qualifier)));
        }
        if !any {
            out.push(ResolvedField {
                field,
                qualifier: String::new(),
                value: None,
                origin: None,
                edited: false,
                fetched_at: None,
                alternatives: Vec::new(),
                live: false,
            });
        }
    }
    out
}

/// The shown value of one sorted group.
fn pick(field: FieldId, qualifier: &str, members: &[(&FieldRow, bool)]) -> ResolvedField {
    let user = members.iter().find(|(r, _)| r.source == SourceId::User);
    let chosen = user.or_else(|| members.iter().find(|(r, _)| r.value.is_some()));
    let alternatives = members
        .iter()
        .filter(|(r, _)| r.source != SourceId::User)
        .filter(|(r, l)| chosen.is_none_or(|(c, cl)| !(c.source == r.source && cl == l)))
        .filter_map(|(r, _)| r.value.clone().map(|v| (r.source, v)))
        .collect();
    ResolvedField {
        field,
        qualifier: qualifier.to_string(),
        value: chosen.and_then(|(r, _)| r.value.clone()),
        origin: chosen.map(|(r, _)| r.source),
        edited: user.is_some(),
        fetched_at: chosen.map(|(r, _)| r.fetched_at),
        alternatives,
        live: chosen.is_some_and(|(_, l)| *l),
    }
}

/// The qualifiers of `field` that have a value, in output order.
fn present(resolved: &[ResolvedField], field: FieldId) -> Vec<&str> {
    resolved
        .iter()
        .filter(|f| f.field == field && f.value.is_some())
        .map(|f| f.qualifier.as_str())
        .collect()
}

/// The description language the sheet shows first: the UI language, then
/// English, then any.
pub fn pick_description(resolved: &[ResolvedField], prefs: &ResolvePrefs) -> Option<String> {
    let langs = present(resolved, FieldId::Description);
    [prefs.ui_lang.as_str(), "en"]
        .iter()
        .find_map(|want| langs.iter().find(|l| *l == want))
        .or_else(|| langs.first())
        .map(|s| s.to_string())
}

/// Place of a release region: the person's regions, then `wor`, `us`,
/// `eu`, `jp`, then unknown, then any.
fn release_rank(prefs: &ResolvePrefs, region: &str) -> usize {
    prefs
        .regions
        .iter()
        .map(String::as_str)
        .chain(["wor", "us", "eu", "jp", ""])
        .position(|r| r == region)
        .unwrap_or(usize::MAX)
}

/// The release region the sheet shows first.
pub fn pick_release(resolved: &[ResolvedField], prefs: &ResolvePrefs) -> Option<String> {
    present(resolved, FieldId::ReleaseDate)
        .into_iter()
        .min_by_key(|r| release_rank(prefs, r))
        .map(str::to_string)
}
