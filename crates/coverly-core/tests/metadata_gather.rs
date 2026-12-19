//! Sheet rows from the data Coverly already has, and the gather that puts
//! them together (tanda B spec B4, B5, B8, §6.3).

use coverly_core::cache::Cache;
use coverly_core::identify::dat::parse_clrmamepro;
use coverly_core::metadata::gametdb::{lookup_gametdb, rows_from_dat_meta, sheet_dat};
use coverly_core::metadata::{FieldId, FieldRow, FieldValue, PartialDate, SourceId};

fn fixture_dat(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/dat")
            .join(name),
    )
    .unwrap()
}

/// Three 3DS games as the GameTDB DAT at libretro-database master
/// (2026-12-19) writes them; two share a serial on purpose.
const DAT_3DS: &str = r#"clrmamepro ( name "Nintendo - Nintendo 3DS" )
game (
	name "100% Pascal Sensei: Kanpeki Paint Bombers (Japan)"
	serial "BP4J"
	publisher "Konami"
	releaseyear 2017
	releasemonth 7
	releaseday 13
	users 1
	region "Japan"
	language "Japanese"
	rom ( name "100% Pascal Sensei: Kanpeki Paint Bombers (Japan).3ds" size 536870912 crc 7D831164 serial "BP4J" )
)
game (
	name "Shared Serial (Europe)"
	serial "SHRP"
	publisher "B Publisher"
	region "Europe"
	rom ( name "b.3ds" size 1 crc 00000002 serial "SHRP" )
)
game (
	name "Another Shared (Europe)"
	serial "SHRP"
	publisher "A Publisher"
	region "Europe"
	rom ( name "a.3ds" size 1 crc 00000003 serial "SHRP" )
)
"#;

fn value(rows: &[FieldRow], field: FieldId, q: &str) -> Option<FieldValue> {
    rows.iter()
        .find(|r| r.field == field && r.qualifier == q)
        .and_then(|r| r.value.clone())
}

fn list(items: &[&str]) -> FieldValue {
    FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn rows_from_meta_maps_every_field() {
    let games = parse_clrmamepro(&fixture_dat("gametdb-wiiu-meta.dat")).unwrap();
    let g = games
        .iter()
        .find(|g| g.name == "007 Legends (Europe)")
        .unwrap();
    let rows = rows_from_dat_meta(&g.meta, 50);
    assert!(rows
        .iter()
        .all(|r| r.source == SourceId::Gametdb && r.fetched_at == 50));
    assert_eq!(
        value(&rows, FieldId::Developer, ""),
        Some(list(&["Eurocom"]))
    );
    assert_eq!(
        value(&rows, FieldId::Publisher, ""),
        Some(list(&["Activision"]))
    );
    assert_eq!(
        value(&rows, FieldId::ReleaseDate, "eu"),
        Some(FieldValue::Date {
            date: PartialDate::parse("2012-12-21").unwrap()
        })
    );
    assert_eq!(
        value(&rows, FieldId::Players, ""),
        Some(FieldValue::Players { min: 1, max: 4 })
    );
    assert_eq!(
        value(&rows, FieldId::AgeRating, "pegi"),
        Some(FieldValue::Text { text: "16".into() })
    );
    assert_eq!(value(&rows, FieldId::Genres, ""), Some(list(&["Action"])));
    assert_eq!(
        value(&rows, FieldId::Language, ""),
        Some(list(&["en", "fr", "de"]))
    );
    assert_eq!(value(&rows, FieldId::Region, ""), Some(list(&["europe"])));
    assert!(matches!(
        value(&rows, FieldId::Description, "en"),
        Some(FieldValue::Text { text }) if text.starts_with("James Bond")
    ));

    // The hostile game keeps only what fits; unknown languages and empty
    // genre parts are dropped.
    let h = games
        .iter()
        .find(|g| g.name == "Hostile Game (Europe)")
        .unwrap();
    let rows = rows_from_dat_meta(&h.meta, 50);
    assert_eq!(value(&rows, FieldId::Language, ""), Some(list(&["en"])));
    assert_eq!(
        value(&rows, FieldId::Genres, ""),
        Some(list(&["Action", "Puzzle"]))
    );
    assert_eq!(value(&rows, FieldId::Players, ""), None);
    assert_eq!(value(&rows, FieldId::ReleaseDate, "eu"), None);
}

#[test]
fn serial_lookup_finds_3ds_game() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("3ds").unwrap();
    cache
        .replace_dat_games(dat, &parse_clrmamepro(DAT_3DS).unwrap())
        .unwrap();
    let (game, meta) = lookup_gametdb(&cache, "3ds", None, &["bp4j".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "100% Pascal Sensei: Kanpeki Paint Bombers (Japan)");
    assert_eq!(meta.publisher.as_deref(), Some("Konami"));
    let rows = rows_from_dat_meta(&meta, 1);
    assert!(value(&rows, FieldId::ReleaseDate, "jp").is_some());
    assert!(lookup_gametdb(&cache, "3ds", None, &["ZZZZ".into()])
        .unwrap()
        .is_none());
    assert!(lookup_gametdb(&cache, "snes", None, &["BP4J".into()])
        .unwrap()
        .is_none());
}

#[test]
fn canonical_wins_over_serial_tie() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("3ds").unwrap();
    cache
        .replace_dat_games(dat, &parse_clrmamepro(DAT_3DS).unwrap())
        .unwrap();
    // Without a canonical name: first by name.
    let (game, _) = lookup_gametdb(&cache, "3ds", None, &["SHRP".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "Another Shared (Europe)");
    // The identity's name wins the tie.
    let (game, meta) = lookup_gametdb(
        &cache,
        "3ds",
        Some("Shared Serial (Europe)"),
        &["SHRP".into()],
    )
    .unwrap()
    .unwrap();
    assert_eq!(game, "Shared Serial (Europe)");
    assert_eq!(meta.publisher.as_deref(), Some("B Publisher"));
}

#[test]
fn wii_id6_finds_its_game_by_id4_too() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("wiiu").unwrap();
    cache
        .replace_dat_games(
            dat,
            &parse_clrmamepro(&fixture_dat("gametdb-wiiu-meta.dat")).unwrap(),
        )
        .unwrap();
    let (game, _) = lookup_gametdb(&cache, "wiiu", None, &["ASVE52".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "007 Legends (USA)");
}
