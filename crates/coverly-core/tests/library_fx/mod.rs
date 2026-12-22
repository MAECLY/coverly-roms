//! A library with one location on a fake removable card, shared by the
//! tanda C tests (tags, variants, player state, play import).
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

pub struct Fx {
    pub tmp: TempDir,
    pub base: PathBuf,
    pub card: PathBuf,
    pub db: LibraryDb,
    pub fake: FakeResolver,
    pub root: String,
}

pub fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    std::fs::create_dir_all(card.join("R")).unwrap();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[card.join("R")],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let root = db.roots(&fake).unwrap().remove(0).id;
    Fx {
        tmp,
        base,
        card,
        db,
        fake,
        root,
    }
}

pub fn game(system: &str, rel: &str, size: u64, mtime: i64) -> ScannedGame {
    game_kind(system, rel, size, mtime, GameKind::Base)
}

pub fn game_kind(system: &str, rel: &str, size: u64, mtime: i64, kind: GameKind) -> ScannedGame {
    let title = rel.rsplit('/').next().unwrap();
    let title = title.rsplit_once('.').map(|(a, _)| a).unwrap_or(title);
    ScannedGame {
        system_id: system.to_string(),
        title: title.to_string(),
        rel_path: rel.to_string(),
        kind,
        region: None,
        version: None,
        title_id: None,
        content_key: None,
        version_group: None,
        files: vec![ScannedFile {
            rel_path: rel.to_string(),
            role: FileRole::Rom,
            size,
            mtime_ns: mtime,
            crc32: None,
            version: None,
        }],
    }
}

pub fn sync(f: &mut Fx, games: Vec<ScannedGame>, now: i64) {
    snapshot::sync(
        &mut f.db,
        &f.root,
        &ScannedRoot {
            games,
            readable: true,
            unread: Vec::new(),
            sizes: Default::default(),
        },
        now,
    )
    .unwrap();
}

/// Ids of the games at `rels`, in that order.
pub fn ids(f: &Fx, rels: &[&str]) -> Vec<String> {
    let map = f.db.game_ids_by_path(&f.root).unwrap();
    rels.iter().map(|p| map[*p].0.clone()).collect()
}

pub fn three_games(f: &mut Fx) -> Vec<String> {
    sync(
        f,
        vec![
            game("snes", "SFC/a.sfc", 10, 1),
            game("snes", "SFC/b.sfc", 20, 2),
            game("gba", "GBA/c.gba", 30, 3),
        ],
        100,
    );
    ids(f, &["SFC/a.sfc", "SFC/b.sfc", "GBA/c.gba"])
}

/// A real scan of the location folder (what a rescan does).
pub fn rescan(f: &mut Fx, now: i64) {
    let r = f.card.join("R");
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let scanned = snapshot::scan_root(
        &r,
        &layout,
        &coverly_core::systems::SystemDb::builtin(),
        &coverly_core::scan::ScanOptions::default(),
    );
    snapshot::sync(&mut f.db, &f.root, &scanned, now).unwrap();
}

pub fn write_file(dir: &Path, rel: &str, body: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}
