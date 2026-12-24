//! Organise apply: writer-level moves and copies first (plan Task 19).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::write::*;
use tempfile::TempDir;

/// A job dir pair: `<tmp>/T` (library root), `<tmp>/d` (app data).
fn setup() -> (TempDir, PathBuf, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("T");
    fs::create_dir_all(&root).unwrap();
    let data = tmp.path().join("d");
    (tmp, root, data)
}

fn organise_job(root: &Path, data: &Path, source: &Path) -> Writer {
    Writer::begin_with(
        root,
        data,
        JobMeta {
            kind: JobKind::Organize,
            source_root: Some(source.to_path_buf()),
            ..JobMeta::default()
        },
    )
    .unwrap()
}

/// The journal lines after the header, as JSON values.
fn journal_entries(data: &Path, job: &str) -> Vec<serde_json::Value> {
    let text = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
    text.lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|v| v["type"] == "entry")
        .collect()
}

fn op_kinds(entries: &[serde_json::Value]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e["op"]["kind"].as_str().unwrap().to_string())
        .collect()
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn mtime(p: &Path) -> SystemTime {
    fs::metadata(p).unwrap().modified().unwrap()
}

#[test]
fn move_in_place_renames_and_journals_before_acting() {
    let (_tmp, root, data) = setup();
    let from = root.join("Sonic Advance 3.gba");
    fs::write(&from, b"GBA-ROM").unwrap();
    let to = root.join("ROMS/GBA/Sonic Advance 3.gba");

    let mut w = organise_job(&root, &data, &root);
    let job = w.job_id().to_string();
    let out = w.move_file(&from, &to, Collision::Rename, Some(7)).unwrap();
    assert_eq!(
        out,
        MoveOutcome::Moved {
            to: to.clone(),
            renamed: false
        }
    );
    assert!(w.has_entries());
    w.finish().unwrap();

    assert!(!from.exists());
    assert_eq!(fs::read(&to).unwrap(), b"GBA-ROM");
    let entries = journal_entries(&data, &job);
    assert_eq!(op_kinds(&entries), ["dir-created", "dir-created", "moved"]);
    assert_eq!(entries[0]["target"], root.join("ROMS").to_str().unwrap());
    assert_eq!(
        entries[1]["target"],
        root.join("ROMS/GBA").to_str().unwrap()
    );
    assert_eq!(entries[2]["op"]["via"], "rename");
    assert_eq!(entries[2]["op"]["from"], from.to_str().unwrap());
    assert_eq!(entries[2]["item"], 7);
    assert_eq!(entries[2]["fp"]["size"], 7);
}

#[test]
fn ensure_dir_journals_only_the_folders_it_creates() {
    let (_tmp, root, data) = setup();
    fs::create_dir_all(root.join("ROMS")).unwrap();
    let mut w = organise_job(&root, &data, &root);
    let job = w.job_id().to_string();
    w.ensure_dir(&root.join("ROMS/GB/Imgs")).unwrap();
    w.ensure_dir(&root.join("ROMS/GB/Imgs")).unwrap();
    w.finish().unwrap();
    assert!(root.join("ROMS/GB/Imgs").is_dir());
    let entries = journal_entries(&data, &job);
    assert_eq!(op_kinds(&entries), ["dir-created", "dir-created"]);
    assert_eq!(entries[0]["target"], root.join("ROMS/GB").to_str().unwrap());
}

#[test]
fn ensure_dir_refuses_a_folder_outside_the_root() {
    let (tmp, root, data) = setup();
    let mut w = organise_job(&root, &data, &root);
    assert!(matches!(
        w.ensure_dir(&tmp.path().join("elsewhere")),
        Err(WriteError::OutsideRoot(_))
    ));
}

#[test]
fn a_source_outside_the_source_root_is_refused() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    let stray = tmp.path().join("stray.gb");
    fs::write(&stray, b"x").unwrap();
    let mut w = organise_job(&root, &data, &src);
    assert!(matches!(
        w.move_file(&stray, &root.join("GB/stray.gb"), Collision::Rename, None),
        Err(WriteError::OutsideRoot(_))
    ));
    assert!(stray.exists());
}

#[test]
fn a_folder_source_is_refused() {
    let (_tmp, root, data) = setup();
    fs::create_dir_all(root.join("game.gb")).unwrap();
    let mut w = organise_job(&root, &data, &root);
    assert!(matches!(
        w.move_file(
            &root.join("game.gb"),
            &root.join("GB/game.gb"),
            Collision::Rename,
            None
        ),
        Err(WriteError::NotAFile(_))
    ));
}

#[test]
fn copy_keeps_the_source_and_the_mtime() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    let from = src.join("Tetris (JUE) (V1.0) [!].gb");
    let bytes: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&from, &bytes).unwrap();
    let old = SystemTime::now() - Duration::from_secs(86_400 * 30);
    filetime::set_file_mtime(&from, filetime::FileTime::from_system_time(old)).unwrap();
    let to = root.join("ROMS/GB/Tetris (JUE) (V1.0) [!].gb");

    let mut w = organise_job(&root, &data, &src);
    let job = w.job_id().to_string();
    let out = w.copy_file(&from, &to, Collision::Rename, Some(0)).unwrap();
    assert_eq!(
        out,
        MoveOutcome::Copied {
            to: to.clone(),
            renamed: false
        }
    );
    w.finish().unwrap();

    assert_eq!(fs::read(&from).unwrap(), bytes, "source untouched");
    assert_eq!(fs::read(&to).unwrap(), bytes);
    let drift = mtime(&to)
        .duration_since(old)
        .unwrap_or_else(|e| e.duration());
    assert!(drift <= Duration::from_secs(2), "mtime kept: {drift:?}");

    let entries = journal_entries(&data, &job);
    assert_eq!(
        op_kinds(&entries),
        ["dir-created", "dir-created", "copied", "copied"]
    );
    assert!(
        entries[2].get("fp").is_none(),
        "intent entry before copying"
    );
    let fp = &entries[3]["fp"];
    assert_eq!(fp["size"], bytes.len() as u64);
    assert_eq!(fp["crc32"], crc32fast::hash(&bytes));
}

#[test]
fn copy_verifies_by_rereading_and_keeps_the_source_on_mismatch() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    let from = src.join("Tetris Worlds (USA).gba");
    fs::write(&from, b"GBA-BYTES").unwrap();
    fs::create_dir_all(root.join("GBA")).unwrap();
    let to = root.join("GBA/Tetris Worlds (USA).gba");

    set_copy_fault(Some(|stage, _| {
        (stage == CopyStage::Verify).then(|| io::Error::new(io::ErrorKind::InvalidData, "corrupt"))
    }));
    let mut w = organise_job(&root, &data, &src);
    let job = w.job_id().to_string();
    let err = w
        .copy_file(&from, &to, Collision::Rename, None)
        .unwrap_err();
    set_copy_fault(None);
    assert!(matches!(err, WriteError::Io(_)), "{err:?}");
    assert!(!w.has_entries());
    w.finish().unwrap();

    assert!(!to.exists(), "no target left");
    assert_eq!(fs::read(&from).unwrap(), b"GBA-BYTES");
    assert!(names_in(&root.join("GBA")).is_empty(), "no temp left");
    let entries = journal_entries(&data, &job);
    assert_eq!(op_kinds(&entries), ["copied"]);
    assert!(entries[0].get("fp").is_none());
}

#[test]
fn a_cross_volume_move_copies_then_deletes_the_source() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    let from = src.join("Tetris 2.nes");
    fs::write(&from, b"NES\x1a....").unwrap();
    let to = root.join("FC/Tetris 2.nes");

    set_copy_fault(Some(|stage, _| {
        (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
    }));
    let mut w = organise_job(&root, &data, &src);
    let job = w.job_id().to_string();
    let out = w.move_file(&from, &to, Collision::Rename, Some(1));
    set_copy_fault(None);
    assert_eq!(
        out.unwrap(),
        MoveOutcome::Moved {
            to: to.clone(),
            renamed: false
        }
    );
    w.finish().unwrap();
    assert!(!from.exists());
    assert_eq!(fs::read(&to).unwrap(), b"NES\x1a....");
    let entries = journal_entries(&data, &job);
    assert_eq!(
        op_kinds(&entries),
        ["dir-created", "moved", "moved", "moved"]
    );
    assert_eq!(entries[1]["op"]["via"], "rename");
    assert_eq!(entries[2]["op"]["via"], "copy");
    assert!(entries[2].get("fp").is_none());
    assert_eq!(entries[3]["op"]["via"], "copy");
    assert_eq!(entries[3]["fp"]["crc32"], crc32fast::hash(b"NES\x1a...."));
}

#[test]
fn a_failed_source_delete_is_reported_as_copied() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    let from = src.join("Tetris Attack.sfc");
    fs::write(&from, b"SNES").unwrap();
    let to = root.join("SFC/Tetris Attack.sfc");

    set_copy_fault(Some(|stage, _| match stage {
        CopyStage::Rename => Some(io::Error::from_raw_os_error(if cfg!(windows) {
            17
        } else {
            18
        })),
        CopyStage::Delete | CopyStage::Aside | CopyStage::Back => {
            Some(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        CopyStage::Verify => None,
    }));
    let mut w = organise_job(&root, &data, &src);
    let job = w.job_id().to_string();
    let out = w.move_file(&from, &to, Collision::Rename, None);
    set_copy_fault(None);
    assert_eq!(
        out.unwrap(),
        MoveOutcome::CopiedNotRemoved {
            to: to.clone(),
            renamed: false
        }
    );
    w.finish().unwrap();
    assert!(from.exists() && to.exists());
    let entries = journal_entries(&data, &job);
    assert_eq!(op_kinds(&entries).last().unwrap(), "copied");
    assert_eq!(
        entries.last().unwrap()["fp"],
        entries[entries.len() - 2]["fp"]
    );
}

#[test]
fn an_existing_target_is_renamed_or_skipped() {
    let (_tmp, root, data) = setup();
    fs::create_dir_all(root.join("GB")).unwrap();
    fs::write(root.join("GB/tetris.gb"), b"EXISTING").unwrap();
    fs::write(root.join("a.gb"), b"A").unwrap();
    fs::write(root.join("b.gb"), b"B").unwrap();

    let mut w = organise_job(&root, &data, &root);
    let out = w
        .move_file(
            &root.join("a.gb"),
            &root.join("GB/Tetris.gb"),
            Collision::Rename,
            None,
        )
        .unwrap();
    assert_eq!(
        out,
        MoveOutcome::Moved {
            to: root.join("GB/Tetris (2).gb"),
            renamed: true
        }
    );
    let out = w
        .move_file(
            &root.join("b.gb"),
            &root.join("GB/Tetris.gb"),
            Collision::Skip,
            None,
        )
        .unwrap();
    assert_eq!(
        out,
        MoveOutcome::SkippedExists {
            existing: root.join("GB/tetris.gb")
        }
    );
    w.finish().unwrap();
    assert_eq!(fs::read(root.join("GB/tetris.gb")).unwrap(), b"EXISTING");
    assert_eq!(fs::read(root.join("GB/Tetris (2).gb")).unwrap(), b"A");
    assert_eq!(fs::read(root.join("b.gb")).unwrap(), b"B");
}

#[test]
fn a_case_only_rename_is_a_noop() {
    let (_tmp, root, data) = setup();
    fs::create_dir_all(root.join("x")).unwrap();
    let from = root.join("x/tetris.gb");
    fs::write(&from, b"T").unwrap();
    set_copy_fault(Some(|stage, _| {
        (stage == CopyStage::Rename).then(|| io::Error::other("no rename expected"))
    }));
    let mut w = organise_job(&root, &data, &root);
    let job = w.job_id().to_string();
    let out = w.move_file(&from, &root.join("x/Tetris.gb"), Collision::Rename, None);
    set_copy_fault(None);
    assert_eq!(
        out.unwrap(),
        MoveOutcome::Moved {
            to: from.clone(),
            renamed: false
        }
    );
    assert!(!w.has_entries());
    w.finish().unwrap();
    assert_eq!(names_in(&root.join("x")), ["tetris.gb"]);
    assert!(journal_entries(&data, &job).is_empty());
}

#[test]
fn no_appledouble_or_temp_files_are_left() {
    let (tmp, root, data) = setup();
    let src = tmp.path().join("S");
    fs::create_dir_all(&src).unwrap();
    for n in ["a.gba", "b.gba"] {
        fs::write(src.join(n), n.as_bytes()).unwrap();
    }
    let mut w = organise_job(&root, &data, &src);
    w.copy_file(
        &src.join("a.gba"),
        &root.join("GBA/a.gba"),
        Collision::Rename,
        None,
    )
    .unwrap();
    w.copy_file(
        &src.join("b.gba"),
        &root.join("GBA/b.gba"),
        Collision::Rename,
        None,
    )
    .unwrap();
    w.finish().unwrap();
    let names = names_in(&root.join("GBA"));
    assert_eq!(names, ["a.gba", "b.gba"]);
    assert!(!names
        .iter()
        .any(|n| n.starts_with("._") || n.ends_with(".tmp")));
}

#[test]
fn clean_temps_removes_only_this_jobs_temps() {
    let (_tmp, root, data) = setup();
    let dir = root.join("GBA");
    fs::create_dir_all(&dir).unwrap();
    let w = organise_job(&root, &data, &root);
    let mine = format!(".coverly-{}-3.tmp", w.job_id());
    fs::write(dir.join(&mine), b"partial").unwrap();
    fs::write(dir.join(".coverly-other-job-1.tmp"), b"other").unwrap();
    fs::write(dir.join("keep.gba"), b"rom").unwrap();
    w.clean_temps(std::slice::from_ref(&dir));
    assert_eq!(names_in(&dir), [".coverly-other-job-1.tmp", "keep.gba"]);
}

/// Whether `dir` lies on a case-insensitive file system (APFS default,
/// FAT, exFAT, NTFS).
fn case_insensitive(dir: &Path) -> bool {
    let probe = dir.join("CaseProbe");
    fs::write(&probe, b"").unwrap();
    let insensitive = dir.join("caseprobe").exists();
    fs::remove_file(&probe).unwrap();
    insensitive
}

#[test]
fn a_target_folder_differing_only_by_case_is_a_noop() {
    // ROMS/gba/x.gba asked to go to ROMS/GBA/x.gba on a case-insensitive
    // volume: it is already there, not a collision with itself.
    let (_tmp, root, data) = setup();
    if !case_insensitive(&root) {
        return;
    }
    fs::create_dir_all(root.join("ROMS/gba")).unwrap();
    let from = root.join("ROMS/gba/x.gba");
    fs::write(&from, b"X").unwrap();
    for collision in [Collision::Rename, Collision::Skip] {
        let mut w = organise_job(&root, &data, &root);
        let job = w.job_id().to_string();
        let out = w.move_file(&from, &root.join("ROMS/GBA/x.gba"), collision, None);
        assert_eq!(
            out.unwrap(),
            MoveOutcome::Moved {
                to: from.clone(),
                renamed: false
            },
            "{collision:?}"
        );
        w.finish().unwrap();
        assert_eq!(names_in(&root.join("ROMS/gba")), ["x.gba"]);
        assert!(journal_entries(&data, &job).is_empty());
    }
}

// --- organize::apply: whole plans (plan Task 21) ---

mod plans {
    use std::collections::BTreeSet;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, SystemTime};

    use coverly_core::cache::Cache;
    use coverly_core::identify::overrides::{remember_manual, Overrides, OVERRIDES_FILE};
    use coverly_core::identify::sniff::fixtures as fx;
    use coverly_core::jobs::ItemErrorKind;
    use coverly_core::organize::apply::{last_apply_dir_reads, set_free_space_override};
    use coverly_core::organize::{
        apply_organize, plan_organize, resume_organize, ApplyEnv, ApplyError, ItemOutcome,
        ItemStatus, MetaProbe, OrganizeAction, OrganizeEnv, OrganizeOptions, OrganizePhase,
        OrganizePlan, OrganizeProgress, OrganizeReport, SkipReason, TransferMode,
    };
    use coverly_core::profiles::{builtin_profiles, Profile};
    use coverly_core::progress::PauseKind;
    use coverly_core::systems::SystemDb;
    use coverly_core::write::trash::FakeTrash;
    use coverly_core::write::{
        list_jobs, set_copy_fault, twin_listings, undo_job, CopyStage, JobKind,
    };
    use filetime::FileTime;
    use tempfile::TempDir;

    struct NoCloud;

    impl MetaProbe for NoCloud {
        fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
            false
        }
    }

    struct World {
        db: SystemDb,
        profiles: Vec<Profile>,
        cache: Cache,
    }

    impl World {
        fn new() -> World {
            World {
                db: SystemDb::builtin(),
                profiles: builtin_profiles(),
                cache: Cache::in_memory().unwrap(),
            }
        }

        fn plan(&self, dir: &Path, opts: OrganizeOptions) -> OrganizePlan {
            let env = OrganizeEnv {
                db: &self.db,
                profiles: &self.profiles,
                cache: &self.cache,
                dats: None,
                probe: &NoCloud,
                online: None,
                titles: None,
                now: SystemTime::now(),
            };
            plan_organize(dir, &opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
        }
    }

    fn offline() -> OrganizeOptions {
        OrganizeOptions {
            layout: "anbernic-stock".into(),
            offline: true,
            ..OrganizeOptions::default()
        }
    }

    /// `<tmp>/pile` (the ROMs) and `<tmp>/data` (app data).
    fn pile() -> (TempDir, PathBuf, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let pile = tmp.path().join("pile");
        fs::create_dir_all(&pile).unwrap();
        let data = tmp.path().join("data");
        (tmp, pile, data)
    }

    fn hour_ago() -> FileTime {
        FileTime::from_system_time(SystemTime::now() - Duration::from_secs(3600))
    }

    /// Writes `bytes` at `path` (parents created) dated one hour back.
    fn put(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        filetime::set_file_mtime(path, hour_ago()).unwrap();
    }

    fn apply_with(
        plan: &OrganizePlan,
        data: &Path,
        cancel: &AtomicBool,
    ) -> Result<OrganizeReport, ApplyError> {
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: data,
            progress: &|_| {},
            cancel,
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        apply_organize(plan, &env)
    }

    fn apply(plan: &OrganizePlan, data: &Path) -> OrganizeReport {
        apply_with(plan, data, &AtomicBool::new(false)).unwrap()
    }

    fn resume(job: &str, data: &Path) -> OrganizeReport {
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        resume_organize(job, &env).unwrap()
    }

    fn id_of(plan: &OrganizePlan, name: &str) -> usize {
        plan.items
            .iter()
            .find(|i| i.sources[0] == Path::new(name))
            .unwrap_or_else(|| panic!("no item {name}"))
            .id
    }

    fn outcome(report: &OrganizeReport, id: usize) -> &ItemOutcome {
        report
            .items
            .iter()
            .find(|o| o.item == id)
            .unwrap_or_else(|| panic!("no outcome for item {id}: {report:?}"))
    }

    fn skip_reason(report: &OrganizeReport, id: usize) -> Option<SkipReason> {
        match &outcome(report, id).status {
            ItemStatus::Skipped { reason } => Some(*reason),
            _ => None,
        }
    }

    /// Every file under `dir`, relative, sorted.
    fn tree(dir: &Path) -> BTreeSet<PathBuf> {
        walkdir(dir)
            .into_iter()
            .map(|p| p.strip_prefix(dir).unwrap().to_path_buf())
            .collect()
    }

    fn walkdir(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let Ok(read) = fs::read_dir(dir) else {
            return out;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                out.extend(walkdir(&path));
            } else {
                out.push(path);
            }
        }
        out
    }

    fn set(paths: &[&str]) -> BTreeSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    /// Until the extraction engine exists, an `Extract` item must never be
    /// carried out as a plain move of the archive (fail closed).
    #[test]
    fn an_extract_item_is_never_moved_as_is() {
        use coverly_core::organize::Transfer;
        use coverly_core::organize::{ArchiveAfter, ExtractEntry, ExtractSource, SheetCheck};
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let mut plan = world.plan(&pile, offline());
        let gba = id_of(&plan, "Advance.gba");
        let item = plan.items.iter_mut().find(|i| i.id == gba).unwrap();
        assert_eq!(item.action, OrganizeAction::Auto);
        item.transfer = Transfer::Extract {
            entries: vec![ExtractEntry {
                index: 0,
                name: "Advance.gba".into(),
                size: 1,
                crc32: None,
                target: PathBuf::from("ROMS/GBA/Advance.gba"),
            }],
            bytes: 1,
            archive_after: ArchiveAfter::Trash,
            source: ExtractSource::Builtin,
            sheet_check: SheetCheck::Read,
            m3u: None,
            folder_game: false,
        };

        let report = apply(&plan, &data);
        assert_eq!(report.moved, 0, "{report:?}");
        assert_eq!(report.copied, 0, "{report:?}");
        assert_eq!(tree(&pile), set(&["Advance.gba"]));
    }

    #[test]
    fn apply_moves_auto_items_and_leaves_review_and_left_items() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        put(&pile.join("Half.gba.crdownload"), b"partial");
        put(&pile.join("notes.txt"), b"hello");
        let world = World::new();
        let mut plan = world.plan(&pile, offline());
        let (gba, gb) = (id_of(&plan, "Advance.gba"), id_of(&plan, "Boy.gb"));
        assert_eq!(plan.mode, TransferMode::Move);
        // The user has not answered for the Game Boy file yet.
        plan.items.iter_mut().find(|i| i.id == gb).unwrap().action = OrganizeAction::Review;

        let report = apply(&plan, &data);
        assert_eq!(report.moved, 1, "{report:?}");
        assert_eq!(report.failed, 0);
        assert!(report.paused.is_none());
        assert!(matches!(outcome(&report, gba).status, ItemStatus::Moved));
        assert_eq!(
            outcome(&report, gba).targets,
            [pile.join("ROMS/GBA/Advance.gba")]
        );
        assert_eq!(skip_reason(&report, gb), Some(SkipReason::NotDecided));
        assert_eq!(
            tree(&pile),
            set(&[
                "ROMS/GBA/Advance.gba",
                "Boy.gb",
                "Half.gba.crdownload",
                "notes.txt"
            ])
        );

        // One finished organise job, with its plan, undone in one go.
        let job = report.job.clone().expect("a job");
        let jobs = list_jobs(&data).unwrap();
        assert_eq!(jobs[0].job, job);
        assert_eq!(jobs[0].kind, JobKind::Organize);
        assert!(jobs[0].complete);
        let saved: OrganizePlan = serde_json::from_slice(
            &fs::read(data.join("jobs").join(format!("{job}.plan.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(saved, plan);
        undo_job(&data, &job).unwrap();
        assert_eq!(
            tree(&pile),
            set(&["Advance.gba", "Boy.gb", "Half.gba.crdownload", "notes.txt"])
        );
    }

    #[test]
    fn copy_mode_into_another_root_keeps_the_pile() {
        let (tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        let card = tmp.path().join("card");
        fs::create_dir_all(&card).unwrap();
        let world = World::new();
        let plan = world.plan(
            &pile,
            OrganizeOptions {
                target: Some(card.clone()),
                mode: Some(TransferMode::Copy),
                ..offline()
            },
        );
        let before = tree(&pile);
        let report = apply(&plan, &data);
        assert_eq!((report.copied, report.moved), (2, 0), "{report:?}");
        assert!(report
            .items
            .iter()
            .all(|o| matches!(o.status, ItemStatus::Copied)));
        assert_eq!(tree(&pile), before, "the pile is untouched");
        assert_eq!(
            tree(&card),
            set(&["ROMS/GBA/Advance.gba", "ROMS/GB/Boy.gb"])
        );
        assert_eq!(
            fs::read(card.join("ROMS/GBA/Advance.gba")).unwrap(),
            fx::gba_tagged(1)
        );
        undo_job(&data, report.job.as_deref().unwrap()).unwrap();
        assert!(tree(&card).is_empty());
        assert_eq!(tree(&pile), before);
    }

    #[test]
    fn a_target_created_after_planning_gets_a_numbered_name() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        // Another program puts a different file there meanwhile, in
        // another case.
        put(&pile.join("ROMS/GBA/advance.GBA"), b"someone else's");

        let report = apply(&plan, &data);
        let id = id_of(&plan, "Advance.gba");
        assert!(matches!(outcome(&report, id).status, ItemStatus::Moved));
        assert_eq!(
            outcome(&report, id).targets,
            [pile.join("ROMS/GBA/Advance (2).gba")]
        );
        assert_eq!(
            fs::read(pile.join("ROMS/GBA/advance.GBA")).unwrap(),
            b"someone else's"
        );
    }

    #[test]
    fn the_same_content_already_at_the_target_is_skipped() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        put(&pile.join("ROMS/GBA/Advance.gba"), &fx::gba_tagged(1));

        let report = apply(&plan, &data);
        let id = id_of(&plan, "Advance.gba");
        assert_eq!(skip_reason(&report, id), Some(SkipReason::AlreadyPresent));
        assert!(pile.join("Advance.gba").exists());
        assert_eq!(report.job, None, "nothing changed: no job");
    }

    #[test]
    fn a_source_changed_after_planning_is_skipped() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        put(&pile.join("Other.gba"), &fx::gba_tagged(2));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        // Rewritten with other bytes (and a newer date) after planning.
        let mut bytes = fx::gba_tagged(3);
        bytes.extend_from_slice(b"more");
        fs::write(pile.join("Advance.gba"), &bytes).unwrap();
        fs::remove_file(pile.join("Other.gba")).unwrap();

        let report = apply(&plan, &data);
        assert_eq!(
            skip_reason(&report, id_of(&plan, "Advance.gba")),
            Some(SkipReason::ChangedSincePlan)
        );
        assert_eq!(
            skip_reason(&report, id_of(&plan, "Other.gba")),
            Some(SkipReason::SourceMissing)
        );
        assert_eq!(fs::read(pile.join("Advance.gba")).unwrap(), bytes);
        assert_eq!(report.moved, 0);
    }

    #[test]
    fn a_set_collision_skips_the_whole_set() {
        let (_tmp, pile, data) = pile();
        put(
            &pile.join("Game.cue"),
            b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
        );
        put(&pile.join("Game.bin"), &fx::psx_iso(true, false));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let id = id_of(&plan, "Game.cue");
        let item = plan.items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(item.action, OrganizeAction::Auto, "{item:?}");
        // A track with the set's name appears in the target folder.
        let track = plan.target_root.join(&item.set_targets[0]);
        put(&track, b"not this game");

        let report = apply(&plan, &data);
        assert_eq!(skip_reason(&report, id), Some(SkipReason::CollisionSet));
        assert!(pile.join("Game.cue").exists() && pile.join("Game.bin").exists());
        assert!(!plan
            .target_root
            .join(item.target.as_ref().unwrap())
            .exists());
        assert_eq!(fs::read(&track).unwrap(), b"not this game");
    }

    #[test]
    fn not_enough_space_refuses_to_start_with_numbers() {
        let (tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let card = tmp.path().join("card");
        fs::create_dir_all(&card).unwrap();
        let world = World::new();
        let plan = world.plan(
            &pile,
            OrganizeOptions {
                target: Some(card),
                mode: Some(TransferMode::Copy),
                ..offline()
            },
        );
        set_free_space_override(Some(|_| Some(10)));
        let result = apply_with(&plan, &data, &AtomicBool::new(false));
        set_free_space_override(None);
        let size = fx::gba_tagged(1).len() as u64;
        match result {
            Err(ApplyError::NoSpace { needed, free }) => {
                assert_eq!(free, 10);
                assert_eq!(needed, size + size.div_ceil(100));
            }
            other => panic!("expected NoSpace, got {other:?}"),
        }
        assert!(list_jobs(&data).unwrap().is_empty(), "no journal");
        assert!(pile.join("Advance.gba").exists());
    }

    #[test]
    fn free_space_reads_the_volume() {
        let tmp = TempDir::new().unwrap();
        let free = coverly_core::organize::free_space(tmp.path());
        assert!(free.is_some_and(|f| f > 0), "{free:?}");
        // A folder not created yet is measured on its nearest parent.
        assert!(coverly_core::organize::free_space(&tmp.path().join("a/b")).is_some());
    }

    /// Three Game Boy files and one GBA file, planned in place.
    fn three_gb(world: &World) -> (TempDir, PathBuf, PathBuf, OrganizePlan) {
        let (tmp, pile, data) = pile();
        put(&pile.join("A.gba"), &fx::gba_tagged(1));
        for (n, name) in ["B.gb", "C.gb", "D.gb"].iter().enumerate() {
            put(&pile.join(name), &fx::gb_tagged(0x00, n as u8 + 1));
        }
        let plan = world.plan(&pile, offline());
        assert_eq!(plan.items[0].sources[0], Path::new("A.gba"));
        (tmp, pile, data, plan)
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_target_pauses_and_resume_finishes_into_the_same_journal() {
        use std::os::unix::fs::PermissionsExt;
        let world = World::new();
        let (_tmp, pile, data, plan) = three_gb(&world);
        let gb_dir = pile.join("ROMS/GB");
        fs::create_dir_all(&gb_dir).unwrap();
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o555)).unwrap();

        let report = apply(&plan, &data);
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(report.paused, Some(PauseKind::Volume), "{report:?}");
        assert_eq!(report.pause_reason, Some(ItemErrorKind::WriteDenied));
        assert_eq!(report.moved, 1);
        let resumable: Vec<usize> = ["B.gb", "C.gb", "D.gb"]
            .iter()
            .map(|n| id_of(&plan, n))
            .collect();
        assert_eq!(report.resumable_items, resumable);
        let job = report.job.clone().unwrap();
        assert!(!list_jobs(&data).unwrap()[0].complete, "paused, not done");

        let resumed = resume(&job, &data);
        assert_eq!(resumed.job.as_deref(), Some(job.as_str()));
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert_eq!(resumed.moved, 4, "counts merge both runs: {resumed:?}");
        assert!(resumed.resumable_items.is_empty());
        assert_eq!(
            tree(&pile),
            set(&[
                "ROMS/GBA/A.gba",
                "ROMS/GB/B.gb",
                "ROMS/GB/C.gb",
                "ROMS/GB/D.gb"
            ])
        );
        let jobs = list_jobs(&data).unwrap();
        assert_eq!(jobs.len(), 1, "one journal for both runs");
        assert!(jobs[0].complete);

        undo_job(&data, &job).unwrap();
        assert_eq!(tree(&pile), set(&["A.gba", "B.gb", "C.gb", "D.gb"]));
    }

    fn disk_full_on_gb(stage: CopyStage, path: &Path) -> Option<io::Error> {
        (stage == CopyStage::Rename && path.extension().is_some_and(|e| e == "gb"))
            .then(|| io::Error::from_raw_os_error(28))
    }

    #[cfg(unix)]
    #[test]
    fn a_full_disk_pauses() {
        let world = World::new();
        let (_tmp, pile, data, plan) = three_gb(&world);
        set_copy_fault(Some(disk_full_on_gb));
        let report = apply(&plan, &data);
        set_copy_fault(None);
        assert_eq!(report.paused, Some(PauseKind::Volume));
        assert_eq!(report.pause_reason, Some(ItemErrorKind::DiskFull));
        assert_eq!(report.resumable_items.len(), 3);
        assert!(pile.join("B.gb").exists());
    }

    thread_local! {
        /// The pile whose disk is pulled when an original is deleted, where
        /// it is meanwhile, and the name of that original.
        static PULLED: std::cell::RefCell<Option<(PathBuf, PathBuf, &'static str)>> =
            const { std::cell::RefCell::new(None) };
    }

    fn other_disk(stage: CopyStage, _: &Path) -> Option<io::Error> {
        (stage == CopyStage::Rename).then(|| io::Error::from(io::ErrorKind::CrossesDevices))
    }

    fn pulled_at_the_deletion(stage: CopyStage, path: &Path) -> Option<io::Error> {
        let last = PULLED.with_borrow(|p| p.as_ref().unwrap().2);
        if stage == CopyStage::Delete && path.ends_with(last) {
            PULLED.with_borrow(|p| {
                let (at, away, _) = p.as_ref().unwrap();
                fs::rename(at, away).unwrap();
            });
            return Some(io::Error::from(io::ErrorKind::NotFound));
        }
        other_disk(stage, path)
    }

    #[test]
    fn a_disk_pulled_at_the_deletion_of_an_original_pauses() {
        const LOOSE: [&str; 2] = ["Boy.gb", "Boy.sav"];
        const DISC: [&str; 2] = ["Game.bin", "Game.cue"];
        for (files, last) in [
            (LOOSE, "Boy.gb"),
            (LOOSE, "Boy.sav"),
            (DISC, "Game.bin"),
            (DISC, "Game.cue"),
        ] {
            let (tmp, pile, data) = pile();
            if files == LOOSE {
                put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
                put(&pile.join("Boy.sav"), b"save");
            } else {
                put(
                    &pile.join("Game.cue"),
                    b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n",
                );
                put(&pile.join("Game.bin"), &fx::psx_iso(true, false));
            }
            let world = World::new();
            let card = tmp.path().join("card");
            fs::create_dir(&card).unwrap();
            let options = OrganizeOptions {
                target: Some(card.clone()),
                mode: Some(TransferMode::Move),
                ..offline()
            };
            let plan = world.plan(&pile, options);
            let away = tmp.path().join("away");
            PULLED.set(Some((pile.clone(), away.clone(), last)));
            set_copy_fault(Some(pulled_at_the_deletion));
            let report = apply(&plan, &data);
            set_copy_fault(None);
            let volume_gone = Some(ItemErrorKind::VolumeGone);
            assert_eq!(report.pause_reason, volume_gone, "{last}: {report:?}");
            assert_eq!(report.resumable_items.len(), 1, "{last}: {report:?}");
            fs::rename(&away, &pile).unwrap();
            assert!(pile.join(last).is_file());

            let job = report.job.unwrap();
            set_copy_fault(Some(other_disk));
            let resumed = resume(&job, &data);
            let (left, there) = (tree(&pile), tree(&card));
            let undone = undo_job(&data, &job);
            set_copy_fault(None);
            assert!(resumed.paused.is_none(), "{last}: {resumed:?}");
            assert_eq!(left, set(&[]), "{last}: {resumed:?}");
            assert_eq!(there.len(), 2, "{last}: {there:?} {resumed:?}");
            let named = |n: &&str| there.iter().any(|t| Path::new(t).ends_with(n));
            assert!(files.iter().all(named), "{last}: {there:?}");
            undone.unwrap();
            assert_eq!(tree(&pile), set(&files), "{last}");
            assert_eq!(tree(&card), set(&[]), "{last}");
        }
    }

    fn killed_at_the_aside(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if stage == CopyStage::Aside {
            fs::write(path, b"level 9").unwrap();
            panic!("killed");
        }
        other_disk(stage, path)
    }

    /// Killed right before the original is deleted, and a new file takes its
    /// name: the original gets another one, and the resume says which.
    #[test]
    fn a_resume_names_an_original_whose_name_was_taken() {
        let (tmp, pile, data) = pile();
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        let world = World::new();
        let card = tmp.path().join("card");
        fs::create_dir(&card).unwrap();
        let options = OrganizeOptions {
            target: Some(card.clone()),
            mode: Some(TransferMode::Move),
            ..offline()
        };
        let plan = world.plan(&pile, options);
        set_copy_fault(Some(killed_at_the_aside));
        let killed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            apply(&plan, &data);
        }));
        set_copy_fault(None);
        assert!(killed.is_err() && !pile.join("Boy.gb").exists());
        put(&pile.join("Boy.gb"), b"new");
        let job = list_jobs(&data).unwrap()[0].job.clone();
        set_copy_fault(Some(other_disk));
        let report = resume(&job, &data);
        set_copy_fault(None);
        let renamed = pile.join("Boy (1).gb");
        assert_eq!(fs::read(&renamed).unwrap(), b"level 9");
        assert_eq!(fs::read(pile.join("Boy.gb")).unwrap(), b"new");
        assert_eq!(report.originals_renamed, [renamed], "{report:?}");
    }

    /// Written, and its name taken, right before the original is deleted: it
    /// stays with another name, and the move says which.
    #[test]
    fn a_move_names_an_original_whose_name_was_taken() {
        fn taken(stage: CopyStage, path: &Path) -> Option<io::Error> {
            if stage == CopyStage::Aside {
                fs::write(path, b"level 9").unwrap();
                fs::write(path.with_file_name("Boy.gb"), b"new").unwrap();
                return None;
            }
            other_disk(stage, path)
        }
        let (tmp, pile, data) = pile();
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        let world = World::new();
        let card = tmp.path().join("card");
        fs::create_dir(&card).unwrap();
        let options = OrganizeOptions {
            target: Some(card.clone()),
            mode: Some(TransferMode::Move),
            ..offline()
        };
        let plan = world.plan(&pile, options);
        set_copy_fault(Some(taken));
        let report = apply(&plan, &data);
        set_copy_fault(None);
        let renamed = pile.join("Boy (1).gb");
        assert_eq!(fs::read(&renamed).unwrap(), b"level 9");
        assert_eq!(fs::read(pile.join("Boy.gb")).unwrap(), b"new");
        assert_eq!(report.items[0].status, ItemStatus::CopiedNotRemoved);
        assert_eq!(report.originals_renamed, [renamed], "{report:?}");
    }

    /// The original of a set changed while its disk was away, or its copy
    /// did: they are not the same any more, and both stay.
    #[test]
    fn a_disc_that_changed_while_its_disk_was_away_is_not_deleted() {
        for (change_copy, last) in [(false, "Game.cue"), (true, "Game.cue"), (true, "Game.bin")] {
            let (tmp, pile, data) = pile();
            let cue = b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n";
            put(&pile.join("Game.cue"), cue);
            put(&pile.join("Game.bin"), &fx::psx_iso(true, false));
            let world = World::new();
            let card = tmp.path().join("card");
            fs::create_dir(&card).unwrap();
            let options = OrganizeOptions {
                target: Some(card.clone()),
                mode: Some(TransferMode::Move),
                ..offline()
            };
            let plan = world.plan(&pile, options);
            let away = tmp.path().join("away");
            PULLED.set(Some((pile.clone(), away.clone(), last)));
            set_copy_fault(Some(pulled_at_the_deletion));
            let report = apply(&plan, &data);
            set_copy_fault(None);
            fs::rename(&away, &pile).unwrap();

            // Other bytes, the same size and time.
            let original = pile.join(last);
            let copy = tree(&card).into_iter().find(|t| t.ends_with(last)).unwrap();
            let at = if change_copy {
                card.join(copy)
            } else {
                original.clone()
            };
            let time = fs::metadata(&at).unwrap().modified().unwrap();
            let mut bytes = fs::read(&at).unwrap();
            let end = bytes.len() - 1;
            bytes[end] ^= 1;
            fs::write(&at, &bytes).unwrap();
            let file = fs::File::options().write(true).open(&at).unwrap();
            file.set_modified(time).unwrap();
            drop(file);
            let before = fs::read(&original).unwrap();

            set_copy_fault(Some(other_disk));
            let resumed = resume(&report.job.unwrap(), &data);
            set_copy_fault(None);
            assert_eq!(fs::read(&original).unwrap(), before, "{last}: {resumed:?}");
            assert_eq!(fs::read(&at).unwrap(), bytes, "{last}: {resumed:?}");
        }
    }

    #[cfg(unix)]
    fn disk_full_on_sav(stage: CopyStage, path: &Path) -> Option<io::Error> {
        (stage == CopyStage::Rename && path.extension().is_some_and(|e| e == "sav"))
            .then(|| io::Error::from_raw_os_error(28))
    }

    #[cfg(unix)]
    #[test]
    fn a_pause_on_a_companion_is_finished_by_resume() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        put(&pile.join("Boy.sav"), b"save");
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let id = id_of(&plan, "Boy.gb");
        assert_eq!(plan.items[id].companions.len(), 1, "{:?}", plan.items[id]);

        set_copy_fault(Some(disk_full_on_sav));
        let report = apply(&plan, &data);
        set_copy_fault(None);
        assert_eq!(report.pause_reason, Some(ItemErrorKind::DiskFull));
        assert_eq!(report.resumable_items, [id]);
        assert!(pile.join("ROMS/GB/Boy.gb").exists());
        assert!(pile.join("Boy.sav").exists(), "the save is still behind");

        let job = report.job.clone().unwrap();
        let resumed = resume(&job, &data);
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert_eq!(resumed.moved, 1, "{resumed:?}");
        assert_eq!(tree(&pile), set(&["ROMS/GB/Boy.gb", "ROMS/GB/Boy.sav"]));
        assert_eq!(
            outcome(&resumed, id).targets,
            [pile.join("ROMS/GB/Boy.gb"), pile.join("ROMS/GB/Boy.sav")]
        );

        undo_job(&data, &job).unwrap();
        assert_eq!(tree(&pile), set(&["Boy.gb", "Boy.sav"]));
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_resume_does_not_copy_a_companion_twice() {
        use std::os::unix::fs::PermissionsExt;
        let (tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        put(&pile.join("Advance.sav"), b"save");
        put(&pile.join("Boy.gb"), &fx::gb_tagged(0x00, 1));
        let card = tmp.path().join("card");
        let gb_dir = card.join("ROMS/GB");
        fs::create_dir_all(&gb_dir).unwrap();
        let world = World::new();
        let plan = world.plan(
            &pile,
            OrganizeOptions {
                target: Some(card.clone()),
                mode: Some(TransferMode::Copy),
                ..offline()
            },
        );
        // The GB copy pauses the run after the GBA game and its save.
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let report = apply(&plan, &data);
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            report.pause_reason,
            Some(ItemErrorKind::WriteDenied),
            "{report:?}"
        );
        let job = report.job.clone().unwrap();

        let resumed = resume(&job, &data);
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert_eq!(resumed.copied, 2, "{resumed:?}");
        assert_eq!(
            tree(&card),
            set(&[
                "ROMS/GBA/Advance.gba",
                "ROMS/GBA/Advance.sav",
                "ROMS/GB/Boy.gb"
            ])
        );
    }

    #[cfg(unix)]
    fn bad_copy_of_bin(stage: CopyStage, path: &Path) -> Option<io::Error> {
        (stage == CopyStage::Verify && path.extension().is_some_and(|e| e == "bin"))
            .then(|| io::Error::new(io::ErrorKind::InvalidData, "copy verification failed"))
    }

    #[cfg(unix)]
    #[test]
    fn a_copied_set_rolled_back_is_copied_whole_by_resume() {
        use std::os::unix::fs::PermissionsExt;
        let (tmp, pile, data) = pile();
        put(
            &pile.join("Game.cue"),
            b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
        );
        put(&pile.join("Game.bin"), &fx::psx_iso(true, false));
        put(&pile.join("Zz.gb"), &fx::gb_tagged(0x00, 1));
        let card = tmp.path().join("card");
        let gb_dir = card.join("ROMS/GB");
        fs::create_dir_all(&gb_dir).unwrap();
        let world = World::new();
        let plan = world.plan(
            &pile,
            OrganizeOptions {
                target: Some(card.clone()),
                mode: Some(TransferMode::Copy),
                ..offline()
            },
        );
        let set_id = id_of(&plan, "Game.cue");
        assert!(id_of(&plan, "Zz.gb") > set_id, "the set goes first");
        // The track's copy fails (the cue's copy is rolled back), then the
        // Game Boy folder pauses the run.
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o555)).unwrap();
        set_copy_fault(Some(bad_copy_of_bin));
        let report = apply(&plan, &data);
        set_copy_fault(None);
        fs::set_permissions(&gb_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            matches!(outcome(&report, set_id).status, ItemStatus::Failed { .. }),
            "{report:?}"
        );
        assert_eq!(report.pause_reason, Some(ItemErrorKind::WriteDenied));
        let set_dir = card.join(
            plan.items[set_id]
                .target
                .as_ref()
                .unwrap()
                .parent()
                .unwrap(),
        );
        assert!(super::names_in(&set_dir).is_empty(), "the cue went back");

        let resumed = resume(report.job.as_deref().unwrap(), &data);
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert!(
            matches!(outcome(&resumed, set_id).status, ItemStatus::Copied),
            "{resumed:?}"
        );
        assert_eq!(
            super::names_in(&set_dir),
            ["Game.bin", "Game.cue"],
            "the whole set"
        );
    }

    thread_local! {
        /// Whether a program keeps the copy of the sheet open, or writes it
        /// and closes it, and the file it has open.
        static SHEET: std::cell::RefCell<Option<(bool, Option<fs::File>)>> =
            const { std::cell::RefCell::new(None) };
    }

    fn sheet_in_use_and_bad_track(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if stage != CopyStage::Verify || path.extension().is_none_or(|e| e != "bin") {
            return None;
        }
        SHEET.with(|s| {
            if let Some((stays_open, held)) = s.borrow_mut().as_mut() {
                let sheet = path.with_file_name("Game.cue");
                if *stays_open {
                    let mut how = fs::File::options();
                    *held = Some(how.read(true).write(true).open(sheet).unwrap());
                } else {
                    fs::write(sheet, b"written by a program").unwrap();
                }
            }
        });
        Some(io::Error::new(io::ErrorKind::InvalidData, "bad copy"))
    }

    /// A set is copied, one of its files fails and the copies go again: not
    /// the one that a program wrote meanwhile, or has open.
    #[test]
    fn a_copy_in_use_stays_when_its_set_is_rolled_back() {
        for stays_open in [false, true] {
            let (tmp, pile, data) = pile();
            put(
                &pile.join("Game.cue"),
                b"FILE \"Game.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
            );
            put(&pile.join("Game.bin"), &fx::psx_iso(true, false));
            let card = tmp.path().join("card");
            fs::create_dir_all(&card).unwrap();
            let plan = World::new().plan(
                &pile,
                OrganizeOptions {
                    target: Some(card.clone()),
                    mode: Some(TransferMode::Copy),
                    ..offline()
                },
            );
            let id = id_of(&plan, "Game.cue");
            let sheet = card.join(plan.items[id].target.as_ref().unwrap());
            SHEET.with(|s| *s.borrow_mut() = Some((stays_open, None)));
            set_copy_fault(Some(sheet_in_use_and_bad_track));
            let report = apply(&plan, &data);
            set_copy_fault(None);
            let (_, held) = SHEET.with(|s| s.borrow_mut().take()).unwrap();
            assert_eq!(held.is_some(), stays_open);
            assert!(sheet.is_file(), "{stays_open} {report:?}");
            let said = format!("{:?}", outcome(&report, id));
            assert!(said.contains("Game.cue"), "{said}");
            assert_eq!(tree(&pile).len(), 2, "the originals stay");
        }
    }

    #[test]
    fn leftover_temps_of_the_job_are_cleaned_on_resume() {
        let world = World::new();
        let (_tmp, pile, data, plan) = three_gb(&world);
        set_copy_fault(Some(disk_full_on_gb));
        let report = apply(&plan, &data);
        set_copy_fault(None);
        let job = report.job.clone().unwrap();
        // What a crash in the middle of a copy leaves behind.
        let gb_dir = pile.join("ROMS/GB");
        let temp = gb_dir.join(format!(".coverly-{job}-7.tmp"));
        put(&temp, b"half a copy");
        let foreign = gb_dir.join(".coverly-otherjob-1.tmp");
        put(&foreign, b"not ours");

        let resumed = resume(&job, &data);
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert!(!temp.exists(), "the job's temp is gone");
        assert!(foreign.exists(), "another job's temp stays");
    }

    static CANCEL_AFTER_FIRST: AtomicBool = AtomicBool::new(false);

    fn cancel_on_first_rename(stage: CopyStage, _: &Path) -> Option<io::Error> {
        if stage == CopyStage::Rename {
            CANCEL_AFTER_FIRST.store(true, Ordering::SeqCst);
        }
        None
    }

    #[test]
    fn cancel_between_items_keeps_what_was_done_undoable() {
        let world = World::new();
        let (_tmp, pile, data, plan) = three_gb(&world);
        set_copy_fault(Some(cancel_on_first_rename));
        let report = apply_with(&plan, &data, &CANCEL_AFTER_FIRST).unwrap();
        set_copy_fault(None);
        assert_eq!(report.moved, 1, "{report:?}");
        for name in ["B.gb", "C.gb", "D.gb"] {
            assert_eq!(
                skip_reason(&report, id_of(&plan, name)),
                Some(SkipReason::Cancelled)
            );
        }
        assert!(report.paused.is_none());
        assert!(pile.join("ROMS/GBA/A.gba").exists());
        let job = report.job.clone().unwrap();
        assert!(list_jobs(&data).unwrap()[0].complete);
        undo_job(&data, &job).unwrap();
        assert_eq!(tree(&pile), set(&["A.gba", "B.gb", "C.gb", "D.gb"]));
    }

    static LOST_AFTER_FIRST: AtomicBool = AtomicBool::new(false);

    fn lose_on_first_rename(stage: CopyStage, _: &Path) -> Option<io::Error> {
        if stage == CopyStage::Rename {
            LOST_AFTER_FIRST.store(true, Ordering::SeqCst);
        }
        None
    }

    #[test]
    fn volume_lost_pauses_between_items() {
        let world = World::new();
        let (_tmp, pile, data, plan) = three_gb(&world);
        set_copy_fault(Some(lose_on_first_rename));
        let env = ApplyEnv {
            volume_lost: Some(&LOST_AFTER_FIRST),
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        let report = apply_organize(&plan, &env).unwrap();
        set_copy_fault(None);
        assert_eq!(report.moved, 1, "{report:?}");
        assert_eq!(report.paused, Some(PauseKind::Volume), "{report:?}");
        assert_eq!(report.pause_reason, Some(ItemErrorKind::VolumeGone));
        let mut rest: Vec<usize> = ["B.gb", "C.gb", "D.gb"]
            .iter()
            .map(|n| id_of(&plan, n))
            .collect();
        rest.sort_unstable();
        let mut resumable = report.resumable_items.clone();
        resumable.sort_unstable();
        assert_eq!(resumable, rest);
        // The drive is back: resume finishes into the same journal.
        let job = report.job.clone().unwrap();
        let done = resume(&job, &data);
        assert!(done.paused.is_none(), "{done:?}");
        assert!(pile.join("ROMS/GBA/A.gba").exists());
        assert!(!pile.join("B.gb").exists());
    }

    #[test]
    fn apply_uses_a_directory_index() {
        let (_tmp, pile, data) = pile();
        for n in 0..300u32 {
            // Distinct contents, or the copies would be duplicates.
            let mut bytes = fx::gba_tagged((n % 250) as u8);
            bytes.extend_from_slice(&n.to_le_bytes());
            put(&pile.join(format!("Game {n:03}.gba")), &bytes);
        }
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let listings = twin_listings();
        let seen: std::sync::Mutex<Vec<OrganizeProgress>> = std::sync::Mutex::new(Vec::new());
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|p| seen.lock().unwrap().push(p),
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        let report = apply_organize(&plan, &env).unwrap();
        assert_eq!(report.moved, 300, "{:?}", report.items.first());
        assert!(last_apply_dir_reads() <= 3, "{}", last_apply_dir_reads());
        assert_eq!(twin_listings() - listings, 0, "no folder listing per file");
        let seen = seen.into_inner().unwrap();
        assert!(seen.iter().all(|p| p.phase == OrganizePhase::Apply));
        assert_eq!(seen.last().map(|p| (p.done, p.total)), Some((300, 300)));
    }

    #[test]
    fn identity_overrides_follow_moved_roms() {
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let from = plan.source_root.join("Advance.gba");
        let to = plan.target_root.join("ROMS/GBA/Advance.gba");
        remember_manual(&data, &from, "Advance Wars (USA)", "manual").unwrap();

        let report = apply(&plan, &data);
        assert_eq!(report.moved, 1);
        let o = Overrides::read(&data.join(OVERRIDES_FILE));
        assert!(o.get(&from).is_none());
        assert_eq!(o.get(&to).unwrap().name, "Advance Wars (USA)");
        let job = report.job.unwrap();
        let journal = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
        assert!(journal.contains("\"override-moved\""));

        undo_job(&data, &job).unwrap();
        let o = Overrides::read(&data.join(OVERRIDES_FILE));
        assert_eq!(o.get(&from).unwrap().name, "Advance Wars (USA)");
        assert!(o.get(&to).is_none());
    }

    #[test]
    fn a_pinned_logo_follows_the_rom_and_comes_back_on_undo() {
        use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
        use coverly_core::profiles::Media;
        let (_tmp, pile, data) = pile();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let from = plan.source_root.join("Advance.gba");
        let to = plan.target_root.join("ROMS/GBA/Advance.gba");
        let path = data.join(CHOICES_FILE);
        let mut c = ArtChoices::default();
        c.pin(
            &from,
            Media::Logo,
            ArtChoice {
                source: "steamgriddb".into(),
                url: "https://cdn2.steamgriddb.com/logo/1.png".into(),
                chosen_at: 1,
                ..ArtChoice::default()
            },
        );
        c.save(&path).unwrap();

        let report = apply(&plan, &data);
        assert_eq!(report.moved, 1);
        let c = ArtChoices::read(&path);
        assert!(c.get(&from).is_none());
        assert!(c.slot(&to, Media::Logo).is_some());
        let job = report.job.unwrap();
        let journal = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
        assert!(journal.contains("\"choice-moved\""));

        undo_job(&data, &job).unwrap();
        let c = ArtChoices::read(&path);
        assert!(c.slot(&from, Media::Logo).is_some());
        assert!(c.get(&to).is_none());
    }

    #[test]
    fn choices_in_their_own_folder_follow_the_rom_apart_from_the_backups() {
        // The app keeps identities and art choices in its data folder, and
        // journals in a custom backup location: both must be honoured.
        use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
        use coverly_core::profiles::Media;
        let (_tmp, pile, data) = pile();
        let app = data.parent().unwrap().join("app-data");
        fs::create_dir_all(&app).unwrap();
        put(&pile.join("Advance.gba"), &fx::gba_tagged(1));
        let world = World::new();
        let plan = world.plan(&pile, offline());
        let from = plan.source_root.join("Advance.gba");
        let to = plan.target_root.join("ROMS/GBA/Advance.gba");
        let path = app.join(CHOICES_FILE);
        let mut c = ArtChoices::default();
        c.pin(
            &from,
            Media::Logo,
            ArtChoice {
                source: "steamgriddb".into(),
                url: "https://cdn2.steamgriddb.com/logo/1.png".into(),
                chosen_at: 1,
                ..ArtChoice::default()
            },
        );
        c.save(&path).unwrap();
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: Some(&app),
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        let report = apply_organize(&plan, &env).unwrap();
        assert_eq!(report.moved, 1);
        assert!(ArtChoices::read(&path).slot(&to, Media::Logo).is_some());
        assert!(!data.join(CHOICES_FILE).exists(), "never in the backups");
        undo_job(&data, &report.job.unwrap()).unwrap();
        let c = ArtChoices::read(&path);
        assert!(c.slot(&from, Media::Logo).is_some(), "undo finds them");
        assert!(c.get(&to).is_none());
    }

    #[test]
    fn resume_of_a_job_without_a_plan_fails() {
        let (_tmp, _pile, data) = pile();
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        assert!(matches!(
            resume_organize("20261017T000000Z-0000-0000", &env),
            Err(ApplyError::NoPlan(_))
        ));
    }
}

// --- Duplicates set aside by Organise (duplicates spec §7.1; plan Task 26) ---

mod set_aside {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    use std::time::SystemTime;

    use coverly_core::archive::testing::{sevenz, SevenZShape};
    use coverly_core::cache::Cache;
    use coverly_core::dedupe::testing::pin_mtime;
    use coverly_core::dedupe::QuarantineChoice;
    use coverly_core::identify::sniff::fixtures as fx;
    use coverly_core::organize::{
        apply_organize, plan_organize, ApplyEnv, ItemStatus, MetaProbe, OrganizeEnv,
        OrganizeOptions, OrganizePlan, OrganizeReport, Transfer, TransferMode,
    };
    use coverly_core::profiles::{builtin_profiles, Profile};
    use coverly_core::systems::SystemDb;
    use coverly_core::write::trash::{FakeTrash, TrashBackend};
    use coverly_core::write::{undo_job, undo_job_with};
    use tempfile::TempDir;

    struct NoCloud;

    impl MetaProbe for NoCloud {
        fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
            false
        }
    }

    fn plan(dir: &Path, opts: OrganizeOptions) -> OrganizePlan {
        let (db, profiles, cache): (SystemDb, Vec<Profile>, Cache) = (
            SystemDb::builtin(),
            builtin_profiles(),
            Cache::in_memory().unwrap(),
        );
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
        plan_organize(dir, &opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
    }

    /// `<tmp>/pile`, `<tmp>/card` and `<tmp>/data`.
    fn dirs() -> (TempDir, PathBuf, PathBuf, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let (pile, card, data) = (
            tmp.path().join("pile"),
            tmp.path().join("card"),
            tmp.path().join("data"),
        );
        fs::create_dir_all(&pile).unwrap();
        fs::create_dir_all(card.join("ROMS")).unwrap();
        (tmp, pile, card, data)
    }

    /// Writes `bytes` at `path` (parents created), modified at pinned
    /// time `n`.
    fn put(path: &Path, bytes: &[u8], n: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        pin_mtime(path, n);
    }

    fn opts(layout: &str, card: &Path) -> OrganizeOptions {
        OrganizeOptions {
            layout: layout.into(),
            target: Some(card.to_path_buf()),
            mode: Some(TransferMode::Move),
            offline: true,
            ..OrganizeOptions::default()
        }
    }

    fn apply_with(plan: &OrganizePlan, data: &Path, trash: &dyn TrashBackend) -> OrganizeReport {
        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash,
            tools: Some(&[]),
        };
        apply_organize(plan, &env).unwrap()
    }

    fn tree(dir: &Path) -> BTreeSet<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, &mut out);
        out.into_iter()
            .map(|p| p.strip_prefix(dir).unwrap().to_path_buf())
            .collect()
    }

    fn set(paths: &[&str]) -> BTreeSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    fn item_id(plan: &OrganizePlan, name: &str) -> usize {
        plan.items
            .iter()
            .find(|i| i.sources[0] == Path::new(name))
            .unwrap_or_else(|| panic!("no item {name}"))
            .id
    }

    fn status(report: &OrganizeReport, id: usize) -> &ItemStatus {
        &report
            .items
            .iter()
            .find(|o| o.item == id)
            .unwrap_or_else(|| panic!("no outcome for {id}: {report:?}"))
            .status
    }

    #[test]
    fn pile_extras_stay_on_the_pile_volume() {
        let (_tmp, pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 31);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&pile.join("sub/Copy.gb"), &rom, 2);
        put(&pile.join("New.gb"), &fx::gb_tagged(0x00, 32), 3);
        let plan = plan(&pile, opts("anbernic-stock", &card));
        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));

        let copy = item_id(&plan, "sub/Copy.gb");
        assert_eq!(status(&report, copy), &ItemStatus::Quarantined);
        assert_eq!((report.moved, report.set_aside), (1, 1));
        assert_eq!(tree(&pile), set(&["_Duplicados/sub/Copy.gb"]));
        assert_eq!(tree(&card), set(&["ROMS/GB/Kept.gb", "ROMS/GB/New.gb"]));
        let job = report.job.expect("a job");
        let text = fs::read_to_string(data.join("jobs").join(format!("{job}.jsonl"))).unwrap();
        assert!(
            text.contains(r#""kind":"moved""#) && text.contains("_Duplicados"),
            "{text}"
        );
    }

    #[test]
    fn set_aside_archive_is_never_extracted() {
        let (_tmp, pile, card, data) = dirs();
        let rom = fx::gb(0xC0);
        // MinUI extracts a cartridge 7z; the copy that stays is the loose
        // one (older), so the 7z is set aside whole.
        put(&pile.join("Tetris DX.gbc"), &rom, 1);
        put(
            &pile.join("Tetris DX.7z"),
            &sevenz(&[("Tetris DX.gbc", &rom)], SevenZShape::non_solid_lzma()),
            2,
        );
        let plan = plan(&pile, opts("minui", &card));
        let archive = plan
            .items
            .iter()
            .find(|i| i.sources[0] == Path::new("Tetris DX.7z"))
            .unwrap();
        assert!(archive.is_set_aside(), "{:?}", archive.action);
        assert_eq!(archive.transfer, Transfer::AsIs);

        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        assert_eq!(report.extracted, 0, "{report:?}");
        assert_eq!(status(&report, archive.id), &ItemStatus::Quarantined);
        assert_eq!(tree(&pile), set(&["_Duplicados/Tetris DX.7z"]));
        assert_eq!(tree(&card).len(), 1, "only the loose copy lands");
    }

    #[test]
    fn set_aside_to_the_trash_when_the_setting_says_so() {
        let (tmp, pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 33);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&pile.join("Copy.gb"), &rom, 2);
        put(&pile.join("Copy.sav"), b"save", 3);
        let mut o = opts("anbernic-stock", &card);
        o.dedupe.quarantine = QuarantineChoice::Trash;
        let plan = plan(&pile, o);
        assert!(plan.set_aside_trash);
        let trash = FakeTrash::new(tmp.path().join("trash"));
        let report = apply_with(&plan, &data, &trash);

        let copy = item_id(&plan, "Copy.gb");
        assert_eq!(status(&report, copy), &ItemStatus::Trashed);
        // Its save goes with it.
        assert_eq!(trash.trashed(), 2);
        assert!(tree(&pile).is_empty());

        // Undo brings both back from the Trash.
        let job = report.job.expect("a job");
        undo_job_with(&data, &job, &trash).unwrap();
        assert_eq!(tree(&pile), set(&["Copy.gb", "Copy.sav"]));
        assert_eq!(fs::read(pile.join("Copy.sav")).unwrap(), b"save");
    }

    #[test]
    fn no_trash_on_the_volume_leaves_the_copy() {
        let (_tmp, pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 34);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&pile.join("Copy.gb"), &rom, 2);
        let mut o = opts("anbernic-stock", &card);
        o.dedupe.quarantine = QuarantineChoice::Trash;
        let plan = plan(&pile, o);
        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        let copy = item_id(&plan, "Copy.gb");
        assert!(matches!(status(&report, copy), ItemStatus::Skipped { .. }));
        assert_eq!(tree(&pile), set(&["Copy.gb"]));
    }

    #[test]
    fn undo_of_an_organise_job_with_set_aside_items() {
        let (_tmp, pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 35);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&pile.join("sub/Copy.gb"), &rom, 2);
        put(&pile.join("New.gb"), &fx::gb_tagged(0x00, 36), 3);
        let before = tree(&pile);
        let plan = plan(&pile, opts("anbernic-stock", &card));
        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        let job = report.job.expect("a job");

        let undone = undo_job(&data, &job).unwrap();
        assert_eq!(tree(&pile), before);
        assert_eq!(tree(&card), set(&["ROMS/GB/Kept.gb"]));
        // The quarantine the job made is gone again.
        assert!(!pile.join("_Duplicados").exists(), "{undone:?}");
    }

    #[test]
    fn a_pile_inside_a_system_folder_sets_aside_into_the_library_quarantine() {
        let (_tmp, _pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 41);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&card.join("ROMS/GB/incoming/Copy.gb"), &rom, 2);
        let plan = plan(
            &card.join("ROMS/GB/incoming"),
            opts("anbernic-stock", &card),
        );
        let id = item_id(&plan, "Copy.gb");
        assert!(plan.items[id].is_set_aside(), "{:?}", plan.items[id]);

        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        assert_eq!(status(&report, id), &ItemStatus::Quarantined);
        // Never a quarantine inside a system folder: the device would list it.
        assert_eq!(
            tree(&card),
            set(&["ROMS/GB/Kept.gb", "_Duplicados/GB/incoming/Copy.gb"])
        );
        undo_job(&data, &report.job.unwrap()).unwrap();
        assert_eq!(
            tree(&card),
            set(&["ROMS/GB/Kept.gb", "ROMS/GB/incoming/Copy.gb"])
        );
    }

    #[test]
    fn an_extras_save_travels_with_it_and_a_shared_one_stays_with_the_keeper() {
        let (_tmp, pile, card, data) = dirs();
        let rom = fx::gb_tagged(0x00, 42);
        put(&card.join("ROMS/GB/Kept.gb"), &rom, 1);
        put(&pile.join("sub/Copy.gb"), &rom, 2);
        put(&pile.join("sub/Copy.sav"), b"save of the copy", 3);
        put(&pile.join("sub/Copy.state.auto"), b"state", 4);
        // A loose copy kept and a zipped twin set aside share `Game.sav`:
        // it follows the copy that stays.
        let other = fx::gb_tagged(0x00, 43);
        put(&pile.join("Game.gb"), &other, 5);
        put(
            &pile.join("Game.7z"),
            &sevenz(&[("Game.gb", &other)], SevenZShape::non_solid_lzma()),
            6,
        );
        put(&pile.join("Game.sav"), b"shared save", 7);
        let before = tree(&pile);
        let plan = plan(&pile, opts("anbernic-stock", &card));
        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));

        assert_eq!(
            tree(&pile),
            set(&[
                "_Duplicados/sub/Copy.gb",
                "_Duplicados/sub/Copy.sav",
                "_Duplicados/sub/Copy.state.auto",
                "_Duplicados/Game.7z",
            ]),
            "{report:?}"
        );
        assert_eq!(
            tree(&card),
            set(&["ROMS/GB/Kept.gb", "ROMS/GB/Game.gb", "ROMS/GB/Game.sav"])
        );
        undo_job(&data, &report.job.unwrap()).unwrap();
        assert_eq!(tree(&pile), before);
        assert_eq!(
            fs::read(pile.join("sub/Copy.sav")).unwrap(),
            b"save of the copy"
        );
    }

    fn cue(track: &str) -> Vec<u8> {
        format!("FILE \"{track}\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n")
            .into_bytes()
    }

    #[test]
    fn a_loose_disc_set_is_set_aside_whole() {
        let (_tmp, pile, card, data) = dirs();
        let track = coverly_core::disc::testing::psx_track(true, "cdrom:\\SLUS_012.34;1");
        put(
            &card.join("ROMS/PS/Game (USA).cue"),
            &cue("Game (USA).bin"),
            1,
        );
        put(&card.join("ROMS/PS/Game (USA).bin"), &track, 2);
        put(&pile.join("Game.cue"), &cue("Game.bin"), 3);
        put(&pile.join("Game.bin"), &track, 4);
        let plan = plan(&pile, opts("anbernic-stock", &card));
        let id = item_id(&plan, "Game.cue");
        assert!(plan.items[id].is_set_aside(), "{:?}", plan.items[id]);

        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        assert_eq!(status(&report, id), &ItemStatus::Quarantined);
        assert_eq!(
            tree(&pile),
            set(&["_Duplicados/Game.cue", "_Duplicados/Game.bin"])
        );
        undo_job(&data, &report.job.unwrap()).unwrap();
        assert_eq!(tree(&pile), set(&["Game.cue", "Game.bin"]));
    }

    #[cfg(unix)]
    fn disk_full_on_b(
        stage: coverly_core::write::CopyStage,
        path: &Path,
    ) -> Option<std::io::Error> {
        (stage == coverly_core::write::CopyStage::Rename
            && path.file_name().is_some_and(|n| n == "B copy.gb"))
        .then(|| std::io::Error::from_raw_os_error(28))
    }

    #[cfg(unix)]
    #[test]
    fn a_paused_set_aside_is_finished_by_resume() {
        use coverly_core::organize::resume_organize;
        use coverly_core::write::set_copy_fault;
        let (_tmp, pile, card, data) = dirs();
        let (a, b) = (fx::gb_tagged(0x00, 37), fx::gb_tagged(0x00, 38));
        put(&card.join("ROMS/GB/A.gb"), &a, 1);
        put(&card.join("ROMS/GB/B.gb"), &b, 2);
        put(&pile.join("A copy.gb"), &a, 3);
        put(&pile.join("B copy.gb"), &b, 4);
        let plan = plan(&pile, opts("anbernic-stock", &card));
        set_copy_fault(Some(disk_full_on_b));
        let report = apply_with(&plan, &data, &FakeTrash::unavailable("no-trash"));
        set_copy_fault(None);
        assert!(report.paused.is_some(), "{report:?}");
        let job = report.job.clone().unwrap();

        let env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &FakeTrash::unavailable("no-trash"),
            tools: Some(&[]),
        };
        let resumed = resume_organize(&job, &env).unwrap();
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert_eq!(resumed.set_aside, 2, "{resumed:?}");
        assert_eq!(
            tree(&pile),
            set(&["_Duplicados/A copy.gb", "_Duplicados/B copy.gb"])
        );
        undo_job(&data, &job).unwrap();
        assert_eq!(tree(&pile), set(&["A copy.gb", "B copy.gb"]));
    }
}

#[cfg(unix)]
mod set_aside_companion_resume {
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;
    use std::time::SystemTime;

    use coverly_core::cache::Cache;
    use coverly_core::dedupe::testing::pin_mtime;
    use coverly_core::identify::sniff::fixtures as fx;
    use coverly_core::organize::{
        apply_organize, plan_organize, resume_organize, ApplyEnv, MetaProbe, OrganizeEnv,
        OrganizeOptions, TransferMode,
    };
    use coverly_core::profiles::builtin_profiles;
    use coverly_core::systems::SystemDb;
    use coverly_core::write::trash::FakeTrash;
    use coverly_core::write::{set_copy_fault, undo_job, CopyStage};
    use tempfile::TempDir;

    struct NoCloud;

    impl MetaProbe for NoCloud {
        fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
            false
        }
    }

    fn disk_full_on_the_save(stage: CopyStage, path: &Path) -> Option<std::io::Error> {
        (stage == CopyStage::Rename && path.file_name().is_some_and(|n| n == "Copy.sav"))
            .then(|| std::io::Error::from_raw_os_error(28))
    }

    #[test]
    fn a_companion_left_by_a_pause_follows_on_resume() {
        let tmp = TempDir::new().unwrap();
        let (pile, card, data) = (
            tmp.path().join("pile"),
            tmp.path().join("card"),
            tmp.path().join("data"),
        );
        let rom = fx::gb_tagged(0x00, 44);
        for (path, bytes, n) in [
            (card.join("ROMS/GB/Kept.gb"), rom.clone(), 1),
            (pile.join("Copy.gb"), rom.clone(), 2),
            (pile.join("Copy.sav"), b"save".to_vec(), 3),
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            pin_mtime(&path, n);
        }
        let (db, profiles, cache) = (
            SystemDb::builtin(),
            builtin_profiles(),
            Cache::in_memory().unwrap(),
        );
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
        let opts = OrganizeOptions {
            layout: "anbernic-stock".into(),
            target: Some(card.clone()),
            mode: Some(TransferMode::Move),
            offline: true,
            ..OrganizeOptions::default()
        };
        let plan = plan_organize(&pile, &opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap();
        let trash = FakeTrash::unavailable("no-trash");
        let apply_env = ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &data,
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &trash,
            tools: Some(&[]),
        };
        set_copy_fault(Some(disk_full_on_the_save));
        let report = apply_organize(&plan, &apply_env).unwrap();
        set_copy_fault(None);
        assert!(report.paused.is_some(), "{report:?}");
        assert!(pile.join("Copy.sav").exists());
        let job = report.job.clone().unwrap();

        let resumed = resume_organize(&job, &apply_env).unwrap();
        assert!(resumed.paused.is_none(), "{resumed:?}");
        assert!(pile.join("_Duplicados/Copy.gb").exists());
        assert!(pile.join("_Duplicados/Copy.sav").exists());
        // Resuming a finished job does nothing more.
        let again = resume_organize(&job, &apply_env).unwrap();
        assert_eq!(again.set_aside, 1, "{again:?}");
        assert!(pile.join("_Duplicados/Copy.sav").exists());

        undo_job(&data, &job).unwrap();
        assert!(pile.join("Copy.gb").exists() && pile.join("Copy.sav").exists());
        assert!(!pile.join("_Duplicados").exists());
    }
}
