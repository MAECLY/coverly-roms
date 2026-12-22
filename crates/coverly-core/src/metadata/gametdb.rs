//! Sheet rows from the GameTDB DATs hosted by libretro-database (tanda B
//! B5): the four DATs identification already downloads (GameCube, Wii,
//! Wii U, PS3) plus 3DS, DS and Switch, fetched for sheets only. Matched
//! by the identity's DAT game name, else by serial. GameTDB's own lists
//! are read by [`super::gametdb_store`], only when the person turns them on.

use super::fields::{validate, FieldId, FieldValue};
use super::source::{FieldRow, SourceId};
use crate::cache::{Cache, CacheError};
use crate::identify::dat::{normalise_serial, serial_keys, DatGameMeta};
use crate::identify::names::Region;

/// System id → GameTDB DAT path in libretro-database.
pub const SHEET_DATS: &[(&str, &str)] = &[
    ("gamecube", "dat/Nintendo - GameCube.dat"),
    ("wii", "dat/Nintendo - Wii.dat"),
    ("wiiu", "dat/Nintendo - Wii U.dat"),
    ("ps3", "dat/Sony - PlayStation 3.dat"),
    ("3ds", "dat/Nintendo - Nintendo 3DS.dat"),
    ("nds", "dat/Nintendo - Nintendo DS.dat"),
    ("switch", "dat/Nintendo - Nintendo Switch.dat"),
];

/// The GameTDB DAT of `system_id`, when it has one.
pub fn sheet_dat(system_id: &str) -> Option<&'static str> {
    SHEET_DATS
        .iter()
        .find(|(s, _)| *s == system_id)
        .map(|(_, d)| *d)
}

/// The game of the system's GameTDB DAT and its facts: by `canonical`
/// (the identification DAT's game name) first, then by each serial
/// (every [`serial_keys`] form). Among games sharing a serial, the one
/// named `canonical` wins, else the first by name. No network: only
/// cached rows.
pub fn lookup_gametdb(
    cache: &Cache,
    system_id: &str,
    canonical: Option<&str>,
    serials: &[String],
) -> Result<Option<(String, DatGameMeta)>, CacheError> {
    let Some(dat) = sheet_dat(system_id) else {
        return Ok(None);
    };
    if let Some(name) = canonical {
        if let Some(meta) = cache.dat_game_meta(dat, name)? {
            return Ok(Some((name.to_string(), meta)));
        }
    }
    for raw in serials {
        let Some(serial) = normalise_serial(raw) else {
            continue;
        };
        for key in serial_keys(system_id, &serial) {
            let mut games: Vec<String> = cache
                .dat_by_serial(dat, &key)?
                .into_iter()
                .map(|r| r.game)
                .collect();
            games.sort();
            games.dedup();
            let pick = games
                .iter()
                .find(|g| Some(g.as_str()) == canonical)
                .or_else(|| games.first());
            if let Some(game) = pick {
                if let Some(meta) = cache.dat_game_meta(dat, game)? {
                    return Ok(Some((game.clone(), meta)));
                }
            }
        }
    }
    Ok(None)
}

/// The release qualifier (§6.1) of a DAT region (`Europe` → `eu`);
/// several or unknown regions → `''`.
pub fn release_qualifier(region: &str) -> &'static str {
    match region.trim() {
        "World" => "wor",
        "USA" => "us",
        "Europe" => "eu",
        "Japan" => "jp",
        "Korea" => "kr",
        "Australia" => "au",
        "Germany" => "de",
        "France" => "fr",
        "Spain" => "es",
        "Italy" => "it",
        "China" => "cn",
        "Taiwan" => "tw",
        "Russia" => "ru",
        "Brazil" => "br",
        "Canada" => "ca",
        _ => "",
    }
}

/// ISO 639-1 code of a language name as GameTDB writes it; `None` for a
/// name this table does not know (dropped, never guessed).
pub fn language_code(name: &str) -> Option<&'static str> {
    let name = name.trim();
    let base = name.split('(').next().unwrap_or(name).trim();
    Some(match base {
        "English" => "en",
        "Japanese" => "ja",
        "French" => "fr",
        "Spanish" => "es",
        "German" => "de",
        "Italian" => "it",
        "Korean" => "ko",
        "Chinese" => "zh",
        "Dutch" => "nl",
        "Portuguese" => "pt",
        "Russian" => "ru",
        "Danish" => "da",
        "Swedish" => "sv",
        "Norwegian" => "no",
        "Polish" => "pl",
        "Finnish" => "fi",
        "Turkish" => "tr",
        "Arabic" => "ar",
        "Czech" => "cs",
        "Greek" => "el",
        "Hungarian" => "hu",
        "Thai" => "th",
        "Slovak" => "sk",
        "Catalan" => "ca",
        "Hebrew" => "he",
        "Ukrainian" => "uk",
        _ => return None,
    })
}

/// The kebab name of a Coverly region (`usa`, `europe`).
pub fn region_name(r: Region) -> Option<String> {
    serde_json::to_value(r)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
}

/// A list value from `parts`, validated for `field`.
fn list(field: FieldId, parts: impl Iterator<Item = String>) -> Option<FieldValue> {
    validate(
        field,
        "",
        FieldValue::List {
            items: parts.collect(),
        },
    )
    .ok()
}

/// The sheet rows of one GameTDB game (source `gametdb`). Values that do
/// not fit their field are dropped.
pub fn rows_from_dat_meta(m: &DatGameMeta, now: i64) -> Vec<FieldRow> {
    let mut out = Vec::new();
    let mut push = |field: FieldId, q: &str, v: Option<FieldValue>| {
        if let Some(v) = v.and_then(|v| validate(field, q, v).ok()) {
            out.push(FieldRow::new(field, q, SourceId::Gametdb, v, now));
        }
    };
    let one = |s: &Option<String>| s.clone().map(|t| FieldValue::List { items: vec![t] });
    push(FieldId::Developer, "", one(&m.developer));
    push(FieldId::Publisher, "", one(&m.publisher));
    if let Some(date) = m.release {
        let q = m.region.as_deref().map_or("", release_qualifier);
        push(FieldId::ReleaseDate, q, Some(FieldValue::Date { date }));
    }
    push(
        FieldId::Players,
        "",
        m.users.map(|n| FieldValue::Players { min: 1, max: n }),
    );
    for (org, rating) in &m.ratings {
        push(
            FieldId::AgeRating,
            org,
            Some(FieldValue::Text {
                text: rating.clone(),
            }),
        );
    }
    push(
        FieldId::Genres,
        "",
        m.genre.as_deref().and_then(|g| {
            list(
                FieldId::Genres,
                g.split(['/', ',']).map(|p| p.trim().to_string()),
            )
        }),
    );
    push(
        FieldId::Language,
        "",
        m.language.as_deref().and_then(|l| {
            list(
                FieldId::Language,
                l.split(['/', ','])
                    .filter_map(language_code)
                    .map(str::to_string),
            )
        }),
    );
    push(
        FieldId::Region,
        "",
        m.region.as_deref().and_then(|r| {
            list(
                FieldId::Region,
                r.split(',')
                    .filter_map(Region::from_no_intro)
                    .filter_map(region_name),
            )
        }),
    );
    push(
        FieldId::Description,
        "en",
        m.description.clone().map(|text| FieldValue::Text { text }),
    );
    out
}
