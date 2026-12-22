//! Library DB schema v7 (sources tanda 2 §4.5): where every image came
//! from. A populated v6 file
//! migrates after its backup without losing a row.

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 … v6 as shipped at dd1957ab, verbatim.
const SCHEMA_V6: &str = include_str!("fixtures/library/schema-v6.sql");

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Every row of `table`, over the columns it had in v6.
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

fn v6_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V6).unwrap();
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
           VALUES ('g1', 'cover', 'libretro', 1, 1, 'https://example.org/a.png');",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 6).unwrap();
}

#[test]
fn v6_migrates_and_keeps_rows() {
    let dir = tempfile::tempdir().unwrap();
    v6_file(dir.path());
    let tables = [
        "roots",
        "games",
        "files",
        "game_tags",
        "game_play",
        "imports",
        "art_assets",
    ];
    let before: Vec<(String, Vec<String>)> = {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        tables
            .iter()
            .map(|t| {
                let c = columns(&conn, t);
                let rows = dump(&conn, t, &c);
                (c, rows)
            })
            .collect()
    };
    let db = LibraryDb::open(dir.path()).unwrap();
    const { assert!(SCHEMA_VERSION >= 7) };
    let version: i32 = db
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    for (table, (cols, rows)) in tables.iter().zip(&before) {
        assert_eq!(&dump(db.conn(), table, cols), rows, "{table}");
    }
    let kept = &db.chosen_art("g1").unwrap()[0];
    assert_eq!((&kept.language, kept.bytes), (&None, None));
    assert_eq!(count(db.conn(), "SELECT count(*) FROM art_origins"), 0);
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    v6_file(dir.path());
    Connection::open(LibraryDb::path_in(dir.path()))
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert!(matches!(
        LibraryDb::open(dir.path()),
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1
    ));
}
