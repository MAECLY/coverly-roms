//! A duplicates job that is interrupted, or whose files are used while it
//! runs: nothing is deleted on the strength of a copy that is not of it
//! any more, and undo and resume tell what is the job's from what is not.

mod dedupe_fx;

use std::cell::RefCell;
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use coverly_core::consoles::testing::param_sfo;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::dedupe::*;
use coverly_core::identify::sniff::fixtures as fx;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{
    list_jobs, set_copy_fault, undo_job_with, CopyStage, UndoReport, WriteError,
};
use dedupe_fx::{fx_new, Fx};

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
