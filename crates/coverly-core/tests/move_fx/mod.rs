//! A library with several locations, each on its own fake volume, scanned
//! for real: shared by the tests that move games between them.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use coverly_core::library::moves::{plan_move, MovePreview, MoveRequest};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb, LibraryDbError};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::ScanOptions;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

pub struct Fx {
    pub tmp: TempDir,
    pub base: PathBuf,
    pub db: LibraryDb,
    pub fake: FakeResolver,
    pub systems: SystemDb,
    pub layout: Profile,
}

pub fn layout() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap()
}

/// One location per name, in its own fake volume with plenty of room.
pub fn fx(disks: &[&str]) -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    std::fs::create_dir_all(base.join("data")).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let mut roots = Vec::new();
    for name in disks {
        let root = base.join(name).join("R");
        std::fs::create_dir_all(&root).unwrap();
        fake.mount(&base.join(name), &format!("uuid:{name}"));
        fake.set_space(&format!("uuid:{name}"), 1_000_000_000, 900_000_000);
        roots.push(root);
    }
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &roots,
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    Fx {
        tmp,
        base,
        db,
        fake,
        systems: SystemDb::builtin(),
        layout: layout(),
    }
}

impl Fx {
    pub fn root(&self, disk: &str) -> PathBuf {
        self.base.join(disk).join("R")
    }

    pub fn id(&self, disk: &str) -> String {
        let root = self.root(disk);
        self.db
            .roots(&self.fake)
            .unwrap()
            .into_iter()
            .find(|r| r.last_path == root)
            .unwrap()
            .id
    }

    pub fn put(&self, disk: &str, rel: &str, body: &[u8]) -> PathBuf {
        let path = self.root(disk).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path
    }

    /// Reads the location again.
    pub fn rescan(&mut self, disk: &str, now: i64) {
        let scanned = snapshot::scan_root(
            &self.root(disk),
            &self.layout,
            &self.systems,
            &ScanOptions::default(),
        );
        let id = self.id(disk);
        snapshot::sync(&mut self.db, &id, &scanned, now).unwrap();
    }

    /// The id of the game at `rel` of `disk`.
    pub fn game(&self, disk: &str, rel: &str) -> String {
        let map = self.db.game_ids_by_path(&self.id(disk)).unwrap();
        map.get(rel)
            .unwrap_or_else(|| panic!("{rel} not in {:?}", map.keys()))
            .0
            .clone()
    }

    pub fn plan(&self, games: &[&str], to: &str) -> Result<MovePreview, LibraryDbError> {
        self.plan_exts(games, to, &[])
    }

    pub fn plan_exts(
        &self,
        games: &[&str],
        to: &str,
        exts: &[String],
    ) -> Result<MovePreview, LibraryDbError> {
        plan_move(
            &self.db,
            &self.fake,
            &self.layout,
            &self.systems,
            exts,
            &MoveRequest {
                games: games.iter().map(|g| g.to_string()).collect(),
                to: self.id(to),
            },
        )
    }

    pub fn unplug(&self, disk: &str) {
        self.fake.unmount(&self.base.join(disk));
        std::fs::rename(self.base.join(disk), self.base.join(format!("{disk}-away"))).unwrap();
    }

    pub fn plug(&self, disk: &str) {
        std::fs::rename(self.base.join(format!("{disk}-away")), self.base.join(disk)).unwrap();
        self.fake
            .mount(&self.base.join(disk), &format!("uuid:{disk}"));
    }
}

/// Every file below `dir` with its bytes, sorted.
pub fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                walk(&p, base, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                out.push((rel, std::fs::read(&p).unwrap_or_default()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}
