mod common;

use std::fs;
use std::path::Path;

use common::{profile, write};
use coverly_core::art::{resolve_art, target_path, ArtState};
use coverly_core::profiles::{detect, fit_to_root, Media, Profile};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

#[test]
fn picking_the_roms_folder_itself_scans_it_directly() {
    // The user picked `…/ROMS`, not the SD root.
    let dir = TempDir::new().unwrap();
    write(dir.path(), "SFC/Zelda (USA).sfc", "z");
    write(dir.path(), "SFC/Imgs/Zelda (USA).png", "png");
    write(dir.path(), "APPS/tool.sh", "t");
    let db = SystemDb::builtin();

    let fitted = fit_to_root(&profile("anbernic-stock"), dir.path(), &db);
    assert_eq!(fitted.roms_root, "");

    let scan = scan_library(dir.path(), &fitted, &db, &ScanOptions::default());
    assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
    let sfc = scan
        .systems
        .iter()
        .find(|s| s.folder_name == "SFC")
        .unwrap();
    assert_eq!(sfc.roms.len(), 1);
    let art = resolve_art(&scan, &fitted, &db, &[Media::Cover]);
    let sfc_art = art.iter().find(|s| s.scan.folder_name == "SFC").unwrap();
    assert!(matches!(
        sfc_art.roms[0].art[&Media::Cover],
        ArtState::Present { .. }
    ));
}

#[test]
fn an_sd_root_keeps_its_roms_root() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ROMS/SFC/Zelda (USA).sfc", "z");
    let fitted = fit_to_root(&profile("anbernic-stock"), dir.path(), &SystemDb::builtin());
    assert_eq!(fitted, profile("anbernic-stock"));
}

#[test]
fn a_folder_without_system_folders_keeps_the_profile() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "Photos/a.jpg", "j");
    let fitted = fit_to_root(&profile("anbernic-stock"), dir.path(), &SystemDb::builtin());
    assert_eq!(fitted, profile("anbernic-stock"));
}

#[test]
fn profiles_with_art_outside_system_folders_are_never_fitted() {
    // ES-DE keeps art in `{root}/downloaded_media`: scanning the ROMs
    // folder alone would look for art in the wrong place.
    let dir = TempDir::new().unwrap();
    write(dir.path(), "snes/Zelda (USA).sfc", "z");
    let fitted = fit_to_root(&profile("esde"), dir.path(), &SystemDb::builtin());
    assert_eq!(fitted.roms_root, "ROMs");
}

/// Where the art of `system` goes on the card at `root`, and the other
/// places it may already be in.
fn art_places(id: &str, root: &Path, system: &str, folder: &str) -> (String, Vec<String>) {
    let db = SystemDb::builtin();
    let p = fit_to_root(&profile(id), root, &db);
    let place = |p: &Profile| {
        let dir = root.join(&p.roms_root).join(folder);
        let system = db.get(system).unwrap();
        let path = target_path(root, p, &dir, system, Path::new(""), "x", Media::Cover).unwrap();
        let dir = path.parent().unwrap().parent().unwrap();
        let rel = dir.strip_prefix(root).unwrap();
        rel.to_string_lossy().replace('\\', "/")
    };
    let now = place(&p);
    let mut old = Vec::new();
    for template in p.old_slots.get(&Media::Cover).into_iter().flatten() {
        let mut p = p.clone();
        p.slots.get_mut(&Media::Cover).unwrap().template = template.clone();
        let there = place(&p);
        if there != now && !old.contains(&there) {
            old.push(there);
        }
    }
    (now, old)
}

fn esde(root: &Path) -> (String, Vec<String>) {
    art_places("esde", root, "a2600", "atari2600")
}

fn media_setting(root: &Path, dir: &str) {
    let text = format!(
        "<?xml version=\"1.0\"?>\n<bool name=\"A\" value=\"true\" />\n\
         <string name=\"MediaDirectory\" value=\"{dir}\" />\n<string name=\"Z\" value=\"\" />\n"
    );
    write(root, "ES-DE/settings/es_settings.xml", &text);
}

#[test]
fn esde_with_its_folder_keeps_the_art_there() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    write(root, "downloaded_media/a2600/covers/x.png", "p");
    write(root, "ES-DE/gamelists/snes/gamelist.xml", "g");
    let want = (
        "ES-DE/downloaded_media/atari2600".to_string(),
        vec![
            "ES-DE/downloaded_media/a2600".to_string(),
            "downloaded_media/atari2600".into(),
            "downloaded_media/a2600".into(),
        ],
    );
    assert_eq!(esde(root), want);
    // Its default, written or not.
    media_setting(root, "");
    assert_eq!(esde(root), want);
    // A name that never changed is only in another root.
    let (now, old) = art_places("esde", root, "snes", "snes");
    assert_eq!(now, "ES-DE/downloaded_media/snes");
    assert_eq!(old, ["downloaded_media/snes"]);
}

#[test]
fn esde_without_its_folder_keeps_the_media_there_is() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    assert_eq!(esde(root).0, "ES-DE/downloaded_media/atari2600");
    write(root, "downloaded_media/snes/covers/x.png", "p");
    let (now, old) = esde(root);
    assert_eq!(now, "downloaded_media/atari2600");
    assert!(old.contains(&"downloaded_media/a2600".into()));
}

#[test]
fn another_media_folder_is_respected() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("ES-DE/downloaded_media")).unwrap();
    let inside = root.join("Media/Art").to_string_lossy().replace('\\', "/");
    media_setting(root, &inside);
    let (now, old) = esde(root);
    assert_eq!(now, "Media/Art/atari2600");
    for there in ["ES-DE/downloaded_media/atari2600", "downloaded_media/a2600"] {
        assert!(old.contains(&there.to_string()), "{old:?}");
    }
    let fit = || fit_to_root(&profile("esde"), root, &SystemDb::builtin());
    assert!(!fit().art_elsewhere);
    // Outside, or written as ES-DE does: nothing is known of that place.
    let up = format!("{inside}/../../../x");
    for other in [
        "/storage/1234-ABCD/media",
        "~/media",
        "%ESPATH%/media",
        up.as_str(),
    ] {
        media_setting(root, other);
        assert_eq!(esde(root).0, "downloaded_media/a2600", "{other}");
        assert!(fit().art_elsewhere, "{other}");
    }
}

#[test]
fn odd_settings_of_esde_are_ignored() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let inside = root.join("Art").to_string_lossy().replace('\\', "/");
    let file = root.join("ES-DE/settings/es_settings.xml");
    let line = format!("<string name=\"MediaDirectory\" value=\"{inside}\" />");
    media_setting(root, &inside);
    assert_eq!(esde(root).0, "Art/atari2600");
    let long = format!("{line}<!--{}-->", "x".repeat(1024 * 1024));
    let doctype = format!("<!DOCTYPE x>{line}");
    for text in [long.as_str(), "not xml <<<", doctype.as_str(), ""] {
        fs::write(&file, text).unwrap();
        assert_eq!(esde(root).0, "ES-DE/downloaded_media/atari2600");
    }
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(esde(root).0, "ES-DE/downloaded_media/atari2600");
    #[cfg(unix)]
    {
        fs::remove_dir(&file).unwrap();
        write(root, "real.xml", &line);
        std::os::unix::fs::symlink(root.join("real.xml"), &file).unwrap();
        assert_eq!(esde(root).0, "ES-DE/downloaded_media/atari2600");
    }
}

#[test]
fn retroarch_with_its_folder_keeps_the_art_there() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let name = "Atari - 2600";
    let at = || art_places("retroarch", root, "a2600", "a2600");
    // A folder of that name says nothing by itself.
    fs::create_dir_all(root.join("RetroArch/roms")).unwrap();
    assert_eq!(at(), (format!("thumbnails/{name}"), vec![]));
    for mark in ["playlists", "saves", "thumbnails"] {
        fs::create_dir_all(root.join("RetroArch").join(mark)).unwrap();
        let old = vec![format!("thumbnails/{name}")];
        assert_eq!(at(), (format!("RetroArch/thumbnails/{name}"), old));
        fs::remove_dir(root.join("RetroArch").join(mark)).unwrap();
    }
}

#[test]
fn fitting_twice_changes_nothing() {
    let dir = TempDir::new().unwrap();
    let db = SystemDb::builtin();
    fs::create_dir_all(dir.path().join("ES-DE")).unwrap();
    fs::create_dir_all(dir.path().join("RetroArch/saves")).unwrap();
    for id in ["esde", "retroarch", "muos", "batocera"] {
        let once = fit_to_root(&profile(id), dir.path(), &db);
        assert_eq!(fit_to_root(&once, dir.path(), &db), once, "{id}");
    }
    // A copy is the user's: its places are what its file says.
    let mut copy = profile("esde");
    copy.id = "mine".into();
    assert_eq!(fit_to_root(&copy, dir.path(), &db), copy);
}

#[test]
fn a_card_is_still_known_after_its_covers_moved() {
    let found = |files: &[&str]| {
        let dir = TempDir::new().unwrap();
        for f in files {
            write(dir.path(), f, "x");
        }
        detect(dir.path()).first().map(|d| d.profile_id.clone())
    };
    let esde = Some("esde".to_string());
    assert_eq!(found(&["ES-DE/downloaded_media/snes/covers/x.png"]), esde);
    assert_eq!(found(&["ES-DE/settings/es_settings.xml"]), esde);
    assert_eq!(found(&["ES-DE/notes.txt"]), None);
    let ra = "RetroArch/thumbnails/Atari - 2600/Named_Boxarts/x.png";
    assert_eq!(found(&[ra]).as_deref(), Some("retroarch"));
    // An Android card with both plays from ES-DE.
    assert_eq!(found(&[ra, "downloaded_media/snes/covers/x.png"]), esde);
}

mod disc_layouts_and_containers {
    //! Spec §8.2/§8.3, defaults confirmed by `docs/02-research/layouts.md`
    //! "Disc layouts and containers (R1, 2026-10)".

    use super::common::profile;
    use coverly_core::archive::{Compressor, ContainerKind, Format};
    use coverly_core::profiles::{builtin_profiles, DiscLayout};
    use coverly_core::systems::SystemDb;

    #[test]
    fn builtin_disc_layouts_match_research() {
        let expected = [
            (
                "anbernic-stock",
                DiscLayout::Flat {
                    m3u_for_multi: false,
                },
            ),
            (
                "garlicos",
                DiscLayout::Flat {
                    m3u_for_multi: false,
                },
            ),
            (
                "onion",
                DiscLayout::Flat {
                    m3u_for_multi: false,
                },
            ),
            (
                "muos",
                DiscLayout::Flat {
                    m3u_for_multi: false,
                },
            ),
            (
                "minui",
                DiscLayout::GameFolder {
                    m3u_for_multi: true,
                },
            ),
            (
                "esde",
                DiscLayout::GameFolder {
                    m3u_for_multi: true,
                },
            ),
            (
                "batocera",
                DiscLayout::Flat {
                    m3u_for_multi: true,
                },
            ),
            (
                "knulli",
                DiscLayout::Flat {
                    m3u_for_multi: true,
                },
            ),
            (
                "retroarch",
                DiscLayout::Flat {
                    m3u_for_multi: true,
                },
            ),
            // Game folders spec D2: one folder per game in the library.
            (
                "coverly-library",
                DiscLayout::GameFolder {
                    m3u_for_multi: true,
                },
            ),
        ];
        assert_eq!(expected.len(), builtin_profiles().len());
        for (id, layout) in expected {
            assert_eq!(profile(id).disc_layout, layout, "{id}");
        }
        assert!(profile("esde").disc_layout.is_game_folder());
        assert!(!profile("onion").disc_layout.is_game_folder());
        assert!(profile("batocera").disc_layout.m3u_for_multi());
        assert!(!profile("muos").disc_layout.m3u_for_multi());
    }

    #[test]
    fn builtin_accepts_containers() {
        let db = SystemDb::builtin();
        let gba = db.get("gba").unwrap();
        for p in builtin_profiles() {
            let zip = p.accepts_as_is(gba, ContainerKind::Zip);
            let seven = p.accepts_as_is(gba, ContainerKind::SevenZip);
            assert!(zip, "{} zip", p.id);
            assert_eq!(seven, p.id != "minui", "{} 7z", p.id);
            for kind in [
                ContainerKind::Rar,
                ContainerKind::Tar,
                ContainerKind::TarGz,
                ContainerKind::Gz,
                ContainerKind::Bz2,
                ContainerKind::Xz,
                ContainerKind::Zst,
                ContainerKind::Lz4,
                ContainerKind::Lzma,
            ] {
                assert!(!p.accepts_as_is(gba, kind), "{} {kind:?}", p.id);
            }
        }
        // `psp` takes no archive as-is (R1-9, R1-20); `nds`/`n64` keep zip/7z.
        let anbernic = profile("anbernic-stock");
        assert!(!anbernic.accepts_as_is(db.get("psp").unwrap(), ContainerKind::Zip));
        assert!(anbernic.accepts_as_is(db.get("nds").unwrap(), ContainerKind::SevenZip));
        assert!(anbernic.accepts_as_is(db.get("n64").unwrap(), ContainerKind::Zip));
    }

    #[test]
    fn container_kind_of_every_format() {
        assert_eq!(ContainerKind::of(Format::Zip), ContainerKind::Zip);
        assert_eq!(ContainerKind::of(Format::SevenZip), ContainerKind::SevenZip);
        assert_eq!(
            ContainerKind::of(Format::Rar { v5: true }),
            ContainerKind::Rar
        );
        assert_eq!(
            ContainerKind::of(Format::Tar { outer: None }),
            ContainerKind::Tar
        );
        assert_eq!(
            ContainerKind::of(Format::Tar {
                outer: Some(Compressor::Zstd)
            }),
            ContainerKind::TarZst
        );
        assert_eq!(
            ContainerKind::of(Format::Single(Compressor::Gzip)),
            ContainerKind::Gz
        );
        for kind in ContainerKind::ALL {
            assert_eq!(ContainerKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(ContainerKind::from_name("cab"), None);
    }

    #[test]
    fn disc_systems_never_accept_archives_as_is() {
        let db = SystemDb::builtin();
        let discs: Vec<_> = db.all().iter().filter(|s| s.multi_file).collect();
        assert!(discs.iter().any(|s| s.id == "psx"));
        for p in builtin_profiles() {
            for system in &discs {
                for kind in ContainerKind::ALL {
                    assert!(
                        !p.accepts_as_is(system, kind),
                        "{} {} {kind:?}",
                        p.id,
                        system.id
                    );
                }
            }
        }
        // Even an override naming a disc system cannot make it accept one.
        let mut p = profile("onion");
        p.container_overrides
            .insert("psx".into(), vec![ContainerKind::Zip]);
        assert!(!p.accepts_as_is(db.get("psx").unwrap(), ContainerKind::Zip));
    }
}

#[test]
fn a_library_location_with_only_switch_games_is_read() {
    // `switch` alone is no system folder: a hacked console's card has one.
    // In the library it holds games, so a disk with nothing else opens.
    let dir = TempDir::new().unwrap();
    write(dir.path(), "Switch/Aurora/Aurora.nsp", "z");
    let db = SystemDb::builtin();
    let fitted = fit_to_root(&profile("coverly-library"), dir.path(), &db);
    assert_eq!(fitted.roms_root, "");
    let other = fit_to_root(&profile("anbernic-stock"), dir.path(), &db);
    assert_eq!(other, profile("anbernic-stock"));
}
