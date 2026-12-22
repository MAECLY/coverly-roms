//! After an undo a game's row goes back only when the undo put its main
//! file back, and what another game has at the old place is never lost
//! (storage spec S17): not its row, not its files' rows, not its tags.

mod move_fx;

use std::fs;
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::{Duration, SystemTime};

use coverly_core::library::moves::MoveLeg;
use coverly_core::write::{set_copy_fault, CopyStage};
use move_fx::{across, fx, tree, Fx};

const CUE: &[u8] = b"FILE \"N.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
const CUE_Z: &[u8] = b"FILE \"Zed.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";

/// Every file gets the same time: dumps with normalised dates.
fn put(f: &Fx, disk: &str, rel: &str, body: &[u8]) {
    let path = f.put(disk, rel, body);
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

fn leg(f: &Fx, id: &str) -> MoveLeg {
    let mut p = f.plan(&[id], "B").unwrap();
    assert_eq!(p.refused, []);
    p.legs.remove(0)
}

/// Puts a tag, a collection and a play state on the game.
fn dress(f: &mut Fx, id: &str, name: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT INTO tags VALUES ('t-{name}', '{lib}', '{name}', '{name}', 1, 1);
             INSERT INTO game_tags VALUES ('{id}', 't-{name}', 1);
             INSERT INTO collections (id, library_id, kind, name, name_norm, position, created_at, updated_at)
               VALUES ('c-{name}', '{lib}', 'manual', '{name}', '{name}', 5, 1, 1);
             INSERT INTO collection_members VALUES ('c-{name}', '{id}', 1, 1);
             INSERT INTO game_play VALUES ('{id}', 'status', 'user', '{name}', 1);"
        ))
        .unwrap();
}

/// What was said about the game, by [`dress`].
fn said(f: &Fx, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    for sql in [
        "SELECT tag_id FROM game_tags WHERE game_id = ?1",
        "SELECT collection_id FROM collection_members WHERE game_id = ?1",
        "SELECT value FROM game_play WHERE game_id = ?1",
    ] {
        let mut st = f.db.conn().prepare(sql).unwrap();
        let rows = st.query_map([id], |r| r.get::<_, String>(0)).unwrap();
        out.extend(rows.map(Result::unwrap));
    }
    out.sort();
    out
}

fn own(name: &str) -> Vec<String> {
    let mut out = vec![name.to_string(), format!("c-{name}"), format!("t-{name}")];
    out.sort();
    out
}

fn games(f: &Fx) -> i64 {
    f.db.conn()
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .unwrap()
}

/// The row is there, present, with every one of its files on the disk.
fn check(f: &Fx, id: &str, disk: &str, rel: &str) {
    assert_eq!(f.row(id), (f.id(disk), rel.to_string(), false));
    let files = f.files(id);
    assert!(!files.is_empty(), "{rel} has no file");
    for (root, file) in files {
        assert_eq!(root, f.id(disk), "{file}");
        assert!(f.root(disk).join(&file).is_file(), "{file}");
    }
}

/// `mine` moved from A to B, `other` put where it was, scanned and dressed.
fn taken(
    mine: &[(&str, &[u8])],
    main: &str,
    other: &[(&str, &[u8])],
    its: &str,
) -> (Fx, String, String) {
    let mut f = fx(&["A", "B"]);
    for (rel, body) in mine {
        put(&f, "A", rel, body);
    }
    f.rescan("A", 10);
    let id = f.game("A", main);
    dress(&mut f, &id, "mine");
    set_copy_fault(Some(across));
    let leg = leg(&f, &id);
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    f.settle(101);
    f.rescan("A", 102);
    for (rel, body) in other {
        put(&f, "A", rel, body);
    }
    f.rescan("A", 105);
    let stranger = f.game("A", its);
    assert_ne!(stranger, id);
    dress(&mut f, &stranger, "other");
    (f, id, stranger)
}

/// Both games whole, each with its own things, now and after a scan.
fn both_stay(f: &mut Fx, mine: (&str, &str), other: (&str, &str)) {
    let disks = (tree(&f.root("A")), tree(&f.root("B")));
    f.undo(110);
    for now in [111, 120] {
        f.settle(now);
        assert_eq!((tree(&f.root("A")), tree(&f.root("B"))), disks);
        check(f, mine.0, "B", mine.1);
        check(f, other.0, "A", other.1);
        assert_eq!(said(f, mine.0), own("mine"));
        assert_eq!(said(f, other.0), own("other"));
        assert_eq!(games(f), 2);
        f.rescan("A", now + 1);
        f.rescan("B", now + 2);
    }
}

#[test]
fn a_twin_in_name_size_and_time_keeps_its_place() {
    let (mut f, id, other) = taken(
        &[("SNES/Aurora.sfc", &[1; 1000])],
        "SNES/Aurora.sfc",
        &[("SNES/Aurora.sfc", &[2; 1000])],
        "SNES/Aurora.sfc",
    );
    both_stay(
        &mut f,
        (&id, "SNES/Aurora.sfc"),
        (&other, "SNES/Aurora.sfc"),
    );
}

#[test]
fn a_twin_keeps_its_place_when_the_moved_copy_is_gone() {
    for scanned in [true, false] {
        let (mut f, id, other) = taken(
            &[("SNES/Aurora.sfc", &[1; 1000])],
            "SNES/Aurora.sfc",
            &[("SNES/Aurora.sfc", &[2; 1000])],
            "SNES/Aurora.sfc",
        );
        fs::remove_file(f.root("B").join("SNES/Aurora.sfc")).unwrap();
        if scanned {
            f.rescan("B", 106);
        }
        f.undo(110);
        f.settle(111);
        f.rescan("A", 112);
        f.rescan("B", 113);
        f.settle(114);
        check(&f, &other, "A", "SNES/Aurora.sfc");
        assert_eq!(said(&f, &other), own("other"));
        let row = f.row(&id);
        assert_eq!((row.0, row.2), (f.id("B"), true), "missing where it was");
        assert_eq!(said(&f, &id), own("mine"));
    }
}

/// Nobody scanned the file that took the place: it is not the game either.
#[test]
fn a_file_nobody_scanned_does_not_get_the_games_tags() {
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    f.rescan("A", 10);
    let id = f.game("A", "SNES/Aurora.sfc");
    dress(&mut f, &id, "mine");
    let leg = leg(&f, &id);
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    fs::remove_file(f.root("B").join("SNES/Aurora.sfc")).unwrap();
    put(&f, "A", "SNES/Aurora.sfc", &[2; 1000]);
    f.undo(110);
    f.settle(111);
    assert_eq!(f.row(&id).0, f.id("B"));
    f.rescan("A", 112);
    assert_ne!(f.game("A", "SNES/Aurora.sfc"), id);
}

#[test]
fn a_disc_with_the_same_cue_name_keeps_its_place() {
    for dir in ["PS", "PS/N"] {
        let at = |n: &str| format!("{dir}/{n}");
        let (cue, bin, zed) = (at("N.cue"), at("N.bin"), at("Zed.bin"));
        let (mut f, id, other) = taken(
            &[(&cue, CUE), (&bin, &[2; 2352])],
            &cue,
            &[(&cue, CUE_Z), (&zed, &[3; 4704])],
            &cue,
        );
        both_stay(&mut f, (&id, &cue), (&other, &cue));
    }
}

/// The old place of one of its files is another game's: the disc stays
/// whole where it is, and that game keeps its file.
#[test]
fn a_loose_file_with_the_name_of_a_track_keeps_its_place() {
    let (mut f, id, other) = taken(
        &[("PS/N.cue", CUE), ("PS/N.bin", &[2; 2352])],
        "PS/N.cue",
        &[("PS/N.bin", &[3; 2352])],
        "PS/N.bin",
    );
    both_stay(&mut f, (&id, "PS/N.cue"), (&other, "PS/N.bin"));
}

/// Its cover is no reason to stay: what the art says is not a game.
#[test]
fn art_in_the_old_place_does_not_keep_a_game_away() {
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    put(&f, "A", "SNES/Aurora.png", b"png");
    f.rescan("A", 10);
    let id = f.game("A", "SNES/Aurora.sfc");
    let leg = leg(&f, &id);
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    put(&f, "A", "SNES/Aurora.png", b"another");
    f.undo(110);
    f.settle(111);
    check(&f, &id, "A", "SNES/Aurora.sfc");
}

/// A game that took the place and left again: its row is put aside with
/// what was said about it.
#[test]
fn a_twin_that_left_keeps_what_was_said_about_it() {
    for scanned in [true, false] {
        let (mut f, id, other) = taken(
            &[("SNES/Aurora.sfc", &[1; 1000])],
            "SNES/Aurora.sfc",
            &[("SNES/Aurora.sfc", &[2; 1000])],
            "SNES/Aurora.sfc",
        );
        fs::remove_file(f.root("A").join("SNES/Aurora.sfc")).unwrap();
        if scanned {
            f.rescan("A", 106);
        }
        f.undo(110);
        f.settle(111);
        check(&f, &id, "A", "SNES/Aurora.sfc");
        assert_eq!(said(&f, &id), own("mine"));
        assert_eq!(said(&f, &other), own("other"));
        assert!(f.row(&other).2, "missing, not deleted");
    }
}

#[test]
fn a_scan_between_the_undo_and_the_rows_is_the_same_game() {
    for across_disks in [true, false] {
        let mut f = fx(&["A", "B"]);
        put(&f, "A", "PS/N.cue", CUE);
        put(&f, "A", "PS/N.bin", &[2; 2352]);
        f.rescan("A", 10);
        let id = f.game("A", "PS/N.cue");
        dress(&mut f, &id, "mine");
        let leg = leg(&f, &id);
        if across_disks {
            set_copy_fault(Some(across));
        }
        f.apply(&leg, 100).unwrap();
        f.settle(101);
        f.undo(110);
        set_copy_fault(None);
        f.rescan("A", 112);
        f.rescan("B", 113);
        let early = f.game("A", "PS/N.cue");
        assert_ne!(early, id);
        dress(&mut f, &early, "early");
        assert_eq!(f.settle(114).moved.len(), 1);
        check(&f, &id, "A", "PS/N.cue");
        assert_eq!(games(&f), 1);
        let said = said(&f, &id);
        assert!(said.contains(&"t-mine".into()) && said.contains(&"t-early".into()));
        assert!(
            said.contains(&"mine".into()),
            "its own state wins: {said:?}"
        );
    }
}

/// A crash in the middle of an undo (F3): the game already back is there
/// for the library at the next settle, before the undo runs again.
#[test]
fn a_crash_in_the_middle_of_an_undo_settles_alone() {
    let mut f = fx(&["A", "B"]);
    for name in ["Aurora", "Zelda"] {
        put(&f, "A", &format!("SNES/{name}.sfc"), name.as_bytes());
    }
    f.rescan("A", 10);
    let ids = ["Aurora", "Zelda"].map(|n| f.game("A", &format!("SNES/{n}.sfc")));
    for (id, name) in ids.iter().zip(["aurora", "zelda"]) {
        dress(&mut f, id, name);
    }
    let mut p = f.plan(&[&ids[0], &ids[1]], "B").unwrap();
    let job = f.apply(&p.legs.remove(0), 100).unwrap().job.unwrap();
    f.settle(101);
    // Undone last first: Zelda is back, Aurora is not.
    fn die(s: CopyStage, p: &Path) -> Option<io::Error> {
        if s == CopyStage::Rename && p.ends_with("Aurora.sfc") {
            panic!("killed");
        }
        None
    }
    set_copy_fault(Some(die));
    let died = catch_unwind(AssertUnwindSafe(|| f.undo_job(&job)));
    set_copy_fault(None);
    assert!(died.is_err());
    f.settle(110);
    check(&f, &ids[0], "B", "SNES/Aurora.sfc");
    check(&f, &ids[1], "A", "SNES/Zelda.sfc");
    f.rescan("A", 111);
    f.rescan("B", 112);
    f.settle(113);
    assert_eq!(games(&f), 2);
    f.undo_job(&job);
    f.settle(120);
    for (id, (rel, name)) in ids
        .iter()
        .zip([("SNES/Aurora.sfc", "aurora"), ("SNES/Zelda.sfc", "zelda")])
    {
        check(&f, id, "A", rel);
        assert_eq!(said(&f, id), own(name));
    }
}

/// A crash after the copy back and before the moved one is deleted, and
/// one right after a rename: the next undo and settle end the same.
#[test]
fn an_undo_that_died_at_one_file_ends_when_it_runs_again() {
    fn at_verify(s: CopyStage, p: &Path) -> Option<io::Error> {
        if s == CopyStage::Verify && p.to_string_lossy().contains("N.cue") {
            panic!("killed");
        }
        across(s, p)
    }
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "PS/N.cue", CUE);
    put(&f, "A", "PS/N.bin", &[2; 2352]);
    f.rescan("A", 10);
    let id = f.game("A", "PS/N.cue");
    dress(&mut f, &id, "mine");
    set_copy_fault(Some(across));
    let leg = leg(&f, &id);
    let job = f.apply(&leg, 100).unwrap().job.unwrap();
    f.settle(101);
    set_copy_fault(Some(at_verify));
    let died = catch_unwind(AssertUnwindSafe(|| f.undo_job(&job)));
    set_copy_fault(Some(across));
    assert!(died.is_err());
    f.settle(110);
    assert_eq!(f.row(&id).0, f.id("B"), "its main file is still there");
    f.undo_job(&job);
    set_copy_fault(None);
    f.settle(111);
    check(&f, &id, "A", "PS/N.cue");
    assert_eq!(said(&f, &id), own("mine"));
    assert_eq!(tree(&f.root("B")), []);
}

/// Applies `leg` and dies where `fault` says: the move is still open.
fn crash(f: &mut Fx, leg: &MoveLeg, fault: coverly_core::write::CopyFault) {
    set_copy_fault(Some(fault));
    let died = catch_unwind(AssertUnwindSafe(|| f.apply(leg, 100)));
    set_copy_fault(None);
    assert!(died.is_err(), "the fault was reached");
}

/// A stopped move whose game never left, with another one put where it was
/// going: the disks are not enough to tell whose file that is.
#[test]
fn a_move_that_did_not_reach_a_game_takes_no_other() {
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    f.rescan("A", 10);
    let id = f.game("A", "SNES/Aurora.sfc");
    dress(&mut f, &id, "mine");
    let leg = leg(&f, &id);
    fn die(s: CopyStage, p: &Path) -> Option<io::Error> {
        if s == CopyStage::Verify {
            panic!("killed");
        }
        across(s, p)
    }
    crash(&mut f, &leg, die);
    f.settle(101);
    fs::remove_file(f.root("A").join("SNES/Aurora.sfc")).unwrap();
    put(&f, "B", "SNES/Aurora.sfc", &[2; 1000]);
    f.rescan("A", 105);
    f.rescan("B", 106);
    let other = f.game("B", "SNES/Aurora.sfc");
    dress(&mut f, &other, "other");
    f.settle(110);
    check(&f, &other, "B", "SNES/Aurora.sfc");
    assert_eq!(said(&f, &other), own("other"));
    assert_eq!(said(&f, &id), own("mine"));
}

/// A stopped move that took the game, whose copy was then deleted, and
/// another game put where it had been.
#[test]
fn a_stopped_move_brings_no_game_back_over_another() {
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    put(&f, "A", "SNES/Zelda.sfc", &[1; 2000]);
    f.rescan("A", 10);
    let id = f.game("A", "SNES/Aurora.sfc");
    let zelda = f.game("A", "SNES/Zelda.sfc");
    dress(&mut f, &id, "mine");
    let mut p = f.plan(&[&id, &zelda], "B").unwrap();
    fn die(s: CopyStage, p: &Path) -> Option<io::Error> {
        if s == CopyStage::Verify && p.to_string_lossy().contains("Zelda") {
            panic!("killed");
        }
        across(s, p)
    }
    crash(&mut f, &p.legs.remove(0), die);
    f.settle(101);
    check(&f, &id, "B", "SNES/Aurora.sfc");
    fs::remove_file(f.root("B").join("SNES/Aurora.sfc")).unwrap();
    put(&f, "A", "SNES/Aurora.sfc", &[2; 1000]);
    f.rescan("A", 105);
    f.rescan("B", 106);
    let other = f.game("A", "SNES/Aurora.sfc");
    assert_ne!(other, id);
    dress(&mut f, &other, "other");
    f.settle(110);
    check(&f, &other, "A", "SNES/Aurora.sfc");
    assert_eq!(said(&f, &other), own("other"));
    assert_eq!(said(&f, &id), own("mine"));
}

/// The journal names a rename before it happens: a move that died right
/// there did not take the game either.
#[test]
fn a_rename_that_did_not_happen_takes_no_other() {
    let mut f = fx(&["A", "B"]);
    put(&f, "A", "SNES/Aurora.sfc", &[1; 1000]);
    f.rescan("A", 10);
    let id = f.game("A", "SNES/Aurora.sfc");
    dress(&mut f, &id, "mine");
    let leg = leg(&f, &id);
    crash(&mut f, &leg, |s, _| {
        assert!(s != CopyStage::Rename, "killed");
        None
    });
    f.settle(101);
    fs::remove_file(f.root("A").join("SNES/Aurora.sfc")).unwrap();
    put(&f, "B", "SNES/Aurora.sfc", &[2; 900]);
    f.rescan("A", 105);
    f.rescan("B", 106);
    let other = f.game("B", "SNES/Aurora.sfc");
    dress(&mut f, &other, "other");
    f.settle(110);
    check(&f, &other, "B", "SNES/Aurora.sfc");
    assert_eq!(said(&f, &other), own("other"));
    assert_eq!(said(&f, &id), own("mine"));
}

/// The cover and the name the user picked for the game that took the place
/// are its own too.
#[test]
fn choices_of_the_game_that_took_the_place_stay() {
    use coverly_core::art::choices::{ArtChoices, CHOICES_FILE};
    use coverly_core::profiles::Media;
    let (mut f, _, _) = taken(
        &[("SNES/Aurora.sfc", &[1; 1000])],
        "SNES/Aurora.sfc",
        &[("SNES/Aurora.sfc", &[2; 1000])],
        "SNES/Aurora.sfc",
    );
    let (a, b) = (f.root("A"), f.root("B"));
    let mut choices = ArtChoices::default();
    let pin = serde_json::from_value(serde_json::json!({
        "source": "libretro", "url": "https://example.org/x.png", "chosen_at": 5
    }))
    .unwrap();
    choices.pin(&a.join("SNES/Aurora.sfc"), Media::Cover, pin);
    let at = f.data().join(CHOICES_FILE);
    choices.save(&at).unwrap();
    f.undo(110);
    f.settle(111);
    let choices = ArtChoices::read(&at);
    assert!(choices
        .slot(&a.join("SNES/Aurora.sfc"), Media::Cover)
        .is_some());
    assert!(choices
        .slot(&b.join("SNES/Aurora.sfc"), Media::Cover)
        .is_none());
}
