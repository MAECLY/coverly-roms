//! Planning a move between two locations (storage spec S9–S13): what goes
//! together, where it lands, and what is refused with its reason before
//! anything is written.

mod library_fx;
mod move_fx;

use std::path::{Path, PathBuf};

use coverly_core::library::moves::{MovePreview, MoveRefusal};
use coverly_core::library::snapshot::{self, ScannedRoot};
#[cfg(unix)]
use coverly_core::library::LibraryDbError;
use coverly_core::organize::{ItemKind, OnTaken, SourceFp, TransferMode};
use move_fx::{fx, tree};

fn refusals(p: &MovePreview) -> Vec<(String, MoveRefusal)> {
    p.refused
        .iter()
        .map(|r| (r.title.clone(), r.why.clone()))
        .collect()
}

#[test]
fn folder_game_is_one_item_with_everything_inside() {
    let mut f = fx(&["A", "B"]);
    for (rel, n) in [
        ("Switch/Aurora/Aurora.nsp", 100usize),
        ("Switch/Aurora/Updates/Aurora [v65536].nsp", 20),
        ("Switch/Aurora/Mods/m/x.bin", 5),
        ("Switch/Aurora/Saves/slot1", 3),
    ] {
        f.put("A", rel, &vec![1; n]);
    }
    f.rescan("A", 10);
    let game = f.game("A", "Switch/Aurora/Aurora.nsp");
    let p = f.plan(&[&game], "B").unwrap();
    assert_eq!(refusals(&p), []);
    assert_eq!(p.legs.len(), 1);
    let leg = &p.legs[0];
    assert_eq!((&leg.from, &leg.to), (&f.id("A"), &f.id("B")));
    assert_eq!(leg.plan.mode, TransferMode::Move);
    assert_eq!(leg.plan.on_taken, OnTaken::Refuse);
    assert_eq!(leg.plan.source_root, f.root("A"));
    assert_eq!(leg.plan.target_root, f.root("B"));
    assert_eq!(leg.plan.items.len(), 1);
    let item = &leg.plan.items[0];
    assert_eq!(item.kind, ItemKind::Folder);
    assert_eq!(item.sources, [PathBuf::from("Switch/Aurora")]);
    assert_eq!(item.target.as_deref(), Some(Path::new("Switch/Aurora")));
    assert_eq!(item.size, 128, "the saves inside go too");
    let unit = &leg.games[0];
    assert_eq!(unit.game_id, game);
    assert_eq!(unit.from_rel, "Switch/Aurora/Aurora.nsp");
    assert_eq!(unit.to_rel, "Switch/Aurora/Aurora.nsp");
    assert_eq!(
        (unit.unit_from.as_str(), unit.unit_to.as_str(), unit.size),
        ("Switch/Aurora", "Switch/Aurora", 128)
    );
    assert_eq!(p.bytes, 128);
}

/// A game alone in the folder named after it takes the folder, whatever
/// else is in it; one in a folder of many, or of another name, does not.
#[test]
fn a_game_alone_in_its_own_folder_takes_the_folder() {
    let mut f = fx(&["A", "B"]);
    for rel in [
        "GBA/Advance Wars/Advance Wars (USA).gba",
        "GBA/Advance Wars/manual.pdf",
        "GBA/Hacks/Metroid.gba",
        "GBA/Hacks/readme.pdf",
        "GBA/Mario/Mario.gba",
        "GBA/Mario/Mario Two.gba",
    ] {
        f.put("A", rel, rel.as_bytes());
    }
    f.rescan("A", 10);
    let sources = |rel: &str| {
        let p = f.plan(&[&f.game("A", rel)], "B").unwrap();
        assert_eq!(refusals(&p), []);
        assert!(p.along.is_empty(), "{:?}", p.along);
        p.legs[0].plan.items[0].sources.clone()
    };
    assert_eq!(
        sources("GBA/Advance Wars/Advance Wars (USA).gba"),
        [PathBuf::from("GBA/Advance Wars")]
    );
    for loose in ["GBA/Hacks/Metroid.gba", "GBA/Mario/Mario.gba"] {
        assert_eq!(sources(loose), [PathBuf::from(loose)]);
    }
}

#[test]
fn loose_game_takes_discs_save_and_art() {
    let mut f = fx(&["A", "B"]);
    f.put(
        "A",
        "PS/Night.cue",
        b"FILE \"Night.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
    );
    f.put("A", "PS/Night.bin", &[2; 2352]);
    f.put("A", "PS/Night.srm", b"save");
    f.put("A", "PS/.media/Night.png", b"png");
    f.rescan("A", 10);
    let game = f.game("A", "PS/Night.cue");
    let p = f.plan(&[&game], "B").unwrap();
    assert_eq!(refusals(&p), []);
    let item = &p.legs[0].plan.items[0];
    assert_eq!(item.kind, ItemKind::Set);
    assert_eq!(
        item.sources,
        [PathBuf::from("PS/Night.cue"), PathBuf::from("PS/Night.bin")]
    );
    assert_eq!(item.set_targets, [PathBuf::from("PS/Night.bin")]);
    let companions: Vec<_> = item
        .companions
        .iter()
        .map(|c| (c.source.clone(), c.target.clone()))
        .collect();
    let same = |p: &str| (PathBuf::from(p), PathBuf::from(p));
    assert_eq!(
        companions,
        [same("PS/.media/Night.png"), same("PS/Night.srm")]
    );
    assert_eq!(p.bytes, p.legs[0].games[0].size + 7);
}

#[test]
fn another_game_in_the_folder_goes_along() {
    let mut f = fx(&["A", "B"]);
    coverly_core::consoles::testing::ps3_jb(&f.root("A").join("PS3/Three"), "BLUS30443", "DG");
    f.rescan("A", 10);
    // A second row inside the same folder, as an older scan left it.
    let a = f.id("A");
    f.db.conn_mut()
        .execute(
            "INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at)
             VALUES ('inner', ?1, 'ps3', 'Inner', 'PS3/Three/PS3_GAME/Inner.iso', 'base', 1, 1)",
            [a],
        )
        .unwrap();
    let three = f.game("A", "PS3/Three");
    let p = f.plan(&[&three, "inner"], "B").unwrap();
    assert_eq!(p.legs[0].plan.items.len(), 1);
    assert_eq!(p.legs[0].games.len(), 2);
    assert!(p.along.is_empty(), "both were asked for");
    let p = f.plan(&[&three], "B").unwrap();
    assert_eq!(p.along, ["Inner"]);
}

#[test]
fn system_folder_alias_at_destination_is_used() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SFC/Aurora.sfc", b"rom");
    f.rescan("A", 10);
    std::fs::create_dir_all(f.root("B").join("snes")).unwrap();
    let game = f.game("A", "SFC/Aurora.sfc");
    let p = f.plan(&[&game], "B").unwrap();
    let item = &p.legs[0].plan.items[0];
    assert_eq!(item.target.as_deref(), Some(Path::new("snes/Aurora.sfc")));
    assert_eq!(p.legs[0].games[0].to_rel, "snes/Aurora.sfc");
}

/// A layout whose ROMs folder a card has and a computer folder has not.
#[test]
fn roms_folder_differs_between_locations() {
    let mut f = fx(&["A", "B"]);
    f.layout.roms_root = "Roms".into();
    f.put("A", "Roms/GBA/Aurora.gba", b"rom");
    f.put("B", "GBA/Other.gba", b"x");
    for (disk, rel) in [("A", "Roms/GBA/Aurora.gba"), ("B", "GBA/Other.gba")] {
        let fp = SourceFp::of(&f.root(disk).join(rel)).unwrap();
        let scanned = ScannedRoot {
            games: vec![library_fx::game("gba", rel, fp.size, fp.mtime_ns)],
            readable: true,
            ..ScannedRoot::default()
        };
        let id = f.id(disk);
        snapshot::sync(&mut f.db, &id, &scanned, 10).unwrap();
    }
    let game = f.game("A", "Roms/GBA/Aurora.gba");
    let p = f.plan(&[&game], "B").unwrap();
    assert_eq!(p.legs[0].games[0].to_rel, "GBA/Aurora.gba");
    let other = f.game("B", "GBA/Other.gba");
    let p = f.plan(&[&other], "A").unwrap();
    assert_eq!(p.legs[0].games[0].to_rel, "Roms/GBA/Other.gba");
}

#[test]
fn two_sources_make_two_legs() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "GBA/One.gba", b"1");
    f.put("B", "GBA/Two.gba", b"22");
    f.put("B", "GBA/ONE.gba", b"333");
    f.rescan("A", 10);
    f.rescan("B", 10);
    let (one, two, same) = (
        f.game("A", "GBA/One.gba"),
        f.game("B", "GBA/Two.gba"),
        f.game("B", "GBA/ONE.gba"),
    );
    let p = f.plan(&[&two, &one, &same], "C").unwrap();
    let legs: Vec<_> = p
        .legs
        .iter()
        .map(|l| (l.from.clone(), l.games.len()))
        .collect();
    assert_eq!(legs, [(f.id("A"), 1), (f.id("B"), 1)]);
    assert_eq!(
        refusals(&p),
        [(
            "ONE".to_string(),
            MoveRefusal::Taken {
                path: "GBA/ONE.gba".into()
            }
        )],
        "another game of the batch lands there"
    );
}

#[test]
fn taken_place_is_refused_any_case() {
    let mut f = fx(&["A", "B"]);
    coverly_core::consoles::testing::ps3_jb(&f.root("A").join("PS3/Aurora"), "BLUS30443", "DG");
    f.put("A", "GBA/Caf\u{e9}.gba", b"rom");
    f.put("A", "GBA/Saved.gba", b"rom");
    f.put("A", "GBA/Saved.sav", b"mine");
    f.rescan("A", 10);
    f.put("B", "PS3/aurora/x", b"x");
    f.put("B", "GBA/Cafe\u{301}.gba", b"other");
    f.put("B", "GBA/Saved.sav", b"theirs");
    let map = f.db.game_ids_by_path(&f.id("A")).unwrap();
    let ids: Vec<&str> = map.values().map(|v| v.0.as_str()).collect();
    let p = f.plan(&ids, "B").unwrap();
    assert!(p.legs.is_empty());
    let mut paths: Vec<String> = p
        .refused
        .iter()
        .map(|r| match &r.why {
            MoveRefusal::Taken { path } => path.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 3);
    assert!(paths[1].ends_with("Saved.sav"), "never away from its save");
    assert_eq!(paths[2], "PS3/aurora");
}

#[test]
fn licence_inside_is_refused_across_volumes_only() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "Switch/Aurora/Aurora.nsp", b"rom");
    f.put("A", "Switch/Aurora/Updates/u [v65536].nsp", b"u");
    f.put("A", "Switch/Aurora/title.tik", b"never read");
    f.put("A", "GBA/Loose.gba", b"rom");
    f.put("A", "GBA/Loose.rap", b"never read");
    f.rescan("A", 10);
    let aurora = f.game("A", "Switch/Aurora/Aurora.nsp");
    let loose = f.game("A", "GBA/Loose.gba");
    let p = f.plan(&[&aurora, &loose], "B").unwrap();
    assert!(p.legs.is_empty());
    let mut files: Vec<Vec<String>> = p
        .refused
        .iter()
        .map(|r| match &r.why {
            MoveRefusal::Licence { files } => files.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            vec!["GBA/Loose.rap".to_string()],
            vec!["Switch/Aurora/title.tik".to_string()]
        ]
    );
    // Two locations of one disk: a rename, nothing is read.
    f.fake.mount(&f.base.join("B"), "uuid:A");
    let p = f.plan(&[&aurora, &loose], "B").unwrap();
    assert_eq!(refusals(&p), []);
    let items = &p.legs[0].plan.items;
    let loose = items.iter().find(|i| i.kind == ItemKind::File).unwrap();
    assert_eq!(loose.companions.len(), 1);
    assert!(loose.companions[0].licence);
}

#[cfg(unix)]
#[test]
fn file_over_4_gib_to_fat32_is_refused() {
    let mut f = fx(&["A", "B"]);
    let big = f.put("A", "Wii/Big.iso", b"");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&big)
        .unwrap()
        .set_len(4 << 30)
        .unwrap();
    f.rescan("A", 10);
    let game = f.game("A", "Wii/Big.iso");
    coverly_core::organize::target::set_fat32_override(Some(true));
    let p = f.plan(&[&game], "B").unwrap();
    coverly_core::organize::target::set_fat32_override(None);
    assert_eq!(
        refusals(&p),
        [(
            "Big".to_string(),
            MoveRefusal::TooBigFat32 {
                file: "Wii/Big.iso".into()
            }
        )]
    );
}

#[cfg(unix)]
#[test]
fn symlink_changed_and_missing_are_refused() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "GBA/Link.gba", b"rom");
    f.put("A", "GBA/Changed.gba", b"rom");
    f.put("A", "GBA/Gone.gba", b"rom");
    coverly_core::consoles::testing::ps3_jb(&f.root("A").join("PS3/Three"), "BLUS30443", "DG");
    f.rescan("A", 10);
    let gba = f.root("A").join("GBA");
    std::fs::rename(gba.join("Link.gba"), f.base.join("real.gba")).unwrap();
    std::os::unix::fs::symlink(f.base.join("real.gba"), gba.join("Link.gba")).unwrap();
    std::fs::write(gba.join("Changed.gba"), b"longer").unwrap();
    std::fs::remove_file(gba.join("Gone.gba")).unwrap();
    std::os::unix::fs::symlink(&f.base, f.root("A").join("PS3/Three/loop")).unwrap();
    let ids: Vec<String> = [
        "GBA/Link.gba",
        "GBA/Changed.gba",
        "GBA/Gone.gba",
        "PS3/Three",
    ]
    .iter()
    .map(|g| f.game("A", g))
    .collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let p = f.plan(&ids, "B").unwrap();
    let why: Vec<MoveRefusal> = p.refused.iter().map(|r| r.why.clone()).collect();
    assert_eq!(
        why,
        [
            MoveRefusal::Symlink,
            MoveRefusal::Changed,
            MoveRefusal::Missing,
            MoveRefusal::Symlink
        ]
    );
}

#[test]
fn games_already_there_or_on_a_disk_that_is_away_say_so() {
    let mut f = fx(&["A", "B", "C"]);
    f.put("A", "GBA/One.gba", b"1");
    f.put("B", "GBA/Two.gba", b"2");
    f.rescan("A", 10);
    f.rescan("B", 10);
    let (one, two) = (f.game("A", "GBA/One.gba"), f.game("B", "GBA/Two.gba"));
    f.unplug("A");
    let p = f.plan(&[&one, &two], "B").unwrap();
    let why: Vec<MoveRefusal> = p.refused.iter().map(|r| r.why.clone()).collect();
    assert_eq!(
        why,
        [
            MoveRefusal::Offline { label: "A".into() },
            MoveRefusal::SameLocation
        ]
    );
}

#[test]
fn space_is_counted_once_per_batch() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "GBA/One.gba", &[1; 1000]);
    f.put("A", "GBA/Two.gba", &[2; 3000]);
    f.rescan("A", 10);
    let (one, two) = (f.game("A", "GBA/One.gba"), f.game("A", "GBA/Two.gba"));
    f.fake.set_space("uuid:B", 10_000, 4_040);
    let p = f.plan(&[&one, &two], "B").unwrap();
    assert_eq!((p.bytes, p.needed, p.free), (4000, 4040, Some(4040)));
    assert!(p.enough);
    f.fake.set_space("uuid:B", 10_000, 4_039);
    assert!(!f.plan(&[&one, &two], "B").unwrap().enough);
    // On one disk nothing is written.
    f.fake.mount(&f.base.join("B"), "uuid:A");
    f.fake.set_space("uuid:A", 10_000, 0);
    let p = f.plan(&[&one, &two], "B").unwrap();
    assert_eq!((p.bytes, p.needed), (4000, 0));
    assert!(p.enough);
}

#[cfg(unix)]
#[test]
fn offline_or_read_only_destination_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = fx(&["A", "B"]);
    f.put("A", "GBA/One.gba", b"1");
    f.rescan("A", 10);
    let one = f.game("A", "GBA/One.gba");
    let b = f.root("B");
    std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o555)).unwrap();
    let read_only = f.plan(&[&one], "B");
    std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        matches!(read_only, Err(LibraryDbError::LocationReadOnly { .. })),
        "{read_only:?}"
    );
    f.unplug("B");
    assert!(matches!(
        f.plan(&[&one], "B"),
        Err(LibraryDbError::LocationOffline { .. })
    ));
}

#[test]
fn planning_writes_nothing() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "GBA/One.gba", b"1");
    f.put("A", "GBA/gamelist.xml", b"<gameList/>");
    f.rescan("A", 10);
    let one = f.game("A", "GBA/One.gba");
    let before = tree(&f.base.join("A"));
    let p = f.plan(&[&one], "B").unwrap();
    assert_eq!(p.gamelist_systems, ["gba"]);
    assert_eq!(tree(&f.base.join("A")), before);
    assert_eq!(tree(&f.base.join("B")), []);
    assert_eq!(std::fs::read_dir(f.base.join("data")).unwrap().count(), 0);
}

/// A letter folder with one game left in it is not that game's folder.
#[test]
fn a_letter_folder_is_not_the_games_own() {
    let mut f = fx(&["A", "B"]);
    f.put("A", "SNES/A/Aurora.sfc", b"aurora");
    f.put("B", "SNES/A/Apple.sfc", b"apple");
    // Its own folder, with and without the tags of the name.
    f.put("A", "SNES/Night/Night (USA) (Rev 1).sfc", b"night");
    f.rescan("A", 1);
    f.rescan("B", 2);
    let (aurora, night) = (
        f.game("A", "SNES/A/Aurora.sfc"),
        f.game("A", "SNES/Night/Night (USA) (Rev 1).sfc"),
    );
    let p = f.plan(&[&aurora, &night], "B").unwrap();
    assert_eq!(p.refused, []);
    let units: Vec<&str> = p.legs[0].games.iter().map(|g| g.unit_to.as_str()).collect();
    assert_eq!(units, ["SNES/A/Aurora.sfc", "SNES/Night"]);
}
