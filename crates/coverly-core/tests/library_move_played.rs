//! Games in use while they change disk: a save written while the undo puts
//! the game back, the first save made on the new disk, a stop with the save
//! written again at the old place, names saved after the rows.
mod move_fx;
use coverly_core::art::choices::{ArtChoices, CHOICES_FILE};
use coverly_core::identify::overrides::{ManualIdentity, Overrides, OVERRIDES_FILE};
use coverly_core::library::moves::{settle_moved_games, MoveLeg};
use coverly_core::write::{set_copy_fault, CopyStage};
use move_fx::{across, fx, tree, Fx};
use std::cell::RefCell;
use std::io;
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CUE: &[u8] = b"FILE \"Aurora.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";

/// What the process does when it is killed.
struct Killed;

type Act = (CopyStage, String, Box<dyn FnMut(&Path)>);

thread_local! {
    static ACTS: RefCell<Vec<Act>> = const { RefCell::new(Vec::new()) };
}

fn hook(stage: CopyStage, p: &Path) -> Option<io::Error> {
    let mut acts = ACTS.with(|a| std::mem::take(&mut *a.borrow_mut()));
    let path = p.to_string_lossy().replace('\\', "/");
    let mine = acts
        .iter()
        .position(|(s, end, _)| *s == stage && path.ends_with(end.as_str()));
    let act = mine.map(|i| acts.remove(i));
    ACTS.with(|a| *a.borrow_mut() = acts);
    if let Some((_, _, mut f)) = act {
        f(p);
    }
    across(stage, p)
}

/// Between two disks, `f` runs once, right before `stage` of the file whose
/// path ends with `end`.
fn when(stage: CopyStage, end: &str, f: impl FnMut(&Path) + 'static) {
    ACTS.with(|a| a.borrow_mut().push((stage, end.into(), Box::new(f))));
    set_copy_fault(Some(hook));
}

/// Runs `run` until it is killed.
fn killed(run: impl FnOnce()) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = catch_unwind(AssertUnwindSafe(run));
    std::panic::set_hook(hook);
    assert!(r.is_err_and(|e| e.is::<Killed>()), "it was not killed");
}

/// The app opens again after a kill.
fn reopened(f: &mut Fx) {
    let data = f.data();
    f.db.settle_interrupted(&|i, j| coverly_core::library::import::resumable_job(&data, i, j))
        .unwrap();
}

fn stamp(p: &Path, at: SystemTime) {
    let file = std::fs::File::options().write(true).open(p).unwrap();
    file.set_modified(at).unwrap();
}

fn everywhere(f: &Fx) -> Vec<(String, Vec<u8>)> {
    let disk = |d: &&str| {
        let d = d.to_string();
        tree(&f.root(&d))
            .into_iter()
            .map(move |(p, b)| (format!("{d}/{p}"), b))
    };
    ["A", "B", "C"].iter().flat_map(disk).collect()
}

/// Where the file that starts with `bytes` is.
fn at(f: &Fx, bytes: &[u8]) -> Vec<String> {
    let all = everywhere(f).into_iter();
    all.filter(|(_, b)| b.starts_with(bytes))
        .map(|(p, _)| p)
        .collect()
}

fn scan(f: &mut Fx, now: i64) {
    for d in ["A", "B", "C"] {
        f.rescan(d, now);
    }
}

fn leg(f: &Fx, game: &str, to: &str) -> MoveLeg {
    f.plan(&[game], to).unwrap().legs.remove(0)
}

fn tag(f: &mut Fx, game: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT INTO tags VALUES ('mine','{lib}','mine','mine',1,1);
             INSERT INTO game_tags VALUES ('{game}','mine',1);"
        ))
        .unwrap();
}

/// The location and path of the game the user tagged, which is there.
fn tagged(f: &Fx) -> (String, String) {
    f.db.conn()
        .query_row(
            "SELECT r.last_path, g.rel_path FROM games g JOIN roots r ON r.id = g.root_id
             JOIN game_tags t ON t.game_id = g.id WHERE g.missing_since IS NULL",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
        )
        .map(|(root, rel)| {
            let disk = Path::new(&root).parent().unwrap().file_name().unwrap();
            (disk.to_string_lossy().into_owned(), rel)
        })
        .expect("the game lost its tag")
}

fn name_it(f: &Fx, p: &Path) {
    let at = f.data().join(OVERRIDES_FILE);
    let mut o = Overrides::load_for_update(&at);
    let id = ManualIdentity {
        name: "My name".into(),
        source: "x".into(),
        set_at: 1,
    };
    o.set(p, id);
    o.save(&at).unwrap();
}

fn named(f: &Fx, p: &Path) -> bool {
    Overrides::load_for_update(&f.data().join(OVERRIDES_FILE))
        .get(p)
        .is_some_and(|o| o.name == "My name")
}

/// The game saves while the undo has its save copied and not deleted yet.
fn saved_during_the_undo(writes: usize) -> (Fx, Vec<String>) {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/Aurora/Aurora.sfc", &[b'r'; 5000]);
    f.put("A", "SNES/Aurora/Aurora.srm", b"old save");
    scan(&mut f, 10);
    let g = f.game("A", "SNES/Aurora/Aurora.sfc");
    let leg = leg(&f, &g, "B");
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    f.settle(21);
    for n in 0..writes {
        when(CopyStage::Delete, "B/R/SNES/Aurora/Aurora.srm", move |p| {
            std::fs::write(p, format!("NEW save {n}")).unwrap();
        });
    }
    f.undo(30);
    f.settle(31);
    set_copy_fault(None);
    let there = at(&f, format!("NEW save {}", writes - 1).as_bytes());
    (f, there)
}

#[test]
fn a_save_written_while_it_goes_back_goes_back() {
    for writes in [1, 2] {
        let (f, there) = saved_during_the_undo(writes);
        assert_eq!(there, ["A/SNES/Aurora/Aurora.srm"], "{writes}");
        assert_eq!(everywhere(&f).len(), 2);
    }
}

/// The move had not deleted the original when it stopped: the copy goes, but
/// not with what was saved in it.
#[test]
fn a_save_written_as_its_spare_copy_goes_stays() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/Aurora.sfc", &[b'r'; 5000]);
    f.put("A", "SNES/Aurora.srm", b"old save");
    scan(&mut f, 10);
    let g = f.game("A", "SNES/Aurora.sfc");
    let leg = leg(&f, &g, "B");
    when(CopyStage::Delete, "A/R/SNES/Aurora.srm", |_| {
        panic_any(Killed)
    });
    killed(|| drop(f.apply(&leg, 20)));
    reopened(&mut f);
    when(CopyStage::Delete, "B/R/SNES/Aurora.srm", |p| {
        std::fs::write(p, b"NEW save").unwrap();
    });
    f.undo(30);
    set_copy_fault(None);
    assert_eq!(at(&f, b"NEW save"), ["B/SNES/Aurora.srm"]);
    assert_eq!(at(&f, b"old save"), ["A/SNES/Aurora.srm"]);
}

/// A memory card over 4 MB on FAT32, whose times go by two seconds: what the
/// game writes right after the copy leaves the same size and time.
#[test]
fn a_big_card_written_within_the_same_tick_stays() {
    big_card_written_within_the_same_tick(0);
}

/// A device whose clock is ahead wrote the card: its bytes say that it was
/// written, whatever its time is.
#[test]
fn a_big_card_of_the_future_written_within_the_same_tick_stays() {
    big_card_written_within_the_same_tick(13 * 3600);
}

fn big_card_written_within_the_same_tick(ahead: u64) {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "PS2/Aurora/Aurora.iso", &[b'i'; 5000]);
    let card = f.put("A", "PS2/Aurora/Aurora.ps2", &vec![1; 5 << 20]);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    // Rounded up, as FAT does: a slow computer has four seconds or more to
    // begin the copy before the card is no longer one just written.
    let tick = UNIX_EPOCH + Duration::from_secs((now.as_secs() / 2 + 1) * 2 + ahead);
    stamp(&card, tick);
    scan(&mut f, 10);
    let g = f.game("A", "PS2/Aurora/Aurora.iso");
    let leg = leg(&f, &g, "B");
    when(CopyStage::Delete, "Aurora.ps2", move |p| {
        std::fs::write(p, vec![2; 5 << 20]).unwrap();
        stamp(p, tick);
    });
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    assert_eq!(at(&f, &[2; 100]), ["A/PS2/Aurora/Aurora.ps2"]);
}

/// Saves of a device whose clock is ahead, by the two seconds of FAT32:
/// nothing written here gets a time like theirs, so there is none to wait
/// for.
#[test]
fn files_of_the_future_are_not_waited_for() {
    let mut f = fx(&["A", "B", "C"]);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let ahead = UNIX_EPOCH + Duration::from_secs(now.as_secs() / 2 * 2 + 13 * 3600);
    for name in ["Aurora.sfc", "Aurora.srm"] {
        let file = f.put("A", &format!("SNES/Aurora/{name}"), name.as_bytes());
        stamp(&file, ahead);
    }
    scan(&mut f, 10);
    let g = f.game("A", "SNES/Aurora/Aurora.sfc");
    let leg = leg(&f, &g, "B");
    set_copy_fault(Some(across));
    let began = std::time::Instant::now();
    f.apply(&leg, 20).unwrap();
    assert_eq!(at(&f, b"Aurora.srm"), ["B/SNES/Aurora/Aurora.srm"]);
    f.undo(30);
    set_copy_fault(None);
    assert_eq!(at(&f, b"Aurora.srm"), ["A/SNES/Aurora/Aurora.srm"]);
    // One wait is two seconds, and each file was waited for several times.
    let took = began.elapsed();
    assert!(took < Duration::from_secs(4), "{took:?}");
}

/// The game is played for the first time where it was moved to, and then the
/// move is undone: the game and its save are never on two disks.
fn first_save(dir: &str, had: bool) {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", &format!("{dir}/Aurora.sfc"), &[b'r'; 5000]);
    if had {
        f.put("A", &format!("{dir}/Aurora.srm"), b"old save");
    }
    scan(&mut f, 10);
    let g = f.game("A", &format!("{dir}/Aurora.sfc"));
    tag(&mut f, &g);
    let leg = leg(&f, &g, "B");
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    f.settle(21);
    let state = f.put("B", &format!("{dir}/Aurora.state"), b"first state");
    let job = f.db.recent_imports(1).unwrap().remove(0).job_id.unwrap();
    let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
    let r = coverly_core::write::undo_job_with(&f.data(), &job, &trash).unwrap();
    f.db.mark_undone(&job, 30).unwrap();
    f.settle(31);
    set_copy_fault(None);
    assert!(r.skipped_modified.contains(&state), "{r:?}");
    assert!(r.restored.is_empty(), "{r:?}");
    assert!(everywhere(&f).iter().all(|(p, _)| p.starts_with("B/")));
    assert_eq!(tagged(&f).0, "B");
}

#[test]
fn a_game_first_saved_where_it_went_stays_with_its_save() {
    first_save("SNES", false);
    first_save("SNES", true);
    first_save("SNES/Aurora", false);
}

/// The case asked for: the old save is only on the new disk when the move
/// stops, and another one is written at the old place before it goes on.
fn both_saves(dir: &str, same_time: bool, times: usize, undo: bool) {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", &format!("{dir}/Aurora.bin"), &[b'b'; 5000]);
    f.put("A", &format!("{dir}/Aurora.cue"), CUE);
    let save = f.put("A", &format!("{dir}/Aurora.srm"), b"old save");
    let then = UNIX_EPOCH + Duration::from_secs(1000);
    stamp(&save, then);
    f.put("A", &format!("{dir}/Aurora.state"), b"a state");
    scan(&mut f, 10);
    let g = f.game("A", &format!("{dir}/Aurora.cue"));
    tag(&mut f, &g);
    let leg = leg(&f, &g, "B");
    when(CopyStage::Delete, "Aurora.state", |_| panic_any(Killed));
    killed(|| drop(f.apply(&leg, 20)));
    assert_eq!(at(&f, b"old save"), [format!("B/{dir}/Aurora.srm")]);
    reopened(&mut f);
    f.settle(21);
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, b"NEW save").unwrap();
    if same_time {
        stamp(&save, then);
    }
    let both = |f: &Fx, when: &str| {
        for bytes in [&b"NEW save"[..], b"old save", b"bbbb", b"FILE", b"a state"] {
            assert!(!at(f, bytes).is_empty(), "{when}: {:?}", at(f, b""));
        }
    };
    for n in 0..times as i64 {
        f.resume(30 + n);
        f.settle(40 + n);
        both(&f, "resumed");
    }
    scan(&mut f, 50);
    if undo {
        f.undo(60);
        f.settle(61);
        scan(&mut f, 62);
        both(&f, "undone");
    }
    set_copy_fault(None);
    tagged(&f);
}

#[test]
fn a_save_at_each_place_when_a_move_goes_on_are_both_kept() {
    for dir in ["PS/Aurora", "PS"] {
        for same_time in [false, true] {
            both_saves(dir, same_time, 1, false);
            both_saves(dir, same_time, 2, true);
            both_saves(dir, same_time, 0, true);
        }
    }
}

/// A save of another size written while the originals go: the game is where
/// its main file went.
#[test]
fn a_game_whose_save_stayed_keeps_its_tags() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/Aurora/Aurora.sfc", &[b'r'; 5000]);
    let save = f.put("A", "SNES/Aurora/Aurora.srm", b"old save");
    scan(&mut f, 10);
    let g = f.game("A", "SNES/Aurora/Aurora.sfc");
    tag(&mut f, &g);
    let leg = leg(&f, &g, "B");
    when(CopyStage::Verify, "Aurora.srm", move |_| {
        std::fs::write(&save, b"another save, longer").unwrap();
    });
    when(CopyStage::Delete, "Aurora.srm", |p| {
        std::fs::write(p, b"last save").unwrap();
    });
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    scan(&mut f, 22);
    assert_eq!(tagged(&f), ("B".into(), "SNES/Aurora/Aurora.sfc".into()));
    assert_eq!(at(&f, b"last save"), ["A/SNES/Aurora/Aurora.srm"]);
}

/// Twice a move of a disc stops after its cue and the user takes the game
/// back by hand: the library goes on following every move.
#[test]
fn two_stopped_moves_taken_back_by_hand() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("B", "PS/Aurora.cue", CUE);
    f.put("B", "PS/Aurora.bin", &[b'b'; 2352]);
    f.put("A", "SNES/Zelda.sfc", &[b'z'; 3000]);
    scan(&mut f, 10);
    let g = f.game("B", "PS/Aurora.cue");
    tag(&mut f, &g);
    let zelda = f.game("A", "SNES/Zelda.sfc");
    for round in 0..2 {
        let now = 100 * (round + 1);
        let there = leg(&f, &g, "C");
        when(CopyStage::Rename, "Aurora.bin", |_| panic_any(Killed));
        killed(|| drop(f.apply(&there, now)));
        reopened(&mut f);
        f.settle(now + 1);
        scan(&mut f, now + 2);
        let back = leg(&f, &g, "B");
        f.apply(&back, now + 10).unwrap();
        f.settle(now + 11);
        scan(&mut f, now + 12);
    }
    let on = leg(&f, &zelda, "C");
    f.apply(&on, 900).unwrap();
    set_copy_fault(None);
    f.settle(901);
    scan(&mut f, 902);
    assert_eq!(f.row(&zelda), (f.id("C"), "SNES/Zelda.sfc".into(), false));
    assert_eq!(tagged(&f), ("B".into(), "PS/Aurora.cue".into()));
}

fn disc_on_a(f: &mut Fx) -> (String, PathBuf) {
    let cue = f.put("A", "PS/Aurora.cue", CUE);
    f.put("A", "PS/Aurora.bin", &[b'b'; 2352]);
    scan(f, 10);
    name_it(f, &cue);
    (f.game("A", "PS/Aurora.cue"), cue)
}

/// The process dies between the rows and the file of names.
#[test]
fn a_name_not_saved_yet_follows_next_time() {
    let mut f = fx(&["A", "B", "C"]);
    let (g, _) = disc_on_a(&mut f);
    let leg = leg(&f, &g, "B");
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    let data = f.data();
    let mut choices = ArtChoices::load_for_update(&data.join(CHOICES_FILE));
    let mut ids = Overrides::load_for_update(&data.join(OVERRIDES_FILE));
    // The apply itself takes the name along: here it had not yet.
    ids.rekey(
        &f.root("B").join("PS/Aurora.cue"),
        &f.root("A").join("PS/Aurora.cue"),
    );
    ids.save(&data.join(OVERRIDES_FILE)).unwrap();
    settle_moved_games(&mut f.db, &data, &f.fake, &mut choices, &mut ids, 21).unwrap();
    f.settle(30);
    assert!(named(&f, &f.root("B").join("PS/Aurora.cue")));
    let pending: i64 =
        f.db.conn()
            .query_row("SELECT count(*) FROM imports WHERE settled = 0", [], |r| {
                r.get(0)
            })
            .unwrap();
    assert_eq!(pending, 0);
}

/// A move stops after the cue, the library follows it, the game goes on to
/// another disk, and both moves are undone.
#[test]
fn a_name_comes_back_through_two_undos() {
    let mut f = fx(&["A", "B", "C"]);
    let (g, cue) = disc_on_a(&mut f);
    let first = leg(&f, &g, "B");
    when(CopyStage::Rename, "Aurora.bin", |_| panic_any(Killed));
    killed(|| drop(f.apply(&first, 20)));
    reopened(&mut f);
    f.settle(21);
    scan(&mut f, 22);
    let second = f.plan_unaware(&g, "C").unwrap().legs.remove(0);
    f.apply(&second, 30).unwrap();
    f.settle(31);
    let jobs: Vec<_> = f.db.recent_imports(2).unwrap();
    for row in jobs {
        let job = row.job_id.unwrap();
        f.undo_job(&job);
        f.db.mark_undone(&job, 40).unwrap();
    }
    f.settle(41);
    set_copy_fault(None);
    assert_eq!(at(&f, b"FILE"), ["A/PS/Aurora.cue"]);
    assert!(named(&f, &cue));
}

/// Between the plan and the move the console's folder appears on the disk
/// in other case.
#[test]
fn a_console_folder_that_appears_in_other_case() {
    let mut f = fx(&["A", "B", "C"]);
    let rom = f.put("A", "snes/Aurora.sfc", &[b'r'; 3000]);
    scan(&mut f, 10);
    let g = f.game("A", "snes/Aurora.sfc");
    tag(&mut f, &g);
    name_it(&f, &rom);
    let leg = leg(&f, &g, "B");
    let planned = leg.games[0].to_rel.clone();
    let other = if planned.starts_with("snes") {
        "SNES"
    } else {
        "snes"
    };
    f.put("B", &format!("{other}/Zelda.sfc"), &[b'z'; 2000]);
    set_copy_fault(Some(across));
    f.apply(&leg, 20).unwrap();
    set_copy_fault(None);
    f.settle(21);
    scan(&mut f, 22);
    // A disk that tells them apart has both folders.
    let there = at(&f, &[b'r'; 100]).remove(0);
    assert_eq!(tagged(&f), ("B".into(), there[2..].to_string()));
    assert!(named(&f, &f.root("B").join(&there[2..])));
}

/// A stop in the middle of a file leaves a temp file in the game's folder:
/// the resume takes it away.
#[test]
fn a_resume_leaves_no_temp_file_in_the_folder() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "PS/Aurora/Aurora.bin", &[b'b'; 5000]);
    f.put("A", "PS/Aurora/Aurora.cue", CUE);
    scan(&mut f, 10);
    let g = f.game("A", "PS/Aurora/Aurora.cue");
    let leg = leg(&f, &g, "B");
    when(CopyStage::Verify, "Aurora.bin", |_| panic_any(Killed));
    killed(|| drop(f.apply(&leg, 20)));
    reopened(&mut f);
    let job = f.db.recent_imports(1).unwrap().remove(0).job_id.unwrap();
    f.put(
        "B",
        &format!("PS/Aurora/.coverly-{job}-7.tmp"),
        b"half a file",
    );
    f.resume(30);
    set_copy_fault(None);
    let names: Vec<_> = everywhere(&f).into_iter().map(|(p, _)| p).collect();
    assert_eq!(names, ["B/PS/Aurora/Aurora.bin", "B/PS/Aurora/Aurora.cue"]);
}

/// Stopped with the source set aside and not deleted yet, and the game
/// saved in that moment: the last save is on a disk under its own name,
/// whether the job goes on or is undone, and nothing hidden is left.
#[test]
fn a_stop_right_before_a_source_is_deleted() {
    for (undo, saved, stop_undo) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (true, false, true),
        (true, true, true),
    ] {
        let mut f = fx(&["A", "B", "C"]);
        f.put("A", "SFC/Aurora.sfc", &[b'r'; 3000]);
        f.put("A", "SFC/Aurora.srm", &[b's'; 800]);
        scan(&mut f, 10);
        let g = f.game("A", "SFC/Aurora.sfc");
        let leg = leg(&f, &g, "B");
        let stop = move |p: &Path| {
            if saved {
                std::fs::write(p, [b'n'; 800]).unwrap();
            }
            panic_any(Killed)
        };
        if stop_undo {
            set_copy_fault(Some(across));
            f.apply(&leg, 20).unwrap();
            f.settle(21);
            when(CopyStage::Aside, "Aurora.srm", stop);
            killed(|| f.undo(25));
        } else {
            when(CopyStage::Aside, "Aurora.srm", stop);
            killed(|| drop(f.apply(&leg, 20)));
            reopened(&mut f);
        }
        if undo {
            f.undo(30);
        } else {
            f.resume(30);
        }
        set_copy_fault(None);
        let all = everywhere(&f);
        let case = format!("undo {undo}, saved {saved}, stopped undo {stop_undo}");
        assert!(
            all.iter().all(|(p, _)| !p.contains("/.")),
            "{case}: {all:?}"
        );
        let last = if saved { b'n' } else { b's' };
        assert_eq!(at(&f, &[last; 800]).len(), 1, "{case}");
        if !saved {
            let side = if undo { "A" } else { "B" };
            let names: Vec<_> = all.iter().map(|(p, _)| p.clone()).collect();
            let of = |n: &str| format!("{side}/SFC/{n}");
            assert_eq!(names, [of("Aurora.sfc"), of("Aurora.srm")], "{case}");
        }
    }
}

/// The game saves where a copy is about to get its name: the copy is
/// checked before it has it, and what the game wrote is never taken for a
/// bad copy.
#[test]
fn a_save_written_where_a_copy_goes_stays() {
    for undo in [false, true] {
        let mut f = fx(&["A", "B", "C"]);
        f.put("A", "SNES/Aurora.sfc", &[b'r'; 5000]);
        f.put("A", "SNES/Aurora.srm", b"old save");
        scan(&mut f, 10);
        let g = f.game("A", "SNES/Aurora.sfc");
        let leg = leg(&f, &g, "B");
        let play = |p: &Path| std::fs::write(p, b"NEW save").unwrap();
        if undo {
            set_copy_fault(Some(across));
            f.apply(&leg, 20).unwrap();
            f.settle(21);
            when(CopyStage::Verify, "A/R/SNES/Aurora.srm", play);
            let job = f.db.recent_imports(1).unwrap().remove(0).job_id.unwrap();
            let trash = coverly_core::write::trash::FakeTrash::new(f.base.join("trash"));
            let _ = coverly_core::write::undo_job_with(&f.data(), &job, &trash);
        } else {
            when(CopyStage::Verify, "B/R/SNES/Aurora.srm", play);
            let _ = f.apply(&leg, 20);
        }
        set_copy_fault(None);
        assert_eq!(at(&f, b"NEW save").len(), 1, "undo {undo}");
        assert_eq!(at(&f, b"old save").len(), 1, "undo {undo}");
    }
}

/// Played at both places while a folder is copied: the copy that has to be
/// made again was saved over within one tick of FAT.
#[test]
fn a_save_over_a_copy_that_is_made_again_stays() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "SNES/Aurora/Aurora.sfc", &[b'r'; 5000]);
    let old = f.put("A", "SNES/Aurora/Aurora.srm", b"old save");
    f.put("A", "SNES/Aurora/zz.txt", b"notes");
    scan(&mut f, 10);
    let g = f.game("A", "SNES/Aurora/Aurora.sfc");
    let leg = leg(&f, &g, "B");
    let there = f.root("B").join("SNES/Aurora/Aurora.srm");
    when(CopyStage::Verify, "zz.txt", move |_| {
        let time = std::fs::metadata(&there).unwrap().modified().unwrap();
        std::fs::write(&there, b"NEW save").unwrap();
        stamp(&there, time);
        std::fs::write(&old, b"other one").unwrap();
    });
    let _ = f.apply(&leg, 20);
    set_copy_fault(None);
    assert_eq!(at(&f, b"NEW save"), ["B/SNES/Aurora/Aurora.srm"]);
    assert_eq!(at(&f, b"other one"), ["A/SNES/Aurora/Aurora.srm"]);
}
