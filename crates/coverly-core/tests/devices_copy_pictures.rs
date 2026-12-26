//! Copying, going on with and undoing the pictures of the games (devices
//! spec V28, V34, V35). A picture never decides what happens to its game.

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use copying::{bytes, files_of, once_at, png, spoil, Copying, File};
use coverly_core::devices::copy::{Act, CopyReport, CopyWhy, Paused, Step};
use coverly_core::devices::plan::ItemOf;
use coverly_core::devices::resume::{looks_as_left, resume_copy};
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use devices_fx::{noise, put, T};

const COVER: &str = "ROMS/GBA/Imgs/A.png";

/// Two games with a cover each, larger than the box of the console.
fn two(there: &[File]) -> Copying {
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/B.gba", noise(4000)),
        ("gba/.media/A.png", png(250, 450)),
        ("gba/.media/B.png", png(60, 60)),
    ];
    Copying::of("anbernic-stock", "ROMS", &own, there)
}

fn resume(c: &mut Copying) -> CopyReport {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_copy(db, leave, &job, env)).unwrap()
}

fn undo(c: &mut Copying) -> DeviceUndo {
    let (job, leave) = (c.job_id(), c.leave());
    (c.with(|db, env| undo_copy(db, leave, &job, false, env))).unwrap()
}

fn has(c: &Copying, rel: &str) -> bool {
    c.card().join(rel).is_file()
}

fn no_temps(c: &Copying) {
    let there = c.there();
    assert!(!there.iter().any(|f| f.contains(".coverly-")), "{there:?}");
}

#[test]
fn a_game_arrives_with_its_picture() {
    let mut c = two(&[]);
    let done = c.copy();
    assert_eq!((done.done.len(), done.pictures.len()), (2, 2));
    assert_eq!((done.failed, done.pictures_failed), (vec![], vec![]));
    let made = std::fs::read(c.card().join(COVER)).unwrap();
    let (w, h) = coverly_core::image::probe_dimensions(&made).unwrap();
    assert_eq!((w, h), (200, 360));
    no_temps(&c);
    let part = "SELECT COUNT(*) FROM device_left WHERE part = 'art'";
    assert_eq!(c.count(part), 2);
    assert!(c.plan().is_empty());
}

/// Killed at each moment, it goes on until each game has one whole picture.
#[test]
fn cut_at_each_step_of_a_picture() {
    let mut whole = two(&[]);
    whole.copy();
    let want = bytes(&whole);
    let steps = [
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
    for step in steps {
        for n in 0..4 {
            let mut c = two(&[]);
            if !c.cut(step, n) {
                continue;
            }
            let done = resume(&mut c);
            assert_eq!(done.paused, None, "{step:?} {n}");
            assert_eq!(
                (done.done.len(), done.pictures.len()),
                (2, 2),
                "{step:?} {n}"
            );
            assert_eq!(bytes(&c), want, "{step:?} {n}");
        }
    }
}

#[test]
fn a_bad_picture_never_stops_a_game() {
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/B.gba", noise(4000)),
        ("gba/.media/A.png", noise(900)),
        ("gba/.media/B.png", png(9000, 1)),
    ];
    let mut c = Copying::of("anbernic-stock", "ROMS", &own, &[]);
    let done = c.copy();
    assert_eq!((done.done.len(), done.pictures.len()), (2, 0));
    let why: Vec<CopyWhy> = done.pictures_failed.iter().map(|(_, w)| *w).collect();
    assert_eq!((why, done.paused), (vec![CopyWhy::Unreadable; 2], None));
    assert!(c.job().complete);
    no_temps(&c);
}

/// Something took its place after the list was made: it stays.
#[test]
fn a_place_taken_meanwhile_is_never_written_over() {
    let mut c = two(&[]);
    let plan = c.plan();
    put(&c.card(), COVER, b"mine", T);
    let done = c.try_copy_of(&plan).unwrap();
    assert_eq!((done.done.len(), done.pictures.len()), (2, 1));
    assert_eq!(done.pictures_failed[0].1, CopyWhy::NameTaken);
    assert_eq!(std::fs::read(c.card().join(COVER)).unwrap(), b"mine");
}

#[test]
fn an_undo_leaves_the_card_as_it_was() {
    let mut c = two(&[("ROMS/GBA/Mine.gba", noise(100))]);
    let before = bytes(&c);
    c.copy();
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.pictures.len()), (2, 2));
    assert_eq!(bytes(&c), before);
    assert_eq!(c.count("SELECT COUNT(*) FROM device_left"), 0);
}

/// The user put another one there from the console.
#[test]
fn an_undo_keeps_a_picture_that_changed() {
    let mut c = two(&[]);
    c.copy();
    std::fs::write(c.card().join(COVER), b"of the console").unwrap();
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.pictures.len()), (2, 1));
    assert_eq!((u.pictures_kept.len(), u.changed.len()), (1, 0));
    assert_eq!(c.there(), ["ROMS", "ROMS/GBA", "ROMS/GBA/Imgs", COVER]);
}

/// Also the folders that were made, of games and of pictures, and when the
/// undo is killed at each deletion.
#[test]
fn an_undo_leaves_no_folder() {
    let disc = "FILE \"Disc.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/.media/A.png", png(60, 60)),
        ("psx/Disc.cue", disc.into()),
        ("psx/Disc.bin", noise(2352)),
        ("psx/.media/Disc.png", png(60, 60)),
    ];
    for (profile, roms) in [
        ("anbernic-stock", "ROMS"),
        ("minui", "Roms"),
        ("muos", "ROMS"),
    ] {
        let mut c = Copying::of(profile, roms, &own, &[]);
        let before = bytes(&c);
        assert_eq!(c.copy().pictures.len(), 2, "{profile}");
        undo(&mut c);
        assert_eq!(bytes(&c), before, "{profile}");
        for n in 0..5 {
            for step in [Step::Deleted, Step::Done] {
                let mut c = Copying::of(profile, roms, &own, &[]);
                c.copy();
                let (job, leave) = (c.job_id(), c.leave());
                let watching = once_at(step, n, |_| Act::Kill);
                let cut = c.with(|db, env| undo_copy(db, leave, &job, false, env));
                drop(watching);
                if cut.is_err() {
                    // The next time it is opened, the user says it again.
                    let (card, stored) = (c.card(), c.d.storages[0].clone());
                    c.p.answers.say(&c.p.f.fake, &card, &stored);
                    undo(&mut c);
                }
                assert_eq!(bytes(&c), before, "{profile} {step:?} {n}");
            }
        }
    }
}

/// It was not the undo that took it.
#[test]
fn a_cover_that_was_gone_is_not_counted_as_taken_out() {
    let mut c = two(&[]);
    c.copy();
    std::fs::remove_file(c.card().join(COVER)).unwrap();
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.pictures.len()), (2, 1));
    assert!(u.pictures_kept.is_empty());
}

/// One that stays says nothing of the others of its game.
#[test]
fn a_picture_that_stays_does_not_keep_the_others() {
    let own: Vec<File> = vec![
        ("gba/A.gba", noise(3000)),
        ("gba/.media/A.png", png(60, 60)),
        ("gba/.media/A-screenshot.png", png(80, 60)),
        ("gba/.media/A-logo.png", png(90, 60)),
    ];
    for changed in 0..3 {
        let mut c = Copying::of(
            "esde",
            "ROMs",
            &own,
            &[("downloaded_media/x.txt", noise(9))],
        );
        assert_eq!(c.copy().pictures.len(), 3);
        let pictures: Vec<String> = (c.there().into_iter())
            .filter(|f| f.ends_with(".png"))
            .collect();
        std::fs::write(c.card().join(&pictures[changed]), b"of the console").unwrap();
        let u = undo(&mut c);
        assert_eq!((u.undone.len(), u.pictures.len()), (1, 2), "{changed}");
        assert_eq!(u.pictures_kept.len(), 1);
        let left: Vec<String> = c.there();
        let left = left.iter().filter(|f| f.ends_with(".png"));
        assert_eq!(left.collect::<Vec<_>>(), [&pictures[changed]]);
    }
}

#[test]
fn a_game_that_stays_keeps_its_picture() {
    let mut c = two(&[]);
    c.copy();
    spoil(&c.card().join("ROMS/GBA/A.gba"));
    let u = undo(&mut c);
    assert_eq!(
        (u.changed.len(), u.undone.len(), u.pictures.len()),
        (1, 1, 1)
    );
    assert!(has(&c, COVER) && !has(&c, "ROMS/GBA/Imgs/B.png"));
}

/// Killed at each deletion, the undo ends the next time.
#[test]
fn an_undo_that_is_cut_ends_the_next_time() {
    for n in 0..4 {
        for step in [Step::Deleted, Step::Done] {
            let mut c = two(&[("ROMS/GBA/Mine.gba", noise(100))]);
            let before = bytes(&c);
            c.copy();
            let (job, leave) = (c.job_id(), c.leave());
            let watching = once_at(step, n, |_| Act::Kill);
            let cut = c.with(|db, env| undo_copy(db, leave, &job, false, env));
            drop(watching);
            assert!(cut.is_err(), "{step:?} {n}");
            undo(&mut c);
            assert_eq!(bytes(&c), before, "{step:?} {n}");
        }
    }
}

/// Neither the card nor the game is judged by a cover.
#[test]
fn a_deleted_cover_is_not_a_removed_game() {
    let mut c = two(&[]);
    c.copy();
    for cover in [COVER, "ROMS/GBA/Imgs/B.png"] {
        std::fs::remove_file(c.card().join(cover)).unwrap();
    }
    let left = looks_as_left(&c.card(), &c.job());
    assert_eq!((left.there, left.of), (2, 2));
    // It is not put back by itself, and it is offered.
    let d = c.d.clone();
    c.p.read(&d);
    c.p.gather(&d, coverly_core::devices::gather::Again::Changed);
    let p = c.plan();
    assert_eq!((p.games.len(), p.pictures.len(), p.art.offered), (0, 0, 2));
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.gone.len()), (2, 0));
}

#[test]
fn a_full_card_pauses_at_a_picture() {
    let mut c = two(&[]);
    let done = c.copy_until_full(Step::Written, 1, true);
    assert_eq!((done.done.len(), done.paused), (1, Some(Paused::Full)));
    assert_eq!((done.left, done.pictures_left), (1, 2));
    no_temps(&c);
    let done = resume(&mut c);
    assert_eq!((done.done.len(), done.pictures.len()), (2, 2));
}

/// A picture alone is of no use: its game was left out.
#[test]
fn a_game_that_fails_brings_no_picture() {
    let mut c = two(&[]);
    let plan = c.plan();
    std::fs::remove_file(c.p.root().join("gba/A.gba")).unwrap();
    let done = c.try_copy_of(&plan).unwrap();
    assert_eq!(
        (done.failed.len(), done.done.len(), done.pictures.len()),
        (1, 1, 1)
    );
    assert!(!has(&c, COVER));
}

/// A job of pictures alone: the games were there.
#[test]
fn pictures_alone_are_copied_and_undone() {
    let there = [
        ("ROMS/GBA/A.gba", noise(3000)),
        ("ROMS/GBA/B.gba", noise(4000)),
    ];
    let mut c = two(&there);
    let before = files_of(&c.card());
    assert!(c.plan().is_empty());
    c.every_picture = true;
    let done = c.copy();
    assert_eq!((done.done.len(), done.pictures.len()), (0, 2));
    assert_eq!((c.job().count(), c.job().undone()), (2, (0, 2)));
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.pictures.len()), (0, 2));
    assert_eq!(files_of(&c.card()), before);
}

#[test]
fn a_plan_of_before_reads_as_games() {
    let mut c = two(&[]);
    c.copy();
    let plan = c
        .data()
        .join("jobs")
        .join(format!("{}.plan.json", c.job_id()));
    if let Ok(text) = std::fs::read_to_string(&plan) {
        assert!(text.contains("\"picture\""));
    }
    let old = r#"{"game":"g","title":"T","system":"gba","files":[],"new_folder":null,"renamed":null,"warn":[]}"#;
    let g: coverly_core::devices::plan::PlannedGame = serde_json::from_str(old).unwrap();
    assert_eq!(g.of, ItemOf::Game);
    assert!(!serde_json::to_string(&g).unwrap().contains("\"of\""));
}
