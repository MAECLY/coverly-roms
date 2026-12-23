//! The discs of a game are not split by one of them that does not leave,
//! whatever they are called: copies that leave a place together, and whose
//! names differ in one short part, stay when one of them does. Other games
//! are not held back.

mod dedupe_fx;

use std::fs;
use std::io::{Error, ErrorKind};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use coverly_core::dedupe::*;
use coverly_core::disc::testing as dt;
use coverly_core::identify::sniff::fixtures as sniff;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::{
    list_jobs, set_copy_fault, undo_job_with, CopyStage, Fingerprint, WriteError,
};
use dedupe_fx::{fx_new, Fx};

/// Ways to name the two discs of a game, `{}` being the game.
const SCHEMES: [(&str, &str); 102] = [
    ("{} (Disc 1)", "{} (Disc 2)"),
    ("{} (Disc A)", "{} (Disc B)"),
    ("{} Disc1", "{} Disc2"),
    ("{} CD-1", "{} CD-2"),
    ("{} (CD-ROM 1)", "{} (CD-ROM 2)"),
    ("{} Vol. 1", "{} Vol. 2"),
    ("{} (Vol 1)", "{} (Vol 2)"),
    ("{} Part 1", "{} Part 2"),
    ("{} (Part 1)", "{} (Part 2)"),
    ("{} (Part 1 of 2)", "{} (Part 2 of 2)"),
    ("{} pt1", "{} pt2"),
    ("{} 1", "{} 2"),
    ("{}1", "{}2"),
    ("{}-1", "{}-2"),
    ("{}.1", "{}.2"),
    ("{}a", "{}b"),
    ("{} A", "{} B"),
    ("{}-A", "{}-B"),
    ("{} (A)", "{} (B)"),
    ("{} [A]", "{} [B]"),
    ("{} #1", "{} #2"),
    ("{} No.1", "{} No.2"),
    ("{} (1st Disc)", "{} (2nd Disc)"),
    ("{} 1st disc", "{} 2nd disc"),
    ("{} First Disc", "{} Second Disc"),
    ("{} (Disc 1-2)", "{} (Disc 2-2)"),
    ("{} (1-2)", "{} (2-2)"),
    ("{} (1_2)", "{} (2_2)"),
    ("{} [1-2]", "{} [2-2]"),
    ("{} 1of2", "{} 2of2"),
    ("{} (01)", "{} (02)"),
    ("{}_01", "{}_02"),
    ("{}_a", "{}_b"),
    ("{} (Disc 1) (USA)", "{} (Disc 2) (USA)"),
    ("{} (USA) (Disc 1) (Rev 1)", "{} (USA) (Disc 2)"),
    ("{} (Rev 1) (Disc 1)", "{} (Disc 2)"),
    ("{} (USA) (v1.0) (Disc 1)", "{} (USA) (v1.1) (Disc 2)"),
    ("{} (En,Fr) (Disc 1)", "{} (En,Fr) (Disc 2)"),
    ("{} (En,Fr) (Disc 1)", "{} (Disc 2) (En,Fr)"),
    ("{} (USA) (Disc 1)", "{} (Disc 2)"),
    ("{} (Install Disc)", "{} (Play Disc)"),
    ("{} (Disc 1 - Install)", "{} (Disc 2 - Play)"),
    ("{} (Arcade Mode)", "{} (Simulation Mode)"),
    ("{} - Arcade Disc", "{} - Simulation Disc"),
    ("{} (Game Disc)", "{} (Bonus)"),
    ("{} (Teil 1)", "{} (Teil 2)"),
    ("{} (Disque 1)", "{} (Disque 2)"),
    ("{} (Disco 1)", "{} (Disco 2)"),
    ("{} (Disco Uno)", "{} (Disco Dos)"),
    ("{} (CD Uno)", "{} (CD Dos)"),
    ("{} (Диск 1)", "{} (Диск 2)"),
    ("{} ディスク1", "{} ディスク2"),
    ("{} (DISC 1)", "{} (disc 2)"),
    ("{} (Disc1)", "{} (Disc 2)"),
    ("{} (Dise 1)", "{} (Disc 2)"),
    ("Disc 1/{}", "Disc 2/{}"),
    ("{} (Disc 1)/{}", "{} (Disc 2)/{}"),
    ("{}/Disc 1/{} (1)", "{}/Disc 2/{} (2)"),
    ("{}/CD1/{}_1", "{}/CD2/{}_2"),
    ("{}/CD1/{} D1", "{}/CD2/{} D2"),
    ("{}/Disc 1/{}a", "{}/Disc 2/{}b"),
    ("{}/Disc 1/image", "{}/Disc 2/image"),
    ("{}/1/{}", "{}/2/{}"),
    ("{}/D1/{}", "{}/D2/{}"),
    ("{} (1)/{}", "{} (2)/{}"),
    ("{}/Disc 1/{} (Disc 1)", "{}/Disc 2/{} (Disc 2)"),
    ("{} CD1/{} CD1", "{} CD2/{} CD2"),
    ("{} CD1/a", "{} CD2/b"),
    ("{}/Disc 1/SLUS_010.01", "{}/Disc 2/SLUS_010.02"),
    ("SLUS-01001", "SLUS-01002"),
    ("SLUS-01001 {}", "SLUS-01002 {}"),
    ("{} [SLUS-01001]", "{} [SLUS-01002]"),
    ("{} (SLUS-01001)", "{} (SLUS-01002)"),
    ("{} SLUS01001", "{} SLUS01002"),
    ("SLUS_010.01.{} CD1", "SLUS_010.02.{} CD2"),
    ("{}", "{} (Disc 2)"),
    ("{}", "{} CD2"),
    ("{}", "{} (2)"),
    ("{}", "{} 2"),
    ("{}", "{}_2"),
    ("{}", "{} D2"),
    ("{}", "{} - 2"),
    ("{}", "{}-2"),
    ("{} (USA)", "{} (USA) (2)"),
    ("{}/{}", "{}/{} (2)"),
    ("cd1", "cd2"),
    ("d1", "d2"),
    ("1", "2"),
    ("{} I", "{} II"),
    ("{} (I)", "{} (II)"),
    ("{} (One)", "{} (Two)"),
    ("{} disc one", "{} disc two"),
    ("1. {}", "2. {}"),
    ("01 {}", "02 {}"),
    ("(1) {}", "(2) {}"),
    ("Disc 1 - {}", "Disc 2 - {}"),
    ("CD1 {}", "CD2 {}"),
    ("[CD1] {}", "[CD2] {}"),
    ("{} (Leon)", "{} (Claire)"),
    ("{} (Disc 1) (Leon)", "{} (Disc 2) (Claire)"),
    ("{} - Leon Disc", "{} - Claire Disc"),
    ("{} (Black Disc)", "{} (White Disc)"),
];

fn disc(n: u8) -> Vec<u8> {
    let cnf = format!("BOOT = cdrom:\\SLUS_010.0{n};1\r\nTCB = 4\r\nEVENT = 10\r\n");
    dt::IsoBuilder::new("PLAYSTATION")
        .file("SYSTEM.CNF;1", cnf.as_bytes())
        .file("DATA.BIN;1", &vec![n; 60_000])
        .build()
}

/// Other bytes near the end, and the time it had.
fn damage(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let time = fs::metadata(path).unwrap().modified().unwrap();
    let at = bytes.len() - 3000;
    bytes[at..at + 64].iter_mut().for_each(|b| *b ^= 0x55);
    fs::write(path, bytes).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// Copies of `names` in place `A`, which stay, and in `B`, which leave.
fn copies(f: &Fx, names: &[&str]) -> [Vec<PathBuf>; 2] {
    ["A", "B"].map(|place| {
        let one = |(n, name): (usize, &&str)| {
            let name = name.replace("{}", "Final Quest");
            f.put(place, &format!("PS1/{name}.iso"), &disc(n as u8 + 1))
        };
        names.iter().enumerate().map(one).collect()
    })
}

fn bin(f: &Fx) -> FakeTrash {
    FakeTrash::new(f.base.join("trash"))
}

/// Which of `paths` are there.
fn there(paths: &[PathBuf]) -> Vec<bool> {
    paths.iter().map(|p| p.is_file()).collect()
}

fn said(report: &DedupeReport, reason: &DedupeSkip) -> usize {
    let is = |o: &&DedupeOutcome| matches!(&o.status, DedupeItemStatus::Skipped { reason: r } if r == reason);
    report.outcomes.iter().filter(is).count()
}

#[test]
fn a_disc_that_stays_keeps_the_others_whatever_they_are_called() {
    let mut split = Vec::new();
    for (one, two) in SCHEMES {
        for trash in [false, true] {
            let f = fx_new();
            let [_, leave] = copies(&f, &[one, two]);
            damage(&leave[1]);
            let report = f.apply(&f.plan_with(trash));
            if there(&leave) != [true, true] {
                split.push(format!("{one} + {two}, trash {trash}: {report:?}"));
            }
        }
    }
    assert!(split.is_empty(), "{} {split:#?}", split.len());
}

/// Which copy of each game stays, by the place it is in.
fn kept(plan: &DedupePlan) -> Vec<(String, &'static str)> {
    let one = |g: &DupGroup| {
        let stays = &g.members[g.keeper].unit;
        let place = if stays.primary.components().any(|c| c.as_os_str() == "B") {
            "B"
        } else {
            "A"
        };
        (
            stays
                .primary
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            place,
        )
    };
    let mut out: Vec<_> = plan.groups.iter().map(one).collect();
    out.sort();
    out
}

/// A save beside `rom`.
fn save_beside(rom: &Path, byte: u8) -> PathBuf {
    let save = rom.with_extension("srm");
    fs::write(&save, vec![byte; 8192]).unwrap();
    save
}

/// Two whole copies of a game, and the second disc was played in the newer
/// one: the discs stay in one folder, with the save.
#[test]
fn a_save_does_not_split_a_game_whatever_it_is_called() {
    let mut split = Vec::new();
    for (at, (one, two)) in SCHEMES.into_iter().enumerate() {
        let f = fx_new();
        let [old, new] = copies(&f, &[one, two]);
        let save = save_beside(&new[1], 5);
        let report = f.apply(&f.plan_with(at % 2 == 0));
        let whole = [&old, &new].map(|discs| there(discs) == [true, true]);
        if !whole[1] || !save.is_file() || (!whole[0] && there(&old) != [false, false]) {
            split.push(format!(
                "{one} + {two}: {:?} {report:?}",
                [&old, &new].map(|d| there(d))
            ));
        }
    }
    assert!(split.is_empty(), "{} {split:#?}", split.len());
}

/// The oldest copy of each disc is in another folder: nothing but the dates
/// chose, and the discs stay together all the same.
#[test]
fn dates_do_not_split_a_game_whatever_it_is_called() {
    let mut split = Vec::new();
    for (one, two) in SCHEMES {
        let f = fx_new();
        let [old, new] = copies(&f, &[one, two]);
        coverly_core::dedupe::testing::pin_mtime(&new[1], 0);
        coverly_core::dedupe::testing::pin_mtime(&old[1], 90_000);
        let report = f.apply(&f.plan_with(false));
        let whole = [&old, &new].map(|discs| there(discs) == [true, true]);
        if whole == [false, false] {
            split.push(format!("{one} + {two}: {report:?}"));
        }
    }
    assert!(split.is_empty(), "{} {split:#?}", split.len());
}

/// One game of a series was played in the backup: the ones that only a date
/// chose stay beside it, and every spare copy still leaves.
#[test]
fn a_series_stays_where_one_of_it_was_played() {
    let f = fx_new();
    let names = ["Ape Escape", "Tekken 1", "Tekken 2", "Tekken 3"];
    let [old, new] = copies(&f, &names);
    save_beside(&new[2], 5);
    let plan = f.plan_with(false);
    let want = [
        ("Ape Escape", "A"),
        ("Tekken 1", "B"),
        ("Tekken 2", "B"),
        ("Tekken 3", "B"),
    ];
    assert_eq!(kept(&plan), want.map(|(name, at)| (name.to_string(), at)));
    let moved = plan
        .groups
        .iter()
        .filter(|g| g.reason == KeepReason::SameFolder);
    assert_eq!(moved.count(), 2);
    let report = f.apply(&plan);
    assert_eq!(there(&old), [true, false, false, false], "{report:#?}");
    assert_eq!(there(&new), [false, true, true, true], "{report:#?}");
}

/// Each disc was played in another folder: both copies stay whole, and the
/// plan says why. The one with nothing to do with them leaves.
#[test]
fn discs_played_in_two_folders_are_left_alone() {
    let f = fx_new();
    let [old, new] = copies(
        &f,
        &["Quest Part 1", "Quest Part 2", "Quest Part 3", "Tekken"],
    );
    save_beside(&old[0], 4);
    save_beside(&new[1], 5);
    let plan = f.plan_with(false);
    let held = GroupAction::ReportOnly {
        why: ReportWhy::SplitsSet,
    };
    assert_eq!(plan.groups.iter().filter(|g| g.action == held).count(), 3);
    f.apply(&plan);
    assert_eq!(there(&old), [true; 4]);
    assert_eq!(there(&new), [true, true, true, false]);
}

/// The user picks the copy of one disc: the other follows, and goes back
/// with it.
#[test]
fn the_other_disc_follows_a_pick() {
    let f = fx_new();
    copies(&f, &["Quest Part 1", "Quest Part 2"]);
    let mut plan = f.plan_with(false);
    let places = |plan: &DedupePlan| kept(plan).into_iter().map(|(_, at)| at).collect::<Vec<_>>();
    assert_eq!(places(&plan), ["A", "A"]);
    f.env(&bin(&f), |e| {
        for place in ["B", "A"] {
            let g = &plan.groups[0];
            let is_it = |m: &Member| m.unit.primary.components().any(|c| c.as_os_str() == "B");
            let pick = g.members.iter().position(|m| is_it(m) == (place == "B"));
            let group = g.id;
            set_keeper(&mut plan, group, pick.unwrap(), e.cache).unwrap();
            assert_eq!(places(&plan), [place, place]);
            assert!(plan.groups.iter().all(|g| g.action == GroupAction::Act));
        }
    });
}

/// Three copies of the first disc, in `A`, `B` and `C`, and two of the second,
/// in `C` and `D`.
fn three_copies(f: &Fx) -> ([PathBuf; 3], [PathBuf; 2]) {
    let put = |place: &str, n| f.put(place, &format!("PS1/Quest Part {n}.iso"), &disc(n));
    let one = ["A", "B", "C"].map(|place| put(place, 1));
    (one, ["C", "D"].map(|place| put(place, 2)))
}

/// Two copies of a disc with one save tie, and the third, without it, is
/// beside the other disc: it doesn't take the place of a copy with the save.
#[test]
fn a_copy_without_the_save_does_not_stay_to_be_beside_the_other_disc() {
    let f = fx_new();
    let (one, two) = three_copies(&f);
    let saves = [&one[0], &one[1]].map(|rom| save_beside(rom, 5));
    save_beside(&two[0], 6);
    let plan = f.plan_with(false);
    let report = f.apply(&plan);
    assert_eq!(there(&one), [true; 3], "{report:#?}");
    assert_eq!(there(&two), [true; 2], "{report:#?}");
    assert_eq!(there(&saves), [true; 2], "{report:#?}");
}

/// The same with play time in the game list.
#[test]
fn a_copy_never_played_does_not_stay_to_be_beside_the_other_disc() {
    let mut f = fx_new();
    f.profile.gamelist = true;
    let (one, two) = three_copies(&f);
    let game = |at: &str, n: u8| {
        format!("<game><path>./{at}Quest Part {n}.iso</path><playcount>3</playcount></game>")
    };
    let list = [game("", 1), game("B/", 1), game("C/", 2)].concat();
    let xml = format!("<?xml version=\"1.0\"?><gameList>{list}</gameList>");
    fs::write(f.root().join("PS1/gamelist.xml"), xml).unwrap();
    let plan = f.plan_with(false);
    let report = f.apply(&plan);
    assert_eq!(there(&one), [true; 3], "{report:#?}");
    assert_eq!(there(&two), [true; 2], "{report:#?}");
}

/// With the save in the copy beside the other disc too, it stays.
#[test]
fn a_copy_with_the_save_too_stays_beside_the_other_disc() {
    let f = fx_new();
    let (one, two) = three_copies(&f);
    one.iter().for_each(|rom| {
        save_beside(rom, 5);
    });
    save_beside(&two[0], 6);
    let report = f.apply(&f.plan_with(false));
    assert_eq!(there(&one), [false, false, true], "{report:#?}");
    assert_eq!(there(&two), [true, false], "{report:#?}");
}

/// What the user picked for one disc is not changed by a pick, or a skip, of
/// the other one, nor in the next plan, which remembers it.
#[test]
fn a_picked_disc_is_not_moved_by_another_pick() {
    let f = fx_new();
    let [old, new] = copies(&f, &["Quest Part 1", "Quest Part 2"]);
    let mut plan = f.plan_with(false);
    let find = |plan: &DedupePlan, path: &Path| {
        let at = |g: &DupGroup| g.members.iter().position(|m| m.unit.primary == path);
        (plan.groups.iter())
            .find_map(|g| Some((g.id, at(g)?)))
            .unwrap()
    };
    let stays = |plan: &DedupePlan, path: &Path| {
        let (id, m) = find(plan, path);
        let g = plan.groups.iter().find(|g| g.id == id).unwrap();
        (g.keeper == m, g.reason.clone())
    };
    let picked = (true, KeepReason::UserChoice);
    f.env(&bin(&f), |e| {
        let (id, m) = find(&plan, &new[0]);
        set_keeper(&mut plan, id, m, e.cache).unwrap();
        for other in [&old[1], &new[1], &old[1]] {
            let (id, m) = find(&plan, other);
            set_keeper(&mut plan, id, m, e.cache).unwrap();
            assert_eq!(stays(&plan, &new[0]), picked);
            assert_eq!(stays(&plan, other), picked);
        }
    });
    let again = f.plan_with(false);
    assert_eq!(stays(&again, &new[0]), picked);
    assert_eq!(stays(&again, &old[1]), picked);
    f.apply(&again);
    assert_eq!([there(&old), there(&new)], [[true; 2], [true; 2]]);
}

/// A disc in its own folder is beside the other one, and copies all in one
/// folder are not moved to it.
#[test]
fn discs_in_their_own_folders_are_in_one_place() {
    let f = fx_new();
    let put = |rel: &str, n| f.put("A", &format!("PS1/{rel}.iso"), &disc(n));
    let old = [put("Quest Part 1/Quest", 1), put("Quest Part 2/Quest", 2)];
    let new = [put("bk/Quest Part 1", 1), put("bk/Quest Part 2", 2)];
    let plan = f.plan_with(false);
    f.apply(&plan);
    assert_eq!(there(&old), [true, true]);
    assert_eq!(there(&new), [false, false]);
}

/// A Trash that kills the job at the second file.
struct Kills(FakeTrash);

static LEFT: AtomicUsize = AtomicUsize::new(0);

fn kill_at_the_second() {
    assert!(LEFT.fetch_add(1, Ordering::SeqCst) == 0, "killed");
}

impl TrashBackend for Kills {
    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        kill_at_the_second();
        self.0.trash(path)
    }
    fn find(&self, of: &Path, name: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.0.find(of, name, fp)
    }
    fn available(&self, _: &Path) -> bool {
        true
    }
    fn holds(&self, of: &Path, at: &Path) -> bool {
        self.0.holds(of, at)
    }
}

/// The job is killed with one disc gone, and the other can't follow any
/// more when it goes on: the one that left comes back.
#[test]
fn a_job_that_goes_on_brings_the_disc_back_whatever_it_is_called() {
    let mut split = Vec::new();
    for (one, two) in SCHEMES {
        for trash in [false, true] {
            let f = fx_new();
            let [stay, leave] = copies(&f, &[one, two]);
            let plan = f.plan_with(trash);
            LEFT.store(0, Ordering::SeqCst);
            if !trash {
                set_copy_fault(Some(|stage, _| {
                    if stage == CopyStage::Rename {
                        kill_at_the_second();
                    }
                    None::<Error>
                }));
            }
            let died = catch_unwind(AssertUnwindSafe(|| {
                f.env(&Kills(bin(&f)), |e| {
                    apply_dedupe(&plan, &DedupeDecisions::default(), e)
                })
            }));
            set_copy_fault(None);
            assert!(died.is_err(), "{one}");
            let gone = there(&leave);
            assert_eq!(gone.iter().filter(|here| **here).count(), 1, "{one}");
            damage(&stay[gone.iter().position(|here| *here).unwrap()]);
            let job = list_jobs(&f.base.join("data")).unwrap()[0].job.clone();
            let report = f.env(&bin(&f), |e| resume_dedupe(&job, e)).unwrap();
            if there(&leave) != [true, true] {
                split.push(format!("{one} + {two}, trash {trash}: {report:?}"));
            }
        }
    }
    assert!(split.is_empty(), "{} {split:#?}", split.len());
}

/// One disc is open in the quarantine, on another disk, when the job is
/// undone: the game waits whole there, and comes back whole once it is closed.
#[test]
fn an_undo_does_not_split_a_game_that_is_open_whatever_it_is_called() {
    let mut split = Vec::new();
    for (at, (one, two)) in SCHEMES.into_iter().enumerate() {
        let n = at % 2;
        let f = fx_new();
        let [_, leave] = copies(&f, &[one, two]);
        set_copy_fault(Some(|stage, _| {
            (stage == CopyStage::Rename).then(|| Error::from(ErrorKind::CrossesDevices))
        }));
        let report = f.apply(&f.plan_with(false));
        assert_eq!(there(&leave), [false, false], "{one} {report:#?}");
        let job = report.job.unwrap();
        let rel = leave[n].strip_prefix(f.root()).unwrap();
        let played = f.root().join("_Duplicados").join(rel);
        let held = fs::File::options().read(true).write(true).open(&played);
        let undo = || undo_job_with(&f.base.join("data"), &job, &bin(&f));
        let first = undo();
        let waits = there(&leave) == [false, false];
        let named = matches!(&first, Err(WriteError::Unfinished { left, open, .. })
            if *open == [played.clone()] && left.len() == 2);
        drop(held.unwrap());
        let second = undo();
        set_copy_fault(None);
        if !waits || !named || there(&leave) != [true, true] {
            split.push(format!("{one} + {two}, disc {n}: {first:?} {second:?}"));
        }
    }
    assert!(split.is_empty(), "{} {split:#?}", split.len());
}

/// Games of one series, revisions, regions and hacks: each one is a whole
/// duplicate and leaves, as the plan says.
const GAMES: [&[&str]; 6] = [
    &["Tekken", "Tekken 2", "Tekken 3"],
    &["Quest (USA)", "Quest (Europe)", "Quest (Japan)"],
    &["Quest (USA)", "Quest (USA) (Rev 1)", "Quest (USA) (Rev 2)"],
    &["Quest (En,Fr)", "Quest (Es,It)"],
    &["Quest [h1]", "Quest [h2]", "Quest [T+Spa]"],
    &["Quest (Hack 1)", "Quest (Hack 2)", "Quest (Hack 3)"],
];

#[test]
fn games_that_only_look_alike_leave() {
    for names in GAMES {
        for trash in [false, true] {
            let f = fx_new();
            let [stay, leave] = copies(&f, names);
            let plan = f.plan_with(trash);
            assert!(plan.together.is_empty(), "{names:?}");
            // The plan never lets a hack of a disc leave.
            if names[0].contains("[h") || names[0].contains("Hack") {
                assert!(plan.groups.iter().all(|g| g.action != GroupAction::Act));
                continue;
            }
            assert!(plan.groups.iter().all(|g| g.action == GroupAction::Act));
            let report = f.apply(&plan);
            assert!(there(&stay).iter().all(|here| *here), "{names:?}");
            assert!(!there(&leave).contains(&true), "{names:?} {report:#?}");
            let job = report.job.unwrap();
            undo_job_with(&f.base.join("data"), &job, &bin(&f)).unwrap();
            assert!(there(&leave).iter().all(|here| *here), "{names:?}");
        }
    }
}

/// One of them is refused: what is known not to be a disc of the same game
/// still leaves.
#[test]
fn another_game_is_not_held_back() {
    let apart: [&[&str]; 6] = [
        GAMES[1],
        GAMES[2],
        GAMES[3],
        &["Crash Bash", "Tekken 3", "Ape Escape"],
        &["Tekken", "Crash", "Vagrant"],
        &["Tekken/Tekken", "Crash/Crash", "Vagrant/Vagrant"],
    ];
    for names in apart {
        let f = fx_new();
        let [_, leave] = copies(&f, names);
        let plan = f.plan_with(false);
        damage(&leave[0]);
        let report = f.apply(&plan);
        let mut want = vec![false; names.len()];
        want[0] = true;
        assert_eq!(there(&leave), want, "{names:?} {report:#?}");
        assert_eq!(said(&report, &DedupeSkip::SetStays), 0);
    }
}

/// What the rule costs: a sequel beside one that is refused stays too, and
/// the result says so. Nothing else is held back.
#[test]
fn a_sequel_beside_a_refused_one_stays() {
    let f = fx_new();
    let [_, leave] = copies(&f, &["Tekken 2", "Tekken 3", "Ape Escape"]);
    let plan = f.plan_with(false);
    damage(&leave[0]);
    let report = f.apply(&plan);
    assert_eq!(there(&leave), [true, true, false], "{report:#?}");
    assert_eq!(said(&report, &DedupeSkip::SetStays), 1);
}

/// Another copy of the first disc beside a set that the plan knows is not of
/// it: the set has its own.
#[test]
fn a_loose_copy_does_not_hold_a_known_set_back() {
    let f = fx_new();
    let names = ["Quest (Disc 1)", "Quest (Disc 2)"];
    let [_, leave] = copies(&f, &names);
    let loose = f.put("B", "PS1/Quest (USA) (Install).iso", &disc(1));
    let plan = f.plan_with(false);
    assert_eq!(plan.together.len(), 1);
    damage(&loose);
    let report = f.apply(&plan);
    assert_eq!(there(&leave), [false, false], "{report:#?}");
    assert!(loose.is_file());
}

/// More games than a game has discs are a series, and none waits for another.
#[test]
fn a_long_series_is_no_set() {
    let names: Vec<String> = (1..=13).map(|n| format!("Karaoke {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let f = fx_new();
    let [_, leave] = copies(&f, &names);
    let plan = f.plan_with(false);
    damage(&leave[4]);
    f.apply(&plan);
    assert_eq!(there(&leave).iter().filter(|here| **here).count(), 1);
}

/// Two copies of one game are no discs, nor are the numbers of cartridges.
#[test]
fn copies_and_cartridges_are_not_held_back() {
    let f = fx_new();
    f.put("A", "PS1/Quest.iso", &disc(1));
    let extra = ["Quest (1)", "Quest (2)"];
    let extra = extra.map(|n| f.put("B", &format!("PS1/{n}.iso"), &disc(1)));
    let plan = f.plan_with(false);
    damage(&extra[0]);
    f.apply(&plan);
    assert_eq!(there(&extra), [true, false]);

    let f = fx_new();
    let cart = |place: &str, n: u8| {
        let name = format!("GBA/Quest (Hack {n}).gba");
        f.put(place, &name, &sniff::gba_tagged(n))
    };
    let _stay = [1, 2].map(|n| cart("A", n));
    let leave = [1, 2].map(|n| cart("B", n));
    let plan = f.plan_with(false);
    fs::write(&leave[0], b"other").unwrap();
    f.apply(&plan);
    assert_eq!(there(&leave), [true, false]);
}

/// A full disk is no refusal: nothing is lost and the rest waits.
#[test]
fn a_series_waits_whole_for_a_full_disk() {
    let f = fx_new();
    let [_, leave] = copies(&f, &["Tekken 2", "Tekken 3"]);
    let plan = f.plan_with(false);
    set_copy_fault(Some(|stage, path| match stage {
        CopyStage::Rename if path.ends_with("Tekken 3.iso") => {
            Some(Error::from(ErrorKind::StorageFull))
        }
        _ => None,
    }));
    let report = f.apply(&plan);
    set_copy_fault(None);
    assert!(report.paused.is_some(), "{report:#?}");
    assert_eq!(report.resumable.len(), 2);
    let job = report.job.unwrap();
    f.env(&bin(&f), |e| resume_dedupe(&job, e)).unwrap();
    assert_eq!(there(&leave), [false, false]);
}
