//! Which folder can be a device, and the library seen by another route
//! (devices spec V9).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;

use std::path::{Path, PathBuf};

use coverly_core::devices::places::{
    check_copy_place, check_place, looks_like_library, proven_apart,
};
use coverly_core::devices::store::NewDevice;
use coverly_core::devices::{DeviceError, NotAllowedWhy};
use coverly_core::library::ForbiddenDirs;
use coverly_core::volumes::{VolumeIdentity, VolumeResolver};
use devices_fx::{copy_tree, files, put, tree, T};
use library_fx::{fx, rescan, Fx};

fn forbidden(f: &Fx) -> ForbiddenDirs {
    ForbiddenDirs {
        home: Some(dir(f, "users/me")),
        app: vec![dir(f, "users/me/AppData/coverly")],
    }
}

fn dir(f: &Fx, rel: &str) -> PathBuf {
    let p = f.base.join(rel);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn refused(f: &Fx, path: &Path) -> DeviceError {
    check_place(&f.db, &f.fake, &forbidden(f), path).unwrap_err()
}

fn add(f: &mut Fx, path: &Path) -> String {
    let place = check_place(&f.db, &f.fake, &forbidden(f), path).unwrap();
    let new = NewDevice {
        place,
        nickname: "Mi Anbernic".into(),
        icon: String::new(),
        profile_id: "anbernic-stock".into(),
        places: Vec::new(),
        systems: Vec::new(),
        apart_ok: false,
        is_copy: false,
        card_want: coverly_core::devices::CardWant::Ask,
    };
    f.db.add_device(&new, 1).unwrap().id
}

#[test]
fn the_library_is_no_device() {
    let f = fx();
    let location = f.card.join("R");
    std::fs::create_dir_all(location.join("SFC")).unwrap();
    for path in [&location, &location.join("SFC"), &f.card] {
        assert!(
            matches!(refused(&f, path), DeviceError::IsLibrary),
            "{path:?}"
        );
    }
}

/// The whole of another drive may be a card; never the one of the system.
#[test]
fn the_drive_of_the_system_is_refused() {
    let f = fx();
    #[cfg(windows)]
    let drive = PathBuf::from(format!(
        "{}\\",
        std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
    ));
    #[cfg(not(windows))]
    let drive = PathBuf::from("/");
    let why = check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &drive);
    assert!(
        matches!(why, Err(DeviceError::NotAllowed(NotAllowedWhy::SystemRoot))),
        "{why:?}"
    );
}

/// The drive that holds the library, by its letter. The tests of CI are
/// built on another one than the system's.
#[cfg(windows)]
#[test]
fn the_whole_drive_of_the_library_is_refused() {
    let f = fx();
    let tmp = tempfile::TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let library = tmp.path().join("library");
    std::fs::create_dir_all(&library).unwrap();
    let real = std::fs::canonicalize(&library).unwrap();
    let drive = real.ancestors().last().unwrap().to_path_buf();
    f.fake.mount(&drive, "uuid:DRIVE");
    let rel = real.strip_prefix(&drive).unwrap();
    let rel = rel.to_string_lossy().replace('\\', "/");
    f.db.conn()
        .execute(
            "UPDATE roots SET volume_id = 'uuid:DRIVE', rel_path = ?1",
            [&rel],
        )
        .unwrap();
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let why = check_place(&f.db, &f.fake, &ForbiddenDirs::default(), &drive).unwrap_err();
    if drive.to_string_lossy().contains(&system) {
        let refused = DeviceError::NotAllowed(NotAllowedWhy::SystemRoot);
        assert_eq!(why.to_string(), refused.to_string());
    } else {
        assert!(matches!(why, DeviceError::IsLibrary), "{why:?}");
    }
    for path in [&library, &tmp.path().to_path_buf()] {
        let why = check_place(&f.db, &f.fake, &ForbiddenDirs::default(), path);
        assert!(matches!(why, Err(DeviceError::IsLibrary)), "{why:?}");
    }
}

#[test]
fn home_and_app_folders_are_refused() {
    let f = fx();
    let home = dir(&f, "users/me");
    let app = dir(&f, "users/me/AppData/coverly");
    for path in [&home, &home.parent().unwrap().to_path_buf()] {
        let why = refused(&f, path);
        // The parent of home also holds the data folder.
        assert!(
            matches!(
                why,
                DeviceError::NotAllowed(NotAllowedWhy::Home | NotAllowedWhy::AppDir)
            ),
            "{path:?}: {why:?}"
        );
    }
    let only_home = ForbiddenDirs {
        home: Some(home.clone()),
        app: Vec::new(),
    };
    for path in [&home, &home.parent().unwrap().to_path_buf()] {
        assert!(matches!(
            check_place(&f.db, &f.fake, &only_home, path),
            Err(DeviceError::NotAllowed(NotAllowedWhy::Home))
        ));
    }
    for path in [
        app.clone(),
        dir(&f, "users/me/AppData/coverly/x"),
        home.join("AppData"),
    ] {
        assert!(matches!(
            refused(&f, &path),
            DeviceError::NotAllowed(NotAllowedWhy::AppDir)
        ));
    }
    let card = dir(&f, "users/me/Cards/RG");
    assert!(check_place(&f.db, &f.fake, &forbidden(&f), &card).is_ok());
}

#[test]
fn what_is_not_a_folder_is_refused() {
    let f = fx();
    for path in [f.base.join("nothing"), put(&f.base, "a.txt", b"x", T)] {
        assert!(matches!(
            refused(&f, &path),
            DeviceError::NotAllowed(NotAllowedWhy::NotAFolder)
        ));
    }
}

#[test]
fn the_same_folder_twice_names_the_device() {
    let mut f = fx();
    let card = dir(&f, "rg");
    f.fake.mount(&card, "uuid:RG");
    let id = add(&mut f, &card);
    match refused(&f, &card) {
        DeviceError::NotAllowed(NotAllowedWhy::OtherDevice { device_id }) => {
            assert_eq!(device_id, id)
        }
        other => panic!("{other:?}"),
    }
    // A copy of it, when the user says it is one.
    assert!(check_copy_place(&f.db, &f.fake, &forbidden(&f), &card).is_ok());
}

/// On Windows the id may be the one of the slot of the reader.
#[test]
fn another_card_in_the_same_slot_is_another() {
    let mut f = fx();
    let card = dir(&f, "rg");
    f.fake.mount(&card, "uuid:SLOT");
    f.fake.set_serial("uuid:SLOT", 1);
    add(&mut f, &card);
    f.fake.set_serial("uuid:SLOT", 2);
    assert!(check_place(&f.db, &f.fake, &forbidden(&f), &card).is_ok());
}

#[test]
fn checking_touches_nothing() {
    let f = fx();
    let card = dir(&f, "rg");
    files(&card, &["Roms/SFC/a.sfc", "Roms/GBA/b.gba", "c.gba"]);
    let before = tree(&card);
    check_place(&f.db, &f.fake, &forbidden(&f), &card).unwrap();
    looks_like_library(&f.db, &f.fake, &card, "Roms").unwrap();
    assert_eq!(tree(&card), before);
}

/// A location with 15 SNES and 25 GBA games, scanned.
fn library_of_forty(id: &str) -> (Fx, PathBuf) {
    let mut f = fx();
    f.fake.unmount(&f.card);
    f.fake.mount(&f.card, id);
    f.db.conn()
        .execute("UPDATE roots SET volume_id = ?1", [id])
        .unwrap();
    let r = f.card.join("R");
    for i in 0..15 {
        put(&r, &format!("SNES/s{i}.sfc"), &vec![1; 100 + i], T);
    }
    for i in 0..25 {
        put(&r, &format!("GBA/g{i}.gba"), &vec![2; 200 + i], T);
    }
    rescan(&mut f, 1);
    (f, r)
}

#[test]
fn the_library_by_another_route_is_found_in_both_directions() {
    let (f, r) = library_of_forty("uuid:NAS");
    f.fake.remote.lock().unwrap().insert("uuid:NAS".into());
    let whole = dir(&f, "whole");
    copy_tree(&r, &whole);
    let part = dir(&f, "part");
    copy_tree(&r.join("SNES"), &part);
    let more = dir(&f, "more");
    copy_tree(&r, &more);
    for i in 0..200 {
        put(&more, &format!("NES/n{i}.nes"), &[3; 9], T);
    }
    for folder in [&whole, &part, &more] {
        let id = format!("path:{}", folder.display());
        f.fake.mount(folder, &id);
        assert_eq!(
            looks_like_library(&f.db, &f.fake, folder, "").unwrap(),
            Some(f.root.clone()),
            "{folder:?}"
        );
    }
    let inner = dir(&f, "inner");
    copy_tree(&r, &inner.join("roms"));
    f.fake.mount(&inner, "path:inner");
    assert!(looks_like_library(&f.db, &f.fake, &inner, "roms")
        .unwrap()
        .is_some());
}

#[test]
fn a_card_filled_from_the_library_is_not_the_library() {
    let (f, r) = library_of_forty("uuid:HDD");
    let card = dir(&f, "rg");
    copy_tree(&r, &card);
    f.fake.mount(&card, "uuid:RG");
    assert_eq!(looks_like_library(&f.db, &f.fake, &card, "").unwrap(), None);
    assert!(proven_apart(&f.fake, &card, &r));
}

#[test]
fn an_unplugged_location_counts_too() {
    let (f, r) = library_of_forty("uuid:HDD");
    let copy = dir(&f, "copy");
    copy_tree(&r, &copy);
    f.fake.mount(&copy, "uuid:RG");
    f.fake.unmount(&f.card);
    assert_eq!(
        looks_like_library(&f.db, &f.fake, &copy, "").unwrap(),
        Some(f.root.clone())
    );
}

#[test]
fn other_games_are_not_the_library() {
    let (f, r) = library_of_forty("path:x");
    let other_sizes = dir(&f, "sizes");
    for i in 0..15 {
        put(
            &other_sizes,
            &format!("SNES/s{i}.sfc"),
            &vec![1; 900 + i],
            T,
        );
    }
    let two = dir(&f, "two");
    for name in ["s0.sfc", "s1.sfc"] {
        std::fs::create_dir_all(two.join("SNES")).unwrap();
        std::fs::copy(r.join("SNES").join(name), two.join("SNES").join(name)).unwrap();
        devices_fx::set_date(&two.join("SNES").join(name), T);
    }
    for folder in [&other_sizes, &two] {
        assert_eq!(
            looks_like_library(&f.db, &f.fake, folder, "").unwrap(),
            None,
            "{folder:?}"
        );
    }
}

/// The root of a card that was in a phone is never listed (spec V11).
#[test]
fn only_folders_of_games_are_looked_into() {
    let (f, r) = library_of_forty("path:x");
    let phone = dir(&f, "phone");
    copy_tree(&r.join("SNES"), &phone.join("DCIM"));
    assert_eq!(
        looks_like_library(&f.db, &f.fake, &phone, "").unwrap(),
        None
    );
    copy_tree(&r.join("SNES"), &phone);
    assert!(looks_like_library(&f.db, &f.fake, &phone, "")
        .unwrap()
        .is_some());
    std::fs::create_dir(phone.join("Android")).unwrap();
    assert_eq!(
        looks_like_library(&f.db, &f.fake, &phone, "").unwrap(),
        None
    );
}

/// Volumes whose resolver does not say whether they are of this computer.
struct Mute<'a>(&'a dyn VolumeResolver);

impl VolumeResolver for Mute<'_> {
    fn mounted(&self) -> Vec<coverly_core::volumes::MountedVolume> {
        self.0.mounted()
    }
    fn identity(&self, path: &Path) -> Option<VolumeIdentity> {
        self.0.identity(path)
    }
}

#[test]
fn not_proven_apart() {
    let f = fx();
    let (a, b, weak, nas) = (dir(&f, "a"), dir(&f, "b"), dir(&f, "w"), dir(&f, "n"));
    let same = dir(&f, "a2");
    for (path, id) in [
        (&a, "uuid:A"),
        (&b, "uuid:B"),
        (&weak, "path:w"),
        (&nas, "uuid:N"),
        (&same, "uuid:A"),
    ] {
        f.fake.mount(path, id);
    }
    f.fake.remote.lock().unwrap().insert("uuid:N".into());
    assert!(proven_apart(&f.fake, &a, &b));
    for other in [&weak, &nas, &same] {
        assert!(!proven_apart(&f.fake, &a, other), "{other:?}");
        assert!(!proven_apart(&f.fake, other, &a), "{other:?}");
    }
    assert!(!proven_apart(&Mute(&f.fake), &a, &b));
}

/// Its own file says that a folder of another volume is a card there is
/// already, or a copy of it.
#[test]
fn a_known_card_id_is_already_added_or_a_copy() {
    let mut f = fx();
    let (a, b) = (dir(&f, "a"), dir(&f, "b"));
    f.fake.mount(&a, "uuid:A");
    f.fake.mount(&b, "uuid:B");
    let device = add(&mut f, &a);
    let id = "ab".repeat(16);
    let file = format!("{{\n  \"coverly\": 1,\n  \"card\": \"{id}\",\n  \"os\": \"linux\"\n}}\n");
    put(&b, ".coverly/card.coverly", file.as_bytes(), T);
    check_place(&f.db, &f.fake, &forbidden(&f), &b).unwrap();
    f.db.conn()
        .execute("UPDATE device_storages SET card_id = ?1", [&id])
        .unwrap();
    match refused(&f, &b) {
        DeviceError::NotAllowed(NotAllowedWhy::OtherDevice { device_id }) => {
            assert_eq!(device_id, device)
        }
        other => panic!("{other:?}"),
    }
    let copy = check_copy_place(&f.db, &f.fake, &forbidden(&f), &b).unwrap();
    assert_eq!(copy.card_id.unwrap().as_str(), id);
}
