//! Pictures that Coverly 0.6.0 put where the frontend does not look, or
//! that were right until the frontend made its own folder (devices spec
//! V18): they count, and they are listed to be moved.

mod common;

use std::path::Path;

use coverly_core::art::{resolve_art, ArtState, SystemArt};
use coverly_core::profiles::{fit_to_root, Media};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

use common::{profile, touch, write};

fn resolve(root: &Path, id: &str) -> Vec<SystemArt> {
    let db = SystemDb::builtin();
    let p = fit_to_root(&profile(id), root, &db);
    let scan = scan_library(root, &p, &db, &ScanOptions::default());
    resolve_art(&scan, &p, &db, &Media::ALL)
}

fn rel(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap();
    rel.to_string_lossy().replace('\\', "/")
}

/// Where the cover of `game` (`folder/stem`) is: a path, or `-` when it is
/// missing and `x` when the layout has no place for it.
fn cover(root: &Path, art: &[SystemArt], game: &str) -> String {
    let (folder, stem) = game.rsplit_once('/').unwrap();
    let rom = (art.iter().filter(|s| s.scan.folder_name == folder))
        .flat_map(|s| &s.roms)
        .find(|r| r.rom.stem == stem)
        .unwrap_or_else(|| panic!("{game}"));
    match &rom.art[&Media::Cover] {
        ArtState::Present { path } => rel(root, path),
        ArtState::Missing => "-".into(),
        ArtState::Unsupported => "x".into(),
    }
}

/// `from -> to` of every picture listed to be moved.
fn moves(root: &Path, art: &[SystemArt]) -> Vec<String> {
    let mut out: Vec<String> = (art.iter().flat_map(|s| &s.misplaced))
        .map(|m| format!("{} -> {}", rel(root, &m.from), rel(root, &m.to)))
        .collect();
    out.sort();
    out
}

fn orphans(root: &Path, art: &[SystemArt]) -> Vec<String> {
    (art.iter().flat_map(|s| &s.orphans))
        .map(|p| rel(root, p))
        .collect()
}

#[test]
fn a_cover_of_0_6_0_is_present_and_listed() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for f in ["a2600/Pong.a26", "gamecube/Pikmin.iso", "snes/Zelda.sfc"] {
        write(root, &format!("ROMs/{f}"), "rom");
    }
    touch(root, "downloaded_media/a2600/covers/Pong.jpg");
    touch(root, "downloaded_media/gamecube/covers/Pikmin.png");
    touch(root, "downloaded_media/snes/covers/Zelda.png");
    touch(root, "downloaded_media/a2600/covers/Gone.png");
    let art = resolve(root, "esde");
    let old = "downloaded_media/a2600/covers/Pong.jpg";
    assert_eq!(cover(root, &art, "a2600/Pong"), old);
    assert_eq!(
        moves(root, &art),
        [
            "downloaded_media/a2600/covers/Pong.jpg -> downloaded_media/atari2600/covers/Pong.jpg",
            "downloaded_media/gamecube/covers/Pikmin.png -> downloaded_media/gc/covers/Pikmin.png",
        ]
    );
    // A picture of no game is said as before, and never moves.
    let gone = "downloaded_media/a2600/covers/Gone.png";
    assert_eq!(orphans(root, &art), [gone]);

    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, "ROMS/SFC/Zelda.sfc", "rom");
    touch(root, "MUOS/info/catalogue/snes/box/Zelda.png");
    let art = resolve(root, "muos");
    assert_eq!(
        moves(root, &art),
        ["MUOS/info/catalogue/snes/box/Zelda.png -> \
          MUOS/info/catalogue/Nintendo SNES - SFC/box/Zelda.png"]
    );
}

#[test]
fn the_right_place_wins_when_both_have_it() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, "ROMs/a2600/Pong.a26", "rom");
    touch(root, "downloaded_media/a2600/covers/Pong.png");
    touch(root, "downloaded_media/atari2600/covers/Pong.png");
    let art = resolve(root, "esde");
    let right = "downloaded_media/atari2600/covers/Pong.png";
    assert_eq!(cover(root, &art, "a2600/Pong"), right);
    assert!(moves(root, &art).is_empty());
    assert!(orphans(root, &art).is_empty());
}

#[test]
fn a_cover_that_is_right_for_another_game_stays() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for f in [
        "megadrive/Sonic.md",
        "genesis/Sonic.md",
        "genesis/Ristar.md",
    ] {
        write(root, &format!("ROMs/{f}"), "rom");
    }
    touch(root, "downloaded_media/megadrive/covers/Sonic.png");
    touch(root, "downloaded_media/megadrive/covers/Ristar.png");
    let art = resolve(root, "esde");
    let sonic = "downloaded_media/megadrive/covers/Sonic.png";
    assert_eq!(cover(root, &art, "megadrive/Sonic"), sonic);
    assert_eq!(cover(root, &art, "genesis/Sonic"), "-");
    let ristar = "downloaded_media/megadrive/covers/Ristar.png";
    let moved = format!("{ristar} -> downloaded_media/genesis/covers/Ristar.png");
    assert_eq!(moves(root, &art), [moved]);
    // The same when only that game is looked at.
    let db = SystemDb::builtin();
    let p = fit_to_root(&profile("esde"), root, &db);
    let mut scan = scan_library(root, &p, &db, &ScanOptions::default());
    scan.systems.retain(|s| s.folder_name == "genesis");
    let art = resolve_art(&scan, &p, &db, &[Media::Cover]);
    assert_eq!(cover(root, &art, "genesis/Sonic"), "-");
}

#[test]
fn a_system_without_a_place_keeps_the_covers_it_has() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for stem in ["A", "B"] {
        write(root, &format!("ROMS/PS2/{stem}.iso"), "rom");
    }
    let a = "MUOS/info/catalogue/ps2/box/A.png";
    touch(root, a);
    let art = resolve(root, "muos");
    assert_eq!(cover(root, &art, "PS2/A"), a);
    assert_eq!(cover(root, &art, "PS2/B"), "x");
    assert!(moves(root, &art).is_empty() && orphans(root, &art).is_empty());
}

#[test]
fn esde_makes_its_folder_after_a_fill() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for f in ["atari2600/Pong.a26", "a2600/Pitfall.a26", "snes/Zelda.sfc"] {
        write(root, &format!("ROMs/{f}"), "rom");
    }
    // What this version wrote, and what 0.6.0 did.
    for f in [
        "atari2600/covers/Pong",
        "a2600/covers/Pitfall",
        "snes/covers/Zelda",
    ] {
        touch(root, &format!("downloaded_media/{f}.png"));
    }
    let listed = |root: &Path| moves(root, &resolve(root, "esde"));
    assert_eq!(listed(root).len(), 1);
    write(
        root,
        "ES-DE/settings/es_settings.xml",
        "<?xml version=\"1.0\"?>",
    );
    let moved = |from: &str, to: &str| {
        format!("downloaded_media/{from}.png -> ES-DE/downloaded_media/{to}.png")
    };
    assert_eq!(
        listed(root),
        [
            moved("a2600/covers/Pitfall", "atari2600/covers/Pitfall"),
            moved("atari2600/covers/Pong", "atari2600/covers/Pong"),
            moved("snes/covers/Zelda", "snes/covers/Zelda"),
        ]
    );
    // It is told to keep them somewhere else: they count, nothing moves.
    let text = "<string name=\"MediaDirectory\" value=\"/storage/other\" />";
    write(root, "ES-DE/settings/es_settings.xml", text);
    let art = resolve(root, "esde");
    assert!(moves(root, &art).is_empty());
    for game in ["atari2600/Pong", "a2600/Pitfall", "snes/Zelda"] {
        assert_ne!(cover(root, &art, game), "-", "{game}");
    }
}

#[test]
fn retroarch_makes_its_folder_after_a_fill() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, "a2600/Pong & Co.a26", "rom");
    let there = "thumbnails/Atari - 2600/Named_Boxarts/Pong _ Co.png";
    touch(root, there);
    assert!(moves(root, &resolve(root, "retroarch")).is_empty());
    common::mkdir(root, "RetroArch/playlists");
    let art = resolve(root, "retroarch");
    assert_eq!(cover(root, &art, "a2600/Pong & Co"), there);
    assert_eq!(moves(root, &art), [format!("{there} -> RetroArch/{there}")]);
}

#[test]
fn a_copy_of_the_layout_counts_them_too() {
    use coverly_core::profiles::custom::ProfileFile;
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for f in ["a2600/Pong.a26", "genesis/Sonic.md", "megadrive/Sonic.md"] {
        write(root, &format!("ROMs/{f}"), "rom");
    }
    write(root, "ROMS/SFC/Zelda.sfc", "rom");
    let pong = "downloaded_media/a2600/covers/Pong.png";
    let zelda = "MUOS/info/catalogue/snes/box/Zelda.png";
    let sonic = "downloaded_media/megadrive/covers/Sonic.png";
    for f in [pong, zelda, sonic] {
        touch(root, f);
    }
    let db = SystemDb::builtin();
    let copy = |id: &str| {
        let mut file = ProfileFile::from_profile(&profile(id));
        file.id = "mine".into();
        let p = fit_to_root(&file.to_profile(), root, &db);
        let scan = scan_library(root, &p, &db, &ScanOptions::default());
        resolve_art(&scan, &p, &db, &[Media::Cover])
    };
    assert_eq!(cover(root, &copy("muos"), "SFC/Zelda"), zelda);
    let esde = copy("esde");
    assert_ne!(cover(root, &esde, "a2600/Pong"), "-");
    assert_eq!(cover(root, &esde, "megadrive/Sonic"), sonic);
    assert_eq!(cover(root, &esde, "genesis/Sonic"), "-");
}
