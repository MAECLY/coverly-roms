//! libretro `metadat/` on demand, by CRC or serial (tanda B spec B7):
//! cached like DATs, looked up without the network once cached.

use coverly_core::cache::Cache;
use coverly_core::identify::dat::{encode_path, DatStatus};
use coverly_core::metadata::libretro_meta::{
    cached_rows, cached_serial, metadat_path, parse_metadat, parse_serial_dat, serial_path,
    MetadatStore, METADAT_FIELDS,
};
use coverly_core::metadata::{FieldId, FieldValue, PartialDate, SourceId};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{
    Http, HttpRequest, HttpResponse, NetConfig, NetError, PoliteHttp, UreqHttp,
};
use coverly_core::systems::SystemDb;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/metadat")
            .join(name),
    )
    .unwrap()
}

fn http() -> PoliteHttp<UreqHttp> {
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    PoliteHttp::new(UreqHttp::new(&cfg), &cfg)
}

/// Fails the test on any request.
struct PanicHttp;
impl Http for PanicHttp {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
        panic!("unexpected request to {}", req.url);
    }
}

#[test]
fn parses_comment_and_crc() {
    let rows = parse_metadat(&fixture("genre-snes.dat")).unwrap();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0].crc32.as_deref(), Some("05FBB855"));
    assert_eq!(rows[0].value, "Sports");
    assert_eq!(rows[0].serial, None);
    let dev = parse_metadat(&fixture("developer-snes.dat")).unwrap();
    assert_eq!(dev[3].value, "PF.Magic");
}

#[test]
fn parses_serial_rows() {
    let rows = parse_metadat(&fixture("genre-snes.dat")).unwrap();
    let last = rows.last().unwrap();
    assert_eq!(last.serial.as_deref(), Some("SLUS-00001"));
    assert_eq!(last.crc32, None);
    assert_eq!(last.value, "Shoot'em Up");
    // `users` and `esrb_rating` keys (maxusers/, esrb/) read the same way.
    let users = parse_metadat(
        "game ( comment \"X\" users 2 rom ( crc 1 ) )\ngame ( comment \"Y\" esrb_rating \"E\" rom ( crc 2 ) )",
    )
    .unwrap();
    assert_eq!(users[0].value, "2");
    assert_eq!(users[0].crc32.as_deref(), Some("00000001"));
    assert_eq!(users[1].value, "E");
}

#[test]
fn paths_follow_the_libretro_name() {
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    assert_eq!(
        metadat_path("genre", snes).as_deref(),
        Some("metadat/genre/Nintendo - Super Nintendo Entertainment System.dat")
    );
    assert_eq!(METADAT_FIELDS.len(), 8);
}

fn seed(cache: &Cache, server: &MockServer) {
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    let genre = metadat_path("genre", snes).unwrap();
    let dev = metadat_path("developer", snes).unwrap();
    server.serve_dat(&genre, &fixture("genre-snes.dat"));
    server.serve_dat(&dev, &fixture("developer-snes.dat"));
    server.serve_dat(
        &metadat_path("releaseyear", snes).unwrap(),
        "game ( comment \"3 Ninjas Kick Back (USA)\" releaseyear \"1994\" rom ( crc F2EE11F9 ) )",
    );
    server.serve_dat(
        &metadat_path("releasemonth", snes).unwrap(),
        "game ( comment \"3 Ninjas Kick Back (USA)\" releasemonth \"11\" rom ( crc F2EE11F9 ) )",
    );
    server.serve_dat(
        &metadat_path("maxusers", snes).unwrap(),
        "game ( comment \"3 Ninjas Kick Back (USA)\" users 2 rom ( crc F2EE11F9 ) )",
    );
    server.serve_dat(
        &metadat_path("esrb", snes).unwrap(),
        "game ( comment \"3 Ninjas Kick Back (USA)\" esrb_rating \"E\" rom ( crc F2EE11F9 ) )",
    );
    server.serve_dat(
        &metadat_path("franchise", snes).unwrap(),
        "game ( comment \"3 Ninjas Kick Back (USA)\" franchise \"3 Ninjas\" rom ( crc F2EE11F9 ) )",
    );
    // publisher/ answers 404.
    let http = http();
    let store = MetadatStore::new(&http, cache, server.base());
    let rows = store.fetch_rows(snes, Some("f2ee11f9"), &[], 9).unwrap();
    assert!(!rows.is_empty());
}

#[test]
fn cached_rows_by_crc_make_no_request() {
    let server = MockServer::start();
    let cache = Cache::in_memory().unwrap();
    seed(&cache, &server);
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    let _no_net = PanicHttp;
    let rows = cached_rows(&cache, snes, Some("F2EE11F9"), &[], 9);
    assert!(rows
        .iter()
        .all(|r| r.source == SourceId::Libretro && r.fetched_at == 9));
    let get = |f: FieldId, q: &str| {
        rows.iter()
            .find(|r| r.field == f && r.qualifier == q)
            .and_then(|r| r.value.clone())
    };
    assert_eq!(
        get(FieldId::Genres, ""),
        Some(FieldValue::List {
            items: vec!["Platform".into()]
        })
    );
    assert_eq!(
        get(FieldId::Developer, ""),
        Some(FieldValue::List {
            items: vec!["Malibu Games".into()]
        })
    );
    assert_eq!(
        get(FieldId::Players, ""),
        Some(FieldValue::Players { min: 1, max: 2 })
    );
    assert_eq!(
        get(FieldId::AgeRating, "esrb"),
        Some(FieldValue::Text { text: "E".into() })
    );
    assert_eq!(
        get(FieldId::Series, ""),
        Some(FieldValue::Series {
            name: "3 Ninjas".into(),
            number: None
        })
    );
    assert_eq!(get(FieldId::Publisher, ""), None);
    // Serial lookup, normalised.
    let by_serial = cached_rows(&cache, snes, None, &["slus_000.01".into()], 9);
    assert_eq!(by_serial.len(), 1);
    assert_eq!(by_serial[0].field, FieldId::Genres);
    // Nothing for an unknown CRC; nothing for a system with no libretro name.
    assert!(cached_rows(&cache, snes, Some("00000000"), &[], 9).is_empty());
}

#[test]
fn year_and_month_join_into_one_date() {
    let server = MockServer::start();
    let cache = Cache::in_memory().unwrap();
    seed(&cache, &server);
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    let rows = cached_rows(&cache, snes, Some("F2EE11F9"), &[], 9);
    let dates: Vec<_> = rows
        .iter()
        .filter(|r| r.field == FieldId::ReleaseDate)
        .collect();
    assert_eq!(dates.len(), 1);
    assert_eq!(dates[0].qualifier, "");
    assert_eq!(
        dates[0].value,
        Some(FieldValue::Date {
            date: PartialDate::parse("1994-11").unwrap()
        })
    );
}

#[test]
fn missing_file_is_remembered() {
    let server = MockServer::start();
    let cache = Cache::in_memory().unwrap();
    seed(&cache, &server);
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    let publisher = metadat_path("publisher", snes).unwrap();
    let hits = server.hits(&format!("/{}", encode_path(&publisher)));
    assert_eq!(hits, 1);
    // A new store (another process) inside the TTL: no second request.
    let http = http();
    let store = MetadatStore::new(&http, &cache, server.base());
    assert_eq!(store.ensure(&publisher).unwrap(), DatStatus::Missing);
    store.fetch_rows(snes, Some("F2EE11F9"), &[], 10).unwrap();
    for field in METADAT_FIELDS {
        let path = metadat_path(field, snes).unwrap();
        assert_eq!(
            server.hits(&format!("/{}", encode_path(&path))),
            1,
            "{field}"
        );
    }
}

#[test]
fn a_hostile_value_is_dropped() {
    let server = MockServer::start();
    let systems = SystemDb::builtin();
    let snes = systems.get("snes").unwrap();
    server.mock(
        &format!("/{}", encode_path(&metadat_path("maxusers", snes).unwrap())),
        MockResponse::ok(b"game ( comment \"Z\" users 0 rom ( crc 00000009 ) )".to_vec()),
    );
    server.serve_dat(
        &metadat_path("releaseyear", snes).unwrap(),
        "game ( comment \"Z\" releaseyear \"0003\" rom ( crc 00000009 ) )",
    );
    let cache = Cache::in_memory().unwrap();
    let http = http();
    let store = MetadatStore::new(&http, &cache, server.base());
    let rows = store.fetch_rows(snes, Some("00000009"), &[], 1).unwrap();
    assert!(rows.is_empty(), "{rows:?}");
}

const SERIALS: &str = "clrmamepro ( name \"GBA\" )\ngame ( comment \"x\" serial \"AGB-BJBJ-JPN\" rom ( crc CAF2E99F ) )\n";

#[test]
fn serial_dat_maps_crc_to_serial() {
    let rows = parse_serial_dat(SERIALS).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].crc32.as_deref(), Some("CAF2E99F"));
    assert_eq!(rows[0].value, "AGB-BJBJ-JPN");
}

#[test]
fn hostile_serial_dat_is_bounded() {
    assert!(parse_serial_dat("game ( serial \"A\" rom ( crc 1 )").is_err());
    let long = format!(
        "game ( serial \"{}\" rom ( crc CAF2E99F ) )",
        "A".repeat(1 << 20)
    );
    assert_eq!(parse_serial_dat(&long).unwrap(), Vec::new());
    assert_eq!(
        parse_serial_dat("game ( serial \"\u{e9}\u{4e2d}\" rom ( crc CAF2E99F ) )").unwrap(),
        Vec::new()
    );
}

#[test]
fn the_serial_of_a_crc_is_downloaded_once() {
    let server = MockServer::start();
    let db = SystemDb::builtin();
    let gba = db.get("gba").unwrap();
    let path = serial_path(gba).unwrap();
    server.serve_dat(&path, SERIALS);
    let cache = Cache::in_memory().unwrap();
    let http = http();
    let store = MetadatStore::new(&http, &cache, server.base());
    assert_eq!(cached_serial(&cache, gba, "caf2e99f"), None);
    assert_eq!(
        store.serial_of(gba, "caf2e99f").unwrap().as_deref(),
        Some("AGB-BJBJ-JPN")
    );
    assert_eq!(store.serial_of(gba, "00000000").unwrap(), None);
    assert_eq!(server.requests().len(), 1);
    assert_eq!(
        cached_serial(&cache, gba, "CAF2E99F").as_deref(),
        Some("AGB-BJBJ-JPN")
    );
}

/// A file already here is not dropped because one request answers 404.
#[test]
fn a_404_never_replaces_a_file_already_here() {
    let (server, cache) = (MockServer::start(), Cache::in_memory().unwrap());
    seed(&cache, &server);
    let systems = SystemDb::builtin();
    let genre = metadat_path("genre", systems.get("snes").unwrap()).unwrap();
    server.mock(
        &format!("/{}", encode_path(&genre)),
        MockResponse::status(404),
    );
    let http = http();
    let stale = MetadatStore::new(&http, &cache, server.base()).with_ttl_secs(0);
    assert_eq!(stale.ensure(&genre).unwrap(), DatStatus::Stale);
    let fresh = MetadatStore::new(&http, &cache, server.base());
    assert_ne!(fresh.ensure(&genre).unwrap(), DatStatus::Missing);
}
