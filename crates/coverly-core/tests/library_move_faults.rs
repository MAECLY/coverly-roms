//! Moves between locations where something goes wrong halfway: a disk that
//! leaves, a full one, a sector that cannot be read, the app killed. Every
//! case is one that a random test of moves found.

mod move_fx;

use std::cell::RefCell;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use coverly_core::library::import::resumable_job;
use coverly_core::organize::ItemStatus;
use coverly_core::progress::PauseKind;
use coverly_core::write::trash::FakeTrash;
use coverly_core::write::{
    later_jobs, set_copy_fault, set_volume_hook, undo_job_with, undo_jobs_until_error, CopyFault,
    CopyStage, UndoReport, WriteError,
};
use move_fx::{across, fx, tree, Fx};

const CUE: &[u8] = b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
const FOLDER: &[(&str, &[u8])] = &[
    ("PS/N/N.bin", &[2; 2352]),
    ("PS/N/N.cue", CUE),
    ("PS/N/N.srm", &[3; 50]),
];

thread_local! {
    /// The disk that leaves at the next fault, and where it goes.
    static LEAVES: RefCell<Option<(PathBuf, PathBuf)>> = const { RefCell::new(None) };
    /// The root whose disk is another one from now on.
    static SWAPPED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn with_fault<T>(fault: CopyFault, run: impl FnOnce() -> T) -> std::thread::Result<T> {
    set_copy_fault(Some(fault));
    let out = catch_unwind(AssertUnwindSafe(run));
    set_copy_fault(None);
    out
}

fn tag(f: &mut Fx, id: &str, name: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT INTO tags VALUES ('{name}','{lib}','{name}','{name}',1,1);
             INSERT INTO game_tags VALUES ('{id}','{name}',1);"
        ))
        .unwrap();
}

fn tags_at(f: &Fx, disk: &str, rel: &str) -> Vec<String> {
    let id = f.game(disk, rel);
    let mut q =
        f.db.conn()
            .prepare("SELECT tag_id FROM game_tags WHERE game_id = ?1 ORDER BY 1")
            .unwrap();
    let tags = q.query_map([&id], |r| r.get(0)).unwrap();
    tags.collect::<Result<_, _>>().unwrap()
}

/// One game of `files` in A, tagged `mine`.
fn tagged(disks: &[&str], files: &[(&str, &[u8])], main: &str) -> (Fx, String) {
    let mut f = fx(disks);
    for (rel, body) in files {
        f.put("A", rel, body);
    }
    f.rescan("A", 10);
    let id = f.game("A", main);
    tag(&mut f, &id, "mine");
    (f, id)
}

/// What the app does when it opens, then a scan of `disks`.
fn open_and_scan(f: &mut Fx, now: i64, disks: &[&str]) {
    let data = f.data();
    f.db.settle_interrupted(&|i, j| resumable_job(&data, i, j))
        .unwrap();
    f.settle(now);
    for d in disks {
        f.rescan(d, now + 1);
    }
}

fn names(f: &Fx, disk: &str) -> Vec<String> {
    tree(&f.root(disk)).into_iter().map(|t| t.0).collect()
}

/// `path` with a date that other files have too.
fn dated(path: PathBuf) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

fn moved(f: &mut Fx, id: &str, to: &str, now: i64) -> String {
    let mut plan = f.plan(&[id], to).unwrap();
    assert_eq!(plan.refused, []);
    let leg = plan.legs.remove(0);
    let report = with_fault(across, || f.apply(&leg, now)).unwrap().unwrap();
    open_and_scan(f, now + 1, &["A", "B", "C"]);
    report.job.unwrap()
}

fn undone(f: &mut Fx, jobs: &[String], now: i64) -> Vec<UndoReport> {
    let trash = FakeTrash::new(f.base.join("trash"));
    let (reports, stop) =
        with_fault(across, || undo_jobs_until_error(&f.data(), jobs, &trash)).unwrap();
    assert!(stop.is_none(), "{stop:?}");
    for r in &reports {
        f.db.mark_undone(&r.job, now).unwrap();
    }
    open_and_scan(f, now + 1, &["A", "B", "C"]);
    reports
}

fn at(stage: CopyStage, path: &Path, ext: &str) -> bool {
    stage == CopyStage::Verify && path.to_string_lossy().ends_with(ext)
}

/// The disk of [`LEAVES`] goes while the save is copied.
fn leaves_at_the_save(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".srm") {
        if let Some((from, to)) = LEAVES.with(|l| l.borrow_mut().take()) {
            std::fs::rename(from, to).unwrap();
        }
        // ENXIO: device not configured.
        return Some(io::Error::from_raw_os_error(6));
    }
    across(stage, path)
}

fn b_leaves(f: &Fx) {
    LEAVES.with(|l| *l.borrow_mut() = Some((f.base.join("B"), f.base.join("B-away"))));
}

/// A folder of three files whose disk leaves at the third, and the rest
/// of the move once it is back.
fn unplugged_and_resumed() -> (Fx, String) {
    let (mut f, id) = tagged(&["A", "B"], FOLDER, "PS/N/N.cue");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    b_leaves(&f);
    let r = with_fault(leaves_at_the_save, || f.apply(&leg, 100))
        .unwrap()
        .unwrap();
    assert_eq!(r.paused, Some(PauseKind::Volume));
    f.fake.unmount(&f.base.join("B"));
    f.settle(101);
    f.plug("B");
    let r = with_fault(across, || f.resume(110)).unwrap();
    assert_eq!((r.moved, r.failed), (1, 0));
    (f, id)
}

/// What could not be deleted because the disk was gone is still there: the
/// journal must not say that it was rolled back.
#[test]
fn a_disk_that_leaves_and_comes_back_keeps_the_tags() {
    let (mut f, _) = unplugged_and_resumed();
    open_and_scan(&mut f, 111, &["A", "B"]);
    assert_eq!(names(&f, "A"), Vec::<String>::new());
    assert_eq!(tags_at(&f, "B", "PS/N/N.cue"), ["mine"]);
}

#[test]
fn the_undo_after_an_unplug_takes_everything_back() {
    let (mut f, _) = unplugged_and_resumed();
    let job = f.db.recent_imports(1).unwrap().remove(0).job_id.unwrap();
    let trash = FakeTrash::new(f.base.join("trash"));
    let (_, stop) = with_fault(across, || {
        undo_jobs_until_error(&f.data(), std::slice::from_ref(&job), &trash)
    })
    .unwrap();
    assert!(stop.is_none());
    f.db.mark_undone(&job, 120).unwrap();
    open_and_scan(&mut f, 121, &["A", "B"]);
    assert_eq!(names(&f, "B"), Vec::<String>::new());
    assert_eq!(names(&f, "A").len(), 3);
    assert_eq!(tags_at(&f, "A", "PS/N/N.cue"), ["mine"]);
}

fn full_at_the_save(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".srm") {
        return Some(io::Error::from(io::ErrorKind::StorageFull));
    }
    across(stage, path)
}

fn full_at_the_cue(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".cue") {
        return Some(io::Error::from(io::ErrorKind::StorageFull));
    }
    across(stage, path)
}

fn dies_at_the_save(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".srm") {
        panic!("killed");
    }
    across(stage, path)
}

/// B is full, or the app dies, halfway; the person sends the game to C.
#[test]
fn a_move_stopped_halfway_then_sent_to_another_disk_keeps_the_tags() {
    for fault in [
        full_at_the_cue as CopyFault,
        full_at_the_save,
        dies_at_the_save,
    ] {
        let (mut f, id) = tagged(&["A", "B", "C"], FOLDER, "PS/N/N.cue");
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        let _ = with_fault(fault, || f.apply(&leg, 100));
        open_and_scan(&mut f, 101, &["A", "B"]);
        moved(&mut f, &id, "C", 120);
        assert_eq!(names(&f, "C").len(), 3);
        assert_eq!(tags_at(&f, "C", "PS/N/N.cue"), ["mine"]);
        assert_eq!(f.row(&id).0, f.id("C"));
    }
}

fn zelda_cannot_come_back(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let text = path.to_string_lossy();
    if stage == CopyStage::Rename && text.ends_with("Zelda.sfc") && path.iter().any(|c| c == "B") {
        return Some(io::Error::other("bad sector"));
    }
    across(stage, path)
}

/// A to B (two games), one of them on to C; both moves undone at once, and
/// the second undo stops at the other game. Then it is undone again.
#[test]
fn a_chain_undone_in_two_goes_keeps_the_tags() {
    let (mut f, id) = tagged(
        &["A", "B", "C"],
        &[
            ("SNES/Aurora.sfc", &[1; 1000]),
            ("SNES/Zelda.sfc", &[9; 900]),
        ],
        "SNES/Aurora.sfc",
    );
    let zelda = f.game("A", "SNES/Zelda.sfc");
    let leg = f.plan(&[&zelda, &id], "B").unwrap().legs.remove(0);
    let report = with_fault(across, || f.apply(&leg, 100)).unwrap().unwrap();
    let one = report.job.unwrap();
    open_and_scan(&mut f, 101, &["A", "B"]);
    let two = moved(&mut f, &id, "C", 120);

    let trash = FakeTrash::new(f.base.join("trash"));
    let (reports, stop) = with_fault(zelda_cannot_come_back, || {
        undo_jobs_until_error(&f.data(), &[one.clone(), two.clone()], &trash)
    })
    .unwrap();
    assert!(stop.is_some() && reports.len() == 1);
    f.db.unsettle_move(&one).unwrap();
    open_and_scan(&mut f, 130, &[]);
    f.db.mark_undone(&two, 131).unwrap();
    open_and_scan(&mut f, 131, &["A", "B", "C"]);
    assert_eq!(tags_at(&f, "A", "SNES/Aurora.sfc"), ["mine"]);

    undone(&mut f, &[one], 140);
    assert_eq!(names(&f, "A"), ["SNES/Aurora.sfc", "SNES/Zelda.sfc"]);
    assert_eq!(tags_at(&f, "A", "SNES/Aurora.sfc"), ["mine"]);
}

fn unreadable_bin(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".bin") {
        return Some(io::Error::other("bad sector"));
    }
    across(stage, path)
}

/// A disc goes with all its tracks or stays with all of them, also when
/// the ones already moved have to cross disks to come back.
#[test]
fn a_disc_with_a_track_that_cannot_be_read_stays_whole() {
    let (mut f, id) = tagged(
        &["A", "B"],
        &[("PS/N.cue", CUE), ("PS/N.bin", &[2; 2352])],
        "PS/N.cue",
    );
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    let r = with_fault(unreadable_bin, || f.apply(&leg, 100))
        .unwrap()
        .unwrap();
    assert_eq!((r.moved, r.failed), (0, 1));
    open_and_scan(&mut f, 101, &["A", "B"]);
    assert_eq!(names(&f, "A"), ["PS/N.bin", "PS/N.cue"]);
    assert_eq!(names(&f, "B"), Vec::<String>::new());
    assert_eq!(tags_at(&f, "A", "PS/N.cue"), ["mine"]);
}

fn unreadable_save(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".srm") {
        return Some(io::Error::other("bad sector"));
    }
    across(stage, path)
}

/// The game goes and its save cannot be read: the report says which file
/// stayed.
#[test]
fn a_save_that_cannot_follow_is_reported() {
    let (mut f, id) = tagged(
        &["A", "B"],
        &[("SNES/N.sfc", &[1; 1000]), ("SNES/N.srm", &[2; 50])],
        "SNES/N.sfc",
    );
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    let r = with_fault(unreadable_save, || f.apply(&leg, 100))
        .unwrap()
        .unwrap();
    assert!(matches!(r.items[0].status, ItemStatus::Moved));
    assert_eq!(
        r.items[0].companions_left,
        [f.root("A").join("SNES/N.srm")],
        "{:?}",
        r.items
    );
    assert_eq!(names(&f, "A"), ["SNES/N.srm"]);
}

/// The destination leaves between a game and its save; a game that nobody
/// has read yet, of the same size and date, is in the source.
#[test]
fn a_game_that_waits_does_not_give_its_tags_to_another() {
    let mut f = fx(&["A", "B"]);
    dated(f.put("A", "SNES/N.sfc", &[1; 1000]));
    f.put("A", "SNES/N.srm", &[1; 50]);
    f.rescan("A", 10);
    let id = f.game("A", "SNES/N.sfc");
    tag(&mut f, &id, "mine");
    dated(f.put("A", "SNES/New.sfc", &[2; 1000]));
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    b_leaves(&f);
    let r = with_fault(leaves_at_the_save, || f.apply(&leg, 100))
        .unwrap()
        .unwrap();
    assert!(r.paused.is_some());
    f.fake.unmount(&f.base.join("B"));
    open_and_scan(&mut f, 101, &["A"]);
    f.plug("B");
    with_fault(across, || f.resume(110)).unwrap();
    open_and_scan(&mut f, 111, &["A", "B"]);
    assert_eq!(tags_at(&f, "B", "SNES/N.sfc"), ["mine"]);
    assert_eq!(tags_at(&f, "A", "SNES/New.sfc"), Vec::<String>::new());
}

/// Two disks have a game of the same name. Nothing fails and no two files
/// are alike; the undo takes the later moves with it.
#[test]
fn an_undo_with_later_ones_and_one_name_on_two_disks_keeps_the_tags() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("B", "SNES/Night.sfc", &[1; 1000]);
    f.put("C", "SNES/Night.sfc", &[2; 1200]);
    f.put("C", "SNES/Other.sfc", &[3; 900]);
    open_and_scan(&mut f, 10, &["A", "B", "C"]);
    let x = f.game("B", "SNES/Night.sfc");
    let y = f.game("C", "SNES/Night.sfc");
    let other = f.game("C", "SNES/Other.sfc");
    for (id, name) in [(&x, "x"), (&y, "y"), (&other, "other")] {
        tag(&mut f, id, name);
    }
    let one = moved(&mut f, &other, "B", 100);
    moved(&mut f, &x, "A", 200);
    moved(&mut f, &y, "B", 300);
    let mut jobs: Vec<String> = later_jobs(&f.data(), &one)
        .unwrap()
        .into_iter()
        .map(|j| j.job)
        .collect();
    jobs.push(one);
    undone(&mut f, &jobs, 400);
    assert_eq!(tags_at(&f, "B", "SNES/Night.sfc"), ["x"]);
    assert_eq!(tags_at(&f, "C", "SNES/Night.sfc"), ["y"]);
    assert_eq!(tags_at(&f, "C", "SNES/Other.sfc"), ["other"]);
}

/// C to A, A to B; then another game of the same name, size and date in A.
/// The undo of both knows its files by their bytes.
#[test]
fn an_undo_does_not_take_a_twin() {
    let mut f = fx(&["A", "B", "C"]);
    dated(f.put("C", "SNES/N.sfc", &[1; 1000]));
    open_and_scan(&mut f, 10, &["A", "B", "C"]);
    let id = f.game("C", "SNES/N.sfc");
    let one = moved(&mut f, &id, "A", 100);
    let two = moved(&mut f, &id, "B", 200);
    dated(f.put("A", "SNES/N.sfc", &[2; 1000]));
    open_and_scan(&mut f, 300, &["A"]);
    let twin = f.game("A", "SNES/N.sfc");
    tag(&mut f, &twin, "twin");
    undone(&mut f, &[one, two], 400);
    assert_eq!(
        tree(&f.root("A")),
        [("SNES/N.sfc".to_string(), vec![2; 1000])]
    );
    assert_eq!(tags_at(&f, "A", "SNES/N.sfc"), ["twin"]);
}

/// A first move cut twice, the game moved on and back since, and a twin
/// where the first one was going: finishing it gives the twin nothing.
#[test]
fn an_old_move_finished_late_does_not_tag_a_twin() {
    let (mut f, id) = tagged(
        &["A", "B"],
        &[("SNES/N.sfc", &[1; 1000]), ("SNES/N.srm", &[2; 50])],
        "SNES/N.sfc",
    );
    dated(f.root("A").join("SNES/N.sfc"));
    f.rescan("A", 11);
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    let _ = with_fault(dies_at_the_save, || f.apply(&leg, 100));
    // The person takes it back by hand, and B gets another game.
    let went = f.root("B").join("SNES/N.sfc");
    std::fs::copy(&went, f.root("A").join("SNES/N.sfc")).unwrap();
    dated(f.root("A").join("SNES/N.sfc"));
    dated(f.put("B", "SNES/N.sfc", &[7; 1000]));
    open_and_scan(&mut f, 101, &["A", "B"]);
    let _ = with_fault(across, || f.resume(110)).unwrap();
    open_and_scan(&mut f, 111, &["A", "B"]);
    assert_eq!(tags_at(&f, "B", "SNES/N.sfc"), Vec::<String>::new());
    assert_eq!(tags_at(&f, "A", "SNES/N.sfc"), ["mine"]);
}

fn another_disk_under(path: &Path) -> Option<u64> {
    SWAPPED.with(|s| {
        let gone = s.borrow().as_ref().is_some_and(|r| path.starts_with(r));
        Some(if gone { 99 } else { 7 })
    })
}

/// The disk leaves and its folder stays, empty, on the system disk.
fn leaves_its_folder(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if at(stage, path, ".cue") {
        if let Some((from, to)) = LEAVES.with(|l| l.borrow_mut().take()) {
            std::fs::rename(&from, to).unwrap();
            std::fs::create_dir_all(from.join("R")).unwrap();
            SWAPPED.with(|s| *s.borrow_mut() = Some(from));
        }
    }
    across(stage, path)
}

/// Nothing is written to the disk below a mount folder that was left
/// behind, and no original goes for a copy made there.
#[test]
fn a_mount_folder_left_behind_is_not_the_disk() {
    let (mut f, id) = tagged(&["A", "B"], FOLDER, "PS/N/N.cue");
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    b_leaves(&f);
    set_volume_hook(Some(another_disk_under));
    let r = with_fault(leaves_its_folder, || f.apply(&leg, 100));
    set_volume_hook(None);
    let r = r.unwrap().unwrap();
    assert_eq!(r.paused, Some(PauseKind::Volume));
    assert_eq!(names(&f, "A").len(), 3, "an original went");
    assert_eq!(names(&f, "B"), Vec::<String>::new());
}

/// The app is killed after an undo took a game back on one volume, and
/// another game of its size and date takes the place it left.
#[test]
fn another_game_where_an_undo_was_killed_gets_no_tags() {
    let (mut f, id) = tagged(&["A", "B"], FOLDER, "PS/N/N.cue");
    dated(f.root("A").join("PS/N/N.cue"));
    f.rescan("A", 11);
    let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
    f.apply(&leg, 100).unwrap();
    open_and_scan(&mut f, 101, &["A", "B"]);
    let job = f.db.recent_imports(1).unwrap().remove(0).job_id.unwrap();
    f.undo_job(&job);
    // Killed right after the rename: nothing after its line was written.
    let jobs = f.data().join("jobs");
    std::fs::rename(
        jobs.join(format!("{job}.undone.jsonl")),
        jobs.join(format!("{job}.jsonl")),
    )
    .unwrap();
    let log = jobs.join(format!("{job}.returned.jsonl"));
    let text = std::fs::read_to_string(&log).unwrap();
    let end = text.find("\"moving\"").unwrap();
    let end = end + text[end..].find('\n').unwrap() + 1;
    std::fs::write(&log, &text[..end]).unwrap();
    for (rel, body) in FOLDER {
        f.put("B", rel, body);
    }
    dated(f.root("B").join("PS/N/N.cue"));
    open_and_scan(&mut f, 200, &["A", "B"]);
    assert_eq!(tags_at(&f, "A", "PS/N/N.cue"), ["mine"]);
    assert_eq!(tags_at(&f, "B", "PS/N/N.cue"), Vec::<String>::new());
}

/// The exFAT of macOS deletes a file only under the spelling it was first
/// opened with: a move and its undo delete it all the same.
#[cfg(target_os = "macos")]
#[test]
fn a_game_with_an_accent_goes_and_comes_back() {
    use coverly_core::write::set_remove_fault;
    use unicode_normalization::UnicodeNormalization;
    fn only_decomposed(path: &Path) -> Option<io::Error> {
        let name = path.file_name()?.to_str()?;
        (name.nfd().collect::<String>() != name).then(|| io::Error::from(io::ErrorKind::NotFound))
    }
    let files: &[(&str, &[u8])] = &[
        ("GBA/Pok\u{e9}mon.gba", &[1; 90]),
        ("GBA/Pok\u{e9}mon.sav", &[2; 40]),
    ];
    let (mut f, id) = tagged(&["A", "B", "C"], files, "GBA/Pok\u{e9}mon.gba");
    let before = tree(&f.root("A"));
    set_remove_fault(Some(only_decomposed));
    let job = moved(&mut f, &id, "B", 20);
    let (left, there) = (names(&f, "A"), names(&f, "B").len());
    let trash = FakeTrash::new(f.base.join("trash"));
    let undo = with_fault(across, || {
        undo_jobs_until_error(&f.data(), std::slice::from_ref(&job), &trash)
    });
    set_remove_fault(None);
    assert_eq!((left, there), (Vec::<String>::new(), 2));
    let (_, stop) = undo.unwrap();
    assert!(stop.is_none(), "{stop:?}");
    assert_eq!(tree(&f.root("A")), before);
    assert_eq!(names(&f, "B"), Vec::<String>::new());
}

fn zeldas_save_cannot_come_back(stage: CopyStage, path: &Path) -> Option<io::Error> {
    let there = path.iter().any(|c| c == "B");
    if stage == CopyStage::Rename && there && path.ends_with("Zelda.srm") {
        return Some(io::Error::from(io::ErrorKind::NotFound));
    }
    across(stage, path)
}

/// One file cannot go back: its game waits, whole, where the move put it,
/// the others go back with what is said of them, and the next undo ends it.
#[test]
fn a_file_that_cannot_come_back_keeps_only_its_game() {
    let (mut f, id) = tagged(
        &["A", "B", "C"],
        &[
            ("SNES/Aurora.sfc", &[1; 1000]),
            ("SNES/Zelda.sfc", &[9; 900]),
            ("SNES/Zelda.srm", &[7; 90]),
        ],
        "SNES/Aurora.sfc",
    );
    let zelda = f.game("A", "SNES/Zelda.sfc");
    tag(&mut f, &zelda, "his");
    let before = tree(&f.root("A"));
    let leg = f.plan(&[&zelda, &id], "B").unwrap().legs.remove(0);
    let report = with_fault(across, || f.apply(&leg, 100)).unwrap().unwrap();
    let job = report.job.unwrap();
    open_and_scan(&mut f, 101, &["A", "B"]);

    let trash = FakeTrash::new(f.base.join("trash"));
    let (reports, stop) = with_fault(zeldas_save_cannot_come_back, || {
        undo_jobs_until_error(&f.data(), std::slice::from_ref(&job), &trash)
    })
    .unwrap();
    assert!(reports.is_empty());
    let Some(WriteError::Unfinished { left, .. }) = &stop else {
        panic!("{stop:?}");
    };
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].0.ends_with("Zelda.srm"));
    assert_eq!(names(&f, "A"), ["SNES/Aurora.sfc"]);
    assert_eq!(names(&f, "B"), ["SNES/Zelda.sfc", "SNES/Zelda.srm"]);
    f.db.unsettle_move(&job).unwrap();
    open_and_scan(&mut f, 130, &["A", "B"]);
    assert_eq!(tags_at(&f, "A", "SNES/Aurora.sfc"), ["mine"]);
    assert_eq!(tags_at(&f, "B", "SNES/Zelda.sfc"), ["his"]);

    undone(&mut f, &[job], 140);
    assert_eq!(tree(&f.root("A")), before);
    assert_eq!(tags_at(&f, "A", "SNES/Aurora.sfc"), ["mine"]);
    assert_eq!(tags_at(&f, "A", "SNES/Zelda.sfc"), ["his"]);
}

/// Before anything goes back the undo compares a file with the one that has
/// its old place: one that cannot be read there keeps only its game.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_compared_keeps_only_its_game() {
    use std::os::unix::fs::PermissionsExt;
    let (mut f, id) = tagged(
        &["A", "B", "C"],
        &[
            ("SNES/Aurora.sfc", &[1; 1000]),
            ("SNES/Zelda.sfc", &[9; 900]),
        ],
        "SNES/Aurora.sfc",
    );
    let zelda = f.game("A", "SNES/Zelda.sfc");
    let leg = f.plan(&[&zelda, &id], "B").unwrap().legs.remove(0);
    let report = with_fault(across, || f.apply(&leg, 100)).unwrap().unwrap();
    let job = report.job.unwrap();
    open_and_scan(&mut f, 101, &["A", "B"]);
    let taken = f.put("A", "SNES/Zelda.sfc", &[4; 900]);
    let there = f.root("B").join("SNES/Zelda.sfc");
    // A disk that takes no writes would stop it all; this is one file.
    let mode = |m| std::fs::set_permissions(&there, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&there).is_ok() {
        return; // root reads everything
    }
    let trash = FakeTrash::new(f.base.join("trash"));
    let undo = with_fault(across, || {
        undo_jobs_until_error(&f.data(), std::slice::from_ref(&job), &trash)
    });
    mode(0o644);
    let (_, stop) = undo.unwrap();
    assert!(f.root("A").join("SNES/Aurora.sfc").is_file(), "{stop:?}");
    assert_eq!(std::fs::read(&taken).unwrap(), [4; 900]);
    assert_eq!(std::fs::read(&there).unwrap(), [9; 900]);
}

thread_local! {
    /// The name of the original whose disk leaves as it is deleted.
    static LAST: RefCell<&'static str> = const { RefCell::new("") };
}

fn leaves_at_the_deletion(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if stage == CopyStage::Delete && path.ends_with(LAST.with(|l| *l.borrow())) {
        if let Some((from, to)) = LEAVES.with(|l| l.borrow_mut().take()) {
            std::fs::rename(from, to).unwrap();
            return Some(io::Error::from(io::ErrorKind::NotFound));
        }
    }
    across(stage, path)
}

/// The disk a game leaves is pulled between the copy of a file and the
/// deletion of its original: the move waits, and ends with one of each.
#[test]
fn a_disk_pulled_at_the_last_deletion_pauses_the_move() {
    const LOOSE: &[(&str, &[u8])] = &[("GBA/Mario.gba", &[1; 90]), ("GBA/Mario.sav", &[2; 40])];
    const DISC: &[(&str, &[u8])] = &[("PS/N.bin", &[2; 2352]), ("PS/N.cue", CUE)];
    for (files, main, last) in [
        (LOOSE, "GBA/Mario.gba", "Mario.gba"),
        (LOOSE, "GBA/Mario.gba", "Mario.sav"),
        (DISC, "PS/N.cue", "N.bin"),
        (DISC, "PS/N.cue", "N.cue"),
        (FOLDER, "PS/N/N.cue", "N.bin"),
        (FOLDER, "PS/N/N.cue", "N.cue"),
        (FOLDER, "PS/N/N.cue", "N.srm"),
    ] {
        let (mut f, id) = tagged(&["A", "B", "C"], files, main);
        let before = tree(&f.root("A"));
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        LAST.with(|l| *l.borrow_mut() = last);
        LEAVES.with(|l| *l.borrow_mut() = Some((f.base.join("A"), f.base.join("A-away"))));
        let report = with_fault(leaves_at_the_deletion, || f.apply(&leg, 100));
        let report = report.unwrap().unwrap();
        assert!(report.paused.is_some(), "{last}: {report:?}");
        assert!(report.resumable_items.len() == 1, "{last}: {report:?}");
        std::fs::rename(f.base.join("A-away"), f.base.join("A")).unwrap();
        let job = report.job.unwrap();
        let report = with_fault(across, || f.resume(105)).unwrap();
        assert!(report.paused.is_none(), "{last}: {report:?}");
        assert_eq!(names(&f, "A"), Vec::<String>::new(), "{last}: {report:?}");
        assert_eq!(names(&f, "B").len(), files.len(), "{last}: {report:?}");
        open_and_scan(&mut f, 110, &["A", "B"]);
        assert_eq!(tags_at(&f, "B", main), ["mine"], "{last}");
        undone(&mut f, &[job], 120);
        assert_eq!(tree(&f.root("A")), before, "{last}");
        assert_eq!(names(&f, "B"), Vec::<String>::new(), "{last}");
    }
}

/// The same while the move is undone: the disk the game goes back from is
/// pulled right as the copy there is deleted. The undo stops, and once the
/// disk is back it ends with the game whole at its place and nowhere else.
#[test]
fn a_disk_pulled_at_the_last_deletion_of_an_undo_is_finished_later() {
    const LOOSE: &[(&str, &[u8])] = &[("GBA/Mario.gba", &[1; 90]), ("GBA/Mario.sav", &[2; 40])];
    for (files, main, last) in [
        (LOOSE, "GBA/Mario.gba", "Mario.gba"),
        (LOOSE, "GBA/Mario.gba", "Mario.sav"),
        (FOLDER, "PS/N/N.cue", "N.bin"),
        (FOLDER, "PS/N/N.cue", "N.cue"),
        (FOLDER, "PS/N/N.cue", "N.srm"),
    ] {
        let (mut f, id) = tagged(&["A", "B", "C"], files, main);
        let before = tree(&f.root("A"));
        let leg = f.plan(&[&id], "B").unwrap().legs.remove(0);
        let report = with_fault(across, || f.apply(&leg, 100));
        let job = report.unwrap().unwrap().job.unwrap();
        LAST.with(|l| *l.borrow_mut() = last);
        LEAVES.with(|l| *l.borrow_mut() = Some((f.base.join("B"), f.base.join("B-away"))));
        let stopped = with_fault(leaves_at_the_deletion, || {
            undo_job_with(&f.data(), &job, &FakeTrash::new(f.base.join("trash")))
        });
        assert!(LEAVES.with(|l| l.borrow().is_none()), "{last}: not pulled");
        std::fs::rename(f.base.join("B-away"), f.base.join("B")).unwrap();
        let stopped = stopped.unwrap();
        assert!(stopped.is_err(), "{last}: {stopped:?}");
        undone(&mut f, &[job], 120);
        assert_eq!(tree(&f.root("A")), before, "{last}");
        assert_eq!(names(&f, "B"), Vec::<String>::new(), "{last}");
    }
}

thread_local! {
    /// The save that a game starts to write once «Zelda» goes back, and
    /// whether the game keeps it open.
    static PLAYED: RefCell<Option<(PathBuf, bool)>> = const { RefCell::new(None) };
    static HELD: RefCell<Option<std::fs::File>> = const { RefCell::new(None) };
}

fn aurora_starts_when_zelda_goes(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if path.to_string_lossy().contains("Zelda") {
        if let Some((save, stays_open)) = PLAYED.with(|p| p.borrow_mut().take()) {
            if stays_open {
                let file = std::fs::File::options().write(true).open(save).unwrap();
                HELD.with(|h| *h.borrow_mut() = Some(file));
            } else {
                std::fs::write(save, b"played").unwrap();
            }
        }
    }
    across(stage, path)
}

/// Several games go back, and one that waits for its turn is started: it
/// stays whole where it is played.
#[test]
fn a_game_started_before_its_turn_stays_whole() {
    for (folder, stays_open, first_save) in [
        (false, false, false),
        (false, true, false),
        (false, false, true),
        (true, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let mut f = fx(&["A", "B", "C"]);
        let at = |game: &str, ext: &str| match folder {
            true => format!("GBA/{game}/{game}.{ext}"),
            false => format!("GBA/{game}.{ext}"),
        };
        for (n, game) in ["Aurora", "Zelda"].into_iter().enumerate() {
            f.put("A", &at(game, "gba"), &[n as u8 + 1; 900]);
            if game == "Zelda" || !first_save {
                f.put("A", &at(game, "sav"), &[n as u8 + 5; 90]);
            }
        }
        f.rescan("A", 10);
        let ids = ["Aurora", "Zelda"].map(|game| f.game("A", &at(game, "gba")));
        tag(&mut f, &ids[0], "mine");
        let leg = f.plan(&[&ids[0], &ids[1]], "B").unwrap().legs.remove(0);
        let report = with_fault(across, || f.apply(&leg, 100));
        let job = report.unwrap().unwrap().job.unwrap();
        open_and_scan(&mut f, 101, &["A", "B"]);

        let save = f.root("B").join(at("Aurora", "sav"));
        PLAYED.with(|p| *p.borrow_mut() = Some((save, stays_open)));
        let trash = FakeTrash::new(f.base.join("trash"));
        let undone = with_fault(aurora_starts_when_zelda_goes, || {
            undo_job_with(&f.data(), &job, &trash)
        });
        HELD.with(|h| h.borrow_mut().take());
        assert!(PLAYED.with(|p| p.borrow().is_none()));
        let what = format!("{folder} {stays_open} {first_save}: {undone:?}");
        assert_eq!(names(&f, "A").len(), 2, "{what}");
        let here = [at("Aurora", "gba"), at("Aurora", "sav")];
        assert_eq!(names(&f, "B"), here, "{what}");
        open_and_scan(&mut f, 130, &["A", "B"]);
        assert_eq!(tags_at(&f, "B", &here[0]), ["mine"], "{what}");
    }
}
