//! The names of each frontend (devices spec V18).

use std::collections::BTreeSet;

use coverly_core::profiles::frontends::*;
use coverly_core::systems::SystemDb;

/// The catalogues of muOS's own list.
#[rustfmt::skip]
const CATALOGUES: [&str; 113] = [
    "2048", "Amstrad", "Apple Macintosh", "Arcade", "Arduboy", "Atari 2600", "Atari 5200",
    "Atari 7800", "Atari 800", "Atari Jaguar", "Atari Lynx", "Atari ST-STE-TT-Falcon",
    "Bandai WonderSwan Color", "BennuGD", "Book Reader", "CHIP-8", "Cannonball", "Cave Story",
    "ChaiLove", "ColecoVision", "Commodore Amiga", "Commodore C128", "Commodore C64",
    "Commodore CBM-II", "Commodore PET", "Commodore Plus-4", "Commodore VIC-20",
    "Crisp Game Lib Portable", "Discrete Integrated Circuit Emulator", "Doom",
    "Dragon and Tandy", "Elektronika BK", "Enterprise 128", "Epoch Super Cassette Vision",
    "External - Ports", "Fairchild Channel F", "GCE Vectrex", "Galaksija Retro Computer",
    "Game Music", "Game Tank", "Handheld Electronic - Game and Watch", "Java J2ME", "Karaoke",
    "LowRes NX", "Lua Engine", "Magnavox Odyssey - VideoPac", "Mattel Intellivision",
    "Media Player", "Mega Duck - Cougar Boy", "MicroW8", "Microsoft MSX", "NEC PC Engine",
    "NEC PC Engine CD", "NEC PC Engine SuperGrafx", "NEC PC-8000 - PC-8800 Series", "NEC PC-FX",
    "NEC PC98", "Nintendo 3DS", "Nintendo DS", "Nintendo Famicom Disk System",
    "Nintendo Game Boy", "Nintendo Game Boy Advance", "Nintendo Game Boy Color", "Nintendo N64",
    "Nintendo NES - Famicom", "Nintendo Pokemon Mini", "Nintendo SNES - SFC",
    "Nintendo Virtual Boy", "Onscripter", "OpenBOR", "OpenLara", "PC DOS", "PICO-8", "Palm OS",
    "Philips CDi", "PuzzleScript", "Pyxel", "Quake", "Quake II", "RPG Maker 2000 - 2003",
    "SNK Neo Geo", "SNK Neo Geo CD", "SNK Neo Geo Pocket - Color",
    "SVI - ColecoVision - SG1000", "ScummVM", "Sega 32X", "Sega Atomiswave Naomi",
    "Sega Dreamcast", "Sega Game Gear", "Sega Master System", "Sega Mega CD - Sega CD",
    "Sega Mega Drive - Genesis", "Sega Pico", "Sega SG-1000", "Sega Saturn", "Sharp X1",
    "Sharp X68000", "Sinclair ZX 81", "Sinclair ZX Spectrum", "Sony PlayStation",
    "Sony PlayStation Portable", "Super Mario War", "TIC-80", "Texas Instruments TI-83",
    "The 3DO Company - 3DO", "Thomson MO-TO", "Uzebox", "VeMUlator", "Vircon32", "WASM-4",
    "Watara Supervision", "Wolfenstein 3D", "Zelda Classic",
];

fn is_windows_safe(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
}

#[test]
fn lists_are_sorted_unique_and_windows_safe() {
    for (list, len) in [
        (ESDE_SYSTEMS, 195),
        (BATOCERA_SYSTEMS, 272),
        (KNULLI_SYSTEMS, 237),
    ] {
        assert_eq!(list.len(), len);
        assert!(list.windows(2).all(|w| w[0] < w[1]));
        assert!(list.iter().all(|n| is_windows_safe(n)));
    }
    let ids: BTreeSet<_> = MUOS_CATALOGUE.iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), MUOS_CATALOGUE.len());
}

#[test]
fn every_catalogue_name_is_one_of_muos() {
    let systems = SystemDb::builtin();
    for (id, name) in MUOS_CATALOGUE {
        assert!(systems.get(id).is_some(), "{id}");
        assert!(CATALOGUES.contains(name), "{id}: {name}");
        assert!(is_windows_safe(name), "{name}");
    }
}

#[test]
fn systems_without_a_catalogue_are_these() {
    let systems = SystemDb::builtin();
    let without: BTreeSet<&str> = systems
        .all()
        .iter()
        .map(|s| s.id.as_str())
        .filter(|id| !MUOS_CATALOGUE.iter().any(|(m, _)| m == id))
        .collect();
    let expected = "ons pgm2 ps2 amigacd32 cdtv jaguarcd fmtowns arcadia gamecom bbcmicro ti99 \
                    atarixe msxturbor apple2 mrboom dinothawr lutro solarus flashback xrick model2 \
                    model3 naomi2 triforce cave3rd typex gamecube wii wiiu switch psvita ps3 ps4 \
                    ps5 xbox xbox360 xboxone xboxseries";
    assert_eq!(without, expected.split_whitespace().collect());
}

#[test]
fn an_older_name_belongs_to_a_system_of_ours() {
    let systems = SystemDb::builtin();
    for (id, names) in BATOCERA_OLDER {
        assert!(systems.get(id).is_some(), "{id}");
        assert!(names.iter().all(|n| is_windows_safe(n)), "{id}");
    }
}

/// The formats each frontend does not list (devices spec V20).
mod formats {
    use super::*;
    use coverly_core::profiles::{builtin_profiles, Profile, ProfileFolder};

    fn profile(id: &str) -> Profile {
        (builtin_profiles().into_iter().find(|p| p.id == id)).unwrap()
    }

    #[test]
    fn rows_are_sorted_and_unique() {
        for table in [
            ESDE_UNLISTED,
            BATOCERA_UNLISTED,
            BATOCERA_ONLY_UNLISTED,
            KNULLI_ONLY_UNLISTED,
        ] {
            assert!(table.windows(2).all(|w| w[0].0 < w[1].0));
            for (id, exts) in table {
                assert!(!exts.is_empty(), "{id}");
                assert!(exts.windows(2).all(|w| w[0] < w[1]), "{id}");
            }
        }
        for id in ["batocera", "knulli"] {
            for (system, exts) in profile(id).unlisted {
                let once: BTreeSet<_> = exts.iter().collect();
                assert_eq!(once.len(), exts.len(), "{id} {system}");
            }
        }
    }

    #[test]
    fn every_row_is_a_system_and_an_extension_of_ours() {
        let db = SystemDb::builtin();
        for id in ["esde", "batocera", "knulli"] {
            let p = profile(id);
            for (system_id, exts) in &p.unlisted {
                let system = db.get(system_id).expect(system_id);
                assert_ne!(
                    p.folders.get(system_id),
                    Some(&ProfileFolder::Absent),
                    "{id} has no folder for {system_id}"
                );
                for ext in exts {
                    assert!(
                        (system.extensions.iter().chain(&system.weak_extensions)).any(|e| e == ext)
                            || (ext == "m3u" && system.multi_file),
                        "{system_id} {ext}"
                    );
                }
            }
        }
    }

    #[test]
    fn only_three_profiles_know_their_formats() {
        let known: Vec<String> = builtin_profiles()
            .into_iter()
            .filter(|p| !p.unlisted.is_empty())
            .map(|p| p.id)
            .collect();
        assert_eq!(known, ["esde", "batocera", "knulli"]);
    }

    #[test]
    fn the_table_hides_these() {
        let (esde, batocera, knulli) = (profile("esde"), profile("batocera"), profile("knulli"));
        assert!(esde.hides("3ds", "CIA") && !esde.hides("3ds", "3ds"));
        // It depends on the platform.
        assert!(!esde.hides("ps2", "zso"));
        assert!(knulli.hides("switch", "nsz") && knulli.hides("nds", "dsi"));
        assert!(!batocera.hides("nds", "dsi"));
        // Not known.
        assert!(!profile("anbernic-stock").hides("3ds", "cia"));
    }
}
