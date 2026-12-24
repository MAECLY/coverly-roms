//! Library DB schema v8 (devices spec §3): the tables of the user's
//! consoles and cards. A populated v7 file migrates after its backup
//! without losing a row, and a device never takes a game with it.

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 … v7 as shipped at 3e5e643e, verbatim.
const SCHEMA_V7: &str = include_str!("fixtures/library/schema-v7.sql");

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Every row of `table`, over the columns it had in v7.
fn dump(conn: &Connection, table: &str, columns: &str) -> Vec<String> {
    let mut st = conn
        .prepare(&format!("SELECT {columns} FROM {table} ORDER BY 1, 2"))
        .unwrap();
    let n = st.column_count();
    st.query_map([], |r| {
        let mut s = String::new();
        for i in 0..n {
            let v: rusqlite::types::Value = r.get(i)?;
            s.push_str(&format!("{v:?}|"));
        }
        Ok(s)
    })
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap()
}

fn columns(conn: &Connection, table: &str) -> String {
    conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .join(", ")
}

fn v7_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V7).unwrap();
    conn.execute_batch(
        "INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/Volumes/X/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'snes', 'A', 'SFC/A.sfc', 'base', 1, 1);
         INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, crc32, last_seen_at)
           VALUES ('g1', 'r1', 'SFC/A.sfc', 'rom', 10, 1, 'AAAAAAAA', 1);
         INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
           VALUES ('t1', 'lib', 'Difícil', 'difícil', 1, 1);
         INSERT INTO game_tags (game_id, tag_id, added_at) VALUES ('g1', 't1', 1);
         INSERT INTO game_play (game_id, field, source, value, updated_at)
           VALUES ('g1', 'status', 'user', '\"completed\"', 1);
         INSERT INTO imports (id, library_id, root_id, source_path, mode, status, started_at)
           VALUES ('i1', 'lib', 'r1', '/src', 'copy', 'done', 1);
         INSERT INTO art_assets (game_id, slot, source, chosen, added_at, url)
           VALUES ('g1', 'cover', 'libretro', 1, 1, 'https://example.org/a.png');
         INSERT INTO game_parts (game_id, part, bytes, files) VALUES ('g1', 'base', 10, 1);
         INSERT INTO art_origins (game_id, slot, sha1, source, format, width, height, bytes, written_at)
           VALUES ('g1', 'cover', 'ab', 'libretro', 'png', 1, 1, 9, 1);",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 7).unwrap();
}

/// A device with one card, a game on it paired with the library's `g1`,
/// and its file.
fn with_device(dir: &std::path::Path) -> LibraryDb {
    v7_file(dir);
    let db = LibraryDb::open(dir).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at)
               VALUES ('d1', 'lib', 0, 'Mi Anbernic', 'handheld', 'anbernic-stock', 1);
             INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak, rel_path, last_path)
               VALUES ('s1', 'd1', 0, 'path', 'uuid:X', 0, '', '/card');
             INSERT INTO device_places (storage_id, role, rel_path) VALUES ('s1', 'roms', 'Roms');
             INSERT INTO device_systems (device_id, system_id, accepted) VALUES ('d1', 'snes', 1);
             INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, game_id, relation, proof, first_seen_at)
               VALUES ('dg1', 's1', 'snes', 'A', 'Roms/SFC/A.sfc', 'base', 'g1', 'same', 'full', 1);
             INSERT INTO device_files (device_game_id, rel_path, role, size, mtime_ns)
               VALUES ('dg1', 'Roms/SFC/A.sfc', 'rom', 10, 1);",
        )
        .unwrap();
    db
}

#[test]
fn v7_migrates_and_keeps_rows() {
    let dir = tempfile::tempdir().unwrap();
    v7_file(dir.path());
    let tables = [
        "roots",
        "games",
        "files",
        "game_tags",
        "game_play",
        "imports",
        "art_assets",
        "game_parts",
        "art_origins",
    ];
    let before: Vec<(String, Vec<String>)> = {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        tables
            .iter()
            .map(|t| {
                let c = columns(&conn, t);
                let rows = dump(&conn, t, &c);
                assert!(!rows.is_empty(), "{t}");
                (c, rows)
            })
            .collect()
    };
    let db = LibraryDb::open(dir.path()).unwrap();
    const { assert!(SCHEMA_VERSION >= 8) };
    let version: i32 = db
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    for (table, (cols, rows)) in tables.iter().zip(&before) {
        assert_eq!(&dump(db.conn(), table, cols), rows, "{table}");
    }
    assert_eq!(count(db.conn(), "SELECT count(*) FROM devices"), 0);
    assert_eq!(count(db.conn(), "SELECT count(*) FROM file_evidence"), 0);
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
}

#[test]
fn deleting_a_device_takes_its_rows_and_no_game() {
    let dir = tempfile::tempdir().unwrap();
    let db = with_device(dir.path());
    db.conn().execute("DELETE FROM devices", []).unwrap();
    for t in [
        "device_storages",
        "device_places",
        "device_systems",
        "device_games",
        "device_files",
    ] {
        assert_eq!(
            count(db.conn(), &format!("SELECT count(*) FROM {t}")),
            0,
            "{t}"
        );
    }
    assert_eq!(count(db.conn(), "SELECT count(*) FROM games"), 1);
}

#[test]
fn deleting_a_game_leaves_the_card_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let db = with_device(dir.path());
    db.conn().execute("DELETE FROM games", []).unwrap();
    assert_eq!(
        count(
            db.conn(),
            "SELECT count(*) FROM device_games WHERE game_id IS NULL"
        ),
        1
    );
    assert_eq!(count(db.conn(), "SELECT count(*) FROM device_files"), 1);
}

#[test]
fn a_disc_may_belong_to_two_games_of_a_card() {
    let dir = tempfile::tempdir().unwrap();
    let db = with_device(dir.path());
    db.conn()
        .execute_batch(
            "INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, first_seen_at)
               VALUES ('dg2', 's1', 'snes', 'B', 'Roms/SFC/B.m3u', 'base', 1);
             INSERT INTO device_files (device_game_id, rel_path, role, size, mtime_ns)
               VALUES ('dg2', 'Roms/SFC/A.sfc', 'disc', 10, 1);",
        )
        .unwrap();
    assert_eq!(
        count(
            db.conn(),
            "SELECT count(*) FROM device_files WHERE rel_path = 'Roms/SFC/A.sfc'"
        ),
        2
    );
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    v7_file(dir.path());
    Connection::open(LibraryDb::path_in(dir.path()))
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        LibraryDb::open(dir.path()),
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1
    ));
}
