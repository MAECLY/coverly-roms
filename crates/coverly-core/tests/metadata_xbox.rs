//! Xbox 360 facts by title id from x360db (sources tanda 2 N16): text
//! only, one small file per game, nothing sent while off.

use coverly_core::cache::Cache;
use coverly_core::metadata::gather::{gather_online, GameKeys, GatherEnv, Gathered};
use coverly_core::metadata::x360db::X360dbSource;
use coverly_core::metadata::{FieldId, FieldValue, SourceId, SourceNote};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::systems::SystemDb;

/// The live answer's shape (checked once on 2026-12-22), with synthetic
/// values.
const INFO: &str = include_str!("fixtures/x360db/info.json");
const PATH: &str = "/titles/4D5307E6/info.json";

struct Fx {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
}

impl Fx {
    fn new() -> Fx {
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let server = MockServer::start();
        server.mock(PATH, MockResponse::ok(INFO.as_bytes().to_vec()));
        Fx {
            server,
            http: PoliteHttp::new(UreqHttp::new(&cfg), &cfg),
            cache: Cache::in_memory().unwrap(),
        }
    }

    fn source(&self) -> X360dbSource<'_> {
        X360dbSource::new(&self.http, &self.cache, &self.server.base())
    }

    fn asked(&self) -> Vec<String> {
        let all = self.server.requests().into_iter().map(|r| r.path);
        all.filter(|p| p.starts_with("/titles/")).collect()
    }

    fn gather(&self, on: bool, system: &str) -> Gathered {
        let source = self.source();
        let env = GatherEnv {
            http: &self.http,
            cache: &self.cache,
            systems: &SystemDb::builtin(),
            catalog: None,
            database_base: &self.server.url("/db"),
            screenscraper: None,
            igdb: None,
            gametdb: None,
            wikidata: None,
            x360db: on.then_some(&source),
            offline: false,
        };
        let keys = GameKeys {
            system_id: system.into(),
            title_id: Some("4d5307e6".into()),
            ..GameKeys::default()
        };
        gather_online(&keys, &env, 9)
    }
}

#[test]
fn title_id_gives_name_people_and_genres() {
    let f = Fx::new();
    let g = f.gather(true, "xbox360");
    assert_eq!(g.notes[&SourceId::X360db], SourceNote::Ok);
    let rows = &g
        .by_source
        .iter()
        .find(|(s, _)| *s == SourceId::X360db)
        .unwrap()
        .1;
    let of = |field| {
        rows.iter()
            .find(|r| r.field == field)
            .unwrap()
            .value
            .clone()
    };
    let list = |items: &[&str]| {
        Some(FieldValue::List {
            items: items.iter().map(|s| s.to_string()).collect(),
        })
    };
    assert_eq!(
        of(FieldId::Title),
        Some(FieldValue::Text {
            text: "Test Ring: Third Edition".into()
        })
    );
    assert_eq!(of(FieldId::Developer), list(&["Example Studios"]));
    assert_eq!(of(FieldId::Publisher), list(&["Example Publisher"]));
    assert_eq!(
        of(FieldId::Genres),
        list(&["Shooter", "Action & Adventure"])
    );
    // The shop's date, description and artwork are never kept.
    assert_eq!(rows.len(), 4);
    let kept = serde_json::to_string(&f.source().find("4D5307E6").unwrap()).unwrap();
    for never in ["Never kept", "download", "2010"] {
        assert!(!kept.contains(never), "{kept}");
    }
    assert_eq!(f.asked(), [PATH], "asked once, then from the cache");
}

#[test]
fn a_title_id_of_another_shape_sends_nothing() {
    let f = Fx::new();
    for bad in [
        "",
        "4D5307",
        "4D5307E6/..",
        "4D5307EG",
        "../../..",
        "４D5307E",
    ] {
        assert_eq!(f.source().find(bad).unwrap(), None, "{bad}");
    }
    assert!(f.asked().is_empty());
}

#[test]
fn not_there_is_remembered_and_nonsense_is_not() {
    let f = Fx::new();
    let missing = "/titles/FFFFFFFF/info.json";
    f.server.mock(missing, MockResponse::status(404));
    assert_eq!(f.source().find("FFFFFFFF").unwrap(), None);
    assert_eq!(f.source().find("FFFFFFFF").unwrap(), None);
    assert_eq!(f.asked(), [missing]);
    f.server.mock(PATH, MockResponse::ok(b"<html>".to_vec()));
    assert!(f.source().find("4D5307E6").is_err());
    f.server
        .mock(PATH, MockResponse::ok(vec![b' '; 300 * 1024]));
    assert!(f.source().find("4D5307E6").is_err(), "too large");
    f.server
        .mock(PATH, MockResponse::ok(INFO.as_bytes().to_vec()));
    assert!(f.source().find("4D5307E6").unwrap().is_some());
}

#[test]
fn off_or_another_console_sends_nothing() {
    let f = Fx::new();
    let off = f.gather(false, "xbox360");
    assert_eq!(off.notes[&SourceId::X360db], SourceNote::Off);
    let other = f.gather(true, "wii");
    assert_eq!(other.notes[&SourceId::X360db], SourceNote::NotFound);
    assert!(f.asked().is_empty());
}
