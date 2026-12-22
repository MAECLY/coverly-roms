//! A drive pulled mid-scan, or a system folder that fails to list, never
//! marks games missing (library A.2 D36, review F3).

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot, SyncOutcome,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb, RootStatus};
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    card: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    id: String,
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("TinyExt");
    let roms = card.join("Arcade");
    fs::create_dir_all(&roms).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:TINY");
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[roms],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let id = db.roots(&fake).unwrap()[0].id.clone();
    Fx {
        _tmp: tmp,
        base,
        card,
        db,
        fake,
        id,
    }
}

fn game(system: &str, rel: &str) -> ScannedGame {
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
        files: vec![ScannedFile {
            rel_path: rel.to_string(),
            role: FileRole::Rom,
            size: 10,
            mtime_ns: 1,
            crc32: None,
            version: None,
        }],
    }
}

fn scanned(games: Vec<ScannedGame>, unread: &[&str]) -> ScannedRoot {
    ScannedRoot {
        games,
        readable: true,
        unread: unread.iter().map(|s| s.to_string()).collect(),
        sizes: Default::default(),
    }
}

fn missing(db: &LibraryDb) -> Vec<String> {
    let mut stmt = db
        .conn()
        .prepare("SELECT rel_path FROM games WHERE missing_since IS NOT NULL ORDER BY rel_path")
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn ids(db: &LibraryDb) -> Vec<(String, String)> {
    let mut stmt = db
        .conn()
        .prepare("SELECT rel_path, id FROM games ORDER BY rel_path")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

impl Fx {
    fn status(&self) -> RootStatus {
        self.db.resolve_root(&self.id, &self.fake).unwrap()
    }

    fn first_sync(&mut self) {
        let before = self.status();
        let first = scanned(
            vec![game("ps4", "PS4/A/A.pkg"), game("snes", "SNES/b.sfc")],
            &[],
        );
        let out = snapshot::sync_checked(&mut self.db, &before, &first, &self.fake, 100).unwrap();
        assert!(matches!(out, SyncOutcome::Synced { inserted: 2, .. }));
    }
}

#[test]
fn sync_checked_skips_when_location_vanished() {
    let mut f = fx();
    f.first_sync();
    let before = f.status();
    // The drive is pulled after the scan, before the sync.
    f.fake.unmount(&f.card);
    fs::rename(&f.card, f.base.join("away")).unwrap();
    let empty = scanned(vec![], &[]);
    let out = snapshot::sync_checked(&mut f.db, &before, &empty, &f.fake, 200).unwrap();
    assert_eq!(out, SyncOutcome::Skipped);
    assert!(missing(&f.db).is_empty());
}

#[test]
fn sync_checked_skips_when_remounted_elsewhere() {
    let mut f = fx();
    f.first_sync();
    let before = f.status();
    f.fake.unmount(&f.card);
    let other = f.base.join("TinyExt 1");
    fs::rename(&f.card, &other).unwrap();
    f.fake.mount(&other, "uuid:TINY");
    let empty = scanned(vec![], &[]);
    let out = snapshot::sync_checked(&mut f.db, &before, &empty, &f.fake, 200).unwrap();
    assert_eq!(out, SyncOutcome::Skipped);
    assert!(missing(&f.db).is_empty());
}

#[test]
fn sync_checked_skips_when_another_volume_took_the_path() {
    let mut f = fx();
    f.first_sync();
    let before = f.status();
    f.fake.unmount(&f.card);
    f.fake.mount(&f.card, "uuid:OTHER");
    let empty = scanned(vec![], &[]);
    let out = snapshot::sync_checked(&mut f.db, &before, &empty, &f.fake, 200).unwrap();
    assert_eq!(out, SyncOutcome::Skipped);
    assert!(missing(&f.db).is_empty());
}

#[test]
fn unread_folder_keeps_games() {
    let mut f = fx();
    let before = f.status();
    let first = scanned(
        vec![
            game("ps4", "PS4/A/A.pkg"),
            game("snes", "SNES/b.sfc"),
            game("snes", "SNES/c.sfc"),
        ],
        &[],
    );
    snapshot::sync_checked(&mut f.db, &before, &first, &f.fake, 100).unwrap();
    // PS4 could not be listed; SNES/c.sfc is really gone.
    let second = scanned(vec![game("snes", "SNES/b.sfc")], &["PS4"]);
    let now = f.status();
    snapshot::sync_checked(&mut f.db, &now, &second, &f.fake, 200).unwrap();
    assert_eq!(missing(&f.db), ["SNES/c.sfc"]);
}

#[test]
fn unread_prefix_is_a_whole_folder() {
    let mut f = fx();
    let before = f.status();
    let first = scanned(
        vec![game("ps4", "PS4/A/A.pkg"), game("ps4", "PS44/x.pkg")],
        &[],
    );
    snapshot::sync_checked(&mut f.db, &before, &first, &f.fake, 100).unwrap();
    let second = scanned(vec![], &["PS4"]);
    let now = f.status();
    snapshot::sync_checked(&mut f.db, &now, &second, &f.fake, 200).unwrap();
    assert_eq!(missing(&f.db), ["PS44/x.pkg"]);
}

#[test]
fn sync_checked_syncs_when_stable() {
    let mut f = fx();
    f.first_sync();
    let status = f.status();
    assert_eq!(status.last_scan_at, Some(100));
    let second = scanned(vec![game("snes", "SNES/b.sfc")], &[]);
    let out = snapshot::sync_checked(&mut f.db, &status, &second, &f.fake, 300).unwrap();
    assert!(matches!(out, SyncOutcome::Synced { missing: 1, .. }));
    assert_eq!(f.status().last_scan_at, Some(300));
}

#[test]
fn remount_keeps_game_ids_no_duplicates() {
    let mut f = fx();
    f.first_sync();
    let before_ids = ids(&f.db);
    f.fake.unmount(&f.card);
    let other = f.base.join("TinyExt 1");
    fs::rename(&f.card, &other).unwrap();
    f.fake.mount(&other, "uuid:TINY");
    // Re-associated by volume identity: same location id, new path.
    let status = f.status();
    assert_eq!(status.path, Some(other.join("Arcade")));
    let again = scanned(
        vec![game("ps4", "PS4/A/A.pkg"), game("snes", "SNES/b.sfc")],
        &[],
    );
    snapshot::sync_checked(&mut f.db, &status, &again, &f.fake, 400).unwrap();
    assert_eq!(ids(&f.db), before_ids);
    assert!(missing(&f.db).is_empty());
    assert_eq!(
        f.db.roots(&f.fake).unwrap()[0].last_path,
        other.join("Arcade")
    );
}

#[cfg(unix)]
#[test]
fn from_scan_lists_an_unreadable_system_folder_as_unread() {
    use coverly_core::profiles::builtin_profiles;
    use coverly_core::scan::ScanOptions;
    use coverly_core::systems::SystemDb;
    use std::os::unix::fs::PermissionsExt;
    let f = fx();
    let root = f.card.join("Arcade");
    let snes = root.join("SNES");
    fs::create_dir_all(&snes).unwrap();
    fs::write(snes.join("b.sfc"), [0u8; 64]).unwrap();
    let ps4 = root.join("PS4");
    fs::create_dir_all(ps4.join("Game")).unwrap();
    fs::write(ps4.join("Game/Game.pkg"), [0u8; 64]).unwrap();
    fs::set_permissions(&ps4, fs::Permissions::from_mode(0o000)).unwrap();
    let layout = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "coverly-library")
        .unwrap();
    let scan = snapshot::scan_root(
        &root,
        &layout,
        &SystemDb::builtin(),
        &ScanOptions::default(),
    );
    fs::set_permissions(&ps4, fs::Permissions::from_mode(0o755)).unwrap();
    // Root runs as root in some CI containers: permissions are not enforced.
    if unsafe { libc_geteuid() } == 0 {
        return;
    }
    assert!(scan.unread.iter().any(|u| u == "PS4"), "{:?}", scan.unread);
}

#[cfg(unix)]
unsafe fn libc_geteuid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    geteuid()
}
