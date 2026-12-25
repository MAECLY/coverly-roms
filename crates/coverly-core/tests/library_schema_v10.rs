//! Library DB schema v10 (devices spec §3): what goes on each device. It
//! reaches the library of everybody, with devices or without.

use coverly_core::library::{LibraryDb, SCHEMA_VERSION};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::path::Path;

/// Schema v1 … v7 as released in 0.6.1, and v1 … v9, verbatim.
const SCHEMA_V7: &str = include_str!("fixtures/library/schema-v7.sql");
const SCHEMA_V9: &str = include_str!("fixtures/library/schema-v9.sql");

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

const DEVICE: &str = "
INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at)
  VALUES ('d1', 'lib', 0, 'Mi Anbernic', 'handheld', 'anbernic-stock', 1);
INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak, rel_path, last_path, card_file)
  VALUES ('s1', 'd1', 0, 'path', 'uuid:X', 0, '', '/card', 'on');
INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, game_id, relation, first_seen_at)
  VALUES ('dg1', 's1', 'snes', 'A', 'Roms/SFC/A.sfc', 'base', 'g1', 'same', 1);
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

fn migrates_whole(from: i32, sql: &[&str]) {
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
    for table in ["device_picks", "device_rules", "device_item_rules"] {
        let sql = format!("SELECT count(*) FROM {table}");
        let n: i64 = db.conn().query_row(&sql, [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "{table}");
    }
}

#[test]
fn a_library_in_use_migrates_whole() {
    migrates_whole(7, &[SCHEMA_V7, IN_USE]);
}

#[test]
fn v9_migrates_and_keeps_devices() {
    migrates_whole(9, &[SCHEMA_V9, IN_USE, DEVICE]);
}

#[test]
fn a_failure_half_way_leaves_version_7() {
    let dir = tempfile::tempdir().unwrap();
    // The last step cannot put its index on a view.
    let odd = "CREATE VIEW device_rules AS SELECT id FROM games;";
    file(dir.path(), 7, &[SCHEMA_V7, IN_USE, odd]);
    let before = dump(&raw(dir.path()), None);
    assert!(LibraryDb::open(dir.path()).is_err());
    let conn = raw(dir.path());
    assert_eq!((version(&conn), dump(&conn, None)), (7, before.clone()));
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    conn.execute_batch("DROP VIEW device_rules").unwrap();
    drop(conn);
    let db = LibraryDb::open(dir.path()).unwrap();
    assert_eq!(dump(db.conn(), Some(&before)), before);
}

#[test]
fn a_choice_goes_with_its_device_and_with_its_game() {
    let dir = tempfile::tempdir().unwrap();
    file(dir.path(), 9, &[SCHEMA_V9, IN_USE, DEVICE]);
    let db = LibraryDb::open(dir.path()).unwrap();
    let fill = "INSERT INTO device_picks (device_id, game_id, take) SELECT 'd1', id, 1 FROM games;
        INSERT INTO device_rules (device_id, game_id, part, take) SELECT 'd1', id, 'updates', 2 FROM games;
        INSERT INTO device_item_rules SELECT 'd1', id, 'DLC/x', 1 FROM games;
        INSERT INTO device_collections VALUES ('d1', 'c1');";
    db.conn().execute_batch(fill).unwrap();
    let n = || -> i64 {
        let sql = "SELECT (SELECT count(*) FROM device_picks) + (SELECT count(*) FROM device_rules)
            + (SELECT count(*) FROM device_item_rules) + (SELECT count(*) FROM device_collections)";
        db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    };
    assert_eq!(n(), 7);
    db.conn()
        .execute("DELETE FROM games WHERE id = 'g2'", [])
        .unwrap();
    assert_eq!(n(), 4);
    for bad in [
        "INSERT INTO device_rules (device_id, part, take) VALUES ('d1', 'dlc', 2)",
        "INSERT INTO device_rules (device_id, system_id, game_id, part, take) VALUES ('d1', 'snes', 'g1', 'dlc', 1)",
        "INSERT INTO device_rules (device_id, game_id, part, take) VALUES ('d1', 'g1', 'updates', 0)",
    ] {
        assert!(db.conn().execute(bad, []).is_err(), "{bad}");
    }
    db.conn().execute("DELETE FROM devices", []).unwrap();
    assert_eq!(n(), 0);
}

/// `--release -- --nocapture` prints what it takes.
#[test]
fn a_large_library_of_0_6_1_opens_soon() {
    let dir = tempfile::tempdir().unwrap();
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40000)
        INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
          SELECT 'g1', 'r1', 'SFC/' || i, 'extra', 10, 1, 1 FROM n;
        INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
          SELECT 'm' || id, 'r2', 'gba', rel_path, rel_path, 'base', 1, 1 FROM files WHERE role = 'extra' LIMIT 12000;";
    file(dir.path(), 7, &[SCHEMA_V7, IN_USE, many]);
    let at = std::time::Instant::now();
    LibraryDb::open(dir.path()).unwrap();
    let took = at.elapsed();
    eprintln!("12k games: from schema 7 {took:?}");
    assert!(took.as_secs() < 5, "{took:?}");
}
