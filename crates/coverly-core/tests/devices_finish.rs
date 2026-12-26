//! The end of a job: the second look, the read of what it touched and the
//! card's own file (devices spec V32, V46).

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use copying::{at_each, borrowed, each_kind, once_at, small, spoil, Copying};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::card_format::CardId;
use coverly_core::devices::card_store::{read_copies, CardFileError, DiskCard};
use coverly_core::devices::copy::{Act, Step};
use coverly_core::devices::finish::{finish_job, look_again, FinishEnv, Finished, SecondLook};
use coverly_core::devices::journal::DeviceJob;
use coverly_core::devices::read::{read_touched, ReadEnv};
use coverly_core::devices::undo::undo_copy;
use coverly_core::devices::view::Status;
use devices_fx::{noise, put, T};

fn with_env<R>(
    c: &mut Copying,
    f: impl FnOnce(&mut coverly_core::library::LibraryDb, &FinishEnv) -> R,
) -> R {
    let (roots, data, library_dir) = (c.roots(), c.data(), c.p.path("db"));
    let env = FinishEnv {
        read: ReadEnv {
            resolver: &c.p.f.fake,
            systems: &c.p.systems,
            answers: &c.p.answers,
            cancel: &c.p.cancel,
        },
        forbidden: &c.forbidden,
        dats: &NoDats,
        seed: 1,
        library_dir: &library_dir,
        data_dir: &data,
        roots: &roots,
    };
    f(&mut c.p.f.db, &env)
}

fn finish(c: &mut Copying, job: &DeviceJob) -> Finished {
    let storage = c.storage();
    with_env(c, |db, env| finish_job(db, &storage, job, env).unwrap())
}

fn again(c: &mut Copying) -> Option<SecondLook> {
    let storage = c.storage();
    with_env(c, |db, env| look_again(db, &storage, env).unwrap())
}

fn stock() -> Vec<(String, Vec<u8>)> {
    (0..40)
        .map(|i| (format!("roms/gba/Stock {i:02}.gba"), noise(300 + i)))
        .collect()
}

/// A card with games of its own and Coverly's file, that is known by itself.
fn known(own: &[copying::File]) -> Copying {
    let stock = stock();
    let mut c = Copying::new(own, &borrowed(&stock));
    c.leave();
    c.give_card_file();
    c
}

#[test]
fn only_the_touched_folders_are_listed() {
    let mut c = known(&[("snes/A.sfc", noise(900))]);
    // These would be seen by a read of all of it.
    put(&c.card(), "roms/gba/New.gba", &noise(70), T);
    std::fs::remove_file(c.card().join("roms/gba/Stock 03.gba")).unwrap();
    c.copy();
    let (storage, job) = (c.storage(), c.job());
    let to = job.planned[0].files[0].to.clone();
    let read = with_env(&mut c, |db, env| {
        read_touched(db, &storage, &[&to], &env.read).unwrap()
    });
    let found: Vec<&str> = read.games.iter().map(|g| &*g.game.rel_path).collect();
    assert_eq!(found, [to]);
    assert!(finish(&mut c, &job).read);
    let count = |c: &Copying, what: &str| {
        c.count(&format!("SELECT count(*) FROM device_games WHERE {what}"))
    };
    assert_eq!(count(&c, "missing_since IS NULL"), 41);
    assert_eq!(count(&c, "missing_since IS NOT NULL"), 0);
    // The sample is still of all of the card.
    let sample = c.p.f.db.device_storage(&storage).unwrap().sample;
    assert!(sample.len() >= 20, "{}", sample.len());
}

#[test]
fn the_new_games_are_up_to_date_after_the_job() {
    let mut c = known(&each_kind());
    assert_eq!(c.copy().done.len(), 3);
    let job = c.job();
    let done = finish(&mut c, &job);
    let want = Finished {
        look: SecondLook::Good,
        read: true,
        card_file: None,
    };
    assert_eq!(done, want);
    let d = c.p.f.db.device(&c.d.id).unwrap();
    let rows = c.p.rows(&d).rows;
    let of = |status: Status| rows.iter().filter(|r| r.status == status).count();
    assert_eq!(of(Status::Same), 3, "{rows:#?}");
    assert!(c.plan().games.is_empty());
}

/// And nothing is «Lo quitaste» after an undo, whatever was read before.
#[test]
fn after_an_undo_they_are_to_be_copied_again() {
    let few = stock();
    let mut c = Copying::new(&each_kind(), &borrowed(&few[..20]));
    c.leave();
    c.give_card_file();
    c.copy();
    let job = c.job();
    finish(&mut c, &job);
    let leave = c.leave();
    let undone = c.with(|db, env| undo_copy(db, leave, &job.job, false, env).unwrap());
    assert_eq!(undone.undone.len(), 3);
    assert!(finish(&mut c, &job).read);
    let d = c.d.clone();
    c.p.read(&d);
    assert_eq!(c.count("SELECT count(*) FROM device_held"), 0);
    assert_eq!(c.plan().games.len(), 3);
    // The card is still known by itself.
    c.proven_leave().unwrap();
}

#[test]
fn the_second_look_finds_a_card_that_keeps_nothing() {
    // Small files whole, and pieces of a big one.
    let big = noise((13 << 20) + 77);
    let mut own = small(3);
    own.push(("snes/Big.sfc".into(), big));
    for name in ["Game 001.sfc", "Big.sfc"] {
        let mut c = known(&borrowed(&own));
        assert_eq!(c.copy().done.len(), 4);
        let job = c.job();
        assert_eq!(finish(&mut c, &job).look, SecondLook::Good);
        spoil(&c.card().join("roms/snes").join(name));
        assert_eq!(again(&mut c), Some(SecondLook::Bad), "{name}");
        // Then its games are no longer checked.
        assert_eq!(
            c.count("SELECT count(*) FROM device_left WHERE verified = 1"),
            0
        );
        assert_eq!(c.count("SELECT count(*) FROM device_left"), 4);
        // Once for each job.
        assert_eq!(again(&mut c), None);
    }
}

#[test]
fn what_the_user_removed_is_no_fault_of_the_card() {
    let mut c = known(&borrowed(&small(3)));
    c.copy();
    let job = c.job();
    finish(&mut c, &job);
    std::fs::remove_file(c.card().join("roms/snes/Game 001.sfc")).unwrap();
    assert_eq!(again(&mut c), Some(SecondLook::Good));
}

/// The names in the index of the card, in either of its copies.
fn told(card: &std::path::Path, id: &str) -> BTreeSet<String> {
    let id = CardId::parse(id).unwrap();
    let mut out = BTreeSet::new();
    // Each copy alone, as if the other were damaged.
    let tmp = tempfile::tempdir().unwrap();
    for skip in ["index-a", "index-b"] {
        let one = tmp.path().join(skip);
        devices_fx::copy_tree(&card.join(".coverly"), &one.join(".coverly"));
        for e in std::fs::read_dir(one.join(".coverly")).unwrap() {
            let path = e.unwrap().path();
            if path.file_name().unwrap().to_string_lossy().contains(skip) {
                std::fs::remove_file(path).unwrap();
            }
        }
        let copies = read_copies(&DiskCard::to_read(&one), Some(&id), i64::MAX / 2);
        out.extend(
            copies
                .newest
                .into_iter()
                .flat_map(|(_, i)| i.files)
                .map(|f| f.path),
        );
    }
    out
}

#[test]
fn the_index_never_names_a_file_being_written() {
    let mut c = known(&each_kind());
    c.copy();
    let job = c.job();
    finish(&mut c, &job);
    let id =
        c.p.f
            .db
            .device_storage(&c.storage())
            .unwrap()
            .card_id
            .unwrap();
    let files: Vec<String> = (job.planned.iter().flat_map(|g| &g.files))
        .map(|f| f.to.clone())
        .collect();
    assert!(files.iter().any(|f| told(&c.card(), &id).contains(f)));
    // The user takes them out with something else, and copies them again.
    for f in &files {
        std::fs::remove_file(c.card().join(f)).unwrap();
    }
    std::fs::remove_dir_all(c.card().join("roms/ps3/Game.ps3")).unwrap();
    let sql = "DELETE FROM device_games WHERE rel_path NOT LIKE '%Stock%'";
    c.p.f.db.conn().execute(sql, []).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let looked = Rc::new(Cell::new(0));
    let (card, seen, its, of) = (c.card(), looked.clone(), id.clone(), files.clone());
    let _w = at_each(move |step, _| {
        if step == Step::Opened {
            let told = told(&card, &its);
            assert!(told.iter().any(|t| t.contains("Stock")));
            assert!(of.iter().all(|f| !told.contains(f)), "{told:?}");
            seen.set(seen.get() + 1);
        }
        Act::Go
    });
    assert_eq!(c.copy().done.len(), 3);
    assert_eq!(looked.get(), 3);
}

#[test]
fn a_card_file_that_fails_is_a_notice() {
    let mut c = known(&borrowed(&small(2)));
    c.copy();
    std::fs::remove_dir_all(c.card().join(".coverly")).unwrap();
    let job = c.job();
    let done = finish(&mut c, &job);
    assert_eq!(done.card_file, Some(CardFileError::Gone));
    assert!(done.read && done.look == SecondLook::Good);
}

/// Also when it stopped: the table says what is there.
#[test]
fn a_job_that_stopped_is_read_too() {
    let mut c = known(&borrowed(&small(4)));
    let w = once_at(Step::Part, 2, |_| {
        Act::Fail(std::io::ErrorKind::ReadOnlyFilesystem.into())
    });
    assert_eq!(c.copy().done.len(), 2);
    drop(w);
    let job = c.job();
    assert!(finish(&mut c, &job).read);
    assert_eq!(c.plan().games.len(), 2);
}

/// The first cover of muOS makes a folder at the root of a card that nothing
/// but the user's answer tells: it is the same card, as Coverly left it.
#[test]
fn a_new_folder_at_the_root_does_not_undo_the_answer() {
    let own = [
        ("gba/A.gba", noise(900)),
        ("gba/.media/A.png", copying::png(60, 60)),
    ];
    let mut c = Copying::of("muos", "ROMS", &own, &[]);
    assert_eq!(c.copy().pictures.len(), 1);
    assert!(c.card().join("MUOS").is_dir());
    let job = c.job();
    assert_eq!(finish(&mut c, &job).look, SecondLook::Good);
    let leave = c.leave();
    c.with(|db, env| undo_copy(db, leave, &job.job, false, env))
        .unwrap();
    assert!(!c.card().join("MUOS").exists());
    finish(&mut c, &job);
}

/// What the user changes there by hand is asked about, as before.
#[test]
fn a_folder_of_the_user_still_asks() {
    let own = [("gba/A.gba", noise(900))];
    let mut c = Copying::of("muos", "ROMS", &own, &[]);
    std::fs::create_dir(c.card().join("Mine")).unwrap();
    assert!(c.try_leave().is_err());
}
