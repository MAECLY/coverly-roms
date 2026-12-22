//! Library DB schema v4 (tanda C spec §6.1): free tags, variant labels,
//! player state and their undo logs. A populated v3 file migrates after its
//! backup without losing a row; rows cascade away with their game.

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 + v2 + v3 as shipped at 8067d901 (tanda 3.3), verbatim.
const SCHEMA_V3: &str = include_str!("fixtures/library/schema-v3.sql");

const NEW_TABLES: [&str; 6] = [
    "tags",
    "game_tags",
    "tag_undo",
    "game_variants",
    "game_play",
    "play_import_undo",
];

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn dump(conn: &Connection, table: &str) -> Vec<String> {
    let mut st = conn
        .prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2"))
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

fn v3_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V3).unwrap();
    conn.execute_batch(
        "INSERT INTO meta VALUES ('created_by', '0.8.0');
         INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/Volumes/X/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'gc', 'A', 'GC/A.iso', 'file', 1, 1),
                  ('g2', 'r1', 'gc', 'B', 'GC/B.iso', 'file', 1, 1);
         INSERT INTO game_fields (game_id, field, qualifier, source, value, fetched_at)
           VALUES ('g1', 'genres', '', 'user', '[\"RPG\"]', 5);
         INSERT INTO collections (id, library_id, kind, system_key, name, name_norm, position, created_at, updated_at)
           VALUES ('c1', 'lib', 'system', 'favorites', '', char(1) || 'favorites', 0, 1, 1),
                  ('c2', 'lib', 'manual', NULL, 'Mine', 'mine', 2, 1, 1);
         INSERT INTO collection_members (collection_id, game_id, position, added_at)
           VALUES ('c2', 'g1', 0, 3);",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 3).unwrap();
}

#[test]
fn v3_file_with_games_and_collections_migrates() {
    let dir = tempfile::tempdir().unwrap();
    v3_file(dir.path());
    let before: Vec<Vec<String>> = {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        ["games", "game_fields", "collections", "collection_members"]
            .iter()
            .map(|t| dump(&conn, t))
            .collect()
    };
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    // v5 (tanda D) only adds; the v4 tables below are what this test pins.
    assert_eq!(version, SCHEMA_VERSION);
    const { assert!(SCHEMA_VERSION >= 4) };
    for table in NEW_TABLES {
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
    let after: Vec<Vec<String>> = ["games", "game_fields", "collections", "collection_members"]
        .iter()
        .map(|t| {
            let rows = dump(conn, t).into_iter();
            // v6 added one column to `games`, NULL for a v3 row.
            if *t == "games" {
                rows.map(|s| s.strip_suffix("Null|").expect("a NULL").to_string())
                    .collect()
            } else {
                rows.collect()
            }
        })
        .collect();
    assert_eq!(before, after);
    // The backup is the v3 file, so a 3.3 build can restore it.
    let backups = LibraryDb::backups(dir.path());
    assert_eq!(backups.len(), 1);
    let old = Connection::open(dir.path().join("backups").join(&backups[0].name)).unwrap();
    let v: i32 = old
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 3);
}

#[test]
fn second_open_is_noop() {
    let dir = tempfile::tempdir().unwrap();
    v3_file(dir.path());
    drop(LibraryDb::open(dir.path()).unwrap());
    let before = LibraryDb::backups(dir.path()).len();
    let db = LibraryDb::open(dir.path()).unwrap();
    assert_eq!(LibraryDb::backups(dir.path()).len(), before);
    assert_eq!(count(db.conn(), "SELECT count(*) FROM tags"), 0);
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        conn.execute_batch(SCHEMA_V3).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn play_check_constraints() {
    let dir = tempfile::tempdir().unwrap();
    v3_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute(
        "INSERT INTO game_play (game_id, field, source, value, updated_at)
         VALUES ('g1', 'rating', 'user', '4', 1)",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO game_play (game_id, field, source, value, updated_at)
             VALUES ('g1', 'mood', 'user', '1', 1)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO game_play (game_id, field, source, value, updated_at)
             VALUES ('g1', 'rating', 'steam', '1', 1)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO game_variants (game_id, source, value, updated_at)
             VALUES ('g1', 'scan', '[]', 1)",
            [],
        )
        .is_err());
}

#[test]
fn cascade_from_games() {
    let dir = tempfile::tempdir().unwrap();
    v3_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
           VALUES ('t1', 'lib', 'Difícil', 'difícil', 1, 1);
         INSERT INTO game_tags (game_id, tag_id, added_at) VALUES ('g1', 't1', 1), ('g2', 't1', 1);
         INSERT INTO game_variants (game_id, source, value, updated_at) VALUES ('g1', 'user', '[\"hack\"]', 1);
         INSERT INTO game_play (game_id, field, source, value, updated_at) VALUES ('g1', 'status', 'user', '\"completed\"', 1);",
    )
    .unwrap();
    conn.execute("DELETE FROM games WHERE id = 'g1'", [])
        .unwrap();
    assert_eq!(
        count(conn, "SELECT count(*) FROM game_tags WHERE game_id = 'g1'"),
        0
    );
    assert_eq!(count(conn, "SELECT count(*) FROM game_tags"), 1);
    assert_eq!(count(conn, "SELECT count(*) FROM game_variants"), 0);
    assert_eq!(count(conn, "SELECT count(*) FROM game_play"), 0);
    assert_eq!(count(conn, "SELECT count(*) FROM tags"), 1);
}
