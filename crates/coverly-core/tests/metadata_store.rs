//! The sheet's rows in the library DB (tanda B spec §6.5, B1, B2, B10,
//! B12): refreshes never touch the person's rows, IGDB values are never
//! stored, rows follow their game.

use coverly_core::library::LibraryDb;
use coverly_core::metadata::store::SheetState;
use coverly_core::metadata::{FieldId, FieldRow, FieldValue, GameIdKind, SourceId, SourceNote};

fn db_with_games() -> (tempfile::TempDir, LibraryDb) {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO libraries VALUES ('lib', 'B', 'coverly-library', 1, 1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
               VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/x', 1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at, missing_since)
               VALUES ('g1', 'r1', 'gamecube', 'Metroid Prime', 'GC/Metroid Prime.iso', 'base', 1, 1, NULL),
                      ('g2', 'r1', 'gamecube', 'Gone', 'GC/Gone.iso', 'base', 1, 1, 7);",
        )
        .unwrap();
    (dir, db)
}

fn list(items: &[&str]) -> FieldValue {
    FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

fn row(field: FieldId, source: SourceId, v: FieldValue) -> FieldRow {
    FieldRow::new(field, "", source, v, 10)
}

#[test]
fn replace_source_fields_never_touches_user_rows() {
    let (_d, mut db) = db_with_games();
    db.set_user_field("g1", FieldId::Developer, "", Some(list(&["Retro"])), 5)
        .unwrap();
    db.replace_source_fields(
        "g1",
        SourceId::Gametdb,
        &[row(
            FieldId::Developer,
            SourceId::Gametdb,
            list(&["Retro Studios"]),
        )],
        10,
    )
    .unwrap();
    db.replace_source_fields(
        "g1",
        SourceId::Gametdb,
        &[row(
            FieldId::Publisher,
            SourceId::Gametdb,
            list(&["Nintendo"]),
        )],
        11,
    )
    .unwrap();
    let rows = db.game_fields("g1").unwrap();
    let user: Vec<_> = rows.iter().filter(|r| r.source == SourceId::User).collect();
    assert_eq!(user.len(), 1);
    assert_eq!(user[0].value, Some(list(&["Retro"])));
    let gametdb: Vec<_> = rows
        .iter()
        .filter(|r| r.source == SourceId::Gametdb)
        .collect();
    assert_eq!(gametdb.len(), 1);
    assert_eq!(gametdb[0].field, FieldId::Publisher);
}

#[test]
fn replace_replaces_only_that_source() {
    let (_d, mut db) = db_with_games();
    db.replace_source_fields(
        "g1",
        SourceId::Libretro,
        &[row(FieldId::Genres, SourceId::Libretro, list(&["Shooter"]))],
        10,
    )
    .unwrap();
    db.replace_source_fields("g1", SourceId::Gametdb, &[], 10)
        .unwrap();
    assert_eq!(db.game_fields("g1").unwrap().len(), 1);
}

#[test]
fn igdb_and_user_cannot_be_stored_as_sources() {
    let (_d, mut db) = db_with_games();
    let r = row(FieldId::Genres, SourceId::Igdb, list(&["Adventure"]));
    assert!(db
        .replace_source_fields("g1", SourceId::Igdb, std::slice::from_ref(&r), 10)
        .is_err());
    assert!(db
        .replace_source_fields("g1", SourceId::User, &[r], 10)
        .is_err());
    assert!(db.game_fields("g1").unwrap().is_empty());
}

#[test]
fn user_null_round_trips_as_empty_by_choice() {
    let (_d, mut db) = db_with_games();
    db.set_user_field("g1", FieldId::Series, "", None, 3)
        .unwrap();
    let rows = db.game_fields("g1").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].value, None);
    assert_eq!(rows[0].fetched_at, 3);
}

#[test]
fn unreadable_rows_are_skipped() {
    let (_d, db) = db_with_games();
    db.conn()
        .execute_batch(
            "INSERT INTO game_fields VALUES ('g1', 'developer', '', 'gametdb', 'not json', 1);
             INSERT INTO game_fields VALUES ('g1', 'future-field', '', 'gametdb', '{}', 1);
             INSERT INTO game_fields VALUES ('g1', 'genres', '', 'gametdb', '{\"kind\":\"list\",\"items\":[\"A\"]}', 1);",
        )
        .unwrap();
    assert_eq!(db.game_fields("g1").unwrap().len(), 1);
}

#[test]
fn revert_deletes_only_the_user_row() {
    let (_d, mut db) = db_with_games();
    db.set_user_field("g1", FieldId::Developer, "", Some(list(&["Retro"])), 5)
        .unwrap();
    db.replace_source_fields(
        "g1",
        SourceId::Gametdb,
        &[row(
            FieldId::Developer,
            SourceId::Gametdb,
            list(&["Retro Studios"]),
        )],
        10,
    )
    .unwrap();
    assert!(db.revert_user_field("g1", FieldId::Developer, "").unwrap());
    assert!(!db.revert_user_field("g1", FieldId::Developer, "").unwrap());
    let rows = db.game_fields("g1").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source, SourceId::Gametdb);
}

#[test]
fn ext_ids_user_overrides_and_reverts() {
    let (_d, mut db) = db_with_games();
    db.replace_source_ext_ids(
        "g1",
        SourceId::Screenscraper,
        &[
            (GameIdKind::Screenscraper, "1234".into()),
            (GameIdKind::Wikidata, "garbage".into()),
        ],
        10,
    )
    .unwrap();
    db.set_user_ext_id("g1", GameIdKind::Screenscraper, Some("99".into()), 11)
        .unwrap();
    let ids = db.ext_ids("g1").unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids
        .iter()
        .any(|r| r.source == SourceId::User && r.value.as_deref() == Some("99")));
    assert!(db
        .revert_user_ext_id("g1", GameIdKind::Screenscraper)
        .unwrap());
    assert!(!db
        .revert_user_ext_id("g1", GameIdKind::Screenscraper)
        .unwrap());
    let ids = db.ext_ids("g1").unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(ids[0].value.as_deref(), Some("1234"));
    assert!(db
        .replace_source_ext_ids("g1", SourceId::User, &[], 1)
        .is_err());
}

#[test]
fn sheet_state_round_trips() {
    let (_d, mut db) = db_with_games();
    assert_eq!(db.sheet_state("g1").unwrap(), SheetState::default());
    let mut s = SheetState {
        gathered_at: Some(4),
        refreshed_at: None,
        ..SheetState::default()
    };
    s.notes.insert(SourceId::Gametdb, SourceNote::Ok);
    s.notes.insert(SourceId::Screenscraper, SourceNote::Off);
    db.set_sheet_state("g1", &s).unwrap();
    assert_eq!(db.sheet_state("g1").unwrap(), s);
}

#[test]
fn rows_follow_game_deletion_cascade() {
    let (_d, mut db) = db_with_games();
    db.set_user_field("g1", FieldId::Developer, "", Some(list(&["Retro"])), 5)
        .unwrap();
    db.set_user_ext_id("g1", GameIdKind::Igdb, Some("1".into()), 5)
        .unwrap();
    db.conn().execute("DELETE FROM roots", []).unwrap();
    assert!(db.game_fields("g1").unwrap().is_empty());
    assert!(db.ext_ids("g1").unwrap().is_empty());
}

#[test]
fn game_by_location_path_finds_missing_games_too() {
    let (_d, db) = db_with_games();
    let g = db
        .game_by_location_path("r1", "GC/Metroid Prime.iso")
        .unwrap()
        .unwrap();
    assert_eq!(g.id, "g1");
    assert!(!g.missing);
    let gone = db
        .game_by_location_path("r1", "GC/Gone.iso")
        .unwrap()
        .unwrap();
    assert!(gone.missing);
    assert!(db
        .game_by_location_path("r1", "GC/None.iso")
        .unwrap()
        .is_none());
    assert_eq!(db.game("g2").unwrap().unwrap().title, "Gone");
    assert!(db.game("nope").unwrap().is_none());
}
