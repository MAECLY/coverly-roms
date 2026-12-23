//! What happens to a game after a move of it: one that stopped halfway and
//! was moved on, and one whose original stayed because it was open.
mod move_fx;
use coverly_core::library::import::resumable_job;
use coverly_core::library::moves::MoveRefusal;
use coverly_core::organize::{resume_organize, ItemStatus, OrganizeReport, SkipReason};
use coverly_core::write::{list_jobs, set_copy_fault, undo_job, CopyStage};
use move_fx::{across, fx, tree, Fx};
use std::fs;
use std::io;
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
use std::path::Path;

const DISKS: [&str; 3] = ["A", "B", "C"];

/// `disk/path` of every file.
fn files(f: &Fx) -> Vec<String> {
    let of = |d: &&str| {
        let files = tree(&f.root(d)).into_iter();
        files.map(|(p, _)| format!("{d}/{p}")).collect::<Vec<_>>()
    };
    DISKS.iter().flat_map(of).collect()
}

fn look(f: &mut Fx, now: i64) {
    f.settle(now);
    DISKS.iter().for_each(|d| f.rescan(d, now + 1));
}

struct Killed;

/// Loose files go one by one; those of a folder once all are copied.
fn dies_at_the_save(stage: CopyStage, p: &Path) -> Option<io::Error> {
    let at = match p.parent().is_some_and(|dir| dir.ends_with("Night")) {
        true => CopyStage::Delete,
        false => CopyStage::Rename,
    };
    if stage == at && p.to_string_lossy().contains("Night.srm") {
        panic_any(Killed)
    }
    across(stage, p)
}

/// A move from A to C that was killed with the game in C and its save in A.
/// Returns the game and the job.
fn halfway(dir: &str) -> (Fx, String, String) {
    let mut f = fx(&DISKS);
    f.put("A", &format!("{dir}/Night.sfc"), &[7; 4000]);
    f.put("A", &format!("{dir}/Night.srm"), b"the save");
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let id = f.game("A", &format!("{dir}/Night.sfc"));
    let leg = f.plan(&[&id], "C").unwrap().legs.remove(0);
    set_copy_fault(Some(dies_at_the_save));
    let died = catch_unwind(AssertUnwindSafe(|| drop(f.apply(&leg, 20))));
    assert!(died.is_err_and(|e| e.is::<Killed>()));
    set_copy_fault(Some(across));
    let data = f.data();
    f.db.settle_interrupted(&|i, j| resumable_job(&data, i, j))
        .unwrap();
    look(&mut f, 21);
    let job = list_jobs(&data).unwrap()[0].job.clone();
    (f, id, job)
}

fn resume(f: &mut Fx, job: &str) -> OrganizeReport {
    f.with_env(|e| resume_organize(job, e)).unwrap()
}

/// Moving it on would leave its save behind: it goes nowhere until the first
/// move is finished, or undone.
#[test]
fn a_game_halfway_is_not_moved_on() {
    for go_on in [true, false] {
        let (mut f, id, job) = halfway("SNES");
        assert_eq!(files(&f), ["A/SNES/Night.srm", "C/SNES/Night.sfc"]);
        let plan = f.plan(&[&id], "B").unwrap();
        assert!(plan.legs.is_empty());
        assert_eq!(plan.refused[0].why, MoveRefusal::Halfway);
        let disk = if go_on {
            resume(&mut f, &job);
            "C"
        } else {
            undo_job(&f.data(), &job).unwrap();
            "A"
        };
        let row = f.db.recent_imports(1).unwrap().remove(0);
        if go_on {
            let _lease = f.db.reclaim_import(&row.id).unwrap();
            let done = coverly_core::library::import::ImportStatus::Done;
            f.db.finish_import(&row.id, done, &Default::default(), 40)
                .unwrap();
        } else {
            f.db.mark_undone(&job, 40).unwrap();
        }
        look(&mut f, 41);
        let both = ["sfc", "srm"].map(|e| format!("{disk}/SNES/Night.{e}"));
        assert_eq!(files(&f), both);
        // And then it can.
        assert_eq!(f.plan(&[&id], "B").unwrap().legs.len(), 1);
        set_copy_fault(None);
    }
}

/// The user moves it on by hand: the first job does not send the save to a
/// place without its game, nor back, and says so.
#[test]
fn a_job_whose_game_was_moved_on_leaves_it_and_says_so() {
    for dir in ["SNES", "SNES/Night"] {
        for go_on in [true, false] {
            let (mut f, _, job) = halfway(dir);
            let (at, to) = (f.root("C").join(dir), f.root("B").join(dir));
            fs::create_dir_all(&to).unwrap();
            fs::rename(at.join("Night.sfc"), to.join("Night.sfc")).unwrap();
            let before = files(&f);
            if go_on {
                let report = resume(&mut f, &job);
                let reason = SkipReason::MovedOn;
                assert_eq!(report.items[0].status, ItemStatus::Skipped { reason });
            } else {
                let report = undo_job(&f.data(), &job).unwrap();
                assert!(report.skipped_modified.contains(&at.join("Night.sfc")));
            }
            set_copy_fault(None);
            assert_eq!(files(&f), before, "{dir} {go_on}");
        }
    }
}
