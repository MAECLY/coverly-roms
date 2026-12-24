//! Saves that were in the folder of the new disk before a game moved there:
//! they are no sign that the game was played there, so its move is undone.
mod move_fx;
use coverly_core::library::moves::MoveLeg;
use coverly_core::write::{list_jobs, set_copy_fault, CopyStage};
use move_fx::{across, fx, tree, Fx};
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
use std::path::Path;
use std::{fs, io};

const ROM: &[u8] = &[b'r'; 5000];

fn there(f: &Fx, disk: &str) -> Vec<(String, Vec<u8>)> {
    let mut all: Vec<_> = tree(&f.root(disk)).into_iter().collect();
    all.sort();
    all
}

/// `Aurora.sfc` of A, about to move to B, which has `beside` already.
fn before(beside: &[(&str, &[u8])]) -> (Fx, MoveLeg) {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SNES/Aurora.sfc", ROM);
    for (rel, body) in beside {
        f.put("B", rel, body);
    }
    f.rescan("A", 10);
    f.rescan("B", 10);
    let g = f.game("A", "SNES/Aurora.sfc");
    let leg = f.plan(&[&g], "B").unwrap().legs.remove(0);
    (f, leg)
}

/// What each build of the test does to the job's journal, and to B, between
/// the move and its undo.
fn moved_and_undone(beside: &[(&str, &[u8])], copy: bool, between: impl FnOnce(&Fx)) -> Fx {
    let (mut f, leg) = before(beside);
    set_copy_fault(copy.then_some(across as fn(CopyStage, &Path) -> Option<io::Error>));
    f.apply(&leg, 20).unwrap();
    between(&f);
    f.undo(30);
    set_copy_fault(None);
    f
}

const OLD_SAVE: &[(&str, &[u8])] = &[("SNES/Aurora.srm", b"older save")];

#[test]
fn a_game_goes_back_from_beside_saves_that_were_there() {
    let cases: [&[(&str, &[u8])]; 3] = [
        OLD_SAVE,
        // Another game of the same name.
        &[
            ("SNES/Aurora.smc", b"another rom"),
            ("SNES/Aurora.srm", b"its save"),
        ],
        // Its title begins like the name of the one that moves.
        &[
            ("SNES/Aurora.2.sfc", b"the sequel"),
            ("SNES/Aurora.2.srm", b"its save"),
        ],
    ];
    for beside in cases {
        for copy in [false, true] {
            let f = moved_and_undone(beside, copy, |_| {});
            assert_eq!(
                there(&f, "A"),
                [("SNES/Aurora.sfc".to_string(), ROM.to_vec())],
                "{beside:?} {copy}"
            );
            let left: Vec<_> = beside
                .iter()
                .map(|(p, b)| (p.to_string(), b.to_vec()))
                .collect();
            assert_eq!(there(&f, "B"), left, "{beside:?} {copy}");
        }
    }
}

/// The game was played at B: with the save that was there, or a new one.
#[test]
fn a_game_that_was_played_there_stays_with_its_save() {
    let writes: [(&str, &[u8]); 3] = [
        ("SNES/Aurora.srm", b"newer save"),
        ("SNES/Aurora.srm", b"a longer save"),
        ("SNES/Aurora.state", b"first state"),
    ];
    for (rel, body) in writes {
        for copy in [false, true] {
            let f = moved_and_undone(OLD_SAVE, copy, |f| drop(f.put("B", rel, body)));
            assert!(there(&f, "A").is_empty(), "{rel} {copy}");
            let b = there(&f, "B");
            assert!(b.contains(&("SNES/Aurora.sfc".into(), ROM.to_vec())));
            assert!(b.contains(&(rel.into(), body.to_vec())));
        }
    }
}

/// The journal of a build that does not write what was there says nothing
/// about the save: it may be a new one, so the game stays with it.
#[test]
fn a_journal_that_does_not_say_what_was_there_keeps_the_game() {
    let f = moved_and_undone(OLD_SAVE, true, |f| {
        let mut said = 0;
        for journal in std::fs::read_dir(f.data().join("jobs")).unwrap() {
            let path = journal.unwrap().path();
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let lines = std::fs::read_to_string(&path).unwrap();
            let old: Vec<String> = lines
                .lines()
                .map(|l| {
                    let mut line: serde_json::Value = serde_json::from_str(l).unwrap();
                    let fields = line.as_object_mut().unwrap();
                    said += usize::from(fields.remove("beside").is_some());
                    line.to_string() + "\n"
                })
                .collect();
            std::fs::write(&path, old.concat()).unwrap();
        }
        assert_eq!(said, 1, "said once, on the first line of the game");
    });
    assert!(there(&f, "A").is_empty());
    assert_eq!(there(&f, "B").len(), 2);
}

struct Killed;

fn killed_at_the_delete(stage: CopyStage, p: &Path) -> Option<io::Error> {
    if stage == CopyStage::Delete && p.ends_with("SNES/Aurora.sfc") {
        panic_any(Killed);
    }
    across(stage, p)
}

/// A move that stopped once the game was at B, where it was played before
/// the job went on: what is there by then is not what was there before.
#[test]
fn a_save_made_while_the_move_was_stopped_keeps_the_game() {
    for played in [false, true] {
        let (mut f, leg) = before(OLD_SAVE);
        set_copy_fault(Some(killed_at_the_delete));
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let r = catch_unwind(AssertUnwindSafe(|| drop(f.apply(&leg, 20))));
        std::panic::set_hook(hook);
        assert!(r.is_err_and(|e| e.is::<Killed>()), "it was not killed");
        let data = f.data();
        f.db.settle_interrupted(&|i, j| coverly_core::library::import::resumable_job(&data, i, j))
            .unwrap();
        if played {
            f.put("B", "SNES/Aurora.srm", b"newer save");
        }
        set_copy_fault(Some(across));
        f.resume(25);
        f.undo(30);
        set_copy_fault(None);
        let at = if played { "B" } else { "A" };
        let rom = ("SNES/Aurora.sfc".to_string(), ROM.to_vec());
        assert!(there(&f, at).contains(&rom), "{played}");
        let save: &[u8] = if played { b"newer save" } else { b"older save" };
        assert!(there(&f, "B").contains(&("SNES/Aurora.srm".into(), save.to_vec())));
    }
}

/// An undo killed while it copied the game back leaves the piece it wrote:
/// the next one takes it away, at both ends.
#[test]
fn the_piece_of_a_killed_undo_goes_with_the_next_one() {
    let piece = |f: &Fx, disk: &str| {
        let job = &list_jobs(&f.data()).unwrap()[0].job;
        let dir = f.root(disk).join("SNES");
        fs::create_dir_all(&dir).unwrap();
        dir.join(format!(".coverly-undo-{job}-3.tmp"))
    };
    let f = moved_and_undone(&[], true, |f| {
        for disk in ["A", "B"] {
            fs::write(piece(f, disk), b"half a game").unwrap();
        }
    });
    assert_eq!(
        there(&f, "A"),
        [("SNES/Aurora.sfc".to_string(), ROM.to_vec())]
    );
    assert_eq!(there(&f, "B"), []);
}
