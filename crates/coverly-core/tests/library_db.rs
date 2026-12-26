//! The library database (library spec D1–D3, D21, §5.2): schema v1,
//! refusing newer and corrupt files, backups and restore.

use std::fs;
use std::path::Path;

use coverly_core::library::{LibraryDb, LibraryDbError, KEEP_BACKUPS, SCHEMA_VERSION};
use rusqlite::Connection;

fn raw(dir: &Path) -> Connection {
    Connection::open(LibraryDb::path_in(dir)).unwrap()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn creates_current_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let conn = db.conn();
    let version: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 11);
    for table in [
        "libraries",
        "roots",
        "games",
        "files",
        "art_assets",
        "save_files",
        "imports",
        "meta",
    ] {
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "table {table}");
    }
    let mode: String = conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let created_by: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'created_by'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(created_by, coverly_core::VERSION);
}

#[test]
fn open_existing_without_file_is_none_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("library");
    assert!(LibraryDb::open_existing(&lib).unwrap().is_none());
    assert!(!LibraryDb::exists(&lib));
    assert!(!lib.exists());
    assert!(listing(dir.path()).is_empty());
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path()).unwrap();
    {
        let conn = raw(dir.path());
        conn.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
            .unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
    }
    let path = LibraryDb::path_in(dir.path());
    let before = fs::read(&path).unwrap();
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let files = listing(dir.path());
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
    match LibraryDb::open_existing(dir.path()) {
        Err(LibraryDbError::Newer { found }) if found == SCHEMA_VERSION + 1 => {}
        other => panic!("expected Newer, got {:?}", other.map(|_| ())),
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), mtime);
    assert_eq!(listing(dir.path()), files);
}

#[test]
fn corrupt_file_is_left_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = LibraryDb::path_in(dir.path());
    fs::write(&path, b"not sqlite, not anything at all really").unwrap();
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Corrupt {
            newest_backup: None,
        }) => {}
        other => panic!("expected Corrupt, got {:?}", other.map(|_| ())),
    }
    assert_eq!(
        fs::read(&path).unwrap(),
        b"not sqlite, not anything at all really"
    );
    assert_eq!(listing(dir.path()), ["library.sqlite3"]);
}

#[test]
fn corrupt_file_names_the_newest_backup() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let backup = db.backup_at(1_766_000_000).unwrap();
    drop(db);
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(dir.path().join(format!("library.sqlite3{suffix}")));
    }
    fs::write(LibraryDb::path_in(dir.path()), b"garbage garbage garbage").unwrap();
    match LibraryDb::open(dir.path()) {
        Err(LibraryDbError::Corrupt {
            newest_backup: Some(b),
        }) => assert_eq!(b.name, backup.name),
        other => panic!("expected Corrupt, got {:?}", other.map(|_| ())),
    }
}

#[test]
fn a_newer_library_goes_back_to_the_newest_backup_this_build_opens() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = LibraryDb::open(dir.path()).unwrap();
    db.set_meta("mark", "before").unwrap();
    let old = db.backup_at(1_766_000_000).unwrap();
    db.set_meta("mark", "after").unwrap();
    db.conn()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    db.backup_at(1_766_000_100).unwrap();
    drop(db);
    fs::write(
        dir.path()
            .join("backups")
            .join("library-20270101-000000.sqlite3"),
        b"garbage",
    )
    .unwrap();
    let newer = fs::read(LibraryDb::path_in(dir.path())).unwrap();
    let files = listing(&dir.path().join("backups"));

    let found = LibraryDb::newest_usable_backup(dir.path()).unwrap();
    assert_eq!(found.name, old.name);
    assert_eq!(listing(&dir.path().join("backups")), files, "only read");

    let db = LibraryDb::restore(dir.path(), &found.name).unwrap();
    assert_eq!(db.meta("mark").unwrap().as_deref(), Some("before"));
    let aside = listing(dir.path())
        .into_iter()
        .find(|n| n.starts_with("library.sqlite3.replaced-"))
        .expect("the newer library is kept");
    assert_eq!(fs::read(dir.path().join(aside)).unwrap(), newer);
}

#[test]
fn no_backup_this_build_opens_is_none() {
    let dir = tempfile::tempdir().unwrap();
    assert!(LibraryDb::newest_usable_backup(dir.path()).is_none());
    let db = LibraryDb::open(dir.path()).unwrap();
    db.conn()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    db.backup_at(1_766_000_000).unwrap();
    assert!(LibraryDb::newest_usable_backup(dir.path()).is_none());
}

#[test]
fn migration_takes_a_backup_first() {
    let dir = tempfile::tempdir().unwrap();
    {
        let conn = raw(dir.path());
        conn.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('created_by', 'older');",
        )
        .unwrap();
    }
    let db = LibraryDb::open(dir.path()).unwrap();
    let version: i32 = db
        .conn()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(listing(&dir.path().join("backups")).len(), 1);
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
}

#[test]
fn fresh_database_takes_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let _db = LibraryDb::open(dir.path()).unwrap();
    assert!(LibraryDb::backups(dir.path()).is_empty());
}

#[test]
fn backup_rotation_keeps_seven() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let base = 1_766_000_000;
    for i in 0..9 {
        db.backup_at(base + i * 3_600).unwrap();
    }
    let backups = LibraryDb::backups(dir.path());
    assert_eq!(backups.len(), KEEP_BACKUPS);
    assert_eq!(backups[0].created_at, base + 8 * 3_600);
    assert_eq!(backups.last().unwrap().created_at, base + 2 * 3_600);
    assert!(backups
        .windows(2)
        .all(|w| w[0].created_at >= w[1].created_at));
    assert!(backups.iter().all(|b| b.bytes > 0));
}

#[test]
fn two_backups_in_one_second_both_kept() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let a = db.backup_at(1_766_000_000).unwrap();
    let b = db.backup_at(1_766_000_000).unwrap();
    assert_ne!(a.name, b.name);
    assert_eq!(LibraryDb::backups(dir.path()).len(), 2);
    assert_eq!(LibraryDb::backups(dir.path())[0].name, b.name);
}

#[test]
fn backup_daily_once_per_day() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    assert!(db.backup_daily().unwrap().is_some());
    assert!(db.backup_daily().unwrap().is_none());
    assert_eq!(LibraryDb::backups(dir.path()).len(), 1);
}

#[test]
fn restore_sets_current_aside() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = LibraryDb::open(dir.path()).unwrap();
    db.set_meta("marker", "before").unwrap();
    let backup = db.backup_now().unwrap();
    db.set_meta("marker", "after").unwrap();
    drop(db);
    let restored = LibraryDb::restore(dir.path(), &backup.name).unwrap();
    assert_eq!(restored.meta("marker").unwrap().as_deref(), Some("before"));
    assert!(listing(dir.path())
        .iter()
        .any(|n| n.starts_with("library.sqlite3.replaced-")));
    drop(restored);
    assert!(LibraryDb::open(dir.path()).is_ok());
}

#[test]
fn restore_of_an_unknown_backup_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let _db = LibraryDb::open(dir.path()).unwrap();
    for name in ["nope.sqlite3", "../library.sqlite3", "library-x.sqlite3"] {
        assert!(matches!(
            LibraryDb::restore(dir.path(), name),
            Err(LibraryDbError::NotFound)
        ));
    }
}

#[test]
fn reader_not_blocked_by_writer() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    let writer = raw(dir.path());
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    writer
        .execute(
            "INSERT INTO libraries (id, name, layout, created_at, updated_at) VALUES ('x', 'n', 'l', 0, 0)",
            [],
        )
        .unwrap();
    let n: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM libraries", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    writer.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn second_writer_times_out_busy() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = LibraryDb::open(dir.path()).unwrap();
    db.set_busy_timeout_ms(50).unwrap();
    let writer = raw(dir.path());
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(matches!(db.set_meta("k", "v"), Err(LibraryDbError::Busy)));
    writer.execute_batch("ROLLBACK").unwrap();
    db.set_meta("k", "v").unwrap();
}
