//! Changing the version of a game that is on a card for the library's
//! (devices spec V30): the new one is whole there before the old one goes,
//! or the user was told that it is not so, and nothing is lost either way.

#[path = "devices_fx/changing.rs"]
mod changing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;
#[path = "devices_fx/removing.rs"]
mod removing;

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicBool, Ordering};

use changing::{go_on, plan_of, try_change, undo};
use copying::{bytes, once_at, Copying, File};
use coverly_core::devices::change::{
    change_games, ApartWhy, ChangeReport, ChangeWhy, NotChanged, Order,
};
use coverly_core::devices::copy::{set_copy_cut, Act, CopyEnv, CopyWhy, Paused, Step};
use coverly_core::devices::journal::paused_job;
use coverly_core::devices::plan::LeftOut;
use coverly_core::devices::put_back::{undo_removal, BackWhy, NewWhy};
use coverly_core::devices::removal::NotOut;
use devices_fx::{noise, put, tree, T};
use removing::{contents, kept, look, nothing_is_lost, rest, tells_capitals};

const OLD: &str = "roms/snes/Game (USA).sfc";
const NEW: &str = "roms/snes/Game (USA) (Rev 1).sfc";
const LIST: &str = "roms/snes/gamelist.xml";
const LINES: &str = "<gameList>\n\t<!-- mine -->\n\t<game>\n\t\t<path>./Game (USA).sfc</path>\n\t\t<name>My name</name>\n\t\t<favorite>true</favorite>\n\t\t<playcount>7</playcount>\n\t\t<lastplayed>20260101T000000</lastplayed>\n\t</game>\n</gameList>\n";

/// Sizes whose blocks are another number.
const OLD_SIZE: usize = 90_000;
const NEW_SIZE: usize = 120_000;

/// The library has `own`, and the card the version `old` of the same game.
fn versions(own: &str, old: &str) -> Copying {
    let rest = rest();
    let save = format!("{}.srm", old.strip_suffix(".sfc").unwrap());
    let mut there: Vec<File> = vec![
        (old, noise(OLD_SIZE)),
        (&save, noise(80)),
        (LIST, LINES.as_bytes().to_vec()),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
    ];
    there.extend(copying::borrowed(&rest));
    let mut c = Copying::of("batocera", "roms", &[(own, noise(NEW_SIZE))], &there);
    look(&mut c);
    pair_as(&c, old, "other-version");
    c
}

fn pair_as(c: &Copying, old: &str, relation: &str) {
    let sql = "UPDATE device_games SET game_id = (SELECT id FROM games LIMIT 1), relation = ?2,
                 proof = 'full', whole = 'yes' WHERE rel_path = ?1";
    let n = c.p.f.db.conn().execute(sql, [old, relation]).unwrap();
    assert_eq!(n, 1);
}

fn two() -> Copying {
    versions("snes/Game (USA) (Rev 1).sfc", OLD)
}

fn same_name() -> Copying {
    versions("snes/Game (USA).sfc", OLD)
}

/// The card has room for the new one only without the old one.
fn tight() -> Copying {
    let c = two();
    c.p.f
        .fake
        .set_space("uuid:console", 1 << 40, (64 << 20) + 60_000);
    c
}

const COVER: &str = "roms/snes/images/Game (USA) (Rev 1)-image.png";

/// Two games in one job, with a cover that the console shows.
fn several() -> Copying {
    let rest = rest();
    let mut there: Vec<File> = vec![
        (OLD, noise(OLD_SIZE)),
        ("roms/snes/Game (USA).srm", noise(80)),
        ("roms/gba/Other (Europe).gba", noise(100)),
        (LIST, LINES.as_bytes().to_vec()),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
    ];
    there.extend(copying::borrowed(&rest));
    let own: [File; 3] = [
        ("snes/Game (USA) (Rev 1).sfc", noise(NEW_SIZE)),
        ("snes/.media/Game (USA) (Rev 1).png", copying::png(40, 60)),
        ("gba/Other (USA).gba", noise(6000)),
    ];
    let mut c = Copying::of("batocera", "roms", &own, &there);
    look(&mut c);
    for (old, system) in [(OLD, "snes"), ("roms/gba/Other (Europe).gba", "gba")] {
        let sql = "UPDATE device_games SET relation = 'other-version', proof = 'full',
                     whole = 'yes', game_id = (SELECT id FROM games WHERE system_id = ?2)
                   WHERE rel_path = ?1";
        assert_eq!(c.p.f.db.conn().execute(sql, [old, system]).unwrap(), 1);
    }
    c
}

/// The same sizes as the library's, and other bytes.
fn old_eboot() -> Vec<u8> {
    noise(900).iter().map(|b| b ^ 0x5a).collect()
}

/// The old version is one that Coverly copied: of another nobody knows
/// whether the console saved in it.
fn folder() -> Copying {
    let c = folder_with(old_eboot());
    for (rel, bytes) in copying::folder_game() {
        left_before(&c, &format!("roms/{rel}"), bytes.len());
    }
    c
}

/// A job before this one copied the file `rel`.
fn left_before(c: &Copying, rel: &str, size: usize) {
    let sql = "INSERT INTO device_left (storage_id, rel_path, game_id, part, size, mtime_ns,
                     crc32, sha1, verified, job)
                   VALUES (?1, ?2, NULL, 'rom', ?3, ?4, '00000000', '', 1, 'before')";
    let date = i64::try_from(T).unwrap() * 1_000_000_000;
    let size = i64::try_from(size).unwrap();
    let row = (&c.storage(), rel, size, date);
    assert_eq!(c.p.f.db.conn().execute(sql, row).unwrap(), 1);
}

/// Both versions are a folder with the same name.
fn folder_with(eboot: Vec<u8>) -> Copying {
    let own = copying::folder_game();
    let of_card: Vec<(String, Vec<u8>)> = (own.iter())
        .map(|(rel, bytes)| match rel.ends_with("EBOOT.BIN") {
            true => (format!("roms/{rel}"), eboot.clone()),
            false => (format!("roms/{rel}"), bytes.clone()),
        })
        .collect();
    let rest = rest();
    let mut there = copying::borrowed(&of_card);
    there.extend(copying::borrowed(&rest));
    there.push(("system/configs/emulationstation/es_settings.cfg", noise(9)));
    let mut c = Copying::of("batocera", "roms", &own, &there);
    look(&mut c);
    pair_as(&c, "roms/ps3/Game.ps3", "other-version");
    c
}

const CUE: &str = "FILE \"Game.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
const SHEET: &str = "roms/psx/Game.cue";
const TRACK: &str = "roms/psx/Game.bin";

/// Both versions have the same names, and the same sheet byte for byte.
fn sheet() -> Copying {
    let rest = rest();
    let mut there: Vec<File> = vec![
        (SHEET, CUE.into()),
        (TRACK, noise(OLD_SIZE)),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
    ];
    there.extend(copying::borrowed(&rest));
    let own: [File; 2] = [
        ("psx/Game.cue", CUE.into()),
        ("psx/Game.bin", noise(NEW_SIZE)),
    ];
    let mut c = Copying::of("batocera", "roms", &own, &there);
    look(&mut c);
    pair_as(&c, SHEET, "other-version");
    left_before(&c, SHEET, CUE.len());
    left_before(&c, TRACK, OLD_SIZE);
    c
}

fn change(c: &mut Copying) -> ChangeReport {
    let plan = plan_of(c);
    assert!(
        plan.left.is_empty() && !plan.changes.is_empty(),
        "{plan:#?}"
    );
    try_change(c, &plan).unwrap()
}

fn files(c: &Copying) -> BTreeMap<String, Option<Vec<u8>>> {
    let mut all = bytes(c);
    all.retain(|_, b| b.is_some());
    all
}

fn names(c: &Copying) -> Vec<String> {
    let all = files(c).into_keys();
    all.filter(|n| n.starts_with("roms/snes/")).collect()
}

type Way = (&'static str, fn() -> Copying, Order);

/// The three ways of a change, and its order in each.
fn ways() -> [Way; 3] {
    let why = ApartWhy::NoRoom;
    [
        ("two names", two, Order::Both),
        ("one name", same_name, Order::Both),
        ("no room", tight, Order::OldFirst { why }),
    ]
}

/// Those, and what is more than a file.
fn all_ways() -> Vec<Way> {
    let why = ApartWhy::SameFolder;
    let mut out = ways().to_vec();
    out.push(("several", several, Order::Both));
    out.push(("one sheet", sheet, Order::Both));
    out.push(("a folder", folder, Order::OldFirst { why }));
    out
}

/// Each way at the same time: a cut is of its thread.
fn in_each(ways: &[Way], f: fn(&str, fn() -> Copying, Order)) {
    std::thread::scope(|s| {
        for &(way, make, order) in ways {
            s.spawn(move || f(way, make, order));
        }
    });
}

const STEPS: [Step; 19] = [
    Step::Folder,
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Kept,
    Step::Manifest,
    Step::Opened,
    Step::Ready,
    Step::Naming,
    Step::Named,
    Step::SetAside,
    Step::LookedAgain,
    Step::Going,
    Step::Deleted,
    Step::Done,
    Step::Stored,
    Step::NamesFlushed,
];

#[test]
fn the_new_one_is_there_and_the_old_one_is_kept() {
    for (way, make, order) in ways() {
        let mut c = make();
        let (had, library) = (contents(&c.card()), tree(&c.p.root()));
        assert_eq!(plan_of(&c).changes[0].order, order, "{way}");
        let report = change(&mut c);
        assert_eq!(report.changed.len(), 1, "{way}: {report:#?}");
        assert!(report.failed.is_empty() && report.paused.is_none(), "{way}");
        let new = if way == "one name" { OLD } else { NEW };
        // The save stays with its name.
        assert_eq!(names(&c), [new, "roms/snes/Game (USA).srm", LIST], "{way}");
        assert_eq!(files(&c)[new], Some(noise(NEW_SIZE)), "{way}");
        assert_eq!(kept(&c).len(), 1, "{way}");
        nothing_is_lost(&c, &had, way);
        assert_eq!(tree(&c.p.root()), library, "{way}");
        // It is the user's game all the same: nobody said that it does not go.
        assert_eq!(
            c.count("SELECT count(*) FROM device_picks WHERE take = 0"),
            0
        );
        assert_eq!(
            c.count("SELECT count(*) FROM device_left WHERE verified = 1"),
            1,
            "{way}"
        );
    }
}

/// The favourite and the hours are of the game, not of a version.
#[test]
fn what_the_console_knew_goes_to_the_new_one() {
    let mut c = two();
    let report = change(&mut c);
    assert_eq!((report.lists.len(), report.lists_failed.len()), (1, 0));
    let list = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    for one in [
        "<path>./Game (USA) (Rev 1).sfc</path>",
        "<favorite>true</favorite>",
        "<playcount>7</playcount>",
        "<lastplayed>20260101T000000</lastplayed>",
        "<!-- mine -->",
    ] {
        assert_eq!(list.matches(one).count(), 1, "{one}: {list}");
    }
    assert!(!list.contains("./Game (USA).sfc"), "{list}");

    // With the same name its line is still right.
    let mut c = same_name();
    change(&mut c);
    assert_eq!(std::fs::read_to_string(c.card().join(LIST)).unwrap(), LINES);
}

#[test]
fn a_cut_anywhere_loses_nothing_and_going_on_ends_the_same() {
    in_each(&all_ways(), |way, make, order| {
        let mut whole = make();
        let before = files(&whole);
        change(&mut whole);
        let (end, mut cuts) = (files(&whole), 0);
        for step in STEPS {
            for n in 0.. {
                let mut c = make();
                let (had, when) = (contents(&c.card()), format!("{way}: {step:?} {n}"));
                let plan = plan_of(&c);
                set_copy_cut(Some((step, n)));
                let done = try_change(&mut c, &plan);
                set_copy_cut(None);
                nothing_is_lost(&c, &had, &when);
                let there = contents(&c.card());
                // Of each game, one or the other.
                let has_one = there.contains(&noise(OLD_SIZE)) || there.contains(&noise(NEW_SIZE));
                assert!(
                    has_one || order != Order::Both,
                    "{when}: the card has neither"
                );
                if done.is_ok() {
                    break;
                }
                cuts += 1;
                if paused_job(&c.data(), &c.storage()).unwrap().is_some() {
                    let report = go_on(&mut c);
                    assert!(report.failed.is_empty(), "{when}: {report:#?}");
                    assert!(report.paused.is_none(), "{when}: {report:#?}");
                    let stayed = report.changed.iter().flat_map(|g| &g.stayed).next();
                    assert_eq!(stayed, None, "{when}");
                }
                let now = files(&c);
                let differs: Vec<_> = (end.keys().chain(now.keys()))
                    .filter(|k| end.get(*k) != now.get(*k))
                    .collect();
                assert!(differs.is_empty(), "{when}: {differs:?}");
                nothing_is_lost(&c, &had, &when);
                // What went on can be undone as what had no cut.
                let undone = undo(&mut c);
                assert!(undone.stays.is_empty(), "{when}: {undone:#?}");
                assert!(files(&c) == before, "{when}: {:?}", names(&c));
            }
        }
        assert!(cuts > 25, "{way}: only {cuts} cuts");
    });
}

/// Each file that got a name is saved with it: a pull right after that would
/// leave it empty on Linux.
#[test]
fn what_gets_a_name_is_saved() {
    in_each(&all_ways(), |way, make, _| {
        for cut in [None, Some((Step::SetAside, 0)), Some((Step::Done, 0))] {
            for undoes in [true, false] {
                let (mut c, unsaved) = (make(), copying::Unsaved::default());
                let (plan, root) = (plan_of(&c), c.card().canonicalize().unwrap());
                let watching = unsaved.watch(cut);
                assert_eq!(try_change(&mut c, &plan).is_err(), cut.is_some());
                drop(watching);
                let watching = unsaved.watch(None);
                if cut.is_some() && !undoes {
                    assert!(go_on(&mut c).paused.is_none());
                }
                let when = format!("{way}, {cut:?}, undoes {undoes}");
                if cut.is_none() || !undoes {
                    let left = unsaved.left(&root);
                    assert!(left.is_empty(), "{when}: not saved: {left:#?}");
                }
                assert!(undo(&mut c).stays.is_empty());
                drop(watching);
                let left = unsaved.left(&root);
                assert!(left.is_empty(), "{when}, undone: not saved: {left:#?}");
            }
        }
    });
}

/// The user stops while the old one is read: the new one, whole by then, is
/// taken back. What has its names later is the old one, also the file that is
/// the same in both.
#[test]
fn stopping_and_going_on_never_takes_the_old_sheet_for_the_new_one() {
    for then_undo in [false, true] {
        let mut c = sheet();
        let (before, plan) = (files(&c), plan_of(&c));
        assert_eq!(plan.changes[0].order, Order::Both);
        let cancel: &'static AtomicBool = Box::leak(Box::default());
        let watching = once_at(Step::Ready, 0, |_| {
            cancel.store(true, Ordering::Relaxed);
            Act::Go
        });
        let leave = c.leave();
        let report = c.with(|db, env| {
            let env = CopyEnv { cancel, ..*env };
            change_games(db, leave, &plan, &env).unwrap()
        });
        drop(watching);
        assert_eq!(report.paused, Some(Paused::Stopped), "{report:#?}");
        assert!(files(&c) == before, "{:?}", c.there());
        if then_undo {
            assert!(undo(&mut c).stays.is_empty());
            assert!(files(&c) == before, "{:?}", c.there());
            continue;
        }
        let report = go_on(&mut c);
        assert!(
            files(&c).contains_key(SHEET),
            "the user's sheet went: {:?} {report:#?}",
            c.there()
        );
        assert!(
            report.paused.is_none() && report.failed.is_empty(),
            "{report:#?}"
        );
        assert_eq!(files(&c)[TRACK], Some(noise(NEW_SIZE)));
    }
}

#[test]
fn undoing_gives_the_old_one_back_also_after_a_cut() {
    in_each(&all_ways(), |way, make, _| {
        let mut c = make();
        let before = files(&c);
        change(&mut c);
        let undone = undo(&mut c);
        assert!(
            undone.stays.is_empty() && undone.paused.is_none(),
            "{way}: {undone:#?}"
        );
        assert!(files(&c) == before, "{way}: {:?}", names(&c));
        for step in STEPS {
            for n in 0.. {
                let mut c = make();
                let when = format!("{way}: {step:?} {n}");
                let plan = plan_of(&c);
                set_copy_cut(Some((step, n)));
                let done = try_change(&mut c, &plan);
                set_copy_cut(None);
                if done.is_ok() {
                    break;
                }
                let undone = undo(&mut c);
                assert!(undone.stays.is_empty(), "{when}: {undone:#?}");
                assert!(files(&c) == before, "{when}: {:?}", names(&c));
            }
        }
    });
}

/// An error, with the card there: the old one or the new one is whole with
/// its name, or the job waits.
#[test]
fn an_error_anywhere_leaves_one_of_the_two() {
    in_each(&ways(), |way, make, _| {
        for step in STEPS {
            for n in 0.. {
                let mut c = make();
                let (had, when) = (contents(&c.card()), format!("{way}: {step:?} {n}"));
                let plan = plan_of(&c);
                let failed = std::rc::Rc::new(std::cell::Cell::new(false));
                let now = failed.clone();
                let watching = once_at(step, n, move |_| {
                    now.set(true);
                    Act::Fail(ErrorKind::PermissionDenied.into())
                });
                let report = try_change(&mut c, &plan);
                drop(watching);
                nothing_is_lost(&c, &had, &when);
                let there = files(&c);
                let is = |rel: &str, size| there.get(rel) == Some(&Some(noise(size)));
                let one = is(OLD, OLD_SIZE) || is(OLD, NEW_SIZE) || is(NEW, NEW_SIZE);
                let waits = paused_job(&c.data(), &c.storage()).unwrap().is_some();
                assert!(one || waits, "{when}: {report:#?} {:?}", names(&c));
                if !failed.get() {
                    break;
                }
            }
        }
    });
}

/// Without room for both, a copy that fails puts the old one back.
#[test]
fn a_copy_that_fails_gives_the_old_one_back() {
    let mut c = tight();
    let before = files(&c);
    let plan = plan_of(&c);
    let watching = copying::at_each(|step, path| {
        if step == Step::Flushed && path.metadata().is_ok_and(|m| m.len() == NEW_SIZE as u64) {
            copying::spoil(path);
        }
        Act::Go
    });
    let report = try_change(&mut c, &plan).unwrap();
    drop(watching);
    let why = CopyWhy::ReadBack;
    assert_eq!(report.failed[0].1, ChangeWhy::Copy { why }, "{report:#?}");
    assert!(files(&c) == before, "{:?}", names(&c));
    assert!(paused_job(&c.data(), &c.storage()).unwrap().is_none());
}

/// The library's file cannot be read: the old one was not even set aside.
#[test]
fn a_new_one_that_changed_leaves_the_old_one_alone() {
    for (way, make, _) in ways() {
        let mut c = make();
        let (before, plan) = (files(&c), plan_of(&c));
        let own = std::fs::read_dir(c.p.root().join("snes"))
            .unwrap()
            .flatten()
            .next();
        std::fs::write(own.unwrap().path(), noise(5)).unwrap();
        let asides = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = asides.clone();
        let watching = copying::at_each(move |step, _| {
            seen.set(seen.get() + usize::from(step == Step::SetAside));
            Act::Go
        });
        let report = try_change(&mut c, &plan).unwrap();
        drop(watching);
        assert_eq!(report.failed.len(), 1, "{way}: {report:#?}");
        assert_eq!(asides.get(), 0, "{way}");
        assert!(files(&c) == before, "{way}: {:?}", names(&c));
        assert!(kept(&c).is_empty(), "{way}");
    }
}

/// Each reason is found before anything is touched.
#[test]
fn what_cannot_go_is_said_in_the_plan() {
    let why = |c: &Copying| {
        let plan = plan_of(c);
        assert!(plan.changes.is_empty(), "{plan:#?}");
        plan.left[0].why.clone()
    };
    // It is the same one.
    let c = two();
    pair_as(&c, OLD, "same");
    assert_eq!(why(&c), NotChanged::NotAnother);
    // There is no room, even without the old one.
    let c = two();
    c.p.f.fake.set_space("uuid:console", 1 << 40, 64 << 20);
    assert!(matches!(why(&c), NotChanged::NoRoom { .. }));
    // Something else has the name of the new one.
    let c = two();
    put(&c.card(), NEW, b"mine", T);
    let taken = LeftOut::NameTaken { path: NEW.into() };
    assert_eq!(why(&c), NotChanged::New { why: taken });
    // The library's is cut: it never takes the place of a whole one.
    let c = two();
    (c.p.f.db.conn())
        .execute(
            "UPDATE device_games SET whole = 'no-library' WHERE rel_path = ?1",
            [OLD],
        )
        .unwrap();
    let cut = LeftOut::Incomplete { file: None };
    assert_eq!(why(&c), NotChanged::New { why: cut });
    // Its disk is away.
    let c = two();
    std::fs::remove_file(c.p.root().join("snes/Game (USA) (Rev 1).sfc")).unwrap();
    assert!(matches!(why(&c), NotChanged::New { .. }));
}

/// Some consoles name the save after the whole file name.
#[test]
fn another_format_is_said() {
    let c = two();
    assert!(!plan_of(&c).changes[0].other_format);
    pair_as(&c, OLD, "other-format");
    assert!(plan_of(&c).changes[0].other_format);
}

/// Neither would be there: the new one stays until the old one can come back.
#[test]
fn an_undo_without_the_old_one_leaves_the_new_one() {
    let mut c = two();
    change(&mut c);
    let after = files(&c);
    std::fs::remove_dir_all(c.data().join("devices-kept")).unwrap();
    let undone = undo(&mut c);
    assert_eq!(undone.stays.len(), 1, "{undone:#?}");
    assert!(files(&c) == after, "{:?}", names(&c));
}

/// The undo itself is cut, and undone again.
#[test]
fn an_undo_that_is_cut_loses_nothing_and_ends_the_same() {
    in_each(&all_ways(), |way, make, _| {
        let mut cuts = 0;
        for step in STEPS {
            for n in 0.. {
                let mut c = make();
                let (before, had) = (files(&c), contents(&c.card()));
                let when = format!("{way}: {step:?} {n}");
                change(&mut c);
                let (job, leave) = (c.job_id(), c.leave());
                set_copy_cut(Some((step, n)));
                let done = c.with(|db, env| undo_removal(db, leave, &job, false, env));
                set_copy_cut(None);
                nothing_is_lost(&c, &had, &when);
                if done.is_ok() {
                    break;
                }
                cuts += 1;
                let undone = undo(&mut c);
                assert!(undone.stays.is_empty(), "{when}: {undone:#?}");
                assert!(files(&c) == before, "{when}: {:?}", names(&c));
            }
        }
        assert!(cuts > 8, "{way}: only {cuts} cuts");
    });
}

/// The old one would not fit: the card keeps the new one meanwhile.
#[test]
fn an_undo_without_room_does_not_touch_the_new_one() {
    let mut c = two();
    change(&mut c);
    let after = files(&c);
    c.p.f.fake.set_space("uuid:console", 1 << 40, 0);
    let undone = undo(&mut c);
    assert!(undone.paused.is_some(), "{undone:#?}");
    assert!(files(&c) == after, "{:?}", names(&c));
    c.p.f.fake.set_space("uuid:console", 1 << 40, 1 << 39);
    assert!(undo(&mut c).stays.is_empty());
    assert_eq!(files(&c)[OLD], Some(noise(OLD_SIZE)));
}

#[test]
fn the_cover_of_the_new_one_goes_with_it() {
    let mut c = several();
    let plan = plan_of(&c);
    let orders: Vec<_> = plan.changes.iter().map(|c| c.order).collect();
    assert_eq!(orders, [Order::Both, Order::Both]);
    let before = files(&c);
    let report = change(&mut c);
    assert_eq!((report.changed.len(), report.pictures_failed), (2, 0));
    assert!(files(&c).contains_key(COVER), "{:?}", files(&c).keys());
    let list = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    assert_eq!(list.matches("<image>").count(), 1, "{list}");
    assert_eq!(list.matches("<favorite>").count(), 1, "{list}");
    assert_eq!(list.matches("<game>").count(), 1, "{list}");
    let undone = undo(&mut c);
    assert_eq!(undone.back.len(), 2, "{undone:#?}");
    assert!(files(&c) == before, "{:?}", files(&c).keys());
}

/// A game that differs only in its capitals stays, and so does what the
/// console knew of it.
#[test]
fn what_the_console_knew_of_a_twin_stays_with_it() {
    const TWIN: &str = "roms/snes/GAME (USA).sfc";
    let mut c = two();
    if !tells_capitals(&c) {
        return;
    }
    put(&c.card(), TWIN, &noise(OLD_SIZE + 1), T);
    look(&mut c);
    let apart = "UPDATE device_games SET game_id = NULL, relation = NULL WHERE rel_path = ?1";
    assert_eq!(c.p.f.db.conn().execute(apart, [OLD]).unwrap(), 1);
    pair_as(&c, TWIN, "other-version");
    let report = change(&mut c);
    assert_eq!((report.changed.len(), report.lists_failed.len()), (1, 0));
    let there = names(&c);
    assert!(there.contains(&OLD.to_string()) && !there.contains(&TWIN.to_string()));
    let list = || std::fs::read_to_string(c.card().join(LIST)).unwrap();
    assert_eq!(list(), LINES);
    assert!(undo(&mut c).stays.is_empty());
    assert!(names(&c).contains(&TWIN.to_string()));
    assert_eq!(std::fs::read_to_string(c.card().join(LIST)).unwrap(), LINES);
}

/// The console wrote in its list since: what it wrote stays.
#[test]
fn an_undo_changes_only_the_lines_of_its_games() {
    let mut c = two();
    change(&mut c);
    let list = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    let other = "\t<game><path>./Other.sfc</path><playcount>3</playcount></game>\n</gameList>";
    put(
        &c.card(),
        LIST,
        list.replace("</gameList>", other).as_bytes(),
        T,
    );
    assert!(undo(&mut c).stays.is_empty());
    let now = std::fs::read_to_string(c.card().join(LIST)).unwrap();
    assert!(
        now.contains("./Other.sfc") && now.contains("My name"),
        "{now}"
    );
    assert!(!now.contains("(Rev 1)"), "{now}");
}

/// The copy failed, the old one was coming back, and that was cut.
#[test]
fn a_cut_while_the_old_one_comes_back_goes_on() {
    let mut cuts = 0;
    for step in STEPS {
        for n in 0.. {
            let mut c = tight();
            let (before, had) = (files(&c), contents(&c.card()));
            let plan = plan_of(&c);
            let (failed, seen) = (std::cell::Cell::new(false), std::cell::Cell::new(0));
            let watching = copying::at_each(move |at, path| {
                let is_new = path.metadata().is_ok_and(|m| m.len() == NEW_SIZE as u64);
                if at == Step::Flushed && is_new {
                    copying::spoil(path);
                    failed.set(true);
                } else if failed.get() && at == step {
                    seen.set(seen.get() + 1);
                    if seen.get() == n + 1 {
                        return Act::Kill;
                    }
                }
                Act::Go
            });
            let done = try_change(&mut c, &plan);
            drop(watching);
            let when = format!("{step:?} {n}");
            nothing_is_lost(&c, &had, &when);
            if done.is_ok() {
                break;
            }
            cuts += 1;
            let report = go_on(&mut c);
            assert!(report.paused.is_none(), "{when}: {report:#?}");
            nothing_is_lost(&c, &had, &when);
            let now = files(&c);
            let new = now.get(NEW) == Some(&Some(noise(NEW_SIZE)));
            assert!(new || now == before, "{when}: {report:#?} {:?}", names(&c));
        }
    }
    assert!(cuts > 8, "only {cuts} cuts");
}

#[test]
fn a_folder_with_the_same_name_waits_for_the_old_one_to_go() {
    let mut c = folder();
    let before = files(&c);
    change(&mut c);
    let eboot = "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    assert_eq!(files(&c)[eboot], Some(noise(900)));
    assert_eq!(kept(&c).len(), 1);
    assert!(undo(&mut c).stays.is_empty());
    assert!(files(&c) == before);
}

/// A file that nobody knows is never deleted, nor its folder changed: also
/// one of the same size as the library's.
#[test]
fn a_folder_with_something_else_inside_does_not_change() {
    for eboot in [noise(1700), old_eboot()] {
        let plan = plan_of(&folder_with(eboot));
        assert!(plan.changes.is_empty());
        let why = &plan.left[0].why;
        let NotChanged::Out { why } = why else {
            panic!("{why:?}");
        };
        assert!(matches!(why, NotOut::UnknownFiles { .. }), "{why:?}");
    }
}

/// What the first one takes is not there for the second one.
#[test]
fn the_room_is_counted_once() {
    let c = several();
    let cluster = coverly_core::organize::cluster_size(&c.card()).unwrap_or(1);
    let blocks = |n: usize| (n as u64).div_ceil(cluster) * cluster;
    let second = blocks(NEW_SIZE) + blocks(copying::png(40, 60).len());
    (c.p.f.fake).set_space("uuid:console", 1 << 40, (64 << 20) + second);
    // The library's other game goes first, by its place on the card.
    let plan = plan_of(&c);
    let orders: Vec<_> = plan.changes.iter().map(|c| c.order).collect();
    let why = ApartWhy::NoRoom;
    assert_eq!(orders, [Order::Both, Order::OldFirst { why }], "{plan:#?}");
}

/// The change was cut, and its undo too, more than once.
#[test]
fn undoing_twice_after_two_cuts_loses_nothing() {
    let why = Order::Both;
    let ways: [Way; 2] = [("one name", same_name, why), ("one sheet", sheet, why)];
    in_each(&ways, |way, make, _| {
        let mut cuts = 0;
        for first in [Step::Ready, Step::SetAside, Step::Named, Step::Done] {
            for step in STEPS {
                for n in 0.. {
                    let mut c = make();
                    let (before, had) = (files(&c), contents(&c.card()));
                    let (plan, when) = (plan_of(&c), format!("{way}: {first:?}, {step:?} {n}"));
                    set_copy_cut(Some((first, 0)));
                    assert!(try_change(&mut c, &plan).is_err(), "{when}");
                    let (job, leave) = (c.job_id(), c.leave());
                    set_copy_cut(Some((step, n)));
                    let done = c.with(|db, env| undo_removal(db, leave, &job, false, env));
                    set_copy_cut(None);
                    nothing_is_lost(&c, &had, &when);
                    if done.is_ok() {
                        break;
                    }
                    cuts += 1;
                    let undone = undo(&mut c);
                    assert!(undone.stays.is_empty(), "{when}: {undone:#?}");
                    assert!(files(&c) == before, "{when}: {:?}", names(&c));
                }
            }
        }
        assert!(cuts > 3, "only {cuts} cuts");
    });
}

/// The new one got its name, the job stopped, and the user changed the new
/// one: it is the user's now, and the old one is not left with a name that
/// nobody knows.
#[test]
fn a_new_one_that_the_user_changed_stays_with_the_old_one() {
    let stopped = |make: fn() -> Copying, new: &str| {
        let mut c = make();
        let plan = plan_of(&c);
        set_copy_cut(Some((Step::Done, 0)));
        assert!(try_change(&mut c, &plan).is_err());
        set_copy_cut(None);
        put(&c.card(), new, b"changed by the user", T);
        let undone = undo(&mut c);
        let why = NewWhy::Changed;
        assert_eq!(undone.stays.len(), 1, "{undone:#?}");
        assert_eq!(files(&c)[new], Some(b"changed by the user".to_vec()));
        (c, undone.stays[0].why.clone(), BackWhy::NewStays { why })
    };
    let (c, why, new_stays) = stopped(two, NEW);
    assert_eq!(why, new_stays);
    assert_eq!(files(&c)[OLD], Some(noise(OLD_SIZE)));
    assert!(paused_job(&c.data(), &c.storage()).unwrap().is_none());
    // Its name is taken: it waits aside, and the job with it.
    let (mut c, why, _) = stopped(same_name, OLD);
    assert_eq!(why, BackWhy::NameTaken);
    assert!(contents(&c.card()).contains(&noise(OLD_SIZE)));
    assert!(paused_job(&c.data(), &c.storage()).unwrap().is_some());
    std::fs::remove_file(c.card().join(OLD)).unwrap();
    assert!(undo(&mut c).stays.is_empty());
    assert_eq!(files(&c)[OLD], Some(noise(OLD_SIZE)));
}
