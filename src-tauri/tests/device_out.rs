//! Taking games off a device, changing their version, and what this computer
//! keeps of them, from the app backend (devices spec §11.6 and §11.7).

mod device_app;
#[path = "../../crates/coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::fs;

use coverly_core::consoles::testing::ps3_sfo;
use coverly_core::devices::change::Order;
use coverly_core::devices::copy::{set_copy_hook, Act, Paused, Step};
use coverly_core::devices::removal::NotOut;
use coverly_core::devices::view::RowsQuery;
use coverly_core::library::LibraryDb;
use coverly_roms_lib::device_copy::{
    CopyAnswer, CopyEnd, CopyKind, CopyState, DeviceCopyView, JobGoes, JobRequest, Task,
};
use coverly_roms_lib::device_out::{
    apply_device_change, apply_device_removal, OutGames, RemovalView,
};
use coverly_roms_lib::error::IpcError;
use device_app::{app, names, Fx};
use devices_fx::{noise, put, T};

/// Five games of the library that were copied to a card with twenty of its
/// own.
fn copied() -> Fx {
    let f = Fx::new(5, true);
    assert_eq!(f.copy().done.len(), 5);
    f
}

/// The ids there of the games whose path has `part`.
fn there(f: &Fx, part: &str) -> Vec<String> {
    let rows = f.rows().into_iter().filter_map(|r| r.device);
    let of = rows.filter(|d| d.rel_path.contains(part));
    of.map(|d| d.id).collect()
}

fn of(games: Vec<String>) -> OutGames {
    OutGames {
        games,
        ..OutGames::default()
    }
}

fn plan(f: &Fx, games: Vec<String>) -> RemovalView {
    f.st.plan_device_removal(&f.id, of(games)).unwrap()
}

fn remove(f: &Fx, games: Vec<String>) -> DeviceCopyView {
    let plan = plan(f, games);
    let yes = plan.question.is_some();
    let answer = apply_device_removal(&f.st, &f.id, &plan.token, yes, &f.events);
    assert_eq!(answer.unwrap(), CopyAnswer::Started);
    let view = f.end();
    assert_eq!(view.error, None);
    view
}

fn removed(f: &Fx, part: &str) -> CopyEnd {
    remove(f, there(f, part)).end.unwrap()
}

#[test]
fn what_the_library_has_goes_and_comes_back() {
    let f = copied();
    let before = names(&f.card());
    let games = there(&f, "Game 00");
    let shown = plan(&f, games.clone());
    assert_eq!(shown.question, None);
    assert_eq!((shown.plan.games.len(), shown.plan.keeps), (5, 0));
    assert_eq!(names(&f.card()), before);

    let view = remove(&f, games);
    assert_eq!((view.kind, view.task), (CopyKind::Copy, Task::Remove));
    let end = view.end.unwrap();
    assert_eq!((end.task, end.of, end.done.len()), (Task::Remove, 5, 5));
    assert_eq!((end.kept, end.only_pictures), (0, false));
    assert!(end.not_taken.is_empty() && end.paused.is_none() && !end.not_kept);
    assert!(there(&f, "Game 00").is_empty());
    assert!(f.st.kept_files().unwrap().is_empty());

    let request = JobRequest {
        job: end.job.clone(),
        ..JobRequest::default()
    };
    let Ok(CopyAnswer::Ask { question, .. }) = f.go(JobGoes::Back, &request) else {
        panic!("it is asked");
    };
    assert_eq!((question.task, question.undo), (Task::Remove, Some(5)));
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((back.task, back.of, back.done.len()), (Task::Remove, 5, 5));
    assert!(back.not_back.is_empty());
    assert_eq!(names(&f.card()), before);
}

/// Of the games of the card that the library does not have, a copy is kept
/// first, and the undo takes it from there.
#[test]
fn an_only_copy_is_kept_on_the_computer() {
    let f = copied();
    let stock = there(&f, "Stock 00");
    let shown = plan(&f, stock.clone()).plan;
    assert_eq!((shown.counts.keep, shown.counts.only), (1, 1));
    assert_eq!(shown.keeps, 700);
    let end = removed(&f, "Stock 00");
    assert_eq!((end.done.len(), end.kept), (1, 1));

    let kept = f.st.kept_files().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].bytes, kept[0].only_bytes), (700, 700));
    assert_eq!(kept[0].device.as_deref(), Some(&*f.id));
    assert_eq!(kept[0].nickname.as_deref(), Some("Mi consola"));
    let day = kept[0].created_at.as_ref().unwrap();
    assert!(day.ends_with('Z') && day.len() == "2026-12-25T10:15:00Z".len());
    assert!(kept[0].games[0].only_copy && !kept[0].paused);

    let gone =
        f.st.empty_kept_files(std::slice::from_ref(&end.job), false)
            .unwrap();
    assert_eq!(gone.files, 0, "it is the only copy");
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!(back.done.len(), 1);
    // The one here stays until the user says so, and it is told.
    assert!(!kept[0].undone && f.st.kept_files().unwrap()[0].undone);
    assert_eq!(there(&f, "Stock 00").len(), 1);
}

#[test]
fn without_a_library_nothing_is_kept_and_nothing_fails() {
    let f = Fx::new(0, true);
    let empty = app(&f.base.join("nobody"), &f.resolver);
    assert!(empty.kept_files().unwrap().is_empty());
}

#[test]
fn what_is_kept_is_deleted_when_it_is_said_twice() {
    let f = copied();
    let end = removed(&f, "Stock 00");
    let gone =
        f.st.empty_kept_files(std::slice::from_ref(&end.job), true)
            .unwrap();
    assert_eq!((gone.files, gone.bytes), (1, 700));
    assert!(f.st.kept_files().unwrap().is_empty());
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((back.done.len(), back.not_back.len()), (0, 1));
}

#[test]
fn a_whole_filter_goes_without_the_ones_left_out() {
    let f = copied();
    let out = there(&f, "Stock 03");
    let games = OutGames {
        filter: Some(RowsQuery {
            system: Some("gba".into()),
            ..RowsQuery::default()
        }),
        except: out.clone(),
        ..OutGames::default()
    };
    let shown = f.st.plan_device_removal(&f.id, games).unwrap().plan;
    assert_eq!(shown.games.len(), 19);
    assert!(!shown.games.iter().any(|g| g.id == out[0]));
}

/// By the id of the library too, as the ticks of the table say it.
#[test]
fn a_game_is_said_by_its_id_in_the_library() {
    let f = copied();
    let row = f.rows().into_iter().find(|r| {
        r.library.is_some() && (r.device.as_ref()).is_some_and(|d| d.rel_path.contains("Game 001"))
    });
    let id = row.unwrap().library.unwrap().id;
    let shown = plan(&f, vec![id]).plan;
    assert_eq!(shown.games.len(), 1);
    assert!(shown.games[0].rel.contains("Game 001"));
}

#[test]
fn a_list_that_is_not_the_one_of_now_comes_back_new() {
    let f = copied();
    let shown = plan(&f, there(&f, "Game 00"));
    put(
        &f.card(),
        "roms/snes/Game 001.sfc",
        &noise(200_777),
        T + 100,
    );
    let answer = apply_device_removal(&f.st, &f.id, &shown.token, false, &f.events).unwrap();
    let CopyAnswer::Expired { plan } = answer else {
        panic!("{answer:?}");
    };
    assert_ne!(plan.plan.stamp, shown.plan.stamp);
    assert!(names(&f.card()).iter().any(|n| n.contains("Game 000")));
    // The old list does nothing any more.
    let again = apply_device_removal(&f.st, &f.id, &shown.token, false, &f.events);
    assert_eq!(again.unwrap_err(), IpcError::DeviceChoiceChanged);
}

#[test]
fn a_card_not_proven_is_asked_first() {
    let f = Fx::new(2, false);
    f.copy();
    let games = there(&f, "Stock 00");
    let shown = plan(&f, games.clone());
    assert_eq!(shown.question.as_ref().unwrap().task, Task::Remove);
    let before = names(&f.card());
    let no = apply_device_removal(&f.st, &f.id, &shown.token, false, &f.events);
    assert_eq!(no.unwrap_err(), IpcError::DeviceNeedsAnswer);
    assert_eq!(f.st.device_copy(), None);
    assert_eq!(names(&f.card()), before);
    assert_eq!(remove(&f, games).end.unwrap().done.len(), 1);
}

/// The app that opens again knows which kind of job waits, and its history
/// says it too.
#[test]
fn a_removal_that_stops_goes_on() {
    let mut f = copied();
    f.stop_at(3);
    let end = removed(&f, "Game 00");
    assert_eq!(end.paused, Some(Paused::Stopped));
    assert!(!end.done.is_empty() && end.left > 0);
    *f.rec.hook.lock().unwrap() = None;

    f.st = app(&f.base, &f.resolver);
    f.st.open_my_library(&mut |_| {}).unwrap();
    let waits = f.device().job.expect("a job that waits");
    assert_eq!(waits.task, Task::Remove);
    assert_eq!((waits.done, waits.of), (end.done.len(), 5));
    assert!(!waits.pictures && !waits.undoing);
    let refused = f.st.plan_device_removal(&f.id, of(there(&f, "Stock 00")));
    assert_eq!(refused.unwrap_err(), IpcError::DeviceJobWaiting);
    let history = f.st.job_history().unwrap();
    let job = history.iter().find(|j| j.job == end.job).unwrap();
    let said = job.device.as_ref().unwrap();
    assert_eq!(
        (said.task, said.games, said.of),
        (Task::Remove, end.done.len(), 5)
    );

    let on = f.go_with_yes(JobGoes::On, &end.job);
    assert_eq!((on.done.len(), on.left, on.paused), (5, 0, None));
    assert_eq!(f.device().job, None);
}

#[test]
fn a_removal_that_stops_is_undone() {
    let f = copied();
    let before = names(&f.card());
    f.stop_at(3);
    let end = removed(&f, "Game 00");
    *f.rec.hook.lock().unwrap() = None;
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((back.of, back.done.len()), (end.done.len(), end.done.len()));
    assert_eq!(f.device().job, None);
    assert_eq!(names(&f.card()), before);
}

/// Of a game that is a folder, what nobody knows may be a save.
#[test]
fn a_folder_with_strange_files_waits_for_an_answer() {
    let mut f = Fx::empty();
    for i in 0..3 {
        let name = format!("snes/Game {i:03}.sfc");
        put(&f.base.join("Library"), &name, &noise(2_000 + i), T);
    }
    for i in 0..20 {
        let name = format!("roms/gba/Stock {i:02}.gba");
        put(&f.card(), &name, &noise(700 + i), T);
    }
    let eboot = "roms/ps3/Strange.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    put(&f.card(), eboot, &noise(900), T);
    put(
        &f.card(),
        "roms/ps3/Strange.ps3/PS3_GAME/PARAM.SFO",
        &noise(90),
        T,
    );
    put(&f.card(), "roms/ps3/Strange.ps3/mine.dat", &noise(40), T);
    put(&f.card(), "system/batocera.conf", b"", T);
    f.begin("batocera", true);
    let games = there(&f, "Strange");
    assert_eq!(games.len(), 1, "{:?}", names(&f.card()));
    let shown = plan(&f, games.clone()).plan;
    assert!(shown.games.is_empty());
    let NotOut::UnknownFiles { count, .. } = shown.left[0].why else {
        panic!("{:?}", shown.left);
    };
    let known = OutGames {
        only_known: true,
        ..of(games)
    };
    let shown = f.st.plan_device_removal(&f.id, known).unwrap().plan;
    // Nothing of it is known, so it cannot go in part.
    assert_eq!((count, shown.games.len(), shown.left.len()), (3, 0, 1));
}

/// The answer gets to the list, and to the one that is made again on apply.
#[test]
fn only_what_is_known_of_a_folder_goes_if_it_is_said() {
    let mut f = Fx::empty();
    let library = f.base.join("Library");
    let eboot = "ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";
    put(&library, eboot, &noise(900), T);
    put(&library, "ps3/Game.ps3/PS3_DISC.SFB", b".SFB", T);
    put(
        &library,
        "ps3/Game.ps3/PS3_GAME/PARAM.SFO",
        &ps3_sfo("BLES00001", "DG"),
        T,
    );
    for i in 0..20 {
        let name = format!("roms/gba/Stock {i:02}.gba");
        put(&f.card(), &name, &noise(700 + i), T);
    }
    put(&f.card(), "system/batocera.conf", b"", T);
    f.begin("batocera", true);
    assert_eq!(f.copy().done.len(), 1);
    let game = f.card().join("roms/ps3/Game.ps3");
    put(&game, "mine.dat", &noise(40), T);

    let games = there(&f, "Game.ps3");
    let shown = plan(&f, games.clone()).plan;
    assert!(shown.games.is_empty());
    let why = &shown.left[0].why;
    assert!(
        matches!(why, NotOut::UnknownFiles { count: 1, .. }),
        "{why:?}"
    );

    let known = OutGames {
        only_known: true,
        ..of(games)
    };
    let list = f.st.plan_device_removal(&f.id, known).unwrap();
    assert!(list.plan.left.is_empty(), "{:?}", list.plan);
    assert_eq!(list.plan.games.len(), 1);
    let stays = &list.plan.games[0].stays;
    assert!(
        stays.iter().any(|s| s.rel.ends_with("mine.dat")),
        "{stays:?}"
    );
    let yes = list.question.is_some();
    let answer = apply_device_removal(&f.st, &f.id, &list.token, yes, &f.events);
    assert_eq!(answer.unwrap(), CopyAnswer::Started);
    assert_eq!(f.end().end.unwrap().done.len(), 1);
    assert!(game.join("mine.dat").is_file());
    assert!(!game.join("PS3_GAME").exists());
}

/// What a card did not keep of a copy is still told when a removal stops
/// because the card gives errors: the games that left it are not of those.
#[test]
fn a_removal_that_a_bad_card_stops_leaves_the_warning_of_the_copy() {
    let f = Fx::new(4, true);
    let card = f.card();
    f.during(move |v| {
        if v.state == CopyState::Finishing {
            let file = card.join("roms/snes/Game 000.sfc");
            let size = fs::metadata(&file).unwrap().len() as usize;
            fs::write(&file, vec![7; size]).unwrap();
        }
    });
    assert!(f.copy().not_kept);
    let warned = f.device().not_kept;
    assert_eq!(warned.len(), 4);

    // The events come from the thread of the job, as its hook has to.
    f.during(|v| {
        if v.state == CopyState::Running && v.game == 2 {
            set_copy_hook(Some(Box::new(|step, _| match step {
                Step::Opened => Act::Fail(std::io::ErrorKind::Other.into()),
                _ => Act::Go,
            })));
        }
    });
    let games = [there(&f, "Stock 00"), there(&f, "Stock 01")].concat();
    let end = remove(&f, games).end.unwrap();
    assert_eq!(end.paused, Some(Paused::CardFailed));
    assert_eq!(end.done.len(), 1);
    assert!(!end.not_kept && end.not_kept_games.is_empty());
    assert_eq!(f.device().not_kept, warned);

    f.during(|_| {});
    let end = f.go_with_yes(JobGoes::On, &end.job);
    assert_eq!((end.done.len(), end.paused), (2, None));
    assert_eq!(f.device().not_kept, warned);
}

/// As if the names had said that they are two versions of one game.
fn another_version(f: &Fx, part: &str) -> Vec<String> {
    // They are compared again with the library of now.
    there(f, part);
    let db = LibraryDb::open_existing(f.st.library_dir())
        .unwrap()
        .unwrap();
    let n = db.conn().execute(
        "UPDATE device_games SET relation = 'other-version' WHERE rel_path LIKE ?1",
        [format!("%{part}%")],
    );
    assert_eq!(n.unwrap(), 1);
    there(f, part)
}

#[test]
fn a_version_changes_and_comes_back() {
    let f = copied();
    let before = names(&f.card());
    // The library has another one by now.
    let own = f.base.join("Library/snes/Game 001.sfc");
    fs::write(&own, noise(210_000)).unwrap();
    f.st.open_my_library(&mut |_| {}).unwrap();
    let games = another_version(&f, "Game 001");
    let shown = f.st.plan_device_change(&f.id, &games).unwrap();
    assert_eq!(shown.plan.changes.len(), 1, "{:?}", shown.plan.left);
    assert!(matches!(
        shown.plan.changes[0].order,
        Order::Both | Order::OldFirst { .. }
    ));
    let answer = apply_device_change(&f.st, &f.id, &shown.token, false, &f.events);
    assert_eq!(answer.unwrap(), CopyAnswer::Started);
    let view = f.end();
    assert_eq!(
        (view.task, view.error, view.state),
        (Task::Change, None, CopyState::Ended)
    );
    let end = view.end.unwrap();
    assert_eq!((end.task, end.done.len(), end.of), (Task::Change, 1, 1));
    assert_eq!(end.kept, 1);
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((back.task, back.done.len()), (Task::Change, 1));
    assert_eq!(names(&f.card()), before);
}

#[test]
fn a_list_of_one_kind_is_not_applied_as_another() {
    let f = copied();
    let shown = plan(&f, there(&f, "Stock 00"));
    let answer = apply_device_change(&f.st, &f.id, &shown.token, false, &f.events);
    assert!(matches!(answer, Err(IpcError::BadRequest(_))));
    assert_eq!(there(&f, "Stock 00").len(), 1);
}

/// Without its journal, the manifest beside the files is enough.
#[test]
fn what_is_kept_comes_back_without_its_journal() {
    let f = copied();
    let end = removed(&f, "Stock 00");
    for file in fs::read_dir(f.base.join("data/jobs")).unwrap().flatten() {
        if file.file_name().to_string_lossy().starts_with(&end.job) {
            match file.path().is_dir() {
                true => fs::remove_dir_all(file.path()).unwrap(),
                false => fs::remove_file(file.path()).unwrap(),
            }
        }
    }
    let back = f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!((back.task, back.done.len()), (Task::Remove, 1));
    assert!(f.card().join("roms/gba/Stock 00.gba").exists());
    device_app::wait_until(|| there(&f, "Stock 00").len() == 1);
}

#[test]
fn the_rule_of_the_achievements_is_stored() {
    let f = Fx::new(1, true);
    assert!(!f.st.device_answers(&f.id).unwrap().prefer_ra);
    f.st.prefer_device_ra(&f.id, true).unwrap();
    assert!(f.st.device_answers(&f.id).unwrap().prefer_ra);
}
