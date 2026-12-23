//! «Liberar espacio» with a demo of several files, and with one that was
//! played since the list was made: it leaves whole or not at all.

mod move_fx;

use std::cell::RefCell;
use std::io::{Error, ErrorKind};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coverly_core::library::reclaim::{reclaim_plans, suggest};
use coverly_core::organize::{
    apply_organize, resume_organize, ApplyEnv, ItemStatus, OrganizePlan, OrganizeReport,
};
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{list_jobs, set_copy_fault, CopyStage};
use move_fx::{fx, tree, Fx};

const Q: &str = "_Duplicados";
const DEMO: [&str; 2] = ["PS1/Night (USA) (Demo).cue", "PS1/Night (USA) (Demo).bin"];

/// A game and its demo, each a sheet with its track.
fn discs(f: &Fx, disk: &str) {
    for (name, byte) in [("Night (USA)", 1), ("Night (USA) (Demo)", 2)] {
        let sheet =
            format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n");
        f.put(disk, &format!("PS1/{name}.cue"), sheet.as_bytes());
        f.put(disk, &format!("PS1/{name}.bin"), &[byte; 2352 * 20]);
    }
}

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    now.as_secs() as i64
}

/// The locations `disks`, each with the game and its demo, just read.
fn library(disks: &[&str]) -> Fx {
    let mut f = fx(disks);
    for disk in disks {
        discs(&f, disk);
        f.rescan(disk, now());
    }
    f
}

fn plans(f: &Fx, trash: bool) -> Vec<OrganizePlan> {
    let ids: Vec<String> = suggest(&f.db, &f.fake)
        .unwrap()
        .into_iter()
        .map(|i| i.id)
        .collect();
    let plans = reclaim_plans(&f.db, &f.fake, &ids, trash, Q).unwrap();
    plans.into_iter().map(|(_, plan)| plan).collect()
}

fn with<T>(f: &Fx, trash: &FakeTrash, run: impl FnOnce(&ApplyEnv) -> T) -> T {
    let (data, cancel) = (f.data(), AtomicBool::new(false));
    run(&ApplyEnv {
        data_dir: &data,
        progress: &|_| {},
        cancel: &cancel,
        trash,
        tools: None,
        overrides_dir: None,
        tag: Default::default(),
        volume_lost: None,
    })
}

fn bin(f: &Fx) -> FakeTrash {
    FakeTrash::new(f.base.join("trash"))
}

fn apply(f: &Fx, plan: &OrganizePlan) -> OrganizeReport {
    with(f, &bin(f), |e| apply_organize(plan, e)).unwrap()
}

type Hook = Box<dyn FnMut(CopyStage, &Path) -> Option<Error>>;

thread_local! {
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}

fn hooked(stage: CopyStage, path: &Path) -> Option<Error> {
    HOOK.with(|h| h.borrow_mut().as_mut().and_then(|f| f(stage, path)))
}

/// Runs `f` with `hook` before each step of a copy.
fn during<T>(
    hook: impl FnMut(CopyStage, &Path) -> Option<Error> + 'static,
    f: impl FnOnce() -> T,
) -> T {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            set_copy_fault(None);
            HOOK.with(|h| *h.borrow_mut() = None);
        }
    }
    let _off = Off;
    HOOK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    set_copy_fault(Some(hooked));
    f()
}

/// A save written after the location was read.
fn played(f: &Fx, disk: &str, rel: &str) -> PathBuf {
    let path = f.put(disk, rel, b"a save that was played");
    let at = SystemTime::now() + Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(at).unwrap();
    path
}

fn gone(f: &Fx, disk: &str) -> usize {
    let left = |rel: &&&str| !f.root(disk).join(rel).exists();
    DEMO.iter().filter(left).count()
}

fn whole(f: &Fx, disk: &str, why: &OrganizeReport) {
    assert_eq!(gone(f, disk), 0, "{why:#?}");
    assert_eq!(why.set_aside, 0, "{why:#?}");
}

#[test]
fn a_demo_of_two_files_goes_whole_and_comes_back() {
    for trash in [false, true] {
        let f = library(&["A", "B"]);
        let before = [tree(&f.root("A")), tree(&f.root("B"))];
        let plans = plans(&f, trash);
        assert_eq!(plans.len(), 2);
        for (plan, disk) in plans.iter().zip(["A", "B"]) {
            let report = apply(&f, plan);
            assert_eq!((report.set_aside, gone(&f, disk)), (1, 2), "{report:#?}");
            f.undo_job(report.job.as_deref().unwrap());
        }
        assert_eq!([tree(&f.root("A")), tree(&f.root("B"))], before);
    }
}

/// The second file can't leave: its name in the quarantine is taken by then,
/// or the disk fails. The other location is another matter.
#[test]
fn a_demo_comes_back_when_one_of_its_files_cannot_leave() {
    for taken in [false, true] {
        let f = library(&["A", "B"]);
        let plans = plans(&f, false);
        let there = f.root("A").join(Q).join(DEMO[1]);
        let hook = move |stage, path: &Path| {
            if stage != CopyStage::Rename || !path.ends_with(DEMO[usize::from(!taken)]) {
                return None;
            }
            if taken {
                std::fs::create_dir_all(there.parent().unwrap()).unwrap();
                std::fs::write(&there, b"another").unwrap();
                return None;
            }
            path.starts_with(there.ancestors().nth(3).unwrap())
                .then(|| Error::from(ErrorKind::InvalidData))
        };
        let reports = during(hook, || {
            plans.iter().map(|p| apply(&f, p)).collect::<Vec<_>>()
        });
        whole(&f, "A", &reports[0]);
        assert_eq!(gone(&f, "B"), 2, "{:#?}", reports[1]);
        assert!(!f.root("A").join(Q).join(DEMO[0]).exists());
    }
}

#[test]
fn a_demo_comes_back_when_the_trash_refuses_one_of_its_files() {
    let f = library(&["A"]);
    let before = tree(&f.root("A"));
    let trash = bin(&f).fail_after(1);
    let report = with(&f, &trash, |e| apply_organize(&plans(&f, true)[0], e)).unwrap();
    whole(&f, "A", &report);
    assert_eq!(tree(&f.root("A")), before);
}

/// Killed after the first file left; then what stays is cut short, the other
/// file changes or the demo is played, and the job goes on.
#[test]
fn a_demo_comes_back_when_its_job_goes_on_and_it_can_not_leave() {
    for why in ["keeper", "own", "beside", "elsewhere"] {
        let f = library(&["A", "B"]);
        let plan = plans(&f, false).remove(0);
        let kill = |stage, path: &Path| {
            let second = stage == CopyStage::Rename && path.ends_with(DEMO[1]);
            assert!(!second, "killed");
            None
        };
        let died = catch_unwind(AssertUnwindSafe(|| during(kill, || apply(&f, &plan))));
        assert!(died.is_err());
        assert_eq!(gone(&f, "A"), 1, "{why}");
        match why {
            "keeper" => {
                f.put("A", "PS1/Night (USA).bin", b"");
                std::fs::remove_file(f.root("A").join("PS1/Night (USA).cue")).unwrap();
            }
            "own" => drop(played(&f, "A", DEMO[1])),
            "beside" => drop(played(&f, "A", "PS1/Night (USA) (Demo).srm")),
            _ => drop(played(&f, "B", "saves/Night (USA) (Demo).srm")),
        }
        let job = list_jobs(&f.data()).unwrap()[0].job.clone();
        let report = with(&f, &bin(&f), |e| resume_organize(&job, e)).unwrap();
        whole(&f, "A", &report);
    }
}

/// Its save is beside it, in the folder of the saves, or in the one of
/// another location.
#[test]
fn a_demo_played_since_the_list_was_made_stays() {
    for trash in [false, true] {
        for (disk, rel) in [
            ("A", "PS1/Night (USA) (Demo).srm"),
            ("A", "PS1/saves/Night (USA) (Demo).srm"),
            ("A", "saves/Night (USA) (Demo).srm"),
            ("B", "saves/Night (USA) (Demo).srm"),
        ] {
            let mut f = library(&["A", "B"]);
            std::fs::remove_file(f.root("B").join(DEMO[0])).unwrap();
            std::fs::remove_file(f.root("B").join(DEMO[1])).unwrap();
            f.rescan("B", now());
            played(&f, disk, rel);
            for plan in plans(&f, trash) {
                let report = apply(&f, &plan);
                whole(&f, "A", &report);
                assert!(matches!(report.items[0].status, ItemStatus::Skipped { .. }));
            }
            // Read again, its save is known: the user sees the list anew.
            f.rescan("A", now() + 60);
            for plan in plans(&f, trash) {
                assert_eq!(apply(&f, &plan).set_aside, 1);
            }
            assert!(f.root(disk).join(rel).exists());
        }
    }
}

/// The save of the full game, and one of the demo in the quarantine, are not
/// of the demo.
#[test]
fn a_save_of_another_game_holds_no_demo() {
    let f = library(&["A", "B"]);
    played(&f, "A", "PS1/Night (USA).srm");
    played(&f, "B", "saves/Night (USA).srm");
    played(&f, "B", "_Duplicados/saves/Night (USA) (Demo).srm");
    let report = apply(&f, &plans(&f, false)[0]);
    assert_eq!((report.set_aside, gone(&f, "A")), (1, 2), "{report:#?}");
}

/// The set-aside folder is on another disk (a link), and the disk of the
/// demo is pulled between the copy of a file and the deletion of its
/// original: the rest waits, and resuming leaves one of each file.
#[test]
fn a_disk_pulled_at_the_last_deletion_pauses_the_demo() {
    let elsewhere =
        |stage| (stage == CopyStage::Rename).then(|| Error::from(ErrorKind::CrossesDevices));
    const FOLDER: &[&str] = &["PS3/Night (Demo)"];
    const LOOSE: &[&str] = &["GBA/Dawn (USA) (Demo).gba"];
    for (files, last) in [
        (&DEMO[..], "Night (USA) (Demo).cue"),
        (&DEMO[..], "Night (USA) (Demo).bin"),
        (LOOSE, "Dawn (USA) (Demo).gba"),
        (FOLDER, "Night (Demo)/PS3_GAME/PARAM.SFO"),
        (FOLDER, "Night (Demo)/PS3_GAME/USRDIR/x.bin"),
    ] {
        let mut f = fx(&["A"]);
        if files == DEMO {
            discs(&f, "A");
        } else if files == FOLDER {
            for dir in ["Night", "Night (Demo)"] {
                f.put("A", &format!("PS3/{dir}/PS3_GAME/USRDIR/x.bin"), &[1; 50]);
                let dir = f.root("A").join("PS3").join(dir);
                coverly_core::consoles::testing::ps3_jb(&dir, "BLUS30443", "DG");
            }
        } else {
            f.put("A", "GBA/Dawn (USA).gba", &[1; 4096]);
            f.put("A", LOOSE[0], &[2; 4096]);
        }
        f.rescan("A", now() + 1);
        let before = tree(&f.root("A"));
        let plan = plans(&f, false).remove(0);
        let (disk, away) = (f.base.join("A"), f.base.join("away"));
        let (at, to) = (disk.clone(), away.clone());
        let pulled = move |stage, path: &Path| {
            if stage == CopyStage::Delete
                && path.ends_with(last)
                && std::fs::rename(&at, &to).is_ok()
            {
                return Some(Error::from(ErrorKind::NotFound));
            }
            elsewhere(stage)
        };
        let report = during(pulled, || apply(&f, &plan));
        assert!(report.paused.is_some(), "{last}: {report:#?}");
        std::fs::rename(&away, &disk).unwrap();
        let job = report.job.unwrap();
        let resumed = during(
            move |stage, _: &Path| elsewhere(stage),
            || with(&f, &bin(&f), |e| resume_organize(&job, e)).unwrap(),
        );
        let left = files.iter().filter(|rel| f.root("A").join(rel).exists());
        assert_eq!(left.count(), 0, "{last}: {resumed:#?}");
        let aside: Vec<_> = tree(&f.root("A").join(Q)).into_iter().collect();
        let of_demo = before.iter().filter(|(rel, _)| rel.contains("(Demo)"));
        assert_eq!(aside.len(), of_demo.count(), "{last}: {aside:#?}");
        during(move |stage, _: &Path| elsewhere(stage), || f.undo_job(&job));
        assert_eq!(tree(&f.root("A")), before, "{last}");
    }
}
