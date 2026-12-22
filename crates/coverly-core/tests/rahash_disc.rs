//! RetroAchievements disc hashes (tanda D spec §4): PlayStation,
//! PlayStation 2, Sega CD and Saturn, and single-entry zips. Images are the
//! ported rcheevos generators; expected values are copied from rcheevos
//! `test/hash/test_rc_hash_disc.c` at commit `5af87f64` (MIT, Copyright (c)
//! 2018 RetroAchievements.org).

#[path = "rahash_data/mod.rs"]
mod rahash_data;

use std::io::Write;
use std::path::{Path, PathBuf};

use coverly_core::identify::rahash::{hash_path, hash_zip_entry, RaAlgo, RaHash};
use rahash_data::*;

fn hashed(s: &str) -> RaHash {
    RaHash::Hashed(s.to_string())
}

/// `game.bin` plus a cue sheet naming it; the cue's path.
fn with_cue(dir: &Path, bin: &[u8], mode: &str) -> PathBuf {
    std::fs::write(dir.join("game.bin"), bin).unwrap();
    let cue = dir.join("game.cue");
    std::fs::write(
        &cue,
        format!("FILE \"game.bin\" BINARY\n  TRACK 01 {mode}\n    INDEX 01 00:00:00\n"),
    )
    .unwrap();
    cue
}

#[test]
fn psx_boot_in_root() {
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &psx_bin("SLUS_007.45", 0x07D800), "MODE1/2048");
    assert_eq!(
        hash_path(RaAlgo::Psx, &cue).unwrap(),
        hashed("db433fb038cde4fb15c144e8c7dea6e3")
    );
    // An extra backslash after the prefix changes nothing.
    let dir2 = tempfile::tempdir().unwrap();
    let cue2 = with_cue(
        dir2.path(),
        &psx_bin("\\SLUS_007.45", 0x07D800),
        "MODE1/2048",
    );
    assert_eq!(
        hash_path(RaAlgo::Psx, &cue2).unwrap(),
        hashed("db433fb038cde4fb15c144e8c7dea6e3")
    );
}

#[test]
fn psx_boot_in_subfolder() {
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(
        dir.path(),
        &psx_bin("bin\\SCES_012.37", 0x07D800),
        "MODE1/2048",
    );
    assert_eq!(
        hash_path(RaAlgo::Psx, &cue).unwrap(),
        hashed("674018e23a4052113665dfb264e9c2fc")
    );
}

#[test]
fn psx_fallback_psx_exe_and_exe_size_from_header() {
    let binary_size: u32 = 0x12000;
    let sectors = binary_size.div_ceil(2048) + 20;
    let mut image = iso9660_bin(sectors, "HOMEBREW");
    let exe = iso9660_file(&mut image, "PSX.EXE", None, binary_size as usize);
    image[exe..exe + 8].copy_from_slice(b"PS-X EXE");
    image[exe + 28..exe + 32].copy_from_slice(&(binary_size - 2048).to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &image, "MODE1/2048");
    assert_eq!(
        hash_path(RaAlgo::Psx, &cue).unwrap(),
        hashed("e494c79a7315be0dc3e8571c45df162c")
    );
}

#[test]
fn psx_2352_bin_via_cue() {
    let iso = psx_bin("SLUS_007.45", 0x07D800);
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &to_mode2_2352(&iso), "MODE2/2352");
    assert_eq!(
        hash_path(RaAlgo::Psx, &cue).unwrap(),
        hashed("db433fb038cde4fb15c144e8c7dea6e3")
    );
}

#[test]
fn ps2_boot2() {
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("game.iso");
    std::fs::write(&iso, ps2_bin("SLUS_200.64", 0x07D800)).unwrap();
    assert_eq!(
        hash_path(RaAlgo::Ps2, &iso).unwrap(),
        hashed("01a517e4ad72c6c2654d1b839be7579d")
    );
}

#[test]
fn segacd_and_saturn_first_512_bytes() {
    for (marker, md5) in [
        (&b"SEGADISCSYSTEM  "[..], "574498e1453cb8934df60c4ab906e783"),
        (&b"SEGA SEGASATURN "[..], "4cd9c8e41cd8d137be15bbe6a93ae1d8"),
    ] {
        let mut image = generic(512);
        image[..16].copy_from_slice(marker);
        // A real image holds whole sectors: pad the generated head.
        image.resize(2048 * 20, 0);
        let dir = tempfile::tempdir().unwrap();
        let cue = with_cue(dir.path(), &image, "MODE1/2048");
        assert_eq!(hash_path(RaAlgo::SegaCdSaturn, &cue).unwrap(), hashed(md5));
        let iso = dir.path().join("game.iso");
        std::fs::write(&iso, &image).unwrap();
        assert_eq!(hash_path(RaAlgo::SegaCdSaturn, &iso).unwrap(), hashed(md5));
    }
    let mut plain = generic(512);
    plain.resize(2048 * 20, 0);
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &plain, "MODE1/2048");
    assert_eq!(
        hash_path(RaAlgo::SegaCdSaturn, &cue).unwrap(),
        RaHash::Unsupported
    );
}

#[test]
fn system_cnf_long_and_hostile() {
    // No BOOT line and no PSX.EXE.
    let mut image = iso9660_bin(40, "X");
    let cnf = b"TCB=4\nEVENT=10\n";
    iso9660_file(&mut image, "SYSTEM.CNF", Some(cnf), cnf.len());
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &image, "MODE1/2048");
    assert_eq!(hash_path(RaAlgo::Psx, &cue).unwrap(), RaHash::Unsupported);

    // A 300-character boot path is cut at 63 like rcheevos; no panic.
    let long = "A".repeat(300);
    let mut image = iso9660_bin(40, "X");
    let cnf = format!("BOOT = cdrom:\\{long};1\n");
    iso9660_file(&mut image, "SYSTEM.CNF", Some(cnf.as_bytes()), cnf.len());
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &image, "MODE1/2048");
    assert_eq!(hash_path(RaAlgo::Psx, &cue).unwrap(), RaHash::Unsupported);

    // A directory record pointing at itself, deep paths and multibyte
    // junk: bounded, no panic.
    let mut image = iso9660_bin(40, "X");
    let cnf = "BOOT=cdrom:\\A\\A\\A\\A\\A\\A\\A\\A\\A\\A\\X;1\nBOOT=é\n".to_string();
    iso9660_file(&mut image, "SYSTEM.CNF", Some(cnf.as_bytes()), cnf.len());
    let root = 17 * 2048;
    let mut at = root;
    while image[at] != 0 {
        at += image[at] as usize;
    }
    image[at] = 49;
    image[at + 2] = 17;
    image[at + 25] = 2;
    image[at + 32] = 1;
    image[at + 33] = b'A';
    let dir = tempfile::tempdir().unwrap();
    let cue = with_cue(dir.path(), &image, "MODE1/2048");
    assert_eq!(hash_path(RaAlgo::Psx, &cue).unwrap(), RaHash::Unsupported);

    // Extents beyond the image.
    let mut image = psx_bin("SLUS_007.45", 0x07D800);
    image.truncate(30 * 2048);
    let dir = tempfile::tempdir().unwrap();
    let iso = dir.path().join("cut.iso");
    std::fs::write(&iso, &image).unwrap();
    let _ = hash_path(RaAlgo::Psx, &iso).unwrap();

    // A cue naming a file outside its folder is refused.
    let dir = tempfile::tempdir().unwrap();
    let cue = dir.path().join("evil.cue");
    std::fs::write(
        &cue,
        "FILE \"../x.bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n",
    )
    .unwrap();
    assert_eq!(hash_path(RaAlgo::Psx, &cue).unwrap(), RaHash::Unsupported);
}

fn zip_of(entries: &[(&str, &[u8])]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("game.zip");
    let f = std::fs::File::create(&p).unwrap();
    let mut w = zip::ZipWriter::new(f);
    for (name, bytes) in entries {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(bytes).unwrap();
    }
    w.finish().unwrap();
    (dir, p)
}

#[test]
fn zip_single_entry_equals_raw() {
    let rom = nes(32, true);
    let (_d, p) = zip_of(&[("Game (USA).nes", &rom)]);
    assert_eq!(
        hash_zip_entry(RaAlgo::Nes, &p).unwrap(),
        hashed("6a2305a2b6675a97ff792709be1ca857")
    );
}

#[test]
fn zip_two_entries_unsupported() {
    let rom = nes(32, false);
    let (_d, p) = zip_of(&[("a.nes", &rom), ("b.nes", &rom)]);
    assert_eq!(
        hash_zip_entry(RaAlgo::Nes, &p).unwrap(),
        RaHash::Unsupported
    );
    let (_d2, p2) = zip_of(&[("a.nes", &rom)]);
    assert_eq!(
        hash_zip_entry(RaAlgo::Arcade, &p2).unwrap(),
        RaHash::Unsupported
    );
}
