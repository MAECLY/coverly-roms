//! What a file is, from its first bytes (devices spec V12).

#[path = "devices_fx/mod.rs"]
mod devices_fx;

use std::sync::atomic::AtomicBool;

use coverly_core::archive::testing::{sevenz_copy, zip_with, ZipMethod};
use coverly_core::consoles::testing::{nsp, wii_wad};
use coverly_core::devices::evidence::{
    cheap_evidence, full_evidence, Evidence, FileEvidence, PREFIX,
};
use coverly_core::disc::testing::{ps2_iso, psx_track};
use devices_fx::{chd, noise, Counted};

/// The evidence, and how many bytes it took.
fn of(system: &str, name: &str, bytes: &[u8]) -> (Vec<Evidence>, usize) {
    let mut src = Counted::new(bytes);
    let found = cheap_evidence(system, name, &mut src, bytes.len() as u64).unwrap();
    (found, src.read)
}

fn prefix(bytes: &[u8]) -> Evidence {
    Evidence::Prefix {
        crc32: crc32fast::hash(&bytes[..bytes.len().min(PREFIX)]),
    }
}

#[test]
fn a_cartridge_gives_its_start() {
    let rom = noise(4 << 20);
    let (found, read) = of("gba", "a.gba", &rom);
    assert_eq!(found, [prefix(&rom)]);
    assert!(read <= PREFIX + 4096, "{read}");
}

#[test]
fn a_small_file_is_read_once() {
    let rom = noise(40 << 10);
    let (found, read) = of("nes", "a.nes", &rom);
    assert_eq!(
        found,
        [Evidence::Prefix {
            crc32: crc32fast::hash(&rom)
        }]
    );
    assert_eq!(read, rom.len());
    assert_eq!(of("nes", "empty.nes", &[]).0, [prefix(&[])]);
}

#[test]
fn one_file_zip_gives_what_it_lists() {
    let rom = noise(1 << 20);
    let zip = zip_with(&[("a.gba", &rom, ZipMethod::Deflate)]);
    let (found, read) = of("gba", "a.zip", &zip);
    let listed = Evidence::Listed {
        crc32: crc32fast::hash(&rom),
        size: 1_048_576,
    };
    assert_eq!(found, [listed]);
    assert!(read < 128 << 10, "{read}");
}

#[test]
fn a_zip_with_several_files_gives_its_start() {
    let names = ["1.bin", "2.bin", "3.bin", "4.bin", "5.bin"];
    let zip = zip_with(&names.map(|n| (n, n.as_bytes(), ZipMethod::Stored)));
    assert_eq!(of("mame", "a.zip", &zip).0, [prefix(&zip)]);
    // One that is a licence says nothing either.
    let zip = zip_with(&[("a.rap", b"0123456789abcdef", ZipMethod::Stored)]);
    assert_eq!(of("ps3", "a.zip", &zip).0, [prefix(&zip)]);
    // And neither does what is not an archive.
    let odd = noise(5000);
    assert_eq!(of("gba", "a.zip", &odd).0, [prefix(&odd)]);
}

#[test]
fn a_7z_gives_what_it_lists() {
    let rom = noise(300_000);
    let (found, read) = of("gba", "a.7z", &sevenz_copy(&[("a.gba", &rom)]));
    let listed = Evidence::Listed {
        crc32: crc32fast::hash(&rom),
        size: 300_000,
    };
    assert_eq!(found, [listed]);
    assert!(read < 128 << 10, "{read}");
}

#[test]
fn a_whole_chd_gives_its_sha1() {
    let (found, read) = of("psx", "a.chd", &chd(0xAB, 300_000));
    let sha1 = "AB".repeat(20);
    assert_eq!(found, [Evidence::Chd { sha1 }]);
    assert!(read < 4096, "{read}");
}

#[test]
fn a_cut_chd_does_not() {
    let whole = chd(0xAB, 300_000);
    for left in [whole.len() - 100, 200_000, 60] {
        let cut = &whole[..left];
        assert_eq!(of("psx", "a.chd", cut).0, [prefix(cut)], "{left}");
    }
    // Its map was never written.
    let mut unfinished = whole;
    unfinished[40..48].fill(0);
    let found = of("psx", "a.chd", &unfinished).0;
    assert_eq!(found, [prefix(&unfinished)]);
}

#[test]
fn an_uncompressed_or_old_chd_gives_its_start() {
    let mut plain = chd(0xAB, 1000);
    plain[16..20].fill(0);
    assert_eq!(of("psx", "a.chd", &plain).0, [prefix(&plain)]);
    let mut old = chd(0xAB, 1000);
    old[8..16].copy_from_slice(&[0, 0, 0, 108, 0, 0, 0, 4]);
    assert_eq!(of("psx", "a.chd", &old).0, [prefix(&old)]);
}

#[test]
fn a_switch_file_gives_title_and_version() {
    let ticket = "0100abcd12340000000000000000000b.tik";
    let good = nsp(&[(ticket, &[1; 704]), ("b.nca", &[5; 5000])]).bytes();
    let (found, _) = of("switch", "a.nsp", &good);
    assert!(
        matches!(&found[0], Evidence::Title { id, .. } if id == "0100ABCD12340000"),
        "{found:?}"
    );
    assert_eq!(found[1..], [prefix(&good)]);
    // The name of the file proves nothing.
    let anonymous = nsp(&[("b.nca", &[5; 5000])]).bytes();
    let (found, _) = of("switch", "A [0100ABCD12340000][v0].nsp", &anonymous);
    assert_eq!(found, [prefix(&anonymous)]);
    // Nor does a package of another console.
    let wad = wii_wad(0x0001_0001_5741_4245).bytes();
    assert_eq!(of("switch", "a.wad", &wad).0, [prefix(&wad)]);
}

#[test]
fn a_disc_gives_its_serial() {
    let track = psx_track(true, "cdrom:\\SLUS_008.62;1");
    let (found, read) = of("psx", "a.bin", &track);
    let serial = Evidence::Serial {
        id: "SLUS-00862".into(),
        disc: None,
    };
    assert_eq!(found, [serial, prefix(&track)]);
    assert!(read < 1 << 20, "{read}");
    // A disc of another console in this folder is not named by it.
    let ps2 = ps2_iso();
    assert_eq!(of("psx", "a.iso", &ps2).0, [prefix(&ps2)]);
    // And a cartridge is not a disc.
    assert_eq!(of("megadrive", "a.bin", &track).0, [prefix(&track)]);
}

#[test]
fn keys_are_never_opened() {
    for name in ["a.rap", "a.rap.bak", "a (1).rap"] {
        assert_eq!(of("ps3", name, &[1; 16]), (vec![], 0), "{name}");
    }
}

#[test]
fn a_read_error_is_an_error() {
    for (system, name) in [
        ("gba", "a.gba"),
        ("gba", "a.zip"),
        ("gba", "a.7z"),
        ("psx", "a.chd"),
        ("psx", "a.bin"),
        ("switch", "a.nsp"),
    ] {
        let mut src = Counted::new(&noise(1000));
        src.fails = true;
        let read = cheap_evidence(system, name, &mut src, 1000);
        assert!(read.is_err(), "{name}");
    }
    // One that got shorter since it was listed.
    let read = cheap_evidence("gba", "a.gba", &mut Counted::new(&[1; 10]), 20);
    assert!(read.is_err());
}

#[test]
fn a_kind_of_tomorrow_is_skipped() {
    let json = r#"{"at":5,"items":[{"kind":"future","x":1},{"kind":"prefix","crc32":7},{"kind":"whole"}]}"#;
    let known: FileEvidence = serde_json::from_str(json).unwrap();
    let want = FileEvidence {
        at: 5,
        settled: false,
        items: vec![Evidence::Prefix { crc32: 7 }],
    };
    assert_eq!(known, want);
    let again: FileEvidence = serde_json::from_str(&serde_json::to_string(&want).unwrap()).unwrap();
    assert_eq!(again, want);
}

#[test]
fn every_byte_counts_in_the_full_one() {
    let bytes = noise(3 << 20);
    let go = AtomicBool::new(false);
    let full = full_evidence(&mut &bytes[..], 9, &go).unwrap();
    let crc32 = crc32fast::hash(&bytes);
    assert_eq!(full, Evidence::Full { crc32, read_at: 9 });
    let stop = AtomicBool::new(true);
    assert!(full_evidence(&mut &bytes[..], 9, &stop).is_err());
}
