//! Creating a library and resolving its roots across volumes (library
//! spec D4–D6, D9, D10, §5.4), with a fake volume resolver.

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::library::{ForbiddenDirs, LibraryDb, LibraryDbError, RootInvalid, RootState};
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::volumes::VolumeResolver;
use tempfile::TempDir;

const MASTER: &str = "coverly-library";

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    forbidden: ForbiddenDirs,
}

fn layouts() -> Vec<String> {
    vec![MASTER.to_string(), "my-custom".to_string()]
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
    fn create(&mut self, roots: &[PathBuf]) -> Result<(), LibraryDbError> {
        self.db
            .create_library(
                "Mi biblioteca",
                MASTER,
                roots,
                &layouts(),
                &self.forbidden,
                &self.fake,
            )
            .map(|_| ())
    }

    fn add(&mut self, path: &Path) -> Result<(), LibraryDbError> {
        self.db
            .add_root(path, &self.forbidden, &self.fake)
            .map(|_| ())
    }

    fn invalid(&mut self, path: &Path) -> RootInvalid {
        match self.add(path) {
            Err(LibraryDbError::RootInvalid(why)) => why,
            other => panic!("expected RootInvalid for {path:?}, got {other:?}"),
        }
    }

    fn only_root(&self) -> coverly_core::library::RootStatus {
        let roots = self.db.roots(&self.fake).unwrap();
        assert_eq!(roots.len(), 1);
        roots.into_iter().next().unwrap()
    }
}

#[test]
fn create_with_two_roots_first_is_main() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Arcade");
    f.fake.mount(&b, "uuid:ARCADE");
    f.create(&[a.clone(), b.clone()]).unwrap();
    let lib = f.db.library().unwrap().unwrap();
    assert_eq!(lib.name, "Mi biblioteca");
    assert_eq!(lib.layout, MASTER);
    let roots = f.db.roots(&f.fake).unwrap();
    assert_eq!(roots.len(), 2);
    assert!(roots[0].main && !roots[1].main);
    assert_eq!(roots[0].path.as_deref(), Some(a.as_path()));
    assert_eq!(roots[1].path.as_deref(), Some(b.as_path()));
    assert!(roots.iter().all(|r| r.state == RootState::Online));
    assert_eq!(roots[0].volume_id, "uuid:DISK");
}

#[test]
fn second_create_is_refused_exists() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Other");
    f.create(&[a]).unwrap();
    assert!(matches!(f.create(&[b]), Err(LibraryDbError::Exists)));
}

#[test]
fn name_rules() {
    use coverly_core::library::validate_name;
    for bad in ["", "   ", &"x".repeat(81), "a\u{7}"] {
        assert!(
            matches!(validate_name(bad), Err(LibraryDbError::BadName)),
            "{bad:?}"
        );
    }
    assert_eq!(validate_name("  Mi biblioteca ").unwrap(), "Mi biblioteca");
    assert_eq!(validate_name(&"ñ".repeat(80)).unwrap(), "ñ".repeat(80));
}

#[test]
fn unknown_layout_refused() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let err =
        f.db.create_library(
            "Mi",
            "anbernic-stock",
            &[a],
            &layouts(),
            &f.forbidden,
            &f.fake,
        )
        .unwrap_err();
    assert!(matches!(err, LibraryDbError::UnknownProfile(p) if p == "anbernic-stock"));
    assert!(f.db.library().unwrap().is_none());
}

#[test]
fn create_without_roots_is_refused() {
    let mut f = fx();
    assert!(matches!(
        f.create(&[]),
        Err(LibraryDbError::RootInvalid(RootInvalid::NotAFolder))
    ));
}

#[test]
fn nested_roots_refused_both_ways() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let inner = dir(&f.base, "ROMS/PS4");
    assert!(matches!(
        f.create(&[a.clone(), inner.clone()]),
        Err(LibraryDbError::RootInvalid(RootInvalid::Nested))
    ));
    f.create(&[inner]).unwrap();
    assert_eq!(f.invalid(&a), RootInvalid::Nested);
    assert_eq!(f.invalid(&f.base.join("ROMS/PS4")), RootInvalid::Nested);
}

#[test]
fn boot_volume_root_refused() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    f.create(&[a]).unwrap();
    f.fake.mount(Path::new("/"), "uuid:BOOT");
    assert_eq!(f.invalid(Path::new("/")), RootInvalid::SystemRoot);
}

#[test]
fn home_refused() {
    let mut f = fx();
    let home = dir(&f.base, "home");
    let inside = dir(&f.base, "home/Documents/ROMS");
    assert!(matches!(
        f.create(&[home]),
        Err(LibraryDbError::RootInvalid(RootInvalid::Home))
    ));
    f.create(&[inside]).unwrap();
}

#[test]
fn app_dirs_refused_inside_and_containing() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    f.create(&[a]).unwrap();
    let app = f.base.join("app");
    assert_eq!(f.invalid(&app), RootInvalid::AppDir);
    let inside = dir(&f.base, "app/cache/art");
    assert_eq!(f.invalid(&inside), RootInvalid::AppDir);
}

#[test]
fn file_is_not_a_folder() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    f.create(&[a]).unwrap();
    let file = f.base.join("game.sfc");
    fs::write(&file, "x").unwrap();
    assert_eq!(f.invalid(&file), RootInvalid::NotAFolder);
    assert_eq!(f.invalid(&f.base.join("nope")), RootInvalid::NotAFolder);
}

#[test]
fn add_root_goes_last_and_resolves() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Arcade");
    f.fake.mount(&b, "uuid:ARCADE");
    f.create(&[a]).unwrap();
    f.add(&b).unwrap();
    let roots = f.db.roots(&f.fake).unwrap();
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[1].path.as_deref(), Some(b.as_path()));
    assert_eq!(roots[1].position, 1);
}

#[test]
fn last_path_valid_is_online() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    f.create(std::slice::from_ref(&a)).unwrap();
    let root = f.only_root();
    assert_eq!(root.state, RootState::Online);
    assert_eq!(root.path, Some(a.clone()));
    assert_eq!(root.last_path, a);
}

#[test]
fn mount_point_changed_resolves() {
    let mut f = fx();
    let card = dir(&f.base, "Volumes/Card");
    let roms = dir(&card, "ROMS");
    f.fake.mount(&card, "uuid:CARD");
    f.create(&[roms]).unwrap();
    // Ejected and mounted again as `Card 1`.
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let card1 = dir(&f.base, "Volumes/Card 1");
    let roms1 = dir(&card1, "ROMS");
    f.fake.mount(&card1, "uuid:CARD");
    let root = f.only_root();
    assert_eq!(root.state, RootState::Online);
    assert_eq!(root.path, Some(roms1.clone()));
    // Refreshing persists the new last path.
    f.db.refresh_roots(&f.fake).unwrap();
    assert_eq!(f.only_root().last_path, roms1);
}

#[test]
fn drive_letter_changed_resolves() {
    let mut f = fx();
    let e = dir(&f.base, "E");
    let roms = dir(&e, "ROMS");
    f.fake.mount(&e, "guid:\\\\?\\Volume{e}\\");
    f.create(&[roms]).unwrap();
    f.fake.unmount(&e);
    let drive_f = dir(&f.base, "F");
    let roms_f = dir(&drive_f, "ROMS");
    f.fake.mount(&drive_f, "guid:\\\\?\\Volume{e}\\");
    let root = f.only_root();
    assert_eq!(root.state, RootState::Online);
    assert_eq!(root.path, Some(roms_f));
}

#[test]
fn volume_absent_is_offline() {
    let mut f = fx();
    let card = dir(&f.base, "TinyExt");
    let arcade = dir(&card, "Arcade");
    f.fake.mount(&card, "uuid:TINY");
    f.create(std::slice::from_ref(&arcade)).unwrap();
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let root = f.only_root();
    assert_eq!(root.state, RootState::Offline);
    assert_eq!(root.path, None);
    assert_eq!(root.label.as_deref(), Some("TinyExt"));
    assert_eq!(root.last_path, arcade);
}

#[test]
fn folder_gone_on_present_volume_is_missing() {
    let mut f = fx();
    let card = dir(&f.base, "Card");
    let roms = dir(&card, "ROMS");
    f.fake.mount(&card, "uuid:CARD");
    f.create(std::slice::from_ref(&roms)).unwrap();
    fs::remove_dir_all(&roms).unwrap();
    assert_eq!(f.only_root().state, RootState::Missing);
}

#[test]
fn two_volumes_same_id_is_ambiguous() {
    let mut f = fx();
    let card = dir(&f.base, "Card");
    let roms = dir(&card, "ROMS");
    f.fake.mount(&card, "uuid:CARD");
    f.create(&[roms]).unwrap();
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let c1 = dir(&f.base, "Card 1");
    let c2 = dir(&f.base, "Card 2");
    dir(&c1, "ROMS");
    dir(&c2, "ROMS");
    f.fake.mount(&c1, "uuid:CARD");
    f.fake.mount(&c2, "uuid:CARD");
    let root = f.only_root();
    assert_eq!(root.state, RootState::Ambiguous);
    assert_eq!(root.path, None);
    assert_eq!(root.candidates, vec![c1.join("ROMS"), c2.join("ROMS")]);
}

#[test]
fn pick_root_accepts_only_a_candidate() {
    let mut f = fx();
    let card = dir(&f.base, "Card");
    let roms = dir(&card, "ROMS");
    f.fake.mount(&card, "uuid:CARD");
    f.create(&[roms]).unwrap();
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let c1 = dir(&f.base, "Card 1");
    let c2 = dir(&f.base, "Card 2");
    dir(&c1, "ROMS");
    dir(&c2, "ROMS");
    f.fake.mount(&c1, "uuid:CARD");
    f.fake.mount(&c2, "uuid:CARD");
    let id = f.only_root().id;
    let elsewhere = dir(&f.base, "elsewhere");
    assert!(f.db.pick_root(&id, &elsewhere, &f.fake).is_err());
    let picked = f.db.pick_root(&id, &c2.join("ROMS"), &f.fake).unwrap();
    assert_eq!(picked.state, RootState::Online);
    assert_eq!(picked.path, Some(c2.join("ROMS")));
    let root = f.only_root();
    assert_eq!(root.state, RootState::Online);
    assert_eq!(root.path, Some(c2.join("ROMS")));
}

#[test]
fn weak_root_gone_is_missing() {
    let mut f = fx();
    let share = dir(&f.base, "Share");
    let roms = dir(&share, "ROMS");
    let weak = Box::leak(format!("path:{}", share.display()).into_boxed_str());
    f.fake.mount(&share, weak);
    f.create(&[roms]).unwrap();
    fs::remove_dir_all(&share).unwrap();
    f.fake.unmount(&share);
    let root = f.only_root();
    assert_eq!(root.state, RootState::Missing);
}

fn seed_snapshot(db: &LibraryDb, root_id: &str, files: &[(&str, u64)]) {
    let conn = db.conn();
    conn.execute(
        "INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
         VALUES ('g1', ?1, 'snes', 'T', 'SFC/a.sfc', 'base', 0, 0)",
        [root_id],
    )
    .unwrap();
    for (rel, size) in files {
        conn.execute(
            "INSERT INTO files (game_id, root_id, rel_path, role, size, mtime_ns, last_seen_at)
             VALUES ('g1', ?1, ?2, 'rom', ?3, 0, 0)",
            rusqlite::params![root_id, rel, *size as i64],
        )
        .unwrap();
    }
}

#[test]
fn locate_accepts_at_80_percent() {
    let mut f = fx();
    let roms = dir(&f.base, "ROMS");
    f.create(std::slice::from_ref(&roms)).unwrap();
    let id = f.only_root().id;
    let files: Vec<(String, u64)> = (0..10).map(|i| (format!("SFC/g{i}.sfc"), 10 + i)).collect();
    let refs: Vec<(&str, u64)> = files.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    seed_snapshot(&f.db, &id, &refs);
    fs::remove_dir_all(&roms).unwrap();
    assert_eq!(f.only_root().state, RootState::Missing);

    let renamed = dir(&f.base, "Juegos");
    let seven = dir(&f.base, "Seven");
    for (i, (rel, size)) in files.iter().enumerate() {
        let body = vec![b'x'; *size as usize];
        if i < 8 {
            fs::create_dir_all(renamed.join("SFC")).unwrap();
            fs::write(renamed.join(rel), &body).unwrap();
        }
        if i < 7 {
            fs::create_dir_all(seven.join("SFC")).unwrap();
            fs::write(seven.join(rel), &body).unwrap();
        }
    }
    assert!(matches!(
        f.db.locate_root(&id, &seven, &f.fake),
        Err(LibraryDbError::RootMismatch)
    ));
    let located = f.db.locate_root(&id, &renamed, &f.fake).unwrap();
    assert_eq!(located.state, RootState::Online);
    assert_eq!(located.path, Some(renamed.clone()));
    let root = f.only_root();
    assert_eq!(root.state, RootState::Online);
    assert_eq!(root.last_path, renamed);
}

#[test]
fn locate_on_another_volume_updates_the_volume() {
    let mut f = fx();
    let card = dir(&f.base, "Card");
    let roms = dir(&card, "ROMS");
    f.fake.mount(&card, "uuid:CARD");
    f.create(std::slice::from_ref(&roms)).unwrap();
    let id = f.only_root().id;
    seed_snapshot(&f.db, &id, &[("SFC/a.sfc", 3)]);
    fs::remove_dir_all(&card).unwrap();
    f.fake.unmount(&card);
    let other = dir(&f.base, "Other");
    f.fake.mount(&other, "uuid:OTHER");
    let copy = dir(&other, "Copia");
    fs::create_dir_all(copy.join("SFC")).unwrap();
    fs::write(copy.join("SFC/a.sfc"), "abc").unwrap();
    let located = f.db.locate_root(&id, &copy, &f.fake).unwrap();
    assert_eq!(located.volume_id, "uuid:OTHER");
    assert_eq!(f.only_root().state, RootState::Online);
}

#[test]
fn remove_root_with_games_refused() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Arcade");
    f.fake.mount(&b, "uuid:ARCADE");
    f.create(&[a, b]).unwrap();
    let id = f.db.roots(&f.fake).unwrap()[1].id.clone();
    seed_snapshot(&f.db, &id, &[("SFC/a.sfc", 3)]);
    assert!(matches!(
        f.db.remove_root(&id),
        Err(LibraryDbError::RootHasGames)
    ));
}

#[test]
fn remove_empty_root_ok_and_imports_keep_rows() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Arcade");
    f.fake.mount(&b, "uuid:ARCADE");
    f.create(&[a, b]).unwrap();
    let lib = f.db.library().unwrap().unwrap();
    let id = f.db.roots(&f.fake).unwrap()[1].id.clone();
    f.db.conn()
        .execute(
            "INSERT INTO imports (id, library_id, root_id, source_path, mode, status, started_at)
             VALUES ('i1', ?1, ?2, '/src', 'copy', 'done', 0)",
            [&lib.id, &id],
        )
        .unwrap();
    f.db.remove_root(&id).unwrap();
    assert_eq!(f.db.roots(&f.fake).unwrap().len(), 1);
    let root_id: Option<String> =
        f.db.conn()
            .query_row("SELECT root_id FROM imports WHERE id = 'i1'", [], |r| {
                r.get(0)
            })
            .unwrap();
    assert_eq!(root_id, None);
}

#[test]
fn remove_main_root_promotes_the_next() {
    let mut f = fx();
    let a = dir(&f.base, "ROMS");
    let b = dir(&f.base, "Arcade");
    f.fake.mount(&b, "uuid:ARCADE");
    f.create(&[a, b.clone()]).unwrap();
    let main = f.db.roots(&f.fake).unwrap()[0].id.clone();
    f.db.remove_root(&main).unwrap();
    let roots = f.db.roots(&f.fake).unwrap();
    assert!(roots[0].main);
    assert_eq!(roots[0].path, Some(b));
}

#[test]
fn fake_resolver_is_a_volume_resolver() {
    let f = fx();
    let r: &dyn VolumeResolver = &f.fake;
    assert_eq!(r.mounted().len(), 1);
}
