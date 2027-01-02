//! Undoing an import from a card (devices spec V36): nothing leaves the
//! library unless its bytes were just read somewhere else.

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
#[path = "devices_fx/removing.rs"]
mod removing;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use bringing::{
    all_of_it, bodies, bring, disc, forget_lines, job_of, journal_full_after, killed, last_job,
    library_moves, listed, own_files, places, plan, plugged, ps3_game, pulled, rescan_at,
    rescan_by_hand, second_location, try_resume, try_undo, undo, undo_killed_aside, with,
};
use copying::{at_each, borrowed, once_at, spoil, Copying};
use coverly_core::devices::bring_undo::{BringUndo, KeptHere, StaysHere};
use coverly_core::devices::copy::{set_copy_cut, Act, Step};
use coverly_core::devices::journal::paused_job;
use coverly_core::devices::lease::StorageLease;
use coverly_core::devices::DeviceError;
use coverly_core::library::import::{resumable_job, ImportStatus};
use coverly_core::library::LibraryDbError;
use coverly_core::write::list_jobs;
use devices_fx::{copy_tree, noise, put, tree, T};

fn status(c: &Copying, job: &str) -> ImportStatus {
    let row = c.p.f.db.import_by_job(job).unwrap().unwrap();
    row.status
}

fn is_undone(c: &Copying, job: &str) -> bool {
    let jobs = list_jobs(&c.data()).unwrap();
    jobs.iter().find(|j| j.job == job).unwrap().undone
}

/// Nothing of it is in the library: no file, no folder and no row.
fn all_gone(c: &mut Copying, job: &str, undone: &BringUndo, what: &str) {
    assert!(undone.kept.is_empty(), "{what} {undone:?}");
    assert!(undone.waits.is_empty(), "{what} {undone:?}");
    assert!(own_files(&c.p.root()).is_empty(), "{what}");
    let dirs: Vec<String> = (tree(&c.p.root()).into_keys())
        .filter(|d| d.contains("Disc") || d.contains("PS3_GAME") || d.contains("nes"))
        .collect();
    assert!(dirs.is_empty(), "{what} {dirs:?}");
    assert!(is_undone(c, job), "{what}");
    assert_eq!(status(c, job), ImportStatus::Undone, "{what}");
    assert_eq!(listed(c), [""; 0], "{what}");
    rescan_by_hand(c);
    assert_eq!(listed(c), [""; 0], "{what}");
    assert_eq!(paused_job(&c.data(), &c.storage()).unwrap(), None, "{what}");
}

fn still_there(c: &Copying, job: &str, before: &[Vec<u8>]) {
    assert!(bodies(&c.p.root()) == before);
    assert!(!is_undone(c, job));
    assert_eq!(status(c, job), ImportStatus::Done);
}

#[test]
fn what_the_card_still_has_goes() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let before = tree(&c.card());
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 3, "{undone:?}");
    all_gone(&mut c, &job, &undone, "there");
    assert!(tree(&c.card()) == before);
    let of: i64 = c.count("SELECT count(*) FROM device_games WHERE relation = 'same'");
    assert_eq!(of, 0, "the rows of the card are only there again");
    // And it can come again.
    assert_eq!(bring(&mut c).games.len(), 3);
}

#[test]
fn the_card_may_be_at_another_path() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    plugged(&c, "console", "other");
    // Others, at the path of the journal.
    copy_tree(&c.p.path("other"), &c.card());
    for f in own_files(&c.card()) {
        spoil(&c.card().join(f));
    }
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 3, "{undone:?}");
    all_gone(&mut c, &job, &undone, "another path");
}

/// A card of 15 games more, that are known by themselves, and a disc.
fn with_more() -> Copying {
    let mut files: Vec<(String, Vec<u8>)> = (disc().into_iter())
        .map(|(r, b)| (r.to_string(), b))
        .collect();
    files.extend((0..15).map(|n| (format!("roms/nes/More {n}.nes"), noise(700 + n))));
    with(&[], &borrowed(&files))
}

fn only_disc(root: &Path) -> Vec<String> {
    let all = own_files(root);
    assert!(all.iter().all(|f| f.contains("Disc")), "{all:?}");
    all
}

#[test]
fn a_game_that_left_the_card_stays_whole() {
    // All of it, one track, or one that is not as it was.
    for what in ["all", "one", "spoilt"] {
        let mut c = with_more();
        let job = job_of(&bring(&mut c));
        let on_card = c.card().join("roms/psx/Disc");
        let track = on_card.join("Disc (Track 2).bin");
        let (was, body) = (c.p.path("was"), std::fs::read(&track).unwrap());
        copy_tree(&on_card, &was);
        match what {
            "all" => std::fs::remove_dir_all(&on_card).unwrap(),
            "one" => std::fs::remove_file(&track).unwrap(),
            _ => spoil(&track),
        }
        let undone = undo(&mut c);
        assert_eq!(undone.gone.len(), 15, "{what} {undone:?}");
        assert_eq!(undone.kept.len(), 1, "{what} {undone:?}");
        assert_eq!(undone.kept[0].why, StaysHere::OnlyCopy, "{what}");
        assert_eq!(undone.kept[0].files.len(), 3, "{what} {undone:?}");
        assert!(undone.waits.is_empty(), "{what}");
        assert_eq!(only_disc(&c.p.root()).len(), 3, "{what}");
        assert!(bodies(&c.p.root()).contains(&body), "{what}");
        assert!(!is_undone(&c, &job), "{what}");
        assert_eq!(status(&c, &job), ImportStatus::Done, "{what}");
        assert_eq!(listed(&c).len(), 1, "{what}");
        // It is there again, and now it may go.
        let _ = std::fs::remove_dir_all(&on_card);
        copy_tree(&was, &on_card);
        let undone = undo(&mut c);
        assert_eq!(undone.gone.len(), 1, "{what} {undone:?}");
        all_gone(&mut c, &job, &undone, what);
    }
}

#[test]
fn without_the_card_it_waits() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let before = bodies(&c.p.root());
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    for _ in 0..2 {
        let undone = undo(&mut c);
        assert_eq!(undone.waits.len(), 3, "{undone:?}");
        assert!(undone.gone.is_empty() && undone.kept.is_empty());
        still_there(&c, &job, &before);
        assert_eq!(listed(&c).len(), 3);
    }
    plugged(&c, "away", "other");
    let undone = undo(&mut c);
    all_gone(&mut c, &job, &undone, "back");
}

#[test]
fn another_card_in_its_place_is_no_proof() {
    for id in ["uuid:other", "uuid:console"] {
        let mut c = all_of_it();
        let job = job_of(&bring(&mut c));
        let before = bodies(&c.p.root());
        std::fs::rename(c.card(), c.p.path("away")).unwrap();
        // With other games, one of them by the same name.
        put(&c.card(), "roms/nes/Only.nes", &noise(70), T);
        c.p.f.fake.mount(&c.card(), id);
        if let Ok(undone) = try_undo(&mut c, &job) {
            assert!(undone.gone.is_empty(), "{id} {undone:?}");
            assert_eq!(undone.waits.len(), 3, "{id} {undone:?}");
        }
        still_there(&c, &job, &before);
    }
}

/// Another location with all that the first one has, seen by a scan.
fn in_both(c: &mut Copying) -> PathBuf {
    let (root, path) = second_location(c, "Second");
    std::fs::remove_dir_all(&path).unwrap();
    copy_tree(&c.p.root(), &path);
    rescan_at(c, &root, &path);
    path
}

#[test]
fn another_location_with_the_bytes_is_a_proof_without_the_card() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let second = in_both(&mut c);
    let before = tree(&second);
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 3, "{undone:?}");
    assert!(own_files(&c.p.root()).is_empty());
    assert!(is_undone(&c, &job));
    assert!(tree(&second) == before);
}

/// The folder of the other location is a link to this one.
#[cfg(unix)]
#[test]
fn the_same_file_by_a_link_is_no_proof() {
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let job = job_of(&bring(&mut c));
    let rel = own_files(&c.p.root())[0].clone();
    let (root, path) = second_location(&mut c, "Second");
    let own = c.p.root().join(&rel);
    std::os::unix::fs::symlink(
        own.parent().unwrap(),
        path.join(rel.split('/').next().unwrap()),
    )
    .unwrap();
    rescan_at(&mut c, &root, &path);
    // Whatever the scan says of it.
    let row = "UPDATE files SET root_id = ?1 WHERE rel_path = ?2";
    (c.p.f.db.conn()).execute(row, [&root, &rel]).unwrap();
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    let undone = undo(&mut c);
    assert!(undone.gone.is_empty(), "{undone:?}");
    assert!(own.is_file() && !is_undone(&c, &job));
}

#[test]
fn what_changed_in_the_library_stays() {
    let mut c = with_more();
    let job = job_of(&bring(&mut c));
    let track = own_files(&c.p.root())
        .into_iter()
        .find(|f| f.contains("Track 1"))
        .unwrap();
    spoil(&c.p.root().join(&track));
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 15, "{undone:?}");
    assert_eq!(undone.kept[0].why, StaysHere::Changed, "{undone:?}");
    assert!(undone.kept[0].path.ends_with(&track), "{undone:?}");
    assert_eq!(only_disc(&c.p.root()).len(), 3);
    assert!(!is_undone(&c, &job));
}

#[test]
fn a_save_of_the_user_stays_with_its_folder() {
    let mut c = with(&[], &borrowed(&ps3_game("Big.ps3")));
    let job = job_of(&bring(&mut c));
    let eboot = own_files(&c.p.root())
        .into_iter()
        .find(|f| f.contains("EBOOT"))
        .unwrap();
    let mine = c.p.root().join(&eboot).with_file_name("mine.srm");
    std::fs::write(&mine, noise(40)).unwrap();
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 1, "{undone:?}");
    assert_eq!(own_files(&c.p.root()).len(), 1);
    assert!(std::fs::read(&mine).unwrap() == noise(40));
    assert!(is_undone(&c, &job));
}

/// Cut at any moment, by a kill or a pull, and then it ends the same.
#[test]
fn a_cut_anywhere_and_the_undo_goes_on() {
    let mut cuts = 0;
    for step in [Step::LookedAgain, Step::Deleted] {
        for how in ["kill", "pull", "lines"] {
            for n in 0.. {
                let mut c = all_of_it();
                let what = format!("{step:?} {how} {n}");
                let want = bodies(&c.card());
                let job = job_of(&bring(&mut c));
                if how == "pull" {
                    let (card, away) = (c.card(), c.p.path("away"));
                    let w = once_at(step, n, move |_| {
                        std::fs::rename(&card, &away).unwrap();
                        Act::Go
                    });
                    let done = try_undo(&mut c, &job);
                    drop(w);
                    if c.card().exists() {
                        break;
                    }
                    // What was not looked at yet waits.
                    if let Ok(done) = &done {
                        let all = done.waits.len() + done.kept.len() + done.gone.len();
                        assert!(all > 0, "{what}");
                        assert_eq!(done.gone.len() == 3, is_undone(&c, &job), "{what}");
                    }
                    plugged(&c, "away", "other");
                    if is_undone(&c, &job) {
                        break;
                    }
                } else {
                    set_copy_cut(Some((step, n)));
                    let done = try_undo(&mut c, &job);
                    set_copy_cut(None);
                    if done.is_ok() {
                        break;
                    }
                    if how == "lines" {
                        forget_lines(&c, &job, 1);
                    }
                    // The app opens again: it did not fail, and goes back only.
                    let data = c.data();
                    (c.p.f.db)
                        .settle_interrupted(&|import, job| resumable_job(&data, import, job))
                        .unwrap();
                    assert_ne!(status(&c, &job), ImportStatus::Failed, "{what}");
                    let again = try_resume(&mut c, &job);
                    assert!(
                        matches!(again, Err(DeviceError::WasUndoing { .. })),
                        "{what} {again:?}"
                    );
                }
                // No game is in part in the library meanwhile.
                rescan_by_hand(&mut c);
                let card = match c.card().exists() {
                    true => c.card(),
                    false => c.p.path("other"),
                };
                assert!(bodies(&card) == want, "{what}");
                let undone = undo(&mut c);
                all_gone(&mut c, &job, &undone, &what);
                cuts += 1;
            }
        }
    }
    assert!(cuts >= 20, "{cuts}");
}

/// Killed between the name that a file gets to be deleted and the delete.
#[test]
fn a_file_that_was_about_to_be_deleted_has_its_name_again() {
    for n in 0.. {
        let mut c = all_of_it();
        let job = job_of(&bring(&mut c));
        if undo_killed_aside(&mut c, &job, n).is_none() {
            assert!(n > 5, "{n}");
            break;
        }
        let undone = undo(&mut c);
        all_gone(&mut c, &job, &undone, &format!("{n}"));
    }
}

#[test]
fn the_only_copy_is_told_also_when_it_was_about_to_be_deleted() {
    for taken in [false, true] {
        // The last one: what goes before it is no matter.
        let mut c = with_more();
        let job = job_of(&bring(&mut c));
        let at = undo_killed_aside(&mut c, &job, 9).unwrap();
        let body = std::fs::read(at.with_file_name(format!(
            ".coverly-{job}-aside-{}",
            at.file_name().unwrap().to_str().unwrap()
        )))
        .unwrap();
        let name = at.file_name().unwrap();
        std::fs::remove_file(c.card().join("roms/nes").join(name)).unwrap();
        if taken {
            std::fs::write(&at, noise(33)).unwrap();
        }
        let undone = undo(&mut c);
        assert!(!is_undone(&c, &job));
        let has_it = |k: &&KeptHere| std::fs::read(&k.path).is_ok_and(|b| b == body);
        let kept = undone.kept.iter().find(has_it).expect("told");
        assert!(!kept
            .path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with('.'));
        if !taken {
            assert_eq!((&kept.path, kept.why), (&at, StaysHere::OnlyCopy));
            assert_eq!(listed(&c).len(), 1);
        } else {
            assert!(std::fs::read(&at).unwrap() == noise(33));
        }
    }
}

/// Its disk is there, at another path, and another one is where it was.
#[test]
fn the_library_may_be_at_another_path() {
    for ended in [true, false] {
        let mut c = all_of_it();
        let job = match ended {
            true => job_of(&bring(&mut c)),
            false => {
                assert!(killed(&mut c, Step::Written, 2));
                last_job(&c).job
            }
        };
        let old = c.p.f.card.clone();
        library_moves(&mut c, "Card 1");
        let decoy = old.join("R/nes/Only.nes");
        put(&old.join("R"), "nes/Only.nes", &noise(700), T);
        // Cut in the middle: what the journal says next is of the same files.
        set_copy_cut(Some((Step::Deleted, 0)));
        assert!(try_undo(&mut c, &job).is_err());
        set_copy_cut(None);
        if ended {
            // And it comes back to where it was.
            std::fs::remove_dir_all(&old).unwrap();
            std::fs::rename(&c.p.f.card, &old).unwrap();
            c.p.f.fake.unmount(&c.p.f.card);
            c.p.f.fake.mount(&old, "uuid:CARD");
            c.p.f.card = old;
        }
        let undone = undo(&mut c);
        all_gone(&mut c, &job, &undone, &format!("{ended}"));
        assert!(ended || decoy.is_file());
    }
}

/// The location is now a folder of another disk with the same things.
#[test]
fn a_copy_of_the_library_is_not_its_disk() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let (old, new) = (c.p.f.card.clone(), c.p.path("Copy"));
    copy_tree(&old, &new);
    std::fs::rename(&old, c.p.path("gone")).unwrap();
    c.p.f.fake.unmount(&old);
    c.p.f.fake.mount(&new, "uuid:copy");
    c.p.f
        .db
        .conn()
        .execute("UPDATE roots SET volume_id = 'uuid:copy'", [])
        .unwrap();
    let before = tree(&new);
    let undone = undo(&mut c);
    assert_eq!(undone.waits.len(), 3, "{undone:?}");
    assert!(tree(&new) == before && !is_undone(&c, &job));
}

/// What stays whole is of the user: older jobs do not wait for it.
#[test]
fn one_that_kept_a_game_lets_the_older_ones_go() {
    let mut c = with_more();
    let first = job_of(&bring(&mut c));
    put(&c.card(), "roms/nes/Second.nes", &noise(1720), T);
    bringing::look(&mut c);
    let second = job_of(&bring(&mut c));
    let (there, away) = (c.card().join("roms/nes/Second.nes"), c.p.path("Second.nes"));
    std::fs::rename(&there, &away).unwrap();

    // One that waits does stop them.
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    assert_eq!(try_undo(&mut c, &second).unwrap().waits.len(), 1);
    let refused = try_undo(&mut c, &first);
    assert!(
        matches!(refused, Err(DeviceError::LaterJobs { .. })),
        "{refused:?}"
    );
    plugged(&c, "away", "console");

    assert_eq!(try_undo(&mut c, &second).unwrap().kept.len(), 1);
    let undone = try_undo(&mut c, &first).unwrap();
    assert_eq!(undone.gone.len(), 16, "{undone:?}");
    assert!(is_undone(&c, &first) && !is_undone(&c, &second));
    // And it can still be undone, when the card has it again.
    std::fs::rename(&away, &there).unwrap();
    let undone = try_undo(&mut c, &second).unwrap();
    assert_eq!(undone.gone.len(), 1, "{undone:?}");
    assert!(is_undone(&c, &second));
}

/// An import that stopped goes on waiting when its undo could not look at
/// the card.
#[test]
fn an_undo_without_the_card_does_not_end_a_paused_import() {
    for deleted in [false, true] {
        let mut c = all_of_it();
        let want = bodies(&c.card());
        assert!(killed(&mut c, Step::Written, 3));
        let job = last_job(&c).job;
        if deleted {
            set_copy_cut(Some((Step::Deleted, 0)));
            assert!(try_undo(&mut c, &job).is_err());
            set_copy_cut(None);
        }
        std::fs::rename(c.card(), c.p.path("away")).unwrap();
        c.p.f.fake.unmount(&c.card());
        let before = bodies(&c.p.root());
        let undone = undo(&mut c);
        assert!(!undone.waits.is_empty(), "{undone:?}");
        assert!(bodies(&c.p.root()) == before);
        assert_eq!(status(&c, &job), ImportStatus::Paused);
        let paused = paused_job(&c.data(), &c.storage()).unwrap();
        assert_eq!(paused, Some(job.clone()));
        let whole = listed(&c);
        rescan_by_hand(&mut c);
        assert_eq!(listed(&c), whole);
        let halves = list_jobs(&c.data()).unwrap();
        assert!(!halves[0].complete);
        plugged(&c, "away", "other");
        let on = try_resume(&mut c, &job);
        if deleted {
            assert!(matches!(on, Err(DeviceError::WasUndoing { .. })), "{on:?}");
            let undone = undo(&mut c);
            all_gone(&mut c, &job, &undone, "after");
        } else {
            let on = on.unwrap();
            assert!(on.paused.is_none() && on.left.is_empty(), "{on:?}");
            assert!(bodies(&c.p.root()) == want);
            assert_eq!(listed(&c).len(), 3);
        }
    }
}

/// A folder that cannot be looked at is not one that went away.
#[cfg(unix)]
#[test]
fn what_cannot_be_looked_at_is_not_gone() {
    use std::os::unix::fs::PermissionsExt;
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    let before = own_files(&c.p.root());
    let rel = before.iter().find(|f| f.contains("/Disc")).unwrap();
    let dir = c.p.root().join(rel);
    let dir = dir.parent().unwrap();
    let mode = |m| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::symlink_metadata(c.p.root().join(rel)).is_ok() {
        mode(0o755);
        return; // Of root, nothing is locked.
    }
    let undone = try_undo(&mut c, &job);
    mode(0o755);
    let undone = undone.unwrap();
    assert!(!is_undone(&c, &job), "{undone:?}");
    assert!(undone.not_there.is_empty(), "{undone:?}");
    assert_eq!(undone.kept.len(), 1, "{undone:?}");
    assert!(c.p.root().join(rel).exists());
    let undone = undo(&mut c);
    all_gone(&mut c, &job, &undone, "when it can be looked at");
}

/// A stop before anything was deleted leaves the import as it was.
#[test]
fn an_undo_stopped_before_its_first_game_lets_the_import_go_on() {
    let mut c = all_of_it();
    let want = bodies(&c.card());
    assert!(killed(&mut c, Step::Written, 3));
    let job = last_job(&c).job;
    c.p.cancel.store(true, Ordering::Relaxed);
    let stopped = try_undo(&mut c, &job);
    c.p.cancel.store(false, Ordering::Relaxed);
    assert!(
        matches!(stopped, Err(DeviceError::Cancelled)),
        "{stopped:?}"
    );
    let on = try_resume(&mut c, &job).unwrap();
    assert!(on.paused.is_none() && on.left.is_empty(), "{on:?}");
    assert!(bodies(&c.p.root()) == want);

    // After a deletion, or the stop of an earlier undo, it does not.
    let mut c = all_of_it();
    assert!(killed(&mut c, Step::Written, 3));
    let job = last_job(&c).job;
    set_copy_cut(Some((Step::Deleted, 0)));
    assert!(try_undo(&mut c, &job).is_err());
    set_copy_cut(None);
    c.p.cancel.store(true, Ordering::Relaxed);
    assert!(try_undo(&mut c, &job).is_err());
    c.p.cancel.store(false, Ordering::Relaxed);
    let on = try_resume(&mut c, &job);
    assert!(matches!(on, Err(DeviceError::WasUndoing { .. })), "{on:?}");
}

/// The program died between the name and the closing line, and the import is
/// undone.
fn unfinished() -> (Copying, String, PathBuf) {
    let all: Vec<(String, Vec<u8>)> = (0..9)
        .map(|n| (format!("roms/nes/Game {n}.nes"), noise(700 + n)))
        .collect();
    let mut c = with(&[], &borrowed(&all));
    assert!(killed(&mut c, Step::Written, 0));
    let job = last_job(&c).job;
    forget_lines(&c, &job, 1);
    let to = c.p.root().join(&own_files(&c.p.root())[0]);
    (c, job, to)
}

#[test]
fn one_that_had_only_its_name_is_asked_about_too() {
    let (mut c, job, _) = unfinished();
    plugged(&c, "console", "other");
    let undone = undo(&mut c);
    all_gone(&mut c, &job, &undone, "elsewhere");

    // With the card away it waits, and the job is not closed.
    let (mut c, job, to) = unfinished();
    let body = std::fs::read(&to).unwrap();
    std::fs::rename(c.card(), c.p.path("away")).unwrap();
    c.p.f.fake.unmount(&c.card());
    // Another one at the old path, with the same file.
    let name = to.file_name().unwrap().to_owned();
    put(
        &c.card(),
        &format!("roms/nes/{}", name.to_str().unwrap()),
        &body,
        T,
    );
    c.p.f.fake.mount(&c.card(), "uuid:other");
    let undone = undo(&mut c);
    assert_eq!(undone.waits.len(), 1, "{undone:?}");
    assert!(std::fs::read(&to).unwrap() == body && !is_undone(&c, &job));
    assert!(!last_job(&c).complete);
    std::fs::remove_dir_all(c.card()).unwrap();
    plugged(&c, "away", "other");
    let undone = undo(&mut c);
    all_gone(&mut c, &job, &undone, "later");

    // The game left the card.
    let (mut c, job, to) = unfinished();
    let name = to.file_name().unwrap().to_owned();
    std::fs::remove_file(c.card().join("roms/nes").join(name)).unwrap();
    let undone = undo(&mut c);
    assert_eq!(undone.kept.len(), 1, "{undone:?}");
    assert_eq!(undone.kept[0].why, StaysHere::Unknown);
    assert!(std::fs::read(&to).unwrap() == body && !is_undone(&c, &job));
}

/// Nobody else works on that card while it looks, also when it is away.
#[test]
fn nothing_else_works_on_the_proof() {
    for away in [false, true] {
        let mut c = all_of_it();
        bring(&mut c);
        in_both(&mut c);
        if away {
            std::fs::rename(c.card(), c.p.path("away")).unwrap();
            c.p.f.fake.unmount(&c.card());
        }
        let (dir, storage) = (c.p.path("db"), c.storage());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let told = seen.clone();
        let w = at_each(move |step, _| {
            if step == Step::LookedAgain {
                let taken = StorageLease::take(&dir, &storage);
                let is = matches!(taken, Err(DeviceError::Working));
                told.lock().unwrap().push(is);
            }
            Act::Go
        });
        let undone = undo(&mut c);
        drop(w);
        assert_eq!(undone.gone.len(), 3, "{away} {undone:?}");
        let seen = seen.lock().unwrap();
        assert!(seen.len() > 3 && seen.iter().all(|s| *s), "{away} {seen:?}");
    }
}

/// The proof is looked at again right before.
#[test]
fn a_proof_that_goes_or_changes_keeps_the_game() {
    for what in ["gone", "changed", "card"] {
        let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
        let job = job_of(&bring(&mut c));
        let rel = own_files(&c.p.root())[0].clone();
        let second = in_both(&mut c).join(&rel);
        let proof = match what {
            "card" => c.card().join("roms/nes/Only.nes"),
            _ => {
                std::fs::rename(c.card(), c.p.path("away")).unwrap();
                c.p.f.fake.unmount(&c.card());
                second
            }
        };
        let w = once_at(Step::LookedAgain, 0, move |_| {
            match what {
                "changed" => std::fs::write(&proof, noise(701)).unwrap(),
                _ => std::fs::remove_file(&proof).unwrap(),
            }
            Act::Go
        });
        let undone = undo(&mut c);
        drop(w);
        assert!(undone.gone.is_empty(), "{what} {undone:?}");
        assert!(
            std::fs::read(c.p.root().join(&rel)).unwrap() == noise(700),
            "{what}"
        );
        assert!(!is_undone(&c, &job), "{what}");
    }
}

#[test]
fn a_removal_that_stopped_on_that_card_goes_first() {
    let mut there = removing::rest();
    there.push(("roms/snes/A.sfc".into(), noise(900)));
    let mut c = removing::with(&[("snes/A.sfc", noise(900))], &borrowed(&there));
    let job = job_of(&bring(&mut c));
    removing::look(&mut c);
    assert!(removing::cut(&mut c, Step::Deleted, 0));
    let before = bodies(&c.p.root());
    let refused = try_undo(&mut c, &job);
    assert!(
        matches!(&refused, Err(DeviceError::Busy { job: j }) if *j != job),
        "{refused:?}"
    );
    assert!(bodies(&c.p.root()) == before);
}

/// What was done after it over the same folder is undone before.
#[test]
fn later_jobs_go_first() {
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let first = job_of(&bring(&mut c));
    put(&c.card(), "roms/nes/Second.nes", &noise(720), T);
    bringing::look(&mut c);
    let second = job_of(&bring(&mut c));
    let before = bodies(&c.p.root());
    let refused = try_undo(&mut c, &first);
    assert!(
        matches!(&refused, Err(DeviceError::LaterJobs { jobs }) if *jobs == [second.clone()]),
        "{refused:?}"
    );
    assert!(bodies(&c.p.root()) == before);
    for job in [&second, &first] {
        let undone = try_undo(&mut c, job).unwrap();
        assert!(undone.kept.is_empty() && undone.waits.is_empty());
    }
    all_gone(&mut c, &first, &BringUndo::default(), "both");

    // Covers that were filled.
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let first = job_of(&bring(&mut c));
    let mut fill = coverly_core::write::Writer::begin(&c.p.root(), &c.data()).unwrap();
    let cover = c.p.root().join("Only.png");
    fill.create_new_file(&cover, &noise(9), None).unwrap();
    fill.finish().unwrap();
    let refused = try_undo(&mut c, &first);
    assert!(
        matches!(&refused, Err(DeviceError::LaterJobs { .. })),
        "{refused:?}"
    );
}

#[test]
fn each_location_is_undone_with_the_others() {
    let mut c = with(
        &[],
        &[
            ("roms/nes/Only.nes", noise(700)),
            ("roms/snes/Other.sfc", noise(900)),
        ],
    );
    let (root, path) = second_location(&mut c, "Second");
    (c.p.f.db).set_rule("snes", &root).unwrap();
    let report = bring(&mut c);
    let job = report.legs[0].job.clone().unwrap();
    // The disk of one of them is away: that one waits.
    std::fs::rename(c.p.path("Second"), c.p.path("SecondAway")).unwrap();
    c.p.f.fake.unmount(&c.p.path("Second"));
    let undone = try_undo(&mut c, &job).unwrap();
    assert_eq!(
        (undone.gone.len(), undone.waits.len()),
        (1, 1),
        "{undone:?}"
    );
    assert!(own_files(&c.p.root()).is_empty());
    assert!(!path.exists());
    std::fs::rename(c.p.path("SecondAway"), c.p.path("Second")).unwrap();
    c.p.f.fake.mount(&c.p.path("Second"), "uuid:Second");
    let left = last_waiting(&c);
    let undone = try_undo(&mut c, &left).unwrap();
    assert_eq!(undone.gone.len(), 1, "{undone:?}");
    assert!(own_files(&path).is_empty());
    assert!(list_jobs(&c.data()).unwrap().iter().all(|j| j.undone));
}

fn last_waiting(c: &Copying) -> String {
    let jobs = list_jobs(&c.data()).unwrap();
    let mut left = jobs.iter().filter(|j| !j.undone);
    let one = left.next().unwrap().job.clone();
    assert!(left.next().is_none());
    one
}

#[test]
fn what_is_not_at_its_place_is_not_told_as_gone() {
    let mut c = all_of_it();
    let only = places(&plan(&c))["roms/nes/Only.nes"].clone();
    let job = job_of(&bring(&mut c));
    let (from, to) = (c.p.root().join(&only), c.p.root().join("Mine.nes"));
    std::fs::rename(&from, &to).unwrap();
    let undone = undo(&mut c);
    assert_eq!(undone.gone.len(), 2, "{undone:?}");
    assert_eq!(undone.not_there, [from], "{undone:?}");
    assert!(std::fs::read(&to).unwrap() == noise(700));
    assert!(is_undone(&c, &job));
}

#[test]
fn one_that_stopped_is_undone_whole() {
    for n in 0..5 {
        let mut c = all_of_it();
        let report = pulled(&mut c, Step::Written, n);
        assert!(report.paused.is_some());
        let job = job_of(&report);
        plugged(&c, "away", "other");
        let undone = undo(&mut c);
        all_gone(&mut c, &job, &undone, &format!("{n}"));
    }
}

#[test]
fn a_stop_and_a_full_computer_leave_it_to_be_undone() {
    let mut c = all_of_it();
    let job = job_of(&bring(&mut c));
    for n in 0..3 {
        let full = journal_full_after(n);
        let done = try_undo(&mut c, &job);
        drop(full);
        assert!(done.is_err(), "{n} {done:?}");
        assert!(!is_undone(&c, &job), "{n}");
        assert_ne!(status(&c, &job), ImportStatus::Applying, "{n}");
    }
    let cancel: *const _ = &c.p.cancel;
    let w = once_at(Step::Deleted, 1, move |_| {
        // It lives as long as `c`, which is there until after the call.
        unsafe { &*cancel }.store(true, Ordering::Relaxed);
        Act::Go
    });
    let done = try_undo(&mut c, &job);
    drop(w);
    assert!(matches!(done, Err(DeviceError::Cancelled)), "{done:?}");
    // It is neither gone on with nor forgotten, and the rest waits for it.
    assert_eq!(
        paused_job(&c.data(), &c.storage()).unwrap(),
        Some(job.clone())
    );
    c.p.cancel.store(false, Ordering::Relaxed);
    let again = try_resume(&mut c, &job);
    assert!(
        matches!(again, Err(DeviceError::WasUndoing { .. })),
        "{again:?}"
    );
    let undone = undo(&mut c);
    all_gone(&mut c, &job, &undone, "after all");
}

/// Of several lists: nothing that it did not bring is touched.
#[test]
fn what_was_in_the_library_is_not_touched() {
    let mut c = with(
        &[("nes/Mine.nes", noise(300)), ("snes/Old.sfc", noise(400))],
        &[("roms/nes/Only.nes", noise(700))],
    );
    let before: HashSet<Vec<u8>> = bodies(&c.p.root()).into_iter().collect();
    bring(&mut c);
    undo(&mut c);
    let after: HashSet<Vec<u8>> = bodies(&c.p.root()).into_iter().collect();
    assert!(before == after);
    assert!(try_undo(&mut c, "20270101T000000Z-0000-0000").is_err());
}

/// The duplicates of the library wait for it.
#[test]
fn duplicates_wait_for_an_undo() {
    let mut c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let job = job_of(&bring(&mut c));
    let import = c.p.f.db.import_by_job(&job).unwrap().unwrap().id;
    c.p.f.db.no_import_runs().unwrap();
    let lease = c.p.f.db.reclaim_import(&import).unwrap();
    let refused = c.p.f.db.no_import_runs();
    assert!(
        matches!(refused, Err(LibraryDbError::ImportRunning)),
        "{refused:?}"
    );
    // One that died does not stop them.
    drop(lease);
    c.p.f.db.no_import_runs().unwrap();
}
