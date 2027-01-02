//! Going on with an import that stopped (devices spec V36): with the card at
//! any path, and looking again at what had come.

#[path = "devices_fx/bringing.rs"]
mod bringing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::path::Path;
use std::time::Duration;

use bringing::{
    all_of_it, bodies, bring, disc, each, forget_lines, job_of, killed, killed_aside, last_job,
    library_moves, listed, own_files, places, plan, plugged, pulled, rescan_by_hand, resume,
    second_location, there, try_bring, try_resume, with,
};
use copying::{once_at, spoil, Copying};
use coverly_core::devices::bring::NotBrought;
use coverly_core::devices::bring_job::{BringPaused, BringReport};
use coverly_core::devices::copy::{Act, Step};
use coverly_core::devices::DeviceError;
use coverly_core::library::import::{resumable_job, ImportStatus};
use coverly_core::organize::apply::set_free_space_override;
use coverly_core::write::{list_jobs, prune_jobs_at};
use devices_fx::{copy_tree, noise, put, tree, T};

const STEPS: [Step; 3] = [Step::Opened, Step::Written, Step::Done];

fn status(c: &Copying, job: &str) -> ImportStatus {
    let row = c.p.f.db.import_by_job(job).unwrap().unwrap();
    row.status
}

/// Every game is there, told, listed and with its job ended.
fn all_came(c: &mut Copying, report: &BringReport, want: &[Vec<u8>], what: &str) {
    assert!(report.left.is_empty(), "{what} {report:?}");
    assert!(report.only_copies.is_empty() && !report.unread, "{what}");
    assert_eq!(report.games.len(), 3, "{what} {report:?}");
    assert!(bodies(&c.p.root()) == want, "{what}");
    assert_eq!(listed(c).len(), 3, "{what}");
    rescan_by_hand(c);
    assert_eq!(listed(c).len(), 3, "{what}");
    let jobs = list_jobs(&c.data()).unwrap();
    assert!(jobs.len() == 1 && jobs[0].complete, "{what} {jobs:?}");
    let job = jobs[0].job.clone();
    assert_eq!(status(c, &job), ImportStatus::Done, "{what}");
    // Nothing of a copy that was cut is left.
    let temps = own_files(&c.p.root());
    assert!(!temps.iter().any(|f| f.contains(".coverly")), "{temps:?}");
}

/// The dates of a card in another computer: an hour away.
fn an_hour_later(root: &Path) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            an_hour_later(&path);
            continue;
        }
        let date = path.metadata().unwrap().modified().unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(date + Duration::from_secs(3600)).unwrap();
    }
}

#[test]
fn a_pull_anywhere_then_it_ends_the_same_with_the_card_elsewhere() {
    let mut stops = 0;
    for step in STEPS {
        for n in 0.. {
            let mut c = all_of_it();
            let want = bodies(&c.card());
            let report = pulled(&mut c, step, n);
            if report.paused.is_none() {
                break;
            }
            stops += 1;
            let what = format!("{step:?} {n}");
            plugged(&c, "away", "other");
            an_hour_later(&c.p.path("other"));
            let before = tree(&c.p.path("other"));
            let report = resume(&mut c);
            all_came(&mut c, &report, &want, &what);
            assert!(tree(&c.p.path("other")) == before, "{what}");
        }
    }
    assert!(stops >= 12, "{stops}");
}

#[test]
fn a_kill_anywhere_then_it_ends_the_same_with_the_card_elsewhere() {
    let mut stops = 0;
    for step in STEPS {
        for n in 0.. {
            // With its lines whole, and cut before the closing one.
            let mut any = false;
            for lost in [0, 1] {
                let mut c = all_of_it();
                let want = bodies(&c.card());
                if !killed(&mut c, step, n) {
                    break;
                }
                any = true;
                let what = format!("{step:?} {n} {lost}");
                let job = last_job(&c).job;
                if step == Step::Written {
                    forget_lines(&c, &job, lost);
                }
                plugged(&c, "console", "other");
                // The app opens again.
                let data = c.data();
                (c.p.f.db)
                    .settle_interrupted(&|import, job| resumable_job(&data, import, job))
                    .unwrap();
                assert_eq!(status(&c, &job), ImportStatus::Paused, "{what}");
                let report = resume(&mut c);
                all_came(&mut c, &report, &want, &what);
                stops += 1;
            }
            if !any {
                break;
            }
        }
    }
    assert!(stops >= 24, "{stops}");
}

#[test]
fn it_goes_on_at_three_paths() {
    let mut c = all_of_it();
    let want = bodies(&c.card());
    assert_eq!(
        pulled(&mut c, Step::Written, 0).paused,
        Some(BringPaused::Card)
    );
    let job = last_job(&c).job;
    plugged(&c, "away", "b");
    let (card, away) = (c.p.path("b"), c.p.path("away"));
    let w = once_at(Step::Written, 1, move |_| {
        std::fs::rename(&card, &away).unwrap();
        Act::Go
    });
    let report = try_resume(&mut c, &job).unwrap();
    drop(w);
    assert_eq!(report.paused, Some(BringPaused::Card), "{report:?}");
    assert_eq!(status(&c, &job), ImportStatus::Paused);
    plugged(&c, "away", "c");
    c.p.f.fake.unmount(&c.p.path("b"));
    let report = resume(&mut c);
    all_came(&mut c, &report, &want, "the third");
}

/// What is at the old path is not the card: it is not read.
#[test]
fn the_old_path_is_not_read() {
    let mut c = all_of_it();
    let want = bodies(&c.card());
    pulled(&mut c, Step::Written, 1);
    plugged(&c, "away", "other");
    copy_tree(&c.p.path("other"), &c.card());
    for f in own_files(&c.card()) {
        spoil(&c.card().join(f));
    }
    let report = resume(&mut c);
    all_came(&mut c, &report, &want, "others at the old path");

    // Another card there, and the one of the job is away.
    for id in ["uuid:other", "uuid:console"] {
        let mut c = all_of_it();
        pulled(&mut c, Step::Written, 1);
        let (before, job) = (tree(&c.p.root()), last_job(&c).job);
        put(&c.card(), "roms/nes/Theirs.nes", &noise(70), T);
        c.p.f.fake.mount(&c.card(), id);
        let refused = try_resume(&mut c, &job);
        assert!(refused.is_err(), "{id} {refused:?}");
        assert!(tree(&c.p.root()) == before, "{id}");
        assert_eq!(status(&c, &job), ImportStatus::Paused, "{id}");
    }
}

/// The games that are not the disc.
const REST: usize = 15;

/// The disc came up to its first file, and the card is at another path. Its
/// files, in the order they are copied.
fn disc_stopped() -> (Copying, Vec<String>) {
    let files: Vec<(String, Vec<u8>)> = each();
    let mut files: Vec<_> = (files.into_iter())
        .filter(|(r, _)| !r.contains("ps3"))
        .collect();
    // So many that the card is known by them.
    files.extend((1..REST).map(|n| (format!("roms/nes/More {n}.nes"), noise(700 + n))));
    let mut c = with(&[], &copying::borrowed(&files));
    // The tracks in the order they are copied.
    let plan = plan(&c);
    let items = plan.legs.iter().flat_map(|l| &l.plan.items);
    let item = items.max_by_key(|i| i.sources.len()).unwrap();
    let order: Vec<String> = (item.sources.iter())
        .map(|p| p.to_str().unwrap().replace('\\', "/"))
        .collect();
    let first = places(&plan)[&order[0]].clone();
    let (card, away, root) = (c.card(), c.p.path("away"), c.p.root());
    let told = root.join(&first);
    let w = copying::at_each(move |step, path| {
        if step == Step::Written && path == told {
            std::fs::rename(&card, &away).unwrap();
        }
        Act::Go
    });
    let report = try_bring(&mut c).unwrap();
    drop(w);
    assert_eq!(report.paused, Some(BringPaused::Card));
    plugged(&c, "away", "other");
    (c, order)
}

/// The same, and then `f` happens to the card.
fn disc_then(f: impl FnOnce(&mut Copying, &[String])) -> (Copying, BringReport, Vec<String>) {
    let (mut c, order) = disc_stopped();
    f(&mut c, &order);
    let report = resume(&mut c);
    (c, report, order)
}

/// The disc did not come, and the other game did.
fn the_rest_came(c: &Copying, report: &BringReport, why: NotBrought) {
    assert_eq!(report.games.len(), REST, "{report:?}");
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert_eq!(report.left[0].why, why);
    let only = own_files(&c.p.root());
    assert!(only.iter().any(|f| f.contains("Only")), "{only:?}");
}

fn nothing_of_the_disc(c: &Copying, report: &BringReport) {
    assert!(report.only_copies.is_empty(), "{report:?}");
    let left: Vec<String> = (tree(&c.p.root()).into_keys())
        .filter(|f| f.contains("Disc"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(listed(c).len(), REST);
}

fn the_first_stays(c: &Copying, report: &BringReport, body: &[u8]) {
    assert_eq!(report.only_copies.len(), 1, "{report:?}");
    let files = &report.only_copies[0].files;
    assert_eq!(files.len(), 1, "{report:?}");
    assert!(std::fs::read(c.p.root().join(&files[0])).unwrap() == body);
}

#[test]
fn a_disc_that_is_another_one_now_does_not_come() {
    let (c, report, _) = disc_then(|c, order| {
        put(&c.p.path("other"), &order[1], &noise(2353), T);
    });
    the_rest_came(&c, &report, NotBrought::Changed);
    nothing_of_the_disc(&c, &report);
}

#[test]
fn what_came_of_a_game_that_left_the_card_stays() {
    let bytes = disc();
    let (c, report, order) = disc_then(|c, _| {
        std::fs::remove_dir_all(c.p.path("other").join("roms/psx/Disc")).unwrap();
    });
    let body = &bytes.iter().find(|(r, _)| *r == order[0]).unwrap().1;
    the_rest_came(&c, &report, NotBrought::NotThere);
    the_first_stays(&c, &report, body);
}

/// The import ended, and the half of a game that it had to leave is no game.
/// It is when the user makes it whole.
#[test]
fn half_a_game_that_stays_is_not_in_the_library() {
    let bytes = disc();
    let (mut c, report, _) = disc_then(|c, _| {
        std::fs::remove_dir_all(c.p.path("other").join("roms/psx/Disc")).unwrap();
    });
    let half = report.only_copies[0].files[0].clone();
    assert_eq!(listed(&c).len(), REST, "{:?}", listed(&c));
    rescan_by_hand(&mut c);
    assert_eq!(listed(&c).len(), REST, "{:?}", listed(&c));
    let dir = half.rsplit_once('/').unwrap().0.to_string();

    // The user puts the rest there.
    for (rel, body) in &bytes {
        let name = rel.rsplit('/').next().unwrap();
        put(&c.p.root(), &format!("{dir}/{name}"), body, T);
    }
    rescan_by_hand(&mut c);
    assert_eq!(listed(&c).len(), REST + 1, "{:?}", listed(&c));

    // Or something else, where it was.
    std::fs::remove_dir_all(c.p.root().join(&dir)).unwrap();
    rescan_by_hand(&mut c);
    assert_eq!(listed(&c).len(), REST);
    put(
        &c.p.root(),
        &format!("{dir}/Other.chd"),
        &devices_fx::chd(7, 900),
        T,
    );
    rescan_by_hand(&mut c);
    assert_eq!(listed(&c).len(), REST + 1, "{:?}", listed(&c));
}

#[test]
fn a_track_that_left_keeps_the_game_out() {
    let (c, report, _) = disc_then(|c, order| {
        std::fs::remove_file(c.p.path("other").join(&order[2])).unwrap();
    });
    the_rest_came(&c, &report, NotBrought::NotThere);
    nothing_of_the_disc(&c, &report);

    // And the one that had come left too.
    let bytes = disc();
    let (c, report, order) = disc_then(|c, order| {
        for n in [0, 2] {
            std::fs::remove_file(c.p.path("other").join(&order[n])).unwrap();
        }
    });
    let body = &bytes.iter().find(|(r, _)| *r == order[0]).unwrap().1;
    the_rest_came(&c, &report, NotBrought::NotThere);
    the_first_stays(&c, &report, body);
}

/// With its size and its date: only reading it whole tells it.
#[test]
fn the_file_that_had_come_is_read_again() {
    let bytes = disc();
    let (c, report, order) = disc_then(|c, order| {
        spoil(&c.p.path("other").join(&order[0]));
    });
    let body = &bytes.iter().find(|(r, _)| *r == order[0]).unwrap().1;
    the_rest_came(&c, &report, NotBrought::Changed);
    the_first_stays(&c, &report, body);
}

#[test]
fn a_file_that_leaves_after_the_look_takes_back_the_rest() {
    let mut held = None;
    let (c, report, _) = disc_then(|c, order| {
        let last = c.p.path("other").join(&order[2]);
        held = Some(once_at(Step::Written, 0, move |_| {
            std::fs::remove_file(&last).unwrap();
            Act::Go
        }));
    });
    drop(held);
    the_rest_came(&c, &report, NotBrought::NotThere);
    nothing_of_the_disc(&c, &report);
}

/// Killed while it took back a game, between the name that a file gets to be
/// deleted and the delete.
#[test]
fn a_file_that_was_about_to_be_taken_back_has_its_name_again() {
    for back in [false, true] {
        let (mut c, order) = disc_stopped();
        let want = bodies(&c.p.path("other"));
        // The last track is not there when it goes on.
        let (last, away) = (c.p.path("other").join(&order[2]), c.p.path("last"));
        std::fs::rename(&last, &away).unwrap();
        let job = last_job(&c).job;
        let at = killed_aside(&mut c, &job, 0, try_resume).expect("taken back");
        assert!(!at.exists());
        if back {
            std::fs::rename(&away, &last).unwrap();
        }
        let report = try_resume(&mut c, &job).unwrap();
        let hidden = |c: &Copying| {
            let all = own_files(&c.p.root());
            all.into_iter().filter(|f| f.contains(".coverly")).count()
        };
        assert_eq!(hidden(&c), 0, "{back}");
        if back {
            assert_eq!(report.games.len(), REST + 1, "{report:?}");
            assert!(bodies(&c.p.root()) == want);
        } else {
            nothing_of_the_disc(&c, &report);
        }
    }
}

/// The disk of the library is at another path, and another one is where it
/// was.
#[test]
fn the_library_may_be_at_another_path() {
    for n in 0..5 {
        let mut c = all_of_it();
        let want = bodies(&c.card());
        pulled(&mut c, Step::Written, n);
        plugged(&c, "away", "other");
        let old = c.p.f.card.clone();
        library_moves(&mut c, "Card 1");
        // Cut again there, and it comes back to another one.
        coverly_core::devices::copy::set_copy_cut(Some((Step::Written, 0)));
        let job = last_job(&c).job;
        assert!(try_resume(&mut c, &job).is_err());
        coverly_core::devices::copy::set_copy_cut(None);
        rescan_by_hand(&mut c);
        library_moves(&mut c, "Card 2");
        let report = resume(&mut c);
        all_came(&mut c, &report, &want, &format!("{n}"));
        assert!(own_files(&old).is_empty());
    }
}

/// It had its name and no closing line: it is the copy only if it is what the
/// card has, and if not it is of somebody else.
#[test]
fn what_has_the_name_of_an_unfinished_one_is_never_written_over() {
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    assert!(killed(&mut c, Step::Written, 0));
    let job = last_job(&c).job;
    forget_lines(&c, &job, 1);
    let to = c.p.root().join(&own_files(&c.p.root())[0]);
    spoil(&to);
    let theirs = std::fs::read(&to).unwrap();
    let report = resume(&mut c);
    assert!(
        matches!(report.left[0].why, NotBrought::NameTaken { .. }),
        "{report:?}"
    );
    assert!(std::fs::read(&to).unwrap() == theirs);
}

#[test]
fn what_the_user_deleted_from_the_library_is_not_brought_again() {
    let mut c = all_of_it();
    pulled(&mut c, Step::Done, 1);
    plugged(&c, "away", "other");
    let gone = own_files(&c.p.root());
    let first = plan_first(&c);
    std::fs::remove_file(c.p.root().join(&first)).unwrap();
    assert!(gone.contains(&first));
    let report = resume(&mut c);
    assert_eq!(report.games.len(), 2, "{report:?}");
    assert_eq!(report.left[0].why, NotBrought::NotThere);
    assert!(!c.p.root().join(&first).exists());
}

/// A file of the first game of the journal.
fn plan_first(c: &Copying) -> String {
    let job = last_job(c).job;
    let path = c.data().join("jobs").join(format!("{job}.jsonl"));
    let text = std::fs::read_to_string(path).unwrap();
    let line = (text.lines())
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|l| l.to_string().contains("copied"))
        .unwrap();
    let target = line["target"].as_str().unwrap().to_string();
    let rel = Path::new(&target).strip_prefix(c.p.root()).unwrap();
    rel.to_str().unwrap().replace('\\', "/")
}

#[test]
fn only_the_one_that_stopped_goes_on() {
    let mut c = with(
        &[],
        &[
            ("roms/nes/Only.nes", noise(700)),
            ("roms/snes/Other.sfc", noise(900)),
        ],
    );
    let (root, path) = second_location(&mut c, "Second");
    (c.p.f.db).set_rule("snes", &root).unwrap();
    let report = pulled(&mut c, Step::Written, 0);
    let job = job_of(&report);
    plugged(&c, "away", "console");
    let report = try_resume(&mut c, &job).unwrap();
    assert_eq!((report.games.len(), report.legs.len()), (1, 1));
    let all = |c: &Copying| own_files(&path).len() + own_files(&c.p.root()).len();
    assert_eq!(all(&c), 1);
    // The other one is planned again.
    let report = bring(&mut c);
    assert_eq!(report.games.len(), 1);
    assert_eq!(all(&c), 2);
    assert_eq!(listed(&c).len(), 2);
}

/// Nothing is lost when it cannot go on, and it can later.
#[test]
fn without_room_or_without_the_library_it_waits() {
    let mut c = all_of_it();
    let want = bodies(&c.card());
    pulled(&mut c, Step::Written, 1);
    plugged(&c, "away", "other");
    let job = last_job(&c).job;
    let before = tree(&c.p.root());
    set_free_space_override(Some(|_| Some(10)));
    let refused = try_resume(&mut c, &job);
    set_free_space_override(None);
    assert!(
        matches!(refused, Err(DeviceError::NoSpace { .. })),
        "{refused:?}"
    );
    let (disk, away) = (c.p.f.card.clone(), c.p.path("library-away"));
    std::fs::rename(&disk, &away).unwrap();
    let refused = try_resume(&mut c, &job);
    assert!(refused.is_err(), "{refused:?}");
    assert!(!disk.exists());
    std::fs::rename(&away, &disk).unwrap();
    assert!(tree(&c.p.root()) == before);
    assert_eq!(status(&c, &job), ImportStatus::Paused);
    prune_jobs_at(&c.data(), 0, 0, std::time::SystemTime::now()).unwrap();
    let report = resume(&mut c);
    all_came(&mut c, &report, &want, "later");
}

#[test]
fn only_an_import_that_did_not_end_goes_on() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let before = tree(&c.p.root());
    for id in [&*job, "20270101T000000-000000-00000000", "../x"] {
        let refused = try_resume(&mut c, id);
        assert!(refused.is_err(), "{id} {refused:?}");
    }
    let ended = try_resume(&mut c, &job);
    assert!(
        matches!(&ended, Err(DeviceError::Ended { job: j }) if *j == job),
        "{ended:?}"
    );
    assert!(tree(&c.p.root()) == before);
    assert_eq!(status(&c, &job), ImportStatus::Done);
    assert_eq!(there(&c).len(), 3);
}
