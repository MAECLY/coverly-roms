//! Library DB schema v3 (tanda 3.3 spec §6.1): collections, members,
//! Vitrina shelves and the collection undo log. A populated v2 file
//! migrates after its backup without losing a row, and every library gets
//! its two system collections (Favoritos, Ocultos).

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 + v2 as shipped at 89b8b52e (tanda B), verbatim.
const SCHEMA_V2: &str = include_str!("fixtures/library/schema-v2.sql");

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn v2_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V2).unwrap();
    conn.execute_batch(
        "INSERT INTO meta VALUES ('created_by', '0.7.0');
         INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/Volumes/X/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'gc', 'A', 'GC/A.iso', 'file', 1, 1),
                  ('g2', 'r1', 'gc', 'B', 'GC/B.iso', 'file', 1, 1);
         INSERT INTO game_fields (game_id, field, qualifier, source, value, fetched_at)
           VALUES ('g1', 'genres', '', 'user', '[\"RPG\"]', 5);",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 2).unwrap();
}

#[test]
fn v2_file_migrates_and_keeps_rows() {
    let dir = tempfile::tempdir().unwrap();
    v2_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    // v3 files now go on to the current version; the v3 tables are there.
    assert_eq!(version, SCHEMA_VERSION);
    const { assert!(SCHEMA_VERSION >= 3) };
    assert_eq!(count(conn, "SELECT count(*) FROM games"), 2);
    assert_eq!(count(conn, "SELECT count(*) FROM game_fields"), 1);
    for table in [
        "collections",
        "collection_members",
        "showcase_shelves",
        "collection_undo",
    ] {
        assert_eq!(
            count(
                conn,
                &format!(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = '{table}'"
                )
            ),
            1,
            "{table}"
        );
    }
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM collections WHERE library_id = 'lib' AND system_key = 'favorites'"
        ),
        1
    );
    assert_eq!(
        count(
            conn,
            "SELECT count(*) FROM collections WHERE library_id = 'lib' AND system_key = 'hidden'"
        ),
        1
    );
    // The backup is the v2 file, so a downgrade can restore it.
    let backups = LibraryDb::backups(dir.path());
    assert_eq!(backups.len(), 1);
    let old = Connection::open(dir.path().join("backups").join(&backups[0].name)).unwrap();
    let v: i32 = old
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2);
}

#[test]
fn second_open_is_a_noop() {
    let dir = tempfile::tempdir().unwrap();
    v2_file(dir.path());
    drop(LibraryDb::open(dir.path()).unwrap());
    let before = LibraryDb::backups(dir.path()).len();
    let db = LibraryDb::open(dir.path()).unwrap();
    assert_eq!(LibraryDb::backups(dir.path()).len(), before);
    assert_eq!(count(db.conn(), "SELECT count(*) FROM collections"), 2);
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn system_rows_have_control_prefix() {
    let dir = tempfile::tempdir().unwrap();
    v2_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let mut st = db
        .conn()
        .prepare("SELECT name_norm, name FROM collections ORDER BY position")
        .unwrap();
    let rows: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        rows,
        vec![
            ("\u{1}favorites".to_string(), String::new()),
            ("\u{1}hidden".to_string(), String::new()),
        ]
    );
}
