//! What happens to a game after a move of it: one that stopped halfway and
//! was moved on, and one whose original stayed because it was open.
mod move_fx;
use coverly_core::library::import::resumable_job;
use coverly_core::library::moves::MoveRefusal;
use coverly_core::organize::{resume_organize, ItemStatus, OrganizeReport, SkipReason};
use coverly_core::write::{list_jobs, set_copy_fault, undo_job, CopyStage};
use move_fx::{across, fx, tree, Fx};
use std::cell::RefCell;
use std::fs::{self, File};
use std::io;
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
use std::path::{Path, PathBuf};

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

fn tag(f: &mut Fx, game: &str, tag: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    let sql = format!(
        "INSERT INTO tags VALUES ('{tag}','{lib}','{tag}','{tag}',1,1);
         INSERT INTO game_tags VALUES ('{game}','{tag}',1);"
    );
    f.db.conn_mut().execute_batch(&sql).unwrap();
}

fn tags(f: &Fx, game: &str) -> Vec<String> {
    let sql = "SELECT tag_id FROM game_tags WHERE game_id = ?1 ORDER BY 1";
    let mut stmt = f.db.conn().prepare(sql).unwrap();
    let rows = stmt.query_map([game], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// A tagged game whose save was open while it went from A to B: it is at both.
fn at_both(dir: &str) -> Fx {
    let mut f = fx(&DISKS);
    f.put("A", &format!("{dir}/Night.sfc"), &[7; 4000]);
    let save = f.put("A", &format!("{dir}/Night.srm"), b"the save");
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let id = f.game("A", &format!("{dir}/Night.sfc"));
    tag(&mut f, &id, "mine");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    let open = File::options().read(true).write(true).open(&save).unwrap();
    set_copy_fault(Some(across));
    let report = f.apply(&leg, 20).unwrap();
    drop(open);
    set_copy_fault(None);
    assert_eq!(report.items[0].status, ItemStatus::CopiedNotRemoved);
    fs::write(save, b"played on").unwrap();
    look(&mut f, 21);
    // Asked again, as every start of the app does.
    look(&mut f, 24);
    f
}

/// The original, when it is the one kept, has all that was said about either:
/// its bytes are there to tell. When the copy is, nothing tells any more what
/// was at the old place: each row keeps its own.
#[test]
fn the_copy_that_is_kept_has_the_tags() {
    for dir in ["SNES", "SNES/Night"] {
        for keeps in ["A", "B"] {
            for scanned_first in [false, true] {
                let mut f = at_both(dir);
                let rel = format!("{dir}/Night.sfc");
                let ids = ["A", "B"].map(|d| f.game(d, &rel));
                let new = ids.iter().find(|id| tags(&f, id).is_empty()).unwrap();
                tag(&mut f, new, "since");
                let goes = if keeps == "A" { "B" } else { "A" };
                for ext in ["sfc", "srm"] {
                    fs::remove_file(f.root(goes).join(format!("{dir}/Night.{ext}"))).unwrap();
                }
                if scanned_first {
                    f.rescan(goes, 30);
                }
                look(&mut f, 31);
                look(&mut f, 34);
                let kept = f.game(keeps, &rel);
                let what = format!("{dir} keeps {keeps} {scanned_first}");
                if keeps == "A" {
                    assert_eq!(tags(&f, &kept), ["mine", "since"], "{what}");
                } else {
                    assert_eq!(tags(&f, &kept), ["mine"], "{what}");
                    assert_eq!(tags(&f, new), ["since"], "{what}");
                }
                assert!(!f.row(&kept).2, "{what}");
            }
        }
    }
}

/// Nothing is taken for the original but the original: another game put in
/// the old place keeps its own row when the copy goes.
#[test]
fn another_game_in_the_old_place_gets_no_tags() {
    let mut f = at_both("SNES");
    f.put("A", "SNES/Night.sfc", &[9; 4000]);
    look(&mut f, 30);
    fs::remove_file(f.root("B").join("SNES/Night.sfc")).unwrap();
    look(&mut f, 33);
    let there = f.game("A", "SNES/Night.sfc");
    assert!(tags(&f, &there).is_empty());
}

/// The original goes and another game with its name, size and date takes its
/// place, with tags of its own: they never pass to the game that moved,
/// whatever becomes of that one, and with the disk of the copy away too.
#[test]
fn a_twin_in_the_old_place_keeps_its_tags() {
    for then in ["renamed", "deleted", "other disk"] {
        for away in [false, true] {
            let mut f = at_both("SNES");
            let what = format!("{then}, away {away}");
            let old = f.root("A").join("SNES/Night.sfc");
            let date = fs::metadata(&old).unwrap().modified().unwrap();
            for ext in ["sfc", "srm"] {
                fs::remove_file(old.with_extension(ext)).unwrap();
            }
            if away {
                f.unplug("B");
            }
            f.put("A", "SNES/Night.sfc", &[9; 4000]);
            let file = File::options().write(true).open(&old).unwrap();
            file.set_modified(date).unwrap();
            drop(file);
            f.settle(30);
            f.rescan("A", 31);
            let twin = f.game("A", "SNES/Night.sfc");
            tag(&mut f, &twin, "twin");
            let ends = match then {
                "renamed" => Some(("A", "SNES/Zelda.sfc")),
                "other disk" => Some(("C", "SNES/Night.sfc")),
                _ => None,
            };
            if let Some((disk, rel)) = ends {
                fs::create_dir_all(f.root(disk).join("SNES")).unwrap();
                fs::rename(&old, f.root(disk).join(rel)).unwrap();
            } else {
                fs::remove_file(&old).unwrap();
            }
            if away {
                f.settle(35);
                f.plug("B");
            }
            look(&mut f, 40);
            look(&mut f, 44);
            let moved = f.game("B", "SNES/Night.sfc");
            assert_eq!(tags(&f, &moved), ["mine"], "{what}");
            assert_eq!(tags(&f, &twin), ["twin"], "{what}");
            if then == "renamed" {
                assert_eq!(f.game("A", "SNES/Zelda.sfc"), twin, "{what}");
            }
        }
    }
}

/// A move was undone and its other disk left before the library followed it. A
/// scan gave the game that came back a row; then another game of its size and
/// date was written over it: what is said about that row is not the first's.
#[test]
fn a_twin_written_over_a_game_that_came_back_keeps_its_tags() {
    for twin in [false, true] {
        let mut f = fx(&DISKS);
        let old = f.put("A", "SNES/Night.sfc", &[7; 4000]);
        let date = fs::metadata(&old).unwrap().modified().unwrap();
        DISKS.iter().for_each(|d| f.rescan(d, 10));
        let id = f.game("A", "SNES/Night.sfc");
        tag(&mut f, &id, "mine");
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        set_copy_fault(Some(across));
        let job = f.apply(&leg, 20).unwrap().job.unwrap();
        look(&mut f, 21);
        f.undo_job(&job);
        set_copy_fault(None);
        f.db.mark_undone(&job, 30).unwrap();
        f.unplug("B");
        f.settle(31);
        f.rescan("A", 32);
        let early = f.game("A", "SNES/Night.sfc");
        assert_ne!(early, id);
        if twin {
            fs::write(&old, [9; 4000]).unwrap();
            let file = File::options().write(true).open(&old).unwrap();
            file.set_modified(date).unwrap();
        }
        tag(&mut f, &early, "said");
        f.plug("B");
        look(&mut f, 40);
        look(&mut f, 44);
        let there = f.game("A", "SNES/Night.sfc");
        let expect: &[&str] = if twin { &["said"] } else { &["mine", "said"] };
        assert_eq!(tags(&f, &there), expect, "twin {twin}");
        assert_eq!(
            tags(&f, &id),
            if twin { ["mine"].as_slice() } else { expect }
        );
    }
}

/// An original too big to be read at every start: what was said about it
/// stays with its own row, and one with nothing said leaves none behind.
#[test]
fn a_big_original_that_goes_keeps_what_was_said_of_it() {
    for said in [false, true] {
        let mut f = fx(&DISKS);
        let big = f.put("A", "SNES/Big.sfc", &vec![7; (4 << 20) + 1]);
        DISKS.iter().for_each(|d| f.rescan(d, 10));
        let id = f.game("A", "SNES/Big.sfc");
        tag(&mut f, &id, "mine");
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        let open = File::options().read(true).write(true).open(&big).unwrap();
        set_copy_fault(Some(across));
        f.apply(&leg, 20).unwrap();
        drop(open);
        set_copy_fault(None);
        look(&mut f, 21);
        look(&mut f, 24);
        let other = f.game("A", "SNES/Big.sfc");
        assert_ne!(other, id);
        if said {
            tag(&mut f, &other, "since");
        }
        fs::remove_file(&big).unwrap();
        look(&mut f, 30);
        assert_eq!(tags(&f, &f.game("B", "SNES/Big.sfc")), ["mine"]);
        let rows = f.db.game_ids_by_path(&f.id("A")).unwrap();
        assert_eq!(rows.contains_key("SNES/Big.sfc"), said);
        assert_eq!(tags(&f, &other).len(), usize::from(said));
    }
}

/// Its undo touches neither, since both have a save: the tags still follow the
/// one that is kept.
#[test]
fn undoing_a_move_that_left_both_keeps_the_tags() {
    let mut f = at_both("SNES");
    set_copy_fault(Some(across));
    f.undo(40);
    set_copy_fault(None);
    look(&mut f, 41);
    for ext in ["sfc", "srm"] {
        fs::remove_file(f.root("B").join(format!("SNES/Night.{ext}"))).unwrap();
    }
    look(&mut f, 44);
    let there = f.game("A", "SNES/Night.sfc");
    assert_eq!(tags(&f, &there), ["mine"]);
    let save = fs::read(f.root("A").join("SNES/Night.srm")).unwrap();
    assert_eq!(save, b"played on");
}

thread_local! {
    /// The deletion at which the disk leaves, and where from and to.
    static PULLED: RefCell<Option<(usize, PathBuf, PathBuf)>> = const { RefCell::new(None) };
}

fn pulled(stage: CopyStage, p: &Path) -> Option<io::Error> {
    if stage == CopyStage::Delete {
        let now = PULLED.with_borrow_mut(|at| {
            let (n, ..) = at.as_mut()?;
            *n -= 1;
            if *n == 0 {
                at.take()
            } else {
                None
            }
        });
        if let Some((_, from, to)) = now {
            fs::rename(from, to).unwrap();
            return Some(io::ErrorKind::NotFound.into());
        }
    }
    across(stage, p)
}

/// The source disk is pulled at each deletion of a disc game, the one of its
/// CUE too: the resume finishes the move with no second copy, and the undo
/// brings it all back.
#[test]
fn a_disc_pulled_at_any_deletion_is_finished_by_resume() {
    const CUE: &[u8] = b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    for (dir, nth) in ["PS", "PS/N"].iter().flat_map(|d| [(*d, 1), (*d, 2)]) {
        let mut f = fx(&DISKS);
        f.put("A", &format!("{dir}/N.cue"), CUE);
        f.put("A", &format!("{dir}/N.bin"), &[3; 2352]);
        DISKS.iter().for_each(|d| f.rescan(d, 10));
        let id = f.game("A", &format!("{dir}/N.cue"));
        tag(&mut f, &id, "mine");
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        let (at, away) = (f.base.join("A"), f.base.join("A-away"));
        PULLED.set(Some((nth, at.clone(), away)));
        set_copy_fault(Some(pulled));
        let report = f.apply(&leg, 20).unwrap();
        let what = format!("{dir} {nth}: {report:?}");
        assert!(report.paused.is_some(), "{what}");
        f.fake.unmount(&at);
        f.settle(21);
        f.plug("A");
        let resumed = f.resume(30);
        assert_eq!(
            (resumed.moved, resumed.failed),
            (1, 0),
            "{what} {resumed:?}"
        );
        look(&mut f, 31);
        let both = |disk: &str| ["bin", "cue"].map(|e| format!("{disk}/{dir}/N.{e}"));
        assert_eq!(files(&f), both("B"), "{what}");
        assert_eq!(tags(&f, &f.game("B", &format!("{dir}/N.cue"))), ["mine"]);
        f.undo(40);
        set_copy_fault(None);
        look(&mut f, 41);
        assert_eq!(files(&f), both("A"), "{what}");
        assert_eq!(tags(&f, &f.game("A", &format!("{dir}/N.cue"))), ["mine"]);
    }
}

/// Two moves of a game each left its original, and both are undone: the two
/// rows are of one file. The tags stay on it, and do not pass to another game
/// of the same size and date that comes next.
#[test]
fn tags_do_not_pass_to_a_game_of_the_same_size_and_date() {
    let mut f = fx(&DISKS);
    let night = f.put("B", "SNES/Night.sfc", &[7; 4000]);
    let date = fs::metadata(&night).unwrap().modified().unwrap();
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let mut jobs = Vec::new();
    for (to, says, now) in [("A", "first", 20), ("C", "second", 30)] {
        let id = f.game("B", "SNES/Night.sfc");
        tag(&mut f, &id, says);
        let leg = f.plan(&[&id], to).unwrap().legs.remove(0);
        let open = File::options().read(true).write(true).open(&night).unwrap();
        set_copy_fault(Some(across));
        let report = f.apply(&leg, now).unwrap();
        drop(open);
        assert_eq!(report.items[0].status, ItemStatus::CopiedNotRemoved);
        jobs.push(report.job.unwrap());
        look(&mut f, now + 1);
    }
    for (job, now) in jobs.iter().zip([40, 50]) {
        f.undo_job(job);
        f.db.mark_undone(job, now).unwrap();
        look(&mut f, now + 1);
    }
    set_copy_fault(None);
    assert_eq!(files(&f), ["B/SNES/Night.sfc"]);
    let zelda = f.put("B", "SNES/Zelda.sfc", &[9; 4000]);
    let file = File::options().write(true).open(zelda).unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    look(&mut f, 60);
    assert_eq!(
        tags(&f, &f.game("B", "SNES/Night.sfc")),
        ["first", "second"]
    );
    assert!(tags(&f, &f.game("B", "SNES/Zelda.sfc")).is_empty());
}

/// The undo of a move finds another game, of the same size and date, where it
/// had left its own, which went on since: each game keeps its tags.
#[test]
fn an_undo_does_not_give_the_tags_to_the_game_that_took_the_place() {
    let mut f = fx(&DISKS);
    let first = f.put("B", "SNES/Aurora.sfc", b"the first one");
    let date = fs::metadata(first).unwrap().modified().unwrap();
    DISKS.iter().for_each(|d| f.rescan(d, 10));
    let id = f.game("B", "SNES/Aurora.sfc");
    tag(&mut f, &id, "first");
    set_copy_fault(Some(across));
    let go = |f: &mut Fx, to: &str, now: i64| {
        let leg = f.plan(&[&id], to).unwrap().legs.remove(0);
        let report = f.apply(&leg, now).unwrap();
        assert_eq!(report.moved, 1, "{report:?}");
        look(f, now + 1);
        report.job.unwrap()
    };
    let to_c = go(&mut f, "C", 20);
    let to_a = go(&mut f, "A", 30);
    let second = f.put("C", "SNES/Aurora.sfc", b"another game!");
    let file = File::options().write(true).open(second).unwrap();
    file.set_modified(date).unwrap();
    drop(file);
    f.undo_job(&to_a);
    f.db.mark_undone(&to_a, 40).unwrap();
    look(&mut f, 41);
    let other = f.game("C", "SNES/Aurora.sfc");
    tag(&mut f, &other, "other");
    let to_b = go(&mut f, "B", 50);
    for job in [&to_b, &to_c] {
        f.undo_job(job);
        f.db.mark_undone(job, 60).unwrap();
    }
    look(&mut f, 61);
    set_copy_fault(None);
    assert_eq!(files(&f), ["A/SNES/Aurora.sfc", "C/SNES/Aurora.sfc"]);
    assert_eq!(tags(&f, &f.game("A", "SNES/Aurora.sfc")), ["first"]);
    assert_eq!(tags(&f, &f.game("C", "SNES/Aurora.sfc")), ["other"]);
}
