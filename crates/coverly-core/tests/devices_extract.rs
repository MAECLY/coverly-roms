//! Archives that a console does not open, taken out while they are copied
//! (devices spec V20, plan C1b, Task 8). The library is only read. Most are of
//! PC-88, that ES-DE shows out of them only, and of MinUI, that opens `.zip`
//! and not `.7z`; the ones of the disc systems are at the end.

#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use copying::{bytes, files_of, once_at, png, Copying, File};
use coverly_core::archive::testing::{sevenz_copy, zip_crafted, zip_with, ZipMethod, ZipSpec};
use coverly_core::dedupe::source::NoDats;
use coverly_core::devices::compare::Proof;
use coverly_core::devices::copy::{Act, CopyReport, CopyWhy, Step};
use coverly_core::devices::finish::{finish_job, look_again, FinishEnv, SecondLook};
use coverly_core::devices::gather::{gather_evidence, Again, Passed};
use coverly_core::devices::pairs::{check_game, pair_games};
use coverly_core::devices::plan::{DevicePlan, LeftOut, Warn};
use coverly_core::devices::read::ReadEnv;
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use coverly_core::devices::view::{DeviceRow, Status, Will};
use coverly_core::library::LibraryDb;
use coverly_core::organize::target::set_fat32_override;
use std::time::Duration;

use devices_fx::{noise, put, zip_of, T};

const DISK: &str = "ROMs/pc88/Game (USA).d88";

/// A console with ES-DE, and one game in the library.
fn pc88(body: Vec<u8>) -> Copying {
    Copying::of("esde", "ROMs", &[("pc88/Game (USA).zip", body)], &[])
}

fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let all: Vec<_> = (files.iter())
        .map(|(name, data)| (*name, *data, ZipMethod::Deflate))
        .collect();
    zip_with(&all)
}

/// Where each file goes.
fn to(p: &DevicePlan) -> Vec<&str> {
    (p.games.iter().flat_map(|g| &g.files))
        .map(|f| f.to.as_str())
        .collect()
}

fn why(c: &Copying) -> LeftOut {
    let p = c.plan();
    assert!(p.games.is_empty(), "{:?}", p.games);
    assert_eq!(p.left.len(), 1, "{:?}", p.left);
    p.left[0].why.clone()
}

fn resume(c: &mut Copying) -> CopyReport {
    let (job, leave) = (c.job_id(), c.leave());
    c.with(|db, env| resume_copy(db, leave, &job, env)).unwrap()
}

fn undo(c: &mut Copying) -> DeviceUndo {
    let (job, leave) = (c.job_id(), c.leave());
    (c.with(|db, env| undo_copy(db, leave, &job, false, env))).unwrap()
}

/// Its name on the card is the one of the archive, as when organizing.
#[test]
fn a_game_in_a_zip_arrives_out_of_it() {
    let disk = noise(300_000);
    let mut c = pc88(zipped(&[("disk/A.D88", &disk)]));
    let before = files_of(&c.p.root());
    let p = c.plan();
    assert_eq!(to(&p), ["ROMs/pc88/Game (USA).D88"]);
    assert_eq!(p.games[0].warn, [Warn::Extracted]);
    // The size is the one that it has on the card.
    assert_eq!(p.games[0].files[0].size, disk.len() as u64);
    assert!(p.space.adds >= disk.len() as u64);

    let done = c.copy();
    assert_eq!((done.done.len(), done.failed), (1, vec![]));
    let there = std::fs::read(c.card().join("ROMs/pc88/Game (USA).D88")).unwrap();
    assert!(there == disk);
    assert_eq!(files_of(&c.p.root()), before);
}

/// MinUI opens `.zip` only.
#[test]
fn an_archive_the_console_does_not_open_is_extracted() {
    let rom = noise(5000);
    for (profile, roms, rel, body, wanted) in [
        (
            "minui",
            "Roms",
            "gba/A.7z",
            sevenz_copy(&[("x.gba", &rom)]),
            "A.gba",
        ),
        (
            "esde",
            "ROMs",
            "pc88/A.zip",
            zipped(&[("x.d88", &rom)]),
            "A.d88",
        ),
    ] {
        let mut c = Copying::of(profile, roms, &[(rel, body)], &[]);
        let p = c.plan();
        assert!(
            to(&p).iter().any(|to| to.ends_with(wanted)),
            "{profile} {p:?}"
        );
        assert_eq!(c.copy().done.len(), 1, "{profile}");
        let there = std::fs::read(c.card().join(to(&p)[0])).unwrap();
        assert!(there == rom, "{profile}");
    }
}

#[test]
fn what_the_console_opens_goes_as_it_is() {
    let zip = zipped(&[("x.gba", &noise(5000))]);
    let own = [("gba/A.zip", zip.clone())];
    let c = Copying::of("minui", "Roms", &own, &[]);
    let p = c.plan();
    assert_eq!(to(&p), ["Roms/GBA/A.zip"]);
    assert_eq!(p.games[0].files[0].size, zip.len() as u64);
    assert_eq!(p.games[0].files[0].entry, None);
}

/// Knulli does not show a `.7z` of Model 2, and its emulator needs the set.
#[test]
fn an_arcade_set_never_is() {
    let set = sevenz_copy(&[("rom.bin", &noise(3000))]);
    let c = Copying::of("knulli", "roms", &[("model2/daytona.7z", set)], &[]);
    let ext = "7z".to_string();
    assert_eq!(why(&c), LeftOut::Hidden { ext });
}

/// What macOS and Windows leave in an archive says nothing.
#[test]
fn what_a_system_leaves_does_not_count() {
    let disk = noise(9000);
    let mut c = pc88(zipped(&[
        ("Game.d88", &disk),
        ("__MACOSX/._Game.d88", b"x"),
        (".DS_Store", b"x"),
    ]));
    assert_eq!(to(&c.plan()), [DISK]);
    assert_eq!(c.copy().done.len(), 1);
    assert!(std::fs::read(c.card().join(DISK)).unwrap() == disk);
}

#[test]
fn more_than_a_game_stays() {
    let rom = noise(3000);
    for beside in ["Other.d88", "Game.sav", "readme.txt", "Game.zip"] {
        let c = pc88(zipped(&[("Game.d88", &rom), (beside, b"x")]));
        assert_eq!(why(&c), LeftOut::NotOneGame, "{beside}");
    }
}

/// With the reason that the archive has.
#[test]
fn another_kind_of_file_stays() {
    let ext = "zip".to_string();
    for inside in ["readme.txt", "Game.zip", "Game.7z", "Game"] {
        let c = pc88(zipped(&[(inside, &noise(3000))]));
        assert_eq!(why(&c), LeftOut::Hidden { ext: ext.clone() }, "{inside}");
    }
}

/// Told by its name: it is never opened, and nothing of its archive goes.
#[test]
fn a_licence_beside_the_game_stays() {
    for name in ["Game.rap", "act.dat", "prod.keys", "scph1001.bin"] {
        let c = pc88(zipped(&[("Game.d88", &noise(3000)), (name, b"x")]));
        assert_eq!(why(&c), LeftOut::Licence, "{name}");
        let c = pc88(zipped(&[(name, b"x")]));
        assert_eq!(why(&c), LeftOut::Licence, "{name} alone");
    }
}

#[test]
fn what_an_archive_may_do_to_us() {
    let rom = noise(3000);
    let entry = |name: &str| ZipSpec::new(name, &rom, ZipMethod::Deflate);
    let locked = zip_crafted(&[entry("Game.d88").aes(8)]);
    assert_eq!(why(&pc88(locked)), LeftOut::Encrypted);
    for (what, zip) in [
        ("leaves", zip_crafted(&[entry("../../Game.d88")])),
        ("from the root", zip_crafted(&[entry("/etc/Game.d88")])),
        ("a link", zip_crafted(&[entry("Game.d88").symlink()])),
        (
            "15 GB",
            zip_crafted(&[entry("Game.d88").declared_size(15 << 30).zip64()]),
        ),
    ] {
        let c = pc88(zip);
        let left = why(&c);
        assert_eq!(left, LeftOut::Unreadable, "{what}");
    }
}

/// The figure is a little one, and only decoding tells.
#[test]
fn an_entry_that_lies_leaves_nothing() {
    let rom = noise(30_000);
    let entry = || ZipSpec::new("Game.d88", &rom, ZipMethod::Deflate);
    for (what, spec) in [
        ("more", entry().declared_size(30_001)),
        ("less", entry().declared_size(29_999)),
        ("sum", entry().declared_crc(7)),
    ] {
        let mut c = pc88(zip_crafted(&[spec]));
        let before = bytes(&c);
        assert_eq!(c.plan().games.len(), 1, "{what}");
        let done = c.copy();
        assert_eq!(done.failed.len(), 1, "{what}");
        assert_eq!(done.failed[0].1, CopyWhy::Unreadable, "{what}");
        assert_eq!(bytes(&c), before, "{what}");
    }
}

#[test]
fn the_archive_changed_after_the_plan() {
    let mut c = pc88(zipped(&[("Game.d88", &noise(30_000))]));
    let (plan, before) = (c.plan(), bytes(&c));
    let other = zipped(&[("Game.d88", &noise(31_000))]);
    put(&c.p.root(), "pc88/Game (USA).zip", &other, T);
    let done = c.try_copy_of(&plan).unwrap();
    assert_eq!(done.failed.len(), 1);
    assert_eq!(done.failed[0].1, CopyWhy::Changed);
    assert_eq!(bytes(&c), before);
}

/// It goes with its cover, and all of it comes back out.
#[test]
fn an_extracted_game_is_undone() {
    let own: Vec<File> = vec![
        ("gba/A.7z", sevenz_copy(&[("x.gba", &noise(30_000))])),
        ("gba/.media/A.png", png(60, 60)),
    ];
    let mut c = Copying::of("minui", "Roms", &own, &[]);
    let before = bytes(&c);
    let done = c.copy();
    assert_eq!((done.done.len(), done.pictures.len()), (1, 1));
    assert!(c.card().join("Roms/GBA/.media/A.png").is_file());
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.pictures.len()), (1, 1), "{u:?}");
    assert_eq!(bytes(&c), before);
}

#[test]
fn one_that_changed_there_stays() {
    let mut c = pc88(zipped(&[("x.d88", &noise(30_000))]));
    c.copy();
    copying::spoil(&c.card().join(DISK));
    let u = undo(&mut c);
    assert_eq!((u.undone.len(), u.changed.len()), (0, 1));
    assert!(c.card().join(DISK).is_file());
}

#[test]
fn cut_while_extracting() {
    let disk = noise(400_000);
    let own = zipped(&[("x.d88", &disk)]);
    for step in [
        Step::Opened,
        Step::Temp,
        Step::Part,
        Step::Written,
        Step::Flushed,
        Step::ReadBack,
        Step::Ready,
        Step::Named,
        Step::Done,
    ] {
        let mut c = pc88(own.clone());
        let before = bytes(&c);
        let watching = once_at(step, 0, |_| Act::Kill);
        let plan = c.plan();
        assert!(c.try_copy_of(&plan).is_err(), "{step:?}");
        drop(watching);
        assert_eq!(resume(&mut c).failed, vec![], "{step:?}");
        assert!(
            std::fs::read(c.card().join(DISK)).unwrap() == disk,
            "{step:?}"
        );
        let there = c.there();
        assert!(!there.iter().any(|f| f.contains(".coverly-")), "{there:?}");
        undo(&mut c);
        assert_eq!(bytes(&c), before, "{step:?}");
    }
}

/// Runs `f` as at the end of a copy.
fn with_env<R>(c: &mut Copying, f: impl FnOnce(&mut LibraryDb, &FinishEnv) -> R) -> R {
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

/// Copies `own` to a card that is known by itself, with 40 games of its own,
/// and ends the job as the app does.
fn copied(profile: &str, roms: &str, own: &[File]) -> Copying {
    let stock: Vec<(String, Vec<u8>)> = (0..40)
        .map(|i| (format!("{roms}/gba/Stock {i:02}.gba"), noise(300 + i)))
        .collect();
    let mut c = Copying::of(profile, roms, own, &copying::borrowed(&stock));
    c.leave();
    c.give_card_file();
    c.copy();
    let (job, storage) = (c.job(), c.storage());
    let end = with_env(&mut c, |db, env| finish_job(db, &storage, &job, env)).unwrap();
    assert!(end.read);
    c
}

fn row(c: &Copying, title: &str) -> DeviceRow {
    (c.p.rows(&c.d).rows.into_iter())
        .find(|r| r.library.as_ref().is_some_and(|l| l.title == title))
        .unwrap()
}

/// What the table does when the card is read.
fn read(c: &mut Copying, again: Again) {
    let d = c.d.clone();
    c.p.read(&d);
    c.p.gather(&d, again);
    c.p.twins(&d);
}

fn check_fully(c: &mut Copying, title: &str) {
    let id = row(c, title).device.unwrap().id;
    with_env(c, |db, env| {
        check_game(db, &id, &env.read, &NoDats, &mut |_, _| {}).unwrap()
    });
}

/// What is known of a file that was copied as it is comes from reading it,
/// and never from the copy (a1 of the review of PR 106).
#[test]
fn an_ordinary_copy_that_changed_is_not_the_same() {
    let own = [("snes/A.sfc", noise(300_000))];
    let mut c = copied("batocera", "roms", &own);
    assert_eq!(row(&c, "A").proof, Some(Proof::Prefix));
    check_fully(&mut c, "A");
    assert_eq!(row(&c, "A").proof, Some(Proof::Full));
    copying::spoil(&c.card().join("roms/snes/A.sfc"));
    read(&mut c, Again::All);
    assert_eq!(row(&c, "A").status, Status::Unsure);
}

fn extracted() -> Copying {
    let own = [("pc88/G.zip", zipped(&[("x.d88", &noise(300_000))]))];
    let c = copied("esde", "ROMs", &own);
    settled(&c);
    c
}

/// It is there in another format, and nothing is asked.
fn settled(c: &Copying) {
    let r = row(c, "G");
    assert_eq!((r.status, r.will), (Status::OtherFormat, Will::Nothing));
}

#[test]
fn everything_read_again_says_the_same_of_an_extracted_game() {
    let mut c = extracted();
    read(&mut c, Again::All);
    settled(&c);
    copying::spoil(&c.card().join("ROMs/pc88/G.d88"));
    read(&mut c, Again::All);
    assert_eq!(row(&c, "G").status, Status::Unsure);
}

/// A piece that the card did not keep: nothing that was known of the job
/// counts (a3).
#[test]
fn a_bad_look_forgets_what_was_known() {
    let crc = format!("{:08X}", crc32fast::hash(&noise(300_000)));
    for (profile, roms, rel, body, there) in [
        (
            "batocera",
            "roms",
            "snes/G.sfc",
            noise(300_000),
            "roms/snes/G.sfc",
        ),
        (
            "esde",
            "ROMs",
            "pc88/G.zip",
            zipped(&[("x.d88", &noise(300_000))]),
            "ROMs/pc88/G.d88",
        ),
    ] {
        let mut c = copied(profile, roms, &[(rel, body)]);
        // The library's was checked whole.
        let sql = "UPDATE files SET crc32 = ?1 WHERE rel_path LIKE '%.sfc'";
        c.p.f.db.conn().execute(sql, [&crc]).unwrap();
        copying::spoil(&c.card().join(there));
        let storage = c.storage();
        let look = with_env(&mut c, |db, env| look_again(db, &storage, env)).unwrap();
        assert_eq!(look, Some(SecondLook::Bad));
        read(&mut c, Again::Changed);
        assert_eq!(row(&c, "G").status, Status::Unsure, "{rel}");
    }
}

/// The files that each connection reads again find the change (a4).
#[test]
fn a_new_connection_finds_the_change() {
    let mut c = extracted();
    copying::spoil(&c.card().join("ROMs/pc88/G.d88"));
    let d = c.d.clone();
    c.p.read(&d);
    let storage = c.storage();
    let saw = (2..40).any(|seed| {
        let got = with_env(&mut c, |db, env| {
            let mut passed = Passed::default();
            gather_evidence(
                db,
                &storage,
                Again::Changed,
                seed,
                &env.read,
                &mut passed,
                &mut |_, _| {},
            )
        });
        got.unwrap().read > 40
    });
    assert!(saw);
    pair_games(&mut c.p.f.db, &d.id, &NoDats).unwrap();
    assert_eq!(row(&c, "G").status, Status::Unsure);
    c.p.twins(&d);
    assert_eq!(row(&c, "G").status, Status::Unsure);
}

fn finish(c: &mut Copying) {
    let (job, storage) = (c.job(), c.storage());
    with_env(c, |db, env| finish_job(db, &storage, &job, env)).unwrap();
}

/// The end of an undo that leaves it there says nothing of the copy again.
#[test]
fn a_game_that_an_undo_keeps_is_not_the_one_copied() {
    let mut c = extracted();
    copying::spoil(&c.card().join("ROMs/pc88/G.d88"));
    let (job, leave) = (c.job_id(), c.leave());
    let u = c
        .with(|db, env| undo_copy(db, leave, &job, false, env))
        .unwrap();
    assert_eq!((u.undone.len(), u.changed.len()), (0, 1));
    finish(&mut c);
    assert_ne!(row(&c, "G").status, Status::OtherFormat);

    // It was found by a read, before a job ends again.
    let mut c = extracted();
    copying::spoil(&c.card().join("ROMs/pc88/G.d88"));
    read(&mut c, Again::All);
    finish(&mut c);
    assert_ne!(row(&c, "G").status, Status::OtherFormat);
}

/// Ending a job twice, as when it is continued, keeps what is known, with the
/// date of the copy.
#[test]
fn the_date_is_the_one_of_the_copy() {
    let mut c = extracted();
    let began: i64 = (c.p.f.db.conn())
        .query_row("SELECT strftime('%s', ?1) + 0", [c.job().created_at], |r| {
            r.get(0)
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    finish(&mut c);
    settled(&c);
    let json: String = (c.p.f.db.conn())
        .query_row(
            "SELECT evidence_json FROM device_files WHERE rel_path LIKE '%G.d88'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        json.contains(&format!("\"read_at\":{began}")),
        "{began} {json}"
    );
}

/// Nothing ended the job: the table reads what it left.
#[test]
fn a_copy_without_an_end_asks_nothing() {
    let own = [("pc88/G.zip", zipped(&[("x.d88", &noise(300_000))]))];
    let mut c = Copying::of("esde", "ROMs", &own, &[]);
    c.copy();
    read(&mut c, Again::Changed);
    settled(&c);
}

/// The dates of the card move an hour, in another season (b1).
#[test]
fn a_clock_that_moves_asks_nothing() {
    let own = [
        ("pc88/G.zip", zipped(&[("x.d88", &noise(30_000))])),
        ("pc88/H.zip", zipped(&[("x.d88", &noise(31_000))])),
    ];
    let mut c = copied("esde", "ROMs", &own);
    let ids = ["G", "H"].map(|t| row(&c, t).library.unwrap().id);
    let device = c.d.id.clone();
    pair::pick_games(&mut c.p.f.db, &device, &ids, true, &Default::default()).unwrap();
    for (rel, _) in files_of(&c.card().join("ROMs")) {
        let path = c.card().join("ROMs").join(rel);
        let date = path.metadata().unwrap().modified().unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(date + Duration::from_secs(3600)).unwrap();
    }
    read(&mut c, Again::Changed);
    settled(&c);
    let p = c.plan();
    assert_eq!(
        (p.games.len(), p.left.len(), p.space.waiting),
        (0, 0, 0),
        "{p:?}"
    );
}

/// The library has the archive, and the card what was in it.
#[test]
fn it_is_not_copied_again() {
    let disk = noise(30_000);
    for beside in [false, true] {
        let mut files: Vec<(&str, &[u8])> = vec![("x.d88", &disk)];
        files.extend(beside.then_some((".DS_Store", &b"x"[..])));
        let mut c = pc88(zipped(&files));
        c.copy();
        let d = c.d.clone();
        c.p.read(&d);
        c.p.gather(&d, Again::Changed);
        c.p.twins(&d);
        let row = c.p.only(&d);
        assert_eq!(row.status, Status::OtherFormat, "{beside}");
        let p = c.plan();
        assert_eq!((p.games.len(), p.left.len()), (0, 0), "{beside} {p:?}");
    }
}

/// FAT32 keeps no file of 4 GB, however little its archive is.
#[test]
fn one_of_4_gb_does_not_go_to_a_fat32_card() {
    // Only its table says so, and with this method nothing denies it.
    let spec = ZipSpec::new("x.d88", b"x", ZipMethod::Bzip2)
        .declared_size(1 << 32)
        .zip64();
    let c = pc88(zip_crafted(&[spec]));
    set_fat32_override(Some(true));
    let left = why(&c);
    set_fat32_override(None);
    let file = "Game (USA).zip".to_string();
    assert_eq!(left, LeftOut::TooBig { file });
}

/// The table opens no file: it has the size of the game only if a comparison
/// saw the list of its archive.
#[test]
fn the_table_says_when_the_space_is_about() {
    let disk = vec![7; 900_000];
    let own = [("pc88/Game (USA).zip", zipped(&[("x.d88", &disk)]))];
    let c = Copying::of("esde", "ROMs", &own, &[]);
    let space = c.p.rows(&c.d).space;
    assert_eq!((space.games, space.sure), (1, false));

    let there = [("ROMs/pc88/Other.d88", noise(700))];
    let c = Copying::of("esde", "ROMs", &own, &there);
    let space = c.p.rows(&c.d).space;
    assert_eq!((space.games, space.sure), (1, true));
    assert!(space.adds >= disk.len() as u64, "{space:?}");
}

/// A name that the card has is not taken over.
#[test]
fn a_file_of_that_name_there_stays() {
    let own = [("pc88/Game (USA).zip", zip_of("x.d88", &noise(9000)))];
    let c = Copying::of("esde", "ROMs", &own, &[(DISK, noise(100))]);
    let p = c.plan();
    assert!(p.games.is_empty(), "{:?}", p.games);
}

/// The library lists the archive, and the console gets the disc.
#[test]
fn a_disc_in_an_archive_arrives_out_of_it() {
    let iso = noise(40_960);
    for (system, name) in [("psp", "A.iso"), ("ps2", "A.iso"), ("dreamcast", "A.chd")] {
        for archive in ["zip", "7z"] {
            let body = match archive {
                "zip" => zipped(&[(name, &iso)]),
                _ => sevenz_copy(&[(name, &iso)]),
            };
            let rel = format!("{system}/A.{archive}");
            let mut c = Copying::of("batocera", "roms", &[(&rel, body)], &[]);
            let p = c.plan();
            assert_eq!(to(&p), [format!("roms/{system}/{name}")], "{rel}");
            assert_eq!(p.games[0].warn, [Warn::Extracted], "{rel}");
            assert_eq!(c.copy().done.len(), 1, "{rel}");
            let there = std::fs::read(c.card().join(to(&p)[0])).unwrap();
            assert!(there == iso, "{rel}");
        }
    }
}

/// Only an archive of one file is taken out: the plan says why it stays.
#[test]
fn a_disc_with_its_tracks_in_an_archive_stays() {
    let cue = b"FILE \"A.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
    let body = zipped(&[("A.cue", cue), ("A.bin", &noise(2352 * 4))]);
    let c = Copying::of("batocera", "roms", &[("psx/A.zip", body)], &[]);
    assert_eq!(why(&c), LeftOut::NotOneGame);
}
