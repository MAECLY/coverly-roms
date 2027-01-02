//! What would come from a card to the library (devices spec V36): what
//! comes, where it goes, and why the rest stays.

#[path = "devices_fx/bringing.rs"]
mod bringing;
#[path = "devices_fx/copying.rs"]
mod copying;
#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::collections::BTreeMap;

use bringing::{
    check_all, check_twins, in_library, look, only, order, places, plan, plan_as, ps3_game,
    rescan_at, second_location, there, why, with, Asked,
};
use copying::{Copying, File, CUE};
use coverly_core::consoles::testing::nsp;
use coverly_core::consoles::{start_open_log, take_open_log};
use coverly_core::devices::bring::{twins_to_read, NotBrought, Stays};
use coverly_core::devices::pairs::pair_by_hand;
use coverly_core::organize::target::set_fat32_override;
use coverly_core::organize::{ItemKind, OnTaken, TransferMode};
use devices_fx::{noise, put, set_date, zip_of, T};

fn at<'a>(pairs: &[(&'a str, &'a str)]) -> BTreeMap<String, String> {
    (pairs.iter())
        .map(|(from, to)| (from.to_string(), to.to_string()))
        .collect()
}

fn taken(path: &str) -> NotBrought {
    NotBrought::NameTaken { path: path.into() }
}

fn asks(c: &Copying, rel: &str) -> Asked {
    let id = there(c)[rel].clone();
    Asked {
        other_name: [id.clone()].into(),
        also_incomplete: [id].into(),
    }
}

/// A title of Switch: its id ends in 000 for the game and in 800 for its
/// update.
fn title(id: &str, seed: usize) -> Vec<u8> {
    let ticket = format!("{id}0000000000000001.tik");
    nsp(&[(&*ticket, &[1; 704]), ("b.nca", &noise(4000 + seed))]).bytes()
}

const BASE: &str = "0100000000010000";
const UPDATE: &str = "0100000000010800";

fn update_name() -> String {
    format!("Game [{UPDATE}][v65536].nsp")
}

fn base_name() -> String {
    format!("Game [{BASE}][v0].nsp")
}

#[test]
fn a_game_of_one_file_goes_to_the_folder_of_its_system() {
    let c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let plan = plan(&c);
    let game = only(&plan);
    assert_eq!((game.files, game.bytes, game.is_folder), (1, 700, false));
    assert_eq!(game.from, "roms/nes/Only.nes");
    let to = &places(&plan)["roms/nes/Only.nes"];
    assert!(to.ends_with("/Only.nes"), "{to}");
    assert_eq!(&game.to, to);
    let leg = &plan.legs[0];
    assert_eq!(leg.root_id, c.p.f.root);
    assert_eq!(leg.plan.mode, TransferMode::Copy);
    assert_eq!(leg.plan.on_taken, OnTaken::Refuse);
    assert_eq!(leg.plan.items[0].kind, ItemKind::File);
    assert_eq!(plan.space[0].needed, 700);
}

#[test]
fn a_disc_goes_with_its_tracks_before_its_sheet() {
    let c = with(
        &[],
        &[
            ("roms/psx/Disc.cue", CUE.as_bytes().to_vec()),
            ("roms/psx/Disc (Track 1).bin", noise(3000)),
            ("roms/psx/Disc (Track 2).bin", noise(2000)),
        ],
    );
    let plan = plan(&c);
    assert_eq!(
        order(&plan),
        [
            "roms/psx/Disc (Track 1).bin",
            "roms/psx/Disc (Track 2).bin",
            "roms/psx/Disc.cue"
        ]
    );
    assert_eq!(plan.legs[0].plan.items[0].kind, ItemKind::Set);
    for (from, to) in places(&plan) {
        assert_eq!(from.rsplit('/').next(), to.rsplit('/').next());
    }
}

#[test]
fn a_playlist_goes_last_with_all_its_discs() {
    let sheet = |n: usize| format!("FILE \"D{n}.bin\" BINARY\n  TRACK 01 MODE2/2352\n");
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "roms/psx/Saga/Saga.m3u".into(),
        b"cds/D1.cue\ncds/D2.cue\ncds/D3.cue\n".to_vec(),
    )];
    for n in 1..=3 {
        files.push((format!("roms/psx/Saga/cds/D{n}.cue"), sheet(n).into_bytes()));
        files.push((format!("roms/psx/Saga/cds/D{n}.bin"), noise(1000 + n)));
    }
    let there: Vec<File> = files.iter().map(|(r, b)| (&**r, b.clone())).collect();
    let c = with(&[], &there);
    let plan = plan(&c);
    let order = order(&plan);
    assert_eq!(order.len(), 7);
    assert_eq!(order[6], "roms/psx/Saga/Saga.m3u");
    assert!(order[..3].iter().all(|f| f.ends_with(".bin")));
    // What the playlist says is still true where it goes.
    let to = places(&plan);
    let list = &to["roms/psx/Saga/Saga.m3u"];
    let dir = list.strip_suffix("/Saga.m3u").unwrap();
    assert!(dir.ends_with("/Saga"), "{dir}");
    assert_eq!(to["roms/psx/Saga/cds/D2.cue"], format!("{dir}/cds/D2.cue"));
}

#[test]
fn a_folder_game_goes_whole_to_a_folder_of_its_own() {
    let game = ps3_game("Folder Game");
    let mut files: Vec<File> = game.iter().map(|(r, b)| (&**r, b.clone())).collect();
    let root = "roms/ps3/Folder Game";
    let (deep, unknown, junk) = (
        format!("{root}/PS3_GAME/USRDIR/a/b/c/d/e/deep.dat"),
        format!("{root}/PS3_GAME/USRDIR/what.is.this"),
        format!("{root}/PS3_GAME/.DS_Store"),
    );
    files.push((&deep, noise(60)));
    files.push((&unknown, noise(61)));
    files.push((&junk, noise(62)));
    let c = with(&[], &files);
    let plan = plan(&c);
    let game = only(&plan);
    assert!(game.is_folder);
    let item = &plan.legs[0].plan.items[0];
    assert_eq!(item.kind, ItemKind::Set);
    assert_eq!(item.own_folder.as_ref().unwrap().to_str(), Some(&*game.to));
    let to = places(&plan);
    assert_eq!(to.len(), files.len() - 1, "{to:#?}");
    assert!(!to.contains_key(&junk));
    for (from, to) in &to {
        assert_eq!(from.strip_prefix(root), to.strip_prefix(&game.to));
    }
}

#[test]
fn a_game_with_its_update_goes_into_one_folder() {
    let (base, update) = (base_name(), update_name());
    let (b, u) = (
        format!("roms/switch/Game/{base}"),
        format!("roms/switch/Game/Updates/{update}"),
    );
    let c = with(&[], &[(&b, title(BASE, 1)), (&u, title(UPDATE, 2))]);
    let plan = plan(&c);
    let to = places(&plan);
    let dir = to[&b].strip_suffix(&format!("/{base}")).unwrap();
    assert!(dir.ends_with("/Game"), "{dir}");
    assert_eq!(to[&u], format!("{dir}/Updates/{update}"));
}

#[test]
fn a_game_goes_to_the_location_of_its_system() {
    let mut c = with(
        &[],
        &[
            ("roms/nes/Only.nes", noise(700)),
            ("roms/snes/Other.sfc", noise(800)),
        ],
    );
    let (second, _) = second_location(&mut c, "second");
    c.p.f.db.set_rule("nes", &second).unwrap();
    let plan = plan(&c);
    assert_eq!(plan.legs.len(), 2);
    for leg in &plan.legs {
        let nes = leg.games[0].system == "nes";
        assert_eq!(leg.root_id == second, nes);
    }
}

#[test]
fn a_folder_of_the_game_that_differs_in_case_is_used() {
    let (base, update) = (base_name(), update_name());
    let (b, u) = (
        format!("roms/switch/Game/{base}"),
        format!("roms/switch/Game/Updates/{update}"),
    );
    let c = with(&[], &[(&b, title(BASE, 1)), (&u, title(UPDATE, 2))]);
    in_library(&c, "Switch/GAME/UPDATES/.keep", b"");
    let to = places(&plan(&c));
    assert!(to[&b].contains("/GAME/"), "{to:#?}");
    assert!(to[&u].contains("/GAME/UPDATES/"), "{to:#?}");
}

#[test]
fn what_the_library_has_stays() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    // They look alike, and nobody has read them whole.
    assert_eq!(why(&plan(&c)), NotBrought::MayBeThere { file: None });
    check_all(&mut c);
    let path = "snes/A.sfc".to_string();
    let root_id = c.p.f.root.clone();
    assert_eq!(why(&plan(&c)), NotBrought::InLibrary { root_id, path });
}

#[test]
fn a_second_copy_on_the_card_stays_too() {
    let c = with(
        &[("snes/A.sfc", noise(900))],
        &[
            ("roms/snes/A.sfc", noise(900)),
            ("roms/snes/Copy of it.sfc", noise(900)),
        ],
    );
    let plan = plan(&c);
    assert!(plan.is_empty(), "{:#?}", places(&plan));
    assert_eq!(plan.left.len(), 2);
}

#[test]
fn what_another_location_has_stays_connected_or_not() {
    let mut c = with(&[], &[("roms/snes/A.sfc", noise(900))]);
    let (second, path) = second_location(&mut c, "second");
    put(&path, "snes/Same.sfc", &noise(900), T);
    rescan_at(&mut c, &second, &path);
    look(&mut c);
    check_all(&mut c);
    let said = why(&plan(&c));
    let same = "snes/Same.sfc".to_string();
    let root_id = second.clone();
    assert_eq!(
        said,
        NotBrought::InLibrary {
            root_id,
            path: same
        }
    );
    c.p.f.fake.unmount(&c.p.path("second"));
    let root_id = second;
    assert_eq!(why(&plan(&c)), NotBrought::LocationOffline { root_id });
}

#[test]
fn a_library_file_that_went_away_is_not_said_to_be_there() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(900))],
    );
    check_all(&mut c);
    std::fs::remove_file(c.p.root().join("snes/A.sfc")).unwrap();
    assert_eq!(why(&plan(&c)), NotBrought::MayBeThere { file: None });
}

#[test]
fn what_an_archive_only_says_of_itself_may_be_there() {
    let zip = zip_of("A.sfc", &noise(900));
    let c = with(&[("snes/A.sfc", noise(900))], &[("roms/snes/A.zip", zip)]);
    let plan = plan(&c);
    assert!(plan.is_empty());
    assert!(
        matches!(
            why(&plan),
            NotBrought::MayBeThere { .. } | NotBrought::InLibrary { .. }
        ),
        "{plan:#?}"
    );
}

#[test]
fn a_game_that_is_not_the_same_for_sure_may_be_there() {
    // The same name and system, and other bytes.
    let c = with(
        &[("snes/A (USA).sfc", noise(900))],
        &[("roms/snes/A (USA).sfc", noise(901))],
    );
    assert!(matches!(why(&plan(&c)), NotBrought::MayBeThere { .. }));
}

#[test]
fn a_sheet_that_names_what_is_not_there_stays() {
    let c = with(
        &[],
        &[
            ("roms/psx/Disc.cue", CUE.as_bytes().to_vec()),
            ("roms/psx/Disc (Track 1).bin", noise(3000)),
        ],
    );
    let plan = plan(&c);
    assert!(plan.is_empty(), "{plan:#?}");
    for left in &plan.left {
        assert!(
            matches!(
                left.why,
                NotBrought::OddSheet | NotBrought::Incomplete { .. }
            ),
            "{left:?}"
        );
    }
    // Asking for it does not bring half a disc.
    let asked = asks(&c, "roms/psx/Disc.cue");
    let ids = [there(&c)["roms/psx/Disc.cue"].clone()];
    assert!(plan_as(&c, &ids, &asked).is_empty());
}

#[test]
fn a_cut_game_comes_only_if_asked() {
    // A title whose package says that it is longer.
    let mut cut = title(BASE, 1);
    cut.truncate(cut.len() - 900);
    let rel = format!("roms/switch/{}", base_name());
    let c = with(&[], &[(&rel, cut)]);
    assert!(
        matches!(why(&plan(&c)), NotBrought::Incomplete { .. }),
        "{:#?}",
        plan(&c)
    );
    let ids = [there(&c)[&rel].clone()];
    assert!(only(&plan_as(&c, &ids, &asks(&c, &rel))).incomplete);
}

#[test]
fn a_taken_name_stays_in_any_case_or_form() {
    for (name, other) in [
        ("Only.nes", "Only.nes"),
        ("Only.nes", "ONLY.NES"),
        ("Pok\u{e9}mon.nes", "Poke\u{301}mon.nes"),
    ] {
        let rel = format!("roms/nes/{name}");
        let c = with(&[], &[(&rel, noise(700))]);
        let first = places(&plan(&c))[&rel].clone();
        let dir = first.rsplit_once('/').unwrap().0;
        in_library(&c, &format!("{dir}/{other}"), b"another");
        assert!(
            matches!(why(&plan(&c)), NotBrought::NameTaken { .. }),
            "{other}"
        );
        // With another name if asked.
        let ids = [there(&c)[&rel].clone()];
        let renamed = plan_as(&c, &ids, &asks(&c, &rel));
        let game = only(&renamed);
        assert!(
            game.other_name && game.to.contains(" (console)."),
            "{game:?}"
        );
    }
}

#[test]
fn two_games_do_not_want_one_name() {
    let c = with(
        &[],
        &[
            ("roms/nes/a/Only.nes", noise(700)),
            ("roms/nes/b/Only.nes", noise(800)),
        ],
    );
    let plan = plan(&c);
    only(&plan);
    assert!(matches!(why(&plan), NotBrought::NameTaken { .. }));
    let ids: Vec<String> = there(&c).into_values().collect();
    let asked = Asked {
        other_name: ids.iter().cloned().collect(),
        ..Asked::default()
    };
    let both = plan_as(&c, &ids, &asked);
    assert_eq!(both.games().count(), 2);
    assert_eq!(both.games().filter(|g| g.other_name).count(), 1);
}

#[test]
fn a_disc_with_tracks_gets_no_other_name() {
    let c = with(
        &[],
        &[
            ("roms/psx/Disc.cue", CUE.as_bytes().to_vec()),
            ("roms/psx/Disc (Track 1).bin", noise(3000)),
            ("roms/psx/Disc (Track 2).bin", noise(2000)),
        ],
    );
    let to = places(&plan(&c));
    in_library(&c, &to["roms/psx/Disc (Track 1).bin"], b"another");
    let ids: Vec<String> = there(&c).into_values().collect();
    let asked = asks(&c, "roms/psx/Disc.cue");
    let why = why(&plan_as(&c, &ids, &asked));
    assert!(matches!(why, NotBrought::NameTaken { .. }), "{why:?}");
}

/// A folder game on the card, and where its folder would go.
fn folder_case() -> (Copying, String) {
    let game = ps3_game("Pok\u{e9} Game");
    let files: Vec<File> = game.iter().map(|(r, b)| (&**r, b.clone())).collect();
    let c = with(&[], &files);
    let to = only(&plan(&c)).to;
    (c, to)
}

#[test]
fn the_folder_of_a_folder_game_is_not_shared() {
    for inside in ["other.dat", "save.sav", "Updates/u.pkg", "prod.keys"] {
        let (c, to) = folder_case();
        in_library(&c, &format!("{to}/{inside}"), b"of the user");
        assert_eq!(why(&plan(&c)), taken(&to), "{inside}");
    }
    let (c, to) = folder_case();
    let (dir, name) = to.rsplit_once('/').unwrap();
    in_library(&c, &format!("{dir}/{}/x", name.to_uppercase()), b"x");
    assert!(matches!(why(&plan(&c)), NotBrought::NameTaken { .. }));
    let (c, to) = folder_case();
    in_library(&c, &format!("{}/x", to.replace('\u{e9}', "e\u{301}")), b"x");
    assert!(matches!(why(&plan(&c)), NotBrought::NameTaken { .. }));
    let ids: Vec<String> = there(&c).into_values().collect();
    let asked = asks(&c, "roms/ps3/Pok\u{e9} Game");
    let game = only(&plan_as(&c, &ids, &asked));
    assert!(game.to.ends_with(" (console)") && game.other_name);
}

#[test]
fn an_empty_folder_is_free_for_a_folder_game() {
    let (c, to) = folder_case();
    std::fs::create_dir_all(c.p.root().join(&to)).unwrap();
    assert_eq!(only(&plan(&c)).to, to);
    in_library(&c, &format!("{to}/.DS_Store"), b"x");
    assert_eq!(only(&plan(&c)).to, to);
}

#[test]
fn a_file_too_big_for_the_disk_stays() {
    let c = with(&[], &[("roms/ps2/Big.iso", noise(700))]);
    let path = c.card().join("roms/ps2/Big.iso");
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_len(1 << 32).unwrap();
    drop(file);
    set_date(&path, T);
    (c.p.f.db.conn())
        .execute("UPDATE device_files SET size = 4294967296", [])
        .unwrap();
    set_fat32_override(Some(true));
    let plan_fat = bring_without_trees(&c);
    set_fat32_override(Some(false));
    let plan_other = bring_without_trees(&c);
    set_fat32_override(None);
    let file = "Big.iso".to_string();
    assert_eq!(plan_fat.left[0].why, NotBrought::TooBig { file });
    assert_eq!(plan_other.games().count(), 1, "{:?}", plan_other.left);
}

/// The plan of all, without reading a file of 4 GiB to prove that nothing
/// changed.
fn bring_without_trees(c: &Copying) -> coverly_core::devices::bring::BringPlan {
    let ids: Vec<String> = there(c).into_values().collect();
    bringing::plan_only(c, &ids, &Asked::default()).unwrap()
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_for_every_disk_stays() {
    let c = with(&[], &[("roms/nes/What?.nes", noise(700))]);
    let file = "What?.nes".to_string();
    assert_eq!(why(&plan(&c)), NotBrought::BadName { file });
}

#[test]
fn what_changed_or_went_since_it_was_read_stays() {
    let c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let path = c.card().join("roms/nes/Only.nes");
    set_date(&path, T + 100);
    assert_eq!(why(&plan(&c)), NotBrought::Changed);
    put(&c.card(), "roms/nes/Only.nes", &noise(701), T);
    assert_eq!(why(&plan(&c)), NotBrought::Changed);
    std::fs::remove_file(path).unwrap();
    assert_eq!(why(&plan(&c)), NotBrought::NotThere);
    let gone = plan_as(&c, &["not an id".into()], &Asked::default());
    assert_eq!(why(&gone), NotBrought::NotThere);
}

#[cfg(unix)]
#[test]
fn a_link_stays() {
    let c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    let (path, other) = (c.card().join("roms/nes/Only.nes"), c.p.path("elsewhere"));
    std::fs::rename(&path, &other).unwrap();
    std::os::unix::fs::symlink(&other, &path).unwrap();
    assert_eq!(why(&plan(&c)), NotBrought::Link);
}

#[test]
fn a_location_that_takes_nothing_stays_as_it_is() {
    let c = with(&[], &[("roms/nes/Only.nes", noise(700))]);
    c.p.f.fake.unmount(&c.p.f.card);
    let root_id = c.p.f.root.clone();
    assert_eq!(why(&plan(&c)), NotBrought::LocationOffline { root_id });
}

#[test]
fn saves_licences_and_bios_stay_and_are_counted() {
    let c = with(
        &[],
        &[
            ("roms/psx/Only.chd", devices_fx::chd(7, 900)),
            ("roms/psx/Only.srm", noise(10)),
            ("roms/psx/Only.sav", noise(11)),
            ("roms/psx/Only.state", noise(12)),
            ("roms/psx/Other.srm", noise(13)),
            ("roms/psx/scph1001.bin", noise(14)),
            ("roms/psx/prod.keys", noise(15)),
            ("roms/psx/title.keys", noise(16)),
            ("roms/psx/keys.txt", noise(17)),
            ("roms/psx/x.rap", noise(18)),
            ("roms/psx/x.tik", noise(19)),
        ],
    );
    start_open_log();
    let plan = plan(&c);
    let opened = take_open_log();
    assert_eq!(order_of(&plan), ["roms/psx/Only.chd"]);
    let never = [
        ".srm",
        ".sav",
        ".state",
        ".keys",
        ".txt",
        ".rap",
        ".tik",
        "scph1001.bin",
    ];
    for path in opened {
        let name = path.to_string_lossy().into_owned();
        // The log is of the whole process.
        let ours = path.starts_with(c.card());
        assert!(!ours || !never.iter().any(|n| name.ends_with(n)), "{name}");
    }
    assert_eq!(only(&plan).stays.saves, 3);
    let all = Stays {
        saves: 3,
        licences: 5,
        bios: 1,
    };
    assert_eq!(plan.stays, all);
}

fn order_of(plan: &coverly_core::devices::bring::BringPlan) -> Vec<String> {
    places(plan).into_keys().collect()
}

#[test]
fn what_stays_of_a_folder_game_is_counted() {
    let game = ps3_game("Folder Game");
    let mut files: Vec<File> = game.iter().map(|(r, b)| (&**r, b.clone())).collect();
    let root = "roms/ps3/Folder Game";
    let apart = [
        "PS3_GAME/USRDIR/data.sav",
        "PS3_GAME/USRDIR/Saves/slot1.dat",
        "PS3_GAME/USRDIR/a.rap",
        "prod.keys",
    ]
    .map(|n| format!("{root}/{n}"));
    for (i, rel) in apart.iter().enumerate() {
        files.push((rel, noise(40 + i)));
    }
    let c = with(&[], &files);
    let plan = plan(&c);
    let to = places(&plan);
    assert!(apart.iter().all(|rel| !to.contains_key(rel)), "{to:#?}");
    let stays = Stays {
        saves: 2,
        licences: 2,
        bios: 0,
    };
    assert_eq!((only(&plan).stays, plan.stays), (stays, stays));
}

#[test]
fn an_archive_with_a_licence_stays_whole() {
    for name in ["prod.keys", "x.rap", "scph1001.bin"] {
        let c = with(&[], &[("roms/psx/Only.zip", zip_of(name, &noise(900)))]);
        let plan = plan(&c);
        assert!(plan.is_empty(), "{name}: {:#?}", places(&plan));
        assert!(plan.left.iter().all(|l| l.why == NotBrought::Licence));
    }
}

#[test]
fn an_archive_that_cannot_be_read_stays() {
    let mut zip = zip_of("Only.nes", &noise(900));
    let end = zip.len() - 30;
    zip.truncate(end);
    let c = with(&[], &[("roms/nes/Only.zip", zip)]);
    let plan = plan(&c);
    assert!(plan.is_empty(), "{:#?}", places(&plan));
}

#[test]
fn an_update_goes_into_the_folder_of_its_game() {
    let base = format!("Switch/Game/{}", base_name());
    let rel = format!("roms/switch/{}", update_name());
    let c = with(&[(&base, title(BASE, 1))], &[(&rel, title(UPDATE, 2))]);
    let plan = plan(&c);
    let game = only(&plan);
    assert!(game.parts_of.is_some());
    let want = format!("Switch/Game/Updates/{}", update_name());
    assert_eq!(places(&plan)[&rel], want);
}

/// Console licences never travel, neither inside what goes with a game.
#[test]
fn an_archive_of_an_update_or_a_dlc_with_a_licence_stays() {
    let game = noise(5000);
    for (dir, archive) in [("Updates", "Patch.zip"), ("DLC", "Extra.zip")] {
        let rel = format!("roms/snes/Game/{dir}/{archive}");
        for (inside, comes) in [("a.sfc", true), ("title.tik", false), ("prod.keys", false)] {
            let mut c = with(
                &[("snes/Game/Game.sfc", game.clone())],
                &[
                    ("roms/snes/Game/Game.sfc", game.clone()),
                    (&rel, zip_of(inside, &noise(900))),
                ],
            );
            check_all(&mut c);
            let plan = plan(&c);
            let found = places(&plan).contains_key(&rel);
            assert_eq!(found, comes, "{rel} with {inside}: {plan:#?}");
            if !comes {
                assert_eq!(why(&plan), NotBrought::Licence);
            }
        }
    }
}

#[test]
fn an_update_of_a_game_with_no_folder_stays() {
    let base = format!("Switch/{}", base_name());
    let rel = format!("roms/switch/{}", update_name());
    let c = with(&[(&base, title(BASE, 1))], &[(&rel, title(UPDATE, 2))]);
    assert_eq!(why(&plan(&c)), NotBrought::NoFolder);
}

#[test]
fn an_update_whose_game_is_not_known_stays() {
    let rel = format!("roms/switch/{}", update_name());
    let c = with(&[], &[(&rel, title(UPDATE, 2))]);
    assert_eq!(why(&plan(&c)), NotBrought::NoGame);
    // Two games may be its own.
    let one = format!("Switch/Game/{}", base_name());
    let two = format!("Switch/Again/{}", base_name().replace("v0", "v1"));
    let c = with(
        &[(&one, title(BASE, 1)), (&two, title(BASE, 9))],
        &[(&rel, title(UPDATE, 2))],
    );
    assert_eq!(why(&plan(&c)), NotBrought::NoGame);
}

#[test]
fn the_update_that_only_the_card_has_comes_alone() {
    let (base, update) = (base_name(), update_name());
    let lib = format!("Switch/Game/{base}");
    let (b, u) = (
        format!("roms/switch/Game/{base}"),
        format!("roms/switch/Game/Updates/{update}"),
    );
    let mut c = with(
        &[(&lib, title(BASE, 1))],
        &[(&b, title(BASE, 1)), (&u, title(UPDATE, 2))],
    );
    let ids: Vec<String> = there(&c).into_values().collect();
    assert_eq!(ids.len(), 1);
    let game = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
    let game = game.values().next().unwrap().0.clone();
    check_all(&mut c);
    let plan = plan(&c);
    assert_eq!(
        places(&plan),
        at(&[(&u, &format!("Switch/Game/Updates/{update}"))])
    );
    assert_eq!(only(&plan).parts_of, Some(game));
}

#[test]
fn a_game_that_the_user_paired_may_be_there() {
    let mut c = with(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/Quite Another.sfc", noise(700))],
    );
    assert_eq!(plan(&c).games().count(), 1);
    let lib = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
    let lib = lib["snes/A.sfc"].0.clone();
    let id = there(&c).into_values().next().unwrap();
    pair_by_hand(&mut c.p.f.db, &id, Some(&lib)).unwrap();
    assert!(plan(&c).is_empty(), "{:#?}", plan(&c));
}

#[test]
fn a_game_in_another_format_stays() {
    let mut c = with(
        &[("psx/Disc.chd", devices_fx::chd(7, 900))],
        &[
            ("roms/psx/Disc.cue", CUE.as_bytes().to_vec()),
            ("roms/psx/Disc (Track 1).bin", noise(3000)),
            ("roms/psx/Disc (Track 2).bin", noise(2000)),
        ],
    );
    let lib = c.p.f.db.game_ids_by_path(&c.p.f.root).unwrap();
    let lib = lib["psx/Disc.chd"].0.clone();
    let id = there(&c)["roms/psx/Disc.cue"].clone();
    pair_by_hand(&mut c.p.f.db, &id, Some(&lib)).unwrap();
    assert!(plan(&c).is_empty(), "{:#?}", plan(&c));
}

#[test]
fn the_stamp_is_of_what_this_plan_depends_on() {
    let mut c = with(
        &[],
        &[
            ("roms/nes/Only.nes", noise(700)),
            ("roms/nes/Second.nes", noise(800)),
            ("roms/nes/Fourth.nes", noise(810)),
            ("roms/nes/Fifth.nes", noise(820)),
            ("roms/nes/Sixth.nes", noise(830)),
        ],
    );
    let one = [there(&c)["roms/nes/Only.nes"].clone()];
    let stamp = |c: &Copying, asked: &Asked| plan_as(c, &one, asked).stamp;
    let first = stamp(&c, &Asked::default());
    assert_eq!(stamp(&c, &Asked::default()), first);
    // Another game that gets to the card, or leaves it, is not of this plan.
    put(&c.card(), "roms/nes/Third.nes", &noise(900), T);
    std::fs::remove_file(c.card().join("roms/nes/Second.nes")).unwrap();
    look(&mut c);
    assert_eq!(stamp(&c, &Asked::default()), first);
    let two: Vec<String> = there(&c).into_values().collect();
    assert_ne!(plan_as(&c, &two, &Asked::default()).stamp, first);
    put(&c.card(), "roms/nes/Only.nes", &noise(701), T);
    assert_ne!(stamp(&c, &Asked::default()), first);
}

/// What a game of one file says of itself, and what its folder has besides.
fn left_with(there: &[File]) -> BTreeMap<String, NotBrought> {
    let c = with(&[], there);
    let plan = plan(&c);
    let all = plan.left.into_iter().map(|l| (l.title, l.why));
    all.collect()
}

fn other_files(files: usize) -> NotBrought {
    NotBrought::OtherFiles { files }
}

/// The scan lists only what opens the game: without the rest it does not run.
#[test]
fn a_game_that_would_come_without_its_data_stays() {
    let exe = || noise(5000);
    let left = left_with(&[
        // In a folder of its own, with some of it deeper.
        ("roms/dos/QUAKE/QUAKE.EXE", exe()),
        ("roms/dos/QUAKE/README.TXT", noise(50)),
        ("roms/dos/QUAKE/SAVE.SAV", noise(51)),
        ("roms/dos/QUAKE/ID1/PAK0.PAK", noise(9000)),
        ("roms/dos/QUAKE/ID1/PAK1.PAK", noise(9001)),
        // The game is deeper than its data.
        ("roms/dos/Deep/BIN/GO2.EXE", noise(5001)),
        ("roms/dos/Deep/DATA/LEVELS.DAT", noise(9002)),
        // Two programs in one folder.
        ("roms/dos/Two/PLAY.EXE", noise(5002)),
        ("roms/dos/Two/SETUP.EXE", noise(5003)),
        ("roms/dos/Two/PLAY.DAT", noise(9003)),
        ("roms/scummvm/tent/tent.scummvm", b"tentacle".to_vec()),
        ("roms/scummvm/tent/a.000", noise(9004)),
    ]);
    let want = [
        ("QUAKE", 2),
        ("GO2", 1),
        ("PLAY", 1),
        ("SETUP", 1),
        ("tent", 1),
    ];
    for (title, files) in want {
        assert_eq!(
            left.get(title),
            Some(&other_files(files)),
            "{title} {left:#?}"
        );
    }

    // Loose in the folder of its system, with its data beside it.
    let left = left_with(&[("roms/dos/GO.EXE", exe()), ("roms/dos/GO.DAT", noise(9000))]);
    assert_eq!(left["GO"], other_files(1));

    // Of any system, if the folder is its own.
    let left = left_with(&[
        ("roms/snes/Game/Game.sfc", noise(900)),
        ("roms/snes/Game/Game.pcm", noise(901)),
    ]);
    assert_eq!(left["Game"], other_files(1));
}

#[test]
fn what_is_known_beside_a_game_does_not_keep_it() {
    let c = with(
        &[],
        &[
            ("roms/dos/GO.EXE", noise(5000)),
            ("roms/dos/GO.TXT", noise(20)),
            ("roms/dos/gamelist.xml", b"<gameList/>".to_vec()),
            ("roms/dos/images/GO.png", noise(21)),
            // A folder to put some in order, and a file of nobody in it.
            ("roms/snes/Hacks/One.sfc", noise(900)),
            ("roms/snes/Hacks/Two.sfc", noise(901)),
            ("roms/snes/Hacks/list.dat", noise(30)),
            ("roms/snes/Own/Own.sfc", noise(902)),
            ("roms/snes/Own/Own.srm", noise(31)),
            ("roms/snes/Own/manual.pdf", noise(32)),
            ("roms/snes/Own/Own.jpg", noise(33)),
        ],
    );
    let plan = plan(&c);
    assert!(plan.left.is_empty(), "{:#?}", plan.left);
    assert_eq!(plan.games().count(), 4);
}

/// The two discs of a game, under `dir`, with a playlist or not.
fn two_discs(dir: &str, playlist: bool) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for n in 1..=2 {
        let name = format!("Game (Disc {n})");
        let sheet = format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE2/2352\n");
        out.push((format!("{dir}/{name}.cue"), sheet.into_bytes()));
        out.push((format!("{dir}/{name}.bin"), noise(2352 * (n + 1))));
    }
    if playlist {
        let list = "Game (Disc 1).cue\nGame (Disc 2).cue\n";
        out.push((format!("{dir}/Game.m3u"), list.into()));
    }
    out
}

/// Some games more, so that what is on both sides is known.
fn both_sides(own: &[(String, Vec<u8>)], there: &[(String, Vec<u8>)]) -> Copying {
    with(&copying::borrowed(own), &copying::borrowed(there))
}

#[test]
fn discs_that_the_library_has_in_a_playlist_stay() {
    for in_library in [true, false] {
        let own = two_discs(if in_library { "psx/Game" } else { "psx" }, in_library);
        let card = match in_library {
            true => two_discs("roms/psx", false),
            false => two_discs("roms/psx/Game", true),
        };
        let mut c = both_sides(&own, &card);
        let before = plan(&c);
        assert!(before.is_empty(), "{in_library} {:#?}", places(&before));
        check_twins(&mut c);
        let after = plan(&c);
        assert!(!after.left.is_empty());
        for l in &after.left {
            assert!(
                matches!(l.why, NotBrought::InLibrary { .. }),
                "{in_library} {l:#?}"
            );
        }
    }
    // One track that both have is not the game.
    let mut own = two_discs("psx/Game", true);
    own.truncate(4);
    let card = vec![
        (
            "roms/psx/Disc/Disc.cue".to_string(),
            CUE.as_bytes().to_vec(),
        ),
        ("roms/psx/Disc/Disc (Track 1).bin".into(), noise(4704)),
        ("roms/psx/Disc/Disc (Track 2).bin".into(), noise(999)),
    ];
    let mut c = both_sides(&own, &card);
    check_twins(&mut c);
    assert_eq!(plan(&c).games().count(), 1, "{:#?}", plan(&c).left);
}

#[test]
fn a_second_copy_in_another_format_stays() {
    let body = || noise(900);
    let zip = || zip_of("Foo (USA).sfc", &body());
    for (own, same, other) in [
        (("snes/Foo (USA).sfc", body()), body(), zip()),
        (("snes/Foo (USA).zip", zip()), zip(), body()),
    ] {
        let (one, two) = match own.0.ends_with("sfc") {
            true => ("roms/snes/Foo (USA).sfc", "roms/snes/Foo copy.zip"),
            false => ("roms/snes/Foo (USA).zip", "roms/snes/Foo copy.sfc"),
        };
        let path = own.0.to_string();
        let mut c = with(&[own], &[(one, same), (two, other)]);
        let before = plan(&c);
        assert!(before.is_empty(), "{:#?}", places(&before));
        check_all(&mut c);
        check_twins(&mut c);
        let after = plan(&c);
        let copy = after.left.iter().find(|l| l.title == "Foo copy").unwrap();
        let root_id = c.p.f.root.clone();
        assert_eq!(copy.why, NotBrought::OtherFormat { root_id, path });
    }
}

/// What the advice reads, and nothing else.
#[test]
fn only_what_may_be_there_is_read_whole() {
    let mut c = with(
        &[("gba/A.gba", noise(900))],
        &[
            ("roms/gba/A.gba", noise(900)),
            ("roms/gba/A copy.gba", noise(900)),
            ("roms/gba/New.gba", noise(901)),
        ],
    );
    let device = c.p.f.db.device(&c.d.id).unwrap();
    let all = twins_to_read(&c.p.f.db, &device).unwrap();
    let id = there(&c)["roms/gba/A copy.gba"].clone();
    assert_eq!(all.keys().collect::<Vec<_>>(), [&id]);
    assert_eq!(all[&id].len(), 1);
    check_twins(&mut c);
    let of: i64 = c.count(
        "SELECT count(*) FROM device_files WHERE rel_path LIKE '%New%' AND evidence_json LIKE '%full%'",
    );
    assert_eq!(of, 0);
    let all = plan(&c).left;
    let copy = all.iter().find(|l| l.title == "A copy").unwrap();
    assert!(matches!(copy.why, NotBrought::InLibrary { .. }), "{copy:?}");
}
