//! A program keeps a file of the game open for as long as the game runs,
//! and writes in it whenever it likes: that file is never deleted, whatever
//! copy of it is elsewhere.
mod move_fx;
use coverly_core::organize::{ItemOutcome, ItemStatus};
use coverly_core::write::{
    list_jobs, set_copy_fault, undo_job, Collision, CopyStage, JobKind, JobMeta, MoveOutcome,
    UndoReport, WriteError, Writer,
};
use move_fx::{across, fx, tree, Fx};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The save as an emulator has it: open to read and to write.
fn open(path: &Path) -> File {
    File::options().read(true).write(true).open(path).unwrap()
}

fn save(file: &mut File, bytes: &[u8]) {
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(bytes).unwrap();
}

/// `disk/path` of every file that starts with `bytes`.
fn at(f: &Fx, bytes: &[u8]) -> Vec<String> {
    let disk = |d: &'static str| {
        let files = tree(&f.root(d)).into_iter();
        files.map(move |(p, b)| (format!("{d}/{p}"), b))
    };
    let all = ["A", "B"].into_iter().flat_map(disk);
    all.filter(|(_, b)| b.starts_with(bytes))
        .map(|(p, _)| p)
        .collect()
}

fn aurora(dir: &str) -> (Fx, String) {
    let mut f = fx(&["A", "B"]);
    f.put("A", &format!("{dir}/Aurora.gba"), &[b'r'; 5000]);
    f.put("A", &format!("{dir}/Aurora.sav"), b"save 0001");
    f.rescan("A", 10);
    f.rescan("B", 10);
    let game = f.game("A", &format!("{dir}/Aurora.gba"));
    (f, game)
}

fn move_to_b(f: &mut Fx, game: &str) -> ItemOutcome {
    let leg = f.plan(&[game], "B").unwrap().legs.remove(0);
    let report = f.apply(&leg, 20).unwrap();
    f.settle(21);
    f.rescan("A", 22);
    f.rescan("B", 22);
    report.items[0].clone()
}

fn moved_while_open(dir: &str) {
    let (mut f, game) = aurora(dir);
    let sav = f.root("A").join(dir).join("Aurora.sav");
    let mut game_has_it = open(&sav);
    set_copy_fault(Some(across));
    let done = move_to_b(&mut f, &game);
    set_copy_fault(None);
    save(&mut game_has_it, b"save 0002");
    assert_eq!(at(&f, b"save 0002"), [format!("A/{dir}/Aurora.sav")]);
    assert_eq!(done.status, ItemStatus::CopiedNotRemoved);
    assert_eq!(done.in_use, [sav]);
    // The game is whole at both places.
    let both = ["A", "B"].map(|d| format!("{d}/{dir}/Aurora.gba"));
    assert_eq!(at(&f, b"rrrr"), both);
    assert_eq!(at(&f, b"save 0001"), [format!("B/{dir}/Aurora.sav")]);
}

#[test]
fn a_loose_game_with_its_save_open_stays_too() {
    moved_while_open("GBA");
}

#[test]
fn a_folder_game_with_its_save_open_stays_too() {
    moved_while_open("GBA/Aurora");
}

/// By another program, as it is in a house.
#[cfg(unix)]
#[test]
fn a_save_another_program_has_open_stays() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    let (mut f, game) = aurora("GBA");
    let sav = f.root("A").join("GBA/Aurora.sav");
    let mut emulator = Command::new("/bin/sh")
        .args([
            "-c",
            "exec 3<>\"$0\"; echo open; read go; printf 'save 0002' >&3",
        ])
        .arg(&sav)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(emulator.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    set_copy_fault(Some(across));
    let done = move_to_b(&mut f, &game);
    set_copy_fault(None);
    emulator.stdin.take().unwrap().write_all(b"go\n").unwrap();
    assert!(emulator.wait().unwrap().success());
    assert_eq!(at(&f, b"save 0002"), ["A/GBA/Aurora.sav"]);
    assert_eq!(done.in_use, [sav]);
}

thread_local! {
    static HELD: RefCell<Option<(CopyStage, File)>> = const { RefCell::new(None) };
    static STAGE: RefCell<Option<CopyStage>> = const { RefCell::new(None) };
}

/// The program opens the save right at the stage of [`STAGE`].
fn opened_at(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if path.to_string_lossy().ends_with("Aurora.sav")
        && STAGE.with(|s| s.borrow_mut().take_if(|s| *s == stage).is_some())
    {
        HELD.with(|h| *h.borrow_mut() = Some((stage, open(path))));
    }
    across(stage, path)
}

/// The game is opened while its files are already going: what is open stays.
#[test]
fn a_save_opened_at_the_last_moment_stays() {
    for (dir, stage) in [
        ("GBA", CopyStage::Delete),
        ("GBA", CopyStage::Aside),
        ("GBA/Aurora", CopyStage::Delete),
        ("GBA/Aurora", CopyStage::Aside),
    ] {
        let (mut f, game) = aurora(dir);
        STAGE.with(|s| *s.borrow_mut() = Some(stage));
        set_copy_fault(Some(opened_at));
        let done = move_to_b(&mut f, &game);
        set_copy_fault(None);
        let (_, mut file) = HELD.with(|h| h.borrow_mut().take()).unwrap();
        save(&mut file, b"save 0002");
        let sav = format!("A/{dir}/Aurora.sav");
        assert_eq!(at(&f, b"save 0002"), [sav], "{dir} {stage:?}");
        assert_eq!(done.status, ItemStatus::CopiedNotRemoved);
        assert_eq!(done.in_use, [f.root("A").join(dir).join("Aurora.sav")]);
    }
}

/// What the undo left behind, and which of it is open.
fn waiting(undone: Result<UndoReport, WriteError>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let Err(WriteError::Unfinished { left, open, .. }) = undone else {
        panic!("{undone:#?}");
    };
    (left.into_iter().map(|(path, _)| path).collect(), open)
}

/// It is being played there: it stays there, whole, and the file to close is
/// named. Undoing the job again brings it back, unless it was saved since.
fn undone_while_open(dir: &str) {
    for saves in [false, true] {
        let (mut f, game) = aurora(dir);
        set_copy_fault(Some(across));
        assert_eq!(move_to_b(&mut f, &game).status, ItemStatus::Moved);
        let sav = f.root("B").join(dir).join("Aurora.sav");
        let mut game_has_it = open(&sav);
        let job = list_jobs(&f.data()).unwrap()[0].job.clone();
        let undone = undo_job(&f.data(), &job);
        f.settle(31);
        let (left, held) = waiting(undone);
        assert_eq!((left.len(), &held[..]), (2, &[sav][..]), "{left:?}");
        let there = (f.id("B"), format!("{dir}/Aurora.gba"), false);
        assert_eq!(f.row(&game), there);
        let bytes: &[u8] = if saves { b"save 0002" } else { b"save 0001" };
        if saves {
            save(&mut game_has_it, bytes);
        }
        assert_eq!(at(&f, bytes), [format!("B/{dir}/Aurora.sav")]);
        assert_eq!(at(&f, b"rrrr"), [format!("B/{dir}/Aurora.gba")]);
        drop(game_has_it);

        undo_job(&f.data(), &job).unwrap();
        set_copy_fault(None);
        assert!(f.db.mark_undone(&job, 40).unwrap());
        f.settle(41);
        f.rescan("A", 42);
        f.rescan("B", 42);
        let disk = if saves { "B" } else { "A" };
        assert_eq!(at(&f, bytes), [format!("{disk}/{dir}/Aurora.sav")]);
        assert_eq!(at(&f, b"rrrr"), [format!("{disk}/{dir}/Aurora.gba")]);
        let row = (f.id(disk), format!("{dir}/Aurora.gba"), false);
        assert_eq!(f.row(&game), row);
    }
}

#[test]
fn an_undo_leaves_a_loose_game_that_is_open() {
    undone_while_open("GBA");
}

#[test]
fn an_undo_leaves_a_folder_game_that_is_open() {
    undone_while_open("GBA/Aurora");
}

/// A move or a copy of «Organise loose files», which no library follows.
fn organised_then_undone(copy: bool) {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let (pile, card, data) = (base.join("pile"), base.join("card"), base.join("data"));
    for dir in [&pile, &card, &data] {
        std::fs::create_dir(dir).unwrap();
    }
    let (from, to) = (pile.join("Aurora.sav"), card.join("Aurora.sav"));
    std::fs::write(&from, b"save 0001").unwrap();
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(pile.clone()),
        ..JobMeta::default()
    };
    set_copy_fault(Some(across));
    let mut w = Writer::begin_with(&card, &data, meta).unwrap();
    if copy {
        w.copy_file(&from, &to, Collision::Skip, Some(0)).unwrap();
    } else {
        let done = w.move_file(&from, &to, Collision::Skip, Some(0)).unwrap();
        assert!(matches!(done, MoveOutcome::Moved { .. }));
    }
    let job = w.finish().unwrap();
    let game_has_it = open(&to);
    let (left, held) = waiting(undo_job(&data, &job));
    assert_eq!((&left, &held), (&vec![to.clone()], &vec![to.clone()]));
    assert_eq!(std::fs::read(&to).unwrap(), b"save 0001");
    assert_eq!(from.exists(), copy, "no second copy is left behind");
    drop(game_has_it);
    undo_job(&data, &job).unwrap();
    set_copy_fault(None);
    assert!(from.exists() && !to.exists());
}

#[test]
fn an_undo_leaves_a_moved_file_that_is_open() {
    organised_then_undone(false);
}

#[test]
fn an_undo_leaves_a_copy_that_is_open() {
    organised_then_undone(true);
}

/// Reading a file does not make it stay for ever: once closed it goes.
#[test]
fn a_file_closed_in_time_goes() {
    let (mut f, game) = aurora("GBA");
    let reader = open(&f.root("A").join("GBA/Aurora.sav"));
    let closes = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(40));
        drop(reader);
    });
    set_copy_fault(Some(across));
    let done = move_to_b(&mut f, &game);
    set_copy_fault(None);
    closes.join().unwrap();
    assert_eq!(done.status, ItemStatus::Moved);
    assert!(at(&f, b"").iter().all(|p| p.starts_with("B/")));
}

/// «Organise loose files» and Duplicates too: a game opened while others go
/// back waits whole for the next undo.
fn opened_when_zelda_goes(stage: CopyStage, path: &Path) -> Option<io::Error> {
    if path.to_string_lossy().contains("Zelda") {
        if let Some(path) = OPENS.with(|p| p.borrow_mut().take()) {
            HELD.with(|h| *h.borrow_mut() = Some((stage, open(&path))));
        }
    }
    across(stage, path)
}

thread_local! {
    static OPENS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[test]
fn a_game_opened_before_its_turn_waits_whole() {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let (pile, card, data) = (base.join("pile"), base.join("card"), base.join("data"));
    for dir in [&pile, &card, &data] {
        std::fs::create_dir(dir).unwrap();
    }
    let names = ["Aurora.gba", "Aurora.sav", "Zelda.gba", "Zelda.sav"];
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(pile.clone()),
        ..JobMeta::default()
    };
    set_copy_fault(Some(across));
    let mut w = Writer::begin_with(&card, &data, meta).unwrap();
    for (i, name) in names.iter().enumerate() {
        std::fs::write(pile.join(name), name).unwrap();
        let (from, to) = (pile.join(name), card.join(name));
        w.move_file(&from, &to, Collision::Skip, Some(i / 2))
            .unwrap();
    }
    let job = w.finish().unwrap();
    let there = |dir: &Path| names.map(|n| dir.join(n).exists());
    let save = card.join("Aurora.sav");
    OPENS.with(|p| *p.borrow_mut() = Some(save.clone()));
    set_copy_fault(Some(opened_when_zelda_goes));
    let (left, held) = waiting(undo_job(&data, &job));
    assert_eq!((left.len(), held), (2, vec![save]), "{left:?}");
    assert_eq!(there(&pile), [false, false, true, true]);
    assert_eq!(there(&card), [true, true, false, false]);
    HELD.with(|h| h.borrow_mut().take());
    undo_job(&data, &job).unwrap();
    set_copy_fault(None);
    assert_eq!(there(&pile), [true; 4]);
}

/// While the save goes back, a program opens the copy that just arrived and
/// another one writes the one that was about to go: both have something of the
/// user's, so both stay, and the undo says so.
#[test]
fn an_undo_keeps_both_saves_when_both_are_in_use() {
    thread_local! {
        static BOTH: RefCell<Option<[PathBuf; 2]>> = const { RefCell::new(None) };
    }
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        let arrived = BOTH.with(|b| b.borrow().as_ref().is_some_and(|[a, _]| a.exists()));
        if arrived && stage == CopyStage::Delete {
            let [a, b] = BOTH.with(|b| b.borrow_mut().take()).unwrap();
            HELD.with(|h| *h.borrow_mut() = Some((stage, open(&a))));
            std::fs::write(b, b"written in B").unwrap();
        }
        across(stage, path)
    }
    let (mut f, game) = aurora("GBA");
    set_copy_fault(Some(across));
    assert_eq!(move_to_b(&mut f, &game).status, ItemStatus::Moved);
    let saves = ["A", "B"].map(|d| f.root(d).join("GBA/Aurora.sav"));
    BOTH.with(|b| *b.borrow_mut() = Some(saves.clone()));
    set_copy_fault(Some(hook));
    let job = list_jobs(&f.data()).unwrap()[0].job.clone();
    let undone = undo_job(&f.data(), &job).unwrap();
    set_copy_fault(None);
    let (_, mut file) = HELD.with(|h| h.borrow_mut().take()).unwrap();
    save(&mut file, b"written in A");
    assert_eq!(std::fs::read(&saves[0]).unwrap(), b"written in A");
    assert_eq!(std::fs::read(&saves[1]).unwrap(), b"written in B");
    assert_eq!(undone.skipped_occupied, [saves[1].clone()]);
}

/// The program saves twice right as the original goes: in the file it had, and
/// then in a new one. Neither is left under a hidden name.
#[test]
fn a_save_replaced_as_it_goes_is_not_left_hidden() {
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if path.to_string_lossy().ends_with("Aurora.sav")
            && STAGE.with(|s| s.borrow_mut().take_if(|s| *s == stage).is_some())
        {
            std::fs::write(path, b"save 0002").unwrap();
            std::fs::write(path.with_file_name("Aurora.sav"), b"save 0003").unwrap();
        }
        across(stage, path)
    }
    let (mut f, game) = aurora("GBA");
    STAGE.with(|s| *s.borrow_mut() = Some(CopyStage::Aside));
    set_copy_fault(Some(hook));
    let done = move_to_b(&mut f, &game);
    set_copy_fault(None);
    // Both stay where they were written, and both can be seen.
    assert_eq!(at(&f, b"save 0003"), ["A/GBA/Aurora.sav"], "{done:#?}");
    assert_eq!(at(&f, b"save 0002"), ["A/GBA/Aurora (1).sav"], "{done:#?}");
}

/// Writes `bytes` over the save, as a program does that closes it at once;
/// `same_time` leaves its date as it was.
fn save_and_close(path: &Path, bytes: &[u8], same_time: bool) {
    let time = std::fs::metadata(path).unwrap().modified().unwrap();
    std::fs::write(path, bytes).unwrap();
    if same_time {
        open(path).set_modified(time).unwrap();
    }
}

/// The save that was going is written, so its copy is taken away again: and
/// the copy is written too, right before or right after it is read to know
/// it. Both stay.
#[test]
fn an_undo_keeps_a_save_written_as_its_copy_is_taken_away() {
    thread_local! {
        /// The save where it was and where it is, the times the hook lets
        /// pass, and whether the write keeps the date.
        static AT: RefCell<Option<([PathBuf; 2], usize, bool)>> = const { RefCell::new(None) };
    }
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        AT.with(|at| {
            let mut at = at.borrow_mut();
            let Some(([a, b], passes, same_time)) = at.as_mut() else {
                return;
            };
            if stage == CopyStage::Delete && a.exists() {
                std::fs::write(b, b"save 000B").unwrap();
            } else if stage == CopyStage::Back && path == a.as_path() {
                if *passes > 0 {
                    *passes -= 1;
                    return;
                }
                save_and_close(a, b"save 000A", *same_time);
                *at = None;
            }
        });
        across(stage, path)
    }
    for (passes, same_time) in [(0, false), (0, true), (1, false), (1, true)] {
        let (mut f, game) = aurora("GBA");
        set_copy_fault(Some(across));
        assert_eq!(move_to_b(&mut f, &game).status, ItemStatus::Moved);
        let saves = ["A", "B"].map(|d| f.root(d).join("GBA/Aurora.sav"));
        AT.with(|at| *at.borrow_mut() = Some((saves.clone(), passes, same_time)));
        set_copy_fault(Some(hook));
        let job = list_jobs(&f.data()).unwrap()[0].job.clone();
        let undone = undo_job(&f.data(), &job);
        set_copy_fault(None);
        assert!(AT.with(|at| at.borrow().is_none()));
        let why = format!("{passes} {same_time} {undone:#?}");
        assert_eq!(at(&f, b"save 000A"), ["A/GBA/Aurora.sav"], "{why}");
        assert_eq!(at(&f, b"save 000B"), ["B/GBA/Aurora.sav"], "{why}");
        assert_eq!(undone.unwrap().skipped_occupied, saves[1..], "{why}");
    }
}

/// A save is written while it is copied back, so the copy is made again: not
/// when a program has the first one open by then.
#[test]
fn a_copy_that_is_open_is_not_made_again() {
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if stage == CopyStage::Verify && path.ends_with("A/R/GBA/Aurora.sav") {
            let disk = path.ancestors().nth(3).unwrap().with_file_name("B");
            save_and_close(&disk.join("R/GBA/Aurora.sav"), b"save 000B", false);
        }
        opened_at(stage, path)
    }
    let (mut f, game) = aurora("GBA");
    set_copy_fault(Some(across));
    assert_eq!(move_to_b(&mut f, &game).status, ItemStatus::Moved);
    STAGE.with(|s| *s.borrow_mut() = Some(CopyStage::Back));
    set_copy_fault(Some(hook));
    let job = list_jobs(&f.data()).unwrap()[0].job.clone();
    let undone = undo_job(&f.data(), &job);
    set_copy_fault(None);
    let (_, mut file) = HELD.with(|h| h.borrow_mut().take()).unwrap();
    save(&mut file, b"save 000A");
    assert_eq!(at(&f, b"save 000A"), ["A/GBA/Aurora.sav"], "{undone:#?}");
    assert_eq!(at(&f, b"save 000B"), ["B/GBA/Aurora.sav"], "{undone:#?}");
}

/// Two folders, as two disks, and a job that moves loose files between them.
fn pile_and_card() -> (tempfile::TempDir, PathBuf, PathBuf, Writer) {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let [pile, card, data] = ["pile", "card", "data"].map(|d| base.join(d));
    for dir in [&pile, &card, &data] {
        std::fs::create_dir(dir).unwrap();
    }
    let meta = JobMeta {
        kind: JobKind::Organize,
        source_root: Some(pile.clone()),
        ..JobMeta::default()
    };
    let w = Writer::begin_with(&card, &data, meta).unwrap();
    (tmp, pile, card, w)
}

/// A move is taken back, and the file it had put there is written as it goes:
/// the one that came back stays when a program has it open.
#[test]
fn a_file_that_came_back_and_is_open_stays() {
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if stage == CopyStage::Aside && path.parent().unwrap().ends_with("card") {
            std::fs::write(path, b"save 000B").unwrap();
        }
        opened_at(stage, path)
    }
    let (_tmp, pile, card, mut w) = pile_and_card();
    let (from, to) = (pile.join("Aurora.sav"), card.join("Aurora.sav"));
    std::fs::write(&from, b"save 0001").unwrap();
    set_copy_fault(Some(hook));
    w.move_file(&from, &to, Collision::Skip, Some(0)).unwrap();
    STAGE.with(|s| *s.borrow_mut() = Some(CopyStage::Back));
    let back = w.move_back(&to, &from, Some(0));
    set_copy_fault(None);
    let (_, mut file) = HELD.with(|h| h.borrow_mut().take()).unwrap();
    save(&mut file, b"save 000A");
    assert!(back.is_err());
    assert_eq!(std::fs::read(&from).unwrap(), b"save 000A");
    assert_eq!(std::fs::read(&to).unwrap(), b"save 000B");
}

/// The other disk leaves right after a copy: the copy goes, as it may be on
/// a disk that is not the one of the job, but not while a program has it.
// Windows does not rename a folder with an open file.
#[cfg(unix)]
#[test]
fn a_copy_that_is_open_stays_when_the_other_disk_leaves() {
    thread_local! {
        static LEAVES: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }
    /// A program opens the copy, which has its temp name yet, and the disk
    /// of the original leaves.
    fn hook(stage: CopyStage, path: &Path) -> Option<io::Error> {
        if stage == CopyStage::Verify {
            if let Some(disk) = LEAVES.with(|l| l.borrow_mut().take()) {
                let files = std::fs::read_dir(path.parent().unwrap()).unwrap();
                let mut files = files.map(|e| e.unwrap().path());
                let temp = files.find(|p| p.extension().is_some_and(|e| e == "tmp"));
                HELD.with(|h| *h.borrow_mut() = Some((stage, open(&temp.unwrap()))));
                std::fs::rename(&disk, disk.with_extension("away")).unwrap();
            }
        }
        across(stage, path)
    }
    for undo in [false, true] {
        let (tmp, pile, card, mut w) = pile_and_card();
        let (from, to) = (pile.join("Aurora.sav"), card.join("Aurora.sav"));
        std::fs::write(&from, b"save 0001").unwrap();
        set_copy_fault(Some(hook));
        let at = if undo {
            w.move_file(&from, &to, Collision::Skip, Some(0)).unwrap();
            let job = w.finish().unwrap();
            LEAVES.with(|l| *l.borrow_mut() = Some(card.clone()));
            let data = tmp.path().canonicalize().unwrap().join("data");
            assert!(undo_job(&data, &job).is_err());
            from
        } else {
            LEAVES.with(|l| *l.borrow_mut() = Some(pile.clone()));
            assert!(w.move_file(&from, &to, Collision::Skip, Some(0)).is_err());
            to
        };
        set_copy_fault(None);
        let (_, mut file) = HELD.with(|h| h.borrow_mut().take()).unwrap();
        save(&mut file, b"save 0002");
        assert_eq!(
            std::fs::read(&at).ok().as_deref(),
            Some(&b"save 0002"[..]),
            "{undo}"
        );
    }
}
