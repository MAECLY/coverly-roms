//! What Organizar does with formats the frontend does not list (devices
//! spec V20): a note, an archive extracted when that helps, and nothing
//! where the formats are not known. Files are invented.

mod common;

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use common::roms::zip_file;
use coverly_core::archive::testing::{zip_crafted, ZipMethod, ZipSpec};
use coverly_core::cache::Cache;
use coverly_core::consoles::testing as consoles;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::disc::testing as discs;
use coverly_core::organize::{
    apply_organize, plan_from_survey, survey, ApplyEnv, Choice, Decision, ItemNote, ItemStatus,
    MetaProbe, OrganizeEnv, OrganizeItem, OrganizeOptions, OrganizePlan, Transfer, TransferMode,
};
use coverly_core::profiles::custom::ProfileFile;
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::systems::SystemDb;
use coverly_core::write::trash::FakeTrash;
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

/// A pile, an empty card and the profiles.
struct World {
    db: SystemDb,
    profiles: Vec<Profile>,
    cache: Cache,
    src: TempDir,
    card: TempDir,
    mode: TransferMode,
}

impl World {
    fn new() -> World {
        World {
            db: SystemDb::builtin(),
            profiles: builtin_profiles(),
            cache: Cache::in_memory().unwrap(),
            src: TempDir::new().unwrap(),
            card: TempDir::new().unwrap(),
            mode: TransferMode::Copy,
        }
    }

    fn put(&self, rel: &str, bytes: &[u8]) {
        let path = self.src.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        pin_mtime(&path, 1);
    }

    fn put_zip(&self, rel: &str, entries: &[(&str, &[u8])]) {
        let path = self.src.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let entries: Vec<_> = entries.iter().map(|(n, b)| (*n, *b, true)).collect();
        zip_file(&path, &entries);
        pin_mtime(&path, 1);
    }

    fn plan(&self, layout: &str) -> OrganizePlan {
        self.plan_as(layout, None)
    }

    /// `system`: what the user says every item is.
    fn plan_as(&self, layout: &str, system: Option<&str>) -> OrganizePlan {
        let env = OrganizeEnv {
            db: &self.db,
            profiles: &self.profiles,
            cache: &self.cache,
            dats: None,
            probe: &NoCloud,
            online: None,
            titles: None,
            now: SystemTime::now(),
        };
        let opts = OrganizeOptions {
            layout: layout.into(),
            target: Some(self.card.path().to_path_buf()),
            offline: true,
            mode: Some(self.mode),
            ..OrganizeOptions::default()
        };
        let cancel = AtomicBool::new(false);
        let survey = survey(self.src.path(), &opts, &env, &|_| {}, &cancel).unwrap();
        let plan = |d: &[Decision]| plan_from_survey(&survey, &opts, d, &env).unwrap();
        let first = plan(&[]);
        let Some(system) = system else {
            return first;
        };
        let assign: Vec<Decision> = (first.items.iter())
            .map(|i| Decision {
                item: i.id,
                choice: Choice::Assign {
                    system: system.into(),
                },
            })
            .collect();
        plan(&assign)
    }
}

fn only(p: &OrganizePlan) -> &OrganizeItem {
    assert_eq!(p.items.len(), 1, "{:#?}", p.items);
    &p.items[0]
}

/// The format the note names.
fn noted(item: &OrganizeItem) -> Option<&str> {
    item.notes.iter().find_map(|n| match n {
        ItemNote::FormatNotShown { ext, .. } => Some(ext.as_str()),
        _ => None,
    })
}

fn target(item: &OrganizeItem) -> String {
    (item.target.as_ref().expect("a target").components())
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

const DISK: &[u8] = &[0x5A; 4096];

#[test]
fn a_cia_for_esde_is_noted_and_still_goes() {
    let w = World::new();
    let cia = consoles::cia(0x0004_0000_0005_5D00, false, true);
    w.put("Game (Europe).cia", &cia.bytes());
    let p = w.plan("esde");
    let item = only(&p);
    assert!(item.moves_in());
    assert!(target(item).starts_with("ROMs/n3ds/"));
    assert!(item.notes.contains(&ItemNote::FormatNotShown {
        ext: "cia".into(),
        layout: "ES-DE".into()
    }));
    // Batocera lists it.
    assert_eq!(noted(only(&w.plan("batocera"))), None);
}

#[test]
fn a_profile_without_a_list_says_nothing() {
    let w = World::new();
    let cia = consoles::cia(0x0004_0000_0005_5D00, false, true);
    w.put("Game (Europe).cia", &cia.bytes());
    for layout in ["muos", "anbernic-stock", "retroarch", "coverly-library"] {
        assert_eq!(noted(only(&w.plan(layout))), None, "{layout}");
    }
}

#[test]
fn one_listed_file_is_enough() {
    let w = World::new();
    w.put(
        "Game (USA).bin",
        &discs::ps2_iso_booting("cdrom0:\\SLUS_216.20;1"),
    );
    w.put(
        "Game (USA).cue",
        b"FILE \"Game (USA).bin\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n",
    );
    for layout in ["esde", "knulli"] {
        let p = w.plan_as(layout, Some("ps2"));
        let item = only(&p);
        assert_eq!(item.sources.len(), 2, "one set");
        assert!(item.moves_in());
        assert_eq!(noted(item), None, "{layout}");
    }
}

#[test]
fn a_package_has_one_explanation() {
    let w = World::new();
    let pkg = consoles::pkg(1, "EP0001-NPEB00001_00-GAME000000000001");
    w.put("Game.pkg", &pkg.bytes());
    let p = w.plan("esde");
    let item = only(&p);
    assert!(item.moves_in());
    assert!((item.notes.iter()).any(|n| matches!(n, ItemNote::InstallFirst { .. })));
    assert_eq!(noted(item), None);
}

#[test]
fn an_update_is_not_a_game_to_show() {
    let w = World::new();
    let game = consoles::cia(0x0004_0000_0005_5D00, false, true);
    w.put("Game (Europe).cia", &game.bytes());
    let update = consoles::cia(0x0004_000E_0005_5D00, false, true);
    w.put("Game (Europe) (Update).cia", &update.bytes());
    let p = w.plan("esde");
    let notes: Vec<_> = (p.items.iter())
        .map(|i| (i.sources[0].to_str().unwrap(), noted(i)))
        .collect();
    assert_eq!(notes.len(), 2);
    assert!(notes.contains(&("Game (Europe).cia", Some("cia"))));
    assert!(notes.contains(&("Game (Europe) (Update).cia", None)));
}

#[test]
fn an_arcade_set_is_never_extracted_for_its_format() {
    let w = World::new();
    w.put_zip("vf2.zip", &[("epr-17574.30", DISK)]);
    let p = w.plan_as("knulli", Some("model2"));
    assert_eq!(only(&p).transfer, Transfer::AsIs);
    // Not even if its format were one the frontend does not list.
    let mut profile = w
        .profiles
        .iter()
        .find(|p| p.id == "knulli")
        .unwrap()
        .clone();
    (profile.unlisted.get_mut("model2").unwrap()).push("zip".into());
    let w = World {
        profiles: vec![profile],
        ..w
    };
    assert_eq!(
        only(&w.plan_as("knulli", Some("model2"))).transfer,
        Transfer::AsIs
    );
}

#[test]
fn a_hidden_archive_is_extracted() {
    let w = World::new();
    w.put_zip("Game (Japan).zip", &[("Game (Japan).d88", DISK)]);
    let p = w.plan_as("esde", Some("pc88"));
    let item = only(&p);
    assert!(matches!(item.transfer, Transfer::Extract { .. }));
    assert_eq!(target(item), "ROMs/pc88/Game (Japan).d88");
    assert_eq!(noted(item), None);
    // muOS says nothing of its formats: as before.
    assert_eq!(
        only(&w.plan_as("muos", Some("pc88"))).transfer,
        Transfer::AsIs
    );
}

#[test]
fn an_archive_with_nothing_listed_inside_goes_as_it_is() {
    let w = World::new();
    // Knulli lists neither `.zip` nor `.t88` for PC-88.
    w.put_zip("Tape (Japan).zip", &[("Tape (Japan).t88", DISK)]);
    let p = w.plan_as("knulli", Some("pc88"));
    let item = only(&p);
    assert_eq!(item.transfer, Transfer::AsIs);
    assert_eq!(target(item), "roms/pc88/Tape (Japan).zip");
    assert_eq!(noted(item), Some("zip"));
}

#[test]
fn an_archive_that_cannot_be_extracted_goes_as_it_is() {
    for spoilt in [
        // A password on the game, and a readme without one.
        ZipSpec::new("Game (Japan).d88", DISK, ZipMethod::Stored).aes(0),
        // A name that leaves the folder.
        ZipSpec::new("../Other (Japan).d88", DISK, ZipMethod::Stored),
    ] {
        let w = World::new();
        let zip = zip_crafted(&[spoilt, ZipSpec::new("readme.txt", b"hi", ZipMethod::Stored)]);
        w.put("Game (Japan).zip", &zip);
        let before = only(&w.plan_as("muos", Some("pc88"))).clone();
        let p = w.plan_as("esde", Some("pc88"));
        let item = only(&p);
        assert_eq!(item.action, before.action, "as where nothing is known");
        assert_eq!(item.transfer, Transfer::AsIs);
        assert!(item.moves_in(), "{:?}", item.action);
        assert_eq!(noted(item), Some("zip"));
    }
}

#[test]
fn a_hidden_format_inside_an_archive_is_noted() {
    let mut w = World::new();
    w.put_zip("Game.zip", &[("Game.2mg", DISK)]);
    // A layout that takes no archives extracts it anyway.
    let esde = w.profiles.iter_mut().find(|p| p.id == "esde").unwrap();
    esde.accepts_containers.clear();
    let p = w.plan_as("esde", Some("apple2"));
    let item = only(&p);
    assert!(matches!(item.transfer, Transfer::Extract { .. }));
    assert_eq!(noted(item), Some("2mg"));
}

#[test]
fn a_custom_profile_plans_as_before() {
    let mut w = World::new();
    w.put_zip("Game (Japan).zip", &[("Game (Japan).d88", DISK)]);
    let esde = w.profiles.iter().find(|p| p.id == "esde").unwrap();
    let mut copy = ProfileFile::from_profile(esde);
    copy.id = "my-esde".into();
    w.profiles.push(copy.to_profile());
    let p = w.plan_as("my-esde", Some("pc88"));
    let item = only(&p);
    assert_eq!(item.transfer, Transfer::AsIs);
    assert_eq!(noted(item), None);
}

/// Applies the plan: what became of its only item.
fn apply(plan: &OrganizePlan) -> ItemStatus {
    let data = TempDir::new().unwrap();
    let env = ApplyEnv {
        volume_lost: None,
        tag: Default::default(),
        overrides_dir: None,
        data_dir: data.path(),
        progress: &|_| {},
        cancel: &AtomicBool::new(false),
        trash: &FakeTrash::new(data.path().join("trash")),
        tools: Some(&[]),
    };
    let mut report = apply_organize(plan, &env).unwrap();
    assert_eq!(report.items.len(), 1);
    report.items.remove(0).status
}

/// The files below `dir`, by name.
fn files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = (fs::read_dir(dir).unwrap())
        .flat_map(|e| {
            let path = e.unwrap().path();
            match path.is_dir() {
                true => files(&path),
                false => vec![path.file_name().unwrap().to_string_lossy().into_owned()],
            }
        })
        .collect();
    out.sort();
    out
}

#[test]
fn the_original_archive_is_untouched_when_copying() {
    let w = World::new();
    w.put_zip("Game (Japan).zip", &[("Game (Japan).d88", DISK)]);
    let zip = w.src.path().join("Game (Japan).zip");
    let before = fs::read(&zip).unwrap();
    assert_eq!(
        apply(&w.plan_as("esde", Some("pc88"))),
        ItemStatus::Extracted,
    );
    assert_eq!(files(w.card.path()), ["Game (Japan).d88"]);
    assert_eq!(fs::read(&zip).unwrap(), before);
}

#[test]
fn a_save_beside_a_hidden_archive_goes_with_the_game() {
    for mode in [TransferMode::Copy, TransferMode::Move] {
        let mut w = World::new();
        w.mode = mode;
        w.put_zip("Game (Japan).zip", &[("DISK.d88", DISK)]);
        w.put("Game (Japan).srm", b"save");
        let p = w.plan_as("esde", Some("pc88"));
        assert_eq!(noted(only(&p)), None);
        assert_eq!(apply(&p), ItemStatus::Extracted);
        assert_eq!(
            files(w.card.path()),
            ["Game (Japan).d88", "Game (Japan).srm"]
        );
        let left = files(w.src.path()).len();
        assert_eq!(left, if mode == TransferMode::Copy { 2 } else { 0 });
    }
}

/// The archive goes as it is, named as it was, with the note.
fn assert_whole(item: &OrganizeItem, at: &str) {
    assert!(item.moves_in(), "{:?}", item.action);
    assert_eq!(item.transfer, Transfer::AsIs);
    assert_eq!(target(item), at);
    assert_eq!(noted(item), Some("zip"));
}

#[test]
fn the_game_takes_the_name_of_its_archive() {
    let w = World::new();
    w.put_zip("Ys (Japan).zip", &[("DISK.d88", DISK)]);
    w.put_zip("Sorcerian (Japan).zip", &[("DISK.d88", &[7; 5000])]);
    let p = w.plan_as("esde", Some("pc88"));
    let mut at: Vec<_> = p.items.iter().map(target).collect();
    at.sort();
    assert_eq!(
        at,
        [
            "ROMs/pc88/Sorcerian (Japan).d88",
            "ROMs/pc88/Ys (Japan).d88"
        ]
    );
    assert!(p.items.iter().all(|i| noted(i).is_none()));
}

#[test]
fn archives_of_several_disks_go_whole() {
    let w = World::new();
    w.put_zip(
        "Ys (Japan).zip",
        &[("Disk 1.d88", DISK), ("Disk 2.d88", &[8; 5000])],
    );
    w.put_zip(
        "Sorcerian (Japan).zip",
        &[("Disk 1.d88", &[7; 5000]), ("Disk 2.d88", &[9; 5000])],
    );
    w.put_zip(
        "Xanadu (Japan).zip",
        &[
            ("Disk A/game.d88", &[1; 5000]),
            ("Disk B/game.d88", &[2; 5000]),
        ],
    );
    let p = w.plan_as("esde", Some("pc88"));
    assert_eq!(p.items.len(), 3);
    for item in &p.items {
        let name = item.sources[0].to_str().unwrap();
        assert_whole(item, &format!("ROMs/pc88/{name}"));
    }
}

#[test]
fn an_archive_with_anything_else_inside_goes_whole() {
    for (what, other) in [
        ("a save", "Game (Japan).srm"),
        ("a disk that is not one of ours", "Game (Japan) B.d77"),
        ("a readme", "readme.txt"),
    ] {
        let w = World::new();
        w.put_zip(
            "Game (Japan).zip",
            &[("Game (Japan).d88", DISK), (other, b"something")],
        );
        let p = w.plan_as("esde", Some("pc88"));
        println!("{what}");
        assert_whole(only(&p), "ROMs/pc88/Game (Japan).zip");
    }
    // What a Mac leaves does not count.
    let w = World::new();
    w.put_zip(
        "Game (Japan).zip",
        &[
            ("Game (Japan).d88", DISK),
            ("__MACOSX/._Game (Japan).d88", b"x"),
        ],
    );
    let p = w.plan_as("esde", Some("pc88"));
    assert_eq!(target(only(&p)), "ROMs/pc88/Game (Japan).d88");
}

#[test]
fn an_extension_of_another_system_is_not_a_listed_one() {
    let w = World::new();
    w.put_zip("Game.zip", &[("Game.bin", DISK)]);
    assert_whole(only(&w.plan_as("esde", Some("pc88"))), "ROMs/pc88/Game.zip");
    let w = World::new();
    w.put_zip("Game.zip", &[("GAME.BAS", b"10 PRINT"), ("GAME.BIN", DISK)]);
    for system in ["pc88", "coco"] {
        let p = w.plan_as("esde", Some(system));
        assert_whole(only(&p), &format!("ROMs/{system}/Game.zip"));
    }
}

#[test]
fn a_name_already_taken_leaves_the_archive_whole() {
    let w = World::new();
    w.put_zip("Game (Japan).zip", &[("DISK.d88", DISK)]);
    let dir = w.card.path().join("ROMs/pc88");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Game (Japan).d88"), [1u8; 4096]).unwrap();
    let p = w.plan_as("esde", Some("pc88"));
    assert_whole(only(&p), "ROMs/pc88/Game (Japan).zip");
}

#[test]
fn a_second_run_copies_nothing() {
    for disks in [&["DISK.d88"][..], &["Disk 1.d88", "Disk 2.d88"]] {
        let w = World::new();
        let bytes = [DISK.to_vec(), vec![9; 5000]];
        let entries: Vec<_> = disks
            .iter()
            .zip(&bytes)
            .map(|(n, b)| (*n, &b[..]))
            .collect();
        w.put_zip("Game.zip", &entries);
        apply(&w.plan_as("esde", Some("pc88")));
        let before = files(w.card.path());
        assert_eq!(before.len(), 1);
        let again = w.plan_as("esde", Some("pc88"));
        assert!(!only(&again).moves_in(), "{:#?}", only(&again));
    }
}

#[test]
fn a_damaged_archive_leaves_nothing_behind() {
    let w = World::new();
    // Damage past what planning reads: only unpacking finds it.
    let disk = vec![0x5A; 24 << 20];
    let mut zip = zip_crafted(&[ZipSpec::new("Game (Japan).d88", &disk, ZipMethod::Stored)]);
    zip[20 << 20] ^= 0xFF;
    w.put("Game (Japan).zip", &zip);
    let p = w.plan_as("esde", Some("pc88"));
    assert!(matches!(only(&p).transfer, Transfer::Extract { .. }));
    let status = apply(&p);
    assert!(matches!(status, ItemStatus::Failed { .. }), "{status:?}");
    assert_eq!(files(w.card.path()), Vec::<String>::new());
    let kept = fs::read(w.src.path().join("Game (Japan).zip")).unwrap();
    assert!(kept == zip, "the source changed");
}

/// The two discs of a game: a sheet and a track of each.
fn two_discs(track: &dyn Fn(u8) -> Vec<u8>) -> Vec<(String, Vec<u8>)> {
    (1..=2u8)
        .flat_map(|n| {
            let stem = format!("Final Game (USA) (Disc {n})");
            let cue = format!(
                "FILE \"{stem}.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
            );
            [
                (format!("{stem}.cue"), cue.into_bytes()),
                (format!("{stem}.bin"), track(n)),
            ]
        })
        .collect()
}

fn psx_disc(n: u8) -> Vec<u8> {
    discs::psx_track(true, &format!("cdrom:\\SLUS_008.6{n};1"))
}

/// The playlist of the game, loose or in an archive.
fn playlist(item: &OrganizeItem) -> bool {
    match &item.transfer {
        Transfer::Extract { m3u, .. } => m3u.is_some(),
        Transfer::AsIs => item.playlist.is_some(),
    }
}

/// Whether `system` gets a playlist on `layout`: loose, and in an archive.
fn playlists(layout: &str, system: &str) -> (bool, bool) {
    let files = two_discs(&psx_disc);
    let loose = World::new();
    for (name, bytes) in &files {
        loose.put(name, bytes);
    }
    let packed = World::new();
    let entries: Vec<_> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
    packed.put_zip("Final Game (USA).zip", &entries);
    let of = |w: &World| {
        let p = w.plan_as(layout, Some(system));
        let item = only(&p);
        assert!(item.moves_in(), "{:?}", item.action);
        playlist(item)
    };
    (of(&loose), of(&packed))
}

#[test]
fn neo_geo_cd_gets_no_playlist_where_it_is_not_listed() {
    for layout in ["esde", "batocera", "knulli"] {
        assert_eq!(playlists(layout, "neocd"), (false, false), "{layout}");
    }
    // Not known: as before.
    assert_eq!(playlists("retroarch", "neocd"), (true, true));
}

#[test]
fn pc_engine_cd_keeps_it_on_esde() {
    assert_eq!(playlists("esde", "pcenginecd"), (true, true));
    assert_eq!(playlists("knulli", "pcenginecd"), (false, false));
}

#[test]
fn ps1_still_gets_one() {
    for layout in ["esde", "batocera", "knulli", "retroarch"] {
        assert_eq!(playlists(layout, "psx"), (true, true), "{layout}");
    }
}

#[test]
fn a_ps2_archive_of_several_discs_gets_no_playlist() {
    for layout in ["esde", "batocera", "retroarch"] {
        assert_eq!(playlists(layout, "ps2"), (false, false), "{layout}");
    }
}

#[test]
fn a_playlist_of_the_user_is_kept() {
    let w = World::new();
    let mut files = two_discs(&psx_disc);
    files.push((
        "Final Game (USA).m3u".into(),
        b"Final Game (USA) (Disc 1).cue\nFinal Game (USA) (Disc 2).cue\n".to_vec(),
    ));
    let entries: Vec<_> = files.iter().map(|(n, b)| (n.as_str(), &b[..])).collect();
    w.put_zip("Final Game (USA).zip", &entries);
    let p = w.plan_as("esde", Some("neocd"));
    let Transfer::Extract { entries, .. } = &only(&p).transfer else {
        panic!("extracted");
    };
    assert!(entries
        .iter()
        .any(|e| e.target.ends_with("Final Game (USA).m3u")));
}
