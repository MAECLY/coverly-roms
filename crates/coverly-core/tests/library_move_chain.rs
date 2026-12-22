//! What a move, its undo and later moves of the same game leave in the
//! library when something else happened in between (storage spec S17): a
//! move that failed for a game, a source that could not be deleted, a game
//! that moved on, a stop at the worst moment. A row and its tags end where
//! the game's file is, and never on another game.

mod move_fx;

use std::fs;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::{Duration, SystemTime};

use coverly_core::library::import::resumable_job;
use coverly_core::write::{set_copy_fault, CopyFault, CopyStage};
use move_fx::{across, fx, tree, Fx};

const CUE: &[u8] = b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";

/// Every file gets the same time: dumps with normalised dates.
fn put(f: &Fx, disk: &str, rel: &str, body: &[u8]) {
    let path = f.put(disk, rel, body);
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

fn tag(f: &mut Fx, id: &str, name: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT INTO tags VALUES ('{name}', '{lib}', '{name}', '{name}', 1, 1);
             INSERT INTO game_tags VALUES ('{id}', '{name}', 1);"
        ))
        .unwrap();
}

fn tags(f: &Fx, id: &str) -> Vec<String> {
    let mut st =
        f.db.conn()
            .prepare("SELECT tag_id FROM game_tags WHERE game_id = ?1 ORDER BY 1")
            .unwrap();
    let rows = st.query_map([id], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// A tagged game of A, alone.
fn tagged(disks: &[&str], files: &[(&str, &[u8])]) -> (Fx, String) {
    let mut f = fx(disks);
    for (rel, body) in files {
        put(&f, "A", rel, body);
    }
    f.rescan("A", 10);
    let id = f.game("A", files[0].0);
    tag(&mut f, &id, "mine");
    (f, id)
}

fn with_fault<T>(fault: CopyFault, run: impl FnOnce() -> T) -> T {
    set_copy_fault(Some(fault));
    let out = catch_unwind(AssertUnwindSafe(run));
    set_copy_fault(None);
    out.unwrap_or_else(|_| panic!("the fault was not to kill it"))
}

fn killed(fault: CopyFault, run: impl FnOnce()) {
    set_copy_fault(Some(fault));
    let out = catch_unwind(AssertUnwindSafe(run));
    set_copy_fault(None);
    assert!(out.is_err(), "the fault was reached");
}

/// Moves the game to `to` and returns the job.
fn go(f: &mut Fx, id: &str, to: &str, now: i64) -> String {
    let mut p = f.plan(&[id], to).unwrap();
    assert_eq!(p.refused, []);
    let done = f.apply(&p.legs.remove(0), now).unwrap();
    done.job.unwrap()
}

/// What the app does when it opens.
fn open(f: &mut Fx, now: i64) {
    let data = f.data();
    f.db.settle_interrupted(&|i, j| resumable_job(&data, i, j))
        .unwrap();
    f.settle(now);
}

/// Opens and reads every disk again.
fn scan(f: &mut Fx, now: i64, disks: &[&str]) {
    open(f, now);
    for d in disks {
        f.rescan(d, now + 1);
    }
}

/// The game is at `rel` of `disk`, there, with its files and only `own`.
fn check(f: &Fx, id: &str, disk: &str, rel: &str, own: &[&str]) {
    assert_eq!(f.row(id), (f.id(disk), rel.to_string(), false));
    let files = f.files(id);
    assert!(!files.is_empty(), "{rel} has no file");
    for (root, file) in files {
        assert_eq!(root, f.id(disk), "{file}");
        assert!(f.root(disk).join(&file).is_file(), "{file}");
    }
    assert_eq!(tags(f, id), own);
}

fn games(f: &Fx) -> i64 {
    f.db.conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap()
}

fn rename_fails(s: CopyStage, _: &Path) -> Option<io::Error> {
    (s == CopyStage::Rename).then(|| io::Error::other("bad sector"))
}

fn copy_fails(s: CopyStage, p: &Path) -> Option<io::Error> {
    if s == CopyStage::Verify && p.to_string_lossy().contains("Aurora") {
        return Some(io::Error::other("bad sector"));
    }
    across(s, p)
}

/// The move of the game failed and it never left. A file put at the
/// destination later, equal in name, size and time, is not it: the undo
/// says nothing about the game and its row stays with its file.
#[test]
fn undo_of_a_move_that_failed_takes_no_other_game() {
    for fault in [rename_fails as CopyFault, copy_fails] {
        for scanned in [true, false] {
            let (mut f, id) = tagged(
                &["A", "B"],
                &[("SNES/Aurora.sfc", &[1; 1000]), ("SNES/Zelda.sfc", &[9; 9])],
            );
            let zelda = f.game("A", "SNES/Zelda.sfc");
            let mut p = f.plan(&[&id, &zelda], "B").unwrap();
            let leg = p.legs.remove(0);
            let r = with_fault(fault, || f.apply(&leg, 100)).unwrap();
            assert!(r.failed > 0);
            open(&mut f, 101);
            put(&f, "B", "SNES/Aurora.sfc", &[2; 1000]);
            let other = scanned.then(|| {
                f.rescan("B", 104);
                let other = f.game("B", "SNES/Aurora.sfc");
                tag(&mut f, &other, "other");
                other
            });
            f.undo(110);
            scan(&mut f, 111, &["A", "B"]);
            check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
            check(&f, &zelda, "A", "SNES/Zelda.sfc", &[]);
            let there = f.game("B", "SNES/Aurora.sfc");
            assert_ne!(there, id);
            if let Some(other) = other {
                check(&f, &other, "B", "SNES/Aurora.sfc", &["other"]);
            }
            assert_eq!(games(&f), 3);
        }
    }
}

/// A folder whose rename failed is the same case.
#[test]
fn undo_of_a_folder_that_did_not_move_takes_no_other_game() {
    let (mut f, id) = tagged(
        &["A", "B"],
        &[("PS/N/N.cue", CUE), ("PS/N/N.bin", &[2; 2352])],
    );
    let mut p = f.plan(&[&id], "B").unwrap();
    let leg = p.legs.remove(0);
    with_fault(rename_fails, || f.apply(&leg, 100)).unwrap();
    open(&mut f, 101);
    put(&f, "B", "PS/N/N.cue", CUE);
    put(&f, "B", "PS/N/N.bin", &[3; 2352]);
    f.rescan("B", 104);
    let other = f.game("B", "PS/N/N.cue");
    tag(&mut f, &other, "other");
    f.undo(110);
    scan(&mut f, 111, &["A", "B"]);
    check(&f, &id, "A", "PS/N/N.cue", &["mine"]);
    check(&f, &other, "B", "PS/N/N.cue", &["other"]);
}

fn stays_behind(s: CopyStage, p: &Path) -> Option<io::Error> {
    if s == CopyStage::Delete {
        return Some(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    across(s, p)
}

/// The source could not be deleted, so both places have the game: undo
/// takes the copy away and the row goes back.
#[test]
fn undo_of_a_copy_whose_source_stayed_brings_the_row_back() {
    for files in [
        &[("SNES/Aurora.sfc", &[1u8; 1000] as &[u8])] as &[_],
        &[("PS/N.cue", CUE), ("PS/N.bin", &[2; 2352])],
        &[("PS/N/N.cue", CUE), ("PS/N/N.bin", &[2; 2352])],
    ] {
        let (mut f, id) = tagged(&["A", "B"], files);
        let before = tree(&f.root("A"));
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        with_fault(stays_behind, || f.apply(&leg, 100)).unwrap();
        open(&mut f, 101);
        with_fault(across, || f.undo(110));
        scan(&mut f, 111, &["A", "B"]);
        check(&f, &id, "A", files[0].0, &["mine"]);
        assert_eq!(tree(&f.root("A")), before);
        assert_eq!(tree(&f.root("B")), []);
        assert_eq!(games(&f), 1);
    }
}

/// The user deleted by hand the source Coverly could not: the copy is the
/// only one, and undo moves it back instead of deleting it.
#[test]
fn undo_never_deletes_the_only_copy_of_a_game() {
    for files in [
        &[("SNES/Aurora.sfc", &[1u8; 1000] as &[u8])] as &[_],
        &[("PS/N/N.cue", CUE), ("PS/N/N.bin", &[2; 2352])],
    ] {
        let (mut f, id) = tagged(&["A", "B"], files);
        let before = tree(&f.root("A"));
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        with_fault(stays_behind, || f.apply(&leg, 100)).unwrap();
        open(&mut f, 101);
        for (rel, _) in files {
            fs::remove_file(f.root("A").join(rel)).unwrap();
        }
        scan(&mut f, 105, &["A", "B"]);
        with_fault(across, || f.undo(110));
        scan(&mut f, 111, &["A", "B"]);
        assert_eq!(tree(&f.root("A")), before);
        check(&f, &id, "A", files[0].0, &["mine"]);
    }
}

/// The game came back, and before the library could say so its file was
/// deleted and another game put there: that one keeps its row and tags.
#[test]
fn a_game_that_came_back_and_was_replaced_takes_no_other() {
    for (cross, body) in [
        (false, &[2u8; 1500] as &[u8]),
        (true, &[2; 1500]),
        (false, &[2; 1000]),
        (true, &[2; 1000]),
    ] {
        let (mut f, id) = tagged(
            &["A", "B"],
            &[("SNES/Aurora.sfc", &[1; 1000]), ("SNES/Zelda.sfc", &[9; 9])],
        );
        let job = go(&mut f, &id, "B", 100);
        scan(&mut f, 101, &["A", "B"]);
        if cross {
            with_fault(across, || f.undo_job(&job));
        } else {
            f.undo_job(&job);
        }
        f.unplug("B");
        open(&mut f, 105);
        let at = f.root("A").join("SNES/Aurora.sfc");
        // Kept aside, so its number is not given to the next file.
        fs::rename(&at, f.base.join("aside")).unwrap();
        put(&f, "A", "SNES/Aurora.sfc", body);
        let now = i64::from(u32::MAX);
        scan(&mut f, now, &["A"]);
        let other = f.game("A", "SNES/Aurora.sfc");
        assert_ne!(other, id);
        tag(&mut f, &other, "other");
        f.plug("B");
        scan(&mut f, now + 10, &["A", "B"]);
        check(&f, &other, "A", "SNES/Aurora.sfc", &["other"]);
        assert_eq!(tags(&f, &id), ["mine"], "nothing said is lost");
        assert_eq!(f.row(&id).0, f.id("B"), "missing where it was");
    }
}

/// The same wait with nothing replaced: the game goes back.
#[test]
fn a_game_that_came_back_while_a_disk_was_away_follows() {
    for cross in [false, true] {
        let (mut f, id) = tagged(&["A", "B"], &[("SNES/Aurora.sfc", &[1; 1000])]);
        let job = go(&mut f, &id, "B", 100);
        scan(&mut f, 101, &["A", "B"]);
        if cross {
            with_fault(across, || f.undo_job(&job));
        } else {
            f.undo_job(&job);
        }
        f.unplug("B");
        scan(&mut f, i64::from(u32::MAX), &["A"]);
        f.plug("B");
        scan(&mut f, i64::from(u32::MAX) + 10, &["A", "B"]);
        check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
        assert_eq!(games(&f), 1);
    }
}

/// A to B to C, both undone before the library looks: it follows the game
/// all the way, with an early scan of A or not.
#[test]
fn a_chain_of_moves_undone_at_once_brings_the_row_back() {
    for cross in [false, true] {
        for settled in [true, false] {
            let (mut f, id) = tagged(&["A", "B", "C"], &[("SNES/Aurora.sfc", &[1; 1000])]);
            let first = go(&mut f, &id, "B", 100);
            scan(&mut f, 101, &["A", "B"]);
            let second = go(&mut f, &id, "C", 200);
            if settled {
                scan(&mut f, 201, &["B", "C"]);
            }
            for job in [&second, &first] {
                if cross {
                    with_fault(across, || f.undo_job(job));
                } else {
                    f.undo_job(job);
                }
            }
            for job in [&second, &first] {
                f.db.mark_undone(job, 300).unwrap();
            }
            scan(&mut f, 301, &["A", "B", "C"]);
            check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
            assert_eq!(games(&f), 1);
        }
    }
}

/// The same with the last disk away when the library looks: the older move
/// waits for the newer one.
#[test]
fn a_chain_undone_with_a_disk_away_waits_for_it() {
    let (mut f, id) = tagged(&["A", "B", "C"], &[("SNES/Aurora.sfc", &[1; 1000])]);
    let first = go(&mut f, &id, "B", 100);
    scan(&mut f, 101, &["A", "B"]);
    let second = go(&mut f, &id, "C", 200);
    scan(&mut f, 201, &["B", "C"]);
    f.undo_job(&second);
    f.unplug("C");
    f.undo_job(&first);
    scan(&mut f, 301, &["A", "B"]);
    f.plug("C");
    scan(&mut f, i64::from(u32::MAX), &["A", "B", "C"]);
    check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
}

/// A to B undone, then A to C, with nothing settled in between: the row
/// goes from B to C, not to whatever is at A by then.
#[test]
fn an_undone_move_and_a_new_one_end_at_the_new_place() {
    let (mut f, id) = tagged(&["A", "B", "C"], &[("SNES/Aurora.sfc", &[1; 1000])]);
    let first = go(&mut f, &id, "B", 100);
    scan(&mut f, 101, &["A", "B"]);
    f.undo_job(&first);
    f.settle(110);
    go(&mut f, &id, "C", 200);
    // As if the row had not followed the undo.
    let b = f.id("B");
    f.db.conn_mut()
        .execute_batch(&format!(
            "UPDATE games SET root_id = '{b}'; UPDATE files SET root_id = '{b}';
             UPDATE imports SET settled = 0;"
        ))
        .unwrap();
    put(&f, "A", "SNES/Aurora.sfc", &[2; 1000]);
    f.rescan("A", 205);
    let other = f.game("A", "SNES/Aurora.sfc");
    tag(&mut f, &other, "other");
    scan(&mut f, 210, &["A", "B", "C"]);
    check(&f, &id, "C", "SNES/Aurora.sfc", &["mine"]);
    check(&f, &other, "A", "SNES/Aurora.sfc", &["other"]);
}

/// The app died after the last file and before the library knew the job:
/// its undo is recorded all the same.
#[test]
fn undo_of_a_job_the_library_did_not_know_brings_the_row_back() {
    for opened in [true, false] {
        let (mut f, id) = tagged(&["A", "B"], &[("SNES/Aurora.sfc", &[1; 1000])]);
        let job = go(&mut f, &id, "B", 100);
        f.db.conn_mut()
            .execute(
                "UPDATE imports SET job_id = NULL, status = 'applying', finished_at = NULL",
                [],
            )
            .unwrap();
        if opened {
            scan(&mut f, 101, &["A", "B"]);
            check(&f, &id, "B", "SNES/Aurora.sfc", &["mine"]);
        }
        f.undo_job(&job);
        let _ = f.db.mark_undone(&job, 110).unwrap();
        scan(&mut f, 111, &["A", "B"]);
        check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
        let row = f.db.recent_imports(1).unwrap().remove(0);
        assert_eq!(row.job_id.as_deref(), Some(job.as_str()));
        assert_eq!(row.status.as_str(), "undone");
    }
}

fn dies_at_verify(s: CopyStage, p: &Path) -> Option<io::Error> {
    assert!(s != CopyStage::Verify, "killed");
    across(s, p)
}

/// A move that stopped halfway, and the game moved somewhere else: what is
/// left at the first destination is not the game.
#[test]
fn a_stopped_move_does_not_take_a_game_that_moved_elsewhere() {
    for dir in ["PS", "PS/N"] {
        for settled in [true, false] {
            let (cue, bin) = (format!("{dir}/N.cue"), format!("{dir}/N.bin"));
            let (mut f, id) = tagged(&["A", "B", "C"], &[(&cue, CUE), (&bin, &[2; 2352])]);
            let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
            killed(dies_at_verify, || {
                let _ = f.apply(&leg, 100);
            });
            open(&mut f, 101);
            go(&mut f, &id, "C", 120);
            if settled {
                open(&mut f, 121);
            }
            scan(&mut f, 122, &["A", "B", "C"]);
            check(&f, &id, "C", &cue, &["mine"]);
            assert_eq!(tree(&f.root("C")).len(), 2);
        }
    }
}

/// The same, moved by hand: nothing says where, and the row is not sent to
/// a file that does not exist.
#[test]
fn a_stopped_move_points_at_no_file_that_is_not_there() {
    let (mut f, id) = tagged(
        &["A", "B"],
        &[("PS/N/N.cue", CUE), ("PS/N/N.bin", &[2; 2352])],
    );
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    killed(dies_at_verify, || {
        let _ = f.apply(&leg, 100);
    });
    fs::remove_dir_all(f.root("A").join("PS/N")).unwrap();
    open(&mut f, 101);
    let (root, rel, _) = f.row(&id);
    assert!(
        root == f.id("A") || f.root("B").join(&rel).is_file(),
        "{rel} is not in B"
    );
}

fn dies_at_rename(s: CopyStage, _: &Path) -> Option<io::Error> {
    assert!(s != CopyStage::Rename, "killed");
    None
}

/// Killed between the journal line and the rename, and then a file equal
/// in name, size and time put at the destination: the game is still in A.
#[test]
fn a_rename_that_did_not_happen_leaves_the_game_where_it_is() {
    for scanned in [true, false] {
        let (mut f, id) = tagged(&["A", "B"], &[("SNES/Aurora.sfc", &[1; 1000])]);
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        killed(dies_at_rename, || {
            let _ = f.apply(&leg, 100);
        });
        open(&mut f, 101);
        put(&f, "B", "SNES/Aurora.sfc", &[2; 1000]);
        if scanned {
            f.rescan("B", 103);
        }
        scan(&mut f, 104, &["A", "B"]);
        check(&f, &id, "A", "SNES/Aurora.sfc", &["mine"]);
        assert_ne!(f.game("B", "SNES/Aurora.sfc"), id);
        assert_eq!(games(&f), 2);
    }
}

/// The game was played at its new place: undo leaves it whole there, and
/// says that it changed. A game is never away from its save.
#[test]
fn undo_leaves_a_played_game_with_its_save() {
    for cross in [false, true] {
        let (mut f, id) = tagged(
            &["A", "B"],
            &[
                ("SNES/Aurora.sfc", &[1; 1000]),
                ("SNES/Aurora.srm", &[3; 50]),
            ],
        );
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        let run = |f: &mut Fx| f.apply(&leg, 100).unwrap();
        let job = if cross {
            with_fault(across, || run(&mut f))
        } else {
            run(&mut f)
        }
        .job
        .unwrap();
        scan(&mut f, 101, &["A", "B"]);
        fs::write(f.root("B").join("SNES/Aurora.srm"), [4; 50]).unwrap();
        let there = tree(&f.root("B"));
        let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
        let report = coverly_core::write::undo_job_with(&f.data(), &job, &trash).unwrap();
        f.db.mark_undone(&job, 110).unwrap();
        assert_eq!(report.skipped_modified.len(), 2, "{report:?}");
        assert_eq!(report.skipped_occupied.len(), 0, "{report:?}");
        scan(&mut f, 111, &["A", "B"]);
        assert_eq!(tree(&f.root("B")), there);
        assert_eq!(tree(&f.root("A")), []);
        check(&f, &id, "B", "SNES/Aurora.sfc", &["mine"]);
    }
}

/// The library read the source that could not be deleted as another game:
/// it is the same file, so what was said about it stays with the game.
#[test]
fn a_source_that_stayed_and_was_read_again_is_the_same_game() {
    let (mut f, id) = tagged(&["A", "B"], &[("SNES/Aurora.sfc", &[1; 1000])]);
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    with_fault(stays_behind, || f.apply(&leg, 100)).unwrap();
    scan(&mut f, 101, &["A", "B"]);
    let again = f.game("A", "SNES/Aurora.sfc");
    assert_ne!(again, id);
    tag(&mut f, &again, "again");
    with_fault(across, || f.undo(110));
    scan(&mut f, 111, &["A", "B"]);
    check(&f, &id, "A", "SNES/Aurora.sfc", &["again", "mine"]);
    assert_eq!(games(&f), 1);
}

/// Stopped with the game moved and its save not yet, over the place of a
/// game deleted long ago: the row follows its file, and the old one keeps
/// what was said about it, aside.
#[test]
fn a_move_that_stopped_after_the_main_file_takes_the_row() {
    fn dies_at_the_save(s: CopyStage, p: &Path) -> Option<io::Error> {
        let save = p.to_string_lossy().contains(".srm");
        assert!(!(save && s == CopyStage::Verify), "killed");
        across(s, p)
    }
    let mut f = fx(&["A", "B"]);
    put(&f, "B", "SNES/Aurora.sfc", &[2; 1000]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    put(&f, "A", "SNES/Aurora.srm", &[3; 50]);
    f.rescan("B", 10);
    let old = f.game("B", "SNES/Aurora.sfc");
    tag(&mut f, &old, "old");
    fs::remove_file(f.root("B").join("SNES/Aurora.sfc")).unwrap();
    f.rescan("B", 11);
    f.rescan("A", 12);
    let id = f.game("A", "SNES/Aurora.sfc");
    tag(&mut f, &id, "mine");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    killed(dies_at_the_save, || {
        let _ = f.apply(&leg, 100);
    });
    scan(&mut f, 101, &["A", "B"]);
    check(&f, &id, "B", "SNES/Aurora.sfc", &["mine"]);
    assert_eq!(tags(&f, &old), ["old"]);
    assert!(f.row(&old).2, "missing, not deleted");
}
