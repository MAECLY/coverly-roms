//! What sits beside an extracted archive with its name (a save, a cover)
//! follows the game: copied or moved, before the archive goes to the Trash,
//! through a cut and an undo. Files are invented.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use common::roms::zip_file;
use coverly_core::cache::Cache;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::disc::testing as discs;
use coverly_core::organize::extract::{set_write_fault, Fault};
use coverly_core::organize::{
    apply_organize, plan_organize, resume_organize, ApplyEnv, ItemStatus, MetaProbe, OrganizeEnv,
    OrganizeItem, OrganizeOptions, OrganizePlan, OrganizeReport, Transfer, TransferMode,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::undo_job_with;
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

/// A PS1 disc in `Next Tetris.zip` (its sheet has a longer name), its save
/// and its cover, and an empty card.
struct Pile {
    tmp: TempDir,
}

const SHEET: &str = "Next Tetris, The (USA)";

impl Pile {
    fn new() -> Pile {
        let p = Pile {
            tmp: TempDir::new().unwrap(),
        };
        for d in ["src", "card", "data"] {
            fs::create_dir_all(p.dir(d)).unwrap();
        }
        let bin = format!("{SHEET}.bin");
        let cue = format!("FILE \"{bin}\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n");
        let track = discs::psx_track(true, "cdrom:\\SLUS_008.62;1");
        // The track first: the sheet is not the first entry.
        zip_file(
            &p.dir("src").join("Next Tetris.zip"),
            &[
                (bin.as_str(), &track, true),
                (&format!("{SHEET}.cue"), cue.as_bytes(), true),
            ],
        );
        fs::write(p.dir("src").join("Next Tetris.srm"), b"save").unwrap();
        fs::write(p.dir("src").join("Next Tetris.png"), b"cover").unwrap();
        for f in p.files("src") {
            pin_mtime(&p.dir("src").join(f), 1);
        }
        p
    }

    fn dir(&self, name: &str) -> PathBuf {
        self.tmp.path().join(name)
    }

    fn trash(&self) -> FakeTrash {
        FakeTrash::new(self.dir("trash"))
    }

    fn plan(&self, mode: TransferMode) -> OrganizePlan {
        let env = OrganizeEnv {
            db: &SystemDb::builtin(),
            profiles: &builtin_profiles(),
            cache: &Cache::in_memory().unwrap(),
            dats: None,
            probe: &NoCloud,
            online: None,
            titles: None,
            now: SystemTime::now(),
        };
        let opts = OrganizeOptions {
            layout: "anbernic-stock".into(),
            target: Some(self.dir("card")),
            offline: true,
            mode: Some(mode),
            ..OrganizeOptions::default()
        };
        let cancel = AtomicBool::new(false);
        let plan = plan_organize(&self.dir("src"), &opts, &env, &|_| {}, &cancel).unwrap();
        assert!(matches!(item(&plan).transfer, Transfer::Extract { .. }));
        plan
    }

    fn with_env<T>(&self, run: impl FnOnce(&ApplyEnv) -> T) -> T {
        run(&ApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            overrides_dir: None,
            data_dir: &self.dir("data"),
            progress: &|_| {},
            cancel: &AtomicBool::new(false),
            trash: &self.trash(),
            tools: Some(&[]),
        })
    }

    fn apply(&self, plan: &OrganizePlan) -> OrganizeReport {
        self.with_env(|env| apply_organize(plan, env).unwrap())
    }

    /// Every file below `name`, by file name.
    fn files(&self, name: &str) -> Vec<String> {
        fn walk(dir: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                match e.path().is_dir() {
                    true => walk(&e.path(), out),
                    false => out.push(e.file_name().to_string_lossy().into_owned()),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.dir(name), &mut out);
        out.sort();
        out
    }
}

fn item(plan: &OrganizePlan) -> &OrganizeItem {
    assert_eq!(plan.items.len(), 1, "{:#?}", plan.items);
    &plan.items[0]
}

/// The game, its save and its cover, under the name of its sheet.
fn all() -> Vec<String> {
    ["bin", "cue", "png", "srm"]
        .map(|x| format!("{SHEET}.{x}"))
        .to_vec()
}

const PILE: [&str; 3] = ["Next Tetris.png", "Next Tetris.srm", "Next Tetris.zip"];

#[test]
fn a_copy_brings_the_save_and_the_cover() {
    let p = Pile::new();
    let report = p.apply(&p.plan(TransferMode::Copy));
    assert_eq!(report.items[0].status, ItemStatus::Extracted);
    assert_eq!(report.items[0].targets.len(), 4);
    assert_eq!(p.files("card"), all());
    assert_eq!(p.files("src"), PILE);
}

#[test]
fn a_move_takes_them_before_the_archive_goes_and_undo_puts_all_back() {
    let p = Pile::new();
    let report = p.apply(&p.plan(TransferMode::Move));
    assert_eq!(report.items[0].status, ItemStatus::Extracted);
    assert_eq!(p.files("card"), all());
    assert_eq!(p.files("src"), Vec::<String>::new());
    undo_job_with(&p.dir("data"), &report.job.unwrap(), &p.trash()).unwrap();
    assert_eq!(p.files("src"), PILE);
    assert_eq!(p.files("card"), Vec::<String>::new());
}

#[test]
fn a_cut_between_the_game_and_its_save_is_finished() {
    for mode in [TransferMode::Copy, TransferMode::Move] {
        let p = Pile::new();
        // Two files: an intent and a completion each.
        set_write_fault(Some(Fault::AbortAfterLine(4)));
        let cut = p.apply(&p.plan(mode));
        set_write_fault(None);
        assert_eq!(p.files("card"), all()[..2], "{mode:?}");
        assert_eq!(p.files("src"), PILE);
        let job = cut.job.unwrap();
        let report = p.with_env(|env| resume_organize(&job, env).unwrap());
        assert_eq!(report.items[0].status, ItemStatus::Extracted);
        assert_eq!(p.files("card"), all(), "{mode:?}");
        let left = if mode == TransferMode::Copy { 3 } else { 0 };
        assert_eq!(p.files("src").len(), left);
        undo_job_with(&p.dir("data"), &job, &p.trash()).unwrap();
        assert_eq!(p.files("src"), PILE, "{mode:?}");
        assert_eq!(p.files("card"), Vec::<String>::new());
    }
}

/// 0.6.1 threw the archive away and left the save, although its plan named
/// it. A paused job of that version has such games already done.
#[test]
fn a_job_paused_by_0_6_1_brings_what_it_left() {
    let p = Pile::new();
    let plan = p.plan(TransferMode::Move);
    let mut without = plan.clone();
    without.items[0].companions.clear();
    let job = p.apply(&without).job.unwrap();
    assert_eq!(p.files("src"), PILE[..2]);
    let saved = p.dir("data").join(format!("jobs/{job}.plan.json"));
    fs::write(saved, serde_json::to_vec(&plan).unwrap()).unwrap();
    let report = p.with_env(|env| resume_organize(&job, env).unwrap());
    assert_eq!(report.items[0].status, ItemStatus::Extracted);
    assert_eq!(p.files("card"), all());
    assert_eq!(p.files("src"), Vec::<String>::new());
    undo_job_with(&p.dir("data"), &job, &p.trash()).unwrap();
    assert_eq!(p.files("src"), PILE);
}

#[test]
fn a_name_taken_since_the_plan_is_never_overwritten() {
    let p = Pile::new();
    let plan = p.plan(TransferMode::Move);
    let save = (item(&plan).companions.iter())
        .find(|c| c.source.ends_with("Next Tetris.srm"))
        .unwrap();
    let taken = p.dir("card").join(&save.target);
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, b"another").unwrap();
    p.apply(&plan);
    assert_eq!(fs::read(&taken).unwrap(), b"another");
    let own = taken.with_file_name(format!("{SHEET} (2).srm"));
    assert_eq!(fs::read(own).unwrap(), b"save");
}

#[test]
fn an_archive_stays_with_a_save_that_cannot_follow() {
    let p = Pile::new();
    let mut plan = p.plan(TransferMode::Move);
    // Whoever plans may ask that nothing be renamed.
    plan.on_taken = coverly_core::organize::OnTaken::Refuse;
    let save = (item(&plan).companions.iter())
        .find(|c| c.source.ends_with("Next Tetris.srm"))
        .unwrap();
    let taken = p.dir("card").join(&save.target);
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, b"another").unwrap();
    let report = p.apply(&plan);
    assert_eq!(report.items[0].status, ItemStatus::ExtractedKept);
    assert_eq!(
        report.items[0].companions_left,
        [p.dir("src").join("Next Tetris.srm")]
    );
    assert_eq!(p.files("src"), ["Next Tetris.srm", "Next Tetris.zip"]);
    assert_eq!(fs::read(&taken).unwrap(), b"another");
}
