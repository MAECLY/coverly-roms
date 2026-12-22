//! GameTDB's own lists on disk: when they are asked for, what a failure
//! keeps, and which game an id finds.

use std::io::{Cursor, Write};
use std::time::Duration;

use coverly_core::cache::Cache;
use coverly_core::identify::dat::parse_clrmamepro;
use coverly_core::identify::title_ids::TitleIds;
use coverly_core::metadata::gametdb::sheet_dat;
use coverly_core::metadata::gametdb_store::{
    GametdbLists, GametdbStore, StoreStatus, GAMETDB_FILE, LIST_TIMEOUT,
};
use coverly_core::metadata::gametdb_xml::GametdbError;
use coverly_core::metadata::gather::{gather_offline, gather_online, GameKeys, GatherEnv};
use coverly_core::metadata::{FieldId, FieldValue, SourceId, SourceNote};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{Limiter, NetConfig, PoliteHttp, UreqHttp};
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

const DAY: i64 = 24 * 60 * 60;
const NOW: i64 = 1_800_000_000;

fn zip_of(fixture: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/gametdb")
        .join(fixture);
    zip_text(&std::fs::read_to_string(path).unwrap())
}

fn zip_text(text: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("list.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(text.as_bytes()).unwrap();
    z.finish().unwrap().into_inner()
}

struct Fx {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    dir: TempDir,
}

impl Fx {
    fn new() -> Fx {
        let cfg = NetConfig {
            retries: 0,
            min_interval: Duration::ZERO,
            ..NetConfig::default()
        };
        Fx {
            server: MockServer::start(),
            http: PoliteHttp::new(UreqHttp::new(&cfg), &cfg),
            dir: TempDir::new().unwrap(),
        }
    }

    fn store(&self) -> GametdbStore {
        GametdbStore::with(
            self.dir.path(),
            &self.server.base(),
            Limiter::new(1, Duration::ZERO),
        )
        .unwrap()
    }

    fn serve(&self, db: &str, zip: Vec<u8>) {
        self.server
            .mock(&format!("/{db}.zip"), MockResponse::ok(zip));
    }
}

fn ids(serial: &str) -> TitleIds {
    TitleIds {
        serials: vec![serial.into()],
        ..TitleIds::default()
    }
}

#[test]
fn fresh_list_is_not_downloaded_again() {
    let f = Fx::new();
    f.serve("wiitdb", zip_of("wii.xml"));
    let s = f.store();
    assert_eq!(
        s.ensure(&f.http, "wii", NOW, false).unwrap(),
        StoreStatus::Updated(3)
    );
    // GameCube is in the same list.
    assert_eq!(
        s.ensure(&f.http, "gamecube", NOW + 29 * DAY, false)
            .unwrap(),
        StoreStatus::Fresh
    );
    assert_eq!(f.server.requests().len(), 1);
    assert_eq!(
        s.ensure(&f.http, "wii", NOW + 31 * DAY, false).unwrap(),
        StoreStatus::Updated(3)
    );
    assert_eq!(f.server.requests().len(), 2);
    assert_eq!(s.lookup("gamecube", &ids("GTGJ01")).unwrap().id, "GTGJ01");
}

#[test]
fn a_list_that_has_not_changed_keeps_its_rows() {
    let f = Fx::new();
    f.server.mock_seq(
        "/wiitdb.zip",
        vec![
            MockResponse::ok(zip_of("wii.xml")).header("ETag", "\"a\""),
            MockResponse::status(304),
        ],
    );
    let s = f.store();
    s.ensure(&f.http, "wii", NOW, false).unwrap();
    assert_eq!(
        s.ensure(&f.http, "wii", NOW + 31 * DAY, false).unwrap(),
        StoreStatus::NotModified
    );
    assert_eq!(
        f.server.requests()[1].header("If-None-Match"),
        Some("\"a\"")
    );
    assert!(s.lookup("wii", &ids("RTKE01")).is_some());
}

#[test]
fn failed_import_keeps_the_old_rows() {
    let f = Fx::new();
    let cut = {
        let mut z = zip_of("wii.xml");
        z.truncate(z.len() / 2);
        z
    };
    let half = zip_text("<datafile><game><id>RTKE01</id></game><game><id>RT");
    let empty = zip_text("<datafile></datafile>");
    f.server.mock_seq(
        "/wiitdb.zip",
        [zip_of("wii.xml"), cut, half, empty]
            .into_iter()
            .map(MockResponse::ok)
            .chain([MockResponse::status(404)])
            .collect(),
    );
    let s = f.store();
    s.ensure(&f.http, "wii", NOW, false).unwrap();
    for _ in 0..4 {
        assert!(s.ensure(&f.http, "wii", NOW + 31 * DAY, true).is_err());
        assert_eq!(
            s.lookup("wii", &ids("RTKE01")).unwrap().names[0].1,
            "Test Karts & Friends"
        );
        assert_eq!(s.status().unwrap()[0].rows, 3);
    }
    // Not asked again for every game of a refresh.
    let asked = f.server.requests().len();
    assert_eq!(
        s.ensure(&f.http, "wii", NOW + 31 * DAY + 60, false)
            .unwrap(),
        StoreStatus::Waiting
    );
    assert_eq!(f.server.requests().len(), asked);
}

#[test]
fn wiiu_serial_falls_back_to_id4() {
    let f = Fx::new();
    f.serve(
        "wiiutdb",
        zip_text(
            "<datafile><game><id>ARDE01</id></game><game><id>ARXE01</id></game><game><id>ARXE52</id></game></datafile>",
        ),
    );
    let s = f.store();
    s.ensure(&f.http, "wiiu", NOW, false).unwrap();
    // `WUP-P-ARDE` is read as `ARDE`.
    assert_eq!(s.lookup("wiiu", &ids("ARDE")).unwrap().id, "ARDE01");
    assert_eq!(s.lookup("wiiu", &ids("ARXE")), None, "two makers: no guess");
    assert_eq!(s.lookup("wiiu", &ids("ARD")), None);
}

#[test]
fn ps3_serial_drops_its_dash() {
    let f = Fx::new();
    f.serve("ps3tdb", zip_of("ps3.xml"));
    f.serve("3dstdb", zip_of("3ds.xml"));
    let s = f.store();
    s.ensure(&f.http, "ps3", NOW, false).unwrap();
    s.ensure(&f.http, "3ds", NOW, false).unwrap();
    assert_eq!(s.lookup("ps3", &ids("BLUS-99901")).unwrap().id, "BLUS99901");
    assert_eq!(s.lookup("3ds", &ids("CTR-P-ATPE")).unwrap().id, "ATPE");
    // Another console's list never answers.
    assert_eq!(s.lookup("wii", &ids("ATPE")), None);
    assert_eq!(s.lookup("snes", &ids("ATPE")), None);
}

#[test]
fn a_damaged_store_is_made_again_and_remove_empties_it() {
    let f = Fx::new();
    std::fs::write(f.dir.path().join(GAMETDB_FILE), b"garbage, not a database").unwrap();
    let s = f.store();
    f.serve("ps3tdb", zip_of("ps3.xml"));
    f.serve("wiitdb", zip_of("wii.xml"));
    s.ensure(&f.http, "ps3", NOW, false).unwrap();
    s.ensure(&f.http, "wii", NOW, false).unwrap();
    s.remove(Some("ps3")).unwrap();
    let left: Vec<String> = s.status().unwrap().into_iter().map(|l| l.db).collect();
    assert_eq!(left, ["wiitdb"]);
    s.remove(None).unwrap();
    assert!(s.status().unwrap().is_empty());
}

// ---- The sheet ----------------------------------------------------------

const DAT_3DS: &str = r#"clrmamepro ( name "3DS" )
game (
	name "Test Pocket (USA)"
	serial "CTR-P-ATPE"
	publisher "Someone Else"
	comment "A test."
	rom ( name "x.3ds" size 1 crc 00000001 serial "CTR-P-ATPE" )
)
"#;

fn keys() -> GameKeys {
    GameKeys {
        system_id: "3ds".into(),
        serials: vec!["CTR-P-ATPE".into()],
        file_name: "pocket.3ds".into(),
        file_title: "pocket".into(),
        ..GameKeys::default()
    }
}

fn publisher(g: &coverly_core::metadata::gather::Gathered) -> Option<FieldValue> {
    g.by_source
        .iter()
        .find(|(s, _)| *s == SourceId::Gametdb)?
        .1
        .iter()
        .find(|r| r.field == FieldId::Publisher)?
        .value
        .clone()
}

fn one(s: &str) -> Option<FieldValue> {
    Some(FieldValue::List {
        items: vec![s.into()],
    })
}

#[test]
fn native_rows_win_over_the_libretro_dat() {
    let f = Fx::new();
    f.serve("3dstdb", zip_of("3ds.xml"));
    f.server.serve_dat(sheet_dat("3ds").unwrap(), DAT_3DS);
    let cache = Cache::in_memory().unwrap();
    let systems = SystemDb::builtin();
    let store = f.store();
    let base = f.server.base();
    let env = |gametdb| GatherEnv {
        http: &f.http,
        cache: &cache,
        systems: &systems,
        catalog: None,
        database_base: &base,
        screenscraper: None,
        igdb: None,
        gametdb,
        wikidata: None,
        x360db: None,
        offline: false,
    };
    // Off: the list is never asked for.
    let g = gather_online(&keys(), &env(None), NOW);
    assert_eq!(publisher(&g), one("Someone Else"));
    assert_eq!(f.server.hits("/3dstdb.zip"), 0);
    // On: GameTDB's own values.
    let lists = GametdbLists {
        store: &store,
        http: &f.http,
    };
    let g = gather_online(&keys(), &env(Some(lists)), NOW);
    assert_eq!(publisher(&g), one("Example Games"));
    assert_eq!(f.server.hits("/3dstdb.zip"), 1);
    // Opening the sheet later keeps them, without a request.
    let asked = f.server.requests().len();
    let g = gather_offline(&keys(), &systems, &cache, None, Some(&store), NOW + DAY);
    assert_eq!(publisher(&g), one("Example Games"));
    assert_eq!(f.server.requests().len(), asked);
}

#[test]
fn a_failed_list_leaves_the_libretro_rows_and_a_note() {
    let f = Fx::new();
    let cache = Cache::in_memory().unwrap();
    let systems = SystemDb::builtin();
    let store = f.store();
    let base = f.server.base();
    let env = GatherEnv {
        http: &f.http,
        cache: &cache,
        systems: &systems,
        catalog: None,
        database_base: &base,
        screenscraper: None,
        igdb: None,
        gametdb: Some(GametdbLists {
            store: &store,
            http: &f.http,
        }),
        wikidata: None,
        x360db: None,
        offline: false,
    };
    // Neither the list nor the DAT is there: nothing is replaced.
    let g = gather_online(&keys(), &env, NOW);
    assert!(g.by_source.iter().all(|(s, _)| *s != SourceId::Gametdb));
    assert_eq!(g.notes[&SourceId::Gametdb], SourceNote::Error);
    cache
        .replace_dat_games(
            sheet_dat("3ds").unwrap(),
            &parse_clrmamepro(DAT_3DS).unwrap(),
        )
        .unwrap();
    let g = gather_online(&keys(), &env, NOW + 2 * DAY);
    assert_eq!(publisher(&g), one("Someone Else"));
}

/// A client as the app has it: three repeats after a failure.
fn eager() -> PoliteHttp<UreqHttp> {
    let cfg = NetConfig {
        retries: 3,
        min_interval: Duration::ZERO,
        backoff_base: Duration::ZERO,
        ..NetConfig::default()
    };
    PoliteHttp::new(UreqHttp::new(&cfg), &cfg)
}

#[test]
fn a_failing_server_is_asked_once_and_not_again_for_an_hour() {
    let f = Fx::new();
    f.server.mock("/wiitdb.zip", MockResponse::status(503));
    let s = f.store();
    assert!(s.ensure(&eager(), "wii", NOW, false).is_err());
    assert_eq!(
        f.server.requests().len(),
        1,
        "a repeat would skip the queue"
    );
    assert_eq!(
        s.ensure(&eager(), "wii", NOW + 60, false).unwrap(),
        StoreStatus::Waiting
    );
    assert_eq!(f.server.requests().len(), 1);
}

#[test]
fn a_stopped_list_is_asked_for_again_at_once() {
    let f = Fx::new();
    f.serve("wiitdb", zip_of("wii.xml"));
    let s = f.store();
    let stopped = s.ensure_unless(&f.http, "wii", NOW, false, LIST_TIMEOUT, &|| true);
    assert!(matches!(stopped, Err(GametdbError::Stopped)));
    assert!(f.server.requests().is_empty());
    // Stopped once the answer is on its way: no failure to wait an hour for.
    let looks = std::cell::Cell::new(0);
    let later = || {
        looks.set(looks.get() + 1);
        looks.get() > 2
    };
    let stopped = s.ensure_unless(&f.http, "wii", NOW, false, LIST_TIMEOUT, &later);
    assert!(matches!(stopped, Err(GametdbError::Stopped)), "{stopped:?}");
    assert_eq!(
        s.ensure(&f.http, "wii", NOW, false).unwrap(),
        StoreStatus::Updated(3)
    );
}
