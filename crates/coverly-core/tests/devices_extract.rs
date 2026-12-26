//! Archives that a console does not open, taken out while they are copied
//! (devices spec V20, plan C1b, Task 8). The library is only read. It lists
//! no archive of a disc system nor of PSP: these are of PC-88, that ES-DE
//! shows out of them only, and of MinUI, that opens `.zip` and not `.7z`.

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
use coverly_core::devices::copy::{Act, CopyReport, CopyWhy, Step};
use coverly_core::devices::gather::Again;
use coverly_core::devices::plan::{DevicePlan, LeftOut, Warn};
use coverly_core::devices::resume::resume_copy;
use coverly_core::devices::undo::{undo_copy, DeviceUndo};
use coverly_core::devices::view::Status;
use coverly_core::organize::target::set_fat32_override;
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
