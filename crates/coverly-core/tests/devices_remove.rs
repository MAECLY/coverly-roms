//! Taking games off a card (devices spec V33): whatever happens in the
//! middle, no bytes that the user had are nowhere.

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

use std::io::ErrorKind;

use copying::{at_each, each_kind, folder_game, once_at, spoil, steps, Copying, File};
use coverly_core::devices::copy::{Act, Paused, Step};
use coverly_core::devices::journal::{device_job, paused_job, OutState, SafeIn};
use coverly_core::devices::put_back::undo_removal;
use coverly_core::devices::remove::OutWhy;
use coverly_core::devices::DeviceError;
use devices_fx::{noise, put, tree, T};
use removing::{
    contents, copied, cut, ids, kept, look, nothing_is_lost, plan, plan_as, remove, rest,
    tells_capitals, try_remove, with,
};

/// A game that the library has too, one that it has not, and what is of
/// nobody.
fn mixed() -> Copying {
    let rest = rest();
    let mut there: Vec<File> = vec![
        ("roms/snes/A.sfc", noise(900)),
        ("roms/nes/Only.nes", noise(700)),
        ("roms/nes/Only.sav", noise(70)),
        ("prod.keys", noise(30)),
    ];
    there.extend(rest.iter().map(|(rel, body)| (&**rel, body.clone())));
    with(&[("snes/A.sfc", noise(900))], &there)
}

fn on_card(c: &Copying, rel: &str) -> bool {
    c.card().join(rel).exists()
}

#[test]
fn what_the_library_has_goes_and_the_rest_is_kept() {
    let mut c = mixed();
    let had = contents(&c.card());
    let library = tree(&c.p.root());
    let report = remove(&mut c);
    assert_eq!(report.removed.len(), 2, "{report:#?}");
    assert!(report.failed.is_empty() && report.paused.is_none());
    assert_eq!(report.removed.iter().filter(|g| g.kept).count(), 1);
    let there = c.there().into_iter().filter(|p| !p.starts_with("roms/gb"));
    assert_eq!(
        there.collect::<Vec<_>>(),
        [
            "prod.keys",
            "roms",
            "roms/nes",
            "roms/nes/Only.sav",
            "roms/snes"
        ]
    );
    let kept = kept(&c);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].place, "roms/nes/Only.nes");
    assert!(kept[0].only_copy);
    assert_eq!(tree(&c.p.root()), library);
    nothing_is_lost(&c, &had, "at the end");

    // The journal says where the bytes of each one are.
    let job = device_job(&c.data(), &report.job).unwrap();
    assert!(job.complete);
    assert!(job.outs.iter().all(|o| o.state == OutState::Done));
    let safe = |system: &str| {
        let of = |o: &&coverly_core::devices::journal::JobOut| {
            o.open.as_ref().is_some_and(|g| g.system == system)
        };
        let out = job.outs.iter().find(of).unwrap();
        out.open.as_ref().unwrap().files[0].safe.clone()
    };
    assert!(matches!(safe("snes"), SafeIn::Library { .. }));
    assert!(matches!(safe("nes"), SafeIn::Kept { .. }));
}

/// Same name, same size, and other bytes.
#[test]
fn bytes_that_differ_are_kept_whatever_the_plan_said() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let plan = plan(&c);
    spoil(&c.p.root().join("snes/A.sfc"));
    let had = contents(&c.card());
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.removed.len(), 1);
    assert_eq!(kept(&c).len(), 1);
    nothing_is_lost(&c, &had, "at the end");
}

#[test]
fn a_file_that_changed_since_the_plan_stays() {
    let mut c = mixed();
    let plan = plan(&c);
    put(&c.card(), "roms/nes/Only.nes", &noise(701), T + 60);
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.removed.len(), 1);
    assert_eq!(report.failed[0].1, OutWhy::Changed);
    assert!(on_card(&c, "roms/nes/Only.nes"));
}

/// The folder of the card is the one of the library by another way: to take
/// a file out of one is to take it out of the other.
#[cfg(unix)]
#[test]
fn the_file_of_the_library_itself_is_never_removed() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let there = c.card().join("roms/snes/A.sfc");
    // The plan sees that too: here it comes after it.
    let plan = plan(&c);
    std::fs::remove_file(&there).unwrap();
    std::fs::hard_link(c.p.root().join("snes/A.sfc"), &there).unwrap();
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.failed[0].1, OutWhy::MayBeLibrary);
    assert!(there.is_file());
    assert!(c.p.root().join("snes/A.sfc").is_file());
}

/// Nor one whose other name is where nobody looks.
#[cfg(unix)]
#[test]
fn a_file_with_another_name_stays() {
    let mut c = with(&[], &[("roms/snes/Only.sfc", noise(800))]);
    let plan = plan(&c);
    let there = c.card().join("roms/snes/Only.sfc");
    std::fs::hard_link(&there, c.p.path("another name")).unwrap();
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.failed[0].1, OutWhy::MayBeLibrary);
    assert!(there.is_file() && kept(&c).is_empty());
}

/// The library's file goes away, or changes, between the reading and the
/// deletion.
#[test]
fn the_library_is_looked_at_again_before_the_deletion() {
    for how in ["gone", "changed", "away"] {
        let mut c = copied(&[("snes/A.sfc", noise(900))]);
        let had = contents(&c.card());
        let (root, away) = (c.p.root(), c.p.path("away"));
        let plan = plan(&c);
        let _w = once_at(Step::SetAside, 0, move |_| {
            let file = root.join("snes/A.sfc");
            match how {
                "gone" => std::fs::remove_file(file).unwrap(),
                "changed" => std::fs::write(file, noise(901)).unwrap(),
                _ => std::fs::rename(&root, &away).unwrap(),
            }
            Act::Go
        });
        let report = try_remove(&mut c, &plan).unwrap();
        assert!(report.removed.is_empty(), "{how}");
        assert_eq!(report.failed[0].1, OutWhy::LibraryChanged, "{how}");
        assert!(on_card(&c, "roms/snes/A.sfc"), "{how}");
        nothing_is_lost(&c, &had, how);
    }
}

const STEPS: [Step; 17] = [
    Step::Temp,
    Step::Part,
    Step::Written,
    Step::Flushed,
    Step::ReadBack,
    Step::Kept,
    Step::Manifest,
    Step::Opened,
    Step::Named,
    Step::SetAside,
    Step::LookedAgain,
    Step::Going,
    Step::Deleted,
    Step::Done,
    Step::Stored,
    Step::Ready,
    Step::NamesFlushed,
];

/// Killed at each time of each step. The keys and the saves do not move.
#[test]
fn a_cut_at_any_moment_loses_nothing() {
    let mut seen = Vec::new();
    for step in STEPS {
        for n in 0.. {
            let mut own = each_kind();
            let there: Vec<File> = vec![
                ("roms/snes/Only.sfc", noise(800)),
                ("roms/snes/Only.srm", noise(80)),
                ("prod.keys", noise(30)),
            ];
            own.push(("nes/B.nes", noise(600)));
            let mut c = Copying::new(&own, &there);
            c.copy();
            look(&mut c);
            let had = contents(&c.card());
            let when = format!("{step:?} {n}");
            let was_cut = cut(&mut c, step, n);
            nothing_is_lost(&c, &had, &when);
            assert!(on_card(&c, "prod.keys"), "{when}");
            assert!(on_card(&c, "roms/snes/Only.srm"), "{when}");
            if !was_cut {
                break;
            }
            seen.push(step);
            // And the job waits for the user.
            let paused = paused_job(&c.data(), &c.storage()).unwrap();
            assert!(paused.is_some(), "{when}");
        }
    }
    for step in [
        Step::Manifest,
        Step::SetAside,
        Step::LookedAgain,
        Step::Going,
        Step::Deleted,
    ] {
        assert!(seen.contains(&step), "{step:?} never happened");
    }
}

/// An error at each time of each step, of the card or of the computer.
#[test]
fn an_error_at_any_moment_loses_nothing() {
    for step in STEPS {
        for n in 0.. {
            let mut c = Copying::new(
                &each_kind(),
                &[("roms/snes/Only.sfc", noise(800)), ("prod.keys", noise(30))],
            );
            c.copy();
            look(&mut c);
            let had = contents(&c.card());
            let when = format!("{step:?} {n}");
            let plan = plan(&c);
            let failed = std::rc::Rc::new(std::cell::Cell::new(false));
            let now = failed.clone();
            let watching = once_at(step, n, move |_| {
                now.set(true);
                Act::Fail(ErrorKind::PermissionDenied.into())
            });
            let _ = try_remove(&mut c, &plan);
            drop(watching);
            nothing_is_lost(&c, &had, &when);
            assert!(on_card(&c, "prod.keys"), "{when}");
            if !failed.get() {
                break;
            }
        }
    }
}

/// No file of a game goes until all of them can.
#[test]
fn a_game_goes_whole_or_stays_whole() {
    let mut c = copied(&each_kind());
    let before = contents(&c.card());
    let library = c.p.root();
    let plan = plan(&c);
    let _w = once_at(Step::SetAside, 1, move |_| {
        for track in ["Disc (Track 1).bin", "Disc (Track 2).bin"] {
            let _ = std::fs::remove_file(library.join("psx").join(track));
        }
        Act::Go
    });
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.failed.len(), 1, "{report:#?}");
    for name in ["Disc.cue", "Disc (Track 1).bin", "Disc (Track 2).bin"] {
        assert!(on_card(&c, &format!("roms/psx/{name}")), "{name}");
    }
    nothing_is_lost(&c, &before, "at the end");
}

/// In this order, and never another.
#[test]
fn nothing_is_deleted_before_its_copy_is_named_and_looked_at() {
    let mut c = with(&[], &[("roms/snes/Only.sfc", noise(800))]);
    let plan = plan(&c);
    let (watching, seen) = steps();
    try_remove(&mut c, &plan).unwrap();
    drop(watching);
    let seen = seen.borrow();
    let at = |step: Step| seen.iter().position(|s| *s == step).unwrap();
    let order = [
        Step::Kept,
        Step::Manifest,
        Step::Opened,
        Step::SetAside,
        Step::LookedAgain,
        Step::Going,
        Step::Deleted,
        Step::Done,
        Step::Stored,
    ];
    assert!(order.windows(2).all(|w| at(w[0]) < at(w[1])), "{seen:?}");
}

#[test]
fn a_computer_without_room_removes_only_what_the_library_has() {
    let mut c = mixed();
    let plan = plan(&c);
    c.p.f.fake.set_space("uuid:DISK", 1 << 40, 64 << 20);
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.removed.len(), 1);
    assert_eq!(report.failed[0].1, OutWhy::NoRoomToKeep);
    assert!(on_card(&c, "roms/nes/Only.nes"));
}

/// «Este no» goes with it, and what the user said before is noted.
#[test]
fn a_game_that_was_removed_is_not_copied_again() {
    let mut c = copied(&[("snes/A.sfc", noise(900))]);
    remove(&mut c);
    assert_eq!(
        c.count("SELECT count(*) FROM device_picks WHERE take = 0"),
        1
    );
    assert_eq!(c.count("SELECT count(*) FROM device_games"), 0);
    assert_eq!(c.count("SELECT count(*) FROM device_left"), 0);
    look(&mut c);
    assert_eq!(c.count("SELECT count(*) FROM device_held"), 0);
    assert!(c.plan().is_empty());
}

#[test]
fn one_job_at_a_time_and_only_on_its_card() {
    let mut c = mixed();
    assert!(cut(&mut c, Step::SetAside, 0));
    let again = plan(&c);
    let refused = try_remove(&mut c, &again);
    assert!(
        matches!(refused, Err(DeviceError::Busy { .. })),
        "{refused:?}"
    );

    let mut c = mixed();
    let mut other = plan(&c);
    other.storage = "other".into();
    assert!(matches!(
        try_remove(&mut c, &other),
        Err(DeviceError::BadChoice)
    ));
}

/// The card is pulled out while a file is being kept, or set aside.
#[test]
fn a_card_that_leaves_pauses_the_job() {
    for step in [Step::Kept, Step::SetAside, Step::LookedAgain] {
        let mut c = mixed();
        let had = contents(&c.card());
        let plan = plan(&c);
        let (card, away) = (c.card(), c.p.path("pulled"));
        let (from, to) = (card.clone(), away.clone());
        let watching = once_at(step, 0, move |_| {
            std::fs::rename(&from, &to).unwrap();
            Act::Go
        });
        let report = try_remove(&mut c, &plan).unwrap();
        drop(watching);
        assert_eq!(report.paused, Some(Paused::Card), "{step:?}");
        std::fs::rename(&away, &card).unwrap();
        nothing_is_lost(&c, &had, &format!("{step:?}"));
    }
}

/// Stopped by the user between two games.
#[test]
fn the_user_can_stop_it() {
    let mut c = mixed();
    let had = contents(&c.card());
    let plan = plan(&c);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let now = stop.clone();
    let _w = at_each(move |step, _| {
        if step == Step::Done {
            now.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Act::Go
    });
    let leave = c.leave();
    let report = c.with(|db, env| {
        let env = coverly_core::devices::copy::CopyEnv {
            write: coverly_core::devices::card_file::WriteEnv { ..env.write },
            cancel: &stop,
            ..*env
        };
        coverly_core::devices::remove::remove_games_from(db, leave, &plan, &env).unwrap()
    });
    assert_eq!((report.paused, report.left), (Some(Paused::Stopped), 1));
    assert_eq!(report.removed.len(), 1);
    nothing_is_lost(&c, &had, "stopped");
}

#[test]
fn an_empty_folder_of_a_game_goes_and_one_with_something_stays() {
    let mut c = copied(&folder_game());
    let licence = "roms/ps3/Game.ps3/PS3_GAME/USRDIR/game.rap";
    put(&c.card(), licence, &noise(16), T);
    look(&mut c);
    remove(&mut c);
    assert!(on_card(&c, licence));
    assert!(!on_card(&c, "roms/ps3/Game.ps3/PS3_DISC.SFB"));

    let mut c = copied(&folder_game());
    remove(&mut c);
    assert!(!on_card(&c, "roms/ps3/Game.ps3"));
    assert!(on_card(&c, "roms/ps3"));
    assert!(ids(&c).is_empty());
}

const LIST: &str = "roms/gba/gamelist.xml";

/// With a favourite of each game, and something that Coverly does not know.
fn old_list() -> String {
    let game = |n: &str| {
        format!("\t<game>\n\t\t<path>./{n}.gba</path>\n\t\t<name>{n}</name>\n\t\t<favorite>true</favorite>\n\t</game>\n")
    };
    format!(
        "<gameList>\n<!-- mine -->\n{}{}</gameList>\n",
        game("Mine"),
        game("A")
    )
}

/// A card of Batocera with a game of the user's, and one that Coverly copied
/// with its cover.
fn console() -> Copying {
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/.media/A.png", copying::png(40, 60)),
    ];
    let there: Vec<File> = vec![
        ("roms/gba/Mine.gba", noise(77)),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
        (LIST, old_list().into_bytes()),
    ];
    let mut c = Copying::of("batocera", "roms", &own, &there);
    c.copy();
    look(&mut c);
    c
}

/// The one of `console` with that name in the card.
fn only(c: &Copying, name: &str) -> Vec<String> {
    let sql = "SELECT id FROM device_games WHERE rel_path = ?1";
    let id = (c.p.f.db.conn()).query_row(sql, [format!("roms/gba/{name}.gba")], |r| r.get(0));
    vec![id.unwrap()]
}

fn list(c: &Copying) -> String {
    std::fs::read_to_string(c.card().join(LIST)).unwrap()
}

#[test]
fn its_cover_and_its_line_go_with_it() {
    let mut c = console();
    let cover = "roms/gba/images/A-image.png";
    assert!(on_card(&c, cover));
    let plan = plan_as(&c, &only(&c, "A"), false).unwrap();
    assert_eq!(plan.games[0].pictures.len(), 1);
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!((report.lists.len(), report.lists_failed.len()), (1, 0));
    assert!(!on_card(&c, cover) && !on_card(&c, "roms/gba/A.gba"));
    let now = list(&c);
    assert!(now.contains("./Mine.gba") && now.contains("<!-- mine -->"));
    assert!(!now.contains("./A.gba"), "{now}");
    assert!(!c.there().iter().any(|n| n.contains(".coverly-")));
}

/// A card of Batocera with `Two.gba` and `TWO.gba`, and that list.
fn twins(list: &str) -> Option<Copying> {
    let rest = rest();
    let mut there: Vec<File> = vec![
        ("roms/gba/Two.gba", noise(500)),
        ("system/configs/emulationstation/es_settings.cfg", noise(9)),
        (LIST, list.as_bytes().to_vec()),
    ];
    there.extend(copying::borrowed(&rest));
    let mut c = Copying::of("batocera", "roms", &[], &there);
    if !tells_capitals(&c) {
        return None;
    }
    put(&c.card(), "roms/gba/TWO.gba", &noise(600), T);
    look(&mut c);
    Some(c)
}

fn undo(c: &mut Copying) {
    let (job, leave) = (c.job_id(), c.leave());
    let undone = c.with(|db, env| undo_removal(db, leave, &job, false, env).unwrap());
    assert!(undone.stays.is_empty(), "{undone:#?}");
}

const LINE_OF_TWO: &str =
    "\t<game>\n\t\t<path>./Two.gba</path>\n\t\t<favorite>true</favorite>\n\t</game>\n";

/// On a card that tells capitals apart, the line of a game is not the one of
/// another that differs in them.
#[test]
fn the_line_of_a_twin_that_stays_is_not_touched() {
    let before = format!("<gameList>\n{LINE_OF_TWO}</gameList>\n");
    let Some(mut c) = twins(&before) else { return };
    let plan = plan_as(&c, &only(&c, "TWO"), false).unwrap();
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!((report.removed.len(), report.lists_failed.len()), (1, 0));
    assert!(on_card(&c, "roms/gba/Two.gba") && !on_card(&c, "roms/gba/TWO.gba"));
    assert_eq!(list(&c), before);
    assert!(kept(&c).iter().all(|f| f.list_entry.is_none()));
    undo(&mut c);
    assert!(on_card(&c, "roms/gba/TWO.gba"));
    assert_eq!(list(&c), before);
}

/// Both had a line, and the console wrote in the list before the undo.
#[test]
fn the_line_of_a_twin_comes_back_beside_the_other() {
    let of_twin = LINE_OF_TWO.replace("Two", "TWO");
    let before = format!("<gameList>\n{LINE_OF_TWO}{of_twin}</gameList>\n");
    let Some(mut c) = twins(&before) else { return };
    let plan = plan_as(&c, &only(&c, "TWO"), false).unwrap();
    try_remove(&mut c, &plan).unwrap();
    assert_eq!(list(&c), before.replace(&of_twin, ""));
    let more = "\t<game><path>./New.gba</path></game>\n</gameList>";
    let now = list(&c).replace("</gameList>", more);
    std::fs::write(c.card().join(LIST), now).unwrap();
    undo(&mut c);
    let now = list(&c);
    for one in ["./Two.gba", "./TWO.gba", "./New.gba"] {
        assert_eq!(now.matches(one).count(), 1, "{one}: {now}");
    }
}

/// Both go in one job, and one line is enough for both.
#[test]
fn two_twins_that_go_give_back_one_line_once() {
    let before = format!("<gameList>\n{LINE_OF_TWO}</gameList>\n");
    let Some(mut c) = twins(&before) else { return };
    remove(&mut c);
    assert!(!list(&c).contains("<game>"), "{}", list(&c));
    let more = "\t<game><path>./New.gba</path></game>\n</gameList>";
    let now = list(&c).replace("</gameList>", more);
    std::fs::write(c.card().join(LIST), now).unwrap();
    undo(&mut c);
    assert_eq!(list(&c).matches("<favorite>").count(), 1, "{}", list(&c));
}

/// The user has another cover there now.
#[test]
fn a_cover_that_is_another_one_stays() {
    let mut c = console();
    let cover = c.card().join("roms/gba/images/A-image.png");
    spoil(&cover);
    let plan = plan_as(&c, &only(&c, "A"), false).unwrap();
    assert_eq!(try_remove(&mut c, &plan).unwrap().removed.len(), 1);
    assert!(cover.is_file());
}

/// Killed at each step, the list there is the one of before or the new one.
#[test]
fn a_cut_leaves_a_whole_list() {
    for step in [
        Step::Opened,
        Step::Temp,
        Step::Written,
        Step::Flushed,
        Step::ReadBack,
        Step::Ready,
        Step::Named,
        Step::NamesFlushed,
        Step::Deleted,
        Step::Done,
    ] {
        for n in 0.. {
            let mut c = console();
            let before = list(&c);
            let plan = plan_as(&c, &only(&c, "A"), false).unwrap();
            coverly_core::devices::copy::set_copy_cut(Some((step, n)));
            let done = try_remove(&mut c, &plan);
            coverly_core::devices::copy::set_copy_cut(None);
            let is_list = |b: &Vec<u8>| {
                let text = String::from_utf8_lossy(b).into_owned();
                text == before || (text.ends_with("</gameList>\n") && text.contains("./Mine.gba"))
            };
            assert!(contents(&c.card()).iter().any(is_list), "{step:?} {n}");
            if done.is_ok() {
                break;
            }
        }
    }
}

/// The console did not save what it knows: its list is not touched, and the
/// game goes all the same.
#[test]
fn a_list_that_the_console_did_not_save_stays() {
    let mut c = console();
    let unsaved = "system/configs/emulationstation/recovery/gba/A.xml";
    put(&c.card(), unsaved, b"<game/>", T);
    let before = list(&c);
    let plan = plan_as(&c, &only(&c, "A"), false).unwrap();
    assert_eq!(plan.lists_stay.len(), 1);
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!((report.removed.len(), report.lists_failed.len()), (1, 1));
    assert_eq!(list(&c), before);
}

/// What the console said of it is with its copy.
#[test]
fn the_manifest_has_the_line_of_the_list() {
    let mut c = console();
    let plan = plan_as(&c, &only(&c, "Mine"), false).unwrap();
    try_remove(&mut c, &plan).unwrap();
    let kept = kept(&c);
    let line = kept[0].list_entry.as_ref().unwrap();
    assert_eq!((&*line.dir, &*line.rom), ("roms/gba", "./Mine.gba"));
    let entry = &line.text;
    assert!(entry.starts_with("<game>") && entry.ends_with("</game>"));
    assert!(entry.contains("./Mine.gba") && entry.contains("<favorite>true</favorite>"));
}

/// Something wrote in the file after its bytes were looked for, and before
/// it was deleted: what it wrote is nowhere else.
#[test]
fn what_is_written_at_the_last_moment_stays() {
    let mut c = with(&[], &[("roms/snes/Only.sfc", noise(800))]);
    let plan = plan(&c);
    let card = c.card().join("roms/snes");
    let _w = once_at(Step::Going, 0, move |_| {
        for e in std::fs::read_dir(&card).unwrap().flatten() {
            std::fs::write(e.path(), b"what was written now").unwrap();
        }
        Act::Go
    });
    let report = try_remove(&mut c, &plan).unwrap();
    assert_eq!(report.removed[0].stayed, ["roms/snes/Only.sfc"]);
    let now = std::fs::read(c.card().join("roms/snes/Only.sfc")).unwrap();
    assert_eq!(now, b"what was written now");
    assert_eq!(kept(&c).len(), 1);
}

/// The card is known by what is left on it.
#[test]
fn a_card_that_lost_half_of_its_games_is_still_known() {
    let own = copying::small(60);
    let mut c = Copying::new(&copying::borrowed(&own), &[]);
    c.copy();
    look(&mut c);
    let half: Vec<String> = ids(&c).into_iter().take(30).collect();
    let plan = plan_as(&c, &half, false).unwrap();
    assert_eq!(try_remove(&mut c, &plan).unwrap().removed.len(), 30);
    look(&mut c);
    assert_eq!(ids(&c).len(), 30);
    assert!(c.try_leave().is_ok());
}

/// The library is on the volume of the card, or nobody can tell: its file may
/// be the same one, or go with it.
#[test]
fn a_library_that_may_go_with_the_card_is_no_copy() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let plan = plan(&c);
    // Since the plan was made.
    let root = c.p.root();
    c.p.f.fake.mount(&root, "uuid:console");
    let report = try_remove(&mut c, &plan).unwrap();
    assert!(report.removed[0].kept, "{report:#?}");
    let kept = kept(&c);
    assert_eq!(kept.len(), 1);
    // Where it was seen is said all the same.
    assert!(kept[0].elsewhere.is_some());
}

/// The library's folder is the card's by another way, and its volume says
/// that it is another one.
#[cfg(unix)]
#[test]
fn a_library_that_is_the_card_by_another_way_stops_it() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    let plan = plan(&c);
    std::fs::rename(c.p.root(), c.p.path("away")).unwrap();
    std::os::unix::fs::symlink(c.card().join("roms"), c.p.root()).unwrap();
    let report = try_remove(&mut c, &plan).unwrap();
    assert!(report.removed.is_empty(), "{report:#?}");
    assert_eq!(report.failed[0].1, OutWhy::MayBeLibrary);
    assert!(on_card(&c, "roms/snes/A.sfc"));
}

/// The library knows that its game lacks something: the card's goes to the
/// computer.
#[test]
fn a_game_that_the_library_has_cut_is_kept() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    (c.p.f.db.conn())
        .execute("UPDATE device_games SET whole = 'no-library'", [])
        .unwrap();
    let plan = plan(&c);
    assert!(plan.games[0].library_cut);
    assert!(remove(&mut c).removed[0].kept);
    assert_eq!(kept(&c).len(), 1);
}

/// The next copy does not bring it back.
#[test]
fn what_was_removed_is_not_wanted_there() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    // The user had said nothing of it.
    (c.p.f.db.conn())
        .execute("DELETE FROM device_picks", [])
        .unwrap();
    remove(&mut c);
    let of = |take: u8| format!("SELECT count(*) FROM device_picks WHERE take = {take}");
    assert_eq!((c.count(&of(0)), c.count(&of(1))), (1, 0));
    assert!(c.plan().games.is_empty());
}
