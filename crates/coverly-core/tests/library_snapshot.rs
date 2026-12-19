//! Root snapshots (library spec D11, D12, §5.5): what a scan found is kept
//! in the database with stable game ids, so an unplugged root can still be
//! browsed.

mod common;

use std::path::{Path, PathBuf};

use common::write;
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot, SyncOutcome,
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
            missing: 0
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
            missing: 0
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
            missing: 1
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
