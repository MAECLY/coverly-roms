//! Reading the games of a device (devices spec V11).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::collections::BTreeMap;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use coverly_core::devices::detect::probe;
use coverly_core::devices::identity::Answers;
use coverly_core::devices::kept::store_read;
use coverly_core::devices::places::check_place;
use coverly_core::devices::read::{read_storage, DeviceRead, ReadEnv, ReadStep};
use coverly_core::devices::store::{DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::{ArtPlace, Device, DeviceError};
#[cfg(unix)]
use coverly_core::devices::{Place, PlaceRole};
use coverly_core::library::ForbiddenDirs;
use coverly_core::systems::SystemDb;
use devices_fx::{files, put, tree, T};
use library_fx::{fx, Fx};

/// A card with `rels` on it, stored as a device of `profile` with the
/// places Coverly proposes, and pointed at.
struct Card {
    f: Fx,
    path: PathBuf,
    device: Device,
    answers: Answers,
}

fn card(profile: &str, rels: &[&str]) -> Card {
    let mut f = fx();
    let path = f.base.join("console");
    files(&path, rels);
    f.fake.mount(&path, "uuid:CONSOLE");
    let mut places = probe(&path, None).unwrap().places;
    if profile == "muos" {
        places[0].rel_path = "ROMS".into();
    }
    let new = NewDevice {
        place: check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &path).unwrap(),
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: profile.into(),
        places,
        systems: Vec::new(),
        apart_ok: false,
        is_copy: false,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    let device = f.db.add_device(&new, 1).unwrap();
    let mut answers = Answers::default();
    answers.say(&f.fake, &path, &device.storages[0]);
    Card {
        f,
        path,
        device,
        answers,
    }
}

impl Card {
    fn read_with(&self, progress: &mut dyn FnMut(ReadStep)) -> Result<DeviceRead, DeviceError> {
        let systems = SystemDb::builtin();
        let env = ReadEnv {
            resolver: &self.f.fake,
            systems: &systems,
            answers: &self.answers,
            cancel: &AtomicBool::new(false),
        };
        read_storage(&self.f.db, &self.device.storages[0].id, &env, progress)
    }

    fn read(&self) -> Result<DeviceRead, DeviceError> {
        self.read_with(&mut |_| {})
    }

    /// Why it was not whole.
    fn holes(&self) -> Vec<String> {
        match self.read() {
            Err(DeviceError::Incomplete { folders, .. }) => folders,
            other => panic!("{other:?}"),
        }
    }
}

fn per_system(read: &DeviceRead) -> BTreeMap<&str, usize> {
    let mut out = BTreeMap::new();
    for g in &read.games {
        *out.entry(g.game.system_id.as_str()).or_default() += 1;
    }
    out
}

#[cfg(unix)]
fn mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn reads_each_frontend() {
    for (profile, rels) in [
        ("anbernic-stock", ["Roms/GBA/A.gba", "Roms/PS/B.chd"]),
        ("anbernic-android", ["Roms/GBA/A.gba", "Roms/PSX/B.chd"]),
        ("muos", ["ROMS/gba/A.gba", "ROMS/psx/B.chd"]),
        ("batocera", ["roms/gba/A.gba", "roms/psx/B.chd"]),
        ("esde", ["ROMs/gba/A.gba", "ROMs/psx/B.chd"]),
        ("onion", ["Roms/GBA/A.gba", "Roms/PS/B.chd"]),
        ("retroarch", ["gba/A.gba", "psx/B.chd"]),
    ] {
        let read = card(profile, &rels).read().unwrap();
        let want = BTreeMap::from([("gba", 1), ("psx", 1)]);
        assert_eq!(per_system(&read), want, "{profile}");
        let paths: Vec<&str> = read
            .games
            .iter()
            .map(|g| g.game.rel_path.as_str())
            .collect();
        assert_eq!(paths, rels, "{profile}");
    }
    let minui = card("minui", &["Roms/Game Boy Advance (GBA)/A.gba"]);
    assert_eq!(per_system(&minui.read().unwrap()), [("gba", 1)].into());
}

#[test]
fn a_folder_pointed_at_by_hand_is_read() {
    let mut c = card(
        "anbernic-android",
        &["Roms/GBA/A.gba", "Roms/Mis juegos de PS1/B.chd"],
    );
    let read = c.read().unwrap();
    assert_eq!(per_system(&read), [("gba", 1)].into());
    assert_eq!(read.unknown_folders, ["Mis juegos de PS1"]);
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "psx".into(),
            folder: Some("Mis juegos de PS1".into()),
            ..SystemPatch::default()
        }],
        ..DevicePatch::default()
    };
    c.f.db.update_device(&c.device.id, &patch).unwrap();
    let read = c.read().unwrap();
    assert_eq!(per_system(&read), [("gba", 1), ("psx", 1)].into());
    assert!(read.unknown_folders.is_empty());
}

/// The games are in the root of a card that was in a phone: the root is
/// not listed, and what else is there is not told.
#[test]
fn the_root_of_an_android_card_is_only_asked() {
    let c = card(
        "anbernic-android",
        &[
            "Android/data/x",
            "GBA/A.gba",
            "psx/B.chd",
            "Contratos/a.pdf",
        ],
    );
    let read = c.read().unwrap();
    assert_eq!(per_system(&read), [("gba", 1), ("psx", 1)].into());
    assert!(read.unknown_folders.is_empty());
    #[cfg(unix)]
    {
        // It can be entered, and not listed.
        mode(&c.path, 0o311);
        let read = c.read();
        mode(&c.path, 0o755);
        assert_eq!(read.unwrap().games.len(), 2);
    }
}

#[test]
fn nothing_changes_on_the_card() {
    let c = card(
        "batocera",
        &["roms/gba/A.gba", "roms/dos/B/B.EXE", "saves/gba/A.srm"],
    );
    let before = tree(&c.path);
    probe(&c.path, None).unwrap();
    c.read().unwrap();
    assert_eq!(tree(&c.path), before);
    #[cfg(unix)]
    {
        mode(&c.path, 0o555);
        let read = c.read();
        mode(&c.path, 0o755);
        read.unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_folder_without_permission_makes_it_incomplete() {
    let c = card("batocera", &["roms/gba/A.gba", "roms/dos/B/B.EXE"]);
    let closed = c.path.join("roms/dos/B/SAVES");
    std::fs::create_dir(&closed).unwrap();
    mode(&closed, 0);
    let as_root = std::fs::read_dir(&closed).is_ok();
    if !as_root {
        assert_eq!(c.holes(), ["roms/dos/B/SAVES"]);
    }
    mode(&closed, 0o755);
}

/// An archive that cannot be opened may be a game: it says nothing of the
/// others.
#[cfg(unix)]
#[test]
fn a_closed_archive_does_not() {
    let c = card("batocera", &["roms/psx/A.chd", "roms/psx/B.zip"]);
    let closed = c.path.join("roms/psx/B.zip");
    mode(&closed, 0);
    let read = c.read();
    mode(&closed, 0o644);
    assert_eq!(read.unwrap().games.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_closed_android_folder_does_not() {
    let c = card("esde", &["ROMs/gba/A.gba", "Android/data/x"]);
    let closed = c.path.join("Android/data");
    mode(&closed, 0);
    let read = c.read();
    mode(&closed, 0o755);
    assert_eq!(read.unwrap().games.len(), 1);
}

#[test]
fn a_card_that_was_full_and_now_is_empty_is_incomplete() {
    let names = ["a", "b", "c", "d", "e"].map(|n| format!("roms/gba/{n}.gba"));
    let c = card("batocera", &names.each_ref().map(String::as_str));
    let mut c = c;
    let read = c.read().unwrap();
    coverly_core::devices::kept::store_read(&mut c.f.db, &read, false, 2).unwrap();
    for n in &names {
        std::fs::remove_file(c.path.join(n)).unwrap();
    }
    let storage = &c.f.db.devices().unwrap()[0].storages[0];
    c.answers.say(&c.f.fake, &c.path, storage);
    assert_eq!(c.holes(), ["roms"]);
}

#[test]
fn another_card_in_the_middle() {
    let c = card("batocera", &["roms/gba/A.gba", "roms/psx/B.chd"]);
    let mut swapped = false;
    let read = c.read_with(&mut |step| {
        if matches!(step, ReadStep::System { done: 1, .. }) {
            swapped = true;
            c.f.fake.unmount(&c.path);
            std::fs::rename(&c.path, c.f.base.join("gone")).unwrap();
            files(&c.path, &["roms/gba/Z.gba"]);
            c.f.fake.mount(&c.path, "uuid:OTHER");
        }
    });
    assert!(swapped);
    assert!(matches!(read, Err(DeviceError::Changed)), "{read:?}");
}

#[test]
fn odd_sheets_are_marked() {
    let c = card(
        "batocera",
        &["x", "roms/psx/ok.bin", "roms/psx/two (Track 1).bin"],
    );
    put(&c.path, "roms/psx/list.m3u", b"../../x\n", T);
    put(&c.path, "roms/psx/ok.cue", b"FILE \"ok.bin\" BINARY\n", T);
    let two = "FILE \"two (Track 1).bin\" BINARY\nFILE \"two (Track 2).bin\" BINARY\n";
    put(&c.path, "roms/psx/two.cue", two.as_bytes(), T);
    let read = c.read().unwrap();
    let odd: BTreeMap<&str, bool> = (read.games.iter())
        .map(|g| (g.game.rel_path.as_str(), g.odd_sheet))
        .collect();
    let want = [
        ("roms/psx/list.m3u", true),
        ("roms/psx/ok.cue", false),
        ("roms/psx/two.cue", true),
    ];
    assert_eq!(odd, want.into());
    let all = read.games.iter().flat_map(|g| &g.game.files);
    assert!(all.clone().all(|f| f.rel_path.starts_with("roms/psx/")));
    assert_eq!(all.count(), 5);
}

#[test]
fn our_own_folder_is_not_a_game() {
    for games in ["roms/", ""] {
        let gba = format!("{games}gba/A.gba");
        let own = format!("{games}.coverly/x.gba");
        let c = card("batocera", &[&gba, ".coverly/card.coverly", &own]);
        let read = c.read().unwrap();
        assert_eq!(read.games.len(), 1);
        assert!(read.unknown_folders.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn saves_are_not_entered() {
    let mut c = card("batocera", &["roms/gba/A.gba", "roms/partidas/A.srm"]);
    let patch = DevicePatch {
        places: vec![Place {
            role: PlaceRole::Saves,
            emulator: String::new(),
            rel_path: "roms/partidas".into(),
            by_user: true,
        }],
        ..DevicePatch::default()
    };
    c.f.db.update_device(&c.device.id, &patch).unwrap();
    let closed = c.path.join("roms/partidas");
    mode(&closed, 0);
    let read = c.read();
    mode(&closed, 0o755);
    let read = read.unwrap();
    assert_eq!(read.games.len(), 1);
    assert!(read.unknown_folders.is_empty());
}

#[test]
fn a_licence_is_dropped() {
    let c = card(
        "batocera",
        &[
            "roms/dos/B/B.EXE",
            "roms/ps3/G.ps3/PS3_GAME/USRDIR/EBOOT.BIN",
            "roms/ps3/G.ps3/x.rap",
        ],
    );
    let read = c.read().unwrap();
    assert!(read.games.iter().any(|g| g.game.system_id == "ps3"));
    let mut all = read.games.iter().flat_map(|g| &g.game.files);
    assert!(all.all(|f| !f.rel_path.ends_with(".rap")));
}

#[test]
fn an_unplugged_card_and_a_doubt_say_so() {
    let mut c = card("batocera", &["roms/gba/A.gba"]);
    c.answers = Answers::default();
    assert!(matches!(c.read(), Err(DeviceError::NeedsAnswer(_))));
    c.f.fake.unmount(&c.path);
    assert!(matches!(c.read(), Err(DeviceError::NotConnected)));
}

#[test]
fn names_of_a_sheet_that_leave_its_folder_are_not_kept() {
    let mut c = card("batocera", &["roms/psx/in.bin", "roms/psx/fine.bin"]);
    let sheets = [
        ("up", "../../saves/PRIVATE.srm"),
        ("up2", "..\\..\\saves\\PRIVATE.srm"),
        ("abs", "/Users/PRIVATE/a.bin"),
        ("drive", "C:\\PRIVATE\\a.bin"),
        ("keys", "prod.keys"),
        ("licence", "sub/PRIVATE.rap"),
    ];
    for (name, other) in sheets {
        let text = format!("FILE \"in.bin\" BINARY\nFILE \"{other}\" BINARY\n");
        let sheet = format!("roms/psx/{name}.cue");
        put(&c.path, &sheet, text.as_bytes(), T);
    }
    let fine = b"FILE \"fine.bin\" BINARY\n";
    put(&c.path, "roms/psx/fine.cue", fine, T);
    // The second read has the memory of the first.
    for _ in 0..2 {
        let read = c.read().unwrap();
        let odd = read.games.iter().filter(|g| g.odd_sheet).count();
        assert_eq!(odd, sheets.len());
        store_read(&mut c.f.db, &read, true, 2).unwrap();
        let kept: String = (c.f.db.conn())
            .query_row(
                "SELECT group_concat(evidence_json) FROM device_files",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(kept.contains("fine.bin"), "{kept}");
        assert!(
            !kept.contains("PRIVATE") && !kept.contains("prod"),
            "{kept}"
        );
    }
}

#[test]
fn a_read_notes_the_block_and_the_place_of_art() {
    for (profile, rels, art) in [
        ("batocera", vec!["roms/gba/A.gba"], ArtPlace::Card),
        ("anbernic-stock", vec!["Roms/GBA/A.gba"], ArtPlace::Card),
        (
            "anbernic-android",
            vec!["Roms/GBA/A.gba"],
            ArtPlace::Unknown,
        ),
        ("esde", vec!["ROMs/gba/A.gba"], ArtPlace::Internal),
        (
            "esde",
            vec!["ROMs/gba/A.gba", "ES-DE/gamelists/gba/gamelist.xml"],
            ArtPlace::Card,
        ),
        ("retroarch", vec!["gba/A.gba"], ArtPlace::Internal),
    ] {
        let mut c = card(profile, &rels);
        let id = c.device.storages[0].id.clone();
        let before = c.f.db.device_storage(&id).unwrap();
        assert_eq!((before.cluster, before.art_place), (None, None));
        let read = c.read().unwrap();
        store_read(&mut c.f.db, &read, false, 2).unwrap();
        let after = c.f.db.device_storage(&id).unwrap();
        assert_eq!(after.art_place, Some(art), "{profile} {rels:?}");
        assert!(after.cluster.is_some_and(u64::is_power_of_two));
    }
}
