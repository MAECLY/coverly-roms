//! A game played since the list was made stays where it is, with its save:
//! a save written over, a blank one that is blank no more, a new one, in
//! any folder the list looks for saves in, and when a job goes on too.

mod dedupe_fx;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use coverly_core::dedupe::*;
use coverly_core::identify::sniff::fixtures as sniff;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::{set_copy_fault, undo_job_with, CopyStage, Fingerprint};
use dedupe_fx::{fx_new, Fx};

/// Where the save of `Aria (copy).gba` may be, by the root.
const PLACES: [&str; 5] = [
    "GBA/Aria (copy).sav",
    "GBA/saves/Aria (copy).sav",
    "saves/Aria (copy).srm",
    "Saves/mGBA/Aria (copy).srm",
    "RetroArch/states/Aria (copy).state1",
];

/// The save of the copy that stays, in the same kind of place.
fn kept(at: &str) -> String {
    at.replace(" (copy)", "")
}

/// Two copies of a game: the one that leaves is `Aria (copy).gba`.
fn two(f: &Fx) -> PathBuf {
    f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
    f.put("A", "GBA/Aria (copy).gba", &sniff::gba_tagged(1))
}

fn acts(plan: &DedupePlan, leaves: &Path) {
    let g = &plan.groups[0];
    assert_eq!(g.action, GroupAction::Act);
    assert_ne!(g.members[g.keeper].unit.primary, leaves);
}

fn write_at_its_time(path: &Path, bytes: &[u8]) {
    let time = fs::metadata(path).unwrap().modified().unwrap();
    fs::write(path, bytes).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn changed(report: &DedupeReport) {
    assert_eq!(
        report.outcomes[0].status,
        DedupeItemStatus::Skipped {
            reason: DedupeSkip::ChangedSincePlan
        }
    );
}

#[test]
fn a_save_the_list_knew_and_was_played_since_keeps_its_game() {
    for trash in [false, true] {
        for at in PLACES {
            for how in ["bytes", "time", "size"] {
                let f = fx_new();
                let game = two(&f);
                f.put("A", &kept(at), &[7; 600]);
                let save = f.put("A", at, &[7; 600]);
                let plan = f.plan_with(&["A"], trash);
                acts(&plan, &game);
                match how {
                    "bytes" => write_at_its_time(&save, &[8; 600]),
                    "time" => fs::write(&save, [7; 600]).unwrap(),
                    _ => write_at_its_time(&save, &[7; 700]),
                }
                changed(&f.apply(&plan));
                assert!(game.is_file() && save.is_file(), "{at} {how}");
            }
        }
    }
}

#[test]
fn a_blank_save_that_was_played_since_keeps_its_game() {
    for at in PLACES {
        let f = fx_new();
        let game = two(&f);
        let save = f.put("A", at, &[0xFF; 600]);
        let plan = f.plan_with(&["A"], false);
        acts(&plan, &game);
        write_at_its_time(&save, &[8; 600]);
        changed(&f.apply(&plan));
        assert!(game.is_file() && save.is_file(), "{at}");
    }
}

#[test]
fn a_new_save_in_any_save_folder_keeps_its_game() {
    for at in PLACES {
        for folder_there in [true, false] {
            let f = fx_new();
            let game = two(&f);
            if folder_there {
                f.put("A", &at.replace("Aria", "Other"), &[7; 600]);
            }
            let plan = f.plan_with(&["A"], false);
            acts(&plan, &game);
            let save = f.put("A", at, &[8; 600]);
            changed(&f.apply(&plan));
            assert!(game.is_file() && save.is_file(), "{at}");
        }
    }
}

#[test]
fn a_save_nobody_touched_holds_nothing_back() {
    for bytes in [&[7; 600][..], &[0xFF; 600], &[]] {
        for at in PLACES {
            let f = fx_new();
            let game = two(&f);
            f.put("A", &kept(at), bytes);
            f.put("A", at, bytes);
            // Of a game of another system.
            f.put("A", "NDS/Aria (copy).nds", &[9; 5000]);
            f.put("A", "NDS/saves/Aria (copy).sav", &[5; 600]);
            let plan = f.plan_with(&["A"], false);
            acts(&plan, &game);
            f.apply(&plan);
            assert!(!game.exists(), "{at}");
        }
    }
}

/// A Trash that asks the job to stop once it took a file.
struct Stops<'a>(&'a FakeTrash, &'a AtomicBool);

impl TrashBackend for Stops<'_> {
    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        self.1.store(true, Ordering::SeqCst);
        self.0.trash(path)
    }
    fn find(&self, of: &Path, name: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.0.find(of, name, fp)
    }
    fn available(&self, path: &Path) -> bool {
        self.0.available(path)
    }
    fn holds(&self, of: &Path, at: &Path) -> bool {
        self.0.holds(of, at)
    }
}

static CANCEL: AtomicBool = AtomicBool::new(false);

/// Runs the plan until its first copy left.
fn stopped(f: &Fx, plan: &DedupePlan, bin: &FakeTrash) -> DedupeReport {
    CANCEL.store(false, Ordering::SeqCst);
    set_copy_fault(Some(|stage, _| {
        CANCEL.fetch_or(stage == CopyStage::Rename, Ordering::SeqCst);
        None
    }));
    let data = f.base.join("data");
    let report = apply_dedupe(
        plan,
        &DedupeDecisions::default(),
        &DedupeApplyEnv {
            volume_lost: None,
            tag: Default::default(),
            data_dir: &data,
            trash: &Stops(bin, &CANCEL),
            cache: &f.cache,
            progress: &|_, _| {},
            cancel: &CANCEL,
        },
    );
    set_copy_fault(None);
    report.unwrap()
}

#[test]
fn a_resumed_job_leaves_what_was_played_meanwhile() {
    for trash in [false, true] {
        for at in PLACES {
            for known in [true, false] {
                let f = fx_new();
                let aria = two(&f);
                f.put("A", "GBA/Bolt.gba", &sniff::gba_tagged(2));
                let bolt = f.put("A", "GBA/Bolt (copy).gba", &sniff::gba_tagged(2));
                let place = |game: &str| at.replace("Aria", game);
                if known {
                    for game in ["Aria", "Bolt"] {
                        f.put("A", &kept(&place(game)), &[7; 600]);
                        f.put("A", &place(game), &[7; 600]);
                    }
                }
                let plan = f.plan_with(&["A"], trash);
                let bin = FakeTrash::new(f.base.join("trash"));
                let report = stopped(&f, &plan, &bin);
                assert_eq!(report.resumable.len(), 1, "{at}");
                let (rest, game) = if aria.exists() {
                    (aria, "Aria")
                } else {
                    (bolt, "Bolt")
                };
                let save = f.at("A", &place(game));
                if known {
                    write_at_its_time(&save, &[8; 600]);
                } else {
                    f.put("A", &place(game), &[8; 600]);
                }
                let job = report.job.unwrap();
                let report = f.env(&bin, |e| resume_dedupe(&job, e)).unwrap();
                assert!(rest.is_file() && save.is_file(), "{at} {report:?}");
            }
        }
    }
}

/// The job stopped with the game gone and its save still there, which was
/// written since: the game comes back to it.
#[test]
fn a_game_that_left_comes_back_to_a_save_written_since() {
    for trash in [false, true] {
        let f = fx_new();
        let game = two(&f);
        f.put("A", "GBA/Aria.sav", &[7; 600]);
        let save = f.put("A", "GBA/Aria (copy).sav", &[7; 600]);
        let plan = f.plan_with(&["A"], trash);
        fs::create_dir_all(f.base.join("data")).unwrap();
        let bin = FakeTrash::new(f.base.join("trash"));
        let report = f.env(&bin, |e| {
            apply_dedupe(&plan, &DedupeDecisions::default(), e).unwrap()
        });
        let job = report.job.unwrap();
        let journal = f.base.join(format!("data/jobs/{job}.jsonl"));
        let text = fs::read_to_string(&journal).unwrap();
        let first = text.find("Aria (copy).sav").unwrap();
        let line = text[..first].rfind('\n').unwrap() + 1;
        fs::write(&journal, &text[..line]).unwrap();
        fs::rename(&report.outcomes[0].files[1], &save).unwrap();
        assert!(!game.exists());

        write_at_its_time(&save, &[8; 600]);
        let report = f.env(&bin, |e| resume_dedupe(&job, e)).unwrap();
        changed(&report);
        assert_eq!(fs::read(&game).unwrap(), sniff::gba_tagged(1));
        assert_eq!(fs::read(&save).unwrap(), [8; 600]);

        let undo = undo_job_with(&f.base.join("data"), &job, &bin).unwrap();
        assert!(undo.skipped_occupied.is_empty() && undo.archive_lost.is_empty());
        assert!(game.is_file() && save.is_file(), "{undo:?}");
    }
}

/// The emulator is on one disk and plays the games of all of them: its
/// saves folder is not the one of the disk the game is on.
const EMULATORS: [&str; 3] = [
    "saves/Aria (copy).srm",
    "Saves/mGBA/Aria (copy).srm",
    "RetroArch/states/Aria (copy).state1",
];

/// `Aria (copy).gba` alone on disk B, the copy that stays on A. The
/// emulator is on `disk`: on A, or on C, where there is no game like it.
fn elsewhere(f: &Fx) -> PathBuf {
    f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
    f.put("C", "GBA/Bolt.gba", &sniff::gba_tagged(2));
    f.put("B", "GBA/Aria (copy).gba", &sniff::gba_tagged(1))
}

const ALL: [&str; 3] = ["A", "B", "C"];

#[test]
fn a_save_made_since_in_the_folder_of_another_location_keeps_its_game() {
    for trash in [false, true] {
        for disk in ["A", "C"] {
            for at in EMULATORS {
                let f = fx_new();
                let game = elsewhere(&f);
                let plan = f.plan_with(&ALL, trash);
                acts(&plan, &game);
                let save = f.put(disk, at, &[8; 600]);
                changed(&f.apply(&plan));
                assert!(game.is_file() && save.is_file(), "{disk} {at}");
            }
        }
    }
}

#[test]
fn a_save_known_in_another_location_and_written_since_keeps_its_game() {
    for before in [&[7; 600][..], &[0xFF; 600]] {
        for disk in ["A", "C"] {
            for at in EMULATORS {
                let f = fx_new();
                let game = elsewhere(&f);
                f.put("A", &kept(at), before);
                let save = f.put(disk, at, before);
                let plan = f.plan_with(&ALL, false);
                acts(&plan, &game);
                write_at_its_time(&save, &[8; 600]);
                changed(&f.apply(&plan));
                assert!(game.is_file() && save.is_file(), "{disk} {at}");
            }
        }
    }
}

/// The copy played on another disk's emulator is the one that stays, unless
/// a game of that disk has its name: then the save is of that one.
#[test]
fn the_copy_with_a_save_in_another_location_stays() {
    for at in EMULATORS {
        let f = fx_new();
        let game = elsewhere(&f);
        f.put("C", at, &[7; 600]);
        let g = f.plan_with(&ALL, false).groups.remove(0);
        assert_eq!(g.action, GroupAction::Act);
        assert_eq!(g.members[g.keeper].unit.primary, game, "{at}");

        let f = fx_new();
        let game = elsewhere(&f);
        f.put("C", "GBA/Aria (copy).gba", &sniff::gba_tagged(3));
        f.put("C", at, &[7; 600]);
        acts(&f.plan_with(&ALL, false), &game);
    }
}

/// Playing the copy that stays, or a save that nobody touched, holds back
/// no copy of the same name on another disk.
#[test]
fn the_saves_of_the_copy_that_stays_hold_nothing_back() {
    for at in EMULATORS {
        let at = &kept(at);
        for known in [false, true] {
            let f = fx_new();
            f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
            let game = f.put("B", "GBA/Aria.gba", &sniff::gba_tagged(1));
            if known {
                f.put("A", at, &[7; 600]);
            }
            let plan = f.plan_with(&["A", "B"], false);
            acts(&plan, &game);
            let save = f.put("A", at, &[8; 600]);
            f.apply(&plan);
            assert!(!game.exists() && save.is_file(), "{at} {known}");
        }
        // Both have the same save, and nobody plays.
        let f = fx_new();
        let game = elsewhere(&f);
        f.put("A", at, &[7; 600]);
        let save = f.put("C", &at.replace("Aria", "Aria (copy)"), &[7; 600]);
        let plan = f.plan_with(&ALL, false);
        acts(&plan, &game);
        f.apply(&plan);
        assert!(!game.exists() && save.is_file(), "{at}");
    }
}

/// What one location set aside is in its quarantine, with its save: it is
/// not a new save of the copy the next location sets aside.
#[test]
fn what_another_location_set_aside_is_no_new_save() {
    for at in EMULATORS {
        let f = fx_new();
        f.put("A", "GBA/Aria.gba", &sniff::gba_tagged(1));
        f.put("A", &kept(at), &[7; 600]);
        let mut left = Vec::new();
        for disk in ["B", "C"] {
            left.push(f.put(disk, "GBA/Aria (copy).gba", &sniff::gba_tagged(1)));
            f.put(disk, "GBA/Aria (copy).sav", &[7; 600]);
        }
        let plan = f.plan_with(&ALL, false);
        f.apply_all(&plan);
        assert!(left.iter().all(|g| !g.exists()), "{at}");
    }
}
