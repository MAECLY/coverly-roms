//! What a card uses, by its marks (devices spec V5, dossier §10).

#[path = "devices_fx/mod.rs"]
mod devices_fx;

use coverly_core::devices::detect::{device_profiles, probe, Marker, Probe, ProfileGuess};
use coverly_core::devices::PlaceRole;
use coverly_core::profiles::builtin_profiles;
use devices_fx::{files, tree as snapshot};
use tempfile::TempDir;

fn tree(rels: &[&str]) -> TempDir {
    let t = TempDir::new().unwrap();
    files(t.path(), rels);
    t
}

fn look(rels: &[&str]) -> Probe {
    probe(tree(rels).path(), None).unwrap()
}

fn place(p: &Probe, role: PlaceRole) -> Option<&str> {
    p.places
        .iter()
        .find(|x| x.role == role)
        .map(|x| x.rel_path.as_str())
}

#[test]
fn each_firmware_by_its_marks() {
    for (rels, want) in [
        (
            &["system/knulli.conf", "roms/snes/a.sfc"][..],
            ("batocera", Marker::Knulli),
        ),
        (
            &[
                "system/knulli.conf",
                "system/batocera.conf",
                "roms/snes/a.sfc",
            ],
            ("batocera", Marker::Knulli),
        ),
        (
            &["system/batocera.conf", "roms/snes/a.sfc"],
            ("batocera", Marker::Batocera),
        ),
        (
            &["batocera/system/batocera.conf", "roms/snes/a.sfc"],
            ("batocera", Marker::Batocera),
        ),
        (&["MUOS/theme/x", "ROMS/SNES/a.sfc"], ("muos", Marker::Muos)),
        (&["ROMS/SNES/a.sfc", "ARCHIVE/x"], ("muos", Marker::Muos)),
        (
            &["ES-DE/settings/es_settings.xml", "ROMs/snes/a.sfc"],
            ("esde", Marker::EsDe),
        ),
        (
            &["ROMs/systems.txt", "ROMs/snes/systeminfo.txt"],
            ("esde", Marker::EsDe),
        ),
        (
            &["ROMs/snes/systeminfo.txt", "ROMs/snes/a.sfc"],
            ("esde", Marker::EsDe),
        ),
        (
            &["RetroArch/playlists/a.lpl", "RetroArch/saves/x"],
            ("retroarch", Marker::RetroArch),
        ),
        (
            &[".tmp_update/x", "Roms/SFC/a.sfc"],
            ("onion", Marker::Onion),
        ),
        (
            &[".system/x", ".userdata/x", "Roms/Game Boy (GB)/a.gb"],
            ("minui", Marker::MinUi),
        ),
        (
            &["CFW/x", "Roms/SFC/a.sfc", "BIOS/x"],
            ("garlicos", Marker::GarlicOs),
        ),
        (
            &["anbernic/x", "Roms/SFC/a.sfc"],
            ("anbernic-stock", Marker::AnbernicStock),
        ),
        (
            &["states_RA/x", "Roms/SFC/a.sfc"],
            ("anbernic-stock", Marker::AnbernicStock),
        ),
        // No mark, and folders that only one of them has.
        (
            &["roms/snes/gamelist.xml", "roms/snes/images/a.png"],
            ("batocera", Marker::Contents),
        ),
    ] {
        assert_eq!(
            look(rels).guess,
            ProfileGuess::Sure {
                profile_id: want.0.into(),
                because: want.1
            },
            "{rels:?}"
        );
    }
}

/// Where opening a library would say Anbernic (`detect_with_fallback`).
#[test]
fn system_folders_alone_are_unknown() {
    let p = look(&["ROMs/ps2/a.iso", "ROMs/gba/a.gba"]);
    assert_eq!(p.guess, ProfileGuess::Unknown);
    assert_eq!(place(&p, PlaceRole::Roms), Some("ROMs"));
}

#[test]
fn two_firmwares_ask() {
    let p = look(&[
        "ES-DE/settings/es_settings.xml",
        "RetroArch/playlists/a.lpl",
    ]);
    assert_eq!(
        p.guess,
        ProfileGuess::Several(vec![
            ("esde".into(), Marker::EsDe),
            ("retroarch".into(), Marker::RetroArch)
        ])
    );
}

#[test]
fn muos_marks_win_over_its_contents() {
    let p = look(&[
        "MUOS/info/catalogue/x",
        "ROMS/SNES/gamelist.xml",
        "ROMS/SNES/images/a.png",
    ]);
    assert_eq!(
        p.guess,
        ProfileGuess::Sure {
            profile_id: "muos".into(),
            because: Marker::Muos
        }
    );
}

#[test]
fn the_first_card_of_minui_is_not_anbernic_stock() {
    let p = look(&["anbernic/x", "dmenu.bin"]);
    assert_eq!(p.guess, ProfileGuess::Unknown);
}

#[test]
fn boot_partitions_are_told() {
    for rels in [
        &["boot/knulli.board"][..],
        &["knulli-boot.conf"],
        &["bootlogo.bmp"],
    ] {
        assert!(look(rels).boot, "{rels:?}");
    }
    let t = tree(&["x"]);
    assert!(probe(t.path(), Some("BATOCERA")).unwrap().boot);
    assert!(!probe(t.path(), Some("SHARE")).unwrap().boot);
    assert!(!look(&["bootlogo.bmp", "Roms/SFC/a.sfc"]).boot);
    assert!(!look(&["bootlogo.bmp", "SFC/a.sfc"]).boot);
}

#[test]
fn an_android_card_is_not_anbernic_stock() {
    let p = look(&["Android/x", "Roms/GBA/a.gba"]);
    assert_eq!(p.guess, ProfileGuess::Unknown);
    assert!(p.android);
    assert_eq!(place(&p, PlaceRole::Roms), Some("Roms"));
}

#[cfg(unix)]
#[test]
fn the_root_of_an_android_card_is_not_listed() {
    use std::os::unix::fs::PermissionsExt;
    let t = tree(&["Android/data/x", "ES-DE/settings/es_settings.xml"]);
    let mode = |m| std::fs::set_permissions(t.path(), PermissionsExt::from_mode(m)).unwrap();
    mode(0o311);
    let p = probe(t.path(), None);
    mode(0o755);
    assert_eq!(
        p.unwrap().guess,
        ProfileGuess::Sure {
            profile_id: "esde".into(),
            because: Marker::EsDe
        }
    );
}

#[test]
fn anbernic_android_is_only_for_devices() {
    let id = "anbernic-android";
    assert!(!builtin_profiles().iter().any(|p| p.id == id));
    let all = device_profiles();
    assert_eq!(all.len(), builtin_profiles().len() + 1);
    let p = &all.iter().find(|p| p.profile.id == id).unwrap().profile;
    assert!(p.slots.is_empty());
    assert_eq!(p.roms_root, "");
}

/// Changes only when the owner's list passes on a console (spec V52).
#[test]
fn nobody_has_tried_any() {
    assert!(device_profiles().iter().all(|p| p.tried.is_none()));
}

#[test]
fn places_are_proposed() {
    for (rels, roms, saves) in [
        (
            &["MUOS/save/file/x", "ROMS/SNES/a.sfc"][..],
            "ROMS",
            Some("MUOS/save"),
        ),
        (
            &["system/knulli.conf", "saves/snes/x", "roms/snes/a.sfc"],
            "roms",
            Some("saves"),
        ),
        (
            &["anbernic/x", "saves_RA/x", "Roms/SFC/a.sfc"],
            "Roms",
            Some("saves_RA"),
        ),
        (
            &["muos/Save/x", "Roms/SNES/a.sfc"],
            "Roms",
            Some("muos/Save"),
        ),
        (&["SNES/a.sfc", "GBA/b.gba"], "", None),
    ] {
        let p = look(rels);
        assert_eq!(place(&p, PlaceRole::Roms), Some(roms), "{rels:?}");
        assert_eq!(place(&p, PlaceRole::Saves), saves, "{rels:?}");
    }
}

#[test]
fn an_unreadable_root_is_an_error() {
    let t = TempDir::new().unwrap();
    assert!(probe(&t.path().join("gone"), None).is_err());
}

#[test]
fn looking_changes_nothing() {
    let t = tree(&["MUOS/save/file/x", "ROMS/SNES/a.sfc", "DCIM/b.jpg"]);
    let before = snapshot(t.path());
    probe(t.path(), None).unwrap();
    assert_eq!(snapshot(t.path()), before);
}
