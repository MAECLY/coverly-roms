//! Whether a file is all there (devices spec V51).

#[path = "devices_fx/mod.rs"]
mod devices_fx;

use coverly_core::archive::testing::{sevenz_copy, zip_with, ZipMethod};
use coverly_core::consoles::testing as t;
use coverly_core::devices::whole::looks_whole;
use coverly_core::disc::testing::IsoBuilder;
use devices_fx::{chd, noise, Counted};

const TID: u64 = 0x0004_0000_0012_3400;

fn system(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap() {
        "nsp" | "xci" => "switch",
        "cia" | "3ds" => "3ds",
        "wua" => "wiiu",
        "gba" | "zip" | "7z" => "gba",
        "nes" => "nes",
        "rvz" => "gamecube",
        _ => "psx",
    }
}

fn ask(name: &str, bytes: &[u8], only_track: bool) -> (Option<bool>, usize) {
    let mut src = Counted::new(bytes);
    let len = bytes.len() as u64;
    let whole = looks_whole(system(name), name, &mut src, len, only_track).unwrap();
    (whole, src.read)
}

fn whole(name: &str, bytes: &[u8]) -> Option<bool> {
    ask(name, bytes, true).0
}

fn nsp() -> Vec<u8> {
    t::nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(200_000))]).bytes()
}

/// Without the filler after its last part.
fn xci() -> Vec<u8> {
    let mut xci = t::xci(&["update", "secure"]);
    xci.len = xci.entries[1].end;
    xci.bytes()
}

/// A card of 3DS whose only part is small, cut where that part ends.
fn ncsd() -> Vec<u8> {
    let mut card = t::ncsd("CTR-P-EKJA", TID, true);
    let units = 0x200u32;
    card.put(0x124, &units.to_le_bytes());
    card.len = 0x4000 + u64::from(units) * 0x200;
    card.bytes()
}

/// A disc that says it has `declared` sectors, and has `there`.
fn disc(raw: bool, declared: u32, there: usize) -> Vec<u8> {
    let mut disc = IsoBuilder::new("PLAYSTATION")
        .raw(raw)
        .space_size(declared)
        .build();
    disc.resize(there * if raw { 2352 } else { 2048 }, 0);
    disc
}

fn all() -> Vec<(&'static str, Vec<u8>)> {
    let rom = noise(200_000);
    vec![
        ("a.nsp", nsp()),
        ("a.xci", xci()),
        ("a.cia", t::cia(TID, true, true).bytes()),
        ("a.3ds", ncsd()),
        ("a.wua", t::wua().bytes()),
        ("a.chd", chd(1, 200_000)),
        ("a.zip", zip_with(&[("a.gba", &rom, ZipMethod::Deflate)])),
        ("a.7z", sevenz_copy(&[("a.gba", &rom)])),
        ("a.iso", disc(false, 4_000, 4_000)),
        ("a.bin", disc(true, 4_000, 4_000)),
    ]
}

#[test]
fn a_cut_file_is_not_whole() {
    for (name, good) in all() {
        assert_eq!(whole(name, &good), Some(true), "{name}");
        let third = &good[..good.len() / 3];
        assert_eq!(whole(name, third), Some(false), "{name} at a third");
    }
}

#[test]
fn the_last_block_counts() {
    for (name, good) in all() {
        if name != "a.iso" && name != "a.bin" {
            let cut = &good[..good.len() - 512];
            assert_eq!(whole(name, cut), Some(false), "{name}");
        }
    }
}

#[test]
fn zeros_at_the_end_are_a_cut_package() {
    let mut nsp = nsp();
    let from = nsp.len() - (64 << 10);
    nsp[from..].fill(0);
    assert_eq!(whole("a.nsp", &nsp), Some(false));
}

#[test]
fn a_dump_a_little_short_is_whole() {
    for raw in [false, true] {
        assert_eq!(whole("a.iso", &disc(raw, 4_000, 3_700)), Some(true));
        assert_eq!(whole("a.iso", &disc(raw, 4_000, 3_699)), Some(false));
    }
}

#[test]
fn a_track_of_several_is_unknown() {
    let track = disc(true, 4_000, 1_000);
    assert_eq!(ask("a.bin", &track, false), (None, 0));
}

#[test]
fn cartridges_are_unknown() {
    for name in ["a.gba", "a.nes", "a.rvz", "a"] {
        assert_eq!(ask(name, &noise(5000), true), (None, 0), "{name}");
    }
}

/// The unused end of a card may be there or not.
#[test]
fn a_trimmed_card_is_whole() {
    let mut long = ncsd();
    long.resize(long.len() + 100_000, 0xFF);
    assert_eq!(whole("a.3ds", &long), Some(true));
    let long = t::xci(&["update", "secure"]).bytes();
    assert!(long.len() > xci().len());
    assert_eq!(whole("a.xci", &long), Some(true));
}

#[test]
fn it_reads_little() {
    for (name, good) in all() {
        let (_, read) = ask(name, &good, true);
        // The end of a zip is looked for in its last 64 KiB.
        assert!(read < 66 << 10, "{name}: {read}");
    }
}

#[test]
fn a_read_error_is_an_error() {
    for (name, good) in all() {
        let mut src = Counted::new(&good);
        src.fails = true;
        let read = looks_whole(system(name), name, &mut src, good.len() as u64, true);
        assert!(read.is_err(), "{name}");
    }
}
