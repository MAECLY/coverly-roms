//! A whole plan that needs an id its games do not carry (block 3.1,
//! tanda 2): the serial of a cartridge by its CRC, the GameTDB list that
//! completes a Wii U code, and the ids Wikidata knows.

mod common;

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::consoles::testing as con;
use coverly_core::credentials::{DevCredentials, Secret, SourceKeys};
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::library::snapshot;
use coverly_core::library::{ForbiddenDirs, LibraryDb};
use coverly_core::metadata::source::GameIdKind;
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::{Plan, PlanAction};
use coverly_core::profiles::Media;
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::systems::SystemDb;
use coverly_core::volumes::OsVolumeResolver;
use tempfile::TempDir;

const LAYOUT: &str = "esde";

struct Fx {
    lib: PathBuf,
    base: PathBuf,
    server: MockServer,
    cache: Cache,
    _tmp: TempDir,
}

impl Fx {
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        for d in ["card/ES-DE", "card/ROMs", "data", "cache"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        Fx {
            lib: base.join("card"),
            base,
            server: MockServer::start(),
            cache: Cache::in_memory().unwrap(),
            _tmp: tmp,
        }
    }

    fn rom(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.lib.join("ROMs").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn plan(&self, settings: FillSettings) -> Plan {
        let endpoints = Endpoints {
            libretro: self.server.base(),
            libretro_raw: self.server.base(),
            database: self.server.base(),
            steamgriddb: self.server.url("/sgdb"),
            screenscraper: self.server.url("/ss"),
            gametdb: self.server.base(),
            gametdb_art: self.server.url("/art"),
            wikidata: self.server.url("/w/api.php"),
            wikidata_sparql: self.server.url("/sparql"),
            x360db: self.server.base(),
        };
        let keys = SourceKeys {
            steamgriddb: Some(Secret::new("sk-test")),
            screenscraper_dev: DevCredentials::from_values(Some("dev"), Some("devpw")),
            ..SourceKeys::default()
        };
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        let env = FillEnv {
            cache: &self.cache,
            http: &http,
            endpoints: &endpoints,
            cache_dir: &self.base.join("cache"),
            data_dir: &self.base.join("data"),
            keys: &keys,
        };
        let profile = common::profile(LAYOUT);
        let db = SystemDb::builtin();
        let scan = scan_library(&self.lib, &profile, &db, &ScanOptions::default());
        let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
        env.plan(
            &self.lib,
            &profile,
            &db,
            &art,
            &settings,
            &NoProgress,
            &AtomicBool::new(false),
        )
    }

    fn asked(&self, prefix: &str) -> Vec<String> {
        self.server
            .requests()
            .into_iter()
            .map(|r| r.path)
            .filter(|p| p.starts_with(prefix))
            .collect()
    }
}

fn only(source: &str) -> FillSettings {
    FillSettings {
        sources: vec![source.into()],
        ..FillSettings::default()
    }
}

fn chosen(plan: &Plan) -> Vec<String> {
    plan.items
        .iter()
        .filter_map(|i| match &i.action {
            PlanAction::Auto { chosen, .. } | PlanAction::Review { chosen, .. } => {
                Some(chosen.url.clone())
            }
            PlanAction::None { .. } => None,
        })
        .collect()
}

const GBA: &str = "Nintendo - Game Boy Advance.dat";

/// A cartridge its DAT names by CRC and `metadat/serial` gives a serial.
fn cartridge(f: &Fx) {
    let rom = f.rom("gba/Some Cart.gba", b"0123456789");
    let crc = "A684C7C6";
    assert_eq!(rom.metadata().unwrap().len(), 10);
    f.server.serve_dat(
        &format!("metadat/no-intro/{GBA}"),
        &format!(
            "game (\n name \"Some Cart (Japan)\"\n rom ( name \"a.gba\" size 10 crc {crc} )\n)\n"
        ),
    );
    f.server.serve_dat(
        &format!("metadat/serial/{GBA}"),
        &format!("game (\n comment \"Some Cart (Japan)\"\n serial \"AGB-BJBJ-JPN\"\n rom ( crc {crc} )\n)\n"),
    );
}

#[test]
fn cartridge_serial_comes_from_metadat() {
    let f = Fx::new();
    cartridge(&f);
    f.rom("gba/Unknown.gba", b"not in any list");
    f.plan(only("screenscraper"));
    let asked = f.asked("/ss/jeuInfos.php");
    // By its hashes first; the server does not know them.
    assert!(
        asked.iter().any(|p| p.contains("&crc=A684C7C6")),
        "{asked:?}"
    );
    let by_serial: Vec<_> = asked.iter().filter(|p| p.contains("serialnum")).collect();
    assert_eq!(by_serial.len(), 1, "{asked:?}");
    assert!(
        by_serial[0].contains("serialnum=AGB%2DBJBJ%2DJPN")
            || by_serial[0].contains("serialnum=AGB-BJBJ-JPN"),
        "{by_serial:?}"
    );
    assert_eq!(f.asked("/metadat/serial/").len(), 1, "one list, asked once");
}

#[test]
fn no_serial_list_is_downloaded_when_no_source_takes_it() {
    let f = Fx::new();
    cartridge(&f);
    f.plan(only("libretro"));
    assert!(f.asked("/metadat/serial/").is_empty());
}

fn wiiu_list() -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("wiiutdb.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(
        b"<datafile><game name=\"K\"><id>ARKE01</id><type/><region>NTSC-U</region></game></datafile>",
    )
    .unwrap();
    z.finish().unwrap().into_inner()
}

fn wiiu(f: &Fx) {
    let game = f.lib.join("ROMs/wiiu/Kart");
    con::wiiu_folder(&game, "0005000010101C00", "WUP-P-ARKE", "Kart");
    // A dump that does not name its publisher: four characters are known.
    let meta = game.join("meta/meta.xml");
    let text = std::fs::read_to_string(&meta).unwrap();
    let without: String = text
        .lines()
        .filter(|l| !l.contains("company_code"))
        .collect();
    assert_ne!(without, text.lines().collect::<String>());
    std::fs::write(&meta, without).unwrap();
}

#[test]
fn a_wii_u_fill_downloads_the_list_its_codes_need() {
    let f = Fx::new();
    wiiu(&f);
    f.server.mock("/wiiutdb.zip", MockResponse::ok(wiiu_list()));
    for _ in 0..2 {
        let plan = f.plan(only("gametdb"));
        assert_eq!(plan.warnings, Vec::<String>::new());
        let urls = chosen(&plan);
        assert_eq!(urls.len(), 1, "{:?}", plan.items);
        assert!(urls[0].contains("/ARKE01."), "{urls:?}");
    }
    assert_eq!(f.asked("/wiiutdb").len(), 1, "one list, kept 30 days");
}

#[test]
fn a_list_that_does_not_come_is_said_and_asked_for_again_later() {
    let f = Fx::new();
    wiiu(&f);
    let plan = f.plan(only("gametdb"));
    assert_eq!(plan.warnings.len(), 1, "{:?}", plan.warnings);
    assert!(plan.warnings[0].contains("Wii U"), "{:?}", plan.warnings);
    assert!(plan.paused.is_none());
    // Once it is here the game is found: its empty answer was not kept.
    // (The next automatic download waits an hour, so by hand.)
    f.server.mock("/wiiutdb.zip", MockResponse::ok(wiiu_list()));
    let cfg = NetConfig::default();
    coverly_core::metadata::gametdb_store::GametdbStore::open(
        &f.base.join("cache"),
        &f.server.base(),
    )
    .unwrap()
    .ensure(&UreqHttp::new(&cfg), "wiiu", 1_800_000_000, true)
    .unwrap();
    assert_eq!(chosen(&f.plan(only("gametdb"))).len(), 1);
}

#[test]
fn a_disc_that_says_its_whole_code_needs_no_list() {
    let f = Fx::new();
    f.rom("wii/Game.iso", &con::gc_disc("RMGE01", true).head_bytes());
    let plan = f.plan(only("gametdb"));
    assert_eq!(chosen(&plan).len(), 1);
    assert!(f.asked("/wiitdb").is_empty());
}

#[test]
fn the_persons_no_id_on_steam_also_stops_the_one_of_wikidata() {
    let entity = std::fs::read_to_string(format!(
        "{}/tests/fixtures/wikidata/entity_Q108804165.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    // Wikidata knows only its Steam id.
    let mut entity: serde_json::Value = serde_json::from_str(&entity).unwrap();
    entity["entities"]["Q108804165"]["claims"]
        .as_object_mut()
        .unwrap()
        .remove("P12561")
        .unwrap();
    let entity = entity.to_string();
    for blocked in [false, true] {
        let f = Fx::new();
        f.rom(
            "ps4/Effie.pkg",
            &con::cnt_pkg("UP5642-CUSA16400_00-EFFIEUSA00000000", 0x1A, 0, &[]).bytes(),
        );
        let library_dir = f.base.join("app/library");
        let mut db = LibraryDb::open(&library_dir).unwrap();
        db.create_library(
            "Lib",
            LAYOUT,
            &[f.lib.join("ROMs")],
            &[LAYOUT.to_string()],
            &ForbiddenDirs::default(),
            &OsVolumeResolver,
        )
        .unwrap();
        let root = db.roots(&OsVolumeResolver).unwrap()[0].id.clone();
        let scanned = snapshot::scan_root(
            &f.lib.join("ROMs"),
            &common::profile(LAYOUT),
            &SystemDb::builtin(),
            &ScanOptions::default(),
        );
        snapshot::sync(&mut db, &root, &scanned, 100).unwrap();
        let ids = db.game_ids_by_path(&root).unwrap();
        let game = ids.values().next().expect("one game").0.clone();
        if blocked {
            db.set_user_ext_id(&game, GameIdKind::Steam, None, 2)
                .unwrap();
        }
        drop(db);
        const API: &str = "/w/api.php?format=json&maxlag=5&action=";
        f.server.mock_prefix(
            &format!("{API}query"),
            MockResponse::ok(r#"{"query":{"search":[{"ns":0,"title":"Q108804165"}]}}"#),
        );
        f.server.mock_prefix(
            &format!("{API}wbgetentities"),
            MockResponse::ok(entity.clone()),
        );
        f.plan(FillSettings {
            wikidata: true,
            library_dir: Some(library_dir),
            ..only("steamgriddb")
        });
        assert!(!f.asked("/w/api.php").is_empty());
        let by_steam = f.asked("/sgdb/games/steam/");
        assert_eq!(by_steam.is_empty(), blocked, "{by_steam:?}");
    }
}
