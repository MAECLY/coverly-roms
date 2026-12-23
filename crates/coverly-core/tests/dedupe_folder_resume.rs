//! A folder game that a duplicates job stopped setting aside on another
//! disk: the job goes on in the folder it had begun.
mod dedupe_fx;

use std::fs;
use std::io::{Error, ErrorKind};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use coverly_core::consoles::testing::param_sfo;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::dedupe::*;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{list_jobs, set_copy_fault, undo_job_with, CopyStage};
use dedupe_fx::{fx_new, Fx};

fn elsewhere(stage: CopyStage, _: &Path) -> Option<Error> {
    (stage == CopyStage::Rename).then(|| Error::from(ErrorKind::CrossesDevices))
}

fn killed_at_the_program(stage: CopyStage, path: &Path) -> Option<Error> {
    let there = path.ends_with("EBOOT.BIN") && stage == CopyStage::Verify;
    assert!(!there, "killed");
    elsewhere(stage, path)
}

/// Two copies of a PS3 game kept as a folder; the one that leaves.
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
            pin_mtime(&f.put("A", &format!("PS3/{name}/{rel}"), bytes), n as u64);
        }
    }
    let plan = f.plan_with(&["A"], false);
    let g = &plan.groups[0];
    assert_eq!((plan.groups.len(), &g.action), (1, &GroupAction::Act));
    let gone = g.members.iter().find(|m| m.id != g.keeper).unwrap();
    let gone = gone.unit.primary.clone();
    (plan, gone)
}

/// The files below `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.path().is_dir() {
            true => out.extend(files(&e.path())),
            false => out.push(e.path()),
        }
    }
    out
}

#[test]
fn a_folder_stopped_halfway_goes_on_where_it_was() {
    let f = fx_new();
    let (plan, gone) = folders(&f);
    set_copy_fault(Some(killed_at_the_program));
    let died = catch_unwind(AssertUnwindSafe(|| f.apply_all(&plan)));
    assert!(died.is_err(), "it was not killed");
    let data = f.base.join("data");
    let job = list_jobs(&data).unwrap()[0].job.clone();
    let quarantine = f.at("A", "_Duplicados");
    // The piece of the file that was being written.
    let there = quarantine.join(gone.strip_prefix(f.base.join("A")).unwrap());
    let piece = there.join(format!("PS3_GAME/USRDIR/.coverly-{job}-7.tmp"));
    fs::write(&piece, b"half a file").unwrap();

    set_copy_fault(Some(elsewhere));
    let bin = FakeTrash::new(f.base.join("trash"));
    let report = f.env(&bin, |e| resume_dedupe(&job, e).unwrap());
    assert!(!gone.exists(), "{report:#?}");
    let mut aside = files(&quarantine.join("PS3"));
    aside.sort();
    let want = ["PARAM.SFO", "USRDIR/A.SAV", "USRDIR/EBOOT.BIN"];
    assert_eq!(aside, want.map(|p| there.join("PS3_GAME").join(p)));

    undo_job_with(&data, &job, &bin).unwrap();
    set_copy_fault(None);
    assert_eq!(files(&gone).len(), 3);
    assert_eq!(files(&quarantine.join("PS3")), Vec::<PathBuf>::new());
}
