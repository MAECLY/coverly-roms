//! Art status per ROM and media, and orphan art, on fixture trees.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use coverly_core::art::{resolve_art, target_path, ArtState, RomArt, SystemArt};
use coverly_core::profiles::Media;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;

use common::{profile, realistic_library, touch, write};

fn resolve(root: &Path, profile_id: &str, media: &[Media]) -> Vec<SystemArt> {
    let profile = profile(profile_id);
    let systems = SystemDb::builtin();
    let scan = scan_library(root, &profile, &systems, &ScanOptions::default());
    resolve_art(&scan, &profile, &systems, media)
}

fn system<'a>(art: &'a [SystemArt], folder: &str) -> &'a SystemArt {
    art.iter()
        .find(|s| s.scan.folder_name == folder)
        .unwrap_or_else(|| panic!("system folder `{folder}` not listed"))
}

fn rom<'a>(system: &'a SystemArt, stem: &str) -> &'a RomArt {
    system
        .roms
        .iter()
        .find(|r| r.rom.stem == stem)
        .unwrap_or_else(|| panic!("ROM `{stem}` not listed"))
}

fn state<'a>(system: &'a SystemArt, stem: &str, media: Media) -> &'a ArtState {
    rom(system, stem)
        .art
        .get(&media)
        .unwrap_or_else(|| panic!("no {media:?} state for `{stem}`"))
}

/// File name of a present art file, as on disk.
fn present_name(state: &ArtState) -> String {
    match state {
        ArtState::Present { path } => path
            .file_name()
            .expect("art path has a file name")
            .to_string_lossy()
            .into_owned(),
        other => panic!("expected present art, got {other:?}"),
    }
}

fn orphan_names(system: &SystemArt) -> Vec<String> {
    system
        .orphans
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn anbernic_cover_present_missing_unsupported_and_orphans() {
    let lib = realistic_library();
    let root = lib.path();
    let imgs = root.join("ROMS/SFC/Imgs");
    // Replace the fixture cover with a case-different twin (remove first so
    // a case-insensitive file system does not keep the old spelling).
    fs::remove_file(imgs.join("Zelda (USA).png")).unwrap();
    write(root, "ROMS/SFC/Imgs/zelda (usa).PNG", "png");
    write(root, "ROMS/SFC/Imgs/Old Game.png", "png");
    write(root, "ROMS/SFC/Imgs/._Zelda (USA).png", "appledouble");
    write(root, "ROMS/SFC/Imgs/._Old Game.png", "appledouble");
    write(root, "ROMS/SFC/Imgs/readme.txt", "not an image");

    let art = resolve(root, "anbernic-stock", &Media::ALL);

    let sfc = system(&art, "SFC");
    assert_eq!(sfc.scan.system_id.as_deref(), Some("snes"));
    assert!(sfc.scan.roms.is_empty(), "the scan is kept without ROMs");
    assert_eq!(sfc.roms.len(), 2);

    let zelda = state(sfc, "Zelda (USA)", Media::Cover);
    assert_eq!(present_name(zelda), "zelda (usa).PNG");
    assert_eq!(
        zelda,
        &ArtState::Present {
            path: imgs.join("zelda (usa).PNG")
        }
    );
    assert_eq!(state(sfc, "MARIO", Media::Cover), &ArtState::Missing);
    assert_eq!(
        state(sfc, "Zelda (USA)", Media::Screenshot),
        &ArtState::Unsupported
    );
    assert_eq!(state(sfc, "MARIO", Media::Title), &ArtState::Unsupported);

    assert_eq!(orphan_names(sfc), ["Old Game.png"]);
    assert_eq!(sfc.orphans, [imgs.join("Old Game.png")]);

    // Systems without art have no orphans; unknown folders have no ROMs.
    assert!(system(&art, "PS").orphans.is_empty());
    assert_eq!(
        state(system(&art, "PS"), "FF7", Media::Cover),
        &ArtState::Missing
    );
    let apps = system(&art, "APPS");
    assert_eq!(apps.scan.system_id, None);
    assert!(apps.roms.is_empty() && apps.orphans.is_empty());
}

#[test]
fn only_requested_media_are_resolved() {
    let lib = realistic_library();
    let art = resolve(lib.path(), "anbernic-stock", &[Media::Cover]);
    let sfc = system(&art, "SFC");
    let keys: Vec<Media> = rom(sfc, "MARIO").art.keys().copied().collect();
    assert_eq!(keys, [Media::Cover]);
}

#[test]
fn other_extension_and_upper_case_art_folder_count_as_present() {
    let lib = realistic_library();
    let root = lib.path();
    // `.jpg`/`.webp` twins when the profile writes `.png`; an `IMGS` folder.
    fs::remove_dir_all(root.join("ROMS/SFC/Imgs")).unwrap();
    write(root, "ROMS/SFC/IMGS/Zelda (USA).jpg", "jpg");
    write(root, "ROMS/SFC/IMGS/mario.WEBP", "webp");

    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let sfc = system(&art, "SFC");
    assert_eq!(
        state(sfc, "Zelda (USA)", Media::Cover),
        &ArtState::Present {
            path: root.join("ROMS/SFC/IMGS/Zelda (USA).jpg")
        },
        "the path is spelled as on disk"
    );
    assert_eq!(
        present_name(state(sfc, "MARIO", Media::Cover)),
        "mario.WEBP"
    );
    assert!(sfc.orphans.is_empty());
}

#[test]
fn png_is_preferred_when_several_twins_exist() {
    let lib = realistic_library();
    let root = lib.path();
    write(root, "ROMS/SFC/Imgs/Zelda (USA).jpg", "jpg");
    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let sfc = system(&art, "SFC");
    assert_eq!(
        present_name(state(sfc, "Zelda (USA)", Media::Cover)),
        "Zelda (USA).png"
    );
    assert!(sfc.orphans.is_empty(), "a twin is not an orphan");
}

#[test]
fn mirrored_subfolders_look_for_art_next_to_the_rom() {
    let lib = realistic_library();
    let root = lib.path();
    // Art at the system level does not count for a ROM in `Hacks/` when the
    // profile mirrors subfolders; it is an orphan there.
    write(root, "ROMS/MD/Imgs/Sonic Hack.png", "png");
    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let md = system(&art, "MD");
    assert_eq!(state(md, "Sonic Hack", Media::Cover), &ArtState::Missing);
    assert_eq!(md.orphans, [root.join("ROMS/MD/Imgs/Sonic Hack.png")]);

    write(root, "ROMS/MD/Hacks/Imgs/Sonic Hack.png", "png");
    write(root, "ROMS/MD/Hacks/Imgs/Unused.png", "png");
    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let md = system(&art, "MD");
    assert_eq!(
        state(md, "Sonic Hack", Media::Cover),
        &ArtState::Present {
            path: root.join("ROMS/MD/Hacks/Imgs/Sonic Hack.png")
        }
    );
    assert_eq!(
        md.orphans,
        [
            root.join("ROMS/MD/Hacks/Imgs/Unused.png"),
            root.join("ROMS/MD/Imgs/Sonic Hack.png"),
        ]
    );
}

#[test]
fn flat_layouts_ignore_the_rom_subfolder() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    touch(root, "roms/megadrive/Hacks/Sonic Hack.md");
    touch(root, "roms/megadrive/images/Sonic Hack-image.png");
    // Batocera's `-thumb` postfix also counts as a cover (§16.8).
    touch(root, "roms/snes/Zelda (USA).sfc");
    touch(root, "roms/snes/images/Zelda (USA)-thumb.png");
    touch(root, "roms/snes/images/Zelda (USA)-screenshot.JPG");
    touch(root, "roms/snes/images/Zelda (USA)-titleshot.png");
    touch(root, "roms/snes/images/Gone-image.png");

    let art = resolve(root, "batocera", &Media::ALL);
    let md = system(&art, "megadrive");
    assert_eq!(
        present_name(state(md, "Sonic Hack", Media::Cover)),
        "Sonic Hack-image.png"
    );
    assert_eq!(state(md, "Sonic Hack", Media::Title), &ArtState::Missing);

    let snes = system(&art, "snes");
    assert_eq!(
        present_name(state(snes, "Zelda (USA)", Media::Cover)),
        "Zelda (USA)-thumb.png"
    );
    assert_eq!(
        present_name(state(snes, "Zelda (USA)", Media::Screenshot)),
        "Zelda (USA)-screenshot.JPG"
    );
    assert_eq!(
        present_name(state(snes, "Zelda (USA)", Media::Title)),
        "Zelda (USA)-titleshot.png"
    );
    assert_eq!(orphan_names(snes), ["Gone-image.png"]);
}

#[test]
fn esde_art_under_downloaded_media() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    touch(root, "ROMs/snes/Zelda (USA).sfc");
    touch(root, "ROMs/snes/Hacks/Kaizo.sfc");
    touch(root, "downloaded_media/snes/covers/Zelda (USA).jpg");
    touch(root, "downloaded_media/snes/covers/Hacks/Kaizo.png");
    touch(root, "downloaded_media/snes/screenshots/Stray.png");

    let art = resolve(root, "esde", &Media::ALL);
    let snes = system(&art, "snes");
    assert_eq!(
        state(snes, "Zelda (USA)", Media::Cover),
        &ArtState::Present {
            path: root.join("downloaded_media/snes/covers/Zelda (USA).jpg")
        }
    );
    assert_eq!(
        present_name(state(snes, "Kaizo", Media::Cover)),
        "Kaizo.png"
    );
    assert_eq!(
        state(snes, "Zelda (USA)", Media::Screenshot),
        &ArtState::Missing
    );
    assert_eq!(state(snes, "Zelda (USA)", Media::Title), &ArtState::Missing);
    assert_eq!(
        snes.orphans,
        [root.join("downloaded_media/snes/screenshots/Stray.png")]
    );
}

/// Folder of the cover of a game of `system` in `folder`, or `None`.
fn cover_folder(profile_id: &str, system: &str, folder: &str) -> Option<String> {
    let p = profile(profile_id);
    let root = Path::new("lib");
    let dir = root.join(&p.roms_root).join(folder);
    let db = SystemDb::builtin();
    let system = db.get(system).unwrap();
    let path = target_path(root, &p, &dir, system, Path::new(""), "x", Media::Cover)?;
    let system_dir = path.parent()?.parent()?;
    Some(system_dir.file_name()?.to_string_lossy().into_owned())
}

#[test]
fn esde_art_goes_where_esde_looks() {
    for (system, folder, want) in [
        ("a2600", "atari2600", "atari2600"),
        ("gamecube", "gc", "gc"),
        ("3ds", "n3ds", "n3ds"),
        ("snes", "snes", "snes"),
        // The folder of the game, when ES-DE has it: spelled as it does.
        ("megadrive", "genesis", "genesis"),
        ("megadrive", "GENESIS", "genesis"),
        ("megadrive", "megadrive", "megadrive"),
        // Another one: the name ES-DE has for the system.
        ("a2600", "a2600", "atari2600"),
        ("snes", "Super Nintendo", "snes"),
    ] {
        let got = cover_folder("esde", system, folder);
        assert_eq!(got.as_deref(), Some(want), "{system} in {folder}");
    }
}

#[test]
fn muos_art_goes_to_its_catalogue() {
    let snes = cover_folder("muos", "snes", "SFC").unwrap();
    assert_eq!(snes, "Nintendo SNES - SFC");
    let ngp = cover_folder("muos", "ngp", "NGP");
    assert!(ngp.is_some());
    assert_eq!(cover_folder("muos", "ngpc", "NGPC"), ngp);
}

#[test]
fn a_system_the_frontend_does_not_have_has_no_place_for_art() {
    assert_eq!(cover_folder("muos", "ps2", "PS2"), None);
    assert_eq!(cover_folder("esde", "hbmame", "hbmame"), None);
}

#[test]
fn retroarch_without_a_libretro_name_is_unsupported() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    touch(root, "snes/Zelda (USA).sfc");
    touch(
        root,
        "thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts/Zelda (USA).png",
    );
    let profile = profile("retroarch");
    let systems = SystemDb::builtin()
        .with_overrides(
            "[[system]]\nid = \"homebrew\"\nname = \"Homebrew\"\naliases = [\"homebrew\"]\n",
        )
        .unwrap();
    touch(root, "homebrew/Demo.bin");
    let scan = scan_library(root, &profile, &systems, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &systems, &[Media::Cover]);

    let snes = system(&art, "snes");
    assert_eq!(
        present_name(state(snes, "Zelda (USA)", Media::Cover)),
        "Zelda (USA).png"
    );
    let homebrew = system(&art, "homebrew");
    assert_eq!(
        state(homebrew, "Demo", Media::Cover),
        &ArtState::Unsupported
    );
}

/// RetroArch finds `Mario _ Luigi (USA).png` for `Mario & Luigi (USA)`:
/// that is the art. A thumbnail Coverly wrote before under the ROM's own
/// name is never found by RetroArch, so it does not count as art (a fill
/// writes the right name), but it still belongs to the ROM: never an
/// orphan, never offered for deletion.
#[test]
fn retroarch_art_is_the_sanitised_name_and_the_old_name_is_kept_as_the_roms() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    let boxarts = "thumbnails/Nintendo - Super Nintendo Entertainment System/Named_Boxarts";
    touch(root, "snes/Mario & Luigi (USA).sfc");
    touch(root, &format!("{boxarts}/Mario _ Luigi (USA).png"));
    touch(root, &format!("{boxarts}/Stray (USA).png"));
    // Windows refuses `?` in a file name, so only Unix can hold the old name.
    if cfg!(unix) {
        touch(root, "snes/What? (USA).sfc");
        touch(root, &format!("{boxarts}/What? (USA).png"));
    }
    let art = resolve(root, "retroarch", &[Media::Cover]);
    let snes = system(&art, "snes");
    assert_eq!(
        present_name(state(snes, "Mario & Luigi (USA)", Media::Cover)),
        "Mario _ Luigi (USA).png"
    );
    if cfg!(unix) {
        assert_eq!(
            state(snes, "What? (USA)", Media::Cover),
            &ArtState::Missing,
            "RetroArch looks for `What_ (USA).png`"
        );
    }
    assert_eq!(orphan_names(snes), ["Stray (USA).png"]);
}

#[test]
fn art_state_serializes_with_a_state_tag() {
    let present = ArtState::Present {
        path: PathBuf::from("Imgs/Zelda.png"),
    };
    assert_eq!(
        serde_json::to_string(&present).unwrap(),
        r#"{"state":"present","path":"Imgs/Zelda.png"}"#
    );
    assert_eq!(
        serde_json::to_string(&ArtState::Missing).unwrap(),
        r#"{"state":"missing"}"#
    );
    assert_eq!(
        serde_json::to_string(&ArtState::Unsupported).unwrap(),
        r#"{"state":"unsupported"}"#
    );
}

#[test]
fn other_batocera_scraper_media_are_not_orphans() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    touch(root, "roms/snes/Zelda.sfc");
    // Every suffix Batocera's ES scraper writes to `images/` (Scraper.cpp).
    for suffix in [
        "image",
        "thumb",
        "marquee",
        "fanart",
        "boxback",
        "box",
        "wheel",
        "titleshot",
        "map",
        "cartridge",
        "bezel",
    ] {
        touch(root, &format!("roms/snes/images/Zelda-{suffix}.png"));
    }
    touch(root, "roms/snes/images/Gone-marquee.png");
    touch(root, "roms/snes/images/Zelda-unknown.png");

    let art = resolve(root, "batocera", &[Media::Cover]);
    let snes = system(&art, "snes");
    assert_eq!(
        present_name(state(snes, "Zelda", Media::Cover)),
        "Zelda-image.png"
    );
    assert_eq!(
        orphan_names(snes),
        ["Gone-marquee.png", "Zelda-unknown.png"]
    );
}

#[test]
fn stems_match_across_unicode_normalisation_forms() {
    let lib = tempfile::TempDir::new().unwrap();
    let root = lib.path();
    // ROM in NFC, art in NFD (as some macOS tools write it).
    touch(root, "ROMS/SFC/Pok\u{e9}mon.sfc");
    touch(root, "ROMS/SFC/IMGS/Poke\u{301}mon.png");

    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let sfc = system(&art, "SFC");
    assert!(matches!(
        state(sfc, "Pok\u{e9}mon", Media::Cover),
        ArtState::Present { .. }
    ));
    assert!(sfc.orphans.is_empty(), "{:?}", sfc.orphans);
}

#[cfg(unix)]
#[test]
fn unreadable_art_folder_is_reported_as_a_warning() {
    use std::os::unix::fs::PermissionsExt;

    let lib = realistic_library();
    let root = lib.path();
    let imgs = root.join("ROMS/SFC/Imgs");
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o000)).unwrap();
    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    fs::set_permissions(&imgs, fs::Permissions::from_mode(0o755)).unwrap();

    let sfc = system(&art, "SFC");
    let paths: Vec<&Path> = sfc.warnings.iter().map(|w| w.path.as_path()).collect();
    assert_eq!(paths, [imgs.as_path()], "{:?}", sfc.warnings);
    assert!(!sfc.warnings[0].message.is_empty());
    assert!(system(&art, "PS").warnings.is_empty());
}

#[test]
fn art_named_after_a_disc_of_a_multi_file_game_is_not_an_orphan() {
    let lib = realistic_library();
    let root = lib.path();
    // The entry is `FF7.m3u`; art named after a disc belongs to it but does
    // not count as its cover.
    write(root, "ROMS/PS/Imgs/ff7 (disc 1).png", "png");
    write(root, "ROMS/PS/Imgs/Other.png", "png");
    let art = resolve(root, "anbernic-stock", &[Media::Cover]);
    let ps = system(&art, "PS");
    assert_eq!(state(ps, "FF7", Media::Cover), &ArtState::Missing);
    assert_eq!(orphan_names(ps), ["Other.png"]);
}

/// Part C D10 (b): child art slots for updates and DLC.
mod child_slots {
    use std::fs;
    use std::path::Path;

    use coverly_core::consoles::testing as ct;
    use coverly_core::dedupe::testing::pin_mtime;
    use coverly_core::game_folder::ChildRole;
    use coverly_core::profiles::Media;

    use super::{orphan_names, resolve, system};

    const BASE: u64 = 0x0004_0000_0005_5E00;
    const DLC: u64 = 0x0004_008C_0005_5E00;

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let p = rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        pin_mtime(&p, 1);
    }

    /// `Game/DLC/.media/` with both slots and the origin file of `Pack`,
    /// plus an image named after nothing.
    fn child_art(root: &Path, game: &str) {
        let media = format!("ROMS/3DS/{game}/DLC/.media");
        put(root, &format!("{media}/Pack-icon.png"), b"png");
        put(root, &format!("{media}/Pack-banner.png"), b"png");
        put(
            root,
            &format!("{media}/Pack.art.json"),
            br#"{"icon":{"origin":"package","at":1}}"#,
        );
        put(root, &format!("{media}/Stray-icon.png"), b"png");
    }

    #[test]
    fn a_childs_slots_are_never_orphan_images() {
        let lib = tempfile::TempDir::new().unwrap();
        let root = lib.path();
        let g = "Game";
        put(
            root,
            &format!("ROMS/3DS/{g}/{g}.cia"),
            &ct::cia(BASE, true, false).head_bytes(),
        );
        put(
            root,
            &format!("ROMS/3DS/{g}/DLC/Pack.cia"),
            &ct::cia(DLC, true, false).head_bytes(),
        );
        child_art(root, g);
        let art = resolve(root, "coverly-library", &Media::ALL);
        let ds = system(&art, "3DS");
        assert_eq!(ds.roms.len(), 1, "{:?}", ds.roms);
        assert_eq!(ds.roms[0].rom.children.len(), 1);
        assert!(
            ds.orphans.iter().all(|p| !p.ends_with("Pack-icon.png")
                && !p.ends_with("Pack-banner.png")
                && !p.ends_with("Pack.art.json")),
            "{:?}",
            ds.orphans
        );
    }

    #[test]
    fn an_orphan_entrys_slots_are_claimed_and_art_json_is_not_an_image() {
        let lib = tempfile::TempDir::new().unwrap();
        let root = lib.path();
        let g = "Game";
        // No base at the game folder's root: `Pack.cia` is an orphan
        // top-level entry whose art folder is `Game/DLC/.media/`.
        put(
            root,
            &format!("ROMS/3DS/{g}/DLC/Pack.cia"),
            &ct::cia(DLC, true, false).head_bytes(),
        );
        child_art(root, g);
        let art = resolve(root, "coverly-library", &Media::ALL);
        let ds = system(&art, "3DS");
        assert_eq!(ds.roms.len(), 1, "{:?}", ds.roms);
        assert_eq!(ds.roms[0].rom.role, Some(ChildRole::Dlc));
        // Only the image named after nothing is an orphan; the origin
        // file is not an image at all.
        assert_eq!(orphan_names(ds), ["Stray-icon.png"]);
    }

    #[test]
    fn game_icon_and_child_icon_never_mix() {
        // The game's own icon slot (`<stem>-icon`) and a DLC's child icon
        // (`<childstem>-icon`) share one naming rule: each is read only as
        // its owner's art, neither is an orphan.
        use coverly_core::art::ArtState;
        let lib = tempfile::TempDir::new().unwrap();
        let root = lib.path();
        let g = "Game";
        put(
            root,
            &format!("ROMS/3DS/{g}/{g}.cia"),
            &ct::cia(BASE, true, false).head_bytes(),
        );
        put(
            root,
            &format!("ROMS/3DS/{g}/DLC/Pack.cia"),
            &ct::cia(DLC, true, false).head_bytes(),
        );
        put(root, &format!("ROMS/3DS/{g}/.media/{g}-icon.png"), b"png");
        put(
            root,
            &format!("ROMS/3DS/{g}/DLC/.media/Pack-icon.png"),
            b"png",
        );
        let art = resolve(root, "coverly-library", &Media::ALL);
        let ds = system(&art, "3DS");
        assert_eq!(ds.roms.len(), 1, "{:?}", ds.roms);
        assert_eq!(ds.roms[0].rom.children.len(), 1);
        match &ds.roms[0].art[&Media::Icon] {
            ArtState::Present { path } => assert!(path.ends_with("Game-icon.png"), "{path:?}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(ds.roms[0].art[&Media::Logo], ArtState::Missing);
        assert!(orphan_names(ds).is_empty(), "{:?}", ds.orphans);
    }
}
