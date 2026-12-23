//! A duplicates job that is interrupted, or whose files are used while it
//! runs: nothing is deleted on the strength of a copy that is not of it
//! any more, and undo and resume tell what is the job's from what is not.

mod dedupe_fx;

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Error, ErrorKind};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use coverly_core::consoles::testing::param_sfo;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::dedupe::*;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{
    list_jobs, set_copy_fault, set_disk_hook, undo_job_with, CopyStage, DiskHook, UndoReport,
    WriteError,
};
use dedupe_fx::{fx_new, is_sidecar, Fx};

type Hook = Box<dyn FnMut(CopyStage, &Path) -> Option<Error>>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

fn hooked(stage: CopyStage, path: &Path) -> Option<Error> {
    HOOK.with(|h| h.borrow_mut().as_mut().and_then(|f| f(stage, path)))
}

/// Runs `job` with `hook` asked before each step of a move.
fn during<T>(
    hook: impl FnMut(CopyStage, &Path) -> Option<Error> + 'static,
    job: impl FnOnce() -> T,
) -> T {
    HOOK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    set_copy_fault(Some(hooked));
    let out = job();
    set_copy_fault(None);
    HOOK.with(|h| *h.borrow_mut() = None);
    out
}

fn elsewhere(stage: CopyStage) -> Option<Error> {
    (stage == CopyStage::Rename).then(|| Error::from(ErrorKind::CrossesDevices))
}

fn bin(f: &Fx) -> FakeTrash {
    FakeTrash::new(f.base.join("trash"))
}

fn resume(f: &Fx, job: &str) -> DedupeReport {
    f.env(&bin(f), |e| resume_dedupe(job, e).unwrap())
}

fn undo(f: &Fx, job: &str) -> Result<UndoReport, WriteError> {
    undo_job_with(&f.base.join("data"), job, &bin(f))
}

/// The copies that leave, in plan order.
fn extras(plan: &DedupePlan) -> Vec<PathBuf> {
    let act = plan.groups.iter().filter(|g| g.action == GroupAction::Act);
    act.flat_map(|g| g.members.iter().filter(|m| m.id != g.keeper))
        .map(|m| m.unit.primary.clone())
        .collect()
}

fn aside(f: &Fx, from: &Path) -> PathBuf {
    let rel = from.strip_prefix(f.root()).unwrap();
    f.root().join("_Duplicados").join(rel)
}

/// Writes `bytes` at `path` with the time the file there has.
fn write_at_its_time(path: &Path, bytes: &[u8]) {
    let time = fs::metadata(path).unwrap().modified().unwrap();
    fs::write(path, bytes).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// Two copies of a PS3 game kept as a folder, each with a save in it.
fn folders(f: &Fx) -> (DedupePlan, PathBuf) {
    let sfo = param_sfo(&[
        ("CATEGORY", "DG"),
        ("TITLE_ID", "BLUS30001"),
        ("TITLE", "Game"),
        ("APP_VER", "01.00"),
    ]);
    for name in ["Game.ps3", "Game (2).ps3"] {
        let files: [(&str, &[u8]); 3] = [
            ("PS3_GAME/PARAM.SFO", &sfo),
            ("PS3_GAME/USRDIR/A.SAV", b"level 1"),
            ("PS3_GAME/USRDIR/EBOOT.BIN", &[7; 4096]),
        ];
        for (n, (rel, bytes)) in files.into_iter().enumerate() {
            let p = f.put("A", &format!("PS3/{name}/{rel}"), bytes);
            pin_mtime(&p, n as u64);
        }
    }
    let plan = f.plan_with(false);
    let gone = extras(&plan);
    assert_eq!(gone.len(), 1, "{:#?}", plan.groups);
    (plan, gone[0].clone())
}

fn two(f: &Fx) -> (DedupePlan, PathBuf) {
    f.put("A", "GBA/Wario.gba", &fx::gba());
    f.put("A", "GBA/Wario (copy).gba", &fx::gba());
    let plan = f.plan_with(false);
    let gone = extras(&plan);
    let gone = gone.iter().find(|p| p.starts_with(f.at("A", "GBA")));
    let gone = gone.expect("a copy leaves").clone();
    (plan, gone)
}

/// Every place a file with `bytes` is at below the library.
fn holds(f: &Fx, bytes: &[u8]) -> Vec<PathBuf> {
    let (mut out, mut todo) = (Vec::new(), vec![f.root()]);
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
            } else if fs::read(e.path()).unwrap() == bytes {
                out.push(e.path());
            }
        }
    }
    out
}

/// The quarantine is on another disk, and the game is played while its
/// folder is copied there: the save written meanwhile is not deleted.
#[test]
fn a_save_written_while_its_game_is_copied_is_not_lost() {
    let f = fx_new();
    let (plan, gone) = folders(&f);
    let save = gone.join("PS3_GAME/USRDIR/A.SAV");
    let played = save.clone();
    let mut once = false;
    let hook = move |stage, path: &Path| {
        // Its copy is made and another file is on the way.
        if stage == CopyStage::Verify && path.ends_with("EBOOT.BIN") && !once {
            once = true;
            fs::write(&played, b"level 9").unwrap();
        }
        elsewhere(stage)
    };
    during(hook, || f.apply(&plan));
    assert_eq!(holds(&f, b"level 9").len(), 1);
}

/// The same for a game of one file, written over (a patch) just before the
/// original is deleted.
#[test]
fn a_game_written_over_while_it_is_copied_is_not_lost() {
    let f = fx_new();
    let (plan, gone) = two(&f);
    let patched = gone.clone();
    let hook = move |stage, path: &Path| {
        if stage == CopyStage::Delete && path == patched {
            fs::write(&patched, b"patched").unwrap();
        }
        elsewhere(stage)
    };
    during(hook, || f.apply(&plan));
    assert_eq!(fs::read(&gone).unwrap(), b"patched");
}

/// The disk filled up halfway, the game was played and its save has the
/// time and size it had (a sync tool keeps them): resuming does not take
/// the old copy for it.
#[test]
fn a_save_written_while_the_job_waits_is_not_lost() {
    let f = fx_new();
    let (plan, gone) = folders(&f);
    let save = gone.join("PS3_GAME/USRDIR/A.SAV");
    let full = |stage, path: &Path| match stage {
        CopyStage::Verify if path.ends_with("EBOOT.BIN") => {
            Some(Error::from(ErrorKind::StorageFull))
        }
        stage => elsewhere(stage),
    };
    let report = during(full, || f.apply(&plan));
    assert_eq!(report.paused, Some(ItemErrorKind::DiskFull), "{report:#?}");
    write_at_its_time(&save, b"level 9");
    let job = report.job.unwrap();
    during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
    assert_eq!(holds(&f, b"level 9").len(), 1);
    undo(&f, &job).unwrap();
    assert_eq!(fs::read(&save).unwrap(), b"level 9");
    assert!(gone.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
}

/// The original could not be deleted after its copy, and the user deletes
/// it: the copy is then the only one, and undo brings it back.
#[test]
fn undo_keeps_the_only_copy_left() {
    let f = fx_new();
    let (plan, gone) = two(&f);
    let stuck = |stage, _: &Path| match stage {
        CopyStage::Delete => Some(Error::from(ErrorKind::PermissionDenied)),
        stage => elsewhere(stage),
    };
    let report = during(stuck, || f.apply(&plan));
    assert!(gone.is_file() && aside(&f, &gone).is_file(), "{report:#?}");
    fs::remove_file(&gone).unwrap();
    let report = undo(&f, &report.job.unwrap()).unwrap();
    assert_eq!(holds(&f, &fx::gba()).len(), 2, "{report:#?}");
    assert!(gone.is_file(), "{report:#?}");
}

/// Another file of the same size and date took the place of the copy: undo
/// does not delete it.
#[test]
fn undo_does_not_delete_a_file_that_is_not_the_copy() {
    let f = fx_new();
    let (plan, gone) = two(&f);
    let stuck = |stage, _: &Path| match stage {
        CopyStage::Delete => Some(Error::from(ErrorKind::PermissionDenied)),
        stage => elsewhere(stage),
    };
    let report = during(stuck, || f.apply(&plan));
    let there = aside(&f, &gone);
    let mut other = fx::gba();
    *other.last_mut().unwrap() ^= 0xFF;
    write_at_its_time(&there, &other);
    let report = undo(&f, &report.job.unwrap()).unwrap();
    assert_eq!(fs::read(&there).unwrap(), other, "{report:#?}");
    assert_eq!(report.skipped_modified, [there]);
}

/// A rename that failed is in the journal, written before it. What the user
/// puts at that place later is not the job's.
#[test]
fn undo_leaves_what_a_failed_rename_did_not_move() {
    let f = fx_new();
    f.put("A", "GB/Tetris.gb", &[5; 4096]);
    f.put("A", "GB/Tetris (copy).gb", &[5; 4096]);
    let (plan, gone) = two(&f);
    let stuck = gone.clone();
    let report = during(
        move |stage, path: &Path| {
            (stage == CopyStage::Rename && path == stuck)
                .then(|| Error::from(ErrorKind::InvalidInput))
        },
        || f.apply(&plan),
    );
    assert!(gone.is_file(), "{report:#?}");
    let there = aside(&f, &gone);
    fs::create_dir_all(there.parent().unwrap()).unwrap();
    fs::rename(&gone, &there).unwrap();
    let report = undo(&f, &report.job.unwrap()).unwrap();
    assert!(there.is_file() && !gone.exists(), "{report:#?}");
}

/// The app was closed between the copy of the second file of a set and the
/// deletion of its original: resuming finishes it.
#[test]
fn resume_finishes_a_set_whose_copy_was_made() {
    let f = fx_new();
    for name in ["Final", "Final (copy)"] {
        let cue =
            format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
        f.put("A", &format!("PS1/{name}.bin"), &[7; 4704]);
        f.put("A", &format!("PS1/{name}.cue"), cue.as_bytes());
    }
    let plan = f.plan_with(false);
    let group = &plan.groups[0];
    assert_eq!(group.action, GroupAction::Act, "{group:#?}");
    let set = &group.members[1 - group.keeper].unit.files;
    let last = set.last().unwrap().clone();
    let bytes = fs::read(&last).unwrap();
    let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
    let job = report.job.unwrap();
    // The journal as it was then: without its last lines.
    let journal = f.base.join("data/jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&journal).unwrap();
    let name = last.file_name().unwrap().to_str().unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let end = lines
        .iter()
        .rposition(|l| l.contains("moved") && l.contains(name))
        .unwrap();
    fs::write(&journal, lines[..=end].join("\n") + "\n").unwrap();
    fs::copy(aside(&f, &last), &last).unwrap();
    let time = fs::metadata(aside(&f, &last)).unwrap().modified().unwrap();
    let file = fs::File::options().write(true).open(&last).unwrap();
    file.set_modified(time).unwrap();
    drop(file);

    let report = during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
    assert!(!last.exists(), "{report:#?}");
    assert_eq!(fs::read(aside(&f, &last)).unwrap(), bytes);
    undo(&f, &job).unwrap();
    assert!(set.iter().all(|p| p.is_file()));
}

/// The disk is pulled while the job works, and the empty folder it was
/// mounted at stays: the rest waits, nothing counts as gone.
#[test]
fn a_disk_pulled_halfway_pauses_the_job() {
    let f = fx_new();
    f.put("A", "GB/Tetris.gb", &[5; 4096]);
    f.put("A", "GB/Tetris (copy).gb", &[5; 4096]);
    let (plan, _) = two(&f);
    assert_eq!(extras(&plan).len(), 2);
    let (root, away) = (f.root(), f.base.join("away"));
    let (at, to) = (root.clone(), away.clone());
    let mut once = false;
    let pulled = move |stage, _: &Path| {
        if stage == CopyStage::Rename && !once {
            once = true;
            fs::rename(&at, &to).unwrap();
            fs::create_dir(&at).unwrap();
        }
        None
    };
    let report = during(pulled, || f.apply(&plan));
    assert_eq!(
        report.paused,
        Some(ItemErrorKind::VolumeGone),
        "{report:#?}"
    );
    assert_eq!(report.resumable.len(), 2);
    fs::remove_dir_all(&root).unwrap();
    fs::rename(&away, &root).unwrap();
    let report = resume(&f, &report.job.unwrap());
    assert_eq!(report.paused, None);
    assert!(extras(&plan).iter().all(|p| !p.exists()), "{report:#?}");
}

/// The disk of the library is pulled between the copy of a file and the
/// deletion of its original: the job waits for it like at any other moment,
/// and then deletes it.
#[test]
fn a_disk_pulled_at_the_last_deletion_pauses_the_job() {
    for folder in [false, true] {
        let f = fx_new();
        let (_, gone) = if folder { folders(&f) } else { two(&f) };
        let quarantine = f.base.join("quarantine");
        fs::create_dir(&quarantine).unwrap();
        let plan = f.plan_to(Some(QuarantineChoice::Folder {
            path: quarantine.clone(),
        }));
        let (root, away) = (f.root(), f.base.join("away"));
        let (at, to) = (root.clone(), away.clone());
        let pulled = move |stage, _: &Path| {
            if stage == CopyStage::Delete && fs::rename(&at, &to).is_ok() {
                return Some(Error::from(ErrorKind::NotFound));
            }
            elsewhere(stage)
        };
        let report = during(pulled, || f.apply(&plan));
        let gone_kind = Some(ItemErrorKind::VolumeGone);
        assert_eq!(report.paused, gone_kind, "folder {folder}: {report:#?}");
        assert_eq!(report.resumable.len(), 1, "folder {folder}: {report:#?}");
        fs::rename(&away, &root).unwrap();
        assert!(gone.exists());

        let job = report.job.unwrap();
        let report = during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
        assert_eq!(report.paused, None);
        assert!(!gone.exists(), "folder {folder}: {report:#?}");
        let set_aside = files_below(&quarantine);
        assert_eq!(
            set_aside.len(),
            if folder { 3 } else { 1 },
            "{set_aside:#?}"
        );
        undo(&f, &job).unwrap();
        assert!(gone.exists() && files_below(&quarantine).is_empty());
    }
}

/// Two discs of a game, each a CUE and its track, whole in two places; the
/// job works to a quarantine on another disk and the one of the library is
/// pulled at the `nth` deletion. Returns the paused job and what was to leave.
fn discs_pulled_at(f: &Fx, nth: usize) -> (String, Vec<PathBuf>, PathBuf) {
    for (place, n) in [("A", 1), ("A", 2), ("B", 1), ("B", 2)] {
        let name = format!("Final (Disc {n})");
        let cue =
            format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
        f.put(place, &format!("PS1/{name}.bin"), &[n; 4704]);
        f.put(place, &format!("PS1/{name}.cue"), cue.as_bytes());
    }
    let quarantine = f.base.join("quarantine");
    fs::create_dir(&quarantine).unwrap();
    let plan = f.plan_to(Some(QuarantineChoice::Folder {
        path: quarantine.clone(),
    }));
    let leaves: Vec<PathBuf> = (plan.groups.iter())
        .flat_map(|g| g.members.iter().filter(|m| m.id != g.keeper))
        .flat_map(|m| m.unit.files.clone())
        .collect();
    assert_eq!(leaves.len(), 4, "{:#?}", plan.groups);
    let (at, to) = (f.root(), f.base.join("away"));
    let mut seen = 0;
    let pulled = move |stage, _: &Path| {
        if stage == CopyStage::Delete {
            seen += 1;
            if seen == nth {
                fs::rename(&at, &to).unwrap();
                return Some(Error::from(ErrorKind::NotFound));
            }
        }
        elsewhere(stage)
    };
    let report = during(pulled, || f.apply(&plan));
    let gone = Some(ItemErrorKind::VolumeGone);
    assert_eq!(report.paused, gone, "deletion {nth}: {report:#?}");
    fs::rename(f.base.join("away"), f.root()).unwrap();
    (report.job.unwrap(), leaves, quarantine)
}

/// The disk is pulled at each deletion of a set, that of the CUE too: the
/// resume finishes it, with no second copy, and the undo brings it all back.
#[test]
fn a_disk_pulled_at_any_deletion_of_a_set_is_finished_by_resume() {
    for nth in 1..=4 {
        let f = fx_new();
        let (job, leaves, quarantine) = discs_pulled_at(&f, nth);
        let report = during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
        assert_eq!(report.paused, None);
        let left: Vec<_> = leaves.iter().filter(|p| p.exists()).collect();
        assert!(left.is_empty(), "deletion {nth}: {left:?} {report:#?}");
        assert_eq!(files_below(&quarantine).len(), 4, "deletion {nth}");
        undo(&f, &job).unwrap();
        assert!(leaves.iter().all(|p| p.is_file()), "deletion {nth}");
        assert!(files_below(&quarantine).is_empty(), "deletion {nth}");
    }
}

/// The copy that was made is damaged when the disk is back: it is no copy,
/// and the original of it stays, whichever file it is.
#[test]
fn a_set_whose_copy_is_damaged_keeps_its_original() {
    for nth in 1..=4 {
        let f = fx_new();
        let (job, leaves, quarantine) = discs_pulled_at(&f, nth);
        let original = leaves.iter().find(|p| p.exists()).unwrap();
        let bytes = fs::read(original).unwrap();
        let name = original.file_name().unwrap();
        let copy = (files_below(&quarantine).into_iter())
            .find(|p| p.file_name() == Some(name))
            .unwrap();
        let mut other = bytes.clone();
        *other.last_mut().unwrap() ^= 1;
        write_at_its_time(&copy, &other);
        let report = during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
        assert_eq!(fs::read(original).unwrap(), bytes, "{nth}: {report:#?}");
        assert_eq!(fs::read(&copy).unwrap(), other, "{nth}: {report:#?}");
    }
}

/// The files below `dir`, the list of copies the job writes left out.
fn files_below(dir: &Path) -> Vec<PathBuf> {
    let (mut out, mut todo) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
            } else if e.path().extension().is_none_or(|x| x != "txt") {
                out.push(e.path());
            }
        }
    }
    out
}

/// A pulled drive answers to its letter for a moment, and only the errors
/// say that it left: the job waits for it too.
#[cfg(windows)]
#[test]
fn a_disk_that_says_it_left_pauses_the_job() {
    for code in [21, 433, 1006, 1167] {
        let f = fx_new();
        let (plan, gone) = two(&f);
        let mut once = false;
        let pulled = move |stage, _: &Path| {
            let now = stage == CopyStage::Rename && !std::mem::replace(&mut once, true);
            now.then(|| Error::from_raw_os_error(code))
        };
        let report = during(pulled, || f.apply(&plan));
        assert_eq!(report.paused, Some(ItemErrorKind::VolumeGone), "{code}");
        assert!(gone.is_file());
        let report = resume(&f, &report.job.unwrap());
        assert_eq!(report.paused, None);
        assert!(!gone.exists(), "{report:#?}");
    }
}

/// The same while a job is undone: it is not marked undone, and goes on
/// when the disk is back.
#[test]
fn a_disk_pulled_halfway_does_not_end_the_undo() {
    let f = fx_new();
    f.put("A", "GB/Tetris.gb", &[5; 4096]);
    f.put("A", "GB/Tetris (copy).gb", &[5; 4096]);
    let (plan, _) = two(&f);
    let job = f.apply(&plan).job.unwrap();
    let (root, away) = (f.root(), f.base.join("away"));
    let (at, to) = (root.clone(), away.clone());
    let mut times = 0;
    let pulled = move |stage, _: &Path| {
        times += usize::from(stage == CopyStage::Rename);
        if times == 1 {
            // After this file, which is on its way.
            times += 1;
        } else if stage == CopyStage::Rename && at.join("GB").exists() {
            fs::rename(&at, &to).unwrap();
            fs::create_dir(&at).unwrap();
        }
        None
    };
    let first = during(pulled, || undo(&f, &job));
    assert!(first.is_err(), "{first:#?}");
    let data = f.base.join("data");
    assert!(!list_jobs(&data).unwrap()[0].undone);
    fs::remove_dir_all(&root).unwrap();
    fs::rename(&away, &root).unwrap();
    undo(&f, &job).unwrap();
    assert!(extras(&plan).iter().all(|p| p.is_file()));
}

/// The system folder is a link to another one of the library: the game goes
/// back through it.
#[cfg(unix)]
#[test]
fn undo_goes_back_through_a_linked_folder() {
    let mut f = fx_new();
    f.follow = true;
    f.put("A", "GB/x.gb", &[5; 4096]);
    fs::create_dir_all(f.at("A", "disk/GBA")).unwrap();
    std::os::unix::fs::symlink(f.at("A", "disk/GBA"), f.at("A", "GBA")).unwrap();
    let (plan, gone) = two(&f);
    let report = f.apply(&plan);
    assert!(!gone.exists(), "{report:#?}");
    let report = undo(&f, &report.job.unwrap()).unwrap();
    assert!(gone.is_file(), "{report:#?}");
}

/// The quarantine is on another disk and the game there is played while the
/// job is undone: the save written once its copy is back goes back too.
#[test]
fn a_save_written_while_the_undo_puts_it_back_is_not_lost() {
    let f = fx_new();
    let (plan, gone) = folders(&f);
    let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
    let played = aside(&f, &gone).join("PS3_GAME/USRDIR/A.SAV");
    let mut once = false;
    let hook = move |stage, path: &Path| {
        if stage == CopyStage::Delete && path == played && !once {
            once = true;
            fs::write(&played, b"level 9").unwrap();
        }
        elsewhere(stage)
    };
    let report = during(hook, || undo(&f, &report.job.unwrap())).unwrap();
    let save = gone.join("PS3_GAME/USRDIR/A.SAV");
    assert_eq!(holds(&f, b"level 9"), [save], "{report:#?}");
}

/// The original was still there when the job stopped: undo takes the copy
/// away, but not with what was written in it meanwhile.
#[test]
fn a_file_written_as_its_spare_copy_goes_stays() {
    let f = fx_new();
    let (plan, gone) = two(&f);
    let stuck = |stage, _: &Path| match stage {
        CopyStage::Delete => Some(Error::from(ErrorKind::PermissionDenied)),
        stage => elsewhere(stage),
    };
    let report = during(stuck, || f.apply(&plan));
    let there = aside(&f, &gone);
    let copy = there.clone();
    let hook = move |stage, path: &Path| {
        if stage == CopyStage::Delete && path == copy {
            fs::write(&copy, b"patched").unwrap();
        }
        None
    };
    let report = during(hook, || undo(&f, &report.job.unwrap())).unwrap();
    assert_eq!(fs::read(&there).unwrap(), b"patched", "{report:#?}");
    assert_eq!(fs::read(&gone).unwrap(), fx::gba());
}

/// FAT keeps times by two seconds: a card over 4 MB written right after it
/// was copied has the size and the time it had.
#[test]
fn a_big_card_written_within_the_same_tick_is_not_lost() {
    // A slow disk may take longer to get there.
    assert!((0..10).any(|_| big_card_written_within_the_same_tick(0)));
}

/// The clock of the device that wrote it is ahead.
#[test]
fn a_big_card_of_the_future_written_within_the_same_tick_is_not_lost() {
    assert!(big_card_written_within_the_same_tick(13 * 3600));
}

/// Whether it was written within the four seconds in which the time of a file
/// is not trusted: twice a tick, after which a write gets another one.
fn big_card_written_within_the_same_tick(ahead: u64) -> bool {
    let f = fx_new();
    folders(&f);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let tick = UNIX_EPOCH + Duration::from_secs(now.as_secs() / 2 * 2 + ahead);
    for name in ["Game.ps3", "Game (2).ps3"] {
        let card = f.put(
            "A",
            &format!("PS3/{name}/PS3_GAME/USRDIR/CARD.VM2"),
            &vec![1; 5 << 20],
        );
        let file = fs::File::options().write(true).open(card).unwrap();
        file.set_modified(tick).unwrap();
    }
    let plan = f.plan_with(false);
    let gone = extras(&plan)[0].clone();
    let card = gone.join("PS3_GAME/USRDIR/CARD.VM2");
    let played = card.clone();
    let written = Rc::new(Cell::new(false));
    let done = written.clone();
    let hook = move |stage, path: &Path| {
        let in_time = SystemTime::now() < tick + Duration::from_secs(4);
        if stage == CopyStage::Delete && path == played && in_time {
            done.set(true);
            write_at_its_time(&played, &vec![2; 5 << 20]);
        }
        elsewhere(stage)
    };
    during(hook, || f.apply(&plan));
    if written.get() {
        assert_eq!(holds(&f, &vec![2; 5 << 20]), [card]);
    }
    written.get()
}

/// Runs `job` until it is killed.
fn killed<T>(job: impl FnOnce() -> T) {
    let died = catch_unwind(AssertUnwindSafe(job));
    set_copy_fault(None);
    assert!(died.is_err(), "it was not killed");
}

/// Killed in the middle of a file of a folder: the piece of its copy is in
/// the game's folder, and resuming takes it away.
#[test]
fn a_resume_leaves_no_piece_of_a_copy_in_the_folder() {
    let f = fx_new();
    let (plan, gone) = folders(&f);
    let kill = |stage, path: &Path| {
        let there = path.ends_with("EBOOT.BIN") && stage == CopyStage::Verify;
        assert!(!there, "killed");
        elsewhere(stage)
    };
    killed(|| during(kill, || f.apply(&plan)));
    let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
    let there = aside(&f, &gone);
    let piece = there.join(format!("PS3_GAME/USRDIR/.coverly-{job}-7.tmp"));
    fs::write(&piece, b"half a file").unwrap();
    let report = during(|stage, _: &Path| elsewhere(stage), || resume(&f, &job));
    assert!(!gone.exists(), "{report:#?}");
    assert!(there.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
    // It went on in the folder it had begun.
    assert_eq!(holds(&f, b"level 1").len(), 2, "{report:#?}");
    assert!(!piece.exists(), "{report:#?}");
    undo(&f, &job).unwrap();
    assert!(gone.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
}

/// What is being copied is written where its copy goes: that file is not
/// the job's, and is not taken for a bad copy.
#[test]
fn a_file_written_where_a_copy_goes_stays() {
    let f = fx_new();
    let (plan, _) = folders(&f);
    let mut once = false;
    let hook = move |stage, path: &Path| {
        if stage == CopyStage::Verify && path.ends_with("A.SAV") && !once {
            once = true;
            fs::write(path, b"level 9").unwrap();
        }
        elsewhere(stage)
    };
    during(hook, || f.apply(&plan));
    assert_eq!(holds(&f, b"level 9").len(), 1);
    assert_eq!(holds(&f, b"level 1").len(), 2);
}

/// A folder stopped halfway with every original in its place goes on, or
/// back, on its own disk, whether the disk has an identity or not.
#[test]
fn a_folder_stopped_halfway_goes_on_and_back() {
    fn disk(_: &Path) -> Option<String> {
        Some("uuid:1".into())
    }
    fn card(_: &Path) -> Option<String> {
        Some("path:/card".into())
    }
    for id in [disk as DiskHook, card] {
        for go_on in [true, false] {
            let f = fx_new();
            let (plan, gone) = folders(&f);
            set_disk_hook(Some(id));
            let kill = |stage, path: &Path| {
                let there = path.ends_with("EBOOT.BIN") && stage == CopyStage::Verify;
                assert!(!there, "killed");
                elsewhere(stage)
            };
            killed(|| during(kill, || f.apply(&plan)));
            let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
            during(
                |stage, _: &Path| elsewhere(stage),
                || {
                    if go_on {
                        resume(&f, &job);
                        assert!(!gone.exists());
                    }
                    undo(&f, &job).unwrap();
                },
            );
            set_disk_hook(None);
            assert_eq!(holds(&f, b"level 1").len(), 2);
            assert_eq!(holds(&f, &[7; 4096]).len(), 2);
            assert!(gone.join("PS3_GAME/PARAM.SFO").is_file());
            assert!(!aside(&f, &gone).exists());
        }
    }
}

/// Killed with a file set aside and not deleted yet, and the game saved in
/// that moment: the last save is under its own name, whether the job goes
/// on or is undone, and nothing hidden is left.
#[test]
fn a_stop_right_before_a_file_is_deleted_loses_nothing() {
    let cases = (0..16).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0, n & 8 != 0));
    for (folder, go_on, written, in_the_undo) in cases {
        if go_on && in_the_undo {
            continue;
        }
        let case = format!(
            "folder {folder}, resumed {go_on}, written {written}, stopped undo {in_the_undo}"
        );
        let f = fx_new();
        let (plan, gone) = if folder { folders(&f) } else { two(&f) };
        let (file, old) = if folder {
            (gone.join("PS3_GAME/USRDIR/A.SAV"), b"level 1".to_vec())
        } else {
            (gone.clone(), fx::gba())
        };
        let kill = move |stage, path: &Path| {
            let name = path.file_name().unwrap().to_string_lossy();
            if stage == CopyStage::Aside && (!folder || name.ends_with("A.SAV")) {
                if written {
                    fs::write(path, b"level 9").unwrap();
                }
                panic!("killed");
            }
            elsewhere(stage)
        };
        if in_the_undo {
            let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
            killed(|| during(kill, || undo(&f, &report.job.unwrap())));
        } else {
            killed(|| during(kill, || f.apply(&plan)));
        }
        let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
        let hidden = |bytes: &[u8]| {
            let mut all = holds(&f, bytes).into_iter();
            all.any(|p| p.file_name().unwrap().to_string_lossy().starts_with('.'))
        };
        during(
            |stage, _: &Path| elsewhere(stage),
            || {
                if go_on {
                    resume(&f, &job);
                    assert_eq!(holds(&f, b"level 9").len(), usize::from(written), "{case}");
                    assert!(!hidden(b"level 9") && !hidden(&old), "{case}");
                    assert_eq!(fs::read(aside(&f, &file)).unwrap(), old, "{case}");
                }
                undo(&f, &job).unwrap();
            },
        );
        assert_eq!(holds(&f, b"level 9").len(), usize::from(written), "{case}");
        assert!(!hidden(b"level 9") && !hidden(&old), "{case}");
        if !written {
            assert_eq!(fs::read(&file).unwrap(), old, "{case}");
            assert_eq!(holds(&f, &old).len(), 2, "{case}");
        }
        if folder {
            assert_eq!(holds(&f, &[7; 4096]).len(), 2, "{case}");
        }
    }
}

/// Killed right before the original is deleted, with a save in it that is
/// nowhere else, and a new file takes its name meanwhile: the original gets a
/// name that can be seen, and the undo, or the resume, says which.
#[test]
fn an_original_whose_name_was_taken_is_not_left_hidden() {
    for go_on in [false, true] {
        let f = fx_new();
        let (plan, gone) = two(&f);
        let numbered = |n: u8| {
            let stem = gone.file_stem().unwrap().to_string_lossy();
            gone.with_file_name(format!("{stem} ({n}).gba"))
        };
        fs::write(numbered(1), b"another game").unwrap();
        let kill = |stage, path: &Path| {
            if stage == CopyStage::Aside {
                fs::write(path, b"level 9").unwrap();
                panic!("killed");
            }
            elsewhere(stage)
        };
        killed(|| during(kill, || f.apply(&plan)));
        assert!(!gone.exists());
        fs::write(&gone, b"new").unwrap();
        let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
        let across = |stage, _: &Path| elsewhere(stage);
        if go_on {
            let report = during(across, || resume(&f, &job));
            let note = DedupeApplyNote::OriginalRenamed { to: numbered(2) };
            assert!(report.notes.contains(&note), "{report:#?}");
        } else {
            let report = during(across, || undo(&f, &job)).unwrap();
            assert!(
                report.skipped_occupied.contains(&numbered(2)),
                "{report:#?}"
            );
        }
        assert_eq!(holds(&f, b"level 9"), [numbered(2)]);
        assert_eq!(fs::read(&gone).unwrap(), b"new");
        assert_eq!(fs::read(numbered(1)).unwrap(), b"another game");
    }
}

/// An undo killed while it copied a game back leaves the piece it wrote:
/// the next one takes it away, and nothing that only looks like it.
#[test]
fn an_undo_takes_away_the_piece_a_killed_one_left() {
    let f = fx_new();
    f.put("A", "GBA/Aria (USA).gba", &fx::gba_tagged(1));
    let game = f.put("B", "GBA/Aria.gba", &fx::gba_tagged(1));
    let plan = f.plan_with(false);
    let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
    let job = report.job.unwrap();
    let dir = game.parent().unwrap();
    let piece = dir.join(format!(".coverly-undo-{job}-3.tmp"));
    let not_ours = [
        format!(".coverly-undo-{job}-x.tmp"),
        format!(".coverly-undo-{job}-3.tmp.gba"),
        ".coverly-undo-20200101T000000Z-0001-0000-3.tmp".to_string(),
    ];
    fs::write(&piece, b"half a game").unwrap();
    for name in &not_ours {
        fs::write(dir.join(name), b"half a game").unwrap();
    }
    undo(&f, &job).unwrap();
    assert!(game.is_file());
    assert!(!piece.exists(), "the piece is still there");
    assert!(not_ours.iter().all(|name| dir.join(name).is_file()));
}

/// Every file of the library but the lists of the jobs, with its bytes.
fn games(f: &Fx) -> Vec<(PathBuf, Vec<u8>)> {
    let (mut out, mut todo) = (Vec::new(), vec![f.root()]);
    while let Some(dir) = todo.pop() {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
            } else if !is_sidecar(&e.path()) && e.path().extension().is_none_or(|x| x != "txt") {
                out.push((e.path(), fs::read(e.path()).unwrap()));
            }
        }
    }
    out.sort();
    out
}

/// As a program has it: to read and to write.
fn open(path: &Path) -> fs::File {
    let mut how = fs::File::options();
    how.read(true).write(true).open(path).unwrap()
}

/// A program has a file of a folder game open when it goes to another disk,
/// or opens it while the originals are being deleted.
#[test]
fn a_folder_with_a_file_open_stays_where_it_is() {
    for name in ["USRDIR/A.SAV", "USRDIR/EBOOT.BIN", "PARAM.SFO"] {
        for stage in [None, Some(CopyStage::Delete), Some(CopyStage::Aside)] {
            let f = fx_new();
            let (plan, gone) = folders(&f);
            let before = games(&f);
            let played = gone.join("PS3_GAME").join(name);
            let mut held = stage.is_none().then(|| open(&played));
            let end = name.rsplit('/').next().unwrap();
            // It is closed with the hook, after the job.
            let hook = move |at, path: &Path| {
                if Some(at) == stage && held.is_none() && path.to_string_lossy().ends_with(end) {
                    held = Some(open(path));
                }
                elsewhere(at)
            };
            let report = during(hook, || f.apply(&plan));
            assert_eq!(games(&f), before, "{name} {stage:?} {report:#?}");
            assert!(format!("{report:?}").contains("InUse"), "{report:#?}");
        }
    }
}

#[test]
fn a_game_that_is_open_stays_where_it_is() {
    let f = fx_new();
    let (plan, gone) = two(&f);
    let before = games(&f);
    let held = open(&gone);
    let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
    assert_eq!(games(&f), before, "{report:#?}");
    assert!(format!("{report:?}").contains("InUse"), "{report:#?}");
    // On the same disk it only gets another name.
    let report = f.apply(&f.plan_with(false));
    assert!(!gone.exists(), "{report:#?}");
    drop(held);
}

/// The rest of a game is copied on resume, but its original can't be
/// deleted: it did not leave.
#[test]
fn a_resume_says_that_an_original_could_not_be_deleted() {
    let f = fx_new();
    for name in ["G", "G (copy)"] {
        let sheet =
            format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n");
        f.put("A", &format!("PS1/{name}.cue"), sheet.as_bytes());
        f.put("A", &format!("PS1/{name}.bin"), &[7; 2352 * 40]);
    }
    let plan = f.plan_with(false);
    let gone = extras(&plan)[0].with_extension("bin");
    let bin = gone.clone();
    let kill = move |stage, path: &Path| {
        assert!(!(stage == CopyStage::Rename && path == bin), "killed");
        elsewhere(stage)
    };
    killed(|| during(kill, || f.apply(&plan)));
    let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
    let stuck = |stage, _: &Path| match stage {
        CopyStage::Delete => Some(Error::from(ErrorKind::PermissionDenied)),
        stage => elsewhere(stage),
    };
    let report = during(stuck, || resume(&f, &job));
    assert!(gone.is_file());
    let failed = |o: &DedupeOutcome| matches!(o.status, DedupeItemStatus::Failed { .. });
    assert!(report.outcomes.iter().any(failed), "{report:#?}");
}

/// Files of a device whose clock is ahead, by the two seconds of FAT:
/// nothing written here gets a time like theirs.
#[test]
fn files_of_the_future_are_not_waited_for() {
    let f = fx_new();
    two(&f);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let ahead = UNIX_EPOCH + Duration::from_secs(now.as_secs() / 2 * 2 + 13 * 3600);
    for name in ["Wario.gba", "Wario (copy).gba"] {
        let file = open(&f.at("A", &format!("GBA/{name}")));
        file.set_modified(ahead).unwrap();
    }
    let plan = f.plan_with(false);
    let gone = extras(&plan)[0].clone();
    let began = Instant::now();
    let report = during(|stage, _: &Path| elsewhere(stage), || f.apply(&plan));
    assert!(!gone.exists(), "{report:#?}");
    let job = report.job.unwrap();
    during(|stage, _: &Path| elsewhere(stage), || undo(&f, &job)).unwrap();
    assert!(gone.exists());
    // One wait is two seconds, and each file was waited for several times.
    let took = began.elapsed();
    assert!(took < Duration::from_secs(4), "{took:?}");
}
