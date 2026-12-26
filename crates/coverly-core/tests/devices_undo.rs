//! Undoing a copy to a card: only what is still the same, and only while the
//! library has it (devices spec V8, V34).

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use copying::{
    borrowed, bytes, each_kind, files_of, folder_game, once_at, small, spoil, Copying, File,
};
use coverly_core::devices::choice::take_all;
use coverly_core::devices::copy::{set_copy_cut, Act, CopyReport, Paused, Step};
use coverly_core::devices::journal::{device_job, paused_job, GameState};
use coverly_core::devices::plan::DevicePlan;
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{close_job, undo_copy, DeviceUndo};
use coverly_core::devices::DeviceError;
use coverly_core::write::list_jobs;
use devices_fx::{copy_tree, noise, put, tree, zip_of, T};
use rusqlite::params;

fn undo_as(
    c: &mut Copying,
    job: &str,
    yes: bool,
    only_what_matches: bool,
) -> Result<DeviceUndo, DeviceError> {
    let leave = match yes {
        true => c.try_leave()?,
        false => c.proven_leave()?,
    };
    c.with(|db, env| undo_copy(db, leave, job, only_what_matches, env))
}

fn undo(c: &mut Copying) -> DeviceUndo {
    let job = c.job_id();
    undo_as(c, &job, true, false).unwrap()
}

fn resume(c: &mut Copying) -> CopyReport {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_copy(db, leave, &job, env).unwrap())
}

fn is_undone(c: &Copying, job: &str) -> bool {
    let jobs = list_jobs(&c.data()).unwrap();
    jobs.iter().any(|j| j.job == job && j.undone)
}

fn there() -> Vec<File<'static>> {
    vec![
        ("roms/snes/Mine.sfc", noise(9)),
        ("roms/snes/Mine.srm", noise(19)),
        ("prod.keys", noise(29)),
    ]
}

/// One game of one file, copied.
fn one() -> (Copying, PathBuf) {
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &there());
    c.copy();
    let path = c.card().join("roms/snes/A.sfc");
    assert!(path.is_file());
    (c, path)
}

#[test]
fn the_card_is_byte_for_byte_as_before() {
    let mut c = Copying::new(&each_kind(), &there());
    let (before, files) = (bytes(&c), files_of(&c.card()));
    let library = tree(&c.p.root());
    c.copy();
    let job = c.job_id();
    assert_ne!(bytes(&c), before);
    let undone = undo(&mut c);
    assert_eq!(undone.undone.len(), 3, "{undone:?}");
    assert_eq!(bytes(&c), before);
    assert_eq!(files_of(&c.card()), files);
    assert_eq!(tree(&c.p.root()), library);
    assert!(is_undone(&c, &job));
    assert_eq!(c.count("SELECT count(*) FROM device_left"), 0);
}

/// Somebody put another file with that name, size and date.
#[test]
fn a_twin_of_the_same_size_and_date_stays() {
    let (mut c, path) = one();
    spoil(&path);
    let before = files_of(&c.card());
    let undone = undo(&mut c);
    assert_eq!((undone.changed.len(), undone.undone.len()), (1, 0));
    assert_eq!(files_of(&c.card()), before);
    assert_eq!(c.count("SELECT count(*) FROM device_left"), 1);
}

/// FAT keeps local time: a console or a change of hour moves it.
#[test]
fn a_date_moved_an_hour_still_goes() {
    let (mut c, path) = one();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    let date = path.metadata().unwrap().modified().unwrap();
    (file.set_modified(date + std::time::Duration::from_secs(3600))).unwrap();
    drop(file);
    assert_eq!(undo(&mut c).undone.len(), 1);
    assert!(!path.exists());
}

#[test]
fn one_changed_file_keeps_its_whole_game() {
    for of in [
        "roms/psx/Disc (Track 2).bin",
        "roms/ps3/Game.ps3/PS3_DISC.SFB",
    ] {
        let mut c = Copying::new(&each_kind(), &there());
        c.copy();
        spoil(&c.card().join(of));
        let system = of.split('/').nth(1).unwrap();
        let its = |c: &Copying| {
            let mut files = files_of(&c.card());
            files.retain(|n, _| n.contains(system));
            files
        };
        let before = its(&c);
        let undone = undo(&mut c);
        assert_eq!((undone.changed.len(), undone.undone.len()), (1, 2));
        assert_eq!(its(&c), before);
    }
}

#[test]
fn a_save_in_the_folder_stays() {
    let mut c = Copying::new(&each_kind(), &there());
    c.copy();
    let saves = ["roms/ps3/Game.ps3/save.dat", "roms/psx/Disc.srm"];
    for save in saves {
        put(&c.card(), save, b"mine", T);
    }
    assert_eq!(undo(&mut c).undone.len(), 3);
    let mut left: Vec<String> = files_of(&c.card()).into_keys().collect();
    left.retain(|n| !there().iter().any(|(t, _)| t == n));
    assert_eq!(left, saves);
    assert!(!c.card().join("roms/ps3/Game.ps3/PS3_GAME").exists());
}

#[test]
fn the_only_copy_stays() {
    let (mut c, path) = one();
    let own = c.p.root().join("snes/A.sfc");
    std::fs::remove_file(&own).unwrap();
    let undone = undo(&mut c);
    assert_eq!((undone.only_copy.len(), undone.undone.len()), (1, 0));
    assert!(path.is_file());
    // Its bytes count, not its name.
    put(&c.p.root(), "snes/A.sfc", &noise(900)[1..], T);
    assert_eq!(undo(&mut c).only_copy.len(), 1);
    put(&c.p.root(), "snes/A.sfc", &noise(900), T);
    spoil(&own);
    assert_eq!(undo(&mut c).only_copy.len(), 1);
    assert!(path.is_file());
    put(&c.p.root(), "snes/A.sfc", &noise(900), T);
    assert_eq!(undo(&mut c).undone.len(), 1);
}

/// One disc is nowhere else: the others would be of no use without it.
#[test]
fn the_only_copy_of_a_track_keeps_its_whole_game() {
    let mut c = Copying::new(&each_kind()[3..], &[]);
    c.copy();
    std::fs::remove_file(c.p.root().join("psx/Disc (Track 2).bin")).unwrap();
    let undone = undo(&mut c);
    assert_eq!((undone.only_copy.len(), undone.undone.len()), (1, 1));
    let discs = files_of(&c.card()).into_keys();
    assert_eq!(discs.filter(|n| n.contains("Disc")).count(), 3);
}

/// Puts the file `from` of the library at `to` of the location `root`, as
/// Organizar does.
fn move_in_library(c: &Copying, from: &str, (root, base): (&str, &Path), to: &str) {
    let to_path = base.join(to);
    std::fs::create_dir_all(to_path.parent().unwrap()).unwrap();
    std::fs::rename(c.p.root().join(from), to_path).unwrap();
    let n = (c.p.f.db.conn())
        .execute(
            "UPDATE files SET root_id = ?1, rel_path = ?2, crc32 = NULL WHERE rel_path = ?3",
            params![root, to, from],
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn a_game_that_organize_renamed_is_found() {
    let (mut c, _) = one();
    let root = c.p.f.root.clone();
    let base = c.p.root();
    move_in_library(&c, "snes/A.sfc", (&root, &base), "snes/sub/Alpha (USA).sfc");
    assert_eq!(undo(&mut c).undone.len(), 1);
}

/// Another location of the library, at `name`.
fn second_root(c: &mut Copying, name: &str) -> (String, PathBuf) {
    let base = c.p.path(name);
    std::fs::create_dir_all(&base).unwrap();
    c.p.f.fake.mount(&base, "uuid:second");
    let columns = other_columns(c);
    let id = "11111111-1111-4111-8111-111111111111".to_string();
    let sql = format!(
        "INSERT INTO roots ({columns}, id, volume_id, position)
         SELECT {columns}, ?2, 'uuid:second', 7 FROM roots WHERE id = ?1"
    );
    c.p.f
        .db
        .conn()
        .execute(&sql, params![c.p.f.root, id])
        .unwrap();
    (id, base)
}

fn other_columns(c: &Copying) -> String {
    let mut q = (c.p.f.db.conn())
        .prepare(
            "SELECT name FROM pragma_table_info('roots') WHERE name NOT IN ('id', 'volume_id', 'position')",
        )
        .unwrap();
    let names = q.query_map([], |r| r.get::<_, String>(0)).unwrap();
    names.map(Result::unwrap).collect::<Vec<_>>().join(", ")
}

#[test]
fn a_game_moved_to_another_disk_is_found() {
    let (mut c, path) = one();
    let (id, base) = second_root(&mut c, "second");
    move_in_library(&c, "snes/A.sfc", (&id, &base), "Super Nintendo/A.sfc");
    // That disk is not connected.
    let undone = undo(&mut c);
    assert_eq!((undone.waiting.len(), undone.only_copy.len()), (1, 0));
    assert!(path.is_file());
    c.more_roots.insert(id, base);
    assert_eq!(undo(&mut c).undone.len(), 1);
}

#[test]
fn one_that_was_extracted_is_found() {
    let zip = zip_of("A.sfc", &noise(900));
    let mut c = Copying::new(&[("snes/A.zip", zip)], &[]);
    c.copy();
    let of_zip = "UPDATE files SET rel_path = 'snes/A.sfc', size = 900, crc32 = NULL";
    c.p.f.db.conn().execute(of_zip, []).unwrap();
    std::fs::remove_file(c.p.root().join("snes/A.zip")).unwrap();
    put(&c.p.root(), "snes/A.sfc", &noise(901)[1..], T);
    assert_eq!(undo(&mut c).only_copy.len(), 1);
    put(&c.p.root(), "snes/A.sfc", &noise(900), T);
    assert_eq!(undo(&mut c).undone.len(), 1);
}

#[test]
fn one_that_is_in_an_archive_now_is_found() {
    let (mut c, _) = one();
    std::fs::remove_file(c.p.root().join("snes/A.sfc")).unwrap();
    put(&c.p.root(), "snes/A.zip", &zip_of("A.sfc", &noise(900)), T);
    let to_zip = "UPDATE files SET rel_path = 'snes/A.zip', size = 1, crc32 = NULL";
    c.p.f.db.conn().execute(to_zip, []).unwrap();
    assert_eq!(undo(&mut c).undone.len(), 1);
}

#[test]
fn a_game_that_the_library_forgot_is_found_by_its_place_or_its_checksum() {
    let (mut c, _) = one();
    c.p.f.db.conn().execute("DELETE FROM games", []).unwrap();
    assert_eq!(undo(&mut c).undone.len(), 1);
}

/// A folder of the library that leads to the card is the same file.
#[cfg(unix)]
#[test]
fn a_library_that_leads_to_the_card_has_nothing() {
    let (mut c, path) = one();
    let own = c.p.root().join("snes");
    std::fs::remove_dir_all(&own).unwrap();
    std::os::unix::fs::symlink(c.card().join("roms/snes"), &own).unwrap();
    assert_eq!(undo(&mut c).only_copy.len(), 1);
    assert!(path.is_file());
}

#[test]
fn a_library_disk_that_is_away_waits() {
    let (mut c, path) = one();
    let (root, away) = (c.p.root(), c.p.path("away"));
    std::fs::rename(&root, &away).unwrap();
    let undone = undo(&mut c);
    assert_eq!((undone.waiting.len(), undone.undone.len()), (1, 0));
    assert!(path.is_file());
    std::fs::rename(&away, &root).unwrap();
    assert_eq!(undo(&mut c).undone.len(), 1);
}

fn stock() -> Vec<(String, Vec<u8>)> {
    (0..20)
        .map(|i| (format!("roms/gba/Stock {i:02}.gba"), noise(300 + i)))
        .collect()
}

/// From before the job, with and without Coverly's own file on it.
#[test]
fn a_clone_with_and_without_its_file_is_refused() {
    for with_file in [true, false] {
        let stock = stock();
        let mut c = Copying::new(&borrowed(&small(7)), &borrowed(&stock));
        c.leave();
        c.give_card_file();
        let (card, twin, away) = (c.card(), c.p.path("twin"), c.p.path("away"));
        copy_tree(&card, &twin);
        if !with_file {
            std::fs::remove_dir_all(twin.join(".coverly")).unwrap();
        }
        c.copy();
        std::fs::rename(&card, &away).unwrap();
        std::fs::rename(&twin, &card).unwrap();
        let before = tree(&card);
        let job = c.job_id();
        for yes in [true, false] {
            let refused = undo_as(&mut c, &job, yes, false);
            match yes || with_file {
                true => assert!(
                    matches!(refused, Err(DeviceError::NotDoneHere { there: 0, of: 7 })),
                    "{refused:?}"
                ),
                false => assert!(matches!(refused, Err(DeviceError::AskAgain))),
            }
        }
        // Only what matches: there is nothing.
        let gone = undo_as(&mut c, &job, true, true).unwrap();
        assert_eq!((gone.gone.len(), gone.undone.len()), (7, 0));
        assert_eq!(tree(&card), before);
    }
}

#[test]
fn a_cut_at_each_step_then_again() {
    let start = bytes(&Copying::new(&each_kind(), &there()));
    // Of the copy, and then of the undo.
    for copied in [
        Step::Opened,
        Step::Part,
        Step::Ready,
        Step::Named,
        Step::Stored,
    ] {
        for n in 0..3 {
            for (step, m) in [(Step::Deleted, 0), (Step::Deleted, 2), (Step::Done, 0)] {
                let mut c = Copying::new(&each_kind(), &there());
                assert!(c.cut(copied, n));
                let job = c.job_id();
                set_copy_cut(Some((step, m)));
                let first = undo_as(&mut c, &job, true, false);
                set_copy_cut(None);
                if first.is_err() {
                    let again = undo_as(&mut c, &job, true, false).unwrap();
                    assert!(again.paused.is_none() && again.changed.is_empty());
                }
                assert_eq!(bytes(&c), start, "{copied:?} {n} {step:?} {m}");
                assert!(is_undone(&c, &job));
                assert_eq!(c.count("SELECT count(*) FROM device_left"), 0);
            }
        }
    }
}

/// The name that a file waits with to be deleted.
#[test]
fn one_set_aside_by_a_cut_gets_its_name_again() {
    for by_undo in [true, false] {
        let mut c = Copying::new(&borrowed(&small(3)), &there());
        assert!(c.cut(Step::Opened, 2));
        let job = c.job_id();
        let first = c.job().games[0].open.clone().unwrap().files[0].to.clone();
        let path = c.card().join(first);
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let aside = path.with_file_name(format!(".coverly-{job}-aside-{name}"));
        std::fs::rename(&path, &aside).unwrap();
        match by_undo {
            true => assert_eq!(undo(&mut c).undone.len(), 2),
            false => assert_eq!(resume(&mut c).done.len(), 3),
        }
        assert!(!aside.exists());
        assert_eq!(path.exists(), !by_undo);
    }
}

#[test]
fn the_card_leaves_while_undoing() {
    let mut c = Copying::new(&borrowed(&small(4)), &there());
    let start = bytes(&c);
    c.copy();
    let (card, away) = (c.card(), c.p.path("away"));
    let w = {
        let (card, away) = (card.clone(), away.clone());
        once_at(Step::Deleted, 1, move |_| {
            std::fs::rename(&card, &away).unwrap();
            std::fs::create_dir(&card).unwrap();
            Act::Fail(ErrorKind::NotFound.into())
        })
    };
    let undone = undo(&mut c);
    drop(w);
    assert_eq!(undone.paused, Some(Paused::Card));
    assert_eq!(undone.undone.len(), 1);
    assert_eq!(tree(&card).len(), 1);
    std::fs::remove_dir(&card).unwrap();
    std::fs::rename(&away, &card).unwrap();
    let undone = undo(&mut c);
    assert!(undone.paused.is_none() && undone.changed.is_empty());
    assert_eq!(bytes(&c), start);
}

#[test]
fn an_undone_game_is_not_held() {
    let stock = stock();
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &borrowed(&stock));
    c.copy();
    let d = c.d.clone();
    c.p.read(&d);
    undo(&mut c);
    c.p.read(&d);
    c.p.read(&d);
    assert_eq!(c.count("SELECT count(*) FROM device_held"), 0);
    let plan: DevicePlan = c.plan();
    assert_eq!(plan.games.len(), 1);
}

#[test]
fn what_a_later_job_copied_again_is_not_of_the_first() {
    let (mut c, path) = one();
    let first = c.job_id();
    std::fs::remove_file(&path).unwrap();
    let d = c.d.clone();
    c.p.read(&d);
    c.p.f
        .db
        .conn()
        .execute("DELETE FROM device_held", [])
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert_eq!(c.copy().done.len(), 1);
    assert_ne!(c.job_id(), first);
    let undone = undo_as(&mut c, &first, true, false).unwrap();
    assert_eq!((undone.gone.len(), undone.undone.len()), (1, 0));
    assert!(path.is_file());
}

#[test]
fn done_with_it_closes_the_job() {
    let mut c = Copying::new(&borrowed(&small(4)), &there());
    assert!(c.cut(Step::Part, 2));
    let (job, storage) = (c.job_id(), c.storage());
    let paused = |c: &Copying| paused_job(&c.data(), &storage).unwrap();
    assert_eq!(paused(&c).as_deref(), Some(&*job));
    // Also with the card away.
    let (card, away) = (c.card(), c.p.path("away"));
    std::fs::rename(&card, &away).unwrap();
    let before = tree(&away);
    close_job(&c.p.path("db"), &c.data(), &job).unwrap();
    close_job(&c.p.path("db"), &c.data(), &job).unwrap();
    assert_eq!(tree(&away), before);
    assert_eq!(paused(&c), None);
    std::fs::rename(&away, &card).unwrap();
    // It can still be undone, with its temporary files.
    let read = device_job(&c.data(), &job).unwrap();
    assert_eq!(read.games.last().unwrap().state, GameState::Open);
    assert_eq!(undo(&mut c).undone.len(), 2);
    assert_eq!(files_of(&c.card()).len(), 3);
    assert!(is_undone(&c, &job));
}

#[test]
fn a_job_with_no_file_left_can_be_undone() {
    for step in [Step::Opened, Step::Part] {
        let mut c = Copying::new(&borrowed(&small(2)), &there());
        let start = bytes(&c);
        assert!(c.cut(step, 0));
        let undone = undo(&mut c);
        assert!(undone.undone.is_empty() && undone.paused.is_none());
        assert_eq!(bytes(&c), start);
        assert!(is_undone(&c, &undone.job));
    }
}

/// The device was forgotten, and the same card was added again.
#[test]
fn a_forgotten_device_added_again_can_undo() {
    let (mut c, path) = one();
    let job = c.job_id();
    c.p.f.db.forget_device(&c.d.id).unwrap();
    c.p.f.fake.unmount(&c.card());
    c.d = c.p.add("console");
    let d = c.d.clone();
    c.p.read(&d);
    assert_eq!(undo_as(&mut c, &job, true, false).unwrap().undone.len(), 1);
    assert!(!path.exists());
}

#[test]
fn a_folder_game_goes_whole() {
    let mut c = Copying::new(&folder_game(), &there());
    let start = bytes(&c);
    c.copy();
    assert_eq!(undo(&mut c).undone.len(), 1);
    assert_eq!(bytes(&c), start);
}

/// «Continuar» would copy again what the user is taking out.
#[test]
fn an_undo_that_stopped_is_not_copied_again() {
    let mut c = Copying::new(&each_kind(), &there());
    let start = bytes(&c);
    assert!(c.cut(Step::Opened, 2));
    let job = c.job_id();
    set_copy_cut(Some((Step::Deleted, 1)));
    undo_as(&mut c, &job, true, false).unwrap_err();
    set_copy_cut(None);
    let before = bytes(&c);
    let leave = c.leave();
    let on = c.with(|db, env| resume_copy(db, leave, &job, env));
    assert!(
        matches!(&on, Err(DeviceError::WasUndoing { job: j }) if *j == job),
        "{on:?}"
    );
    assert_eq!(bytes(&c), before);
    undo(&mut c);
    assert_eq!(bytes(&c), start);
}

#[test]
fn it_is_undone_at_another_path() {
    let stock = stock();
    let stock = borrowed(&stock);
    let mut c = Copying::new(&each_kind(), &stock);
    let start = bytes(&c);
    c.copy();
    let (card, away) = (c.card(), c.p.path("elsewhere"));
    std::fs::rename(&card, &away).unwrap();
    c.p.f.fake.unmount(&card);
    c.p.f.fake.mount(&away, "uuid:console");
    undo(&mut c);
    assert!(!card.exists());
    std::fs::rename(&away, &card).unwrap();
    assert_eq!(bytes(&c), start);
}

fn disc() -> (Copying, PathBuf) {
    let mut c = Copying::new(&each_kind()[3..], &there());
    c.copy();
    let path = c.card().join("roms/psx");
    (c, path)
}

/// A console or an emulator has one of its files open: the game stays whole,
/// and goes the next time.
#[test]
fn a_file_in_use_keeps_its_whole_game() {
    for name in ["Disc (Track 1).bin", "Disc (Track 2).bin", "Disc.cue"] {
        let (mut c, psx) = disc();
        let before = files_of(&psx);
        let open = std::fs::File::options()
            .write(true)
            .open(psx.join(name))
            .unwrap();
        let undone = undo(&mut c);
        assert_eq!((undone.in_use.len(), undone.undone.len()), (1, 1), "{name}");
        assert_eq!(files_of(&psx), before, "{name}");
        drop(open);
        let job = c.job_id();
        assert_eq!(undo(&mut c).undone.len(), 1);
        assert!(!psx.exists());
        assert!(is_undone(&c, &job));
    }
}

/// The card refuses to delete a file after others went: it is said, and the
/// rest goes when it is asked again.
#[test]
fn a_game_left_in_part_is_told_and_can_be_undone_again() {
    let (mut c, psx) = disc();
    // The game of one file is the last one that was copied.
    let w = once_at(Step::Deleted, 1, |_| {
        Act::Fail(ErrorKind::InvalidInput.into())
    });
    let undone = undo(&mut c);
    drop(w);
    let kept = (undone.partly.len(), undone.changed.len());
    assert_eq!((kept, undone.undone.len()), ((1, 0), 1), "{undone:?}");
    assert!(undone.paused.is_none());
    assert_eq!(files_of(&psx).len(), 2);
    // What is left of it changed: it stays, and it is still not whole.
    let track = psx.join("Disc (Track 1).bin");
    spoil(&track);
    let undone = undo(&mut c);
    assert_eq!((undone.partly.len(), undone.changed.len()), (1, 0));
    spoil(&track);
    assert_eq!(undo(&mut c).undone.len(), 1);
    assert!(!psx.exists());
}

/// It is over, and not a copy that stopped: others can be made, and nothing
/// goes back to the card by «Continuar».
#[test]
fn an_undo_that_keeps_a_game_does_not_reopen_the_job() {
    for cut in [false, true] {
        let mut c = Copying::new(&borrowed(&small(3)), &there());
        match cut {
            true => assert!(c.cut(Step::Opened, 2)),
            false => assert_eq!(c.copy().done.len(), 3),
        }
        let (job, storage) = (c.job_id(), c.storage());
        spoil(&c.card().join("roms/snes/Game 000.sfc"));
        assert_eq!(undo(&mut c).changed.len(), 1);
        assert_eq!(paused_job(&c.data(), &storage).unwrap(), None);
        assert!(!is_undone(&c, &job));
        assert!(!c.plan().games.is_empty());
        c.copy();
    }
}

/// A later copy to the same card, whose device was forgotten in between.
#[test]
fn what_a_later_job_copied_stays_also_after_forgetting_the_device() {
    for cut in [None, Some(Step::Named)] {
        let (mut c, path) = one();
        let first = c.job_id();
        std::fs::remove_file(&path).unwrap();
        c.p.f.db.forget_device(&c.d.id).unwrap();
        c.p.f.fake.unmount(&c.card());
        c.d = c.p.compared("console");
        take_all(&mut c.p.f.db, &c.d.id, true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        match cut {
            None => assert_eq!(c.copy().done.len(), 1),
            Some(step) => assert!(c.cut(step, 0)),
        }
        assert_ne!(c.job_id(), first);
        let rows = c.count("SELECT count(*) FROM device_left");
        let undone = undo_as(&mut c, &first, true, false).unwrap();
        assert_eq!((undone.gone.len(), undone.undone.len()), (1, 0));
        assert!(path.is_file(), "{cut:?}");
        assert_eq!(c.count("SELECT count(*) FROM device_left"), rows);
        assert_eq!(undo(&mut c).undone.len(), 1);
        assert!(!path.exists());
    }
}

/// Whole, and still with temporary names: the library may have lost it since.
#[test]
fn the_only_copy_stays_also_before_it_has_its_name() {
    let mut files = each_kind();
    files.remove(3);
    for (kind, lost) in [
        (&files[..3], "ps3/Game.ps3/PS3_DISC.SFB"),
        (&files[3..], "psx/Disc (Track 2).bin"),
    ] {
        for (step, n) in [(Step::Ready, 0), (Step::Named, 0)] {
            let mut c = Copying::new(kind, &there());
            assert!(c.cut(step, n));
            let own = c.p.root().join(lost);
            let bytes_of = std::fs::read(&own).unwrap();
            std::fs::remove_file(&own).unwrap();
            let undone = undo(&mut c);
            assert_eq!((undone.only_copy.len(), undone.undone.len()), (1, 0));
            // It has its names, so that the console sees it.
            let names: Vec<String> = files_of(&c.card()).into_keys().collect();
            assert_eq!(names.len(), 3 + there().len(), "{names:?}");
            assert!(names.iter().all(|n| !n.contains(".coverly-")), "{names:?}");
            put(&c.p.root(), lost, &bytes_of, T);
            assert_eq!(undo(&mut c).undone.len(), 1);
            assert_eq!(files_of(&c.card()).len(), there().len());
        }
    }
}

/// Somebody has its name by now: its files stay as they are.
#[test]
fn the_only_copy_without_a_free_name_stays_too() {
    let mut c = Copying::new(&[("snes/A.sfc", noise(900))], &there());
    assert!(c.cut(Step::Ready, 0));
    std::fs::remove_file(c.p.root().join("snes/A.sfc")).unwrap();
    put(&c.card(), "roms/snes/A.sfc", b"mine", T);
    let before = files_of(&c.card());
    assert_eq!(undo(&mut c).only_copy.len(), 1);
    assert_eq!(files_of(&c.card()), before);
    put(&c.p.root(), "snes/A.sfc", &noise(900), T);
    assert_eq!(undo(&mut c).undone.len(), 1);
    let left = std::fs::read(c.card().join("roms/snes/A.sfc")).unwrap();
    assert_eq!(left, b"mine");
}

/// The computer died while the list of the copy was written, or it was
/// deleted: what was done is in the journal, and there is a way out.
#[test]
fn a_job_without_its_list_is_closed_or_undone() {
    let spoiled: [&dyn Fn(&Path); 3] = [
        &|p| std::fs::write(p, b"").unwrap(),
        &|p| std::fs::write(p, b"[{\"game\"").unwrap(),
        &|p| std::fs::remove_file(p).unwrap(),
    ];
    for spoil_list in spoiled {
        let mut c = Copying::new(&borrowed(&small(3)), &there());
        let start = bytes(&c);
        assert!(c.cut(Step::Part, 1));
        let (job, storage) = (c.job_id(), c.storage());
        spoil_list(&c.data().join(format!("jobs/{job}.plan.json")));
        assert_eq!(
            paused_job(&c.data(), &storage).unwrap().as_deref(),
            Some(&*job)
        );
        let read = c.job();
        assert!(read.is_list_lost() && read.count() == 2);
        assert_eq!(read.titles().len(), 2);
        // It cannot go on: nobody knows with what.
        let before = files_of(&c.card());
        let leave = c.leave();
        let on = c.with(|db, env| resume_copy(db, leave, &job, env));
        assert!(matches!(on, Err(DeviceError::ListLost)), "{on:?}");
        close_job(&c.p.path("db"), &c.data(), &job).unwrap();
        assert_eq!(files_of(&c.card()), before);
        assert_eq!(paused_job(&c.data(), &storage).unwrap(), None);
        let undone = undo(&mut c);
        assert_eq!(undone.undone.len(), 1);
        assert_eq!(bytes(&c), start);
        assert!(is_undone(&c, &job));
        c.copy();
    }
}
