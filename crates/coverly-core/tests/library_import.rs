//! Import into the library (library spec D13–D17, §10): Organise with a
//! preset, copy by default, the source left byte for byte as it was.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coverly_core::cache::Cache;
use coverly_core::consoles::testing as ct;
use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::library::import::{
    self, check_source, ImportCounts, ImportLease, ImportMode, ImportStatus,
};
use coverly_core::library::{ForbiddenDirs, Library, LibraryDb, LibraryDbError};
use coverly_core::organize::{
    apply_organize, plan_organize, ApplyEnv, LeftReason, MetaProbe, OrganizeAction, OrganizeEnv,
    OrganizeOptions, OrganizePlan, OrganizeReport, TransferMode,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::settings::OrganizeDedupeMode;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::undo_job;
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8], n: u64) -> PathBuf {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    pin_mtime(&p, n);
    p
}

fn library() -> Library {
    Library {
        id: "lib-1".into(),
        name: "Mi biblioteca".into(),
        layout: "coverly-library".into(),
        created_at: 0,
    }
}

struct Fx {
    _tmp: TempDir,
    pile: PathBuf,
    lib: PathBuf,
    data: PathBuf,
}

/// A pile with a SNES game and its save, a GBA game and an AppleDouble
/// twin; an empty library root.
fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let pile = base.join("pile");
    put(
        &pile,
        "Zelda (USA).sfc",
        &fx::snes(fx::SnesMap::Lo, false),
        1,
    );
    put(&pile, "Zelda (USA).srm", &[0x5A; 2048], 2);
    put(&pile, "Metroid (USA).gba", &fx::gba_tagged(7), 3);
    put(&pile, "._Metroid (USA).gba", &[0; 4096], 4);
    let lib = base.join("ROMS");
    fs::create_dir_all(&lib).unwrap();
    Fx {
        _tmp: tmp,
        pile,
        lib,
        data: base.join("data"),
    }
}

fn plan(source: &Path, opts: &OrganizeOptions) -> OrganizePlan {
    let db = SystemDb::builtin();
    let profiles = builtin_profiles();
    let cache = Cache::in_memory().unwrap();
    let env = OrganizeEnv {
        db: &db,
        profiles: &profiles,
        cache: &cache,
        dats: None,
        probe: &NoCloud,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    plan_organize(source, opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
}

fn apply(plan: &OrganizePlan, data: &Path) -> OrganizeReport {
    apply_organize(
        plan,
        &ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        },
    )
    .unwrap()
}

fn base_opts() -> OrganizeOptions {
    OrganizeOptions {
        offline: true,
        download_dats: false,
        ..OrganizeOptions::default()
    }
}

fn import_plan(f: &Fx, mode: ImportMode, base: OrganizeOptions) -> OrganizePlan {
    let opts = import::preset(base, &library(), &f.lib, mode);
    plan(&f.pile, &opts)
}

fn files_below(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    if dir.is_dir() {
        walk(dir, dir, &mut out);
    }
    out.sort();
    out
}

fn apple_double(dir: &Path) -> Vec<String> {
    files_below(dir)
        .into_iter()
        .filter(|p| p.rsplit('/').next().unwrap().starts_with("._"))
        .collect()
}

#[test]
fn preset_locks_the_library_layout() {
    let base = OrganizeOptions {
        layout: "anbernic-stock".into(),
        target: Some("/elsewhere".into()),
        flat: false,
        duplicates: OrganizeDedupeMode::SetAside,
        game_folders: Some(false),
        ..OrganizeOptions::default()
    };
    let copy = import::preset(
        base.clone(),
        &library(),
        Path::new("/lib"),
        ImportMode::Copy,
    );
    assert_eq!(copy.layout, "coverly-library");
    assert_eq!(copy.target.as_deref(), Some(Path::new("/lib")));
    assert!(copy.flat && copy.descend_sorted);
    assert_eq!(copy.mode, Some(TransferMode::Copy));
    assert_eq!(copy.duplicates, OrganizeDedupeMode::Report);
    assert_eq!(copy.game_folders, None);
    let moved = import::preset(base, &library(), Path::new("/lib"), ImportMode::Move);
    assert_eq!(moved.mode, Some(TransferMode::Move));
    assert_eq!(moved.duplicates, OrganizeDedupeMode::SetAside);
    assert_eq!(ImportMode::default(), ImportMode::Copy);
}

#[test]
fn copy_import_copies_into_master_layout() {
    let f = fx();
    let p = import_plan(&f, ImportMode::Copy, base_opts());
    let report = apply(&p, &f.data);
    assert_eq!(report.copied, 2, "{report:?}");
    let files = files_below(&f.lib);
    assert!(
        files.iter().any(|p| p.ends_with("/Zelda (USA).sfc")),
        "{files:?}"
    );
    assert!(
        files.iter().any(|p| p.ends_with("/Metroid (USA).gba")),
        "{files:?}"
    );
    assert!(!f.lib.join("ROMS").exists(), "flat: no ROMS/ROMS");
    assert!(files.iter().all(|p| p.split('/').count() == 2), "{files:?}");
}

#[test]
fn copy_import_leaves_source_identical() {
    let f = fx();
    let before = common::tree(&f.pile);
    let p = import_plan(&f, ImportMode::Copy, base_opts());
    apply(&p, &f.data);
    assert_eq!(common::tree(&f.pile), before);
    assert_eq!(apple_double(&f.pile), ["._Metroid (USA).gba"]);
    assert!(apple_double(&f.lib).is_empty(), "{:?}", files_below(&f.lib));
    assert!(!f.pile.join("_Duplicados").exists());
    assert!(!f.pile.join("_Duplicates").exists());
}

#[test]
fn copy_import_ignores_set_aside_setting() {
    let f = fx();
    // The game is already in the library.
    let first = import_plan(&f, ImportMode::Copy, base_opts());
    apply(&first, &f.data);
    let before = common::tree(&f.pile);
    let base = OrganizeOptions {
        duplicates: OrganizeDedupeMode::SetAside,
        ..base_opts()
    };
    let p = import_plan(&f, ImportMode::Copy, base);
    let zelda = p
        .items
        .iter()
        .find(|i| i.sources[0].ends_with("Zelda (USA).sfc"))
        .unwrap();
    assert!(
        matches!(
            &zelda.action,
            OrganizeAction::Left {
                reason: LeftReason::InLibrary { .. }
            }
        ),
        "{:?}",
        zelda.action
    );
    assert!(p.counts.in_library >= 1, "{:?}", p.counts);
    apply(&p, &f.data);
    assert_eq!(common::tree(&f.pile), before);
    assert!(!f.pile.join("_Duplicados").exists());
}

#[test]
fn move_import_then_undo_restores_source() {
    let f = fx();
    let before = common::tree(&f.pile);
    let p = import_plan(&f, ImportMode::Move, base_opts());
    let report = apply(&p, &f.data);
    assert_eq!(report.moved, 2, "{report:?}");
    assert!(!f.pile.join("Zelda (USA).sfc").exists());
    undo_job(&f.data, &report.job.unwrap()).unwrap();
    assert_eq!(common::tree(&f.pile), before);
}

#[test]
fn copy_import_undo_removes_copies_only() {
    let f = fx();
    let before = common::tree(&f.pile);
    let p = import_plan(&f, ImportMode::Copy, base_opts());
    let report = apply(&p, &f.data);
    undo_job(&f.data, &report.job.unwrap()).unwrap();
    assert_eq!(common::tree(&f.pile), before);
    assert!(files_below(&f.lib).is_empty(), "{:?}", files_below(&f.lib));
}

#[test]
fn licence_stays_in_source_on_copy() {
    let f = fx();
    let pkg = ct::pkg(1, "UP9000-BLUS30001_00-RESISTANCE000001").head_bytes();
    put(&f.pile, "Resistance.pkg", &pkg, 5);
    put(&f.pile, "BLUS30001.rap", &[0xA5; 16], 6);
    start_open_log();
    let p = import_plan(&f, ImportMode::Copy, base_opts());
    apply(&p, &f.data);
    let opened = take_open_log();
    assert!(
        !opened
            .iter()
            .any(|p| p.extension().is_some_and(|e| e == "rap")),
        "{opened:?}"
    );
    assert!(f.pile.join("BLUS30001.rap").is_file());
    assert!(
        files_below(&f.lib).iter().all(|p| !p.ends_with(".rap")),
        "{:?}",
        files_below(&f.lib)
    );
}

#[test]
fn sav_companion_is_copied() {
    let f = fx();
    let p = import_plan(&f, ImportMode::Copy, base_opts());
    apply(&p, &f.data);
    let files = files_below(&f.lib);
    let rom = files
        .iter()
        .find(|p| p.ends_with("Zelda (USA).sfc"))
        .unwrap();
    let save = rom.replace(".sfc", ".srm");
    assert!(files.contains(&save), "{files:?}");
    assert!(f.pile.join("Zelda (USA).srm").is_file());
}

#[test]
fn import_from_a_card_leaves_its_art_and_saves() {
    let tmp = TempDir::new().unwrap();
    let card = tmp.path().join("card");
    put(
        &card,
        "ROMS/SFC/Zelda (USA).sfc",
        &fx::snes(fx::SnesMap::Lo, false),
        1,
    );
    put(
        &card,
        "ROMS/SFC/Imgs/Zelda (USA).png",
        b"\x89PNG\r\n\x1a\n",
        2,
    );
    put(&card, "saves/x.srm", &[1; 64], 3);
    let lib = tmp.path().join("lib");
    fs::create_dir_all(&lib).unwrap();
    let before = common::tree(&card);
    let opts = import::preset(base_opts(), &library(), &lib, ImportMode::Copy);
    let p = plan(&card, &opts);
    let report = apply(&p, &tmp.path().join("data"));
    assert_eq!(report.copied, 1, "{report:?}");
    let files = files_below(&lib);
    assert_eq!(files.len(), 1, "{files:?}");
    assert!(files[0].ends_with("Zelda (USA).sfc"));
    assert_eq!(common::tree(&card), before);
}

#[test]
fn check_source_inside_and_containing() {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let lib = base.join("ROMS");
    let inside = lib.join("SFC");
    let other = base.join("Downloads");
    for d in [&inside, &other] {
        fs::create_dir_all(d).unwrap();
    }
    let roots = vec![lib.clone()];
    assert!(matches!(
        check_source(&inside, &roots),
        Err(LibraryDbError::SourceInsideLibrary)
    ));
    assert!(matches!(
        check_source(&lib, &roots),
        Err(LibraryDbError::SourceInsideLibrary)
    ));
    assert!(matches!(
        check_source(&base, &roots),
        Err(LibraryDbError::LibraryInsideSource)
    ));
    check_source(&other, &roots).unwrap();
}

fn db_with_root() -> (TempDir, LibraryDb, String) {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let root = base.join("ROMS");
    fs::create_dir_all(&root).unwrap();
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[root],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let root_id = db.roots(&fake).unwrap()[0].id.clone();
    (tmp, db, root_id)
}

#[test]
fn claim_refuses_second_applying() {
    let (_tmp, mut db, root) = db_with_root();
    let (first, _lease) = db
        .claim_import(&root, Path::new("/src"), None, ImportMode::Copy, 10)
        .unwrap();
    assert_eq!(first.status, ImportStatus::Applying);
    assert!(matches!(
        db.claim_import(&root, Path::new("/src2"), None, ImportMode::Move, 11),
        Err(LibraryDbError::ImportRunning)
    ));
    db.finish_import(&first.id, ImportStatus::Done, &ImportCounts::default(), 12)
        .unwrap();
    db.claim_import(&root, Path::new("/src2"), None, ImportMode::Move, 13)
        .unwrap();
}

#[test]
fn mark_undone_by_job() {
    let (_tmp, mut db, root) = db_with_root();
    let (row, _lease) = db
        .claim_import(
            &root,
            Path::new("/src"),
            Some("uuid:X"),
            ImportMode::Copy,
            10,
        )
        .unwrap();
    db.set_import_job(&row.id, "20261218T100000Z-1a2b-0001")
        .unwrap();
    let counts = ImportCounts {
        copied: 3,
        in_library: 1,
        ..ImportCounts::default()
    };
    db.finish_import(&row.id, ImportStatus::Done, &counts, 20)
        .unwrap();
    assert!(!db.mark_undone("20261218T100000Z-1a2b-0009", 30).unwrap());
    assert!(db.mark_undone("20261218T100000Z-1a2b-0001", 30).unwrap());
    let recent = db.recent_imports(5).unwrap();
    assert_eq!(recent.len(), 1);
    let r = &recent[0];
    assert_eq!(r.status, ImportStatus::Undone);
    assert_eq!(r.undone_at, Some(30));
    assert_eq!(r.finished_at, Some(20));
    assert_eq!(r.counts.as_ref().unwrap().copied, 3);
    assert_eq!(r.job_id.as_deref(), Some("20261218T100000Z-1a2b-0001"));
    assert_eq!(r.mode, ImportMode::Copy);
}

/// The database dir of [`db_with_root`].
fn db_dir(tmp: &TempDir) -> PathBuf {
    tmp.path().canonicalize().unwrap().join("db")
}

#[test]
fn settle_leaves_a_live_import_of_another_process_alone() {
    // Two connections to one file: the CLI applying (holding its lease)
    // and the app opening Inicio, which settles.
    let (tmp, mut cli, root) = db_with_root();
    let (row, lease) = cli
        .claim_import(&root, Path::new("/src"), None, ImportMode::Copy, 10)
        .unwrap();
    let mut app = LibraryDb::open_existing(&db_dir(&tmp)).unwrap().unwrap();
    assert_eq!(app.settle_interrupted(&|_, _| None).unwrap(), 0);
    assert_eq!(app.import(&row.id).unwrap().status, ImportStatus::Applying);
    // So a second import is still refused, from either side.
    assert!(matches!(
        app.claim_import(&root, Path::new("/src2"), None, ImportMode::Copy, 11),
        Err(LibraryDbError::ImportRunning)
    ));
    // The CLI records its end, then lets go: the app sees `done`.
    cli.set_import_job(&row.id, "20261218T100000Z-1a2b-0001")
        .unwrap();
    cli.finish_import(&row.id, ImportStatus::Done, &ImportCounts::default(), 12)
        .unwrap();
    drop(lease);
    assert_eq!(app.settle_interrupted(&|_, _| None).unwrap(), 0);
    assert_eq!(app.import(&row.id).unwrap().status, ImportStatus::Done);
    assert!(!db_dir(&tmp)
        .join("imports")
        .join(format!("{}.lock", row.id))
        .exists());
}

#[test]
fn settle_pauses_a_crashed_import_with_a_resumable_job() {
    let (tmp, mut db, root) = db_with_root();
    let (row, lease) = db
        .claim_import(&root, Path::new("/src"), None, ImportMode::Copy, 10)
        .unwrap();
    // The process dies mid-apply: its lock goes, the row stays
    // `applying` with no job id (it was never written).
    drop(lease);
    let job = "20261218T100000Z-1a2b-0002";
    let seen = std::cell::RefCell::new(Vec::new());
    let settled = db
        .settle_interrupted(&|import, j| {
            seen.borrow_mut()
                .push((import.to_string(), j.map(String::from)));
            Some(job.to_string())
        })
        .unwrap();
    assert_eq!(settled, 1);
    assert_eq!(seen.into_inner(), vec![(row.id.clone(), None)]);
    let after = db.import(&row.id).unwrap();
    assert_eq!(after.status, ImportStatus::Paused);
    assert_eq!(after.job_id.as_deref(), Some(job));
    assert!(!db_dir(&tmp)
        .join("imports")
        .join(format!("{}.lock", row.id))
        .exists());
    // No longer `applying`: a new import may start.
    db.claim_import(&root, Path::new("/src2"), None, ImportMode::Copy, 11)
        .unwrap();
}

#[test]
fn settle_fails_a_crashed_import_without_a_job() {
    let (_tmp, mut db, root) = db_with_root();
    let (row, lease) = db
        .claim_import(&root, Path::new("/src"), None, ImportMode::Copy, 10)
        .unwrap();
    drop(lease);
    assert_eq!(db.settle_interrupted(&|_, _| None).unwrap(), 1);
    let after = db.import(&row.id).unwrap();
    assert_eq!(after.status, ImportStatus::Failed);
    assert_eq!(after.job_id, None);
}

/// An id that is not one of ours never names a file: a crafted database
/// could point its lock anywhere. The row still ends as failed.
#[test]
fn an_import_id_that_is_a_path_touches_no_file() {
    let (tmp, mut db, _root) = db_with_root();
    let dir = db_dir(&tmp);
    fs::create_dir_all(dir.join("imports")).unwrap();
    let outside = dir.parent().unwrap().join("x.lock");
    fs::write(&outside, b"not ours").unwrap();
    let id = "../../x";
    db.conn()
        .execute(
            "INSERT INTO imports (id, library_id, source_path, mode, status, started_at)
             SELECT ?1, id, '/src', 'copy', 'applying', 1 FROM libraries",
            [id],
        )
        .unwrap();
    assert!(!ImportLease::held(&dir, id));
    assert_eq!(db.settle_interrupted(&|_, _| None).unwrap(), 1);
    assert_eq!(db.import(id).unwrap().status, ImportStatus::Failed);
    assert_eq!(db.settle_interrupted(&|_, _| None).unwrap(), 0);
    assert_eq!(fs::read(&outside).unwrap(), b"not ours");
    // Nor when it is taken up again.
    assert!(matches!(
        db.reclaim_import(id),
        Err(LibraryDbError::NotFound)
    ));
    assert_eq!(fs::read(&outside).unwrap(), b"not ours");
    assert_eq!(db.import(id).unwrap().status, ImportStatus::Failed);
}

#[test]
fn reclaim_resumes_a_paused_import_unless_another_applies() {
    let (_tmp, mut db, root) = db_with_root();
    let (paused, lease) = db
        .claim_import(&root, Path::new("/src"), None, ImportMode::Copy, 10)
        .unwrap();
    db.finish_import(
        &paused.id,
        ImportStatus::Paused,
        &ImportCounts::default(),
        11,
    )
    .unwrap();
    drop(lease);
    let (other, other_lease) = db
        .claim_import(&root, Path::new("/src2"), None, ImportMode::Copy, 12)
        .unwrap();
    assert!(matches!(
        db.reclaim_import(&paused.id),
        Err(LibraryDbError::ImportRunning)
    ));
    assert_eq!(db.import(&paused.id).unwrap().status, ImportStatus::Paused);
    db.finish_import(&other.id, ImportStatus::Done, &ImportCounts::default(), 13)
        .unwrap();
    drop(other_lease);
    let lease = db.reclaim_import(&paused.id).unwrap();
    assert_eq!(
        db.import(&paused.id).unwrap().status,
        ImportStatus::Applying
    );
    // Held again: a settle leaves it alone.
    assert_eq!(db.settle_interrupted(&|_, _| None).unwrap(), 0);
    drop(lease);
}

#[test]
fn counts_from_a_report() {
    let report = OrganizeReport {
        copied: 2,
        moved: 1,
        skipped: 4,
        failed: 1,
        ..OrganizeReport::default()
    };
    let counts = ImportCounts::from_report(&report, 5);
    assert_eq!(
        counts,
        ImportCounts {
            copied: 2,
            moved: 1,
            in_library: 5,
            skipped: 4,
            failed: 1
        }
    );
}
