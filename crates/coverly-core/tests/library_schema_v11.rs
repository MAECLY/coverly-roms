//! Library DB schema v11 (devices spec §3, V28, V29): what was left on each
//! device and what was removed there; v12 (V26): the templates; v13 (V31);
//! and v14: the folders of each card that no system claims. They reach the library of everybody.

use coverly_core::library::{LibraryDb, SCHEMA_VERSION};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::Path;

/// Schema v1 … v7 as released in 0.6.1, and v1 … v10, verbatim.
/// v11 was never in a release.
const SCHEMA_V7: &str = include_str!("fixtures/library/schema-v7.sql");
const SCHEMA_V10: &str = include_str!("fixtures/library/schema-v10.sql");
const SCHEMA_V11: &str = include_str!("fixtures/library/schema-v11.sql");
const SCHEMA_V13: &str = include_str!("fixtures/library/schema-v13.sql");

/// Of every kind of thing a library in use holds.
const IN_USE: &str = r#"
INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
  VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/library/ROMS', 1),
         ('r2', 'lib', 1, 'vol2', 0, 'ROMS', '/other/ROMS', 1);
INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
  VALUES ('g1', 'r1', 'snes', 'A', 'SFC/A.sfc', 'base', 1, 1),
         ('g2', 'r1', 'gba', 'B', 'GBA/B.gba', 'base', 1, 1);
INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, crc32, last_seen_at)
  VALUES ('g1', 'r1', 'SFC/A.sfc', 'rom', 10, 1, 'AAAAAAAA', 1);
INSERT INTO collections (id, library_id, kind, name, name_norm, position, created_at, updated_at)
  VALUES ('c1', 'lib', 'manual', 'Para el tren', 'para el tren', 0, 1, 1);
INSERT INTO collection_members VALUES ('c1', 'g1', 1, 1);
INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
  VALUES ('t1', 'lib', 'Difícil', 'difícil', 1, 1);
INSERT INTO game_tags (game_id, tag_id, added_at) VALUES ('g1', 't1', 1);
INSERT INTO game_play (game_id, field, source, value, updated_at)
  VALUES ('g1', 'status', 'user', '"completed"', 1);
INSERT INTO art_assets (game_id, slot, source, chosen, added_at, url)
  VALUES ('g1', 'cover', 'libretro', 1, 1, 'https://example.org/a.png');
INSERT INTO game_parts (game_id, part, bytes, files) VALUES ('g1', 'base', 10, 1);
INSERT INTO imports (id, library_id, root_id, from_root, settled, source_path, mode, status, started_at)
  VALUES ('i1', 'lib', 'r2', 'r1', 0, '/library/ROMS', 'move', 'paused', 1);
INSERT INTO import_games VALUES ('i1', 'g2', 0, 'GBA/B.gba', 'GBA/B.gba', 'GBA/B.gba', 'GBA/B.gba', 1);
"#;

/// A device that follows two collections, with an answer of each kind. Of
/// its games, one is there, one was removed, and one changed its place.
const DEVICE: &str = "
INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
  VALUES ('g3', 'r1', 'snes', 'C', 'SFC/C.sfc', 'base', 1, 1),
         ('g4', 'r1', 'snes', 'E', 'SFC/E.sfc', 'base', 1, 1),
         ('g5', 'r1', 'snes', 'F', 'SFC/F.zip', 'base', 1, 1);
INSERT INTO collections (id, library_id, kind, name, name_norm, position, created_at, updated_at)
  VALUES ('c2', 'lib', 'manual', 'Cortos', 'cortos', 1, 1, 1);
INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at, take_all)
  VALUES ('d1', 'lib', 0, 'Mi Anbernic', 'handheld', 'anbernic-stock', 1, 1);
INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak, rel_path,
    last_path, card_file, card_id, cluster, art_place)
  VALUES ('s1', 'd1', 0, 'path', 'uuid:X', 0, '', '/card', 'on', 'abc', 32768, 'card');
INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, game_id, relation,
    first_seen_at, missing_since)
  VALUES ('dg1', 's1', 'snes', 'A', 'Roms/SFC/A.sfc', 'base', 'g1', 'same', 1, NULL),
         ('dg2', 's1', 'gba', 'B', 'Roms/GBA/B.gba', 'base', 'g2', 'same', 1, 77),
         ('dg3', 's1', 'snes', 'C', 'Roms/SFC/C.sfc', 'base', 'g3', 'same', 1, 88),
         ('dg4', 's1', 'snes', 'C', 'Roms/SFC/c2.sfc', 'base', 'g3', 'same', 1, NULL),
         ('dg5', 's1', 'snes', 'D', 'Roms/SFC/D.sfc', 'base', NULL, NULL, 1, 99);
INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, game_id, relation,
    whole, first_seen_at, missing_since)
  VALUES ('dg6', 's1', 'snes', 'E2', 'Roms/SFC/E2.sfc', 'base', 'g4', 'other-version', 'yes', 1, 66),
         ('dg7', 's1', 'snes', 'F', 'Roms/SFC/F.zip', 'base', 'g5', 'same', 'no-device', 1, 67);
INSERT INTO device_collections VALUES ('d1', 'c1'), ('d1', 'c2');
INSERT INTO device_picks (device_id, game_id, take, as_is) VALUES ('d1', 'g1', 1, 1), ('d1', 'g3', 0, 0);
INSERT INTO device_rules (device_id, system_id, game_id, part, take)
  VALUES ('d1', NULL, NULL, 'dlc', 0), ('d1', 'gba', NULL, 'art', 0), ('d1', NULL, 'g1', 'updates', 2);
INSERT INTO device_item_rules VALUES ('d1', 'g1', 'DLC/x.nsp', 1);
";

fn file(dir: &Path, version: i32, sql: &[&str]) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    sql.iter().for_each(|s| conn.execute_batch(s).unwrap());
    conn.pragma_update(None, "user_version", version).unwrap();
}

fn version(conn: &Connection) -> i32 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

type Tables = BTreeMap<String, (Vec<String>, Vec<String>)>;

/// Every table, its columns and its rows; with `only`, those columns.
fn dump(conn: &Connection, only: Option<&Tables>) -> Tables {
    let names = |sql: &str| -> Vec<String> {
        let mut q = conn.prepare(sql).unwrap();
        let rows = q.query_map([], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    let tables = match only {
        Some(t) => t.keys().cloned().collect(),
        None => names(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        ),
    };
    let row = |r: &rusqlite::Row, n: usize| -> rusqlite::Result<String> {
        (0..n)
            .map(|i| Ok(format!("{:?}|", r.get_ref(i)?)))
            .collect()
    };
    (tables.into_iter())
        .map(|t| {
            let columns = match only {
                Some(only) => only[&t].0.clone(),
                None => names(&format!("SELECT name FROM pragma_table_info('{t}')")),
            };
            let sql = format!("SELECT {} FROM {t}", columns.join(", "));
            let mut q = conn.prepare(&sql).unwrap();
            let rows = q.query_map([], |r| row(r, columns.len())).unwrap();
            let mut rows: Vec<String> = rows.map(Result::unwrap).collect();
            rows.sort();
            (t, (columns, rows))
        })
        .collect()
}

fn raw(dir: &Path) -> Connection {
    Connection::open(LibraryDb::path_in(dir)).unwrap()
}

fn migrates_whole(from: i32, sql: &[&str]) -> LibraryDb {
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), from, sql);
    let before = dump(&raw(dir.path()), None);
    let db = LibraryDb::open(dir.path()).unwrap();
    assert_eq!(version(db.conn()), SCHEMA_VERSION);
    assert_eq!(dump(db.conn(), Some(&before)), before);
    // The way back: a copy as it was.
    let backups = LibraryDb::backups(dir.path());
    assert_eq!(backups.len(), 1);
    let copy = Connection::open(dir.path().join("backups").join(&backups[0].name)).unwrap();
    assert_eq!((version(&copy), dump(&copy, None)), (from, before));
    db
}

fn number(db: &LibraryDb, what: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {what}");
    db.conn().query_row(&sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn a_v10_library_with_followed_collections_and_single_answers_opens_with_what_is_held() {
    let db = migrates_whole(10, &[SCHEMA_V10, IN_USE, DEVICE]);
    assert_eq!(number(&db, "device_collections"), 2);
    assert_eq!(number(&db, "device_picks WHERE beside = 0"), 2);
    // Off until the user says so (v13).
    assert!(number(&db, "devices WHERE prefer_ra = 0") > 0);
    assert_eq!(number(&db, "devices WHERE prefer_ra = 1"), 0);
    let nothing = "device_storages WHERE android IS NULL AND accepted_at IS NULL";
    assert_eq!(number(&db, nothing), 1);
    assert_eq!(number(&db, "device_left"), 0);
}

#[test]
fn what_was_missing_is_held_after_the_migration() {
    let db = migrates_whole(10, &[SCHEMA_V10, IN_USE, DEVICE]);
    let held: Vec<(String, String, i64)> = (db.conn())
        .prepare("SELECT storage_id, game_id, since FROM device_held")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    // Not the one that changed its place, nor the one that is no game of the
    // library, nor another version, nor a copy that was cut.
    assert_eq!(held, [("s1".into(), "g2".into(), 77)]);
}

#[test]
fn a_v11_library_with_what_was_left_there_opens_as_v12() {
    let left = "INSERT INTO device_left VALUES
        ('s1', 'Roms/SFC/A.sfc', 'g1', 'base', 1, 1, '0', '0', 1, 'j');
        INSERT INTO device_held VALUES ('s1', 'g2', 77);";
    let db = migrates_whole(11, &[SCHEMA_V11, IN_USE, DEVICE, left]);
    assert_eq!(number(&db, "device_templates"), 0);
}

/// Nobody knows which folders a card had at a read of before.
#[test]
fn a_v13_library_opens_as_v14_without_the_folders_of_its_cards() {
    let read = "UPDATE device_storages SET last_read_at = 5;
        INSERT INTO device_templates VALUES ('t', 'lib', 'Para el tren', '[]');";
    let db = migrates_whole(13, &[SCHEMA_V13, IN_USE, DEVICE, read]);
    assert_eq!(number(&db, "device_storages WHERE folders_json IS NULL"), 1);
    assert_eq!(db.device("d1").unwrap().storages[0].last_read_at, Some(5));
}

#[test]
fn templates_outlive_their_device_and_go_with_the_library() {
    let db = migrates_whole(7, &[SCHEMA_V7, IN_USE]);
    let put = "INSERT INTO device_templates VALUES ('t', 'lib', 'Para el tren', '[]')";
    db.conn().execute(put, []).unwrap();
    db.conn().execute("DELETE FROM devices", []).unwrap();
    assert_eq!(number(&db, "device_templates"), 1);
    db.conn().execute("DELETE FROM libraries", []).unwrap();
    assert_eq!(number(&db, "device_templates"), 0);
}

#[test]
fn a_0_6_1_library_opens_as_v12() {
    let db = migrates_whole(7, &[SCHEMA_V7, IN_USE]);
    for table in [
        "devices",
        "device_picks",
        "device_left",
        "device_held",
        "device_templates",
    ] {
        assert_eq!(number(&db, table), 0, "{table}");
    }
}

#[test]
fn a_failure_half_way_from_either_leaves_it_as_it_was() {
    // The last step cannot put its index on a view.
    let odd = "CREATE VIEW device_held AS SELECT id AS game_id FROM games;";
    for (from, sql) in [
        (7, vec![SCHEMA_V7, IN_USE, odd]),
        (10, vec![SCHEMA_V10, IN_USE, DEVICE, odd]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        file(dir.path(), from, &sql);
        let before = dump(&raw(dir.path()), None);
        assert!(LibraryDb::open(dir.path()).is_err());
        let conn = raw(dir.path());
        assert_eq!((version(&conn), dump(&conn, None)), (from, before.clone()));
        let check: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(check, "ok");
        conn.execute_batch("DROP VIEW device_held").unwrap();
        drop(conn);
        let db = LibraryDb::open(dir.path()).unwrap();
        assert_eq!(dump(db.conn(), Some(&before)), before);
    }
}

#[test]
fn what_was_left_outlives_its_game_and_goes_with_its_device() {
    let db = migrates_whole(10, &[SCHEMA_V10, IN_USE, DEVICE]);
    let left = "INSERT INTO device_left VALUES
        ('s1', 'Roms/GBA/B.gba', 'g2', 'base', 1, 1, '0', '0', 1, 'j')";
    db.conn().execute(left, []).unwrap();
    db.conn()
        .execute("DELETE FROM games WHERE id = 'g2'", [])
        .unwrap();
    assert_eq!(number(&db, "device_left WHERE game_id IS NULL"), 1);
    assert_eq!(number(&db, "device_held"), 0);
    db.conn().execute("DELETE FROM devices", []).unwrap();
    assert_eq!(number(&db, "device_left"), 0);
}
