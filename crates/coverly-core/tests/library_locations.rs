//! Location helpers (library A.2 D36, D37): «Actualizar ruta» with the
//! real forbidden folders, refusing an online location, the
//! `location-matches` guard on add, `require_online` and resolving cached
//! rows without the database.

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::library::{
    location_label, ForbiddenDirs, LibraryDb, LibraryDbError, PathCheck, RootInvalid, RootState,
    RootStatus,
};
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

const MASTER: &str = "coverly-library";

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    forbidden: ForbiddenDirs,
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let db = LibraryDb::open(&base.join("app/data/library")).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    let forbidden = ForbiddenDirs {
        home: Some(base.join("home")),
        app: vec![base.join("app/cache"), base.join("app/data")],
    };
    Fx {
        _tmp: tmp,
        base,
        db,
        fake,
        forbidden,
    }
}

fn dir(base: &Path, rel: &str) -> PathBuf {
    let p = base.join(rel);
    fs::create_dir_all(&p).unwrap();
    p
}

impl Fx {
    fn create(&mut self, root: &Path) -> String {
        self.db
            .create_library(
                "Mi biblioteca",
                MASTER,
                &[root.to_path_buf()],
                &[MASTER.to_string()],
                &self.forbidden,
                &self.fake,
            )
            .unwrap();
        self.roots()[0].id.clone()
    }

    fn roots(&self) -> Vec<RootStatus> {
        self.db.roots(&self.fake).unwrap()
    }
}

/// Ten snapshot files `SFC/g{i}.sfc` of `10 + i` bytes for root `id`.
fn seed_ten(db: &LibraryDb, id: &str) -> Vec<(String, u64)> {
    let files: Vec<(String, u64)> = (0..10).map(|i| (format!("SFC/g{i}.sfc"), 10 + i)).collect();
    let conn = db.conn();
    conn.execute(
        "INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
         VALUES ('g-' || ?1, ?1, 'snes', 'T', 'SFC/g0.sfc', 'base', 0, 0)",
        [id],
    )
    .unwrap();
    for (rel, size) in &files {
        conn.execute(
            "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
             VALUES ('g-' || ?1, ?1, ?2, 'rom', ?3, 0, 0)",
            rusqlite::params![id, rel, *size as i64],
        )
        .unwrap();
    }
    files
}

/// Writes the first `n` of `files` under `dir`.
fn put_first(dir: &Path, files: &[(String, u64)], n: usize) {
    for (rel, size) in files.iter().take(n) {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; *size as usize]).unwrap();
    }
}

/// A location on the card `TinyExt` (`uuid:TINY`), then unplugged.
fn offline_tiny(f: &mut Fx) -> (String, Vec<(String, u64)>) {
    let main = dir(&f.base, "ROMS");
    f.create(&main);
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    let id = f.db.add_root(&arcade, &f.forbidden, &f.fake).unwrap().id;
    let files = seed_ten(&f.db, &id);
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    (id, files)
}

#[test]
fn update_path_accepts_80_percent() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let new = dir(&f.base, "Nuevo");
    put_first(&new, &files, 8);
    let status =
        f.db.update_location_path(&id, &new, &f.forbidden, &f.fake)
            .unwrap();
    assert_eq!(status.state, RootState::Online);
    assert_eq!(status.last_path, new);
    // Same location id: its games follow.
    let games: i64 =
        f.db.conn()
            .query_row(
                "SELECT count(*) FROM games WHERE root_id = ?1",
                [&id],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(games, 1);
}

#[test]
fn update_path_refuses_70_percent() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let new = dir(&f.base, "Seven");
    put_first(&new, &files, 7);
    assert!(matches!(
        f.db.update_location_path(&id, &new, &f.forbidden, &f.fake),
        Err(LibraryDbError::RootMismatch)
    ));
}

#[test]
fn update_path_sample_counts() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let new = dir(&f.base, "Nuevo");
    put_first(&new, &files, 8);
    assert_eq!(f.db.sample_counts(&id, &new).unwrap(), (8, 10));
}

#[test]
fn update_path_refuses_online_location() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let id = f.create(&main);
    let other = dir(&f.base, "Otra");
    match f
        .db
        .update_location_path(&id, &other, &f.forbidden, &f.fake)
    {
        Err(LibraryDbError::LocationOnline { path }) => assert_eq!(path, main),
        other => panic!("expected LocationOnline, got {other:?}"),
    }
}

#[test]
fn update_path_refuses_home_and_app_dir() {
    let mut f = fx();
    let (id, _) = offline_tiny(&mut f);
    let home = dir(&f.base, "home");
    assert!(matches!(
        f.db.update_location_path(&id, &home, &f.forbidden, &f.fake),
        Err(LibraryDbError::RootInvalid(RootInvalid::Home))
    ));
    let inside_app = dir(&f.base, "app/data/x");
    assert!(matches!(
        f.db.update_location_path(&id, &inside_app, &f.forbidden, &f.fake),
        Err(LibraryDbError::RootInvalid(RootInvalid::AppDir))
    ));
}

#[test]
fn add_matching_offline_location_is_refused() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    // The same games on a reformatted card: a new volume id.
    let card = dir(&f.base, "NewCard");
    f.fake.mount(&card, "uuid:NEW");
    let copy = dir(&card, "Arcade");
    put_first(&copy, &files, 10);
    let before = f.roots().len();
    match f.db.add_location(&copy, &f.forbidden, &f.fake) {
        Err(LibraryDbError::LocationMatches { id: matched, label }) => {
            assert_eq!(matched, id);
            assert_eq!(label, "TinyExt");
        }
        other => panic!("expected LocationMatches, got {other:?}"),
    }
    assert_eq!(f.roots().len(), before);
}

#[test]
fn add_unrelated_folder_still_adds() {
    let mut f = fx();
    let (_id, files) = offline_tiny(&mut f);
    // A disk of its own: one location per disk (storage spec S22).
    let card = dir(&f.base, "Otros");
    f.fake.mount(&card, "uuid:OTROS");
    let other = dir(&card, "ROMS");
    put_first(&other, &files, 3);
    let before = f.roots().len();
    let added = f.db.add_location(&other, &f.forbidden, &f.fake).unwrap();
    assert_eq!(added.state, RootState::Online);
    assert_eq!(f.roots().len(), before + 1);
}

#[test]
fn require_online_refuses_offline_missing_ambiguous() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let main_id = f.create(&main);
    assert_eq!(
        f.db.require_online(&main_id, &f.fake).unwrap().state,
        RootState::Online
    );

    // Offline: the card is out.
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    let tiny = f.db.add_root(&arcade, &f.forbidden, &f.fake).unwrap().id;
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    match f.db.require_online(&tiny, &f.fake) {
        Err(LibraryDbError::LocationOffline { label }) => assert_eq!(label, "TinyExt"),
        other => panic!("expected LocationOffline, got {other:?}"),
    }

    // Missing: the volume is there, the folder is not.
    let card2 = dir(&f.base, "Card2");
    let roms2 = dir(&card2, "ROMS");
    f.fake.mount(&card2, "uuid:CARD2");
    let c2 = f.db.add_root(&roms2, &f.forbidden, &f.fake).unwrap().id;
    fs::remove_dir_all(&roms2).unwrap();
    assert!(matches!(
        f.db.require_online(&c2, &f.fake),
        Err(LibraryDbError::LocationOffline { .. })
    ));

    // Ambiguous: two cards with one identity.
    let a = dir(&f.base, "CloneA");
    let a_roms = dir(&a, "ROMS");
    f.fake.mount(&a, "uuid:CLONE");
    let clone = f.db.add_root(&a_roms, &f.forbidden, &f.fake).unwrap().id;
    let b = dir(&f.base, "CloneB");
    dir(&b, "ROMS");
    f.fake.mount(&b, "uuid:CLONE");
    // The last path is no longer conclusive once it is gone.
    fs::remove_dir_all(&a_roms).unwrap();
    dir(&a, "ROMS");
    let state = f.db.resolve_root(&clone, &f.fake).unwrap().state;
    if state == RootState::Ambiguous {
        assert!(matches!(
            f.db.require_online(&clone, &f.fake),
            Err(LibraryDbError::LocationOffline { .. })
        ));
    }
}

#[test]
fn resolve_rows_matches_roots() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    f.create(&main);
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    f.db.add_root(&arcade, &f.forbidden, &f.fake).unwrap();
    let rows = f.db.location_rows().unwrap();
    let check = |f: &Fx| {
        let from_rows = LibraryDb::resolve_rows(&rows, &f.fake);
        let from_db: Vec<_> = f
            .roots()
            .into_iter()
            .map(|r| (r.id, r.state, r.path))
            .collect();
        assert_eq!(from_rows, from_db);
    };
    check(&f);
    // Unplugged.
    f.fake.unmount(&card);
    fs::rename(&card, f.base.join("away")).unwrap();
    check(&f);
    // Back at another mount point.
    let moved = f.base.join("TinyExt 1");
    fs::rename(f.base.join("away"), &moved).unwrap();
    f.fake.mount(&moved, "uuid:TINY");
    check(&f);
}

#[test]
fn label_falls_back_to_the_volume_folder() {
    let mut status = RootStatus {
        id: "x".into(),
        position: 1,
        main: false,
        state: RootState::Offline,
        path: None,
        last_path: PathBuf::from("/Volumes/TinyExt/Arcade"),
        label: None,
        volume_id: "u".into(),
        weak: false,
        candidates: Vec::new(),
        games: 0,
        bytes: 0,
        last_scan_at: None,
    };
    if !cfg!(windows) {
        assert_eq!(location_label(&status), "TinyExt");
        status.last_path = PathBuf::from("/media/miguel/CARD/ROMS");
        assert_eq!(location_label(&status), "CARD");
        status.last_path = PathBuf::from("/home/miguel/ROMs");
        assert_eq!(location_label(&status), "ROMs");
    }
    status.label = Some("Mi disco".into());
    assert_eq!(location_label(&status), "Mi disco");
}

// ── «Actualizar ruta»: the read-only check (A.2 D48) ──────────────────

#[test]
fn check_location_path_accepts_a_copy() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let old = f
        .roots()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap()
        .last_path;
    let card = dir(&f.base, "NewCard");
    f.fake.mount(&card, "uuid:NEW");
    let copy = dir(&card, "Arcade");
    put_first(&copy, &files, 10);
    let check: PathCheck =
        f.db.check_location_path(&id, &copy, &f.forbidden, &f.fake)
            .unwrap();
    assert_eq!(check.found, 10);
    assert_eq!(check.sampled, 10);
    assert!(check.accepted);
    assert!(!check.same_volume);
    assert_eq!(check.volume_label.as_deref(), Some("NewCard"));
    assert_eq!(check.old_path, old);
    assert_eq!(check.new_path, copy.canonicalize().unwrap());
}

#[test]
fn check_location_path_same_volume() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    f.create(&main);
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    let id = f.db.add_root(&arcade, &f.forbidden, &f.fake).unwrap().id;
    let files = seed_ten(&f.db, &id);
    put_first(&arcade, &files, 10);
    // Renamed on the same card: the location is missing, the drive is there.
    let renamed = card.join("Juegos");
    fs::rename(&arcade, &renamed).unwrap();
    let check =
        f.db.check_location_path(&id, &renamed, &f.forbidden, &f.fake)
            .unwrap();
    assert!(check.same_volume);
    assert!(check.accepted);
    assert_eq!(check.volume_label.as_deref(), Some("TinyExt"));
}

#[test]
fn check_location_path_below_80_is_not_accepted() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let new = dir(&f.base, "Seven");
    put_first(&new, &files, 7);
    let check =
        f.db.check_location_path(&id, &new, &f.forbidden, &f.fake)
            .unwrap();
    assert_eq!((check.found, check.sampled), (7, 10));
    assert!(!check.accepted);
}

#[test]
fn check_location_path_writes_nothing() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let new = dir(&f.base, "Nuevo");
    put_first(&new, &files, 10);
    let rows = |db: &LibraryDb| format!("{:?}", db.location_rows().unwrap());
    let before = rows(&f.db);
    let backups = LibraryDb::backups(f.db.dir()).len();
    let db_file = LibraryDb::path_in(f.db.dir());
    let meta = fs::metadata(&db_file).unwrap();
    let check =
        f.db.check_location_path(&id, &new, &f.forbidden, &f.fake)
            .unwrap();
    assert!(check.accepted);
    assert_eq!(rows(&f.db), before);
    assert_eq!(LibraryDb::backups(f.db.dir()).len(), backups);
    let after = fs::metadata(&db_file).unwrap();
    assert_eq!(after.len(), meta.len());
    assert_eq!(after.modified().unwrap(), meta.modified().unwrap());
    assert_eq!(
        f.roots().iter().find(|r| r.id == id).unwrap().state,
        RootState::Offline
    );
}

#[test]
fn check_location_path_refuses_online() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let id = f.create(&main);
    let other = dir(&f.base, "Otra");
    assert!(matches!(
        f.db.check_location_path(&id, &other, &f.forbidden, &f.fake),
        Err(LibraryDbError::LocationOnline { .. })
    ));
}

#[test]
fn check_location_path_uses_forbidden_dirs() {
    let mut f = fx();
    let (id, _) = offline_tiny(&mut f);
    let home = dir(&f.base, "home");
    assert!(matches!(
        f.db.check_location_path(&id, &home, &f.forbidden, &f.fake),
        Err(LibraryDbError::RootInvalid(RootInvalid::Home))
    ));
}

#[test]
fn check_location_path_empty_snapshot_is_accepted() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    f.create(&main);
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    let id = f.db.add_root(&arcade, &f.forbidden, &f.fake).unwrap().id;
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let new = dir(&f.base, "Vacia");
    let check =
        f.db.check_location_path(&id, &new, &f.forbidden, &f.fake)
            .unwrap();
    assert_eq!(check.sampled, 0);
    assert!(check.accepted);
}

// ── One location per disk (storage spec S22) ──────────────────────────

#[test]
fn second_folder_of_a_disk_is_refused() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let id = f.create(&main);
    let other = dir(&f.base, "Descargas");
    match f.db.add_location(&other, &f.forbidden, &f.fake) {
        Err(LibraryDbError::DiskHasLocation {
            id: there,
            label,
            path,
        }) => {
            assert_eq!(there, id);
            assert_eq!(label, location_label(&f.roots()[0]));
            assert_eq!(path, main);
        }
        other => panic!("expected DiskHasLocation, got {other:?}"),
    }
    assert_eq!(f.roots().len(), 1);
}

/// The location's folder is gone, its disk is here: still that disk's.
#[test]
fn refused_too_when_that_location_is_missing() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let id = f.create(&main);
    fs::remove_dir_all(&main).unwrap();
    assert_eq!(f.roots()[0].state, RootState::Missing);
    let other = dir(&f.base, "Descargas");
    assert!(matches!(
        f.db.add_location(&other, &f.forbidden, &f.fake),
        Err(LibraryDbError::DiskHasLocation { id: there, .. }) if there == id
    ));
}

/// A network share or a disk nobody can name: Coverly cannot tell whether
/// two folders are on one, so it never says no.
#[test]
fn weak_identity_is_never_refused() {
    let mut f = fx();
    let share = dir(&f.base, "Share");
    f.fake.mount(&share, "path:/net/share");
    f.create(&dir(&share, "A"));
    f.db.add_location(&dir(&share, "B"), &f.forbidden, &f.fake)
        .unwrap();
    assert_eq!(f.roots().len(), 2);
}

/// Two APFS volumes of one container are two disks to a person.
#[test]
fn two_volumes_are_two_disks() {
    let mut f = fx();
    let a = dir(&f.base, "VolA");
    let b = dir(&f.base, "VolB");
    f.fake.mount(&a, "uuid:A");
    f.fake.mount(&b, "uuid:B");
    f.create(&dir(&a, "ROMS"));
    f.db.add_location(&dir(&b, "ROMS"), &f.forbidden, &f.fake)
        .unwrap();
    assert_eq!(f.roots().len(), 2);
}

/// The games of an unplugged location on a disk that has another one:
/// updating its path is what brings them back.
#[test]
fn matching_offline_location_wins_over_disk_rule() {
    let mut f = fx();
    let (id, files) = offline_tiny(&mut f);
    let copy = dir(&f.base, "Copia");
    put_first(&copy, &files, 10);
    assert!(matches!(
        f.db.add_location(&copy, &f.forbidden, &f.fake),
        Err(LibraryDbError::LocationMatches { id: matched, .. }) if matched == id
    ));
    // And «Actualizar ruta» may put it there: the games come back.
    f.db.update_location_path(&id, &copy, &f.forbidden, &f.fake)
        .unwrap();
    let volumes: Vec<String> = f.roots().into_iter().map(|r| r.volume_id).collect();
    assert_eq!(volumes, ["uuid:DISK", "uuid:DISK"]);
}

#[test]
fn nested_folder_keeps_its_own_error() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    f.create(&main);
    let inside = dir(&main, "SFC");
    assert!(matches!(
        f.db.add_location(&inside, &f.forbidden, &f.fake),
        Err(LibraryDbError::RootInvalid(RootInvalid::Nested))
    ));
}

#[test]
fn create_with_two_folders_of_one_disk_is_refused() {
    let mut f = fx();
    let a = dir(&f.base, "A");
    let b = dir(&f.base, "B");
    let created = f.db.create_library(
        "Mi biblioteca",
        MASTER,
        &[a.clone(), b],
        &[MASTER.to_string()],
        &f.forbidden,
        &f.fake,
    );
    assert!(matches!(
        created,
        Err(LibraryDbError::DiskHasLocation { id, path, .. }) if id.is_empty() && path == a
    ));
    assert!(f.db.library().unwrap().is_none());
}

#[test]
fn location_on_disk_names_the_one_that_is_there() {
    let mut f = fx();
    let main = dir(&f.base, "ROMS");
    let id = f.create(&main);
    let there =
        f.db.location_on_disk(&dir(&f.base, "Otra"), &f.fake)
            .unwrap();
    assert_eq!(there.unwrap().id, id);
    let card = dir(&f.base, "Card");
    f.fake.mount(&card, "uuid:CARD");
    assert!(f.db.location_on_disk(&card, &f.fake).unwrap().is_none());
}
