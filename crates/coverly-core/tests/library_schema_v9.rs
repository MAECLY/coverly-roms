//! Library DB schema v9 (devices spec §3, V45): what is known of Coverly's
//! own file on a card. A v8 file with a device keeps every row.

use coverly_core::library::{LibraryDb, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 … v8 as merged at 89490a97, verbatim.
const SCHEMA_V8: &str = include_str!("fixtures/library/schema-v8.sql");

const TABLES: [&str; 7] = [
    "games",
    "devices",
    "device_storages",
    "device_places",
    "device_systems",
    "device_games",
    "device_files",
];

fn columns(conn: &Connection, table: &str) -> String {
    conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .join(", ")
}

/// Every row of `table`, over the columns it had in v8.
fn dump(conn: &Connection, table: &str, columns: &str) -> Vec<String> {
    let mut st = conn
        .prepare(&format!("SELECT {columns} FROM {table} ORDER BY 1, 2"))
        .unwrap();
    let n = st.column_count();
    st.query_map([], |r| {
        (0..n)
            .map(|i| Ok(format!("{:?}|", r.get::<_, rusqlite::types::Value>(i)?)))
            .collect::<Result<String, _>>()
    })
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap()
}

fn v8_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V8).unwrap();
    conn.execute_batch(
        r#"INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/library/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'snes', 'A', 'SFC/A.sfc', 'base', 1, 1);
         INSERT INTO devices (id, library_id, position, nickname, icon, profile_id, added_at)
           VALUES ('d1', 'lib', 0, 'Mi Anbernic', 'handheld', 'anbernic-stock', 1);
         INSERT INTO device_storages (id, device_id, position, kind, volume_id, volume_weak, rel_path, last_path)
           VALUES ('s1', 'd1', 0, 'path', 'uuid:X', 0, '', '/card');
         INSERT INTO device_places (storage_id, role, rel_path) VALUES ('s1', 'roms', 'Roms');
         INSERT INTO device_systems (device_id, system_id, accepted) VALUES ('d1', 'snes', 1);
         INSERT INTO device_games (id, storage_id, system_id, title, rel_path, kind, game_id, relation, proof, first_seen_at)
           VALUES ('dg1', 's1', 'snes', 'A', 'Roms/SFC/A.sfc', 'base', 'g1', 'same', 'full', 1);
         INSERT INTO device_files (device_game_id, rel_path, role, size, mtime_ns, evidence_json)
           VALUES ('dg1', 'Roms/SFC/A.sfc', 'rom', 10, 1, '{"at":5,"items":[]}');"#,
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 8).unwrap();
}

#[test]
fn v8_migrates_and_keeps_rows() {
    let dir = tempfile::tempdir().unwrap();
    v8_file(dir.path());
    let before: Vec<(String, Vec<String>)> = {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        (TABLES.iter())
            .map(|t| {
                let c = columns(&conn, t);
                let rows = dump(&conn, t, &c);
                assert!(!rows.is_empty(), "{t}");
                (c, rows)
            })
            .collect()
    };
    let db = LibraryDb::open(dir.path()).unwrap();
    const { assert!(SCHEMA_VERSION >= 9) };
    let version: i32 = (db.conn())
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    for (table, (cols, rows)) in TABLES.iter().zip(&before) {
        assert_eq!(&dump(db.conn(), table, cols), rows, "{table}");
    }
    let one = |sql: &str| -> String { db.conn().query_row(sql, [], |r| r.get(0)).unwrap() };
    assert_eq!(one("SELECT card_file FROM device_storages"), "ask");
    assert_eq!(one("SELECT evidence_from FROM device_files"), "read");
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
}
