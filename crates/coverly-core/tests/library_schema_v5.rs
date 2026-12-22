//! Library DB schema v5 (tanda D spec §6.1): dump status per game, the
//! RetroAchievements state per game and `files.changed_at`. A populated v4
//! file migrates after its backup without losing a row.

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 … v4 as shipped at 2c060d01 (tanda C), verbatim.
const SCHEMA_V4: &str = include_str!("fixtures/library/schema-v4.sql");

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

fn v4_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V4).unwrap();
    conn.execute_batch(
        "INSERT INTO meta VALUES ('created_by', '0.9.0');
         INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/Volumes/X/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'snes', 'A', 'SFC/A.sfc', 'file', 1, 1),
                  ('g2', 'r1', 'snes', 'B', 'SFC/B.sfc', 'file', 1, 1);
         INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, crc32, last_seen_at)
           VALUES ('g1', 'r1', 'SFC/A.sfc', 'rom', 10, 1, 'AAAAAAAA', 1);
         INSERT INTO tags (id, library_id, name, name_norm, created_at, updated_at)
           VALUES ('t1', 'lib', 'Difícil', 'difícil', 1, 1);
         INSERT INTO game_tags (game_id, tag_id, added_at) VALUES ('g1', 't1', 1);
         INSERT INTO game_play (game_id, field, source, value, updated_at)
           VALUES ('g1', 'status', 'user', '\"completed\"', 1);",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 4).unwrap();
}

const OLD_TABLES: [&str; 5] = ["games", "files", "tags", "game_tags", "game_play"];

#[test]
fn v4_file_with_tags_and_play_migrates() {
    let dir = tempfile::tempdir().unwrap();
    v4_file(dir.path());
    let before: Vec<Vec<String>> = {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        OLD_TABLES.iter().map(|t| dump(&conn, t)).collect()
    };
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    const { assert!(SCHEMA_VERSION >= 5) };
    for table in ["game_integrity", "game_achievements"] {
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
            "SELECT count(*) FROM pragma_table_info('files') WHERE name = 'changed_at'"
        ),
        1
    );
    // The old rows are identical apart from the columns added since, all
    // NULL.
    let after: Vec<Vec<String>> = OLD_TABLES
        .iter()
        .map(|t| {
            let added = match *t {
                "files" => 2,
                "games" => 1,
                _ => 0,
            };
            dump(conn, t)
                .into_iter()
                .map(|mut row| {
                    for _ in 0..added {
                        row = row.strip_suffix("Null|").expect("a NULL").to_string();
                    }
                    row
                })
                .collect()
        })
        .collect();
    assert_eq!(before, after);
    let backups = LibraryDb::backups(dir.path());
    assert_eq!(backups.len(), 1);
    let old = Connection::open(dir.path().join("backups").join(&backups[0].name)).unwrap();
    let v: i32 = old
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 4);
}

#[test]
fn second_open_is_noop() {
    let dir = tempfile::tempdir().unwrap();
    v4_file(dir.path());
    drop(LibraryDb::open(dir.path()).unwrap());
    let before = LibraryDb::backups(dir.path()).len();
    let db = LibraryDb::open(dir.path()).unwrap();
    assert_eq!(LibraryDb::backups(dir.path()).len(), before);
    assert_eq!(count(db.conn(), "SELECT count(*) FROM game_integrity"), 0);
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        conn.execute_batch(SCHEMA_V4).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn state_check_constraints() {
    let dir = tempfile::tempdir().unwrap();
    v4_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute(
        "INSERT INTO game_achievements (game_id, state, resolved_at) VALUES ('g1', 'has-achievements', 1)",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO game_achievements (game_id, state, resolved_at) VALUES ('g2', 'maybe', 1)",
            [],
        )
        .is_err());
    conn.execute(
        "INSERT INTO game_integrity (game_id, status, reason, stamp, checked_at) VALUES ('g1', 'good', 'dat-match', '[]', 1)",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO game_integrity (game_id, status, reason, stamp, checked_at) VALUES ('g2', 'ok', 'dat-match', '[]', 1)",
            [],
        )
        .is_err());
}

#[test]
fn cascade_from_games() {
    let dir = tempfile::tempdir().unwrap();
    v4_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO game_achievements (game_id, state, resolved_at) VALUES ('g1', 'no-achievements', 1), ('g2', 'not-hashed', 1);
         INSERT INTO game_integrity (game_id, status, reason, stamp, checked_at) VALUES ('g1', 'bad', 'name-flag', '[]', 1);",
    )
    .unwrap();
    conn.execute("DELETE FROM games WHERE id = 'g1'", [])
        .unwrap();
    assert_eq!(count(conn, "SELECT count(*) FROM game_achievements"), 1);
    assert_eq!(count(conn, "SELECT count(*) FROM game_integrity"), 0);
}
