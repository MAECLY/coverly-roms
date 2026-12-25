//! Per-profile folder tables (systems batch 1, spec D5/D6): every `Named`
//! folder resolves back to its system under its profile, `Absent` ones are
//! marked as missing on the device, and names are Windows-safe. The tests
//! iterate whatever the tables hold, so they keep checking as systems land.

use std::collections::BTreeMap;

use coverly_core::profiles::frontends::{BATOCERA_SYSTEMS, ESDE_SYSTEMS, KNULLI_SYSTEMS};
use coverly_core::profiles::naming::{system_folder, validate_folder_override};
use coverly_core::profiles::{builtin_profiles, FolderNaming, ProfileFolder};
use coverly_core::systems::SystemDb;

const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn windows_safe(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !RESERVED.contains(&name.to_ascii_lowercase().as_str())
        && !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
}

#[test]
fn named_folders_resolve_back_and_absent_ones_are_marked() {
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    for p in builtin_profiles() {
        for (id, f) in &p.folders {
            let system = db
                .get(id)
                .unwrap_or_else(|| panic!("{}: unknown id {id}", p.id));
            let choice = system_folder(&p, system, &db, &none);
            match f {
                ProfileFolder::Named(n) => {
                    assert_eq!(&choice.folder, n, "{} {id}", p.id);
                    assert_eq!(
                        db.resolve_folder_in(Some(&p), n).map(|s| s.id.as_str()),
                        Some(id.as_str()),
                        "{} {n}",
                        p.id
                    );
                    assert!(validate_folder_override(&db, &p, id, n).is_ok());
                    assert!(windows_safe(n), "{n}");
                }
                ProfileFolder::Absent if choice.host.is_none() => {
                    assert_eq!(choice.on_device, Some(false), "{} {id}", p.id)
                }
                ProfileFolder::Absent => assert_ne!(choice.on_device, Some(false)),
            }
        }
    }
}

#[test]
fn every_alias_is_a_windows_safe_folder_name() {
    // Not only the first: any alias (scoped ones included) is accepted as
    // a user folder override or a custom layout's folder, and becomes one
    // path component under the ROMs root.
    for s in SystemDb::builtin().all() {
        for a in s.aliases.iter().chain(&s.scoped_aliases) {
            assert!(windows_safe(a), "{}: {a:?}", s.id);
        }
    }
}

#[test]
fn retroarch_has_no_table_and_anbernic_is_all_absent() {
    let ps = builtin_profiles();
    let ra = ps.iter().find(|p| p.id == "retroarch").unwrap();
    assert!(ra.folders.is_empty());
    let anb = ps.iter().find(|p| p.id == "anbernic-stock").unwrap();
    assert!(anb.folders.values().all(|f| *f == ProfileFolder::Absent));
}

#[test]
fn existing_systems_keep_their_folders() {
    // The common ones have the same name in every frontend.
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    for p in builtin_profiles() {
        for id in ["snes", "psx", "gba", "pcengine"] {
            assert!(!p.folders.contains_key(id), "{} {id}", p.id);
            if p.system_folder == FolderNaming::Id {
                let choice = system_folder(&p, db.get(id).unwrap(), &db, &none);
                assert_eq!(choice.folder, id, "{}", p.id);
            }
        }
    }
}

#[test]
fn every_system_has_a_folder_its_frontend_lists_or_none() {
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    for (id, listed) in [
        ("esde", ESDE_SYSTEMS),
        ("batocera", BATOCERA_SYSTEMS),
        ("knulli", KNULLI_SYSTEMS),
    ] {
        let p = builtin(id);
        for s in db.all() {
            let c = system_folder(&p, s, &db, &none);
            let shown = listed.contains(&c.folder.as_str());
            assert_eq!(c.on_device, Some(shown), "{id} {}: {}", s.id, c.folder);
            let absent = p.folders.get(&s.id) == Some(&ProfileFolder::Absent);
            assert_eq!(shown, !absent, "{id} {}: {}", s.id, c.folder);
        }
    }
}

#[test]
fn folders_have_the_name_of_each_frontend() {
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    for (system, esde, batocera, knulli) in [
        ("a2600", "atari2600", "atari2600", "atari2600"),
        ("a800", "atari800", "atari800", "atari800"),
        ("gw", "gameandwatch", "gameandwatch", "gameandwatch"),
        ("neocd", "neogeocd", "neogeocd", "neogeocd"),
        ("lynx", "atarilynx", "lynx", "lynx"),
        ("wonderswan", "wonderswan", "wswan", "wswan"),
        ("wonderswancolor", "wonderswancolor", "wswanc", "wswanc"),
        ("vic20", "vic20", "c20", "c20"),
        ("msx", "msx", "msx1", "msx1"),
        ("amiga", "amiga", "amiga500", "amiga500"),
        ("segacd", "segacd", "megacd", "segacd"),
        ("odyssey2", "odyssey2", "odyssey2", "o2em"),
        ("bbcmicro", "bbcmicro", "bbcmicro", "bbc"),
        ("cps1", "cps1", "fbneo", "fbneo"),
        ("cps3", "cps3", "fbneo", "fbneo"),
    ] {
        for (id, want) in [("esde", esde), ("batocera", batocera), ("knulli", knulli)] {
            let c = system_folder(&builtin(id), db.get(system).unwrap(), &db, &none);
            assert_eq!(c.folder, want, "{id} {system}");
        }
    }
}

#[test]
fn a_folder_of_an_earlier_version_still_resolves() {
    let db = SystemDb::builtin();
    let p = builtin("batocera");
    for (name, id) in [
        ("o2em", "odyssey2"),
        ("bbc", "bbcmicro"),
        ("segacd", "segacd"),
        // What Coverly 0.6.0 made.
        ("a2600", "a2600"),
        ("wonderswan", "wonderswan"),
        ("cps1", "cps1"),
    ] {
        let found = db.resolve_folder_in(Some(&p), name).map(|s| s.id.as_str());
        assert_eq!(found, Some(id), "{name}");
    }
    assert_eq!(p.older_folders["odyssey2"], ["o2em"]);
}

#[test]
fn a_folder_name_the_user_chose_still_counts() {
    // It was valid before `cps1` had a host in Batocera.
    let db = SystemDb::builtin();
    let p = builtin("batocera");
    let user = BTreeMap::from([("cps1".to_string(), "CPS1".to_string())]);
    assert!(validate_folder_override(&db, &p, "cps1", "CPS1").is_ok());
    let c = system_folder(&p, db.get("cps1").unwrap(), &db, &user);
    assert_eq!((c.folder.as_str(), c.host), ("CPS1", None));
}

#[test]
fn a_named_folder_wins_over_global_aliases_under_its_profile_only() {
    // A synthetic profile: `GBA` named for snes resolves to snes under it,
    // to gba everywhere else.
    let db = SystemDb::builtin();
    let mut p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "batocera")
        .unwrap();
    p.folders
        .insert("snes".into(), ProfileFolder::Named("GBA".into()));
    assert_eq!(p.folder_owner("gba"), Some("snes"));
    assert_eq!(
        db.resolve_folder_in(Some(&p), "gba").map(|s| s.id.as_str()),
        Some("snes")
    );
    assert_eq!(
        db.resolve_folder_in(None, "gba").map(|s| s.id.as_str()),
        Some("gba")
    );
    let choice = system_folder(&p, db.get("snes").unwrap(), &db, &BTreeMap::new());
    assert_eq!(choice.folder, "GBA");
    assert_eq!(choice.on_device, Some(true));
}

#[test]
fn absent_folder_keeps_the_rule_name_and_is_not_on_device() {
    let db = SystemDb::builtin();
    // A layout whose folders are not all known.
    let mut p = builtin("muos");
    p.folders.insert("snes".into(), ProfileFolder::Absent);
    let none = BTreeMap::new();
    let choice = system_folder(&p, db.get("snes").unwrap(), &db, &none);
    assert_eq!(choice.folder, "snes");
    assert_eq!(choice.on_device, Some(false));
    // A user override is the user's choice: no «no folder on device» note.
    let user = BTreeMap::from([("snes".to_string(), "SFC".to_string())]);
    let choice = system_folder(&p, db.get("snes").unwrap(), &db, &user);
    assert_eq!(choice.folder, "SFC");
    assert_eq!(choice.on_device, None);
}

#[test]
fn absent_system_with_a_host_keeps_the_host_folder_without_the_note() {
    // P-3: the host folder exists on the device by definition.
    let db = SystemDb::builtin();
    let mut p = builtin_profiles()
        .into_iter()
        .find(|p| p.id == "onion")
        .unwrap();
    p.folders.insert("ngpc".into(), ProfileFolder::Absent);
    let choice = system_folder(&p, db.get("ngpc").unwrap(), &db, &BTreeMap::new());
    assert_eq!(choice.host.as_deref(), Some("ngp"));
    assert_ne!(choice.on_device, Some(false));
    assert_eq!(
        db.resolve_folder_in(Some(&p), &choice.folder)
            .map(|s| s.id.as_str()),
        Some("ngp")
    );
}

#[test]
fn scoped_aliases_resolve_only_under_a_profile() {
    let db = SystemDb::builtin()
        .with_overrides(
            r#"
            [[system]]
            id = "zzbox"
            name = "ZZ Box"
            aliases = ["zzbox", "dragon"]
            extensions = ["zzb"]
            scoped_aliases = ["dragon"]
            "#,
        )
        .unwrap();
    let p = builtin_profiles().into_iter().next().unwrap();
    assert!(db.resolve_folder_in(None, "Dragon").is_none());
    assert_eq!(
        db.resolve_folder_in(Some(&p), "Dragon")
            .map(|s| s.id.as_str()),
        Some("zzbox")
    );
    assert!(db.resolve_folder_in(Some(&p), "").is_none());
}

fn builtin(id: &str) -> coverly_core::profiles::Profile {
    builtin_profiles().into_iter().find(|p| p.id == id).unwrap()
}

#[test]
fn anbernic_hosts_keep_old_destinations() {
    // D23: the stock card has `PCE` and `SFC` only, so a SuperGrafx or
    // Satellaview game lands where it did before the batch.
    let db = SystemDb::builtin();
    let p = builtin("anbernic-stock");
    let none = BTreeMap::new();
    for (id, host, folder) in [
        ("supergrafx", "pcengine", "PCE"),
        ("satellaview", "snes", "SFC"),
    ] {
        let c = system_folder(&p, db.get(id).unwrap(), &db, &none);
        assert_eq!(
            (c.folder.as_str(), c.host.as_deref(), c.on_device),
            (folder, Some(host), Some(true)),
            "{id}"
        );
    }
    // Sufami Turbo never gets a host (no evidence the SFC core runs it).
    let c = system_folder(&p, db.get("sufami").unwrap(), &db, &none);
    assert_eq!((c.host, c.on_device), (None, Some(false)));
    // Onion has its own SGFX and SATELLAVIEW folders: no host there.
    let onion = builtin("onion");
    let c = system_folder(&onion, db.get("supergrafx").unwrap(), &db, &none);
    assert_eq!((c.folder.as_str(), c.host), ("SGFX", None));
}

#[test]
fn pico_is_sega_pico_only_on_batocera() {
    use coverly_core::profiles::custom::{validate_profile, ProfileFile};
    // D6: `pico` is Sega Pico on Batocera/Knulli, PICO-8 elsewhere and
    // with no profile.
    let db = SystemDb::builtin();
    let id = |s: Option<&coverly_core::systems::System>| s.map(|s| s.id.clone());
    let batocera = builtin("batocera");
    assert_eq!(
        id(db.resolve_folder_in(Some(&batocera), "pico")),
        Some("pico".into())
    );
    for other in ["onion", "anbernic-stock", "muos"] {
        assert_eq!(
            id(db.resolve_folder_in(Some(&builtin(other)), "PICO")),
            Some("pico8".into()),
            "{other}"
        );
    }
    assert_eq!(id(db.resolve_folder("pico")), Some("pico8".into()));
    assert_eq!(
        id(db.resolve_folder_in(Some(&builtin("muos")), "segapico")),
        Some("pico".into())
    );
    // A custom Batocera clone keeps `pico` as Sega Pico's folder.
    let mut file = ProfileFile::from_profile(&batocera);
    file.id = "my-batocera".into();
    assert_eq!(
        file.folder_names.get("pico").map(String::as_str),
        Some("pico")
    );
    let ids: Vec<String> = builtin_profiles().into_iter().map(|p| p.id).collect();
    assert!(validate_profile(&file, &ids).is_empty());
}

#[test]
fn scoped_aliases_need_a_profile() {
    // D22: everyday words (`Dragon`, `coco`, `moto`, `bbc`) resolve only
    // under a profile, so a pile folder named so is still organised and
    // profile detection never counts it. (`PET` joins with Task 10.)
    let db = SystemDb::builtin();
    for name in [
        "Dragon", "dragon32", "dragon64", "coco", "moto", "theodore", "bbc",
    ] {
        assert!(db.resolve_folder(name).is_none(), "{name}");
    }
    let id = |s: Option<&coverly_core::systems::System>| s.map(|s| s.id.clone());
    let batocera = builtin("batocera");
    for (name, want) in [
        ("dragon64", "dragon"),
        ("Dragon", "dragon"),
        ("coco", "coco"),
        ("moto", "thomson"),
        ("bbc", "bbcmicro"),
    ] {
        assert_eq!(
            id(db.resolve_folder_in(Some(&batocera), name)),
            Some(want.into()),
            "{name}"
        );
    }
    // Distinctive names stay global.
    for (name, want) in [
        ("zxspectrum", "zxspectrum"),
        ("ZXS", "zxspectrum"),
        ("amstradcpc", "amstradcpc"),
        ("BBCMICRO", "bbcmicro"),
        ("trs80coco", "coco"),
        ("thomson", "thomson"),
        ("to8", "thomson"),
        ("ti99", "ti99"),
        ("zx81", "zx81"),
    ] {
        assert_eq!(id(db.resolve_folder(name)), Some(want.into()), "{name}");
    }
    // Computers II (Task 9): `x1` is scoped, `X1` (its first alias) too.
    for name in ["x1", "X1"] {
        assert!(db.resolve_folder(name).is_none(), "{name}");
    }
    let esde = builtin("esde");
    assert_eq!(
        id(db.resolve_folder_in(Some(&esde), "x1")),
        Some("x1".into())
    );
    for (name, want) in [
        ("x68000", "x68000"),
        ("x68k", "x68000"),
        ("pc98", "pc98"),
        ("pc9800", "pc98"),
        ("pc88", "pc88"),
        ("pc8000", "pc88"),
    ] {
        assert_eq!(id(db.resolve_folder(name)), Some(want.into()), "{name}");
    }
    let tmp = tempfile::tempdir().unwrap();
    for dir in ["Dragon", "coco"] {
        let d = tmp.path().join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("game.cas"), b"x").unwrap();
    }
    let detect = |root: &std::path::Path| {
        coverly_core::profiles::detect_with_fallback(root, "batocera", &db)
    };
    assert!(detect(tmp.path()).is_empty());
    // The same layout with distinctive names is a library.
    let other = tempfile::tempdir().unwrap();
    for dir in ["zxspectrum", "amstradcpc"] {
        let d = other.path().join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("game.dsk"), b"x").unwrap();
    }
    assert_eq!(detect(other.path()).len(), 1);
}

#[test]
fn computers_iii_folders_and_hosts() {
    // §6.1 and D23: MSX2 and Atari XE keep the parent's folder where the
    // device has only that one (Anbernic `MSX`/`A800`, Onion's `MSX`
    // package, NextUI's `MSX.pak`); their own folder elsewhere.
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    let target = |profile: &str, id: &str| {
        let c = system_folder(&builtin(profile), db.get(id).unwrap(), &db, &none);
        (c.folder, c.host, c.on_device)
    };
    // Only Anbernic stock lists its card's folders, so only it can say
    // the host folder is on the device.
    for (profile, id, folder, host, on_device) in [
        ("anbernic-stock", "msx2", "MSX", "msx", Some(true)),
        ("anbernic-stock", "atarixe", "A800", "a800", Some(true)),
        ("onion", "msx2", "MSX", "msx", None),
        ("garlicos", "msx2", "MSX", "msx", None),
        ("minui", "msx2", "MSX", "msx", None),
    ] {
        assert_eq!(
            target(profile, id),
            (folder.to_string(), Some(host.to_string()), on_device),
            "{profile} {id}"
        );
    }
    for (profile, id, folder) in [
        ("batocera", "atarixe", "xegs"),
        ("esde", "atarixe", "atarixe"),
        ("batocera", "plus4", "cplus4"),
        ("minui", "plus4", "PLUS4"),
        ("minui", "pet", "PET"),
        ("minui", "c128", "C128"),
        ("esde", "msx2", "msx2"),
    ] {
        let (f, host, _) = target(profile, id);
        assert_eq!((f.as_str(), host), (folder, None), "{profile} {id}");
    }
    // NextUI has no Atari 8-bit pak, and MSX turbo R never gets a host.
    for (profile, id) in [
        ("minui", "atarixe"),
        ("anbernic-stock", "msxturbor"),
        ("onion", "msxturbor"),
    ] {
        let (_, host, on_device) = target(profile, id);
        assert_eq!((host, on_device), (None, Some(false)), "{profile} {id}");
    }
    // `pet` and its first alias are scoped (D22).
    for name in ["pet", "PET"] {
        assert!(db.resolve_folder(name).is_none(), "{name}");
    }
    assert_eq!(
        db.resolve_folder_in(Some(&builtin("batocera")), "pet")
            .map(|s| s.id.as_str()),
        Some("pet")
    );
}

#[test]
fn port_folders_are_scoped_but_prboom_is_global() {
    // D22: `doom`, `quake`, `flashback`, `solarus` are everyday words a
    // pile folder may carry, so they resolve only under a profile;
    // `prboom` is distinctive and global.
    let db = SystemDb::builtin();
    for name in [
        "doom",
        "quake",
        "QUAKE",
        "flashback",
        "Solarus",
        "lutro",
        "mrboom",
        "xrick",
    ] {
        assert!(db.resolve_folder(name).is_none(), "{name}");
    }
    let id = |s: Option<&coverly_core::systems::System>| s.map(|s| s.id.clone());
    for (name, want) in [
        ("prboom", "doom"),
        ("PRBOOM", "doom"),
        ("tyrquake", "quake"),
        ("cavestory", "cavestory"),
        ("ecwolf", "wolf3d"),
        ("wolfenstein3d", "wolf3d"),
        ("reminiscence", "flashback"),
        ("DINOTHAWR", "dinothawr"),
        ("rickdangerous", "xrick"),
    ] {
        assert_eq!(id(db.resolve_folder(name)), Some(want.into()), "{name}");
    }
    let batocera = builtin("batocera");
    for (name, want) in [
        ("doom", "doom"),
        ("quake", "quake"),
        ("flashback", "flashback"),
        ("solarus", "solarus"),
        ("mrboom", "mrboom"),
        ("xrick", "xrick"),
    ] {
        assert_eq!(
            id(db.resolve_folder_in(Some(&batocera), name)),
            Some(want.into()),
            "{name}"
        );
    }
}

#[test]
fn gamecube_and_wii_folders_resolve() {
    // Systems batch 2 §6: aliases match case-insensitively, so the
    // upper-case first alias also covers `gamecube` and `wii`.
    let db = SystemDb::builtin();
    let id = |s: Option<&coverly_core::systems::System>| s.map(|s| s.id.clone());
    for (name, want) in [
        ("gamecube", "gamecube"),
        ("GAMECUBE", "gamecube"),
        ("gc", "gamecube"),
        ("ngc", "gamecube"),
        ("gcn", "gamecube"),
        ("wii", "wii"),
        ("WII", "wii"),
    ] {
        assert_eq!(id(db.resolve_folder(name)), Some(want.into()), "{name}");
    }
    assert_eq!(
        id(db.resolve_folder_in(Some(&builtin("esde")), "gc")),
        Some("gamecube".into())
    );
}

#[test]
fn nintendo_3ds_folders_resolve() {
    // Systems batch 2 §6: ES-DE `n3ds`, Batocera and muOS `3ds`; muOS's
    // friendly `nintendo3ds` is a global alias too.
    let db = SystemDb::builtin();
    let id = |s: Option<&coverly_core::systems::System>| s.map(|s| s.id.clone());
    for name in ["3ds", "3DS", "n3ds", "nintendo3ds"] {
        assert_eq!(id(db.resolve_folder(name)), Some("3ds".into()), "{name}");
    }
    assert_eq!(
        id(db.resolve_folder_in(Some(&builtin("esde")), "n3ds")),
        Some("3ds".into())
    );
}

#[test]
fn ps4_folder_suffix_and_dlc_folder_are_on_batocera_and_knulli_only() {
    // Systems batch 3 D16: Batocera lists a PS4 game folder only when it
    // ends in `.ps4` and reads DLC from `roms/ps4/DLC/<TITLE_ID>/`. ES-DE's
    // PS4 entries are `.ps4` serial files: no suffix, still `.ps3`.
    for p in builtin_profiles() {
        let batocera = ["batocera", "knulli"].contains(&p.id.as_str());
        assert_eq!(
            p.folder_game_suffix.get("ps4").map(String::as_str),
            batocera.then_some(".ps4"),
            "{}",
            p.id
        );
        let want =
            batocera.then(|| BTreeMap::from([("ps4".to_string(), "DLC/{title_id}".to_string())]));
        assert_eq!(p.dlc_folder, want.unwrap_or_default(), "{}", p.id);
    }
    let esde = builtin("esde");
    assert_eq!(
        esde.folder_game_suffix.get("ps3").map(String::as_str),
        Some(".ps3")
    );
}

#[test]
fn the_library_profile_keeps_every_system_in_its_own_anbernic_folder() {
    // Game folders spec D2, §6: `coverly-library` names folders like the
    // Anbernic card (`PS4`, `3DS`, `SFC`) without its device merges.
    use coverly_core::profiles::{DiscLayout, Media};
    let db = SystemDb::builtin();
    let none = BTreeMap::new();
    let lib = builtin("coverly-library");
    let anb = builtin("anbernic-stock");
    assert_eq!(lib.name, "Coverly");
    assert_eq!(lib.roms_root, "ROMS");
    assert!(lib.host_folders.is_empty(), "{:?}", lib.host_folders);
    assert!(lib.folders.is_empty() && lib.known_folders.is_empty());
    assert_eq!(
        lib.disc_layout,
        DiscLayout::GameFolder {
            m3u_for_multi: true
        }
    );
    assert!(lib.game_folders);
    assert_eq!(lib.art_dir_names, [".media"]);
    assert!(lib.mirror_subdirs);
    for (media, end) in [
        (Media::Cover, "/.media/{stem}.png"),
        (Media::Screenshot, "/.media/{stem}-screenshot.png"),
        (Media::Title, "/.media/{stem}-title.png"),
    ] {
        let t = &lib.slot(media).expect("slot").template;
        assert_eq!(t, &format!("{{system_dir}}/{{rel_dir}}{end}"));
    }
    for (id, folder) in [
        ("ps4", "PS4"),
        ("3ds", "3DS"),
        ("snes", "SFC"),
        ("gba", "GBA"),
    ] {
        let system = db.get(id).unwrap();
        let mine = system_folder(&lib, system, &db, &none);
        assert_eq!(mine.folder, folder, "{id}");
        assert_eq!((mine.host, mine.on_device), (None, None), "{id}");
        assert_eq!(
            system_folder(&anb, system, &db, &none).folder,
            folder,
            "{id}"
        );
    }
    // No device merges: SuperGrafx and the colour handhelds keep their own.
    for id in ["supergrafx", "ngpc", "wonderswancolor", "msx2"] {
        let c = system_folder(&lib, db.get(id).unwrap(), &db, &none);
        assert_eq!(c.host, None, "{id}");
        assert_eq!(
            db.resolve_folder_in(Some(&lib), &c.folder)
                .map(|s| s.id.as_str()),
            Some(id),
            "{id} {}",
            c.folder
        );
    }
}

#[test]
fn only_the_library_profile_has_game_folders_on() {
    for p in builtin_profiles() {
        assert_eq!(p.game_folders, p.id == "coverly-library", "{}", p.id);
    }
}

// --- Default emulators per system (mods spec D16, Q9) ---

#[test]
fn frontends_default_to_a_dedicated_emulator_per_modern_system() {
    use coverly_core::translate::EmulatorId as E;
    for id in ["esde", "batocera"] {
        let p = builtin(id);
        for (system, want) in [
            ("ps4", E::Shadps4),
            ("ps3", E::Rpcs3),
            ("3ds", E::Azahar),
            ("wiiu", E::Cemu),
            ("psvita", E::Vita3k),
            ("switch", E::Ryujinx),
            ("psx", E::DuckStation),
            ("ps2", E::Pcsx2),
            ("gamecube", E::Dolphin),
            ("wii", E::Dolphin),
            ("psp", E::Ppsspp),
            ("xbox360", E::Xenia),
            ("dreamcast", E::Flycast),
            ("snes", E::RetroArch),
            ("nes", E::RetroArch),
        ] {
            assert_eq!(p.emulators.get(system), Some(&want), "{id} {system}");
        }
        assert_eq!(p.emulators.get("ps5"), None, "{id}");
        for (system, e) in &p.emulators {
            assert!(e.systems().contains(&system.as_str()), "{id} {system} {e}");
        }
    }
}

#[test]
fn the_library_has_no_default_emulator_and_handhelds_run_retroarch_for_retro_systems() {
    use coverly_core::translate::{EmulatorId, MODERN_SYSTEMS};
    assert!(builtin("coverly-library").emulators.is_empty());
    for id in [
        "retroarch",
        "anbernic-stock",
        "garlicos",
        "onion",
        "muos",
        "minui",
    ] {
        let p = builtin(id);
        assert_eq!(
            p.emulators.get("snes"),
            Some(&EmulatorId::RetroArch),
            "{id}"
        );
        assert!(
            p.emulators.values().all(|e| *e == EmulatorId::RetroArch),
            "{id}"
        );
        for modern in MODERN_SYSTEMS {
            assert_eq!(p.emulators.get(*modern), None, "{id} {modern}");
        }
    }
}
