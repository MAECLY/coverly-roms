//! Bringing games from a card to the library (devices spec V36): what it
//! writes, what it refuses, and what it leaves when it stops.

#[path = "devices_fx/bringing.rs"]
mod bringing;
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

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use bringing::{
    all_of_it, bodies, bring, bring_plan, disc, job_of, journal_full_after, last_job, listed, look,
    own_files, plan, plan_as, ps3_game, pulled, rescan_by_hand, rescan_hidden, second_location,
    there, try_bring, with, Asked,
};
use copying::{at_each, borrowed, once_at, Copying};
use coverly_core::devices::bring::NotBrought;
use coverly_core::devices::bring_job::BringPaused;
use coverly_core::devices::choice::GameAnswer;
use coverly_core::devices::copy::{Act, Step};
use coverly_core::devices::journal::{paused_job, paused_of};
use coverly_core::devices::put_back::undo_removal;
use coverly_core::devices::undo::undo_copy;
use coverly_core::devices::DeviceError;
use coverly_core::library::import::ImportStatus;
use coverly_core::library::LibraryDbError;
use coverly_core::organize::apply::set_free_space_override;
use coverly_core::organize::{resume_organize, ApplyEnv, ApplyError};
use coverly_core::write::{
    list_jobs, prune_jobs_at, set_copy_fault, undo_group, undo_job, undo_jobs_in_order, undo_last,
    CopyStage, JobKind, WriteError,
};
use devices_fx::{copy_tree, noise, put, set_date, tree, T};
use pair::pick_games;

fn lines(c: &Copying, job: &str) -> Vec<serde_json::Value> {
    let path = c.data().join("jobs").join(format!("{job}.jsonl"));
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Nothing of it is anywhere: no file, no job and no import.
fn nothing_was_done(c: &Copying, library: &[PathBuf]) {
    for root in library {
        assert!(own_files(root).is_empty(), "{:?}", own_files(root));
    }
    assert!(list_jobs(&c.data()).unwrap().is_empty());
    assert_eq!(c.count("SELECT count(*) FROM imports"), 0);
}

#[test]
fn every_kind_of_game_comes_and_goes_to_another_card() {
    let mut c = all_of_it();
    let want = bodies(&c.card());
    let report = bring(&mut c);
    assert_eq!(report.games.len(), 3);
    assert!(report.left.is_empty() && !report.unread, "{report:?}");
    assert!(bodies(&c.p.root()) == want);
    assert_eq!(listed(&c).len(), 3, "{:?}", listed(&c));

    let b = c.p.compared("b");
    coverly_core::devices::choice::take_all(&mut c.p.f.db, &b.id, true).unwrap();
    let first = std::mem::replace(&mut c.d, b);
    let plan = plan_of(&c, "b");
    assert_eq!(plan.games.len(), 3, "{plan:#?}");
    let asked = coverly_core::devices::leave::ask_to_write(&c.p.f.db, &c.storage(), &c.write_env())
        .unwrap();
    let env = coverly_core::devices::card_file::WriteEnv {
        resolver: &c.p.f.fake,
        answers: &c.p.answers,
        forbidden: &c.forbidden,
    };
    let leave = asked.accept(&mut c.p.f.db, &env, true).unwrap();
    c.with(|db, env| coverly_core::devices::copy::copy_games(db, leave, &plan, env))
        .unwrap();
    c.d = first;
    assert!(bodies(&c.p.path("b")) == want);
}

/// What the library would copy to the card in the folder `name`.
fn plan_of(c: &Copying, name: &str) -> coverly_core::devices::plan::DevicePlan {
    use coverly_core::devices::plan::{plan_sync, PlanQuery};
    let q = PlanQuery {
        systems: &c.p.systems,
        resolver: &c.p.f.fake,
        roots: &c.roots(),
        base: &pair::all(),
        art: None,
        cancel: &c.p.cancel,
    };
    let device = c.p.f.db.device(&c.d.id).unwrap();
    plan_sync(&c.p.f.db, &device, &c.p.path(name), &q).unwrap()
}

#[test]
fn the_import_is_told_with_its_counts() {
    let mut c = all_of_it();
    let report = bring(&mut c);
    let job = job_of(&report);
    let row = c.p.f.db.import_by_job(&job).unwrap().unwrap();
    assert_eq!(row.status, ImportStatus::Done);
    assert_eq!(row.counts.as_ref().unwrap().copied, 3);
    assert_eq!(row.source_path, c.card());
    assert_eq!(row.root_id.as_deref(), Some(&*c.p.f.root));
    assert_eq!(report.legs[0].import_id, Some(row.id));
    assert_eq!(report.group, None);
}

#[test]
fn the_journal_says_which_card_and_no_path_of_it() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let lines = lines(&c, &job);
    assert_eq!(lines[0]["kind"], "bring");
    assert_eq!(lines[0]["device"]["storage"], c.storage().as_str());
    let from: Vec<&str> = (lines.iter())
        .filter_map(|l| l["op"]["from"].as_str().or(l["from"].as_str()))
        .collect();
    assert_eq!(from.len(), 14, "{lines:#?}");
    assert!(from.iter().all(|f| f.starts_with("roms")), "{from:?}");
}

#[test]
fn a_locked_card_can_be_brought_from() {
    let mut c = all_of_it();
    c.p.f
        .fake
        .locked
        .lock()
        .unwrap()
        .insert("uuid:console".into());
    assert_eq!(bring(&mut c).games.len(), 3);
}

#[test]
fn a_card_with_a_job_that_did_not_end_waits() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/nes/Only.nes", noise(700))],
    );
    assert!(c.cut(Step::Part, 0));
    let job = c.job_id();
    let before = tree(&c.p.root());
    let refused = try_bring(&mut c);
    assert!(
        matches!(&refused, Err(DeviceError::Busy { job: j }) if *j == job),
        "{refused:?}"
    );
    assert!(tree(&c.p.root()) == before);
}

#[test]
fn only_one_import_at_a_time() {
    let mut c = all_of_it();
    let root = c.p.f.root.clone();
    let mode = coverly_core::library::import::ImportMode::Copy;
    let (_, _lease) = (c.p.f.db)
        .claim_import(&root, Path::new("/x"), None, mode, 1)
        .unwrap();
    let refused = try_bring(&mut c);
    assert!(
        matches!(refused, Err(DeviceError::Db(LibraryDbError::ImportRunning))),
        "{refused:?}"
    );
    assert!(own_files(&c.p.root()).is_empty());
    assert!(list_jobs(&c.data()).unwrap().is_empty());
}

#[test]
fn another_card_in_its_place_gives_nothing() {
    let mut c = all_of_it();
    let (ids, asked) = (ids(&c), Asked::default());
    let plan = plan_as(&c, &ids, &asked);
    // Another one, with other games, and one with the same id and none.
    for id in ["uuid:other", "uuid:console"] {
        let (card, away) = (c.card(), c.p.path("away"));
        std::fs::rename(&card, &away).unwrap();
        put(&card, "roms/nes/Theirs.nes", &noise(70), T);
        c.p.f.fake.mount(&card, id);
        let refused = bring_plan(&mut c, &plan, &ids, &asked);
        assert!(refused.is_err(), "{id} {refused:?}");
        nothing_was_done(&c, &[c.p.root()]);
        std::fs::remove_dir_all(&card).unwrap();
        std::fs::rename(&away, &card).unwrap();
        c.p.f.fake.mount(&card, "uuid:console");
    }
}

fn ids(c: &Copying) -> Vec<String> {
    there(c).into_values().collect()
}

#[test]
fn two_cards_with_the_same_id_are_asked() {
    let mut c = all_of_it();
    let (ids, asked) = (ids(&c), Asked::default());
    let plan = plan_as(&c, &ids, &asked);
    let twin = c.p.path("twin");
    copy_tree(&c.card(), &twin);
    c.p.f.fake.mount(&twin, "uuid:console");
    c.p.answers = Default::default();
    let refused = bring_plan(&mut c, &plan, &ids, &asked);
    assert!(
        matches!(refused, Err(DeviceError::NeedsAnswer(_))),
        "{refused:?}"
    );
    nothing_was_done(&c, &[c.p.root()]);
}

/// Through a link, or mounted in two places: what comes would be written on
/// the card.
#[cfg(unix)]
#[test]
fn a_library_that_is_on_the_card_gets_nothing() {
    let mut c = all_of_it();
    let (ids, asked) = (ids(&c), Asked::default());
    let plan = plan_as(&c, &ids, &asked);
    let root = c.p.root();
    let inside = c.card().join("Library");
    std::fs::rename(&root, &inside).unwrap();
    std::os::unix::fs::symlink(&inside, &root).unwrap();
    let before = tree(&c.card());
    let refused = bring_plan(&mut c, &plan, &ids, &asked);
    assert!(refused.is_err(), "{refused:?}");
    assert!(tree(&c.card()) == before);
    assert!(list_jobs(&c.data()).unwrap().is_empty());
}

#[test]
fn what_changed_since_it_was_shown_is_shown_again() {
    let mut c = all_of_it();
    let (ids, asked) = (ids(&c), Asked::default());
    let plan = plan_as(&c, &ids, &asked);
    set_date(&c.card().join("roms/nes/Only.nes"), T + 60);
    let refused = bring_plan(&mut c, &plan, &ids, &asked);
    assert!(
        matches!(refused, Err(DeviceError::ChoiceChanged)),
        "{refused:?}"
    );
    nothing_was_done(&c, &[c.p.root()]);
}

#[test]
fn without_room_nothing_begins() {
    let mut c = all_of_it();
    set_free_space_override(Some(|_| Some(9000)));
    let refused = try_bring(&mut c);
    set_free_space_override(None);
    assert!(
        matches!(&refused, Err(DeviceError::NoSpace { root_id, free: 9000, .. }) if *root_id == c.p.f.root),
        "{refused:?}"
    );
    nothing_was_done(&c, &[c.p.root()]);
}

/// The kinds that version 0.6.6 knows.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(dead_code)]
enum OldKind {
    Fill,
    Organize,
    Dedupe,
    Rename,
    Delete,
    DatRename,
    Sidecars,
    Compress,
    Structure,
    Covers,
    Device,
}

#[test]
fn an_older_version_does_not_read_it() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let kind = lines(&c, &job)[0]["kind"].clone();
    assert!(serde_json::from_value::<OldKind>(kind).is_err());
    assert!(serde_json::from_value::<OldKind>("organize".into()).is_ok());
}

/// The card with the same id at the old path: nobody that does not ask which
/// one it is goes on, nor deletes.
#[test]
fn no_generic_way_goes_on_with_it_or_undoes_it() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let data = c.data();
    let before = (tree(&c.p.root()), lines(&c, &job));
    let refused = |e: WriteError| assert!(matches!(&e, WriteError::NeedsDevice(j) if *j == job));
    refused(undo_job(&data, &job).unwrap_err());
    refused(undo_last(&data).unwrap_err());
    refused(undo_group(&data, &job).unwrap_err());
    refused(undo_jobs_in_order(&data, std::slice::from_ref(&job)).unwrap_err());
    let trash = coverly_core::write::trash::process_trash();
    let env = ApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        overrides_dir: None,
        data_dir: &data,
        progress: &|_| {},
        cancel: &c.p.cancel,
        trash: &*trash,
        tools: None,
    };
    let goes_on = resume_organize(&job, &env);
    assert!(
        matches!(&goes_on, Err(ApplyError::Write(WriteError::NeedsDevice(j))) if *j == job),
        "{goes_on:?}"
    );
    assert!((tree(&c.p.root()), lines(&c, &job)) == before);
}

/// Copies to the card, brings from it, and undoes the copy.
#[test]
fn an_import_after_a_copy_does_not_stop_its_undo() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/nes/Only.nes", noise(700))],
    );
    c.copy();
    let copied = last_job(&c);
    assert_eq!(copied.kind, JobKind::Device);
    look(&mut c);
    let report = bring(&mut c);
    assert_eq!(report.games.len(), 1, "{report:?}");
    let leave = c.leave();
    let undone = c
        .with(|db, env| undo_copy(db, leave, &copied.job, false, env))
        .unwrap();
    assert!(
        undone.changed.is_empty() && undone.only_copy.is_empty(),
        "{undone:?}"
    );
    assert!(!c.card().join("roms/snes/A.sfc").exists());
    assert!(c.card().join("roms/nes/Only.nes").exists());
}

/// The same after a removal, and after a change of version: what came later
/// wrote nothing on the card.
#[test]
fn an_import_after_a_removal_or_a_change_does_not_stop_its_undo() {
    let mut there = removing::rest();
    there.push(("roms/snes/A.sfc".into(), noise(900)));
    let mut c = removing::with(&[("snes/A.sfc", noise(900))], &borrowed(&there));
    removing::remove(&mut c);
    assert!(!c.card().join("roms/snes/A.sfc").exists());
    removing::look(&mut c);
    let removal = last_job(&c).job;
    assert_eq!(bring(&mut c).games.len(), 12);
    let leave = c.leave();
    c.with(|db, env| undo_removal(db, leave, &removal, false, env))
        .unwrap();
    assert!(c.card().join("roms/snes/A.sfc").exists());

    let old = "roms/snes/Game (USA).sfc";
    let mut there = removing::rest();
    there.push((old.into(), noise(900)));
    let mut c = removing::with(
        &[("snes/Game (USA) (Rev 1).sfc", noise(901))],
        &borrowed(&there),
    );
    (c.p.f.db.conn())
        .execute(
            "UPDATE device_games SET game_id = (SELECT id FROM games LIMIT 1),
               relation = 'other-version', proof = 'full', whole = 'yes' WHERE rel_path = ?1",
            [old],
        )
        .unwrap();
    let before = tree(&c.card());
    let plan = changing::plan_of(&c);
    let done = changing::try_change(&mut c, &plan).unwrap();
    assert!(!c.card().join(old).exists(), "{done:?}");
    removing::look(&mut c);
    let change = last_job(&c).job;
    assert_eq!(bring(&mut c).games.len(), 12);
    let leave = c.leave();
    c.with(|db, env| undo_removal(db, leave, &change, false, env))
        .unwrap();
    assert_eq!(
        tree(&c.card()).keys().collect::<Vec<_>>(),
        before.keys().collect::<Vec<_>>()
    );
}

fn put_in(c: &Copying) {
    std::fs::rename(c.p.path("away"), c.card()).unwrap();
}

#[test]
fn a_stopped_import_is_seen_and_stops_the_rest() {
    let mut c = all_of_it();
    let report = pulled(&mut c, Step::Written, 1);
    assert_eq!(report.paused, Some(BringPaused::Card), "{report:?}");
    assert_eq!(report.legs[0].status, ImportStatus::Paused);
    let job = job_of(&report);
    let paused = paused_of(&c.data(), &c.storage()).unwrap().unwrap();
    assert_eq!((&*paused.job, paused.kind), (&*job, JobKind::Bring));
    let row = c.p.f.db.import_by_job(&job).unwrap().unwrap();
    assert_eq!(row.status, ImportStatus::Paused);
    put_in(&c);
    for what in ["copy", "bring"] {
        let refused = match what {
            "copy" => {
                put(&c.p.root(), "snes/New.sfc", &noise(50), T);
                look(&mut c);
                coverly_core::devices::choice::take_all(&mut c.p.f.db, &c.d.id, true).unwrap();
                let plan = c.plan();
                c.try_copy_of(&plan).map(|_| ())
            }
            _ => try_bring(&mut c).map(|_| ()),
        };
        assert!(
            matches!(&refused, Err(DeviceError::Busy { job: j }) if *j == job),
            "{what} {refused:?}"
        );
    }
    // Nor is its journal thrown away.
    prune_jobs_at(&c.data(), 0, 0, std::time::SystemTime::now()).unwrap();
    assert_eq!(paused_job(&c.data(), &c.storage()).unwrap(), Some(job));
}

/// A game is listed only when all of it came: a disc, and a folder game,
/// that has no sheet to say what it lacks.
#[test]
fn a_game_that_came_in_part_is_not_in_the_library() {
    for (files, n) in [
        (ps3_game("Big.ps3"), 3),
        (
            (disc().into_iter())
                .map(|(r, b)| (r.to_string(), b))
                .collect(),
            3,
        ),
    ] {
        for at in 0..n - 1 {
            let mut c = with(&[], &borrowed(&files));
            let report = pulled(&mut c, Step::Written, at);
            assert_eq!(report.paused, Some(BringPaused::Card));
            assert!(report.games.is_empty() && report.waiting == 1, "{report:?}");
            assert_eq!(own_files(&c.p.root()).len(), at + 1);
            assert_eq!(listed(&c), [""; 0]);
            rescan_by_hand(&mut c);
            assert_eq!(listed(&c), [""; 0]);
            let b = c.p.compared("b");
            coverly_core::devices::choice::take_all(&mut c.p.f.db, &b.id, true).unwrap();
            c.d = b;
            assert!(plan_of(&c, "b").games.is_empty());
        }
    }
}

thread_local! {
    static AT_VERIFY: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` once, when the first copy is about to be read again.
fn while_it_copies(f: impl FnOnce() + 'static) {
    let mut f = Some(f);
    let once = move || {
        if let Some(f) = f.take() {
            f();
        }
    };
    AT_VERIFY.with(|a| *a.borrow_mut() = Some(Box::new(once)));
    set_copy_fault(Some(|stage, _| {
        if stage == CopyStage::Verify {
            AT_VERIFY.with(|a| a.borrow_mut().as_mut().map(|f| f()));
        }
        None
    }));
}

#[test]
fn a_file_that_changes_while_it_is_read_keeps_its_game_out() {
    let mut c = all_of_it();
    let only = c.card().join("roms/nes/Only.nes");
    while_it_copies(move || {
        std::fs::write(&only, noise(900)).unwrap();
    });
    let ids = ids(&c);
    let plan = plan_as(&c, &ids, &Asked::default());
    let report = bring_plan(&mut c, &plan, &ids, &Asked::default());
    set_copy_fault(None);
    let report = report.unwrap();
    assert_eq!(report.games.len(), 2, "{report:?}");
    assert_eq!(report.left.len(), 1);
    assert_eq!(report.left[0].why, NotBrought::Changed);
    assert!(!own_files(&c.p.root()).iter().any(|f| f.contains("Only")));
    assert_eq!(listed(&c).len(), 2);
    let row = (c.p.f.db.import_by_job(&job_of(&report)).unwrap()).unwrap();
    let counts = row.counts.unwrap();
    assert_eq!((counts.copied, counts.failed), (2, 1));
    assert_eq!(row.status, ImportStatus::Done);
}

#[test]
fn what_takes_its_name_meanwhile_stays_as_it_is() {
    let mut c = all_of_it();
    let root = c.p.root();
    let to = bringing::places(&plan(&c))["roms/nes/Only.nes"].clone();
    let (path, theirs) = (root.join(&to), noise(33));
    let body = theirs.clone();
    let w = once_at(Step::Opened, 0, move |_| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &body).unwrap();
        Act::Go
    });
    let report = try_bring(&mut c).unwrap();
    drop(w);
    assert_eq!(report.games.len(), 2, "{report:?}");
    assert!(
        matches!(report.left[0].why, NotBrought::NameTaken { .. }),
        "{report:?}"
    );
    assert_eq!(std::fs::read(root.join(to)).unwrap(), theirs);
}

#[test]
fn a_full_computer_and_a_stop_leave_it_to_go_on() {
    let mut c = all_of_it();
    let full = journal_full_after(6);
    let report = try_bring(&mut c).unwrap();
    drop(full);
    assert_eq!(report.paused, Some(BringPaused::ComputerFull), "{report:?}");
    assert_eq!(report.legs[0].status, ImportStatus::Paused);

    let mut c = all_of_it();
    let cancel: *const _ = &c.p.cancel;
    let w = once_at(Step::Written, 0, move |_| {
        // It lives as long as `c`, which is there until after the call.
        unsafe { &*cancel }.store(true, Ordering::Relaxed);
        Act::Go
    });
    let report = try_bring(&mut c).unwrap();
    drop(w);
    assert_eq!(report.paused, Some(BringPaused::Stopped), "{report:?}");
}

/// The location of the second system is another one, by a rule.
fn in_two_places() -> (Copying, String, PathBuf) {
    let mut c = with(
        &[],
        &[
            ("roms/nes/Only.nes", noise(700)),
            ("roms/snes/Other.sfc", noise(900)),
        ],
    );
    let (root, path) = second_location(&mut c, "Second");
    (c.p.f.db).set_rule("snes", &root).unwrap();
    (c, root, path)
}

#[test]
fn several_locations_are_one_import() {
    let (mut c, root, path) = in_two_places();
    let report = bring(&mut c);
    assert_eq!(report.legs.len(), 2, "{report:?}");
    assert!(report.group.is_some());
    assert!(report.legs.iter().any(|l| l.root_id == root));
    assert_eq!(own_files(&path).len(), 1);
    assert_eq!(listed(&c).len(), 2);
    let jobs = list_jobs(&c.data()).unwrap();
    assert!(jobs.iter().all(|j| j.group == report.group));
}

#[test]
fn the_next_location_does_not_begin_when_one_stops() {
    let (mut c, ..) = in_two_places();
    let report = pulled(&mut c, Step::Opened, 0);
    assert_eq!(report.paused, Some(BringPaused::Card), "{report:?}");
    let status: Vec<_> = report
        .legs
        .iter()
        .map(|l| (l.status, l.job.is_some()))
        .collect();
    assert_eq!(
        status,
        [(ImportStatus::Paused, true), (ImportStatus::Planned, false)]
    );
    assert_eq!((report.waiting, report.not_begun), (2, 1));
    assert_eq!(c.count("SELECT count(*) FROM imports"), 1);
}

#[test]
fn the_disk_of_the_library_leaves() {
    let (mut c, root, path) = in_two_places();
    let (disk, away) = (c.p.path("Second"), c.p.path("SecondAway"));
    let w = at_each(move |step, to| {
        if step == Step::Opened && to.starts_with(&disk) {
            std::fs::rename(&disk, &away).unwrap();
        }
        Act::Go
    });
    let report = try_bring(&mut c).unwrap();
    drop(w);
    assert_eq!(
        report.paused,
        Some(BringPaused::Library { root_id: root }),
        "{report:?}"
    );
    assert!(!path.exists(), "it was made again where its disk was");
}

/// The relation and the proof of the row of the card.
fn of_row(c: &Copying, rel: &str) -> (Option<String>, Option<String>) {
    (c.p.f.db.conn())
        .query_row(
            "SELECT relation, proof FROM device_games WHERE rel_path = ?1",
            [rel],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn same() -> (Option<String>, Option<String>) {
    (Some("same".into()), Some("full".into()))
}

#[test]
fn what_came_is_known_to_be_the_same() {
    let mut c = all_of_it();
    bring(&mut c);
    for rel in there(&c).keys() {
        assert_eq!(of_row(&c, rel), same(), "{rel}");
    }
    let again = plan(&c);
    assert!(again.is_empty(), "{again:#?}");
    assert!(again
        .left
        .iter()
        .all(|l| matches!(l.why, NotBrought::InLibrary { .. })));
}

/// The save stays on the card, and the game is no other one because of it,
/// nor when it is played.
#[test]
fn a_folder_game_without_its_save_is_up_to_date() {
    let save = "roms/ps3/Big.ps3/PS3_GAME/USRDIR/slot1.sav";
    let mut files = ps3_game("Big.ps3");
    files.push((save.into(), noise(64)));
    // Enough to know the card when a file of it changes.
    files.extend((0..9).map(|i| (format!("roms/nes/Game {i}.nes"), noise(200 + i))));
    let mut c = with(&[], &borrowed(&files));
    let report = bring(&mut c);
    assert_eq!(report.games.len(), 10, "{report:?}");
    assert!(!own_files(&c.p.root()).iter().any(|f| f.ends_with(".sav")));
    let rel = "roms/ps3/Big.ps3";
    assert_eq!(of_row(&c, rel), same());
    look(&mut c);
    assert_eq!(of_row(&c, rel), same());

    put(&c.card(), save, &noise(99), T + 50);
    look(&mut c);
    assert_eq!(of_row(&c, rel), same());

    put(
        &c.card(),
        "roms/ps3/Big.ps3/PS3_GAME/USRDIR/data/level1.dat",
        &noise(3100),
        T + 50,
    );
    look(&mut c);
    assert_ne!(of_row(&c, rel), same());
}

/// Whether the card wants each game, and whether only because it had it.
fn picks(c: &Copying) -> Vec<(bool, bool)> {
    let conn = c.p.f.db.conn();
    let mut query = conn
        .prepare("SELECT take, as_is FROM device_picks")
        .unwrap();
    let all = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    all.map(Result::unwrap).collect()
}

#[test]
fn what_came_stays_on_the_card_as_it_is() {
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    bring(&mut c);
    assert_eq!(picks(&c), [(true, true)]);
}

/// The library had it, and the user said whether that card wants it.
#[test]
fn what_the_user_chose_for_a_game_is_not_touched() {
    for take in [false, true] {
        let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
        let to = bringing::places(&plan(&c))["roms/nes/Only.nes"].clone();
        put(&c.p.root(), &to, &noise(700), T);
        look(&mut c);
        let game = (c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap())[&to]
            .0
            .clone();
        let device = c.d.id.clone();
        pick_games(
            &mut c.p.f.db,
            &device,
            &[game],
            take,
            &GameAnswer::default(),
        )
        .unwrap();
        let before = picks(&c);
        std::fs::remove_file(c.p.root().join(&to)).unwrap();
        look(&mut c);
        bring(&mut c);
        assert_eq!(picks(&c), before, "{take}");
    }
}

#[test]
fn a_scan_sees_it_again_when_nothing_is_left_to_bring() {
    let (mut c, root, path) = in_two_places();
    bring(&mut c);
    rescan_hidden(&mut c, &root, &path);
    assert_eq!(listed(&c).len(), 2);
}
