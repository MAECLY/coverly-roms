//! Bringing games of a device to the library, and both directions, from the
//! app backend (devices spec §9 and V36).

mod device_app;
#[path = "../../crates/coverly-core/tests/devices_fx/mod.rs"]
mod devices_fx;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use coverly_core::devices::both::{Answer, Conflict};
use coverly_core::devices::bring::NotBrought;
use coverly_core::devices::bring_job::BringPaused;
use coverly_core::devices::bring_undo::StaysHere;
use coverly_core::devices::copy::Paused;
use coverly_core::devices::view::{RowsQuery, Status};
use coverly_core::write::{list_jobs, JobKind};
use coverly_roms_lib::device_bring::{
    apply_device_both, apply_device_import, BothAnswers, BothView, BringEnd, BringGames, BringView,
    NotStarted,
};
use coverly_roms_lib::device_copy::{
    CopyAnswer, CopyEnd, CopyKind, CopyState, DeviceCopyView, JobGoes, JobRequest, Task,
};
use coverly_roms_lib::device_out::OutGames;
use coverly_roms_lib::devices::check_device_game;
use coverly_roms_lib::error::IpcError;
use device_app::{app, names, wait_until, Fx};
use devices_fx::{noise, put, T};
use serde_json::json;

/// Every game that only the card has.
fn all() -> BringGames {
    BringGames {
        of: OutGames {
            filter: Some(RowsQuery {
                status: Some(Status::OnlyDevice),
                ..RowsQuery::default()
            }),
            ..OutGames::default()
        },
        ..BringGames::default()
    }
}

/// The games of the card whose path has `part`.
fn some(f: &Fx, part: &str) -> BringGames {
    let there = f.rows().into_iter().filter_map(|r| r.device);
    let of = there.filter(|d| d.rel_path.contains(part));
    BringGames {
        of: OutGames {
            games: of.map(|d| d.id).collect(),
            ..OutGames::default()
        },
        ..BringGames::default()
    }
}

fn apply(f: &Fx, token: &str) -> Result<CopyAnswer<BringView>, IpcError> {
    apply_device_import(&f.st, &f.id, token, false, &f.events)
}

fn ended(f: &Fx) -> (DeviceCopyView, BringEnd) {
    let view = f.end();
    assert_eq!(view.error, None);
    let end = *view.end.clone().unwrap().bring.unwrap();
    (view, end)
}

fn bring(f: &Fx, of: &BringGames) -> BringEnd {
    let plan = f.st.plan_device_import(&f.id, of).unwrap();
    assert_eq!(apply(f, &plan.token).unwrap(), CopyAnswer::Started);
    ended(f).1
}

fn on(f: &Fx, job: &str) -> BringEnd {
    *f.go_with_yes(JobGoes::On, job).bring.unwrap()
}

fn request(job: &str) -> JobRequest {
    JobRequest {
        job: job.into(),
        ..JobRequest::default()
    }
}

fn stock(f: &Fx) -> usize {
    let all = names(&f.base.join("Library"));
    all.iter().filter(|n| n.contains("Stock")).count()
}

fn rows_like(f: &Fx, status: Status) -> usize {
    f.rows().iter().filter(|r| r.status == status).count()
}

/// Bringing stops before its game `game`.
fn stopped_at(f: &Fx, game: usize) -> BringEnd {
    f.stop_at(game);
    let end = bring(f, &all());
    f.during(|_| {});
    assert_eq!(end.paused, Some(BringPaused::Stopped));
    assert!(!end.done.is_empty() && end.waiting > 0, "{end:?}");
    end
}

fn away(f: &Fx) {
    f.resolver.unmount(&f.card());
    fs::rename(f.card(), f.base.join("Away")).unwrap();
}

fn back_in(f: &Fx) {
    fs::rename(f.base.join("Away"), f.card()).unwrap();
    f.resolver.mount(&f.card(), "uuid:Card");
}

#[test]
fn what_only_the_device_has_comes_and_goes_back() {
    let f = Fx::new(2, true);
    let (card, library) = (names(&f.card()), names(&f.base.join("Library")));
    let plan = f.st.plan_device_import(&f.id, &all()).unwrap().plan;
    assert_eq!(
        (plan.games.len(), plan.left.len(), plan.large),
        (20, 0, false)
    );
    assert_eq!(plan.bytes, (0..20).map(|i| 700 + i).sum::<u64>());
    assert!(plan.games.iter().all(|g| g.to.contains("Stock")));
    assert_eq!((plan.places.len(), &*plan.places[0].label), (1, "Library"));
    assert_eq!(names(&f.base.join("Library")), library);

    let plan = f.st.plan_device_import(&f.id, &all()).unwrap();
    assert_eq!(apply(&f, &plan.token).unwrap(), CopyAnswer::Started);
    let (view, end) = ended(&f);
    assert_eq!(
        (view.kind, view.task, view.both),
        (CopyKind::Copy, Task::Bring, false)
    );
    assert_eq!((end.of, end.done.len(), end.had), (20, 20, 0));
    assert!(end.done.contains(&"Stock 00".to_string()), "{:?}", end.done);
    assert!(end.left.is_empty() && end.paused.is_none() && !end.unread);
    assert_eq!((stock(&f), names(&f.card())), (20, card.clone()));
    assert_eq!(rows_like(&f, Status::OnlyDevice), 0);
    assert_eq!(f.device().job, None);

    let job = end.jobs[0].clone();
    let line = f.st.job_history().unwrap().remove(0);
    let of = line.device.unwrap();
    assert_eq!((of.task, of.games, of.of), (Task::Bring, 20, 20));

    // Each undo is asked.
    let Ok(CopyAnswer::AskBack { question, .. }) = f.go(JobGoes::Back, &request(&job)) else {
        panic!("it is asked");
    };
    assert_eq!((&*question.nickname, question.games), ("Mi consola", 20));
    assert!(!question.away && question.later.is_empty());
    assert_eq!(stock(&f), 20);
    let undone = f.go_with_yes(JobGoes::Back, &job).bring.unwrap();
    let back = undone.back.unwrap();
    assert_eq!(
        (back.gone.len(), back.kept.len(), back.waits.len()),
        (20, 0, 0)
    );
    assert_eq!(names(&f.base.join("Library")), library);
    assert_eq!(names(&f.card()), card);
    assert!(f.st.job_history().unwrap()[0].undone);
    assert_eq!(rows_like(&f, Status::OnlyDevice), 20);
}

/// The ones that the library has are told, and are no failure.
#[test]
fn what_the_library_has_is_not_a_failure() {
    let f = Fx::new(3, true);
    assert_eq!(f.copy().done.len(), 3);
    // Until somebody reads them whole, they only may be there.
    let plan =
        f.st.plan_device_import(&f.id, &some(&f, "Game 00"))
            .unwrap();
    let may = |why: &NotBrought| matches!(why, NotBrought::MayBeThere { .. });
    assert!(plan.plan.left.iter().all(|g| may(&g.why)));
    for game in some(&f, "Game 00").of.games {
        let before = f.reads();
        check_device_game(&f.st, &f.id, &game, &f.events).unwrap();
        wait_until(|| f.reads() > before);
    }
    let mut of = some(&f, "Game 00");
    of.of.games.extend(some(&f, "Stock 0").of.games);
    let plan = f.st.plan_device_import(&f.id, &of).unwrap().plan;
    assert_eq!((plan.games.len(), plan.left.len()), (10, 3));
    let has = |why: &NotBrought| matches!(why, NotBrought::InLibrary { .. });
    assert!(plan.left.iter().all(|g| has(&g.why)), "{:?}", plan.left);
    let end = bring(&f, &of);
    assert_eq!((end.done.len(), end.had, end.left.len()), (10, 3, 0));

    // With nothing that can come there is nothing to begin.
    let plan =
        f.st.plan_device_import(&f.id, &some(&f, "Game 00"))
            .unwrap();
    assert!(plan.plan.games.is_empty());
    assert!(matches!(
        apply(&f, &plan.token),
        Err(IpcError::BadRequest(_))
    ));
}

/// A card with its tab down gives its games all the same.
#[test]
fn a_locked_card_is_only_read() {
    let f = Fx::new(2, true);
    (f.resolver.locked.lock().unwrap()).insert("uuid:Card".into());
    let locked = f.st.plan_device_sync(&f.id, false).unwrap_err();
    assert_eq!(locked, IpcError::DeviceReadOnly);
    assert_eq!(bring(&f, &all()).done.len(), 20);
}

#[test]
fn an_old_list_is_not_brought() {
    let f = Fx::new(1, true);
    let old = f.st.plan_device_import(&f.id, &all()).unwrap();
    let new = f.st.plan_device_import(&f.id, &all()).unwrap();
    assert_eq!(apply(&f, &old.token), Err(IpcError::DeviceChoiceChanged));
    // Asking with an old one closes the list.
    assert_eq!(apply(&f, &new.token), Err(IpcError::DeviceChoiceChanged));
    // Nor the one of another device, nor of something else.
    let list = f.st.plan_device_import(&f.id, &all()).unwrap();
    let other = apply_device_import(&f.st, "other", &list.token, false, &f.events);
    assert_eq!(other, Err(IpcError::DeviceChoiceChanged));
    let copy = f.plan();
    assert_eq!(apply(&f, &copy.token), Err(IpcError::DeviceChoiceChanged));
    assert_eq!(stock(&f), 0);

    // What changed since comes back as it is now.
    let list = f.st.plan_device_import(&f.id, &all()).unwrap();
    fs::remove_file(f.card().join("roms/gba/Stock 05.gba")).unwrap();
    let Ok(CopyAnswer::Expired { plan }) = apply(&f, &list.token) else {
        panic!("it expired");
    };
    assert_eq!((plan.plan.games.len(), plan.plan.left.len()), (19, 1));
    assert_eq!(stock(&f), 0);
    assert_eq!(apply(&f, &plan.token), Ok(CopyAnswer::Started));
    assert_eq!(ended(&f).1.done.len(), 19);
}

#[test]
fn quitting_in_the_middle_leaves_it_to_continue() {
    let mut f = Fx::new(2, true);
    let end = stopped_at(&f, 5);
    let job = end.jobs[0].clone();
    // Half of it is not a game of the library.
    assert_eq!(rows_like(&f, Status::OnlyDevice), 20 - end.done.len());

    f.st = app(&f.base, &f.resolver);
    f.st.open_my_library(&mut |_| {}).unwrap();
    let waits = f.device().job.expect("a job that waits");
    assert_eq!((waits.task, waits.of), (Task::Bring, 20));
    assert_eq!((waits.done, &waits.job), (end.done.len(), &job));
    let waiting = IpcError::DeviceJobWaiting;
    assert_eq!(f.st.plan_device_sync(&f.id, false).unwrap_err(), waiting);
    let refused = f.st.plan_device_import(&f.id, &all());
    assert_eq!(refused.unwrap_err(), waiting);
    let refused = f.st.plan_device_both(&f.id, BothAnswers::default());
    assert_eq!(refused.unwrap_err(), waiting);

    // It only reads, so nothing is asked.
    assert_eq!(f.go(JobGoes::On, &request(&job)), Ok(CopyAnswer::Started));
    let (_, end) = ended(&f);
    assert_eq!((end.done.len(), end.of, end.waiting), (20, 20, 0));
    assert!(end.done.contains(&"Stock 19".to_string()));
    assert_eq!((f.device().job, stock(&f)), (None, 20));
    assert!(f.go(JobGoes::On, &request(&job)).is_err());
}

/// Also when it stopped, it can be undone from both histories.
#[test]
fn one_that_stopped_is_undone_from_both_histories() {
    for from_history in [true, false] {
        let f = Fx::new(2, true);
        let before = names(&f.base.join("Library"));
        let job = stopped_at(&f, 5).jobs[0].clone();
        let gone = match from_history {
            true => {
                let undone = f.st.organize_undo(&job, false).unwrap();
                assert!(undone.report.is_empty() && undone.later_jobs.is_empty());
                undone.brought[0].gone.len()
            }
            false => {
                let end = f.go_with_yes(JobGoes::Back, &job).bring.unwrap();
                end.back.unwrap().gone.len()
            }
        };
        assert!(gone > 0);
        assert_eq!(names(&f.base.join("Library")), before);
        assert_eq!(f.device().job, None);
        assert!(f.st.organize_undo(&job, false).is_err());
    }
}

#[test]
fn a_card_that_leaves_pauses_it() {
    let f = Fx::new(2, true);
    let (resolver, card) = (Arc::clone(&f.resolver), f.card());
    f.during(move |v| {
        if v.state == CopyState::Running && v.game == 5 && card.exists() {
            resolver.unmount(&card);
            fs::rename(&card, card.with_file_name("Away")).unwrap();
        }
    });
    let end = bring(&f, &all());
    f.during(|_| {});
    assert_eq!(end.paused, Some(BringPaused::Card));
    let job = end.jobs[0].clone();
    let gone = Err(IpcError::DeviceNotConnected);
    assert_eq!(f.go(JobGoes::On, &request(&job)), gone);

    // A twin in its place is not it: neither way.
    fs::create_dir_all(f.card()).unwrap();
    for i in 0..20 {
        put(
            &f.card(),
            &format!("roms/gba/Stock {i:02}.gba"),
            &noise(700 + i),
            T,
        );
    }
    f.resolver.mount(&f.card(), "uuid:Twin");
    let library = names(&f.base.join("Library"));
    assert_eq!(f.go(JobGoes::On, &request(&job)), gone);
    let Ok(CopyAnswer::AskBack { question, .. }) = f.go(JobGoes::Back, &request(&job)) else {
        panic!("it is asked");
    };
    assert!(question.away);
    assert_eq!(names(&f.base.join("Library")), library);

    f.resolver.unmount(&f.card());
    fs::remove_dir_all(f.card()).unwrap();
    back_in(&f);
    assert_eq!(on(&f, &job).done.len(), 20);
}

/// What is nowhere else waits for the card, and the history says so too.
#[test]
fn an_undo_without_the_card_waits_for_it() {
    let f = Fx::new(1, true);
    let job = bring(&f, &all()).jobs[0].clone();
    away(&f);
    let end = f.go_with_yes(JobGoes::Back, &job).bring.unwrap();
    let back = end.back.unwrap();
    assert!(back.gone.is_empty() && back.away, "{back:?}");
    assert_eq!((back.waits.len(), stock(&f)), (20, 20));
    let back = f.st.organize_undo(&job, false).unwrap().brought.remove(0);
    assert_eq!((back.waits.len(), back.away), (20, true));
    back_in(&f);
    let end = f.go_with_yes(JobGoes::Back, &job).bring.unwrap();
    assert_eq!((end.back.unwrap().gone.len(), stock(&f)), (20, 0));
}

#[test]
fn the_only_copy_stays() {
    let f = Fx::new(1, true);
    let job = bring(&f, &all()).jobs[0].clone();
    fs::remove_file(f.card().join("roms/gba/Stock 03.gba")).unwrap();
    let end = f.go_with_yes(JobGoes::Back, &job).bring.unwrap();
    let back = end.back.unwrap();
    assert_eq!((back.gone.len(), back.kept.len(), stock(&f)), (19, 1, 1));
    assert_eq!(back.kept[0].title, "Stock 03");
    assert_eq!(back.kept[0].why, StaysHere::OnlyCopy);
}

/// Newer jobs over the same folders are told, and go first if the user says so.
#[test]
fn newer_jobs_go_with_it() {
    for from_history in [true, false] {
        let f = Fx::new(1, true);
        let first = bring(&f, &some(&f, "Stock 0")).jobs[0].clone();
        let second = bring(&f, &some(&f, "Stock 1")).jobs[0].clone();
        assert_eq!(stock(&f), 20);
        if from_history {
            let told = f.st.organize_undo(&first, false).unwrap_err();
            assert_eq!(told, IpcError::LaterJobs(second.clone()));
            assert_eq!(stock(&f), 20);
            let undone = f.st.organize_undo(&first, true).unwrap();
            assert_eq!((undone.brought.len(), undone.later_jobs.len()), (2, 1));
        } else {
            let Ok(CopyAnswer::AskBack { question, .. }) = f.go(JobGoes::Back, &request(&first))
            else {
                panic!("it is asked");
            };
            assert_eq!(question.later, std::slice::from_ref(&second));
            let end = f.go_with_yes(JobGoes::Back, &first).bring.unwrap();
            assert_eq!((end.later, end.back.unwrap().gone.len()), (1, 20));
        }
        assert_eq!(stock(&f), 0);
        assert!(f.st.job_history().unwrap().iter().all(|j| j.undone));
    }
}

/// An older one does not go while a newer one waits for its card.
#[test]
fn an_older_job_waits_for_the_newer_one() {
    let f = Fx::new(1, true);
    let first = bring(&f, &some(&f, "Stock 0")).jobs[0].clone();
    bring(&f, &some(&f, "Stock 1"));
    away(&f);
    let undone = f.st.organize_undo(&first, true).unwrap();
    assert!(undone.later_jobs.is_empty());
    let told = undone.brought;
    let waits: Vec<_> = told.iter().map(|b| (b.waits.len(), b.away)).collect();
    assert_eq!(waits, [(10, true); 2]);
    let end = f.go_with_yes(JobGoes::Back, &first).bring.unwrap();
    let back = end.back.unwrap();
    assert_eq!((end.of, end.later, back.waits.len()), (20, 0, 20));
    assert!(back.away && back.gone.is_empty());
    assert_eq!(stock(&f), 20);
}

/// Nothing else of the library runs meanwhile, and the other way round.
#[test]
fn one_job_at_a_time() {
    let f = Fx::new(2, true);
    let (st, id, asked) = (Arc::clone(&f.st), f.id.clone(), AtomicBool::new(false));
    let refused = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&refused);
    f.during(move |v| {
        if v.game == 2 && !asked.swap(true, Ordering::SeqCst) {
            let mut seen = seen.lock().unwrap();
            seen.push(st.plan_device_import(&id, &all()).unwrap_err());
            seen.push(st.plan_device_sync(&id, false).unwrap_err());
            seen.push(
                st.organize_undo("20270101-000000-000000000", false)
                    .unwrap_err(),
            );
            seen.push(st.forget_device(&id, true).unwrap_err());
        }
    });
    let job = bring(&f, &all()).jobs[0].clone();
    f.during(|_| {});
    assert_eq!(*refused.lock().unwrap(), vec![IpcError::JobRunning; 4]);

    let busy = f.st.jobs().begin_manual_owned().unwrap();
    assert_eq!(f.st.organize_undo(&job, false), Err(IpcError::JobRunning));
    let list =
        f.st.plan_device_both(&f.id, BothAnswers::default())
            .unwrap();
    let both = apply_device_both(&f.st, &f.id, &list.token, true, false, &f.events);
    assert_eq!(both, Err(IpcError::JobRunning));
    drop(busy);
    assert_eq!(stock(&f), 20);
}

/// The user may have said another folder for what the jobs leave: the ones of
/// a device are there too, and the history has them. The CLI uses the same one:
/// `the_jobs_are_in_the_folder_of_the_settings`, in its tests.
#[test]
fn the_jobs_are_in_the_folder_of_the_user() {
    let f = Fx::new(2, true);
    let other = f.base.join("Backups");
    let patch = json!({ "safety": { "backup_dir": other.to_string_lossy() } });
    f.st.update_settings(&patch).unwrap();
    assert_eq!(f.copy().done.len(), 2);
    let end = stopped_at(&f, 5);
    assert_eq!(f.st.settings().data_dir(&f.base.join("data")), other);
    let jobs = list_jobs(&other).unwrap();
    let kinds: Vec<JobKind> = jobs.iter().map(|j| j.kind).collect();
    assert_eq!(kinds, [JobKind::Bring, JobKind::Device]);
    let said = f.st.job_history().unwrap();
    assert!(said.len() == 2 && said.iter().all(|j| j.device.is_some()));
    assert_eq!(f.device().job.unwrap().done, end.done.len());
    assert_eq!(on(&f, &end.jobs[0]).done.len(), 20);
}

fn both(f: &Fx, said: BothAnswers) -> BothView {
    f.st.plan_device_both(&f.id, said).unwrap()
}

fn go_both(f: &Fx, list: &BothView) -> CopyEnd {
    let yes = list.question.is_some();
    let answer = apply_device_both(&f.st, &f.id, &list.token, yes, false, &f.events);
    assert_eq!(answer.unwrap(), CopyAnswer::Started);
    let view = f.end();
    assert!(view.error.is_none() && view.both, "{view:?}");
    view.end.unwrap()
}

fn bring_all() -> BothAnswers {
    BothAnswers {
        of_kind: BTreeMap::from([(Conflict::OnlyDevice, Answer::Bring)]),
        ..BothAnswers::default()
    }
}

#[test]
fn both_directions_are_one_list_and_two_jobs() {
    let f = Fx::new(3, true);
    // Without answers nothing comes.
    let list = both(&f, BothAnswers::default());
    assert_eq!((list.copy.games.len(), list.bring.games.len()), (3, 0));
    assert_eq!(list.conflicts.len(), 20);
    assert!(list.conflicts.iter().all(|c| c.answer == Answer::Leave));
    // One on its own counts more than the one of its kind.
    let mut said = bring_all();
    said.of_game = HashMap::from([(list.conflicts[0].id.clone(), Answer::Leave)]);
    let list = both(&f, said);
    assert_eq!((list.copy.games.len(), list.bring.games.len()), (3, 19));

    let end = go_both(&f, &list);
    assert_eq!((end.task, end.done.len()), (Task::Copy, 3));
    let came = end.bring.unwrap();
    assert_eq!((came.done.len(), came.of, came.not_started), (19, 19, None));
    assert_eq!(stock(&f), 19);
    let copies = f.rec.copies.lock().unwrap().clone();
    let tasks: Vec<Task> = copies.iter().map(|v| v.task).collect();
    assert!(tasks.contains(&Task::Copy) && tasks.ends_with(&[Task::Bring]));
    let lines = f.st.job_history().unwrap();
    let tasks: Vec<Task> = lines
        .iter()
        .map(|l| l.device.as_ref().unwrap().task)
        .collect();
    assert_eq!(tasks, [Task::Bring, Task::Copy]);
    // Each one is undone on its own.
    f.go_with_yes(JobGoes::Back, &end.job);
    assert_eq!(stock(&f), 19);
    f.go_with_yes(JobGoes::Back, &came.jobs[0]);
    assert_eq!(stock(&f), 0);
}

#[test]
fn a_copy_that_stops_brings_nothing() {
    let f = Fx::new(5, true);
    let list = both(&f, bring_all());
    f.stop_at(3);
    let end = go_both(&f, &list);
    f.during(|_| {});
    assert_eq!(end.paused, Some(Paused::Stopped));
    let came = end.bring.unwrap();
    assert_eq!((came.of, came.done.len()), (20, 0));
    assert_eq!(came.not_started, Some(NotStarted::Stopped));
    assert_eq!((stock(&f), f.device().job.unwrap().task), (0, Task::Copy));
}

/// The answers that are still offered stay, and the others are told.
#[test]
fn an_answer_that_is_not_offered_any_more_is_told() {
    let f = Fx::new(1, true);
    let list = both(&f, bring_all());
    let wrong = list.conflicts[4].id.clone();
    let mut said = bring_all();
    said.of_game = HashMap::from([
        (wrong.clone(), Answer::CopyAgain),
        (list.conflicts[5].id.clone(), Answer::Leave),
        ("gone".into(), Answer::Bring),
    ]);
    let list = both(&f, said);
    let mut dropped = vec![wrong, "gone".to_string()];
    dropped.sort();
    // It is left: the answer of its kind was not said of it.
    assert_eq!((list.dropped, list.bring.games.len()), (dropped, 18));

    fs::remove_file(f.card().join("roms/gba/Stock 09.gba")).unwrap();
    let old = apply_device_both(&f.st, &f.id, &list.token, true, false, &f.events);
    let Ok(CopyAnswer::Expired { plan }) = old else {
        panic!("it expired");
    };
    assert_eq!(plan.bring.games.len(), 17);
    assert_eq!(stock(&f), 0);
}

/// Ten games of the card go to one location and ten to another.
fn in_two_places() -> Fx {
    let mut f = Fx::empty();
    let second = f.base.join("Second");
    put(&f.base.join("Library"), "gba/Mine.gba", &noise(9_000), T);
    put(&second, "snes/Mine.sfc", &noise(9_100), T);
    f.resolver.mount(&second, "uuid:Second");
    f.resolver
        .set_space("uuid:Second", 64_000_000_000, 32_000_000_000);
    for i in 0..10 {
        let (gba, snes) = (noise(700 + i), noise(1_700 + i));
        put(&f.card(), &format!("roms/gba/Stock {i:02}.gba"), &gba, T);
        put(&f.card(), &format!("roms/snes/Stock S{i:02}.sfc"), &snes, T);
    }
    put(&f.card(), "system/batocera.conf", b"", T);
    let dirs = ["Library", "Second"].map(|d| f.base.join(d).display().to_string());
    (f.st)
        .create_library("Mi biblioteca", "coverly-library", &dirs)
        .unwrap();
    f.st.open_my_library(&mut |_| {}).unwrap();
    let db = coverly_core::library::LibraryDb::open(f.st.library_dir()).unwrap();
    let roots = db.roots(&*f.resolver).unwrap();
    let id = (roots.iter().find(|r| r.last_path.ends_with("Second")))
        .unwrap()
        .id
        .clone();
    drop(db);
    f.st.set_location_rule("snes", &id).unwrap();
    f.profile = "batocera".into();
    f.id = f.add(true);
    f
}

fn stock_in(f: &Fx, location: &str) -> usize {
    let all = names(&f.base.join(location));
    all.iter().filter(|n| n.contains("Stock")).count()
}

/// «Deshacer» of `job`, in the history or in the screen of the device: how
/// many left, stay and wait, and of how many.
fn undo_in(f: &Fx, job: &str, in_history: bool) -> (usize, usize, usize, usize, bool) {
    if in_history {
        let mut all = f.st.organize_undo(job, false).unwrap().brought;
        assert_eq!(all.len(), 1, "one import is told once");
        let b = all.remove(0);
        let of = b.gone.len() + b.kept.len() + b.waits.len();
        return (of, b.gone.len(), b.kept.len(), b.waits.len(), b.away);
    }
    let end = f.go_with_yes(JobGoes::Back, job).bring.unwrap();
    let b = end.back.unwrap();
    (end.of, b.gone.len(), b.kept.len(), b.waits.len(), b.away)
}

#[test]
fn an_import_to_two_locations_is_undone_as_one() {
    for lost in ["roms/gba/Stock 03.gba", "roms/snes/Stock S03.sfc"] {
        for in_history in [false, true] {
            let f = in_two_places();
            let end = bring(&f, &all());
            assert_eq!((end.jobs.len(), end.done.len()), (2, 20));
            fs::remove_file(f.card().join(lost)).unwrap();
            let told = undo_in(&f, &end.jobs[1], in_history);
            assert_eq!(told, (20, 19, 1, 0, false), "{lost} {in_history}");
            assert_eq!(stock_in(&f, "Library") + stock_in(&f, "Second"), 1);
        }
    }
}

#[test]
fn without_a_disk_or_the_card_the_undo_says_what_waits() {
    for in_history in [false, true] {
        for disk in ["Library", "Second"] {
            let f = in_two_places();
            let end = bring(&f, &all());
            f.resolver.unmount(&f.base.join(disk));
            fs::rename(f.base.join(disk), f.base.join("Gone")).unwrap();
            let told = undo_in(&f, &end.jobs[1], in_history);
            assert_eq!(told, (20, 10, 0, 10, false), "{disk} {in_history}");
        }
        let f = in_two_places();
        let end = bring(&f, &all());
        // One has another copy in the library, and goes.
        let (from, to) = ("Library/gba/Stock 00.gba", "Second/gba/Stock 00.gba");
        fs::create_dir_all(f.base.join("Second/gba")).unwrap();
        fs::copy(f.base.join(from), f.base.join(to)).unwrap();
        f.st.open_my_library(&mut |_| {}).unwrap();
        away(&f);
        let told = undo_in(&f, &end.jobs[0], in_history);
        assert_eq!(told, (20, 1, 0, 19, true), "{in_history}");
        assert!(!f.base.join(from).exists());
    }
}

/// The games that stay of a newer import are told too, and it does not count
/// as undone.
#[test]
fn what_stays_of_a_newer_import_is_told() {
    let f = Fx::new(1, true);
    let first = bring(&f, &some(&f, "Stock 0")).jobs[0].clone();
    bring(&f, &some(&f, "Stock 1"));
    fs::remove_file(f.card().join("roms/gba/Stock 13.gba")).unwrap();
    let end = f.go_with_yes(JobGoes::Back, &first).bring.unwrap();
    let back = end.back.unwrap();
    assert_eq!((end.of, end.later, back.gone.len()), (20, 0, 19));
    assert_eq!(back.kept[0].title, "Stock 13");
}

#[test]
fn the_location_that_did_not_begin_is_told() {
    let f = in_two_places();
    f.stop_at(4);
    let end = bring(&f, &all());
    f.during(|_| {});
    let not_begun = |end: &BringEnd| serde_json::to_value(end).unwrap()["not_begun"].clone();
    assert_eq!(
        (end.of, end.done.len(), not_begun(&end)),
        (20, 3, json!(10))
    );
    // What is saved says it, and not what this app remembers.
    let waits = f.device().job.unwrap();
    assert_eq!((waits.done, waits.of, waits.not_begun), (3, 20, 10));
    let line = f.st.job_history().unwrap().remove(0).device.unwrap();
    assert_eq!((line.games, line.of), (3, 20));
    let end = on(&f, &end.jobs[0]);
    assert_eq!(
        (end.of, end.done.len(), not_begun(&end)),
        (20, 10, json!(10))
    );
    assert_eq!(rows_like(&f, Status::OnlyDevice), 10);
    // One that got to its end has nothing to tell.
    let end = bring(&f, &all());
    assert_eq!(
        (end.of, end.done.len(), not_begun(&end)),
        (10, 10, json!(0))
    );
}

/// A refusal because of another job leaves the list as it was.
#[test]
fn a_list_is_still_good_after_another_job() {
    let f = Fx::new(3, true);
    let list = f.st.plan_device_import(&f.id, &all()).unwrap();
    let other = f.st.jobs().begin_manual_owned().unwrap();
    assert_eq!(apply(&f, &list.token).unwrap_err(), IpcError::JobRunning);
    drop(other);
    assert_eq!(apply(&f, &list.token).unwrap(), CopyAnswer::Started);
    ended(&f);

    let f = Fx::new(3, true);
    let list = both(&f, bring_all());
    let yes = list.question.is_some();
    let go = || apply_device_both(&f.st, &f.id, &list.token, yes, false, &f.events);
    let other = f.st.jobs().begin_manual_owned().unwrap();
    assert_eq!(go().unwrap_err(), IpcError::JobRunning);
    drop(other);
    assert_eq!(go().unwrap(), CopyAnswer::Started);
    assert_eq!(f.end().error, None);
}

/// An undo that the user stops says how far it got, and can be ended.
#[test]
fn an_undo_that_is_stopped_says_how_far_it_got() {
    let f = Fx::new(1, true);
    let job = bring(&f, &all()).jobs[0].clone();
    let (st, library) = (Arc::clone(&f.st), f.base.join("Library"));
    let mut request = request(&job);
    let Ok(CopyAnswer::AskBack { token, .. }) = f.go(JobGoes::Back, &request) else {
        panic!("it is asked");
    };
    request.token = Some(token);
    // The folder alone: its files go while it is looked at.
    let stock_there = |dir: &std::path::Path| {
        let all = fs::read_dir(dir.join("gba"))
            .into_iter()
            .flatten()
            .flatten();
        all.filter(|e| e.file_name().to_string_lossy().contains("Stock"))
            .count()
    };
    let stops = std::thread::spawn(move || {
        while stock_there(&library) == 20 {}
        st.stop_device_sync();
    });
    f.go(JobGoes::Back, &request).unwrap();
    stops.join().unwrap();
    let (_, end) = ended(&f);
    let (gone, left) = (end.back.unwrap().gone.len(), stock(&f));
    // It may have got to its end before.
    if left > 0 {
        assert_eq!(end.paused, Some(BringPaused::Stopped));
        assert_eq!((end.of, gone), (20, 20 - left));
        f.go_with_yes(JobGoes::Back, &job);
    }
    assert_eq!(stock(&f), 0);
}

/// An answer that is not offered any more is not changed for the one of its
/// kind.
#[test]
fn an_own_answer_does_not_become_the_one_of_its_kind() {
    let f = Fx::new(1, true);
    let list = both(&f, bring_all());
    let own = list.conflicts[4].id.clone();
    let mut said = bring_all();
    said.of_game = HashMap::from([(own.clone(), Answer::CopyAgain)]);
    let list = both(&f, said);
    assert!(list.bring.games.iter().all(|g| g.id != own));
    assert_eq!(list.bring.games.len(), 19);
}

/// What was on screen when the kinds were answered.
fn seen_in(list: &BothView) -> Option<BTreeMap<Conflict, HashSet<String>>> {
    let mut seen: BTreeMap<Conflict, HashSet<String>> = BTreeMap::new();
    for c in &list.conflicts {
        seen.entry(c.conflict).or_default().insert(c.id.clone());
    }
    Some(seen)
}

/// A game that is of another kind now has no answer: nobody said that of it.
#[test]
fn the_answer_of_a_kind_is_not_for_a_game_seen_under_another() {
    let f = Fx::new(1, true);
    let list = both(&f, BothAnswers::default());
    let said = BothAnswers {
        of_kind: BTreeMap::from([
            (Conflict::OnlyDevice, Answer::Bring),
            (Conflict::OtherVersion, Answer::Bring),
            (Conflict::NameTaken, Answer::BringOtherName),
        ]),
        seen: seen_in(&list),
        ..BothAnswers::default()
    };
    assert_eq!(both(&f, said.clone()).bring.games.len(), 20);
    let library = f.base.join("Library");
    put(&library, "gba/Stock 03.gba", &noise(4_000), T);
    f.st.open_my_library(&mut |_| {}).unwrap();
    let list = both(&f, said);
    let now = list.conflicts.iter().find(|c| c.title == "Stock 03");
    let now = now.unwrap();
    assert_ne!(now.conflict, Conflict::OnlyDevice);
    assert!(now.offers.len() > 1, "{now:?}");
    assert_eq!((now.answer, list.bring.games.len()), (Answer::Leave, 19));
}

/// The games that were not on screen do not keep the answer of a kind that
/// none of the others offers any more.
#[test]
fn a_kind_that_nobody_seen_offers_is_let_go() {
    let f = Fx::new(1, true);
    let list = both(&f, BothAnswers::default());
    let one = list.conflicts[3].clone();
    let only = BothView {
        conflicts: vec![one.clone()],
        ..list
    };
    let said = BothAnswers {
        seen: seen_in(&only),
        ..bring_all()
    };
    assert_eq!(both(&f, said.clone()).bring.games.len(), 1);
    let file = f.card().join(format!("roms/gba/{}.gba", one.title));
    fs::remove_file(&file).unwrap();
    let list = both(&f, said);
    assert!(list.bring.games.is_empty());
}

/// The newer jobs of the other location of a newer import are asked about.
#[test]
fn the_newer_jobs_of_every_location_are_asked_about() {
    let f = in_two_places();
    let first = bring(&f, &some(&f, "Stock 00")).jobs[0].clone();
    let end = bring(
        &f,
        &BringGames {
            of: OutGames {
                games: [some(&f, "Stock 01"), some(&f, "Stock S01")]
                    .into_iter()
                    .flat_map(|b| b.of.games)
                    .collect(),
                ..OutGames::default()
            },
            ..BringGames::default()
        },
    );
    assert_eq!(end.jobs.len(), 2);
    let last = bring(&f, &some(&f, "Stock S02")).jobs[0].clone();
    let Ok(CopyAnswer::AskBack { question, .. }) = f.go(JobGoes::Back, &request(&first)) else {
        panic!("it is asked");
    };
    let mut all = [end.jobs, vec![last]].concat();
    all.sort_by(|a, b| b.cmp(a));
    assert_eq!(question.later, all);
    let end = f.go_with_yes(JobGoes::Back, &first).bring.unwrap();
    assert_eq!((end.later, end.back.unwrap().gone.len()), (3, 4));
}

/// The second part breaks halfway: what came until then is told.
#[cfg(unix)]
#[test]
fn what_came_before_an_error_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let f = in_two_places();
    f.choose();
    let list = both(&f, bring_all());
    assert!(!list.copy.games.is_empty());
    let jobs = f.base.join("data/jobs");
    let lock = |dir: &std::path::Path, mode| {
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    // The first location goes on, and the second one cannot begin.
    let at = jobs.clone();
    f.during(move |v| {
        if v.task == Task::Bring && v.game == 5 {
            lock(&at, 0o555);
        }
    });
    let end = go_both(&f, &list);
    f.during(|_| {});
    lock(&jobs, 0o755);
    let came = end.bring.unwrap();
    assert!(came.error.is_some(), "{came:?}");
    assert_eq!((came.of, came.done.len(), came.jobs.len()), (20, 10, 1));
}
