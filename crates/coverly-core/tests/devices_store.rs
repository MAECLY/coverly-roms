//! Devices as rows (devices spec §3, V1–V6): added, corrected, forgotten.

#[path = "library_fx/mod.rs"]
mod library_fx;

use coverly_core::devices::store::{CheckedPlace, DevicePatch, NewDevice, SystemPatch};
use coverly_core::devices::{CardWant, DeviceError, Place, PlaceRole};
use coverly_core::volumes::VolumeIdentity;
use library_fx::fx;

fn new(path: &str, volume_id: &str, nickname: &str) -> NewDevice {
    NewDevice {
        place: CheckedPlace {
            real: path.into(),
            identity: VolumeIdentity {
                id: volume_id.into(),
                weak: volume_id.starts_with("path:"),
                mount: path.into(),
                label: Some("CARD".into()),
            },
            serial: None,
            rel_path: String::new(),
            space: None,
            card_id: None,
            fat32: Some(true),
        },
        nickname: nickname.into(),
        icon: String::new(),
        profile_id: "anbernic-stock".into(),
        places: Vec::new(),
        systems: Vec::new(),
        apart_ok: false,
        is_copy: false,
        card_want: CardWant::Ask,
    }
}

fn place(role: PlaceRole, rel: &str) -> Place {
    Place {
        role,
        emulator: String::new(),
        rel_path: rel.into(),
        by_user: true,
    }
}

fn folder(system: &str, rel: &str) -> SystemPatch {
    SystemPatch {
        system_id: system.into(),
        folder: Some(rel.into()),
        ..Default::default()
    }
}

#[test]
fn a_device_is_added_changed_and_forgotten() {
    let mut f = fx();
    let d =
        f.db.add_device(&new("/card", "uuid:X", "Mi Anbernic"), 10)
            .unwrap();
    assert_eq!(
        (d.nickname.as_str(), d.icon.as_str(), d.storages.len()),
        ("Mi Anbernic", "handheld", 1)
    );
    let s = &d.storages[0];
    assert_eq!((s.volume_id.as_str(), s.fat32), ("uuid:X", Some(true)));
    let patch = DevicePatch {
        nickname: Some("  Otra  ".into()),
        ..Default::default()
    };
    f.db.update_device(&d.id, &patch).unwrap();
    assert_eq!(f.db.device(&d.id).unwrap().nickname, "Otra");
    f.db.forget_device(&d.id).unwrap();
    assert!(f.db.devices().unwrap().is_empty());
    assert!(matches!(
        f.db.forget_device(&d.id),
        Err(DeviceError::NotFound)
    ));
}

#[test]
fn a_copied_card_marks_both_ids_as_shared() {
    let mut f = fx();
    f.db.add_device(&new("/a", "uuid:X", "A"), 1).unwrap();
    let copy = NewDevice {
        is_copy: true,
        card_want: CardWant::Ask,
        ..new("/b", "uuid:X", "B")
    };
    f.db.add_device(&copy, 2).unwrap();
    let devices = f.db.devices().unwrap();
    assert!(devices.iter().all(|d| d.storages[0].volume_shared));
}

#[test]
fn two_folders_of_one_disk_share_nothing() {
    let mut f = fx();
    for name in ["A", "B"] {
        let mut n = new("/disk", "uuid:X", name);
        n.place.rel_path = name.into();
        f.db.add_device(&n, 1).unwrap();
    }
    let devices = f.db.devices().unwrap();
    assert!(devices.iter().all(|d| !d.storages[0].volume_shared));
}

#[test]
fn a_name_is_trimmed_and_limited() {
    let mut f = fx();
    for name in ["   ".to_string(), "x".repeat(81)] {
        let err = f.db.add_device(&new("/a", "uuid:X", &name), 1).unwrap_err();
        assert!(matches!(err, DeviceError::BadName), "{err:?}");
    }
}

#[test]
fn a_profile_must_exist() {
    let mut f = fx();
    let bad = NewDevice {
        profile_id: "nada".into(),
        ..new("/a", "uuid:X", "A")
    };
    assert!(matches!(
        f.db.add_device(&bad, 1),
        Err(DeviceError::BadProfile)
    ));
}

#[test]
fn folders_must_stay_inside() {
    let mut f = fx();
    let d = f.db.add_device(&new("/a", "uuid:X", "A"), 1).unwrap();
    for rel in ["..", "a/../../b", "/etc", "a\0b"] {
        for patch in [
            DevicePatch {
                places: vec![place(PlaceRole::Art, rel)],
                ..Default::default()
            },
            DevicePatch {
                systems: vec![folder("gba", rel)],
                ..Default::default()
            },
        ] {
            let err = f.db.update_device(&d.id, &patch).unwrap_err();
            assert!(matches!(err, DeviceError::BadFolder(_)), "{rel:?}: {err:?}");
        }
    }
    // One that reached the database another way is not joined to a path.
    f.db.conn()
        .execute("UPDATE device_places SET rel_path = '../../etc'", [])
        .unwrap();
    assert!(matches!(
        f.db.device_places(&d.storages[0].id),
        Err(DeviceError::BadFolder(_))
    ));
}

#[test]
fn a_system_can_be_pointed_at_a_folder_and_back() {
    let mut f = fx();
    let d = f.db.add_device(&new("/a", "uuid:X", "A"), 1).unwrap();
    let mut change = |systems| {
        let patch = DevicePatch {
            systems,
            ..Default::default()
        };
        f.db.update_device(&d.id, &patch).unwrap();
        f.db.device_systems(&d.id).unwrap()
    };
    let mine = folder("gba", "Juegos de GBA");
    assert_eq!(change(vec![mine.clone()]), [mine]);
    let back = SystemPatch {
        system_id: "gba".into(),
        ..Default::default()
    };
    assert_eq!(change(vec![back]), []);
}

#[test]
fn places_default_to_the_root() {
    let mut f = fx();
    let d = f.db.add_device(&new("/a", "uuid:X", "A"), 1).unwrap();
    let places = f.db.device_places(&d.storages[0].id).unwrap();
    assert_eq!(places.len(), 1);
    assert_eq!(
        (places[0].role, places[0].rel_path.as_str()),
        (PlaceRole::Roms, "")
    );
}

#[test]
fn devices_keep_their_order() {
    let mut f = fx();
    for (name, id) in [("Z", "uuid:1"), ("A", "uuid:2"), ("M", "uuid:3")] {
        f.db.add_device(&new("/a", id, name), 1).unwrap();
    }
    let names: Vec<_> = f.db.devices().unwrap();
    let names: Vec<_> = names.iter().map(|d| d.nickname.as_str()).collect();
    assert_eq!(names, ["Z", "A", "M"]);
}

#[test]
fn the_wish_about_the_card_file_is_kept() {
    let mut f = fx();
    let d =
        f.db.add_device(
            &NewDevice {
                card_want: CardWant::Off,
                ..new("/card", "uuid:X", "Mi Anbernic")
            },
            10,
        )
        .unwrap();
    let s = &d.storages[0];
    assert_eq!(
        (s.card_want, &s.card_id, s.card_shared, &s.card_index),
        (CardWant::Off, &None, false, &None)
    );
    f.db.set_card_want(&s.id, CardWant::On).unwrap();
    let now = f.db.device_storage(&s.id).unwrap();
    assert_eq!(now.card_want, CardWant::On);
    assert!(matches!(
        f.db.set_card_want("nobody", CardWant::On),
        Err(DeviceError::NotFound)
    ));
}
