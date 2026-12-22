//! Root snapshots (library spec D11, D12, §5.5): what a scan found is kept
//! in the database with stable game ids, so an unplugged root can still be
//! browsed.

mod common;

use std::path::{Path, PathBuf};

use common::write;
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, MovedGame, ScannedFile, ScannedGame, ScannedRoot, SyncOutcome,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb, RootState};
use coverly_core::profiles::builtin_profiles;
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    roots: Vec<String>,
}

fn fx(n_roots: usize) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    let paths: Vec<PathBuf> = (0..n_roots)
        .map(|i| {
            let p = card.join(format!("R{i}"));
            std::fs::create_dir_all(&p).unwrap();
            // One location per disk (storage spec S22).
            if i > 0 {
                fake.mount(&p, &format!("uuid:CARD{i}"));
            }
            p
        })
        .collect();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &paths,
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let roots = db.roots(&fake).unwrap().into_iter().map(|r| r.id).collect();
    Fx {
        _tmp: tmp,
        base,
        db,
        fake,
        roots,
    }
}

fn file(rel: &str, size: u64) -> ScannedFile {
    ScannedFile {
        rel_path: rel.to_string(),
        role: FileRole::Rom,
        size,
        mtime_ns: 1,
        crc32: None,
        version: None,
    }
}

fn game(system: &str, rel: &str, size: u64) -> ScannedGame {
    ScannedGame {
        system_id: system.to_string(),
        title: Path::new(rel)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        rel_path: rel.to_string(),
        kind: GameKind::Base,
        region: None,
        version: None,
        title_id: None,
        content_key: None,
        version_group: None,
        files: vec![file(rel, size)],
    }
}

fn root(games: Vec<ScannedGame>) -> ScannedRoot {
    ScannedRoot {
        games,
        readable: true,
        unread: Vec::new(),
        sizes: Default::default(),
    }
}

/// `(rel_path, id)` of present games of `root_id`, sorted.
fn ids(db: &LibraryDb, root_id: &str) -> Vec<(String, String)> {
    let mut stmt = db
        .conn()
        .prepare("SELECT rel_path, id FROM games WHERE root_id = ?1 AND missing_since IS NULL ORDER BY rel_path")
        .unwrap();
    stmt.query_map([root_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

fn id_of(db: &LibraryDb, root_id: &str, rel: &str) -> String {
    db.conn()
        .query_row(
            "SELECT id FROM games WHERE root_id = ?1 AND rel_path = ?2",
            [root_id, rel],
            |r| r.get(0),
        )
        .unwrap()
}

fn missing_since(db: &LibraryDb, id: &str) -> Option<i64> {
    db.conn()
        .query_row("SELECT missing_since FROM games WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap()
}

#[test]
fn from_scan_flat_root() {
    let tmp = TempDir::new().unwrap();
    let r = tmp.path();
    write(r, "SFC/Zelda (USA).sfc", "zelda");
    write(r, "SFC/Imgs/Zelda (USA).png", "png");
    write(r, "PS4/Game/Game.pkg", "base-pkg-bytes");
    write(r, "PS4/Game/Updates/Game (v1.01).pkg", "update");
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let scanned = snapshot::scan_root(r, &layout, &SystemDb::builtin(), &ScanOptions::default());
    assert!(scanned.readable);
    let mut games: Vec<&ScannedGame> = scanned.games.iter().collect();
    games.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    assert_eq!(games.len(), 2, "{games:#?}");
    let ps4 = games[0];
    assert_eq!(ps4.system_id, "ps4");
    assert_eq!(ps4.rel_path, "PS4/Game/Game.pkg");
    assert_eq!(ps4.kind, GameKind::Folder);
    assert_eq!(ps4.title, "Game");
    let update = ps4
        .files
        .iter()
        .find(|f| f.rel_path == "PS4/Game/Updates/Game (v1.01).pkg")
        .expect("update file");
    assert_eq!(update.role, FileRole::Update);
    assert_eq!(update.size, 6);
    let snes = games[1];
    assert_eq!(snes.system_id, "snes");
    assert_eq!(snes.kind, GameKind::Base);
    assert_eq!(snes.files.len(), 1);
    assert_eq!(snes.files[0].size, 5);
}

#[test]
fn missing_roms_folder_is_unreadable() {
    let tmp = TempDir::new().unwrap();
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "anbernic-stock")
        .unwrap();
    let gone = tmp.path().join("gone");
    let scanned = snapshot::scan_root(
        &gone,
        &layout,
        &SystemDb::builtin(),
        &ScanOptions::default(),
    );
    assert!(!scanned.readable);
}

#[test]
fn first_sync_inserts() {
    let mut f = fx(1);
    let out = snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![
            game("snes", "SFC/a.sfc", 10),
            game("gba", "GBA/b.gba", 20),
        ]),
        100,
    )
    .unwrap();
    assert_eq!(
        out,
        SyncOutcome::Synced {
            inserted: 2,
            updated: 0,
            missing: 0,
            moved: vec![]
        }
    );
    assert_eq!(ids(&f.db, &f.roots[0]).len(), 2);
}

#[test]
fn second_sync_no_change_keeps_ids() {
    let mut f = fx(1);
    let scanned = root(vec![
        game("snes", "SFC/a.sfc", 10),
        game("gba", "GBA/b.gba", 20),
    ]);
    snapshot::sync(&mut f.db, &f.roots[0], &scanned, 100).unwrap();
    let before = ids(&f.db, &f.roots[0]);
    let out = snapshot::sync(&mut f.db, &f.roots[0], &scanned, 200).unwrap();
    assert_eq!(
        out,
        SyncOutcome::Synced {
            inserted: 0,
            updated: 2,
            missing: 0,
            moved: vec![]
        }
    );
    assert_eq!(ids(&f.db, &f.roots[0]), before);
}

#[test]
fn renamed_file_keeps_id_by_content_key() {
    let mut f = fx(1);
    let mut a = game("snes", "SFC/a.sfc", 10);
    a.content_key = Some("1234abcd:10".into());
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![a.clone()]), 100).unwrap();
    let id = id_of(&f.db, &f.roots[0], "SFC/a.sfc");
    let mut renamed = game("snes", "SFC/A (USA).sfc", 10);
    renamed.content_key = a.content_key.clone();
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![renamed]), 200).unwrap();
    assert_eq!(id_of(&f.db, &f.roots[0], "SFC/A (USA).sfc"), id);
    assert_eq!(ids(&f.db, &f.roots[0]).len(), 1);
}

#[test]
fn moved_console_game_keeps_id_by_title_id() {
    let mut f = fx(1);
    let mut g = game("ps4", "PS4/Downloads/x.pkg", 10);
    g.title_id = Some("CUSA00001".into());
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![g.clone()]), 100).unwrap();
    let id = id_of(&f.db, &f.roots[0], "PS4/Downloads/x.pkg");
    let mut moved = game("ps4", "PS4/Game/Game.pkg", 10);
    moved.title_id = g.title_id.clone();
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![moved]), 200).unwrap();
    assert_eq!(id_of(&f.db, &f.roots[0], "PS4/Game/Game.pkg"), id);
}

#[test]
fn vanished_game_marked_missing_then_cleared() {
    let mut f = fx(1);
    let a = game("snes", "SFC/a.sfc", 10);
    let b = game("gba", "GBA/b.gba", 20);
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![a.clone(), b.clone()]),
        100,
    )
    .unwrap();
    let id_b = id_of(&f.db, &f.roots[0], "GBA/b.gba");
    let out = snapshot::sync(&mut f.db, &f.roots[0], &root(vec![a.clone()]), 200).unwrap();
    assert_eq!(
        out,
        SyncOutcome::Synced {
            inserted: 0,
            updated: 1,
            missing: 1,
            moved: vec![]
        }
    );
    assert_eq!(missing_since(&f.db, &id_b), Some(200));
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![a, b]), 300).unwrap();
    assert_eq!(missing_since(&f.db, &id_b), None);
    assert_eq!(id_of(&f.db, &f.roots[0], "GBA/b.gba"), id_b);
}

#[test]
fn other_roots_untouched() {
    let mut f = fx(2);
    snapshot::sync(
        &mut f.db,
        &f.roots[1],
        &root(vec![game("gba", "GBA/b.gba", 20)]),
        100,
    )
    .unwrap();
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 10)]),
        200,
    )
    .unwrap();
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![]), 300).unwrap();
    let other = ids(&f.db, &f.roots[1]);
    assert_eq!(other.len(), 1);
    assert_eq!(missing_since(&f.db, &other[0].1), None);
}

#[test]
fn unreadable_root_skips_sync() {
    let mut f = fx(1);
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 10)]),
        100,
    )
    .unwrap();
    let out = snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &ScannedRoot {
            games: vec![],
            readable: false,
            unread: Vec::new(),
            sizes: Default::default(),
        },
        200,
    )
    .unwrap();
    assert_eq!(out, SyncOutcome::Skipped);
    assert_eq!(ids(&f.db, &f.roots[0]).len(), 1);
}

#[test]
fn root_counts_updated() {
    let mut f = fx(1);
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![
            game("snes", "SFC/a.sfc", 10),
            game("gba", "GBA/b.gba", 20),
        ]),
        100,
    )
    .unwrap();
    let r = &f.db.roots(&f.fake).unwrap()[0];
    assert_eq!((r.games, r.bytes, r.last_scan_at), (2, 30, Some(100)));
}

#[test]
fn remount_keeps_game_ids() {
    let mut f = fx(1);
    let scanned = root(vec![
        game("snes", "SFC/a.sfc", 10),
        game("gba", "GBA/b.gba", 20),
    ]);
    snapshot::sync(&mut f.db, &f.roots[0], &scanned, 100).unwrap();
    let before = ids(&f.db, &f.roots[0]);
    // The card comes back as `Card 1`.
    let card = f.base.join("Card");
    let card1 = f.base.join("Card 1");
    std::fs::rename(&card, &card1).unwrap();
    f.fake.unmount(&card);
    f.fake.mount(&card1, "uuid:CARD");
    let status = f.db.refresh_roots(&f.fake).unwrap().remove(0);
    assert_eq!(status.state, RootState::Online);
    assert_eq!(status.path, Some(card1.join("R0")));
    snapshot::sync(&mut f.db, &f.roots[0], &scanned, 200).unwrap();
    assert_eq!(ids(&f.db, &f.roots[0]), before);
}

#[test]
fn load_returns_present_rows_only() {
    let mut f = fx(1);
    let mut a = game("snes", "SFC/a.sfc", 10);
    a.region = Some("USA".into());
    a.files.push(ScannedFile {
        role: FileRole::DiscMember,
        ..file("SFC/a.bin", 4)
    });
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![a.clone(), game("gba", "GBA/b.gba", 20)]),
        100,
    )
    .unwrap();
    snapshot::sync(&mut f.db, &f.roots[0], &root(vec![a.clone()]), 200).unwrap();
    let loaded = snapshot::load(&f.db, &f.roots[0]).unwrap();
    assert!(loaded.readable);
    assert_eq!(loaded.games.len(), 1);
    let g = &loaded.games[0];
    assert_eq!(g.rel_path, "SFC/a.sfc");
    assert_eq!(g.region.as_deref(), Some("USA"));
    assert_eq!(g.files.len(), 2);
    assert!(g.files.iter().any(|f| f.role == FileRole::DiscMember));
}

/// A game whose primary file has this size and mtime.
fn game_at(system: &str, rel: &str, size: u64, mtime_ns: i64) -> ScannedGame {
    let mut g = game(system, rel, size);
    g.files[0].mtime_ns = mtime_ns;
    g
}

fn moved_of(out: &SyncOutcome) -> Vec<MovedGame> {
    match out {
        SyncOutcome::Synced { moved, .. } => moved.clone(),
        SyncOutcome::Skipped => panic!("skipped"),
    }
}

#[test]
fn rename_keeps_game_id() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at(
            "gamecube",
            "GC/A.iso",
            1_459_978_240,
            1_700_000_000_123,
        )]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "GC/A.iso");
    let out = snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at(
            "gamecube",
            "GC/B.iso",
            1_459_978_240,
            1_700_000_000_123,
        )]),
        200,
    )
    .unwrap();
    assert_eq!(id_of(&f.db, &r, "GC/B.iso"), id);
    assert_eq!(ids(&f.db, &r).len(), 1);
    assert_eq!(
        moved_of(&out),
        vec![MovedGame {
            game_id: id.clone(),
            from: "GC/A.iso".into(),
            to: "GC/B.iso".into()
        }]
    );
    assert!(matches!(
        out,
        SyncOutcome::Synced {
            inserted: 0,
            updated: 1,
            missing: 0,
            ..
        }
    ));
    // A third sync with no change reports no move.
    let out = snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at(
            "gamecube",
            "GC/B.iso",
            1_459_978_240,
            1_700_000_000_123,
        )]),
        300,
    )
    .unwrap();
    assert!(moved_of(&out).is_empty());
}

#[test]
fn move_to_subfolder_keeps_game_id() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("wii", "WII/Zelda.wbfs", 4_000, 77)]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "WII/Zelda.wbfs");
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at(
            "wii",
            "WII/Zelda [RZDP01]/Zelda.wbfs",
            4_000,
            77,
        )]),
        200,
    )
    .unwrap();
    assert_eq!(id_of(&f.db, &r, "WII/Zelda [RZDP01]/Zelda.wbfs"), id);
}

#[test]
fn renamed_game_that_was_missing_comes_back_with_its_id() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gba", "GBA/a.gba", 9, 5)]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "GBA/a.gba");
    snapshot::sync(&mut f.db, &r, &root(vec![]), 200).unwrap();
    assert_eq!(missing_since(&f.db, &id), Some(200));
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gba", "GBA/b.gba", 9, 5)]),
        300,
    )
    .unwrap();
    assert_eq!(id_of(&f.db, &r, "GBA/b.gba"), id);
    assert_eq!(missing_since(&f.db, &id), None);
}

#[test]
fn size_mtime_match_requires_uniqueness_on_both_sides() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    // Two old games with the same size and mtime, both renamed.
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![
            game_at("gamecube", "GC/1.iso", 100, 7),
            game_at("gamecube", "GC/2.iso", 100, 7),
        ]),
        100,
    )
    .unwrap();
    let old1 = id_of(&f.db, &r, "GC/1.iso");
    let old2 = id_of(&f.db, &r, "GC/2.iso");
    let out = snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![
            game_at("gamecube", "GC/one.iso", 100, 7),
            game_at("gamecube", "GC/two.iso", 100, 7),
        ]),
        200,
    )
    .unwrap();
    let new1 = id_of(&f.db, &r, "GC/one.iso");
    let new2 = id_of(&f.db, &r, "GC/two.iso");
    for n in [&new1, &new2] {
        assert_ne!(n, &old1);
        assert_ne!(n, &old2);
    }
    assert_eq!(missing_since(&f.db, &old1), Some(200));
    assert_eq!(missing_since(&f.db, &old2), Some(200));
    assert!(moved_of(&out).is_empty());

    // One old game, two new ones that look the same: no match either.
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gamecube", "GC/1.iso", 100, 7)]),
        100,
    )
    .unwrap();
    let old = id_of(&f.db, &r, "GC/1.iso");
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![
            game_at("gamecube", "GC/a.iso", 100, 7),
            game_at("gamecube", "GC/b.iso", 100, 7),
        ]),
        200,
    )
    .unwrap();
    assert_ne!(id_of(&f.db, &r, "GC/a.iso"), old);
    assert_ne!(id_of(&f.db, &r, "GC/b.iso"), old);
}

#[test]
fn different_system_or_size_never_matches() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gamecube", "GC/A.iso", 100, 7)]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "GC/A.iso");
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("wii", "WII/A.iso", 100, 7)]),
        200,
    )
    .unwrap();
    assert_ne!(id_of(&f.db, &r, "WII/A.iso"), id);
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gamecube", "GC/B.iso", 101, 7)]),
        300,
    )
    .unwrap();
    assert_ne!(id_of(&f.db, &r, "GC/B.iso"), id);
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gamecube", "GC/C.iso", 100, 8)]),
        400,
    )
    .unwrap();
    assert_ne!(id_of(&f.db, &r, "GC/C.iso"), id);
}

#[test]
fn empty_files_never_match_by_size() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gba", "GBA/a.gba", 0, 7)]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "GBA/a.gba");
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gba", "GBA/b.gba", 0, 7)]),
        200,
    )
    .unwrap();
    assert_ne!(id_of(&f.db, &r, "GBA/b.gba"), id);
}

#[test]
fn rows_under_unread_folders_are_not_reused() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    snapshot::sync(
        &mut f.db,
        &r,
        &root(vec![game_at("gba", "GBA/Old/a.gba", 9, 5)]),
        100,
    )
    .unwrap();
    let id = id_of(&f.db, &r, "GBA/Old/a.gba");
    let mut scanned = root(vec![game_at("gba", "GBA/b.gba", 9, 5)]);
    scanned.unread = vec!["GBA/Old".into()];
    snapshot::sync(&mut f.db, &r, &scanned, 200).unwrap();
    assert_ne!(id_of(&f.db, &r, "GBA/b.gba"), id);
    // The unread row is not marked missing either (A.2 D36).
    assert_eq!(missing_since(&f.db, &id), None);
}

#[test]
fn folder_game_matches_by_its_largest_file() {
    let mut f = fx(1);
    let r = f.roots[0].clone();
    let folder = |rel: &str| ScannedGame {
        kind: GameKind::Folder,
        files: vec![
            ScannedFile {
                rel_path: format!("{rel}/game.bin"),
                role: FileRole::Rom,
                size: 5_000,
                mtime_ns: 42,
                crc32: None,
                version: None,
            },
            ScannedFile {
                rel_path: format!("{rel}/game.cue"),
                role: FileRole::Rom,
                size: 90,
                mtime_ns: 43,
                crc32: None,
                version: None,
            },
        ],
        ..game("psx", &format!("{rel}.x"), 1)
    };
    let mut a = folder("PSX/Game A");
    a.rel_path = "PSX/Game A".into();
    snapshot::sync(&mut f.db, &r, &root(vec![a]), 100).unwrap();
    let id = id_of(&f.db, &r, "PSX/Game A");
    let mut b = folder("PSX/Game B");
    b.rel_path = "PSX/Game B".into();
    snapshot::sync(&mut f.db, &r, &root(vec![b]), 200).unwrap();
    assert_eq!(id_of(&f.db, &r, "PSX/Game B"), id);
}

fn file_row(db: &LibraryDb, rel: &str) -> (Option<String>, Option<i64>) {
    db.conn()
        .query_row(
            "SELECT crc32, changed_at FROM files WHERE rel_path = ?1",
            [rel],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

#[test]
fn changed_file_clears_crc_and_marks_changed_at() {
    let mut f = fx(1);
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 10)]),
        100,
    )
    .unwrap();
    f.db.conn()
        .execute(
            "UPDATE files SET crc32 = 'AAAAAAAA' WHERE rel_path = 'SFC/a.sfc'",
            [],
        )
        .unwrap();
    // Same name, new size: the stored CRC belongs to the old bytes.
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 11)]),
        200,
    )
    .unwrap();
    assert_eq!(file_row(&f.db, "SFC/a.sfc"), (None, Some(200)));
    // New mtime only also counts as a change.
    f.db.conn()
        .execute(
            "UPDATE files SET crc32 = 'BBBBBBBB', changed_at = NULL WHERE rel_path = 'SFC/a.sfc'",
            [],
        )
        .unwrap();
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game_at("snes", "SFC/a.sfc", 11, 9)]),
        300,
    )
    .unwrap();
    assert_eq!(file_row(&f.db, "SFC/a.sfc"), (None, Some(300)));
}

#[test]
fn unchanged_file_keeps_crc_and_no_mark() {
    let mut f = fx(1);
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 10)]),
        100,
    )
    .unwrap();
    f.db.conn()
        .execute(
            "UPDATE files SET crc32 = 'AAAAAAAA' WHERE rel_path = 'SFC/a.sfc'",
            [],
        )
        .unwrap();
    snapshot::sync(
        &mut f.db,
        &f.roots[0],
        &root(vec![game("snes", "SFC/a.sfc", 10)]),
        200,
    )
    .unwrap();
    assert_eq!(
        file_row(&f.db, "SFC/a.sfc"),
        (Some("AAAAAAAA".into()), None)
    );
}

/// Found with real data: the warning about a cue that names a deleted track
/// made its whole folder «not readable», so nothing in it was ever missing.
#[test]
fn a_deleted_track_is_marked_missing() {
    let mut f = fx(1);
    let dir = tempfile::TempDir::new().unwrap();
    let ps = dir.path().join("PS");
    std::fs::create_dir_all(&ps).unwrap();
    std::fs::write(
        ps.join("Game (USA).cue"),
        "FILE \"Game (USA) (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n\
         FILE \"Game (USA) (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n",
    )
    .unwrap();
    for n in ["Game (USA) (Track 1).bin", "Game (USA) (Track 2).bin"] {
        std::fs::write(ps.join(n), n).unwrap();
    }
    std::fs::write(ps.join("Other (USA).iso"), "other").unwrap();
    let systems = coverly_core::systems::SystemDb::builtin();
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let read = || snapshot::scan_root(dir.path(), &layout, &systems, &Default::default());
    snapshot::sync(&mut f.db, &f.roots[0], &read(), 100).unwrap();
    std::fs::remove_file(ps.join("Game (USA) (Track 2).bin")).unwrap();
    std::fs::remove_file(ps.join("Other (USA).iso")).unwrap();
    let scanned = read();
    assert!(scanned.unread.is_empty(), "{:?}", scanned.unread);
    snapshot::sync(&mut f.db, &f.roots[0], &scanned, 200).unwrap();
    let mut stmt =
        f.db.conn()
            .prepare("SELECT rel_path FROM files WHERE missing_since IS NOT NULL ORDER BY rel_path")
            .unwrap();
    let missing: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert_eq!(
        missing,
        ["PS/Game (USA) (Track 2).bin", "PS/Other (USA).iso"]
    );
}
