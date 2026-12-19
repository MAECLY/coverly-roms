//! Library DB schema v2 (tanda B spec §6.5, §11): a populated v1 file
//! migrates after its backup without losing a row; the new tables exist.

use coverly_core::library::{LibraryDb, LibraryDbError, SCHEMA_VERSION};
use rusqlite::Connection;

/// Schema v1 as shipped at 686763e5 (tanda A.2), kept here verbatim so
/// the migration is tested from the real old shape.
const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS libraries (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  layout      TEXT NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS roots (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  position       INTEGER NOT NULL,
  volume_id      TEXT NOT NULL,
  volume_weak    INTEGER NOT NULL,
  rel_path       TEXT NOT NULL,
  last_path      TEXT NOT NULL,
  volume_label   TEXT,
  added_at       INTEGER NOT NULL,
  last_seen_at   INTEGER,
  last_scan_at   INTEGER,
  games          INTEGER NOT NULL DEFAULT 0,
  bytes          INTEGER NOT NULL DEFAULT 0,
  UNIQUE (library_id, position),
  UNIQUE (volume_id, rel_path)
);

CREATE TABLE IF NOT EXISTS games (
  id             TEXT PRIMARY KEY,
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  system_id      TEXT NOT NULL,
  title          TEXT NOT NULL,
  rel_path       TEXT NOT NULL,
  kind           TEXT NOT NULL,
  region         TEXT,
  version        TEXT,
  title_id       TEXT,
  content_key    TEXT,
  version_group  TEXT,
  first_seen_at  INTEGER NOT NULL,
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (root_id, rel_path)
);
CREATE INDEX IF NOT EXISTS games_system ON games (root_id, system_id);
CREATE INDEX IF NOT EXISTS games_content ON games (content_key);
CREATE INDEX IF NOT EXISTS games_title_id ON games (title_id);

CREATE TABLE IF NOT EXISTS files (
  id             INTEGER PRIMARY KEY,
  game_id        TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  root_id        TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,
  rel_path       TEXT NOT NULL,
  role           TEXT NOT NULL,
  size           INTEGER NOT NULL,
  mtime_ns       INTEGER NOT NULL,
  crc32          TEXT,
  version        TEXT,
  last_seen_at   INTEGER NOT NULL,
  missing_since  INTEGER,
  UNIQUE (root_id, rel_path)
);
CREATE INDEX IF NOT EXISTS files_game ON files (game_id);

CREATE TABLE IF NOT EXISTS art_assets (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  slot        TEXT NOT NULL,
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  store_sha1  TEXT,
  source      TEXT,
  chosen      INTEGER NOT NULL DEFAULT 0,
  added_at    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS save_files (
  id          INTEGER PRIMARY KEY,
  game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  file_id     INTEGER REFERENCES files(id) ON DELETE SET NULL,
  emulator    TEXT,
  added_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS imports (
  id             TEXT PRIMARY KEY,
  library_id     TEXT NOT NULL REFERENCES libraries(id) ON DELETE CASCADE,
  root_id        TEXT REFERENCES roots(id) ON DELETE SET NULL,
  job_id         TEXT,
  source_path    TEXT NOT NULL,
  source_volume  TEXT,
  mode           TEXT NOT NULL,
  status         TEXT NOT NULL,
  counts_json    TEXT,
  started_at     INTEGER NOT NULL,
  finished_at    INTEGER,
  undone_at      INTEGER
);
"#;

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn v1_file(dir: &std::path::Path) {
    let conn = Connection::open(LibraryDb::path_in(dir)).unwrap();
    conn.execute_batch(SCHEMA_V1).unwrap();
    conn.execute_batch(
        "INSERT INTO meta VALUES ('created_by', '0.6.0');
         INSERT INTO libraries VALUES ('lib', 'Mi biblioteca', 'anbernic-stock', 1, 1);
         INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
           VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/Volumes/X/ROMS', 1);
         INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
           VALUES ('g1', 'r1', 'gc', 'A', 'GC/A.iso', 'file', 1, 1),
                  ('g2', 'r1', 'gc', 'B', 'GC/B.iso', 'file', 1, 1),
                  ('g3', 'r1', 'wii', 'C', 'WII/C.wbfs', 'file', 1, 1);
         INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
           VALUES ('g1', 'r1', 'GC/A.iso', 'rom', 10, 1, 1),
                  ('g2', 'r1', 'GC/B.iso', 'rom', 11, 1, 1),
                  ('g3', 'r1', 'WII/C.wbfs', 'rom', 12, 1, 1),
                  ('g3', 'r1', 'WII/C.png', 'art', 13, 1, 1),
                  ('g1', 'r1', 'GC/A.png', 'art', 14, 1, 1);
         INSERT INTO art_assets (game_id, slot, source, chosen, added_at) VALUES ('g1', 'cover', 'scan', 0, 1);",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", 1).unwrap();
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    let mut st = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .unwrap();
    let names: Vec<String> = st
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    names.iter().any(|n| n == column)
}

#[test]
fn v1_file_with_games_migrates_without_losing_rows() {
    let dir = tempfile::tempdir().unwrap();
    v1_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    // A v1 file goes through every step up to the current schema.
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(count(conn, "SELECT count(*) FROM libraries"), 1);
    assert_eq!(count(conn, "SELECT count(*) FROM roots"), 1);
    assert_eq!(count(conn, "SELECT count(*) FROM games"), 3);
    assert_eq!(count(conn, "SELECT count(*) FROM files"), 5);
    assert_eq!(count(conn, "SELECT count(*) FROM art_assets"), 1);
    let created_by: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'created_by'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(created_by, "0.6.0");
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
    for table in ["game_fields", "game_ext_ids", "game_sheet_state"] {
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
    for column in [
        "ext",
        "url",
        "asset_id",
        "author",
        "style",
        "width",
        "height",
        "animated",
        "chosen_at",
    ] {
        assert!(has_column(conn, "art_assets", column), "{column}");
    }
    // The backup is the v1 file, so a downgrade can restore it.
    let backup = &LibraryDb::backups(dir.path())[0];
    let old = Connection::open(dir.path().join("backups").join(&backup.name)).unwrap();
    let v: i32 = old
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
    assert_eq!(count(&old, "SELECT count(*) FROM games"), 3);
}

#[test]
fn second_open_is_a_no_op() {
    let dir = tempfile::tempdir().unwrap();
    v1_file(dir.path());
    drop(LibraryDb::open(dir.path()).unwrap());
    let before = LibraryDb::backups(dir.path()).len();
    drop(LibraryDb::open(dir.path()).unwrap());
    assert_eq!(LibraryDb::backups(dir.path()).len(), before);
}

#[test]
fn fresh_database_has_the_v2_tables() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let v: i32 = db
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    assert!(has_column(db.conn(), "art_assets", "author"));
    assert!(LibraryDb::backups(dir.path()).is_empty());
}

#[test]
fn newer_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = Connection::open(LibraryDb::path_in(dir.path())).unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn only_one_chosen_art_per_slot() {
    let dir = tempfile::tempdir().unwrap();
    v1_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute(
        "INSERT INTO art_assets (game_id, slot, source, chosen, added_at) VALUES ('g1', 'logo', 'user', 1, 2)",
        [],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO art_assets (game_id, slot, source, chosen, added_at) VALUES ('g1', 'logo', 'user', 1, 3)",
            [],
        )
        .is_err());
    // Another slot, or an unchosen row, is fine.
    conn.execute(
        "INSERT INTO art_assets (game_id, slot, source, chosen, added_at) VALUES ('g1', 'logo', 'scan', 0, 3)",
        [],
    )
    .unwrap();
}

#[test]
fn game_rows_cascade_to_sheet_tables() {
    let dir = tempfile::tempdir().unwrap();
    v1_file(dir.path());
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    conn.execute_batch(
        "INSERT INTO game_fields VALUES ('g1', 'developer', '', 'user', '{\"kind\":\"list\",\"items\":[\"X\"]}', 1);
         INSERT INTO game_ext_ids VALUES ('g1', 'igdb', 'user', '12', 1);
         INSERT INTO game_sheet_state VALUES ('g1', 1, NULL, NULL);
         DELETE FROM roots;",
    )
    .unwrap();
    assert_eq!(count(conn, "SELECT count(*) FROM game_fields"), 0);
    assert_eq!(count(conn, "SELECT count(*) FROM game_ext_ids"), 0);
    assert_eq!(count(conn, "SELECT count(*) FROM game_sheet_state"), 0);
}
