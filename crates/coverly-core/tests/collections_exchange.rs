//! Collections exchange (tanda 3.3 spec K20, K21, §8): Coverly JSON,
//! ES-DE custom collections, RetroArch playlists, favourites from both,
//! the match order of an import, and hostile files.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use coverly_core::library::collections::exchange::{
    esde_file_name, read_import, write_atomic, write_esde, write_json, write_lpl, ImportFormat,
    ImportedItem, MatchMethod, MAX_IMPORT_ITEMS,
};
use coverly_core::library::collections::{
    CollectionError, CollectionKind, NewCollection, SystemKey,
};
use coverly_core::library::snapshot::{
    self, FileRole, GameKind, ScannedFile, ScannedGame, ScannedRoot,
};
use coverly_core::library::{ForbiddenDirs, LibraryDb, RootStatus};
use coverly_core::profiles::naming::system_folder;
use coverly_core::profiles::{builtin_profiles, Profile};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use tempfile::TempDir;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/collections");

struct Fx {
    tmp: TempDir,
    card: PathBuf,
    usb: PathBuf,
    db: LibraryDb,
    fake: FakeResolver,
    roots: Vec<String>,
}

fn esde() -> Profile {
    builtin_profiles()
        .into_iter()
        .find(|p| p.id == "esde")
        .unwrap()
}

fn game(system: &str, rel: &str, size: u64, crc: Option<&str>) -> ScannedGame {
    ScannedGame {
        system_id: system.to_string(),
        title: Path::new(rel)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        rel_path: rel.to_string(),
        kind: GameKind::Base,
        region: None,
        version: None,
        title_id: None,
        content_key: crc.map(|c| format!("crc32:{c}:{size}")),
        version_group: None,
        files: vec![ScannedFile {
            rel_path: rel.to_string(),
            role: FileRole::Rom,
            size,
            mtime_ns: 1,
            crc32: crc.map(str::to_string),
            version: None,
        }],
    }
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let mut db = LibraryDb::open(&base.join("db")).unwrap();
    let card = base.join("Card");
    let usb = base.join("Usb");
    let fake = FakeResolver::new([(base.as_path(), "uuid:DISK")]);
    fake.mount(&card, "uuid:CARD");
    fake.mount(&usb, "uuid:USB");
    std::fs::create_dir_all(card.join("R")).unwrap();
    std::fs::create_dir_all(usb.join("U")).unwrap();
    db.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[card.join("R"), usb.join("U")],
        &["coverly-library".to_string()],
        &ForbiddenDirs::default(),
        &fake,
    )
    .unwrap();
    let roots: Vec<String> = db.roots(&fake).unwrap().into_iter().map(|r| r.id).collect();
    let sync = |db: &mut LibraryDb, root: &str, games: Vec<ScannedGame>| {
        snapshot::sync(
            db,
            root,
            &ScannedRoot {
                games,
                readable: true,
                unread: Vec::new(),
                sizes: Default::default(),
            },
            100,
        )
        .unwrap();
    };
    sync(
        &mut db,
        &roots[0],
        vec![
            game(
                "snes",
                "SFC/Chrono Trigger (USA).sfc",
                4_194_304,
                Some("2d206bf7"),
            ),
            game("snes", "SFC/Tom & Jerry (USA).sfc", 10, None),
            game("snes", "SFC/Super Metroid (USA).sfc", 11, None),
            game("gba", "GBA/Metroid Fusion (USA).gba", 12, None),
            game("gba", "GBA/Zelda Pack.zip", 13, None),
            game("gba", "GBA/A/Twin.gba", 14, None),
            game("gba", "GBA/B/Twin.gba", 15, None),
        ],
    );
    sync(
        &mut db,
        &roots[1],
        vec![game("gba", "GBA/Offline One.gba", 16, None)],
    );
    Fx {
        tmp,
        card,
        usb,
        db,
        fake,
        roots,
    }
}

fn id(f: &Fx, root: usize, rel: &str) -> String {
    f.db.game_ids_by_path(&f.roots[root]).unwrap()[rel]
        .0
        .clone()
}

fn roots(f: &Fx) -> Vec<RootStatus> {
    f.db.roots(&f.fake).unwrap()
}

// ------------------------------------------------------------- writers

#[test]
fn json_has_ids_hashes_and_rule() {
    let mut f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let (c, _) =
        f.db.create_collection(
            NewCollection {
                name: "RPG pendientes".into(),
                games: vec![chrono.clone()],
                icon: Some("trophy".into()),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let (s, _) =
        f.db.create_collection(
            NewCollection {
                name: "SNES".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some(r#"{"v":1,"all":[{"field":"system","in":["snes"]}]}"#.into()),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let systems = SystemDb::builtin();
    let games = f.db.export_games(&c.members, &roots(&f), &systems).unwrap();
    let text = write_json(
        ("lib", "Mi biblioteca"),
        &[(c, games), (s, vec![])],
        &HashMap::new(),
        42,
    );
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["format"], "coverly-collections");
    assert_eq!(doc["version"], 1);
    let g = &doc["collections"][0]["games"][0];
    assert_eq!(g["game_id"], chrono.as_str());
    assert_eq!(g["crc32"], "2d206bf7");
    assert_eq!(g["size"], 4_194_304);
    assert_eq!(g["content_key"], "crc32:2d206bf7:4194304");
    assert_eq!(g["path"], "SFC/Chrono Trigger (USA).sfc");
    assert_eq!(doc["collections"][0]["icon"], "trophy");
    assert_eq!(doc["collections"][1]["rule"]["all"][0]["field"], "system");
}

#[test]
fn json_tag_rules_travel_by_name() {
    let mut f = fx();
    let (tag, _) = f.db.create_tag("Con Ana", 1).unwrap();
    let rule = format!(r#"{{"v":1,"all":[{{"field":"tag","in":["{}"]}}]}}"#, tag.id);
    let (s, _) =
        f.db.create_collection(
            NewCollection {
                name: "Con Ana".into(),
                kind: Some(CollectionKind::Smart),
                rule_json: Some(rule.clone()),
                ..NewCollection::default()
            },
            1,
        )
        .unwrap();
    let names = f.db.tag_name_map().unwrap();
    let text = write_json(("lib", "L"), &[(s, vec![])], &names, 2);
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["collections"][0]["tag_names"][&tag.id], "Con Ana");
    let file = f.tmp.path().join("c.json");
    std::fs::write(&file, &text).unwrap();
    let lists = read_import(&file, ImportFormat::Json, &SystemDb::builtin(), &esde()).unwrap();
    assert_eq!(
        lists[0].tag_names.get(&tag.id).map(String::as_str),
        Some("Con Ana")
    );
    // Same library: the id is kept.
    let same =
        f.db.localize_rule_tags(
            lists[0].rule_json.as_deref().unwrap(),
            &lists[0].tag_names,
            3,
        )
        .unwrap();
    assert!(same.contains(&tag.id));
    // The tag was deleted and the file is imported again: found by name
    // (a new tag), not left pointing at an id that no longer exists.
    f.db.delete_tag(&tag.id, 4).unwrap();
    let again =
        f.db.localize_rule_tags(
            lists[0].rule_json.as_deref().unwrap(),
            &lists[0].tag_names,
            5,
        )
        .unwrap();
    let made = f.db.tag_by_name("con ana").unwrap().expect("tag recreated");
    assert_ne!(made.id, tag.id);
    assert!(again.contains(&made.id) && !again.contains(&tag.id));
    // A tag of that name already there is reused, whatever its case.
    let reused =
        f.db.localize_rule_tags(
            lists[0].rule_json.as_deref().unwrap(),
            &lists[0].tag_names,
            6,
        )
        .unwrap();
    assert_eq!(reused, again);
    assert_eq!(f.db.tags().unwrap().len(), 1);
}

#[test]
fn esde_maps_folders_and_uses_rompath() {
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![
        id(&f, 0, "SFC/Chrono Trigger (USA).sfc"),
        id(&f, 0, "GBA/A/Twin.gba"),
    ];
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    let (text, counts) = write_esde(&games, &esde(), &systems, &BTreeMap::new(), None);
    assert_eq!(
        text,
        "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n%ROMPATH%/gba/A/Twin.gba\n"
    );
    assert_eq!(counts.games, 2);
}

/// A folder ES-DE does not list by default, named by the user: they may
/// have added it to their ES-DE.
#[test]
fn esde_keeps_a_folder_the_user_named() {
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![id(&f, 0, "SFC/Chrono Trigger (USA).sfc")];
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    let user = BTreeMap::from([("snes".to_string(), "supernintendo".to_string())]);
    let folder = system_folder(&esde(), systems.get("snes").unwrap(), &systems, &user);
    assert_eq!(
        (folder.folder.as_str(), folder.on_device),
        ("supernintendo", Some(false))
    );
    let (text, _) = write_esde(&games, &esde(), &systems, &user, None);
    assert_eq!(text, "%ROMPATH%/supernintendo/Chrono Trigger (USA).sfc\n");
}

#[test]
fn esde_rom_path_prefix_replaces_placeholder() {
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![id(&f, 0, "SFC/Chrono Trigger (USA).sfc")];
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    let (text, _) = write_esde(
        &games,
        &esde(),
        &systems,
        &BTreeMap::new(),
        Some("/sd/ROMs/"),
    );
    assert_eq!(text, "/sd/ROMs/snes/Chrono Trigger (USA).sfc\n");
}

#[test]
fn esde_skips_paths_with_control_characters() {
    // A newline in a file name would end the line early and add a line of
    // its own to the .cfg; any control character is left out and counted.
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![
        id(&f, 0, "SFC/Chrono Trigger (USA).sfc"),
        id(&f, 0, "GBA/A/Twin.gba"),
    ];
    let mut games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    games[1].rel_in_system = "A/Twin.gba\n%ROMPATH%/snes/injected.sfc".into();
    let (text, counts) = write_esde(&games, &esde(), &systems, &BTreeMap::new(), None);
    assert_eq!(text, "%ROMPATH%/snes/Chrono Trigger (USA).sfc\n");
    assert_eq!(counts.games, 1);
    assert_eq!(counts.skipped_bad_path, 1);

    // A control character in the ROM path prefix leaves every game out.
    let ids = vec![id(&f, 0, "SFC/Chrono Trigger (USA).sfc")];
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    let (text, counts) = write_esde(
        &games,
        &esde(),
        &systems,
        &BTreeMap::new(),
        Some("/sd/ROMs\r\nx"),
    );
    assert_eq!(text, "");
    assert_eq!(counts.games, 0);
    assert_eq!(counts.skipped_bad_path, 1);
}

#[test]
fn esde_name_is_sanitised() {
    assert_eq!(esde_file_name("A/B:C*").as_deref(), Some("custom-ABC.cfg"));
    assert_eq!(
        esde_file_name("RPG pendientes").as_deref(),
        Some("custom-RPG pendientes.cfg")
    );
    assert_eq!(esde_file_name("./"), None);
    assert_eq!(
        esde_file_name("Pokémon").as_deref(),
        Some("custom-Pokémon.cfg")
    );
}

#[test]
fn lpl_shape_and_crc() {
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![
        id(&f, 0, "SFC/Chrono Trigger (USA).sfc"),
        id(&f, 0, "GBA/Metroid Fusion (USA).gba"),
    ];
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    let (text, counts) = write_lpl(&games, &systems, None);
    assert_eq!(counts.games, 2);
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["version"], "1.5");
    let a = &doc["items"][0];
    assert_eq!(a["crc32"], "2D206BF7|crc");
    assert_eq!(a["core_path"], "DETECT");
    assert_eq!(a["label"], "Chrono Trigger (USA)");
    assert_eq!(
        a["db_name"],
        "Nintendo - Super Nintendo Entertainment System.lpl"
    );
    assert_eq!(
        PathBuf::from(a["path"].as_str().unwrap()),
        f.card.join("R/SFC/Chrono Trigger (USA).sfc")
    );
    assert_eq!(doc["items"][1]["crc32"], "DETECT");
    let (text, _) = write_lpl(&games[..1], &systems, Some("/roms"));
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        doc["items"][0]["path"],
        "/roms/SFC/Chrono Trigger (USA).sfc"
    );
}

#[test]
fn offline_games_skipped_in_esde_and_lpl_kept_in_json() {
    let f = fx();
    let systems = SystemDb::builtin();
    let ids = vec![
        id(&f, 0, "GBA/Metroid Fusion (USA).gba"),
        id(&f, 1, "GBA/Offline One.gba"),
    ];
    f.fake.unmount(&f.usb);
    let games = f.db.export_games(&ids, &roots(&f), &systems).unwrap();
    assert_eq!(games.len(), 2);
    assert!(games[1].abs_path.is_none());
    let (_, counts) = write_esde(&games, &esde(), &systems, &BTreeMap::new(), None);
    assert_eq!((counts.games, counts.skipped_offline), (1, 1));
    let (_, counts) = write_lpl(&games, &systems, None);
    assert_eq!((counts.games, counts.skipped_offline), (1, 1));
    let c = f.db.system_collection(SystemKey::Favorites).unwrap();
    let text = write_json(("l", "L"), &[(c, games)], &HashMap::new(), 1);
    assert!(text.contains("Offline One"));
}

#[test]
fn write_refuses_location_dir() {
    let f = fx();
    let locs: Vec<PathBuf> = vec![f.card.join("R")];
    let inside = f.card.join("R/SFC");
    std::fs::create_dir_all(&inside).unwrap();
    assert!(matches!(
        write_atomic(
            &inside.join("x.cfg"),
            "x",
            &ForbiddenDirs::default(),
            &locs,
            false
        ),
        Err(CollectionError::ForbiddenDir)
    ));
    let app = f.tmp.path().join("app");
    std::fs::create_dir_all(&app).unwrap();
    let forbidden = ForbiddenDirs {
        home: None,
        app: vec![app.clone()],
    };
    assert!(matches!(
        write_atomic(&app.join("x.cfg"), "x", &forbidden, &locs, false),
        Err(CollectionError::ForbiddenDir)
    ));
    let out = f.tmp.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    write_atomic(
        &out.join("custom-A.cfg"),
        "line\n",
        &forbidden,
        &locs,
        false,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("custom-A.cfg")).unwrap(),
        "line\n"
    );
    // No temp file is left behind.
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
}

#[test]
fn write_never_replaces_an_existing_file() {
    let f = fx();
    let out = f.tmp.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let mine = out.join("custom-RPG.cfg");
    std::fs::write(&mine, "the user's own list\n").unwrap();
    let none = ForbiddenDirs::default();
    let written = write_atomic(&mine, "new\n", &none, &[], false).unwrap();
    assert_eq!(written.file_name().unwrap(), "custom-RPG (2).cfg");
    assert_eq!(
        std::fs::read_to_string(&mine).unwrap(),
        "the user's own list\n"
    );
    let again = write_atomic(&mine, "newer\n", &none, &[], false).unwrap();
    assert_eq!(again.file_name().unwrap(), "custom-RPG (3).cfg");
    // A name without an extension, and non-ASCII text before the dot.
    std::fs::write(out.join("Ñandú"), "x").unwrap();
    let plain = write_atomic(&out.join("Ñandú"), "y", &none, &[], false).unwrap();
    assert_eq!(plain.file_name().unwrap(), "Ñandú (2)");
    std::fs::write(out.join("Pokémon RPG.lpl"), "x").unwrap();
    let lpl = write_atomic(&out.join("Pokémon RPG.lpl"), "y", &none, &[], false).unwrap();
    assert_eq!(lpl.file_name().unwrap(), "Pokémon RPG (2).lpl");
    // Only an explicit overwrite replaces it.
    let same = write_atomic(&mine, "forced\n", &none, &[], true).unwrap();
    assert_eq!(same.file_name().unwrap(), "custom-RPG.cfg");
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "forced\n");
    assert!(!std::fs::read_dir(&out).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains("coverly-tmp")));
}

// ------------------------------------------------------------- readers

fn read(
    name: &str,
    format: ImportFormat,
) -> Result<Vec<coverly_core::library::collections::exchange::ImportedList>, CollectionError> {
    read_import(
        &Path::new(FIX).join(name),
        format,
        &SystemDb::builtin(),
        &esde(),
    )
}

#[test]
fn reads_each_format() {
    let esde_list = read("custom-RPG.cfg", ImportFormat::Esde).unwrap();
    assert_eq!(esde_list[0].name, "RPG");
    assert_eq!(esde_list[0].items.len(), 3);
    assert_eq!(esde_list[0].items[0].system_id.as_deref(), Some("snes"));
    assert_eq!(
        esde_list[0].items[0].rel_in_system.as_deref(),
        Some("Chrono Trigger (USA).sfc")
    );

    let lpl = read("rpg.lpl", ImportFormat::Retroarch).unwrap();
    assert_eq!(lpl[0].name, "rpg");
    assert_eq!(lpl[0].items[0].crc32.as_deref(), Some("2d206bf7"));
    assert_eq!(lpl[0].items[0].system_id.as_deref(), Some("snes"));
    assert_eq!(lpl[0].items[1].crc32, None);
    // Control characters are cleaned out of labels.
    assert_eq!(lpl[0].items[2].label, "Unknown game");

    let fav = read("content_favorites.lpl", ImportFormat::RetroarchFavorites).unwrap();
    assert_eq!(fav[0].system_key, Some(SystemKey::Favorites));
    assert_eq!(fav[0].items.len(), 1);

    let gl = read("esde/snes/gamelist.xml", ImportFormat::EsdeFavorites).unwrap();
    assert_eq!(gl[0].system_key, Some(SystemKey::Favorites));
    let labels: Vec<&str> = gl[0].items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, vec!["Chrono Trigger", "Tom & Jerry"]);
    assert_eq!(
        gl[0].items[1].rel_in_system.as_deref(),
        Some("Tom & Jerry (USA).sfc")
    );
    assert_eq!(gl[0].items[0].system_id.as_deref(), Some("snes"));

    let json = read("collections-v1.json", ImportFormat::Json).unwrap();
    assert_eq!(json.len(), 3);
    assert_eq!(json[0].name, "RPG pendientes");
    assert_eq!(json[1].system_key, Some(SystemKey::Favorites));
    assert_eq!(json[2].kind, CollectionKind::Smart);
    assert!(json[2]
        .rule_json
        .as_deref()
        .unwrap()
        .contains("missing-cover"));

    // The wrong format for a file is refused.
    assert!(matches!(
        read("custom-RPG.cfg", ImportFormat::Json),
        Err(CollectionError::ImportFormat(_))
    ));
    assert!(matches!(
        read("collections-v1.json", ImportFormat::Retroarch),
        Err(CollectionError::ImportFormat(_))
    ));
}

#[test]
fn lpl_zip_hash_path_matches_archive() {
    let f = fx();
    let lists = read("rpg.lpl", ImportFormat::Retroarch).unwrap();
    let m =
        f.db.match_items(&lists[0].items, &roots(&f), &SystemDb::builtin())
            .unwrap();
    assert_eq!(
        m[1].game_id.as_deref(),
        Some(id(&f, 0, "GBA/Zelda Pack.zip").as_str())
    );
    assert_eq!(m[1].method, Some(MatchMethod::Name));
    assert!(!m[1].ticked);
}

#[test]
fn match_order_id_hash_path_name() {
    let f = fx();
    let chrono = id(&f, 0, "SFC/Chrono Trigger (USA).sfc");
    let metroid = id(&f, 0, "GBA/Metroid Fusion (USA).gba");
    let abs = f.card.join("R/GBA/Metroid Fusion (USA).gba");
    let items = vec![
        ImportedItem {
            label: "x".into(),
            game_id: Some(chrono.clone()),
            crc32: Some("ffffffff".into()),
            ..ImportedItem::default()
        },
        ImportedItem {
            label: "x".into(),
            crc32: Some("2d206bf7".into()),
            size: Some(4_194_304),
            ..ImportedItem::default()
        },
        ImportedItem {
            label: "x".into(),
            path: Some(abs.to_string_lossy().into_owned()),
            ..ImportedItem::default()
        },
        ImportedItem {
            label: "Super Metroid (USA)".into(),
            system_id: Some("snes".into()),
            ..ImportedItem::default()
        },
        ImportedItem {
            label: "Nothing".into(),
            system_id: Some("snes".into()),
            ..ImportedItem::default()
        },
    ];
    let m =
        f.db.match_items(&items, &roots(&f), &SystemDb::builtin())
            .unwrap();
    assert_eq!(m[0].method, Some(MatchMethod::Id));
    assert_eq!(m[0].game_id.as_deref(), Some(chrono.as_str()));
    assert_eq!(m[1].method, Some(MatchMethod::Hash));
    assert_eq!(m[1].game_id.as_deref(), Some(chrono.as_str()));
    assert_eq!(m[2].method, Some(MatchMethod::Path));
    assert_eq!(m[2].game_id.as_deref(), Some(metroid.as_str()));
    assert_eq!(m[2].title.as_deref(), Some("Metroid Fusion (USA)"));
    assert_eq!(m[3].method, Some(MatchMethod::Name));
    assert_eq!(m[4].game_id, None);
    assert!(!m[4].ticked);
    // ES-DE lines match by system + path inside the system folder.
    let esde_list = read("custom-RPG.cfg", ImportFormat::Esde).unwrap();
    let m =
        f.db.match_items(&esde_list[0].items, &roots(&f), &SystemDb::builtin())
            .unwrap();
    assert_eq!(m[0].method, Some(MatchMethod::Path));
    assert_eq!(m[0].game_id.as_deref(), Some(chrono.as_str()));
    assert_eq!(m[1].game_id.as_deref(), Some(metroid.as_str()));
    assert_eq!(m[2].game_id, None);
}

#[test]
fn name_match_is_unticked() {
    let f = fx();
    let fav = read("content_favorites.lpl", ImportFormat::RetroarchFavorites).unwrap();
    let m =
        f.db.match_items(&fav[0].items, &roots(&f), &SystemDb::builtin())
            .unwrap();
    assert_eq!(m[0].method, Some(MatchMethod::Name));
    assert!(!m[0].ticked);
    assert!(m[0].game_id.is_some());
}

#[test]
fn ambiguous_name_left_unmatched() {
    let f = fx();
    let items = vec![ImportedItem {
        label: "Twin".into(),
        path: Some("/elsewhere/Twin.gba".into()),
        system_id: Some("gba".into()),
        ..ImportedItem::default()
    }];
    let m =
        f.db.match_items(&items, &roots(&f), &SystemDb::builtin())
            .unwrap();
    assert_eq!(m[0].game_id, None);
}

#[test]
fn free_name_suffixes() {
    let mut f = fx();
    assert_eq!(f.db.free_name("RPG").unwrap(), "RPG");
    f.db.create_collection(
        NewCollection {
            name: "RPG".into(),
            ..NewCollection::default()
        },
        1,
    )
    .unwrap();
    assert_eq!(f.db.free_name("rpg").unwrap(), "rpg (2)");
    f.db.create_collection(
        NewCollection {
            name: "RPG (2)".into(),
            ..NewCollection::default()
        },
        1,
    )
    .unwrap();
    assert_eq!(f.db.free_name("RPG").unwrap(), "RPG (3)");
    // A long name keeps the suffix inside 64 characters.
    let long = "é".repeat(64);
    f.db.create_collection(
        NewCollection {
            name: long.clone(),
            ..NewCollection::default()
        },
        1,
    )
    .unwrap();
    let free = f.db.free_name(&long).unwrap();
    assert_eq!(free.chars().count(), 64);
    assert!(free.ends_with(" (2)"));
}

#[test]
fn hostile_imports_are_refused_or_bounded() {
    let f = fx();
    let dir = f.tmp.path().join("hostile");
    std::fs::create_dir_all(&dir).unwrap();
    let systems = SystemDb::builtin();
    // 9 MiB.
    let big = dir.join("custom-Big.cfg");
    std::fs::write(&big, vec![b'a'; 9 * 1024 * 1024]).unwrap();
    assert!(matches!(
        read_import(&big, ImportFormat::Esde, &systems, &esde()),
        Err(CollectionError::ImportFormat(_))
    ));
    // Too many items.
    let many = dir.join("many.lpl");
    let items: Vec<String> = (0..=MAX_IMPORT_ITEMS)
        .map(|i| format!("{{\"path\":\"/x/{i}.gba\"}}"))
        .collect();
    std::fs::write(&many, format!("{{\"items\":[{}]}}", items.join(","))).unwrap();
    assert!(matches!(
        read_import(&many, ImportFormat::Retroarch, &systems, &esde()),
        Err(CollectionError::ImportFormat(_))
    ));
    // A 5 KiB path is dropped, a `../` path never resolves outside.
    let cfg = dir.join("custom-Odd.cfg");
    std::fs::write(
        &cfg,
        format!(
            "%ROMPATH%/snes/{}.sfc\n%ROMPATH%/snes/../../SFC/Chrono Trigger (USA).sfc\n",
            "x".repeat(5 * 1024)
        ),
    )
    .unwrap();
    let lists = read_import(&cfg, ImportFormat::Esde, &systems, &esde()).unwrap();
    assert_eq!(lists[0].skipped, 1);
    assert_eq!(lists[0].items.len(), 1);
    let m =
        f.db.match_items(&lists[0].items, &roots(&f), &systems)
            .unwrap();
    assert_ne!(m[0].method, Some(MatchMethod::Path));
    // An absolute path that climbs out of a location is not a path match.
    let sneaky = format!("{}/R/../R/SFC/Chrono Trigger (USA).sfc", f.card.display());
    let m =
        f.db.match_items(
            &[ImportedItem {
                label: "x".into(),
                path: Some(sneaky),
                ..ImportedItem::default()
            }],
            &roots(&f),
            &systems,
        )
        .unwrap();
    assert_ne!(m[0].method, Some(MatchMethod::Path));
    // Key files are refused by name, never opened.
    let keys = dir.join("prod.keys");
    std::fs::write(&keys, "{}").unwrap();
    assert!(matches!(
        read_import(&keys, ImportFormat::Json, &systems, &esde()),
        Err(CollectionError::ImportFormat(_))
    ));
    // A DOCTYPE in a gamelist is refused.
    let snes = dir.join("snes");
    std::fs::create_dir_all(&snes).unwrap();
    std::fs::write(
        snes.join("gamelist.xml"),
        "<!DOCTYPE x [<!ENTITY a \"b\">]><gameList/>",
    )
    .unwrap();
    assert!(matches!(
        read_import(
            &snes.join("gamelist.xml"),
            ImportFormat::EsdeFavorites,
            &systems,
            &esde()
        ),
        Err(CollectionError::ImportFormat(_))
    ));
    // A JSON path with `../` is kept as text but never matches by path.
    let json = read("collections-v1.json", ImportFormat::Json).unwrap();
    let m =
        f.db.match_items(&json[1].items, &roots(&f), &systems)
            .unwrap();
    assert_ne!(m[0].method, Some(MatchMethod::Path));
}
