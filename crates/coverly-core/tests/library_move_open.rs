//! A program keeps a file of the game open for as long as the game runs,
//! and writes in it whenever it likes: that file is never deleted, whatever
//! copy of it is elsewhere.
mod move_fx;
use coverly_core::organize::{ItemOutcome, ItemStatus};
use coverly_core::write::{
    set_copy_fault, undo_job, Collision, CopyStage, JobKind, JobMeta, MoveOutcome, Writer,
};
use move_fx::{across, fx, tree, Fx};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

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

fn undone_while_open(dir: &str) {
    let (mut f, game) = aurora(dir);
    set_copy_fault(Some(across));
    assert_eq!(move_to_b(&mut f, &game).status, ItemStatus::Moved);
    let mut game_has_it = open(&f.root("B").join(dir).join("Aurora.sav"));
    f.undo(30);
    set_copy_fault(None);
    f.settle(31);
    save(&mut game_has_it, b"save 0002");
    // It is being played there: it stays there, whole.
    assert_eq!(at(&f, b"save 0002"), [format!("B/{dir}/Aurora.sav")]);
    assert_eq!(at(&f, b"rrrr"), [format!("B/{dir}/Aurora.gba")]);
    assert_eq!(
        f.row(&game),
        (f.id("B"), format!("{dir}/Aurora.gba"), false)
    );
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
    let mut game_has_it = open(&to);
    let report = undo_job(&data, &job).unwrap();
    set_copy_fault(None);
    save(&mut game_has_it, b"save 0002");
    assert_eq!(std::fs::read(&to).unwrap(), b"save 0002");
    assert_eq!(report.skipped_modified, [to]);
    assert_eq!(from.exists(), copy, "no second copy is left behind");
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
