//! The library lists a `.zip` or `.7z` of a disc system when it has one game
//! inside, going by the list of the archive. Invented files only.

use std::path::Path;

use coverly_core::archive::testing::{
    sevenz_copy, sevenz_file, zip_crafted, zip_with, ZipMethod, ZipSpec,
};
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::scan::{scan_library, LibraryScan, ScanOptions};
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

/// Raw sectors: what a `.bin` of a disc is made of.
const RAW: usize = 2352 * 4;

fn put(root: &Path, rel: &str, body: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn zipped(names: &[(&str, usize)]) -> Vec<u8> {
    let bodies: Vec<Vec<u8>> = names.iter().map(|(_, n)| vec![7; *n]).collect();
    let all: Vec<_> = (names.iter().zip(&bodies))
        .map(|((name, _), body)| (*name, &body[..], ZipMethod::Deflate))
        .collect();
    zip_with(&all)
}

fn profile() -> Profile {
    let mut all = builtin_profiles().into_iter();
    Profile {
        roms_root: String::new(),
        ..all.find(|p| p.id == "batocera").unwrap()
    }
}

fn scan_how(root: &Path, how: &ScanOptions) -> LibraryScan {
    scan_library(root, &profile(), &SystemDb::builtin(), how)
}

fn scan(root: &Path) -> LibraryScan {
    scan_how(root, &ScanOptions::default())
}

/// `folder/name` of each game.
fn games(scan: &LibraryScan) -> Vec<String> {
    (scan.systems.iter())
        .flat_map(|s| s.roms.iter().map(move |r| (s, r)))
        .map(|(s, r)| format!("{}/{}.{}", s.folder_name, r.stem, r.ext))
        .collect()
}

/// The games of a library with only `rel`, and what is said of it.
fn one(rel: &str, body: &[u8]) -> (Vec<String>, Vec<String>) {
    let tmp = TempDir::new().unwrap();
    put(tmp.path(), rel, body);
    let scan = scan(tmp.path());
    let said = scan.warnings.iter().map(|w| w.message.clone()).collect();
    (games(&scan), said)
}

#[test]
fn an_archive_with_one_game_is_one_game() {
    for (rel, inside) in [
        ("psx/A (USA).zip", &[("A.cue", 90), ("A.bin", RAW)][..]),
        (
            "psx/B.zip",
            &[
                ("B/B.cue", 90),
                ("B/B (Track 1).bin", RAW),
                ("B/B (Track 2).bin", RAW),
                ("B/readme.txt", 9),
            ],
        ),
        ("psx/C.zip", &[("C.bin", RAW)]),
        ("psx/D.zip", &[("D.chd", 900)]),
        ("psp/E.zip", &[("E.iso", 4096)]),
        ("psp/F.zip", &[("F.cso", 999), ("__MACOSX/._F.cso", 9)]),
        ("ps2/G.zip", &[("G.iso", 4096)]),
        (
            "dreamcast/H.zip",
            &[
                ("disc.gdi", 90),
                ("track01.bin", RAW),
                ("track02.raw", RAW),
                ("track03.bin", RAW),
            ],
        ),
        ("dreamcast/I.zip", &[("I.cdi", 5000)]),
        ("saturn/J.zip", &[("J.cue", 90), ("J.bin", RAW)]),
        (
            "segacd/K.zip",
            &[("K.cue", 90), ("K.iso", 4096), ("K 02.wav", 99)],
        ),
    ] {
        assert_eq!(one(rel, &zipped(inside)), (vec![rel.into()], vec![]));
    }
    let seven = sevenz_copy(&[("x.cue", b"cue"), ("x.bin", &[1; RAW])]);
    assert_eq!(one("psx/L.7z", &seven), (vec!["psx/L.7z".into()], vec![]));
}

/// All its discs, told by their names: as when organizing.
#[test]
fn the_discs_of_one_game_are_one_game() {
    let discs = zipped(&[
        ("Q (Disc 1).cue", 90),
        ("Q (Disc 1).bin", RAW),
        ("Q (Disc 2).cue", 90),
        ("Q (Disc 2).bin", RAW),
        ("Q.m3u", 30),
    ]);
    assert_eq!(one("psx/Q.zip", &discs).0, ["psx/Q.zip"]);
}

#[test]
fn it_is_measured_as_the_archive_it_is() {
    let tmp = TempDir::new().unwrap();
    let body = zipped(&[("A.cue", 90), ("A.bin", RAW)]);
    put(tmp.path(), "psx/A (USA).zip", &body);
    let scan = scan(tmp.path());
    let rom = &scan.systems[0].roms[0];
    assert_eq!((rom.size, rom.ext.as_str()), (body.len() as u64, "zip"));
    assert!(rom.companions.is_empty());
    assert_eq!(rom.version_group.as_deref(), Some("psx:a (usa)"));
}

#[test]
fn what_is_not_one_game_is_not_listed_and_says_why() {
    let several = "more than one game";
    let none = "no game of this system";
    for (rel, inside, why) in [
        (
            "psx/A.zip",
            &[("A.iso", 4096), ("B.iso", 4096)][..],
            several,
        ),
        (
            "psx/B.zip",
            &[("A.cue", 9), ("A.bin", RAW), ("B.cue", 9), ("B.bin", RAW)],
            several,
        ),
        // One of the two lacks its sheet.
        (
            "psx/C.zip",
            &[("A.cue", 9), ("A.bin", RAW), ("B.bin", RAW)],
            several,
        ),
        ("psx/D.zip", &[("A.cue", 9), ("A.chd", 99)], several),
        ("psp/E.zip", &[("A.iso", 4096), ("B.pbp", 99)], several),
        // Of another system.
        ("psx/F.zip", &[("game.gba", 4096)], none),
        ("psx/G.zip", &[("sonic.bin", 1 << 20)], none),
        ("psp/H.zip", &[("A.cue", 9), ("A.bin", RAW)], none),
        ("psx/I.zip", &[("disc.gdi", 9), ("track01.bin", RAW)], none),
        ("psx/J.zip", &[("A.cue", 9)], none),
        ("psx/K.zip", &[("readme.txt", 9)], none),
        ("psx/L.zip", &[("A.zip", 99)], none),
        ("psx/N.zip", &[("A.iso", 0)], none),
    ] {
        let (games, said) = one(rel, &zipped(inside));
        assert_eq!(games, Vec::<String>::new(), "{rel}");
        assert!(
            matches!(&said[..], [w] if w.contains(why)),
            "{rel} {said:?}"
        );
    }
}

#[test]
fn one_that_does_not_open_says_so() {
    let locked = zip_crafted(&[ZipSpec::new("A.iso", &[1; 4096], ZipMethod::Stored).aes(0)]);
    let whole = zipped(&[("A.iso", 4096)]);
    let climbs = zipped(&[("../A.iso", 4096)]);
    for (rel, body, why) in [
        ("psp/A.zip", locked, "password"),
        ("psp/B.zip", whole[..whole.len() / 2].to_vec(), "damaged"),
        ("psp/C.7z", sevenz_file(b"x", b"nothing"), "damaged"),
        ("psp/D.zip", b"<html>not found</html>".to_vec(), "damaged"),
        ("psp/E.zip", climbs, "damaged"),
    ] {
        let (games, said) = one(rel, &body);
        assert_eq!(games, Vec::<String>::new(), "{rel}");
        assert!(
            matches!(&said[..], [w] if w.contains(why)),
            "{rel} {said:?}"
        );
    }
}

/// It is looked at, and nothing was left unread: a game that is gone is
/// still told to be gone.
#[test]
fn a_reason_is_no_folder_left_unread() {
    let tmp = TempDir::new().unwrap();
    put(tmp.path(), "psx/A.zip", &zipped(&[("a.gba", 9)]));
    assert!(scan(tmp.path())
        .warnings
        .iter()
        .all(|w| w.missing_reference));
}

#[test]
fn a_bios_is_no_game_and_is_not_told() {
    let nothing = (Vec::<String>::new(), Vec::<String>::new());
    let bios = zipped(&[("scph1001.bin", 512 * 1024)]);
    assert_eq!(one("psx/bios set.zip", &bios), nothing);
    let boot = zipped(&[("dc_boot.bin", 2352 * 8), ("dc_flash.bin", 2352 * 8)]);
    assert_eq!(one("dreamcast/dc.zip", &boot), nothing);
}

/// Systems whose archives are games by their name are not opened, and those
/// that take none still take none.
#[test]
fn other_systems_are_as_they_were() {
    assert_eq!(one("gba/A.zip", b"anything").0, ["gba/A.zip"]);
    let nothing = (Vec::<String>::new(), Vec::<String>::new());
    let wii = zipped(&[("A.iso", 4096)]);
    assert_eq!(one("wii/A.zip", &wii), nothing);
    assert_eq!(one("psx/A.rar", b"Rar!\x1a\x07\x00"), nothing);
}

/// An archive beside a game in its folder changes nothing of that folder.
#[test]
fn a_game_folder_keeps_its_game() {
    let iso = zipped(&[("E.iso", 4096)]);
    let tmp = TempDir::new().unwrap();
    put(tmp.path(), "psp/E/E.iso", &[1; 4096]);
    put(tmp.path(), "psp/E/textures.zip", &zipped(&[("a.png", 9)]));
    put(tmp.path(), "psp/E/Updates/u.pbp", &[1; 9]);
    put(tmp.path(), "psp/P/P.zip", &iso);
    put(tmp.path(), "psp/P/Updates/u.pbp", &[1; 9]);
    let scan = scan(tmp.path());
    assert_eq!(games(&scan), ["psp/E.iso", "psp/P.zip"]);
    assert!(scan.systems[0].roms.iter().all(|r| r.children.len() == 1));
}

/// With somewhere to keep notes, an archive that did not change is not
/// opened again, one that changed is.
#[test]
fn an_archive_that_did_not_change_is_not_opened_again() {
    let tmp = TempDir::new().unwrap();
    let notes = TempDir::new().unwrap();
    let how = ScanOptions {
        archive_notes: Some(notes.path().join("cache.sqlite3")),
        ..ScanOptions::default()
    };
    let body = zipped(&[("A.iso", 4096)]);
    put(tmp.path(), "psp/A.zip", &body);
    put(tmp.path(), "psp/B.zip", &zipped(&[("b.gba", 9)]));
    let first = scan_how(tmp.path(), &how);
    assert_eq!(games(&first), ["psp/A.zip"]);
    assert_eq!(first.warnings.len(), 1);

    // Its bytes are gone, and its size and its date are as they were.
    let path = tmp.path().join("psp/A.zip");
    let date = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::write(&path, vec![0; body.len()]).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(date).unwrap();
    assert_eq!(scan_how(tmp.path(), &how), first);
    assert_eq!(games(&scan(tmp.path())), Vec::<String>::new());

    std::fs::write(&path, b"another").unwrap();
    assert_eq!(games(&scan_how(tmp.path(), &how)), Vec::<String>::new());
}
