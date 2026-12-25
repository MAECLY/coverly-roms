//! What a copy to a device would write, file by file (devices spec V28,
//! V31, V51).

#[path = "devices_fx/mod.rs"]
mod devices_fx;
#[path = "library_fx/mod.rs"]
mod library_fx;
#[path = "devices_fx/pair.rs"]
mod pair;

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use coverly_core::consoles::testing::{nsp, ps3_sfo};
use coverly_core::devices::choice::{take_all, GameAnswer};
use coverly_core::devices::gather::Again;
use coverly_core::devices::plan::{plan_sync, DevicePlan, LeftOut, PlanQuery, PlannedGame, Warn};
use coverly_core::devices::store::{DevicePatch, SystemPatch};
use coverly_core::devices::Device;
use coverly_core::organize::apply::set_cluster_size_override;
use coverly_core::organize::target::{set_fat32_override, FAT_DIR_SLOTS_MAX};
use coverly_core::write::safe_file_name;
use devices_fx::{noise, put, tree, T};
use pair::{all, pick_games, Pair};

type File<'a> = (&'a str, Vec<u8>);

/// A library with `own`, and a card with `there` that wants all of it.
fn wants(own: &[File], there: &[File]) -> (Pair, Device) {
    let files: Vec<(&str, &[u8])> = own.iter().map(|(r, b)| (*r, &**b)).collect();
    let mut p = Pair::new(&files);
    for (rel, body) in there {
        put(&p.path("console"), rel, body, T);
    }
    let d = p.compared("console");
    take_all(&mut p.f.db, &d.id, true).unwrap();
    (p, d)
}

fn plan_of(p: &Pair, d: &Device, connected: bool) -> DevicePlan {
    let mut roots = HashMap::new();
    if connected {
        roots.insert(p.f.root.clone(), p.root());
    }
    let q = PlanQuery {
        systems: &p.systems,
        resolver: &p.f.fake,
        roots: &roots,
        base: &all(),
        cancel: &p.cancel,
    };
    let device = p.f.db.device(&d.id).unwrap();
    plan_sync(&p.f.db, &device, &p.path("console"), &q).unwrap()
}

fn plan(p: &Pair, d: &Device) -> DevicePlan {
    plan_of(p, d, true)
}

fn to(g: &PlannedGame) -> Vec<&str> {
    g.files.iter().map(|f| f.to.as_str()).collect()
}

/// Where each game goes, by title.
fn goes(p: &DevicePlan) -> BTreeMap<String, Vec<String>> {
    (p.games.iter())
        .map(|g| {
            (
                g.title.clone(),
                to(g).iter().map(|s| s.to_string()).collect(),
            )
        })
        .collect()
}

fn left(p: &DevicePlan) -> BTreeMap<String, LeftOut> {
    (p.left.iter())
        .map(|l| (l.title.clone(), l.why.clone()))
        .collect()
}

fn only(p: &DevicePlan) -> &PlannedGame {
    assert_eq!((p.games.len(), p.left.len()), (1, 0), "{p:#?}");
    &p.games[0]
}

fn why(p: &DevicePlan) -> &LeftOut {
    assert_eq!((p.games.len(), p.left.len()), (0, 1), "{p:#?}");
    &p.left[0].why
}

fn zip(names: &[&str]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (i, name) in names.iter().enumerate() {
        w.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(&noise(3000 + i)).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn seven(names: &[&str]) -> Vec<u8> {
    let mut w = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    for (i, name) in names.iter().enumerate() {
        let entry = sevenz_rust2::ArchiveEntry::new_file(name);
        w.push_archive_entry(entry, Some(&noise(3000 + i)[..]))
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

const EBOOT: &str = "ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN";

/// A folder game, with what tells it is one.
fn folder_game() -> Vec<File<'static>> {
    vec![
        (EBOOT, noise(900)),
        ("ps3/Game.ps3/PS3_DISC.SFB", b".SFB".to_vec()),
        (
            "ps3/Game.ps3/PS3_GAME/PARAM.SFO",
            ps3_sfo("BLES00001", "DG"),
        ),
    ]
}

const GAME_FILES: [&str; 3] = [
    "roms/ps3/Game.ps3/PS3_DISC.SFB",
    "roms/ps3/Game.ps3/PS3_GAME/PARAM.SFO",
    "roms/ps3/Game.ps3/PS3_GAME/USRDIR/EBOOT.BIN",
];

const CUE: &str = "FILE \"Disc (Track 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\nFILE \"Disc (Track 2).bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";

#[test]
fn it_has_only_the_files_of_the_game() {
    let (p, d) = wants(
        &[
            ("snes/A.sfc", noise(900)),
            ("snes/A.srm", noise(80)),
            ("snes/A.png", noise(90)),
            ("snes/A.txt", noise(91)),
            ("psx/Disc.cue", CUE.into()),
            ("psx/Disc (Track 1).bin", noise(4704)),
            ("psx/Disc (Track 2).bin", noise(2352)),
        ],
        &[("roms/snes/Mine.sfc", noise(333))],
    );
    let plan = plan(&p, &d);
    assert!(plan.left.is_empty(), "{:?}", plan.left);
    let goes = goes(&plan);
    assert_eq!(goes["A"], ["roms/snes/A.sfc"]);
    // The sheet is the last one: the console never shows half a game.
    assert_eq!(goes["Disc"].len(), 3);
    assert!(goes["Disc"][2].ends_with("Disc.cue"));
    assert_eq!(plan.space.games, 2);
    let a = plan.games.iter().find(|g| g.title == "A").unwrap();
    assert_eq!((a.files[0].size, a.renamed.as_ref()), (900, None));
}

#[test]
fn a_folder_game_comes_from_a_fresh_listing() {
    let (p, d) = wants(&folder_game(), &[]);
    // Since the last scan.
    put(&p.root(), "ps3/Game.ps3/PS3_GAME/USRDIR/new.dat", b"new", T);
    put(&p.root(), "ps3/Game.ps3/PS3_GAME/._PARAM.SFO", b"x", T);
    let plan = plan(&p, &d);
    let g = only(&plan);
    assert_eq!(to(g)[..3], GAME_FILES);
    assert_eq!(to(g)[3..], ["roms/ps3/Game.ps3/PS3_GAME/USRDIR/new.dat"]);
    assert_eq!(g.new_folder.as_deref(), Some("roms/ps3/Game.ps3"));
}

/// Something with its name is there, whatever it has.
#[test]
fn a_folder_game_never_joins_a_folder_that_is_there() {
    let (p, d) = wants(
        &folder_game(),
        &[("roms/ps3/game.ps3/readme.txt", noise(9))],
    );
    assert!(matches!(why(&plan(&p, &d)), LeftOut::NameTaken { .. }));
}

const KEYS: [&str; 6] = [
    "prod.keys",
    "title.keys",
    "Game.rap",
    "Game (1).rap",
    "act.dat",
    "Game.rif",
];

#[test]
fn keys_saves_and_bios_never_enter() {
    let mut own = folder_game();
    own.extend([
        ("ps3/Game.ps3/scph1001.bin", noise(70)),
        ("ps3/Game.ps3/Saves/Game.srm", noise(71)),
        ("ps3/Game.ps3/Mods/a.pkg", noise(72)),
        ("snes/A.sfc", noise(901)),
    ]);
    let inside: Vec<String> = (KEYS.iter()).map(|k| format!("ps3/Game.ps3/{k}")).collect();
    let beside: Vec<String> = KEYS.iter().map(|k| format!("snes/{k}")).collect();
    for name in inside.iter().chain(&beside) {
        own.push((name, noise(50)));
    }
    let (p, d) = wants(&own, &[]);
    // None is opened: they cannot be.
    #[cfg(unix)]
    for name in inside.iter().chain(&beside) {
        use std::os::unix::fs::PermissionsExt;
        let closed = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(p.root().join(name), closed).unwrap();
    }
    let plan = plan(&p, &d);
    assert!(plan.left.is_empty(), "{:?}", plan.left);
    let goes = goes(&plan);
    assert_eq!(goes["Game.ps3"], GAME_FILES);
    assert_eq!(goes["A"], ["roms/snes/A.sfc"]);
    assert!(plan.never.licences >= KEYS.len(), "{:?}", plan.never);
    assert_eq!(plan.never.bios, 1);
}

#[test]
fn an_archive_with_a_licence_or_a_bios_stays() {
    for name in KEYS.iter().chain(&["gba_bios.bin"]) {
        for (rel, body) in [
            ("gba/G.zip", zip(&["G.gba", name])),
            ("gba/G.7z", seven(&["G.gba", name])),
        ] {
            let (p, d) = wants(&[(rel, body)], &[]);
            assert_eq!(why(&plan(&p, &d)), &LeftOut::Licence, "{rel} {name}");
        }
    }
    let (p, d) = wants(&[("gba/G.zip", zip(&["G.gba"]))], &[]);
    assert_eq!(to(only(&plan(&p, &d))), ["roms/gba/G.zip"]);
}

#[test]
fn an_archive_whose_list_cannot_be_read_stays() {
    let (p, d) = wants(&[("gba/G.zip", zip(&["G.gba"]))], &[]);
    put(&p.root(), "gba/G.zip", b"PK\x03\x04 cut", T);
    assert_eq!(why(&plan(&p, &d)), &LeftOut::Unreadable);
}

#[test]
fn a_disc_in_an_archive_needs_extracting() {
    let (p, d) = wants(&[("snes/Disc.zip", zip(&["Disc.bin"]))], &[]);
    // As a library that keeps them zipped has it.
    let sql = "UPDATE games SET system_id = 'psx'";
    p.f.db.conn().execute(sql, []).unwrap();
    assert_eq!(why(&plan(&p, &d)), &LeftOut::NeedsExtracting);
}

#[test]
fn a_path_that_leaves_is_refused() {
    let (p, d) = wants(&[("snes/A.sfc", noise(900))], &[]);
    std::fs::write(p.f.base.join("secret.sfc"), b"no").unwrap();
    let sql = "UPDATE files SET rel_path = 'snes/../../../secret.sfc'";
    p.f.db.conn().execute(sql, []).unwrap();
    assert!(matches!(why(&plan(&p, &d)), LeftOut::BadName { .. }));
}

/// A link inside a folder game leads out of it.
#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    let (p, d) = wants(&folder_game(), &[]);
    let link = p.root().join("ps3/Game.ps3/out");
    std::os::unix::fs::symlink(&p.f.base, link).unwrap();
    assert!(matches!(why(&plan(&p, &d)), LeftOut::BadName { .. }));
    // The folder of the system on the card is one that leads elsewhere.
    let (p, d) = wants(&[("snes/A.sfc", noise(900))], &[]);
    std::fs::create_dir(p.f.base.join("elsewhere")).unwrap();
    let link = p.path("console").join("roms/snes");
    std::os::unix::fs::symlink(p.f.base.join("elsewhere"), link).unwrap();
    assert!(matches!(why(&plan(&p, &d)), LeftOut::NameTaken { .. }));
}

#[cfg(unix)]
#[test]
fn four_gigabytes_exactly_is_too_big_on_fat32_and_not_on_exfat() {
    let (p, d) = wants(&[("wii/A.iso", noise(900))], &[]);
    let big = |size: u64| {
        let f = std::fs::File::options()
            .write(true)
            .open(p.root().join("wii/A.iso"))
            .unwrap();
        f.set_len(size).unwrap();
    };
    set_fat32_override(Some(true));
    big(4_294_967_296);
    assert_eq!(
        why(&plan(&p, &d)),
        &LeftOut::TooBig {
            file: "A.iso".into()
        }
    );
    set_fat32_override(Some(false));
    assert_eq!(only(&plan(&p, &d)).files[0].size, 4_294_967_296);
    set_fat32_override(Some(true));
    big(4_294_967_295);
    only(&plan(&p, &d));
    set_fat32_override(None);
}

#[cfg(unix)]
#[test]
fn a_track_is_never_renamed() {
    // A loose game gets a name the card can keep, and it is said.
    let (p, d) = wants(&[("snes/A: B?.sfc", noise(900))], &[]);
    let safe = safe_file_name("A: B?.sfc").unwrap();
    let plan_now = plan(&p, &d);
    let g = only(&plan_now);
    assert_eq!(g.renamed.as_ref(), Some(&safe));
    assert_eq!(to(g), [format!("roms/snes/{safe}")]);
    // The sheet names its tracks.
    let (p, d) = wants(
        &[
            ("psx/A: B.cue", CUE.into()),
            ("psx/Disc (Track 1).bin", noise(4704)),
            ("psx/Disc (Track 2).bin", noise(2352)),
        ],
        &[],
    );
    assert!(matches!(why(&plan(&p, &d)), LeftOut::BadName { .. }));
}

/// The frontend of this card lists no `.m3u` of Neo Geo CD, and of PlayStation
/// it does.
#[test]
fn a_playlist_that_is_not_listed_stays() {
    let disc = |n: usize| {
        format!(
            "FILE \"Duo (Disc {n}).bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"
        )
    };
    let list = "Duo (Disc 1).cue\nDuo (Disc 2).cue\n";
    let files = |system: &str| -> Vec<(String, Vec<u8>)> {
        vec![
            (format!("{system}/Duo (Disc 1).cue"), disc(1).into()),
            (format!("{system}/Duo (Disc 1).bin"), noise(4704)),
            (format!("{system}/Duo (Disc 2).cue"), disc(2).into()),
            (format!("{system}/Duo (Disc 2).bin"), noise(7056)),
            (format!("{system}/Duo.m3u"), list.into()),
        ]
    };
    for (system, last, count) in [
        ("psx", "roms/psx/Duo.m3u", 5),
        ("neogeocd", "roms/neogeocd/Duo (Disc 2).cue", 4),
    ] {
        let own = files(system);
        let own: Vec<File> = own.iter().map(|(r, b)| (r.as_str(), b.clone())).collect();
        let (p, d) = wants(&own, &[]);
        let plan_now = plan(&p, &d);
        let files = to(only(&plan_now));
        assert_eq!(
            (files.len(), files.last()),
            (count, Some(&last)),
            "{files:?}"
        );
    }
}

#[test]
fn a_name_taken_is_a_conflict() {
    // Another thing, in other case.
    let (p, d) = wants(
        &[
            ("snes/Night.sfc", noise(900)),
            ("snes/Free.sfc", noise(901)),
        ],
        &[("roms/snes/NIGHT.SFC/readme.txt", noise(10))],
    );
    let plan = plan(&p, &d);
    assert_eq!(goes(&plan).keys().collect::<Vec<_>>(), ["Free"]);
    let taken = LeftOut::NameTaken {
        path: "roms/snes/NIGHT.SFC".into(),
    };
    assert_eq!(left(&plan)["Night"], taken);
}

/// Two folders of the library that end in one of the card.
#[test]
fn case_and_accents_are_one_name() {
    let (mut p, d) = wants(
        &[
            ("snes/one/Caf\u{e9}.sfc", noise(900)),
            ("snes/two/CAFE\u{301}.sfc", noise(901)),
        ],
        &[],
    );
    // Not one game in two versions.
    let sql = "UPDATE games SET version_group = NULL";
    p.f.db.conn().execute(sql, []).unwrap();
    let ids: Vec<String> = (p.rows(&d).rows.iter())
        .map(|r| r.library.as_ref().unwrap().id.clone())
        .collect();
    pick_games(&mut p.f.db, &d.id, &ids, true, &GameAnswer::default()).unwrap();
    let plan = plan(&p, &d);
    assert_eq!((plan.games.len(), plan.left.len()), (1, 1), "{plan:#?}");
    assert!(matches!(plan.left[0].why, LeftOut::NameTaken { .. }));
}

#[test]
fn a_folder_past_its_slots() {
    let (p, d) = wants(
        &[("snes/A.sfc", noise(900)), ("gba/B.gba", noise(901))],
        &[],
    );
    let dir = p.path("console").join("roms/snes");
    std::fs::create_dir_all(&dir).unwrap();
    // 21 slots each.
    let long = "x".repeat(240);
    for i in 0..FAT_DIR_SLOTS_MAX / 20 {
        std::fs::File::create(dir.join(format!("{long}{i:06}"))).unwrap();
    }
    set_fat32_override(Some(true));
    let on_fat = plan(&p, &d);
    set_fat32_override(Some(false));
    let on_exfat = plan(&p, &d);
    set_fat32_override(None);
    assert_eq!(left(&on_fat)["A"], LeftOut::FolderFull);
    assert_eq!(goes(&on_fat).keys().collect::<Vec<_>>(), ["B"]);
    assert_eq!(on_exfat.games.len(), 2);
}

const BASE: &str = "switch/Game/Game [0100000000010000][v0].nsp";
const UPDATE: &str = "Game [0100000000010800][v65536].nsp";

fn title(seed: usize) -> Vec<u8> {
    nsp(&[("a.tik", &[1; 704]), ("b.nca", &noise(4000 + seed))]).bytes()
}

fn emulator(p: &mut Pair, d: &Device) {
    let patch = DevicePatch {
        systems: vec![SystemPatch {
            system_id: "switch".into(),
            accepted: None,
            emulator: Some("yuzu-family".into()),
            folder: None,
        }],
        ..DevicePatch::default()
    };
    p.f.db.update_device(&d.id, &patch).unwrap();
}

#[test]
fn an_update_goes_where_its_emulator_reads_it() {
    let update = format!("switch/Game/Updates/{UPDATE}");
    let own = [(BASE, title(0)), (update.as_str(), title(1))];
    let there = "roms/switch/Other name/Game [0100000000010000][v0].nsp";
    let (mut p, d) = wants(&own, &[(there, title(0))]);
    emulator(&mut p, &d);
    let ids = library_fx::ids(&p.f, &[BASE]);
    pick_games(&mut p.f.db, &d.id, &ids, true, &GameAnswer::default()).unwrap();
    let plan_now = plan(&p, &d);
    assert_eq!(
        to(only(&plan_now)),
        [format!("roms/switch/Updates/{UPDATE}")]
    );
    // Without the game, both go, if the console has the folder.
    let (mut p, d) = wants(&own, &[]);
    emulator(&mut p, &d);
    assert_eq!(why(&plan(&p, &d)), &LeftOut::NoFolder);
    let (mut p, d) = wants(&own, &[("roms/switch/readme.txt", noise(9))]);
    emulator(&mut p, &d);
    let plan_now = plan(&p, &d);
    let files = to(only(&plan_now));
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files.iter().all(|f| f.starts_with("roms/switch/")));
}

#[test]
fn what_the_console_does_not_show_stays_and_what_is_not_known_is_said() {
    let own = [("ps2/A.zso", noise(900)), ("ps2/B.iso", noise(901))];
    let (mut p, d) = wants(&own, &[]);
    let mut change = |id: &str| {
        let patch = DevicePatch {
            profile_id: Some(id.into()),
            ..DevicePatch::default()
        };
        p.f.db.update_device(&d.id, &patch).unwrap();
        plan(&p, &d)
    };
    let on = change("knulli");
    let hidden = LeftOut::Hidden { ext: "zso".into() };
    assert_eq!(left(&on)["A"], hidden);
    assert!(on.games.iter().all(|g| g.warn.is_empty()));
    let on = change("esde");
    let a = on.games.iter().find(|g| g.title == "A").unwrap();
    assert_eq!(a.warn, [Warn::NotOnAndroid { ext: "zso".into() }]);
    let on = change("muos");
    assert!(on.games.iter().all(|g| g.warn == [Warn::ShowsNotKnown]));
}

#[test]
fn what_is_not_connected_or_not_there_is_counted() {
    let (p, d) = wants(&[("snes/A.sfc", noise(900))], &[]);
    let root_id = p.f.root.clone();
    assert_eq!(why(&plan_of(&p, &d, false)), &LeftOut::Offline { root_id });
    std::fs::remove_file(p.root().join("snes/A.sfc")).unwrap();
    assert_eq!(why(&plan(&p, &d)), &LeftOut::Missing);
}

#[test]
fn what_is_to_be_decided_is_not_copied() {
    let (p, d) = wants(
        &[("snes/A.sfc", noise(900))],
        &[("roms/snes/A.sfc", noise(902))],
    );
    assert_eq!(why(&plan(&p, &d)), &LeftOut::ToDecide);
}

/// The block and the free space are the ones of now.
#[test]
fn the_space_is_asked_again() {
    let (p, d) = wants(&[("gba/A.gba", noise(900))], &[]);
    set_cluster_size_override(Some(32_768));
    let small = plan(&p, &d).space.adds;
    set_cluster_size_override(Some(131_072));
    let large = plan(&p, &d).space.adds;
    set_cluster_size_override(None);
    assert!(large > small, "{large} {small}");
}

#[test]
fn the_stamp_changes_with_the_card_the_library_and_the_choice() {
    let (mut p, d) = wants(
        &[("snes/A.sfc", noise(900)), ("snes/B.sfc", noise(901))],
        &[],
    );
    let first = plan(&p, &d).stamp;
    assert_eq!(plan(&p, &d).stamp, first);
    put(&p.root(), "snes/A.sfc", &noise(903), T);
    let library = plan(&p, &d).stamp;
    assert_ne!(library, first);
    put(&p.path("console"), "roms/snes/B.sfc", &noise(77), T);
    let card = plan(&p, &d).stamp;
    assert_ne!(card, library);
    p.read(&d);
    p.gather(&d, Again::Changed);
    let read = plan(&p, &d).stamp;
    assert_ne!(read, card);
    let ids = library_fx::ids(&p.f, &["snes/A.sfc"]);
    take_all(&mut p.f.db, &d.id, false).unwrap();
    pick_games(&mut p.f.db, &d.id, &ids, true, &GameAnswer::default()).unwrap();
    assert_ne!(plan(&p, &d).stamp, read);
}

#[test]
fn it_writes_nothing() {
    let (p, d) = wants(
        &[("snes/A.sfc", noise(900)), ("gba/B.gba", noise(901))],
        &[("roms/gba/Mine.gba", noise(70))],
    );
    let changes = || -> i64 {
        let sql = "SELECT total_changes()";
        p.f.db.conn().query_row(sql, [], |r| r.get(0)).unwrap()
    };
    let before = (tree(&p.path("console")), tree(&p.root()), changes());
    assert_eq!(plan(&p, &d).games.len(), 2);
    assert_eq!(
        (tree(&p.path("console")), tree(&p.root()), changes()),
        before
    );
}
