//! What a console shows of what is copied, and the folder it wants (devices
//! spec V18, V19, V20).

#[path = "devices_fx/computer.rs"]
mod computer;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use computer::Computer;
use coverly_core::devices::detect::{device_profiles, ANBERNIC_ANDROID};
use coverly_core::devices::shows::{shows, Folder, Folders, Shows};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::{Place, PlaceRole};
use coverly_core::profiles::Profile;
use coverly_core::systems::SystemDb;
use devices_fx::files;

fn profile(id: &str) -> Profile {
    let mut all = device_profiles().into_iter().map(|p| p.profile);
    all.find(|p| p.id == id).unwrap()
}

fn seen(id: &str, android: Option<bool>, system: &str, files: &[&str]) -> Shows {
    shows(&profile(id), android, &SystemDb::builtin(), system, files)
}

fn no(ext: &str) -> Shows {
    Shows::No { ext: ext.into() }
}

#[test]
fn one_listed_file_is_enough() {
    let game = ["ps2/G/G.cue", "ps2/G/G.bin"];
    assert_eq!(seen("esde", None, "ps2", &game), Shows::Yes);
    assert_eq!(seen("esde", None, "ps2", &game[..1]), no("cue"));
    // What is not of the system does not make it show.
    let beside = ["3ds/A.cia", "3ds/A.txt"];
    assert_eq!(seen("esde", None, "3ds", &beside), no("cia"));
}

#[test]
fn a_format_per_gap_of_each_frontend() {
    for (id, system, file) in [
        ("esde", "3ds", "A.CIA"),
        ("esde", "switch", "A.nsz"),
        ("esde", "psvita", "A.vpk"),
        ("batocera", "wonderswan", "A.wsc"),
        ("batocera", "3ds", "A.3dsx"),
        ("knulli", "ps2", "A.zso"),
        ("knulli", "ps3", "A.iso"),
    ] {
        let ext = file.rsplit('.').next().unwrap().to_lowercase();
        assert_eq!(seen(id, None, system, &[file]), no(&ext), "{id} {file}");
    }
    assert_eq!(seen("batocera", None, "3ds", &["A.cia"]), Shows::Yes);
}

#[test]
fn zso_only_stops_on_android() {
    let on = |id, android| seen(id, android, "ps2", &["ps2/A.zso"]);
    let not = |sure| Shows::NotOnAndroid {
        ext: "zso".into(),
        sure,
    };
    assert_eq!(on("esde", Some(true)), not(true));
    assert_eq!(on("esde", Some(false)), not(false));
    assert_eq!(on("esde", None), not(false));
    assert_eq!(on("batocera", Some(true)), Shows::Yes);
}

#[test]
fn nothing_known_is_said() {
    for id in ["anbernic-stock", ANBERNIC_ANDROID, "muos"] {
        assert_eq!(seen(id, None, "3ds", &["A.cia"]), Shows::NotKnown, "{id}");
    }
}

/// A device of `profile` with `rels` on its card.
fn card(profile: &str, roms: &str, rels: &[&str]) -> (tempfile::TempDir, Computer) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().canonicalize().unwrap().join("CONSOLE");
    files(&path, rels);
    let mut c = Computer::with(&path);
    let patch = DevicePatch {
        profile_id: Some(profile.into()),
        places: vec![Place {
            role: PlaceRole::Roms,
            emulator: String::new(),
            rel_path: roms.into(),
            by_user: true,
        }],
        ..DevicePatch::default()
    };
    c.f.db.update_device(&c.device, &patch).unwrap();
    (tmp, c)
}

fn folder(c: &Computer, system: &str) -> Folder {
    let device = c.f.db.device(&c.device).unwrap();
    let systems = SystemDb::builtin();
    let all = Folders::of(&c.f.db, &device, &c.path, &systems).unwrap();
    all.of_system(&systems, system)
}

fn is(name: &str) -> Folder {
    Folder::Is(name.into())
}

#[test]
fn a_folder_that_is_there_is_used_as_it_is_spelled() {
    let (_tmp, c) = card("batocera", "roms", &["roms/GBA/A.gba", "roms/genesis/A.md"]);
    assert_eq!(folder(&c, "gba"), is("GBA"));
    assert_eq!(folder(&c, "snes"), is("snes"));
    // Batocera does not look in it: more games there would not be seen.
    assert_eq!(folder(&c, "megadrive"), is("megadrive"));
    // ES-DE has both names.
    let (_tmp, c) = card("esde", "ROMs", &["ROMs/genesis/A.md"]);
    assert_eq!(folder(&c, "megadrive"), is("genesis"));
}

#[test]
fn a_system_without_a_folder_is_absent() {
    let (_tmp, c) = card("esde", "ROMs", &["ROMs/gba/A.gba"]);
    assert_eq!(folder(&c, "ps5"), Folder::None);
}

#[test]
fn anbernic_android_asks_for_a_new_folder_once() {
    let (_tmp, mut c) = card(ANBERNIC_ANDROID, "", &["PS/A.chd", "Android/data/x"]);
    assert_eq!(folder(&c, "psx"), is("PS"));
    let Folder::Ask(proposed) = folder(&c, "gba") else {
        panic!("not asked");
    };
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "gba".into(),
            accepted: None,
            emulator: None,
            folder: Some(proposed.clone()),
        }],
        ..DevicePatch::default()
    };
    c.f.db.update_device(&c.device, &patch).unwrap();
    assert_eq!(folder(&c, "gba"), Folder::Is(proposed));
}

/// Its card says so at the next read, and it is not forgotten.
#[test]
fn a_card_of_an_android_device_is_known() {
    let (_tmp, mut c) = card(
        "esde",
        "ROMs",
        &["ROMs/gba/A.gba", "ROMs/gba/B.gba", "ROMs/gba/C.gba"],
    );
    assert_eq!(c.stored().android, None);
    c.compare();
    assert_eq!(c.stored().android, Some(false));
    files(&c.path, &["Android/data/x"]);
    c.compare();
    std::fs::remove_dir_all(c.path.join("Android")).unwrap();
    c.compare();
    assert_eq!(c.stored().android, Some(true));
}
