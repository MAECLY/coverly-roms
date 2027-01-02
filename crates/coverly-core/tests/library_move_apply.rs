//! A game keeps its identity when it changes disk (storage spec S14–S21):
//! the rows follow the files after a move, a crash at any point, a resume
//! and an undo.

mod move_fx;

use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use coverly_core::art::choices::{ArtChoice, ArtChoices, CHOICES_FILE};
use coverly_core::identify::overrides::{ManualIdentity, Overrides, OVERRIDES_FILE};
use coverly_core::library::integrity::{
    is_stale, DetailState, FileDetail, IntegrityReason, IntegrityStatus, Verdict,
};
use coverly_core::library::moves::MoveLeg;
use coverly_core::library::LibraryDbError;
use coverly_core::organize::ItemStatus;
use coverly_core::profiles::Media;
use coverly_core::write::{set_copy_fault, CopyStage};
use move_fx::{across, fx, tree, Fx};

/// `A` with a folder game and a loose disc game, both scanned.
fn two_games(f: &mut Fx) -> (String, String) {
    for (name, n) in [("a.bin", 3000usize), ("b.bin", 2000), ("c.bin", 1000)] {
        f.put(
            "A",
            &format!("PS3/Three/PS3_GAME/USRDIR/{name}"),
            &vec![7; n],
        );
    }
    coverly_core::consoles::testing::ps3_jb(&f.root("A").join("PS3/Three"), "BLUS30443", "DG");
    f.put(
        "A",
        "PS/Night.cue",
        b"FILE \"Night.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
    );
    f.put("A", "PS/Night.bin", &[2; 2352]);
    f.put("A", "PS/Night.srm", b"save");
    f.rescan("A", 10);
    (f.game("A", "PS3/Three"), f.game("A", "PS/Night.cue"))
}

fn leg(f: &Fx, games: &[&str], to: &str) -> MoveLeg {
    let mut p = f.plan(games, to).unwrap();
    assert_eq!(p.refused, []);
    assert_eq!(p.legs.len(), 1);
    p.legs.remove(0)
}

/// Every row about the game in the tables keyed by its id, but the ones
/// that hold paths.
fn dump(f: &Fx, id: &str) -> Vec<String> {
    let conn = f.db.conn();
    let mut st = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap();
    let tables: Vec<String> = st
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut out = Vec::new();
    for t in tables {
        if ["files", "import_games", "game_integrity"].contains(&t.as_str()) {
            continue;
        }
        let Ok(mut st) = conn.prepare(&format!("SELECT * FROM {t} WHERE game_id = ?1")) else {
            continue;
        };
        let n = st.column_count();
        let mut rows = st.query([id]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            let cells: Vec<String> = (0..n)
                .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                .collect();
            out.push(format!("{t}: {}", cells.join("|")));
        }
    }
    out.sort();
    out
}

/// Tag, play state, collection, field, art, achievements and a good dump.
fn dress(f: &mut Fx, id: &str) {
    let a = f.id("A");
    let lib = f.db.library().unwrap().unwrap().id;
    let files: Vec<(String, u64, i64)> = {
        let mut st = f
            .db
            .conn()
            .prepare(
                "SELECT rel_path, size, mtime_ns FROM files WHERE game_id = ?1 ORDER BY rel_path",
            )
            .unwrap();
        let rows = st
            .query_map([id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get(2)?))
            })
            .unwrap();
        rows.map(Result::unwrap).collect()
    };
    let _ = a;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT OR IGNORE INTO tags VALUES ('t1', '{lib}', 'RPG', 'rpg', 1, 1);
             INSERT INTO game_tags VALUES ('{id}', 't1', 1);
             INSERT INTO game_play VALUES ('{id}', 'status', 'user', 'playing', 1);
             INSERT OR IGNORE INTO collections (id, library_id, kind, name, name_norm, position, created_at, updated_at)
               VALUES ('c1', '{lib}', 'manual', 'Mine', 'mine', 5, 1, 1);
             INSERT INTO collection_members VALUES ('c1', '{id}', 1, 1);
             INSERT INTO game_fields VALUES ('{id}', 'title', '', 'user', 'Better', 1);
             INSERT INTO art_assets (game_id, slot, source, chosen, added_at) VALUES ('{id}', 'cover', 'user', 1, 1);
             INSERT INTO game_achievements (game_id, state, ra_hash, resolved_at) VALUES ('{id}', 'has-achievements', 'ff', 1);"
        ))
        .unwrap();
    let verdict = Verdict {
        status: IntegrityStatus::Good,
        reason: IntegrityReason::DatMatch,
        dat: Some("psx".into()),
        dat_game: Some("Night".into()),
        detail: vec![FileDetail {
            rel_path: files[0].0.clone(),
            state: DetailState::Mismatch,
            size: 1,
            crc32: None,
            expected_crc32: None,
        }],
    };
    f.db.put_integrity(id, &verdict, &files, 20).unwrap();
}

fn stale(f: &Fx, id: &str) -> bool {
    let mut st = f
        .db
        .conn()
        .prepare("SELECT rel_path, size, mtime_ns, changed_at FROM files WHERE game_id = ?1 AND missing_since IS NULL")
        .unwrap();
    let files: Vec<(String, u64, i64, Option<i64>)> = st
        .query_map([id], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get(2)?, r.get(3)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    is_stale(&f.db.integrity(id).unwrap().unwrap(), &files)
}

fn identity(name: &str) -> ManualIdentity {
    serde_json::from_value(serde_json::json!({ "name": name, "source": "user", "set_at": 1 }))
        .unwrap()
}

#[test]
fn everything_survives_a_move() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    std::fs::create_dir_all(f.root("B").join("psx")).unwrap();
    for id in [&three, &night] {
        dress(&mut f, id);
    }
    let (a, b) = (f.root("A"), f.root("B"));
    let mut choices = ArtChoices::default();
    let pin: ArtChoice = serde_json::from_value(serde_json::json!({
        "source": "libretro", "url": "https://example.org/x.png", "chosen_at": 5
    }))
    .unwrap();
    choices.pin(&a.join("PS3/Three"), Media::Cover, pin.clone());
    choices.pin(&a.join("PS/Night.cue"), Media::Cover, pin);
    choices.save(&f.data().join(CHOICES_FILE)).unwrap();
    let mut ids = Overrides::default();
    ids.set(&a.join("PS3/Three"), identity("Three"));
    ids.set(&a.join("PS/Night.cue"), identity("Night"));
    ids.save(&f.data().join(OVERRIDES_FILE)).unwrap();
    let before = (dump(&f, &three), dump(&f, &night));
    assert!(before.0.len() >= 7, "{before:?}");

    set_copy_fault(Some(across));
    let leg = leg(&f, &[&three, &night], "B");
    let report = f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    assert_eq!(report.moved, 2, "{report:?}");
    let settled = f.settle(101);
    assert_eq!((settled.moved.len(), settled.waiting), (2, 0));

    let to = f.id("B");
    assert_eq!(f.row(&three), (to.clone(), "PS3/Three".into(), false));
    assert_eq!(f.row(&night), (to.clone(), "psx/Night.cue".into(), false));
    assert_eq!(
        f.files(&night),
        [
            (to.clone(), "psx/Night.bin".to_string()),
            (to.clone(), "psx/Night.cue".to_string())
        ]
    );
    assert_eq!((dump(&f, &three), dump(&f, &night)), before);
    for id in [&three, &night] {
        assert!(!stale(&f, id), "a good dump stays good");
        let row = f.db.integrity(id).unwrap().unwrap();
        assert_eq!(row.verdict.detail[0].rel_path, f.files(id)[0].1);
    }
    let choices = ArtChoices::read(&f.data().join(CHOICES_FILE));
    let ids = Overrides::read(&f.data().join(OVERRIDES_FILE));
    for rel in ["PS3/Three", "psx/Night.cue"] {
        assert!(choices.slot(&b.join(rel), Media::Cover).is_some(), "{rel}");
        assert!(ids.get(&b.join(rel)).is_some(), "{rel}");
    }
    assert_eq!((choices.len(), ids.len()), (2, 2));
    // A scan of both finds the same games.
    f.rescan("A", 200);
    f.rescan("B", 201);
    assert!(!f.row(&three).2);
    let games: i64 =
        f.db.conn()
            .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
            .unwrap();
    assert_eq!(games, 2);
    assert!(!stale(&f, &night));
}

fn die(stage: CopyStage, path: &Path, at: CopyStage, name: &str) -> Option<io::Error> {
    if stage == at && path.to_string_lossy().ends_with(name) {
        panic!("killed");
    }
    across(stage, path)
}

/// Applies `leg` and dies where `fault` says; the library is opened again.
fn crash(f: &mut Fx, leg: &MoveLeg, fault: coverly_core::write::CopyFault) {
    set_copy_fault(Some(fault));
    let died = catch_unwind(AssertUnwindSafe(|| f.apply(leg, 100)));
    set_copy_fault(None);
    assert!(died.is_err(), "the fault was reached");
    f.db = coverly_core::library::LibraryDb::open(&f.base.join("db")).unwrap();
}

/// Each game is where its files are, whole, and once.
fn check(f: &Fx, id: &str, disk: &str, rel: &str) {
    assert_eq!(f.row(id), (f.id(disk), rel.to_string(), false));
    for (root, file) in f.files(id) {
        assert_eq!(root, f.id(disk));
        assert!(f.root(disk).join(&file).is_file(), "{file}");
    }
}

#[test]
fn crash_at_each_stage_settles() {
    let faults: [(coverly_core::write::CopyFault, &str); 4] = [
        (|s, p| die(s, p, CopyStage::Rename, "Three"), "A"),
        (|s, p| die(s, p, CopyStage::Verify, "a.bin"), "A"),
        // Whole at both: the copy is complete and verified.
        (|s, p| die(s, p, CopyStage::Delete, "PARAM.SFO"), "B"),
        (|s, p| die(s, p, CopyStage::Delete, "c.bin"), "B"),
    ];
    for (n, (fault, disk)) in faults.into_iter().enumerate() {
        let mut f = fx(&["A", "B"]);
        let (three, _) = two_games(&mut f);
        let size = f.plan(&[&three], "B").unwrap().bytes;
        let leg = leg(&f, &[&three], "B");
        crash(&mut f, &leg, fault);
        assert_eq!(f.settle(101).waiting, 0, "case {n}");
        check(&f, &three, disk, "PS3/Three");
        let bytes: usize = tree(&f.root(disk).join("PS3/Three"))
            .iter()
            .map(|(_, b)| b.len())
            .sum();
        assert_eq!(bytes as u64, size, "case {n}: whole where the row points");
    }
}

#[test]
fn half_copied_folder_points_to_source() {
    let mut f = fx(&["A", "B"]);
    let (three, _) = two_games(&mut f);
    let leg = leg(&f, &[&three], "B");
    crash(&mut f, &leg, |s, p| die(s, p, CopyStage::Verify, "b.bin"));
    // A moment earlier: the second file is not journaled yet, so every
    // line there is says finished, and the folder is still a half.
    let job = coverly_core::write::list_jobs(&f.data()).unwrap()[0]
        .job
        .clone();
    let journal = f.data().join("jobs").join(format!("{job}.jsonl"));
    let text = std::fs::read_to_string(&journal).unwrap();
    let kept: Vec<&str> = text.lines().collect();
    assert!(kept.last().unwrap().contains("b.bin"), "{kept:?}");
    std::fs::write(&journal, kept[..kept.len() - 1].join("\n") + "\n").unwrap();
    assert!(f
        .root("B")
        .join("PS3/Three/PS3_GAME/USRDIR/a.bin")
        .is_file());
    f.settle(101);
    check(&f, &three, "A", "PS3/Three");
}

#[test]
fn a_crash_after_the_job_settles_to_the_destination_and_twice_is_the_same() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&three, &night], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    f.db = coverly_core::library::LibraryDb::open(&f.base.join("db")).unwrap();
    f.settle(101);
    let first = (f.row(&three), f.files(&night));
    let again = f.settle(102);
    assert_eq!((again.moved.len(), again.waiting), (0, 0));
    assert_eq!((f.row(&three), f.files(&night)), first);
}

#[test]
fn early_scanned_row_is_replaced() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    dress(&mut f, &night);
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&three, &night], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    // Another process scans both before the rows followed.
    f.rescan("A", 150);
    f.rescan("B", 151);
    assert!(f.row(&night).2, "missing at A meanwhile");
    f.settle(160);
    check(&f, &three, "B", "PS3/Three");
    check(&f, &night, "B", "PS/Night.cue");
    let games: i64 =
        f.db.conn()
            .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
            .unwrap();
    assert_eq!(games, 2);
}

#[test]
fn older_missing_row_is_parked_and_keeps_its_tags() {
    let mut f = fx(&["A", "B"]);
    let (_, night) = two_games(&mut f);
    let old = f.put("B", "PS/Night.cue", b"other");
    f.rescan("B", 11);
    let other = f.game("B", "PS/Night.cue");
    dress_tag(&mut f, &other);
    std::fs::remove_file(old).unwrap();
    f.rescan("B", 12);
    let leg = leg(&f, &[&night], "B");
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    check(&f, &night, "B", "PS/Night.cue");
    let (root, rel, missing) = f.row(&other);
    assert_eq!((root, missing), (f.id("B"), true));
    assert_eq!(rel, format!(".coverly-replaced/{other}"));
    assert_eq!(
        dump(&f, &other)
            .iter()
            .filter(|l| l.starts_with("game_tags"))
            .count(),
        1
    );
    // A library export of it is still one a computer accepts.
    let file = f.base.join("lib.coverly");
    f.db.export_to(&file, Default::default(), &Default::default(), &[], false)
        .unwrap();
    coverly_core::library::export::inspect(&file, &f.base.join("new"), &f.fake, 1).unwrap();
}

fn dress_tag(f: &mut Fx, id: &str) {
    let lib = f.db.library().unwrap().unwrap().id;
    f.db.conn_mut()
        .execute_batch(&format!(
            "INSERT INTO tags VALUES ('t2', '{lib}', 'Old', 'old', 1, 1);
             INSERT INTO game_tags VALUES ('{id}', 't2', 1);"
        ))
        .unwrap();
}

#[test]
fn copied_not_removed_points_to_destination() {
    let mut f = fx(&["A", "B"]);
    let (three, _) = two_games(&mut f);
    let leg = leg(&f, &[&three], "B");
    set_copy_fault(Some(|s, p| match s {
        CopyStage::Delete if p.ends_with("a.bin") => {
            Some(io::Error::from(io::ErrorKind::PermissionDenied))
        }
        _ => across(s, p),
    }));
    let report = f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    assert_eq!(report.items[0].status, ItemStatus::CopiedNotRemoved);
    f.settle(101);
    check(&f, &three, "B", "PS3/Three");
}

#[test]
fn undo_brings_the_row_back() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    dress(&mut f, &night);
    let before = (
        tree(&f.root("A")),
        f.files(&three),
        f.files(&night),
        dump(&f, &night),
    );
    let mut ids = Overrides::default();
    ids.set(&f.root("A").join("PS3/Three"), identity("Three"));
    ids.save(&f.data().join(OVERRIDES_FILE)).unwrap();
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&three, &night], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    f.settle(101);
    f.undo(110);
    let back = f.settle(111);
    assert_eq!((back.moved.len(), back.waiting), (2, 0));
    check(&f, &three, "A", "PS3/Three");
    assert_eq!(
        (
            tree(&f.root("A")),
            f.files(&three),
            f.files(&night),
            dump(&f, &night)
        ),
        before
    );
    assert!(!stale(&f, &night));
    let ids = Overrides::read(&f.data().join(OVERRIDES_FILE));
    assert!(ids.get(&f.root("A").join("PS3/Three")).is_some());
    assert_eq!(tree(&f.root("B")), []);
}

/// The disk fills while the second file is written.
fn full(s: CopyStage, p: &Path) -> Option<io::Error> {
    match s {
        CopyStage::Verify if p.to_string_lossy().contains("b.bin") => {
            Some(io::Error::from(io::ErrorKind::StorageFull))
        }
        _ => across(s, p),
    }
}

#[test]
fn disk_full_pauses_and_resume_finishes_in_the_same_journal() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    let source = tree(&f.root("A").join("PS3/Three"));
    let leg = leg(&f, &[&three, &night], "B");
    set_copy_fault(Some(full));
    let report = f.apply(&leg, 100).unwrap();
    assert!(report.paused.is_some());
    assert_eq!(tree(&f.root("A").join("PS3/Three")), source, "whole");
    f.settle(101);
    check(&f, &three, "A", "PS3/Three");
    check(&f, &night, "A", "PS/Night.cue");

    set_copy_fault(Some(across));
    let again = f.resume(120);
    set_copy_fault(None);
    assert_eq!(again.job, report.job);
    assert_eq!(again.moved, 2, "{again:?}");
    f.settle(121);
    check(&f, &three, "B", "PS3/Three");
    check(&f, &night, "B", "PS/Night.cue");
    assert_eq!(tree(&f.root("B").join("PS3/Three")), source);
}

#[test]
fn failed_verification_fails_only_that_game() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    let leg = leg(&f, &[&three, &night], "B");
    set_copy_fault(Some(|s, p| match s {
        CopyStage::Verify if p.to_string_lossy().contains("b.bin") => {
            Some(io::Error::other("bad read"))
        }
        _ => across(s, p),
    }));
    let report = f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    assert_eq!((report.moved, report.failed), (1, 1), "{report:?}");
    f.settle(101);
    check(&f, &three, "A", "PS3/Three");
    check(&f, &night, "B", "PS/Night.cue");
    assert!(!f.root("B").join("PS3/Three").exists(), "no half game");
}

#[test]
fn settle_waits_for_both_locations() {
    let mut f = fx(&["A", "B"]);
    let (three, _) = two_games(&mut f);
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&three], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    f.unplug("A");
    let out = f.settle(101);
    assert_eq!((out.moved.len(), out.waiting), (0, 1));
    let a = leg.from.clone();
    assert_eq!(f.row(&three), (a, "PS3/Three".into(), false));
    f.plug("A");
    assert_eq!(f.settle(102).waiting, 0);
    check(&f, &three, "B", "PS3/Three");
}

#[test]
fn second_move_while_one_runs_is_import_running() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    let (one, two) = (leg(&f, &[&three], "B"), leg(&f, &[&night], "B"));
    let (row, _lease) = f.db.claim_move(&one, 100).unwrap();
    assert_eq!(row.from_root.as_deref(), Some(one.from.as_str()));
    assert_eq!(row.root_id.as_deref(), Some(one.to.as_str()));
    assert!(matches!(
        f.db.claim_move(&two, 101),
        Err(LibraryDbError::ImportRunning)
    ));
    // Nothing is settled while its process is alive.
    assert_eq!(f.settle(102).moved, []);
}

#[test]
fn a_game_moved_on_is_not_brought_back_by_an_older_move() {
    let mut f = fx(&["A", "B", "C"]);
    let (_, night) = two_games(&mut f);
    let one = leg(&f, &[&night], "B");
    f.apply(&one, 100).unwrap();
    f.settle(101);
    let two = leg(&f, &[&night], "C");
    f.apply(&two, 110).unwrap();
    f.settle(111);
    // The first one is looked at again, and a stranger took its old place.
    f.put("A", "PS/Night.cue", b"stranger");
    f.db.conn_mut()
        .execute("UPDATE imports SET settled = 0", [])
        .unwrap();
    f.settle(120);
    check(&f, &night, "C", "PS/Night.cue");
}

/// The drive the games went to is pulled right after: they are there, not
/// missing, and a disk that keeps coarser times does not spoil a check.
#[test]
fn a_game_that_arrived_follows_its_drive_when_it_leaves() {
    let mut f = fx(&["A", "B"]);
    let (_, night) = two_games(&mut f);
    dress(&mut f, &night);
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&night], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    f.unplug("B");
    f.rescan("A", 101);
    assert!(f.row(&night).2, "gone from A");
    let out = f.settle(102);
    assert_eq!((out.moved.len(), out.waiting), (1, 1));
    assert_eq!(f.row(&night), (f.id("B"), "PS/Night.cue".into(), false));
    let missing = |f: &Fx| -> i64 {
        f.db.conn()
            .query_row(
                "SELECT count(*) FROM files WHERE game_id = ?1 AND missing_since IS NOT NULL",
                [&night],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(missing(&f), 0);
    assert_eq!(f.settle(103).moved.len(), 0);

    f.plug("B");
    for name in ["Night.cue", "Night.bin"] {
        let file = std::fs::File::options()
            .write(true)
            .open(f.root("B").join("PS").join(name))
            .unwrap();
        let at = file.metadata().unwrap().modified().unwrap();
        // exFAT keeps hundredths of a second.
        let ns = at
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos();
        file.set_modified(at - std::time::Duration::from_nanos(u64::from(ns % 10_000_000)))
            .unwrap();
    }
    assert_eq!(f.settle(104).waiting, 0);
    f.rescan("B", 105);
    check(&f, &night, "B", "PS/Night.cue");
    assert!(!stale(&f, &night), "a good dump stays good");
}

#[test]
fn a_game_whose_copy_is_not_recorded_waits_for_its_drive() {
    let mut f = fx(&["A", "B"]);
    let (_, night) = two_games(&mut f);
    set_copy_fault(Some(across));
    let leg = leg(&f, &[&night], "B");
    f.apply(&leg, 100).unwrap();
    set_copy_fault(None);
    // Deleted by hand, for all the journal can tell.
    let job = coverly_core::write::list_jobs(&f.data()).unwrap()[0]
        .job
        .clone();
    std::fs::remove_file(f.data().join("jobs").join(format!("{job}.jsonl"))).unwrap();
    f.unplug("B");
    let out = f.settle(101);
    assert_eq!((out.moved.len(), out.waiting), (0, 1));
    assert_eq!(f.row(&night).0, f.id("A"));
}

/// How many tags the game has.
fn tags(f: &Fx, id: &str) -> usize {
    let all = dump(f, id);
    all.iter().filter(|l| l.starts_with("game_tags")).count()
}

/// A loose game moved to `B` and settled, then another dump of the same
/// name at `A`, scanned and tagged.
fn a_stranger_took_its_place() -> (Fx, String, String) {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SNES/Aurora.sfc", &[1; 1000]);
    f.rescan("A", 10);
    let aurora = f.game("A", "SNES/Aurora.sfc");
    dress(&mut f, &aurora);
    let leg = leg(&f, &[&aurora], "B");
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    f.put("A", "SNES/Aurora.sfc", &[2; 1000]);
    f.rescan("A", 105);
    let other = f.game("A", "SNES/Aurora.sfc");
    assert_ne!(other, aurora);
    dress_tag(&mut f, &other);
    (f, aurora, other)
}

#[test]
fn undo_with_the_old_place_taken_keeps_both_games() {
    let (mut f, aurora, other) = a_stranger_took_its_place();
    f.undo(110);
    f.settle(111);
    f.rescan("A", 112);
    f.rescan("B", 113);
    check(&f, &aurora, "B", "SNES/Aurora.sfc");
    check(&f, &other, "A", "SNES/Aurora.sfc");
    assert_eq!((tags(&f, &aurora), tags(&f, &other)), (1, 1));
}

#[test]
fn undo_that_finds_nothing_leaves_the_game_that_took_its_place() {
    let (mut f, aurora, other) = a_stranger_took_its_place();
    std::fs::remove_file(f.root("B").join("SNES/Aurora.sfc")).unwrap();
    f.undo(110);
    f.settle(111);
    f.rescan("A", 112);
    f.rescan("B", 113);
    check(&f, &other, "A", "SNES/Aurora.sfc");
    assert_eq!((tags(&f, &aurora), tags(&f, &other)), (1, 1));
    assert!(f.row(&aurora).2, "missing, with its tag");
}

#[test]
fn an_undo_nobody_recorded_is_noticed() {
    let mut f = fx(&["A", "B"]);
    let (_, night) = two_games(&mut f);
    dress(&mut f, &night);
    let leg = leg(&f, &[&night], "B");
    let job = f.apply(&leg, 100).unwrap().job.unwrap();
    f.settle(101);
    // The process dies right after the journal is undone.
    f.undo_job(&job);
    let out = f.settle(110);
    assert_eq!((out.moved.len(), out.waiting), (1, 0));
    f.rescan("A", 111);
    f.rescan("B", 112);
    check(&f, &night, "A", "PS/Night.cue");
    assert_eq!(tags(&f, &night), 1);
    let row = f.db.recent_imports(1).unwrap().remove(0);
    assert_eq!(
        row.status,
        coverly_core::library::import::ImportStatus::Undone
    );
}

/// What was said about a row that a scan made too early is not lost.
#[test]
fn an_early_scanned_row_leaves_its_tags_to_the_game() {
    let mut f = fx(&["A", "B"]);
    let (_, night) = two_games(&mut f);
    dress(&mut f, &night);
    let leg = leg(&f, &[&night], "B");
    f.apply(&leg, 100).unwrap();
    f.rescan("A", 150);
    f.rescan("B", 151);
    let early = f.game("B", "PS/Night.cue");
    assert_ne!(early, night);
    dress_tag(&mut f, &early);
    f.settle(160);
    check(&f, &night, "B", "PS/Night.cue");
    assert_eq!(tags(&f, &night), 2);
}

#[test]
fn a_parked_game_is_no_problem_of_its_location() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SNES/Aurora.sfc", &[1; 1000]);
    let old = f.put("B", "SNES/Aurora.sfc", &[2; 900]);
    f.rescan("A", 10);
    f.rescan("B", 11);
    std::fs::remove_file(old).unwrap();
    f.rescan("B", 12);
    let aurora = f.game("A", "SNES/Aurora.sfc");
    let leg = leg(&f, &[&aurora], "B");
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    f.rescan("B", 102);
    let problems = f.db.location_problems(&f.id("B")).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
}

/// Totals follow every settled game, counted once at the end.
#[test]
fn totals_follow_the_games() {
    let mut f = fx(&["A", "B"]);
    let (three, night) = two_games(&mut f);
    let leg = leg(&f, &[&three, &night], "B");
    f.apply(&leg, 100).unwrap();
    f.settle(101);
    let games = |f: &Fx| -> Vec<i64> {
        let mut st =
            f.db.conn()
                .prepare("SELECT games FROM roots ORDER BY position")
                .unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    };
    assert_eq!(games(&f), [0, 2]);
    f.undo(110);
    f.settle(111);
    assert_eq!(games(&f), [2, 0]);
}
