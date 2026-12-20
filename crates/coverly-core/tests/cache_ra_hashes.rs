//! Cache schema v5 (tanda D spec §6.2): the RetroAchievements hash of a
//! file, memoised by volume, path, size, mtime and the port's version.

use std::path::{Path, PathBuf};

use coverly_core::cache::{Cache, RaHashRow, CACHE_FILE, SCHEMA_VERSION};
use tempfile::TempDir;

fn row(path: &str, hash: Option<&str>) -> RaHashRow {
    RaHashRow {
        volume_uuid: "uuid:CARD".into(),
        path: PathBuf::from(path),
        size: 1024,
        mtime_ns: 7,
        console: 7,
        version: 1,
        hash: hash.map(str::to_string),
        outcome: if hash.is_some() {
            "hashed"
        } else {
            "unsupported"
        }
        .into(),
    }
}

#[test]
fn put_and_get_by_stamp() {
    let cache = Cache::in_memory().unwrap();
    let r = row("/c/NES/a.nes", Some("6a2305a2b6675a97ff792709be1ca857"));
    cache.put_ra_hash(&r).unwrap();
    let got = cache
        .ra_hash("uuid:CARD", Path::new("/c/NES/a.nes"), 1024, 7, 1)
        .unwrap();
    assert_eq!(got, Some(r));
}

#[test]
fn other_mtime_or_version_misses() {
    let cache = Cache::in_memory().unwrap();
    cache.put_ra_hash(&row("/c/a.nes", Some("ab"))).unwrap();
    let p = Path::new("/c/a.nes");
    assert_eq!(cache.ra_hash("uuid:CARD", p, 1024, 8, 1).unwrap(), None);
    assert_eq!(cache.ra_hash("uuid:CARD", p, 1025, 7, 1).unwrap(), None);
    assert_eq!(cache.ra_hash("uuid:CARD", p, 1024, 7, 2).unwrap(), None);
    assert_eq!(cache.ra_hash("uuid:OTHER", p, 1024, 7, 1).unwrap(), None);
}

#[test]
fn v4_cache_migrates_and_keeps_kv() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join(CACHE_FILE);
    {
        let cache = Cache::open(&path).unwrap();
        cache
            .put_json("ns", "k", &serde_json::json!({"a": 1}), None)
            .unwrap();
    }
    {
        // Back to v4 without the new table, as a tanda C build left it.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("DROP TABLE ra_hashes;").unwrap();
        conn.pragma_update(None, "user_version", 4).unwrap();
    }
    let cache = Cache::open(&path).unwrap();
    let v = cache.get_json::<serde_json::Value>("ns", "k").unwrap();
    assert!(v.is_some(), "kv kept across the migration");
    cache.put_ra_hash(&row("/c/a.nes", Some("ab"))).unwrap();
    drop(cache);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let uv: i32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(uv, SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 5);
}

#[test]
fn reverse_lookup_by_hash() {
    let cache = Cache::in_memory().unwrap();
    cache.put_ra_hash(&row("/c/b.nes", Some("ab"))).unwrap();
    cache.put_ra_hash(&row("/c/a.nes", Some("ab"))).unwrap();
    cache.put_ra_hash(&row("/c/z.nes", Some("cd"))).unwrap();
    cache.put_ra_hash(&row("/c/u.nes", None)).unwrap();
    assert_eq!(
        cache.paths_with_ra_hash("ab").unwrap(),
        vec![
            ("uuid:CARD".to_string(), PathBuf::from("/c/a.nes")),
            ("uuid:CARD".to_string(), PathBuf::from("/c/b.nes")),
        ]
    );
}
