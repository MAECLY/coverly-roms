//! The library's art store and each game's chosen art (tanda B B13–B15).

use std::io::Cursor;

use coverly_core::library::art_store::{
    keep, keep_capped, path_of, ArtStoreError, KeptArt, ART_DIR,
};
use coverly_core::library::LibraryDb;
use coverly_core::profiles::Media;

fn png(w: u32, shade: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, w, image::Rgba([shade, 0, 0, 255]));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn db() -> (tempfile::TempDir, LibraryDb) {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open(dir.path()).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO libraries VALUES ('lib', 'B', 'coverly-library', 1, 1);
             INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
               VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/x', 1);
             INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at, missing_since)
               VALUES ('g1', 'r1', 'gba', 'Golden Sun', 'GBA/Golden Sun.gba', 'base', 1, 1, NULL);",
        )
        .unwrap();
    (dir, db)
}

#[test]
fn keep_is_content_addressed_and_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = png(4, 10);
    let a = keep(dir.path(), &bytes, "png").unwrap();
    let b = keep(dir.path(), &bytes, "png").unwrap();
    assert_eq!(a, b);
    let path = path_of(dir.path(), &a, "png").unwrap();
    assert_eq!(
        path,
        dir.path()
            .join(ART_DIR)
            .join(&a[..2])
            .join(format!("{a}.png"))
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let files: Vec<_> = walk(&dir.path().join(ART_DIR));
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(
        keep(dir.path(), b"not an image", "png"),
        Err(ArtStoreError::BadImage)
    );
    assert_eq!(
        keep(dir.path(), &bytes, "exe"),
        Err(ArtStoreError::BadImage)
    );
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

#[test]
fn store_refuses_past_cap_without_evicting() {
    let dir = tempfile::tempdir().unwrap();
    let first = png(4, 1);
    let cap = first.len() as u64 + 10;
    let a = keep_capped(dir.path(), &first, "png", cap).unwrap();
    assert_eq!(
        keep_capped(dir.path(), &png(8, 2), "png", cap),
        Err(ArtStoreError::Full)
    );
    assert!(path_of(dir.path(), &a, "png").unwrap().is_file());
    // The same image again is no new byte.
    assert_eq!(keep_capped(dir.path(), &first, "png", cap).unwrap(), a);
}

#[test]
fn path_of_rejects_traversal() {
    let d = std::path::Path::new("/lib");
    let ok = "0123456789abcdef0123456789abcdef01234567";
    assert!(path_of(d, ok, "png").is_some());
    for bad in [
        "../x",
        "0123456789ABCDEF0123456789ABCDEF01234567",
        "0123456789abcdef0123456789abcdef0123456",
        "0123456789abcdef0123456789abcdef0123456/",
        "",
    ] {
        assert!(path_of(d, bad, "png").is_none(), "{bad}");
    }
    assert!(path_of(d, ok, "../png").is_none());
}

#[test]
fn choosing_replaces_previous_choice_of_slot() {
    let (_d, mut db) = db();
    let one = "1111111111111111111111111111111111111111";
    let two = "2222222222222222222222222222222222222222";
    db.choose_art(
        "g1",
        &KeptArt::stored(Media::Logo, one, "png", "steamgriddb"),
        5,
    )
    .unwrap();
    let mut second = KeptArt::stored(Media::Logo, two, "webp", "steamgriddb");
    second.author = Some("someone".into());
    second.asset_id = Some(42);
    second.size = Some((800, 400));
    db.choose_art("g1", &second, 6).unwrap();
    db.choose_art(
        "g1",
        &KeptArt::stored(Media::Background, one, "png", "upload"),
        7,
    )
    .unwrap();
    let chosen = db.chosen_art("g1").unwrap();
    assert_eq!(chosen.len(), 2);
    assert_eq!(chosen[0].slot, Media::Background);
    let logo = &chosen[1];
    assert_eq!(logo.slot, Media::Logo);
    assert_eq!(logo.sha1.as_deref(), Some(two));
    assert_eq!(logo.ext.as_deref(), Some("webp"));
    assert_eq!(logo.author.as_deref(), Some("someone"));
    assert_eq!(logo.asset_id, Some(42));
    assert_eq!(logo.size, Some((800, 400)));
    assert_eq!(logo.chosen_at, Some(6));
    assert!(db.unchoose_art("g1", Media::Logo).unwrap());
    assert!(!db.unchoose_art("g1", Media::Logo).unwrap());
    assert_eq!(db.chosen_art("g1").unwrap().len(), 1);
}

#[test]
fn scan_rows_never_mark_chosen() {
    let (_d, mut db) = db();
    db.record_scan_art("g1", &[Media::Cover, Media::Screenshot], 3)
        .unwrap();
    assert!(db.chosen_art("g1").unwrap().is_empty());
    let one = "1111111111111111111111111111111111111111";
    db.choose_art(
        "g1",
        &KeptArt::stored(Media::Cover, one, "png", "libretro"),
        4,
    )
    .unwrap();
    db.record_scan_art("g1", &[Media::Cover], 5).unwrap();
    let chosen = db.chosen_art("g1").unwrap();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].source, "libretro");
    let scans: i64 = db
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM art_assets WHERE source = 'scan'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(scans, 1);
}
