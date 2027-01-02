//! Going on with a copy that stopped (devices spec V8, V34, V44).

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

use copying::{
    borrowed, bytes, card_moves_at, each_kind, files_of, folder_game, library_moves_at, once_at,
    small, spoil, Copying,
};
use coverly_core::devices::copy::{set_copy_cut, Act, CopyReport, CopyWhy, Paused, Step};
use coverly_core::devices::journal::{device_job, GameState};
use coverly_core::devices::resume::{looks_as_left, resume_copy, Left, LeftSays};
use coverly_core::devices::DeviceError;
use devices_fx::{copy_tree, noise, put, tree, T};

const STEPS: [Step; 13] = [
    Step::Opened,
    Step::Folder,
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Ready,
    Step::Naming,
    Step::Named,
    Step::NamesFlushed,
    Step::Done,
    Step::Stored,
];

fn resume_as(c: &mut Copying, job: &str, yes: bool) -> Result<CopyReport, DeviceError> {
    let leave = match yes {
        true => c.try_leave()?,
        false => c.proven_leave()?,
    };
    c.with(|db, env| resume_copy(db, leave, job, env))
}

fn resume(c: &mut Copying) -> CopyReport {
    let job = c.job_id();
    resume_as(c, &job, true).unwrap()
}

fn rows(c: &Copying) -> Vec<String> {
    let mut q = (c.p.f.db.conn())
        .prepare("SELECT rel_path || size || sha1 || verified FROM device_left ORDER BY 1")
        .unwrap();
    let rows = q.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn whole() -> (BTreeMap<String, Option<Vec<u8>>>, Vec<String>) {
    let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
    c.copy();
    (bytes(&c), rows(&c))
}

#[test]
fn from_a_cut_at_each_step_the_end_is_the_same() {
    let end = whole();
    let mut cuts = 0;
    for step in STEPS {
        for n in 0..12 {
            let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
            if !c.cut(step, n) {
                break;
            }
            cuts += 1;
            let report = resume(&mut c);
            assert_eq!(report.paused, None, "{step:?} {n}");
            assert_eq!((report.done.len(), report.left), (3, 0), "{step:?} {n}");
            assert!(report.failed.is_empty() && report.gone.is_empty());
            assert!((bytes(&c), rows(&c)) == end, "{step:?} {n}");
            assert!(c.job().complete);
        }
    }
    assert!(cuts >= 60, "{cuts}");
}

/// The card is pulled out at each step, and comes back.
#[test]
fn from_a_pull_at_each_step_the_end_is_the_same() {
    let end = whole();
    for step in STEPS.into_iter().filter(|s| card_moves_at(*s)) {
        for n in 0..3 {
            let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
            let (card, away) = (c.card(), c.p.path("away"));
            let w = {
                let (card, away) = (card.clone(), away.clone());
                once_at(step, n, move |_| {
                    std::fs::rename(&card, &away).unwrap();
                    Act::Fail(ErrorKind::NotFound.into())
                })
            };
            let report = c.copy();
            drop(w);
            if !away.exists() {
                continue;
            }
            let last = matches!(step, Step::Done | Step::Stored);
            assert!(report.paused == Some(Paused::Card) || last, "{step:?} {n}");
            std::fs::rename(&away, &card).unwrap();
            let report = resume(&mut c);
            assert_eq!((report.done.len(), report.left), (3, 0), "{step:?} {n}");
            assert!((bytes(&c), rows(&c)) == end, "{step:?} {n}");
        }
    }
}

/// Continuing may be cut too.
#[test]
fn a_cut_while_continuing_is_continued() {
    let end = whole();
    for first in [Step::Part, Step::Ready, Step::Named] {
        for step in STEPS.into_iter().chain([Step::Deleted]) {
            let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
            assert!(c.cut(first, 2));
            let job = c.job_id();
            set_copy_cut(Some((step, 0)));
            let again = resume_as(&mut c, &job, true);
            set_copy_cut(None);
            if again.is_err() {
                resume(&mut c);
            }
            assert!((bytes(&c), rows(&c)) == end, "{first:?} {step:?}");
        }
    }
}

#[test]
fn twice_changes_nothing() {
    let mut c = Copying::new(&each_kind(), &[]);
    assert!(c.cut(Step::Ready, 1));
    let first = resume(&mut c);
    let before = (tree(&c.card()), rows(&c), c.job());
    let second = resume(&mut c);
    assert_eq!(second, first);
    assert!((tree(&c.card()), rows(&c), c.job()) == before);
}

#[test]
fn a_ready_file_with_other_bytes_is_copied_again() {
    let end = whole();
    for n in 0..3 {
        let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
        assert!(c.cut(Step::Ready, n));
        let job = c.job();
        let open = job.games.last().unwrap().open.clone().unwrap();
        spoil(&c.card().join(&open.files[0].temp));
        let report = resume(&mut c);
        assert_eq!((report.done.len(), report.failed.len()), (3, 0), "{n}");
        assert!((bytes(&c), rows(&c)) == end, "{n}");
    }
}

/// It had its name already: whoever changed it, it stays.
#[test]
fn a_named_file_with_other_bytes_stays_and_is_told() {
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &[]);
    assert!(c.cut(Step::Named, 0));
    spoil(&c.card().join("roms/snes/A.sfc"));
    let before = files_of(&c.card());
    let report = resume(&mut c);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].1, CopyWhy::ReadBack);
    assert_eq!(files_of(&c.card()), before);
}

#[test]
fn a_done_game_that_is_gone_is_listed_and_not_copied() {
    let games = small(8);
    let mut c = Copying::new(&borrowed(&games), &[]);
    assert!(c.cut(Step::Opened, 7));
    let first = c.job().games[0].open.clone().unwrap();
    std::fs::remove_file(c.card().join(&first.files[0].to)).unwrap();
    let report = resume(&mut c);
    assert_eq!(report.gone, [first.game]);
    assert_eq!((report.done.len(), report.failed.len()), (7, 0));
    assert!(!c.card().join(&first.files[0].to).exists());
}

/// The reader said that it had kept it.
#[test]
fn the_last_done_game_is_read_after_the_card_left() {
    let mut c = Copying::new(&borrowed(&small(4)), &[]);
    assert!(c.cut(Step::Opened, 3));
    let last = c.job().games[2].open.clone().unwrap();
    spoil(&c.card().join(&last.files[0].to));
    let report = resume(&mut c);
    assert_eq!(report.failed, [(last.game, CopyWhy::ReadBack)]);
    assert_eq!(report.done.len(), 3);
    let doubtful = "SELECT count(*) FROM device_left WHERE verified = 0";
    assert_eq!(c.count(doubtful), 1);
}

#[test]
fn what_was_left_says_which_card_it_is() {
    let says = |there, of| Left { there, of }.says();
    assert_eq!(says(0, 0), LeftSays::Ask);
    for of in 1..5 {
        assert_eq!(says(0, of), LeftSays::Ask);
        assert_eq!(says(1, of), LeftSays::Same);
    }
    assert_eq!(says(0, 5), LeftSays::NotDoneHere);
    assert_eq!(
        (says(3, 5), says(4, 5)),
        (LeftSays::NotDoneHere, LeftSays::Same)
    );
    assert_eq!(
        (says(79, 100), says(80, 100)),
        (LeftSays::NotDoneHere, LeftSays::Same)
    );
}

#[test]
fn a_job_with_no_file_left_can_continue() {
    for step in [Step::Opened, Step::Part] {
        let mut c = Copying::new(&borrowed(&small(2)), &[]);
        assert!(c.cut(step, 0));
        assert_eq!(looks_as_left(&c.card(), &c.job()), Left::default());
        assert_eq!(resume(&mut c).done.len(), 2);
    }
}

#[test]
fn with_one_and_two_files_a_deletion_does_not_lock_it() {
    for n in [1, 2] {
        let mut c = Copying::new(&borrowed(&small(4)), &[]);
        assert!(c.cut(Step::Opened, n));
        for g in c.job().games.iter().flat_map(|g| &g.open).take(n) {
            std::fs::remove_file(c.card().join(&g.files[0].to)).unwrap();
        }
        assert_eq!(looks_as_left(&c.card(), &c.job()), Left { there: 0, of: n });
        let report = resume(&mut c);
        assert_eq!((report.done.len(), report.gone.len()), (4 - n, n));
    }
}

/// A card with its id, its games and its file, from before the job.
#[test]
fn a_clone_is_refused() {
    let mut c = Copying::new(&borrowed(&small(9)), &[("roms/snes/Mine.sfc", noise(9))]);
    let (card, twin, away) = (c.card(), c.p.path("twin"), c.p.path("away"));
    copy_tree(&card, &twin);
    assert!(c.cut(Step::Opened, 7));
    std::fs::rename(&card, &away).unwrap();
    std::fs::rename(&twin, &card).unwrap();
    let before = (tree(&card), c.job());
    let job = c.job_id();
    let refused = resume_as(&mut c, &job, true);
    let is_it = matches!(refused, Err(DeviceError::NotDoneHere { there: 0, of: 7 }));
    assert!(is_it, "{refused:?}");
    assert!((tree(&card), c.job()) == before);
}

fn stock() -> Vec<(String, Vec<u8>)> {
    (0..20)
        .map(|i| (format!("roms/gba/Stock {i:02}.gba"), noise(300 + i)))
        .collect()
}

/// With few files there is nothing to tell it by: only a yes will do.
#[test]
fn with_nothing_of_it_there_the_proof_of_the_card_is_not_enough() {
    let there = stock();
    let mut c = Copying::new(&borrowed(&small(4)), &borrowed(&there));
    c.leave();
    c.give_card_file();
    let plan = c.plan();
    set_copy_cut(Some((Step::Opened, 1)));
    c.try_copy_of(&plan).unwrap_err();
    set_copy_cut(None);
    let job = c.job_id();
    let first = c.job().games[0].open.clone().unwrap();
    std::fs::remove_file(c.card().join(&first.files[0].to)).unwrap();
    let before = tree(&c.card());
    let refused = resume_as(&mut c, &job, false);
    assert!(matches!(refused, Err(DeviceError::AskAgain)), "{refused:?}");
    assert_eq!(tree(&c.card()), before);
    assert_eq!(resume_as(&mut c, &job, true).unwrap().done.len(), 3);
}

/// The system gives the card another folder: with a disk of the same name, or
/// on another computer.
fn moved(c: &Copying, from: &str, to: &str) {
    let (from, to) = (c.p.path(from), c.p.path(to));
    std::fs::rename(&from, &to).unwrap();
    c.p.f.fake.unmount(&from);
    c.p.f.fake.mount(&to, "uuid:console");
}

#[test]
fn it_goes_on_at_another_path() {
    let there = stock();
    let mut whole = Copying::new(&borrowed(&small(3)), &borrowed(&there));
    whole.copy();
    let want = bytes(&whole);
    for step in STEPS {
        let mut c = Copying::new(&borrowed(&small(3)), &borrowed(&there));
        if !c.cut(step, 1) {
            continue;
        }
        moved(&c, "console", "elsewhere");
        let done = resume(&mut c);
        assert_eq!((done.done.len(), done.paused), (3, None), "{step:?}");
        assert!(!c.card().exists(), "{step:?}");
        moved(&c, "elsewhere", "console");
        assert_eq!(bytes(&c), want, "{step:?}");
        assert!(c.job().complete);
    }
}

#[test]
fn cut_there_and_back_again() {
    let there = stock();
    let mut c = Copying::new(&borrowed(&small(4)), &borrowed(&there));
    assert!(c.cut(Step::Ready, 1));
    let job = c.job_id();
    moved(&c, "console", "elsewhere");
    set_copy_cut(Some((Step::Part, 1)));
    resume_as(&mut c, &job, true).unwrap_err();
    set_copy_cut(None);
    moved(&c, "elsewhere", "console");
    assert_eq!(resume(&mut c).done.len(), 4);
    let files = files_of(&c.card());
    assert!(!files.keys().any(|n| n.contains(".coverly-")), "{files:?}");
}

/// Another card with the same games of its own, where the first one was not.
#[test]
fn another_card_at_another_path() {
    let there = stock();
    let mut c = Copying::new(&borrowed(&small(8)), &borrowed(&there));
    let twin = c.p.path("twin");
    copy_tree(&c.card(), &twin);
    assert!(c.cut(Step::Opened, 7));
    let away = c.p.path("away");
    std::fs::rename(c.card(), &away).unwrap();
    c.p.f.fake.unmount(&c.card());
    c.p.f.fake.mount(&twin, "uuid:console");
    let before = (tree(&twin), tree(&away), c.job());
    let job = c.job_id();
    for yes in [false, true] {
        let refused = resume_as(&mut c, &job, yes);
        assert!(refused.is_err(), "{yes} {refused:?}");
        assert!((tree(&twin), tree(&away), c.job()) == before);
    }
}

/// The card and an exact copy of it, at the same time.
#[test]
fn both_paths_connected() {
    let there = stock();
    let mut c = Copying::new(&borrowed(&small(3)), &borrowed(&there));
    assert!(c.cut(Step::Opened, 2));
    let twin = c.p.path("twin");
    copy_tree(&c.card(), &twin);
    c.p.f.fake.mount(&twin, "uuid:console");
    let before = (tree(&c.card()), tree(&twin));
    let job = c.job_id();
    let refused = resume_as(&mut c, &job, false);
    assert!(refused.is_err(), "{refused:?}");
    assert!((tree(&c.card()), tree(&twin)) == before);
}

#[test]
fn a_job_of_another_card_is_refused() {
    let mut c = Copying::new(&borrowed(&small(3)), &[]);
    assert!(c.cut(Step::Ready, 1));
    let job = c.job_id();
    let other = c.p.path("other");
    put(&other, "roms/snes/X.sfc", &noise(9), T);
    c.p.f.fake.mount(&other, "uuid:other");
    let second = c.p.add("other");
    let before = (tree(&c.card()), tree(&other));
    let first = std::mem::replace(&mut c.d, second);
    let refused = resume_as(&mut c, &job, true);
    assert!(
        matches!(refused, Err(DeviceError::NotTheSame)),
        "{refused:?}"
    );
    assert!((tree(&first_card(&c)), tree(&other)) == before);
    c.d = first;
}

fn first_card(c: &Copying) -> std::path::PathBuf {
    c.p.path("console")
}

#[test]
fn only_its_own_temporaries_are_deleted() {
    let mut c = Copying::new(&each_kind(), &[]);
    assert!(c.cut(Step::Part, 1));
    let job = c.job_id();
    // Of another job, of nobody, and one like its own that it never made.
    let theirs = [
        "roms/snes/.coverly-20200101T000000Z-0001-0000-1.tmp".to_string(),
        "roms/snes/other.tmp".to_string(),
        format!("roms/snes/.coverly-{job}-99.tmp"),
    ];
    for name in &theirs {
        put(&c.card(), name, &noise(40), T);
    }
    resume(&mut c);
    let left: Vec<String> = (files_of(&c.card()).into_keys())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    let mut want = theirs.to_vec();
    want.sort();
    assert_eq!(left, want);
}

#[test]
fn the_rows_are_made_again_from_the_journal() {
    let mut c = Copying::new(&borrowed(&small(3)), &[]);
    assert!(c.cut(Step::Done, 1));
    c.p.f
        .db
        .conn()
        .execute("DELETE FROM device_left", [])
        .unwrap();
    resume(&mut c);
    assert_eq!(rows(&c).len(), 3);
}

#[test]
fn the_library_changed_meanwhile() {
    let mut c = Copying::new(&borrowed(&small(5)), &[]);
    assert!(c.cut(Step::Part, 1));
    let job = c.job();
    let at = |n: usize| c.p.root().join(&job.planned[n].files[0].from);
    let (other, gone, copied) = (at(1), at(2), at(0));
    put(other.parent().unwrap(), &name(&other), &noise(77), T + 90);
    std::fs::remove_file(gone).unwrap();
    // One that was copied before does not matter any more.
    std::fs::remove_file(copied).unwrap();
    let report = resume(&mut c);
    let why: Vec<CopyWhy> = report.failed.iter().map(|(_, w)| *w).collect();
    assert_eq!(why, [CopyWhy::Changed, CopyWhy::Missing]);
    assert_eq!((report.done.len(), report.left), (3, 0));
    let read = device_job(&c.data(), &job.job).unwrap();
    assert!(matches!(read.games[1].state, GameState::Dropped(_)));
    assert!(files_of(&c.card()).keys().all(|n| !n.contains(".coverly-")));
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn it_goes_on_after_each_pause() {
    let mut c = Copying::new(&borrowed(&small(4)), &[]);
    let (root, away) = (c.p.root(), c.p.path("away"));
    let w = {
        let (root, away) = (root.clone(), away.clone());
        let step = match library_moves_at(Step::Part) {
            true => Step::Part,
            false => Step::Opened,
        };
        once_at(step, 1, move |_| {
            std::fs::rename(&root, &away).unwrap();
            Act::Go
        })
    };
    let root_id = c.p.f.root.clone();
    assert_eq!(c.copy().paused, Some(Paused::Library { root_id }));
    drop(w);
    std::fs::rename(&away, &root).unwrap();
    let w = once_at(Step::Part, 1, |_| {
        Act::Fail(ErrorKind::ReadOnlyFilesystem.into())
    });
    assert_eq!(resume(&mut c).paused, Some(Paused::ReadOnly));
    drop(w);
    let report = resume(&mut c);
    assert_eq!((report.done.len(), report.paused), (4, None));
}

/// Where there is no way to name a folder only if nothing has the name, an
/// empty one is made first and the game takes its place. A program that dies
/// in between leaves it empty.
#[test]
fn an_empty_folder_of_a_cut_rename_is_no_taken_name() {
    let end = {
        let mut c = Copying::new(&folder_game(), &[]);
        c.copy();
        bytes(&c)
    };
    let mut c = Copying::new(&folder_game(), &[]);
    assert!(c.cut(Step::Ready, 0));
    std::fs::create_dir(c.card().join("roms/ps3/Game.ps3")).unwrap();
    let report = resume(&mut c);
    assert_eq!(
        (report.done.len(), report.failed.len()),
        (1, 0),
        "{report:?}"
    );
    assert_eq!(bytes(&c), end);
}

/// With anything in it, it is of somebody.
#[test]
fn a_folder_with_something_in_it_keeps_its_name() {
    for what in [
        "roms/ps3/Game.ps3/save.dat",
        "roms/ps3/Game.ps3/saves/1.dat",
    ] {
        let mut c = Copying::new(&folder_game(), &[]);
        assert!(c.cut(Step::Ready, 0));
        put(&c.card(), what, b"mine", T);
        let report = resume(&mut c);
        assert_eq!(report.failed[0].1, CopyWhy::NameTaken);
        let left: Vec<String> = files_of(&c.card()).into_keys().collect();
        assert_eq!(left, [what]);
    }
}
