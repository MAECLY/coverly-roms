//! Switch sheet rows from the titledb catalogue Coverly already keeps
//! (tanda B B8): title, publisher and release date. The reducer is not
//! widened; developer, players and ratings come from the GameTDB Switch
//! DAT.

use super::fields::{validate, FieldId, FieldValue, PartialDate};
use super::source::{FieldRow, SourceId};
use crate::catalog::CatalogTitle;
use crate::consoles::TitleSource;

/// The release qualifier of a titledb region code (`US` → `us`, a
/// European country → `eu`, `JP` → `jp`; else `''`).
fn release_qualifier(region: Option<&str>) -> &'static str {
    match region.map(str::trim) {
        Some("US") => "us",
        Some("JP") => "jp",
        Some("KR") => "kr",
        Some("AU") => "au",
        Some(
            "GB" | "DE" | "FR" | "ES" | "IT" | "NL" | "PT" | "BE" | "AT" | "CH" | "SE" | "DK"
            | "NO" | "FI" | "PL" | "CZ" | "IE" | "GR" | "RU",
        ) => "eu",
        _ => "",
    }
}

/// The rows (source `titledb`) of a catalogue entry. Entries that came
/// from the optional nlib fallback are not titledb's: none.
pub fn rows_from_catalog(t: &CatalogTitle, now: i64) -> Vec<FieldRow> {
    if t.source != TitleSource::Titledb {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
        if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
            out.push(FieldRow::new(field, q, SourceId::Titledb, v, now));
        }
    };
    push(
        FieldId::Title,
        "",
        Some(FieldValue::Text {
            text: t.name.clone(),
        }),
    );
    push(
        FieldId::Publisher,
        "",
        t.publisher
            .clone()
            .map(|p| FieldValue::List { items: vec![p] }),
    );
    push(
        FieldId::ReleaseDate,
        release_qualifier(t.region.as_deref()),
        t.release
            .as_deref()
            .and_then(PartialDate::parse)
            .map(|date| FieldValue::Date { date }),
    );
    out
}
