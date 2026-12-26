//! Copying games to a card: each one whole or not at all, and nothing of
//! what was there touched (devices spec V28, V32, V44, V46).

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::cell::RefCell;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use copying::{
    at_each, borrowed, card_moves_at, each_kind, files_of, folder_game, library_moves_at, once_at,
    small, Copying,
};
use coverly_core::devices::card_file::WriteEnv;
use coverly_core::devices::copy::{
    copy_games, set_copy_cut, Act, CopyEnv, CopyReport, CopyWhy, Paused, Step,
};
use coverly_core::devices::journal::{GameState, JobGame};
use coverly_core::devices::lease::StorageLease;
use coverly_core::devices::DeviceError;
use coverly_core::library::LibraryDb;
use coverly_core::volumes::{DiskSpace, MountedVolume, VolumeIdentity, VolumeResolver};
use coverly_core::write::set_journal_fault;
use devices_fx::{copy_tree, noise, put, tree, T};

const ALL: [&str; 7] = [
    "roms/ps3/Game.ps3/PS3_DISC.SFB",
    "roms/ps3/Game.ps3/PS3_GAME/PARAM.SFO",
    "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN",
    "roms/psx/Disc (Track 1).bin",
    "roms/psx/Disc (Track 2).bin",
    "roms/psx/Disc.cue",
    "roms/snes/A.sfc",
];

/// Where a file of the library is on the card.
fn on_card(c: &Copying) -> Vec<(PathBuf, PathBuf)> {
    let plan = c.plan();
    (plan.games.iter().flat_map(|g| &g.files))
        .map(|f| (c.p.root().join(&f.from), c.card().join(&f.to)))
        .collect()
}

fn names(c: &Copying) -> Vec<String> {
    files_of(&c.card()).into_keys().collect()
}

fn no_temps(c: &Copying) {
    let left: Vec<String> = (c.there().into_iter())
        .filter(|n| n.contains(".coverly-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn every_file_goes_and_is_noted() {
    let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(333))]);
    let pairs = on_card(&c);
    let report = c.copy();
    assert_eq!((report.done.len(), report.left), (3, 0), "{report:?}");
    assert!(report.failed.is_empty() && report.paused.is_none());
    let mut want: Vec<&str> = ALL.to_vec();
    want.push("roms/snes/Mine.sfc");
    want.sort();
    assert_eq!(names(&c), want);
    for (from, to) in pairs {
        assert_eq!(std::fs::read(&from).unwrap(), std::fs::read(&to).unwrap());
        let date = |p: &Path| p.metadata().unwrap().modified().unwrap();
        assert_eq!(date(&from), date(&to));
    }
    let job = c.job();
    assert!(job.complete);
    assert!(job.games.iter().all(|g| g.state == GameState::Done));
    let rows = "SELECT count(*) FROM device_left WHERE verified = 1 AND game_id IS NOT NULL
                AND length(crc32) = 8 AND length(sha1) = 40 AND part = 'rom'";
    assert_eq!(c.count(rows), 7);
    assert_eq!(c.count("SELECT count(DISTINCT job) FROM device_left"), 1);
}

#[test]
fn the_steps_are_in_order() {
    let mut c = Copying::new(&[("snes/A.sfc", noise(9000))], &[]);
    let journal = c.data().join("jobs");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let into = seen.clone();
    let watching = at_each(move |step, _| {
        // What the journal has on the disk by then.
        let jobs = std::fs::read_dir(&journal).unwrap();
        let path = (jobs.map(|e| e.unwrap().path()))
            .find(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        let last = text.lines().last().unwrap().to_string();
        let kind = ["game-open", "game-ready", "game-done"]
            .into_iter()
            .find(|k| last.contains(k));
        into.borrow_mut().push((step, kind.unwrap_or("header")));
        Act::Go
    });
    c.copy();
    drop(watching);
    use Step::*;
    let (open, ready, done) = ("game-open", "game-ready", "game-done");
    assert_eq!(
        *seen.borrow(),
        [
            (Opened, open),
            (Folder, open),
            (Temp, open),
            (Part, open),
            (Written, open),
            (Flushed, open),
            (ReadBack, open),
            (Ready, ready),
            (Named, ready),
            (NamesFlushed, ready),
            (Done, done),
            (Stored, done),
        ]
    );
}

const STEPS: [Step; 12] = [
    Step::Opened,
    Step::Folder,
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Ready,
    Step::Named,
    Step::NamesFlushed,
    Step::Done,
    Step::Stored,
];

/// A killed program deletes nothing, and what has its name is whole and
/// noted.
#[test]
fn a_cut_at_each_step_leaves_no_final_name_without_its_ready_line() {
    let mut cuts = 0;
    for step in STEPS {
        for n in 0..12 {
            let mut c = Copying::new(&each_kind(), &[]);
            let plan = c.plan();
            set_copy_cut(Some((step, n)));
            let cut = c.try_copy_of(&plan);
            set_copy_cut(None);
            if cut.is_ok() {
                break;
            }
            cuts += 1;
            let job = c.job();
            assert!(!job.complete);
            let noted: Vec<&str> = (job.games.iter())
                .flat_map(|g| g.files())
                .map(|(f, _)| &*f.to)
                .collect();
            let (temps, named): (Vec<String>, Vec<String>) =
                (names(&c).into_iter()).partition(|n| n.contains(".coverly-"));
            for name in &named {
                assert!(noted.contains(&&**name), "{step:?} {n}: {name}");
            }
            for name in temps {
                let of_job = format!(".coverly-{}-", job.job);
                assert!(name.contains(&of_job), "{name}");
            }
            // The sheet is there only with its tracks.
            if named.iter().any(|n| n.ends_with(".cue")) {
                assert_eq!(named.iter().filter(|n| n.ends_with(".bin")).count(), 2);
            }
        }
    }
    assert!(cuts > 60, "{cuts}");
}

#[test]
fn a_failure_in_each_track_leaves_no_part_of_the_game() {
    for step in [Step::Temp, Step::Part, Step::Flushed, Step::ReadBack] {
        for n in 0..3 {
            let mut c = Copying::new(&each_kind()[3..], &[]);
            let there = c.there();
            let _w = once_at(step, n, |_| {
                Act::Fail(std::io::Error::from(ErrorKind::StorageFull))
            });
            c.p.f.fake.set_space("uuid:console", 1 << 40, 1 << 30);
            let report = c.copy();
            let why = &report.failed;
            assert_eq!(why.len(), 1, "{step:?} {n}: {report:?}");
            assert_eq!(why[0].1, CopyWhy::FolderFull);
            assert_eq!((report.done.len(), report.paused), (1, None));
            no_temps(&c);
            let left = c.there();
            let of_disc = left.iter().filter(|f| f.contains("Disc")).count();
            let of_a = left.iter().filter(|f| f.contains("A.sfc")).count();
            assert!(
                (of_disc, of_a) == (0, 1) || (of_disc, of_a) == (4, 0),
                "{left:?}"
            );
            assert!(left.len() > there.len());
        }
    }
}

#[test]
fn a_new_folder_game_gets_its_name_at_once() {
    let mut c = Copying::new(&folder_game(), &[]);
    let card = c.card();
    let named = Rc::new(RefCell::new(0));
    let into = named.clone();
    let _w = at_each(move |step, path| {
        let to = card.join("roms/ps3/Game.ps3");
        match step {
            Step::Named => {
                assert_eq!(path, to);
                assert_eq!(files_of(&to).len(), 3);
                *into.borrow_mut() += 1;
            }
            Step::Done | Step::Stored | Step::NamesFlushed => {}
            _ => assert!(!to.exists(), "{step:?}"),
        }
        Act::Go
    });
    assert_eq!(c.copy().done.len(), 1);
    assert_eq!(*named.borrow(), 1);
    no_temps(&c);
}

#[test]
fn the_sheet_is_the_last() {
    let mut c = Copying::new(&each_kind()[4..], &[]);
    let named = Rc::new(RefCell::new(Vec::new()));
    let into = named.clone();
    let _w = at_each(move |step, path| {
        if step == Step::Named {
            let name = path.file_name().unwrap().to_string_lossy();
            into.borrow_mut().push(name.into_owned());
        }
        Act::Go
    });
    c.copy();
    let want = ["Disc (Track 1).bin", "Disc (Track 2).bin", "Disc.cue"];
    assert_eq!(*named.borrow(), want);
}

/// Changes a byte of what was written, as a card that fails does.
fn lie(path: &Path) -> Act {
    let mut bytes = std::fs::read(path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    let date = path.metadata().unwrap().modified().unwrap();
    std::fs::write(path, bytes).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(date).unwrap();
    Act::Go
}

#[test]
fn it_is_read_back_and_a_card_that_lies_is_found() {
    let games = small(5);
    let mut c = Copying::new(&borrowed(&games), &[]);
    let w = once_at(Step::Flushed, 1, lie);
    let report = c.copy();
    drop(w);
    assert_eq!((report.done.len(), report.failed.len()), (4, 1));
    assert_eq!(
        (report.failed[0].1, &report.paused),
        (CopyWhy::ReadBack, &None)
    );
    no_temps(&c);
    assert_eq!(names(&c).len(), 4);

    // Two in a row are not the fault of the files.
    let mut c = Copying::new(&borrowed(&games), &[]);
    let _w = at_each(|step, path| match step {
        Step::Flushed => lie(path),
        _ => Act::Go,
    });
    let report = c.copy();
    assert_eq!(report.paused, Some(Paused::CardFailed));
    assert_eq!(
        (report.done.len(), report.failed.len(), report.left),
        (0, 2, 3)
    );
    assert_eq!(names(&c), [] as [&str; 0]);
}

/// The plan said that it was free.
#[test]
fn a_name_taken_meanwhile_is_not_replaced() {
    let theirs = b"somebody else's".to_vec();
    for (at, taken) in [
        (Step::Ready, "roms/psx/Disc (Track 1).bin"),
        (Step::Ready, "roms/psx/Disc.cue"),
        (Step::Named, "roms/psx/Disc.cue"),
        (Step::Ready, "roms/ps3/Game.ps3/save.dat"),
        (Step::Ready, "roms/ps3/game.ps3"),
        (Step::Opened, "roms/snes/A.sfc"),
        (Step::Ready, "roms/snes/A.sfc"),
    ] {
        let mut c = Copying::new(&each_kind(), &[]);
        let (path, body) = (c.card().join(taken), theirs.clone());
        let system = taken.split('/').nth(1).unwrap();
        let plan = c.plan();
        let its = (plan.games.iter()).position(|g| g.files[0].to.contains(system));
        let mut opened = 0;
        let _w = at_each(move |step, _| {
            opened += usize::from(step == Step::Opened);
            // Once that game has begun.
            if step == at && opened == its.unwrap() + 1 && !path.exists() {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, &body).unwrap();
            }
            Act::Go
        });
        let report = c.copy();
        let why: Vec<CopyWhy> = report.failed.iter().map(|(_, w)| *w).collect();
        let left = names(&c);
        let case = cfg!(target_os = "linux") && taken == "roms/ps3/game.ps3";
        if !case {
            assert_eq!(why, [CopyWhy::NameTaken], "{at:?} {taken} {left:?}");
            assert_eq!(report.done.len(), 2, "{at:?} {taken}");
            let own: Vec<&String> = left.iter().filter(|n| n.contains(system)).collect();
            assert_eq!(own, [taken], "{at:?}");
        }
        assert_eq!(std::fs::read(c.card().join(taken)).unwrap(), theirs);
        no_temps(&c);
    }
}

#[test]
fn a_library_file_that_changes_takes_its_game_out() {
    let change = |path: &Path| put(path.parent().unwrap(), "A.sfc", &noise(70), T + 60);
    for step in [
        None,
        Some(Step::Temp),
        Some(Step::Part),
        Some(Step::Flushed),
    ] {
        let mut c = Copying::new(&each_kind(), &[]);
        let plan = c.plan();
        let file = c.p.root().join("snes/A.sfc");
        let _w = match step {
            None => {
                change(&file);
                at_each(|_, _| Act::Go)
            }
            Some(at) => at_each(move |step, path| {
                if step == at && path.to_string_lossy().contains("snes") {
                    change(&file);
                }
                Act::Go
            }),
        };
        let report = c.try_copy_of(&plan).unwrap();
        let why: Vec<CopyWhy> = report.failed.iter().map(|(_, w)| *w).collect();
        assert_eq!(why, [CopyWhy::Changed], "{step:?}");
        assert_eq!(report.done.len(), 2);
        no_temps(&c);
        assert!(!c.card().join("roms/snes/A.sfc").exists());
    }
    let mut c = Copying::new(&each_kind(), &[]);
    let plan = c.plan();
    std::fs::remove_file(c.p.root().join("psx/Disc (Track 2).bin")).unwrap();
    let report = c.try_copy_of(&plan).unwrap();
    assert_eq!(
        (report.done.len(), report.failed[0].1),
        (2, CopyWhy::Missing)
    );
    assert!(names(&c).iter().all(|n| !n.contains("Disc")));
}

/// At each step of a job of two games: what is there stays as it is.
#[test]
fn the_card_leaves_and_that_file_is_not_noted() {
    let games = small(2);
    for step in STEPS.into_iter().filter(|s| card_moves_at(*s)) {
        for n in 0..2 {
            let mut c = Copying::new(&borrowed(&games), &[("roms/snes/Mine.sfc", noise(9))]);
            let (card, away) = (c.card(), c.p.path("away"));
            let (at, to) = (card.clone(), away.clone());
            let _w = once_at(step, n, move |_| {
                std::fs::rename(&at, &to).unwrap();
                // The folder where it was mounted stays.
                std::fs::create_dir(&at).unwrap();
                Act::Go
            });
            let plan = c.plan();
            let report = c.try_copy_of(&plan).unwrap();
            if report.paused.is_none() {
                // That step does not happen so many times, or it is the last.
                let last = matches!(step, Step::Done | Step::Stored) && n == 1;
                assert!(last || step == Step::Folder, "{step:?} {n}");
                continue;
            }
            assert_eq!(report.paused, Some(Paused::Card), "{step:?} {n}");
            assert_eq!(tree(&card).len(), 1, "written on another disk: {step:?}");
            let job = c.job();
            assert!(!job.complete);
            for g in job.games.iter().filter(|g| g.state == GameState::Done) {
                for (f, _) in g.files() {
                    assert!(away.join(&f.to).is_file(), "{step:?} {n}");
                }
            }
            assert_eq!(report.done.len() + report.left, 2);
        }
    }
}

/// Another one with the same id and the same games, in its place.
#[test]
fn another_card_at_the_same_path_gets_nothing() {
    let games = small(2);
    for step in STEPS.into_iter().filter(|s| card_moves_at(*s)) {
        let mut c = Copying::new(&borrowed(&games), &[("roms/snes/Mine.sfc", noise(9))]);
        let (card, twin, away) = (c.card(), c.p.path("twin"), c.p.path("away"));
        copy_tree(&card, &twin);
        let before = tree(&twin);
        let plan = c.plan();
        let _w = once_at(step, 0, {
            let (card, twin) = (card.clone(), twin.clone());
            move |_| {
                std::fs::rename(&card, &away).unwrap();
                std::fs::rename(&twin, &card).unwrap();
                Act::Go
            }
        });
        let report = c.try_copy_of(&plan).unwrap();
        let of_one = step == Step::Folder && report.paused.is_none();
        assert!(of_one || report.paused == Some(Paused::Card), "{step:?}");
        assert_eq!(tree(if of_one { &twin } else { &card }), before, "{step:?}");
    }
}

/// Four games to a card that is full from the time `n` of a step, which
/// fails then if `fails`.
fn filled(step: Step, n: usize, fails: bool) -> (Copying, CopyReport) {
    let mut c = Copying::new(&borrowed(&small(4)), &[]);
    let (plan, leave) = (c.plan(), c.leave());
    let full = Arc::new(AtomicBool::new(false));
    let now = full.clone();
    let w = once_at(step, n, move |_| {
        now.store(true, Ordering::Relaxed);
        match fails {
            true => Act::Fail(ErrorKind::StorageFull.into()),
            false => Act::Go,
        }
    });
    let report = c.with(|db, env| {
        let resolver = &Filling {
            of: env.write.resolver,
            full,
        };
        let write = WriteEnv {
            resolver,
            ..env.write
        };
        copy_games(db, leave, &plan, &CopyEnv { write, ..*env }).unwrap()
    });
    drop(w);
    (c, report)
}

#[test]
fn a_full_card_stops_between_two_games() {
    // Before a game there is no room for it, and in the middle of one.
    for (step, n, fails) in [
        (Step::Stored, 1, false),
        (Step::Temp, 2, true),
        (Step::Part, 2, true),
        (Step::Flushed, 2, true),
    ] {
        let (c, report) = filled(step, n, fails);
        assert_eq!(report.paused, Some(Paused::Full), "{step:?}");
        assert_eq!((report.done.len(), report.left), (2, 2), "{report:?}");
        assert!(report.failed.is_empty());
        assert_eq!(names(&c).len(), 2);
        no_temps(&c);
        assert!(!c.job().complete);
    }
}

#[test]
fn a_full_computer_stops_before_the_next_step() {
    for (step, named) in [
        (Step::Opened, 0),
        (Step::ReadBack, 0),
        (Step::NamesFlushed, 1),
    ] {
        let mut c = Copying::new(&borrowed(&small(2)), &[]);
        let plan = c.plan();
        let _w = once_at(step, 0, |_| {
            set_journal_fault(Some(|| Some(ErrorKind::StorageFull.into())));
            Act::Go
        });
        let report = c.try_copy_of(&plan);
        set_journal_fault(None);
        let report = report.unwrap();
        assert_eq!(report.paused, Some(Paused::ComputerFull), "{step:?}");
        assert_eq!((report.done.len(), report.left), (0, 2));
        assert_eq!(names(&c).len(), named, "{step:?}");
        no_temps(&c);
        assert_eq!(c.count("SELECT count(*) FROM device_left"), 0);
    }
}

#[test]
fn the_disk_of_the_library_leaves() {
    for step in [
        Step::Stored,
        Step::Opened,
        Step::Temp,
        Step::Part,
        Step::Flushed,
    ]
    .into_iter()
    .filter(|s| library_moves_at(*s))
    {
        let mut c = Copying::new(&borrowed(&small(3)), &[]);
        let (root, away) = (c.p.root(), c.p.path("away"));
        let _w = once_at(step, usize::from(step != Step::Stored), move |_| {
            std::fs::rename(&root, &away).unwrap();
            std::fs::create_dir(&root).unwrap();
            Act::Go
        });
        let plan = c.plan();
        let report = c.try_copy_of(&plan).unwrap();
        let root_id = c.p.f.root.clone();
        assert_eq!(report.paused, Some(Paused::Library { root_id }), "{step:?}");
        assert_eq!((report.done.len(), report.left), (1, 2));
        assert_eq!(names(&c).len(), 1);
        no_temps(&c);
    }
}

#[test]
fn the_user_stops_it() {
    let mut c = Copying::new(&borrowed(&small(3)), &[]);
    let cancel: &'static AtomicBool = Box::leak(Box::default());
    let _w = once_at(Step::Written, 1, move |_| {
        cancel.store(true, Ordering::Relaxed);
        Act::Go
    });
    let (plan, leave) = (c.plan(), c.leave());
    let report = c.with(|db, env| {
        let env = CopyEnv { cancel, ..*env };
        copy_games(db, leave, &plan, &env).unwrap()
    });
    assert_eq!(report.paused, Some(Paused::Stopped));
    assert_eq!((report.done.len(), report.left), (1, 2));
    assert_eq!(names(&c).len(), 1);
    no_temps(&c);
}

#[test]
fn two_programs_one_card() {
    let mut c = Copying::new(&borrowed(&small(2)), &[]);
    let plan = c.plan();
    let lease = StorageLease::take(&c.p.path("db"), &c.storage()).unwrap();
    let there = tree(&c.card());
    let second = c.try_copy_of(&plan);
    assert!(matches!(second, Err(DeviceError::Working)), "{second:?}");
    assert_eq!(tree(&c.card()), there);
    assert!(!c.data().join("jobs").exists());
    drop(lease);
    set_copy_cut(Some((Step::Ready, 1)));
    c.try_copy_of(&plan).unwrap_err();
    set_copy_cut(None);
    // The one that stopped halfway is first.
    let cut = c.job_id();
    let there = tree(&c.card());
    let another = c.try_copy_of(&plan);
    assert!(
        matches!(&another, Err(DeviceError::Busy { job }) if *job == cut),
        "{another:?}"
    );
    assert_eq!(tree(&c.card()), there);
}

#[test]
fn a_card_that_is_locked_gets_nothing() {
    let mut c = Copying::new(&borrowed(&small(2)), &[]);
    let (plan, leave) = (c.plan(), c.leave());
    c.p.f
        .fake
        .locked
        .lock()
        .unwrap()
        .insert("uuid:console".into());
    let refused = c.with(|db, env| copy_games(db, leave, &plan, env));
    assert!(matches!(refused, Err(DeviceError::ReadOnly)), "{refused:?}");
    c.p.f.fake.locked.lock().unwrap().clear();
    let _w = once_at(Step::Temp, 1, |_| {
        Act::Fail(ErrorKind::ReadOnlyFilesystem.into())
    });
    let report = c.copy();
    assert_eq!(report.paused, Some(Paused::ReadOnly));
}

#[test]
fn no_dot_underscore_is_left() {
    let mut c = Copying::new(&each_kind(), &[("roms/snes/._B.sfc", noise(9))]);
    // One beside a file of ours, that is not ours.
    put(&c.card(), "roms/snes/._A.sfc", b"theirs", T);
    let _w = at_each(move |step, path| {
        // What macOS does on a card with each new file.
        if matches!(step, Step::Temp) {
            let name = format!("._{}", path.file_name().unwrap().to_string_lossy());
            std::fs::write(path.with_file_name(name), b"mac").unwrap();
        }
        Act::Go
    });
    assert_eq!(c.copy().done.len(), 3);
    let doubles: Vec<String> = (names(&c).into_iter())
        .filter(|n| n.contains("/._"))
        .collect();
    assert_eq!(doubles, ["roms/snes/._A.sfc", "roms/snes/._B.sfc"]);
}

#[test]
fn the_library_is_byte_for_byte_the_same() {
    let mut c = Copying::new(&each_kind(), &[]);
    let before = tree(&c.p.root());
    c.copy();
    assert_eq!(tree(&c.p.root()), before);
}

#[test]
fn every_file_that_was_there_is_byte_for_byte_the_same() {
    let there: Vec<(&str, Vec<u8>)> = vec![
        ("roms/snes/Mine.sfc", noise(333)),
        ("roms/snes/Mine.srm", noise(34)),
        ("roms/psx/Other/Other.bin", noise(35)),
        ("saves/snes/A.srm", noise(36)),
        ("prod.keys", noise(37)),
        (".coverly-20200101T000000Z-0001-0000-1.tmp", noise(38)),
        (
            "roms/snes/.coverly-20200101T000000Z-0001-0000-1.tmp",
            noise(39),
        ),
    ];
    let mut c = Copying::new(&each_kind(), &there);
    let before = files_of(&c.card());
    c.copy();
    let mut after = files_of(&c.card());
    assert_eq!(after.len(), before.len() + 7);
    after.retain(|n, _| before.contains_key(n));
    assert_eq!(after, before);
}

/// Its folder is a link to another place.
#[cfg(unix)]
#[test]
fn a_folder_that_became_a_link_gets_nothing() {
    let mut c = Copying::new(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/M.sfc", noise(9))],
    );
    let (plan, leave) = (c.plan(), c.leave());
    let outside = c.p.path("outside");
    std::fs::rename(c.card().join("roms/snes"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, c.card().join("roms/snes")).unwrap();
    let before = tree(&outside);
    let report = c.with(|db, env| copy_games(db, leave, &plan, env).unwrap());
    assert_eq!(report.failed[0].1, CopyWhy::NameTaken);
    assert_eq!(tree(&outside), before);
}

#[test]
fn the_real_space_is_the_figure() {
    let mut own = small(60);
    own.push(("ps3/G.ps3/PS3_DISC.SFB".into(), b".SFB".to_vec()));
    own.push(("ps3/G.ps3/PS3_GAME/USRDIR/EBOOT.BIN".into(), noise(3 << 20)));
    let mut c = Copying::new(&borrowed(&own), &[]);
    let cluster = coverly_core::organize::cluster_size(&c.card()).unwrap();
    let plan = c.plan();
    c.copy();
    let taken: u64 = (tree(&c.card()).iter())
        .filter(|(name, _)| name.starts_with("roms/"))
        .map(|(_, e)| match e {
            devices_fx::Entry::File { bytes, .. } => {
                (bytes.len() as u64).div_ceil(cluster) * cluster
            }
            _ => cluster,
        })
        .sum();
    let said = plan.space.adds;
    let off = said.abs_diff(taken) as f64 / taken as f64;
    assert!(off <= 0.01, "said {said}, taken {taken}");
}

#[test]
fn a_device_forgotten_meanwhile_does_not_stop_it() {
    let mut c = Copying::new(&borrowed(&small(3)), &[]);
    let (db, device) = (c.p.path("db"), c.d.id.clone());
    let _w = once_at(Step::Written, 1, move |_| {
        let mut other = LibraryDb::open(&db).unwrap();
        other.forget_device(&device).unwrap();
        Act::Go
    });
    let report = c.copy();
    assert_eq!((report.done.len(), report.paused), (3, None));
    assert_eq!(c.count("SELECT count(*) FROM device_left"), 0);
}

/// A card that has no more room from some moment.
struct Filling<'a> {
    of: &'a dyn VolumeResolver,
    full: Arc<AtomicBool>,
}

impl VolumeResolver for Filling<'_> {
    fn mounted(&self) -> Vec<MountedVolume> {
        self.of.mounted()
    }

    fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
        self.of.identity(path)
    }

    fn space(&self, path: &Path) -> Option<DiskSpace> {
        let free = match self.full.load(Ordering::Relaxed) {
            true => 1000,
            false => 1 << 30,
        };
        self.of.space(path).map(|s| DiskSpace { free, ..s })
    }
}

/// A game that is left out leaves nothing, wherever the card refused it: not
/// the files that had their names already either.
#[test]
fn a_game_left_out_after_a_name_leaves_nothing() {
    for (step, times) in [(Step::Named, 5), (Step::NamesFlushed, 3)] {
        for n in 0..times {
            let mut c = Copying::new(&each_kind(), &[("roms/snes/Mine.sfc", noise(9))]);
            let before = c.there();
            let w = once_at(step, n, |_| Act::Fail(ErrorKind::InvalidInput.into()));
            let report = c.copy();
            drop(w);
            assert_eq!(report.failed.len(), 1, "{step:?} {n} {report:?}");
            assert_eq!((report.done.len(), &report.paused), (2, &None));
            no_temps(&c);
            let job = c.job();
            let out = |g: &&JobGame| matches!(g.state, GameState::Dropped(_));
            let game = job.games.iter().find(out).unwrap();
            for (f, _) in game.files() {
                assert!(!c.card().join(&f.to).exists(), "{step:?} {n} {}", f.to);
            }
            for dir in ["roms/ps3/Game.ps3", "roms/psx"] {
                let its = game.files().any(|(f, _)| f.to.starts_with(dir));
                assert!(!its || !c.card().join(dir).exists(), "{step:?} {n} {dir}");
            }
            assert!(before.iter().all(|f| c.there().contains(f)));
        }
    }
}

/// An empty folder with its name is of somebody, and stays.
#[test]
fn an_empty_folder_that_was_there_stays() {
    let mut c = Copying::new(&folder_game(), &[]);
    let path = c.card().join("roms/ps3/Game.ps3");
    let made = path.clone();
    let w = once_at(Step::Ready, 0, move |_| {
        std::fs::create_dir(&made).unwrap();
        Act::Go
    });
    let report = c.copy();
    drop(w);
    assert_eq!(report.failed[0].1, CopyWhy::NameTaken);
    assert!(path.is_dir());
    no_temps(&c);
}
