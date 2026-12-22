//! Sheet rows from the data Coverly already has, and the gather that puts
//! them together (tanda B spec B4, B5, B8, §6.3).

use coverly_core::cache::Cache;
use coverly_core::identify::dat::parse_clrmamepro;
use coverly_core::metadata::gametdb::{lookup_gametdb, rows_from_dat_meta, sheet_dat};
use coverly_core::metadata::{FieldId, FieldRow, FieldValue, PartialDate, SourceId};

fn fixture_dat(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/dat")
            .join(name),
    )
    .unwrap()
}

/// Three 3DS games as the GameTDB DAT at libretro-database master
/// (2026-12-19) writes them; two share a serial on purpose.
const DAT_3DS: &str = r#"clrmamepro ( name "Nintendo - Nintendo 3DS" )
game (
	name "100% Pascal Sensei: Kanpeki Paint Bombers (Japan)"
	serial "BP4J"
	publisher "Konami"
	releaseyear 2017
	releasemonth 7
	releaseday 13
	users 1
	region "Japan"
	language "Japanese"
	rom ( name "100% Pascal Sensei: Kanpeki Paint Bombers (Japan).3ds" size 536870912 crc 7D831164 serial "BP4J" )
)
game (
	name "Shared Serial (Europe)"
	serial "SHRP"
	publisher "B Publisher"
	region "Europe"
	rom ( name "b.3ds" size 1 crc 00000002 serial "SHRP" )
)
game (
	name "Another Shared (Europe)"
	serial "SHRP"
	publisher "A Publisher"
	region "Europe"
	rom ( name "a.3ds" size 1 crc 00000003 serial "SHRP" )
)
"#;

fn value(rows: &[FieldRow], field: FieldId, q: &str) -> Option<FieldValue> {
    rows.iter()
        .find(|r| r.field == field && r.qualifier == q)
        .and_then(|r| r.value.clone())
}

fn list(items: &[&str]) -> FieldValue {
    FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    }
}

#[test]
fn rows_from_meta_maps_every_field() {
    let games = parse_clrmamepro(&fixture_dat("gametdb-wiiu-meta.dat")).unwrap();
    let g = games
        .iter()
        .find(|g| g.name == "007 Legends (Europe)")
        .unwrap();
    let rows = rows_from_dat_meta(&g.meta, 50);
    assert!(rows
        .iter()
        .all(|r| r.source == SourceId::Gametdb && r.fetched_at == 50));
    assert_eq!(
        value(&rows, FieldId::Developer, ""),
        Some(list(&["Eurocom"]))
    );
    assert_eq!(
        value(&rows, FieldId::Publisher, ""),
        Some(list(&["Activision"]))
    );
    assert_eq!(
        value(&rows, FieldId::ReleaseDate, "eu"),
        Some(FieldValue::Date {
            date: PartialDate::parse("2012-12-21").unwrap()
        })
    );
    assert_eq!(
        value(&rows, FieldId::Players, ""),
        Some(FieldValue::Players { min: 1, max: 4 })
    );
    assert_eq!(
        value(&rows, FieldId::AgeRating, "pegi"),
        Some(FieldValue::Text { text: "16".into() })
    );
    assert_eq!(value(&rows, FieldId::Genres, ""), Some(list(&["Action"])));
    assert_eq!(
        value(&rows, FieldId::Language, ""),
        Some(list(&["en", "fr", "de"]))
    );
    assert_eq!(value(&rows, FieldId::Region, ""), Some(list(&["europe"])));
    assert!(matches!(
        value(&rows, FieldId::Description, "en"),
        Some(FieldValue::Text { text }) if text.starts_with("James Bond")
    ));

    // The hostile game keeps only what fits; unknown languages and empty
    // genre parts are dropped.
    let h = games
        .iter()
        .find(|g| g.name == "Hostile Game (Europe)")
        .unwrap();
    let rows = rows_from_dat_meta(&h.meta, 50);
    assert_eq!(value(&rows, FieldId::Language, ""), Some(list(&["en"])));
    assert_eq!(
        value(&rows, FieldId::Genres, ""),
        Some(list(&["Action", "Puzzle"]))
    );
    assert_eq!(value(&rows, FieldId::Players, ""), None);
    assert_eq!(value(&rows, FieldId::ReleaseDate, "eu"), None);
}

#[test]
fn serial_lookup_finds_3ds_game() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("3ds").unwrap();
    cache
        .replace_dat_games(dat, &parse_clrmamepro(DAT_3DS).unwrap())
        .unwrap();
    let (game, meta) = lookup_gametdb(&cache, "3ds", None, &["bp4j".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "100% Pascal Sensei: Kanpeki Paint Bombers (Japan)");
    assert_eq!(meta.publisher.as_deref(), Some("Konami"));
    let rows = rows_from_dat_meta(&meta, 1);
    assert!(value(&rows, FieldId::ReleaseDate, "jp").is_some());
    assert!(lookup_gametdb(&cache, "3ds", None, &["ZZZZ".into()])
        .unwrap()
        .is_none());
    assert!(lookup_gametdb(&cache, "snes", None, &["BP4J".into()])
        .unwrap()
        .is_none());
}

#[test]
fn canonical_wins_over_serial_tie() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("3ds").unwrap();
    cache
        .replace_dat_games(dat, &parse_clrmamepro(DAT_3DS).unwrap())
        .unwrap();
    // Without a canonical name: first by name.
    let (game, _) = lookup_gametdb(&cache, "3ds", None, &["SHRP".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "Another Shared (Europe)");
    // The identity's name wins the tie.
    let (game, meta) = lookup_gametdb(
        &cache,
        "3ds",
        Some("Shared Serial (Europe)"),
        &["SHRP".into()],
    )
    .unwrap()
    .unwrap();
    assert_eq!(game, "Shared Serial (Europe)");
    assert_eq!(meta.publisher.as_deref(), Some("B Publisher"));
}

#[test]
fn wii_id6_finds_its_game_by_id4_too() {
    let cache = Cache::in_memory().unwrap();
    let dat = sheet_dat("wiiu").unwrap();
    cache
        .replace_dat_games(
            dat,
            &parse_clrmamepro(&fixture_dat("gametdb-wiiu-meta.dat")).unwrap(),
        )
        .unwrap();
    let (game, _) = lookup_gametdb(&cache, "wiiu", None, &["ASVE52".into()])
        .unwrap()
        .unwrap();
    assert_eq!(game, "007 Legends (USA)");
}

mod titledb {
    use coverly_core::catalog::CatalogTitle;
    use coverly_core::consoles::TitleSource;
    use coverly_core::metadata::titledb::rows_from_catalog;
    use coverly_core::metadata::{FieldId, FieldValue, PartialDate, SourceId};

    fn zelda(source: TitleSource) -> CatalogTitle {
        CatalogTitle {
            name: "The Legend of Zelda: Breath of the Wild".into(),
            publisher: Some("Nintendo".into()),
            release: Some("2017-03-03".into()),
            region: Some("US".into()),
            source,
        }
    }

    #[test]
    fn catalog_title_maps_to_rows() {
        let rows = rows_from_catalog(&zelda(TitleSource::Titledb), 7);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.source == SourceId::Titledb));
        assert_eq!(rows[0].field, FieldId::Title);
        assert_eq!(
            rows[1].value,
            Some(FieldValue::List {
                items: vec!["Nintendo".into()]
            })
        );
        assert_eq!(rows[2].field, FieldId::ReleaseDate);
        assert_eq!(rows[2].qualifier, "us");
        assert_eq!(
            rows[2].value,
            Some(FieldValue::Date {
                date: PartialDate::parse("2017-03-03").unwrap()
            })
        );
    }

    #[test]
    fn nlib_entries_and_bad_dates_are_not_titledb_rows() {
        assert!(rows_from_catalog(&zelda(TitleSource::Nlib), 7).is_empty());
        let mut t = zelda(TitleSource::Titledb);
        t.release = Some("20170303".into());
        t.region = Some("GB".into());
        let rows = rows_from_catalog(&t, 7);
        assert_eq!(rows.len(), 2);
    }
}

mod gather {
    use super::*;
    use coverly_core::library::LibraryDb;
    use coverly_core::metadata::gather::{
        gather_offline, gather_online, store_gathered, GameKeys, GatherEnv, Gathered,
    };
    use coverly_core::metadata::libretro_meta::metadat_path;
    use coverly_core::metadata::{GameIdKind, SourceNote};
    use coverly_core::net::testing::MockServer;
    use coverly_core::net::{
        Http, HttpRequest, HttpResponse, NetConfig, NetError, PoliteHttp, UreqHttp,
    };
    use coverly_core::systems::SystemDb;

    struct PanicHttp;
    impl Http for PanicHttp {
        fn get(&self, req: &HttpRequest) -> Result<HttpResponse, NetError> {
            panic!("unexpected request to {}", req.url);
        }
    }

    fn metadat(name: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/metadat")
                .join(name),
        )
        .unwrap()
    }

    fn keys_3ds() -> GameKeys {
        GameKeys {
            system_id: "3ds".into(),
            canonical: None,
            serials: vec!["BP4J".into()],
            file_name: "Pascal.3ds".into(),
            file_title: "100% Pascal Sensei".into(),
            regions: vec![coverly_core::identify::names::Region::Japan],
            ..GameKeys::default()
        }
    }

    fn keys_snes() -> GameKeys {
        GameKeys {
            system_id: "snes".into(),
            canonical: Some("3 Ninjas Kick Back (USA)".into()),
            crc32: Some("f2ee11f9".into()),
            file_name: "3 Ninjas Kick Back (USA).sfc".into(),
            file_title: "3 Ninjas Kick Back".into(),
            ..GameKeys::default()
        }
    }

    fn env<'a>(
        http: &'a dyn Http,
        cache: &'a Cache,
        systems: &'a SystemDb,
        base: &'a str,
        offline: bool,
    ) -> GatherEnv<'a> {
        GatherEnv {
            http,
            cache,
            systems,
            catalog: None,
            database_base: base,
            screenscraper: None,
            igdb: None,
            gametdb: None,
            wikidata: None,
            x360db: None,
            offline,
        }
    }

    fn rows_of(g: &Gathered, s: SourceId) -> Vec<FieldRow> {
        g.by_source
            .iter()
            .find(|(x, _)| *x == s)
            .map(|(_, r)| r.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_refresh_brings_the_serial_of_a_cartridge() {
        use coverly_core::identify::hash::HashOutcome;
        use coverly_core::metadata::gather::add_cartridge_serial;

        let server = MockServer::start();
        let name = "Nintendo - Super Nintendo Entertainment System.dat";
        server.serve_dat(
            &format!("metadat/serial/{name}"),
            "game ( comment \"x\" serial \"SNS-3N-USA\" rom ( crc F2EE11F9 ) )\n",
        );
        let cache = Cache::in_memory().unwrap();
        let systems = SystemDb::builtin();
        let mut keys = GameKeys {
            hash: Some(HashOutcome::ZipEntry {
                crc32: "f2ee11f9".into(),
                size: 1024,
                inner_name: "a.sfc".into(),
                payload_sha1: None,
            }),
            ..keys_snes()
        };
        add_cartridge_serial(&mut keys, &systems, &cache, None);
        assert!(keys.serials.is_empty(), "opening a sheet asks nothing");
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        let base = server.base();
        gather_online(&keys, &env(&http, &cache, &systems, &base, false), 5);
        add_cartridge_serial(&mut keys, &systems, &cache, None);
        assert_eq!(keys.serials, ["SNS-3N-USA"]);
    }

    #[test]
    fn gather_offline_makes_no_request() {
        let cache = Cache::in_memory().unwrap();
        cache
            .replace_dat_games(
                sheet_dat("3ds").unwrap(),
                &parse_clrmamepro(DAT_3DS).unwrap(),
            )
            .unwrap();
        let systems = SystemDb::builtin();
        let g = gather_offline(&keys_3ds(), &systems, &cache, None, None, 3);
        assert_eq!(
            value(&rows_of(&g, SourceId::Gametdb), FieldId::Publisher, ""),
            Some(list(&["Konami"]))
        );
        assert_eq!(
            value(&rows_of(&g, SourceId::Scan), FieldId::Region, ""),
            Some(list(&["japan"]))
        );
        // The online gather with the offline switch: no request either,
        // and the network sources say why.
        let g = gather_online(
            &keys_3ds(),
            &env(&PanicHttp, &cache, &systems, "http://127.0.0.1:9/x", true),
            3,
        );
        assert!(!rows_of(&g, SourceId::Gametdb).is_empty());
        assert_eq!(g.notes[&SourceId::Screenscraper], SourceNote::Off);
        assert_eq!(g.notes[&SourceId::Igdb], SourceNote::Off);
    }

    #[test]
    fn online_fetches_sheet_dats_and_metadat_once() {
        let server = MockServer::start();
        let systems = SystemDb::builtin();
        let snes = systems.get("snes").unwrap();
        server.serve_dat(
            &metadat_path("genre", snes).unwrap(),
            &metadat("genre-snes.dat"),
        );
        server.serve_dat(
            &metadat_path("developer", snes).unwrap(),
            &metadat("developer-snes.dat"),
        );
        let cfg = NetConfig {
            retries: 0,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
        let cache = Cache::in_memory().unwrap();
        let base = server.base();
        let e = env(&http, &cache, &systems, &base, false);
        let g = gather_online(&keys_snes(), &e, 5);
        let libretro = rows_of(&g, SourceId::Libretro);
        assert!(value(&libretro, FieldId::Genres, "").is_some(), "{g:?}");
        assert_eq!(g.notes[&SourceId::Libretro], SourceNote::Ok);
        assert_eq!(
            value(&rows_of(&g, SourceId::Nointro), FieldId::Title, ""),
            Some(FieldValue::Text {
                text: "3 Ninjas Kick Back".into()
            })
        );
        let asked = server.requests().len();
        assert_eq!(asked, 8, "one request per metadat field");
        let again = gather_online(&keys_snes(), &e, 6);
        assert_eq!(server.requests().len(), asked, "cached the second time");
        assert_eq!(rows_of(&again, SourceId::Libretro), {
            let mut r = libretro.clone();
            for x in &mut r {
                x.fetched_at = 6;
            }
            r
        });
    }

    #[test]
    fn notes_say_off_not_found_ok() {
        let cache = Cache::in_memory().unwrap();
        let systems = SystemDb::builtin();
        // Nothing cached: GameTDB has nothing to say yet (not «not found»
        // rows that would wipe stored ones).
        let g = gather_offline(&keys_3ds(), &systems, &cache, None, None, 1);
        assert_eq!(g.notes[&SourceId::Gametdb], SourceNote::NotFound);
        assert!(g.by_source.iter().all(|(s, _)| *s != SourceId::Gametdb));
        assert_eq!(g.notes[&SourceId::Scan], SourceNote::Ok);
        let g = gather_online(
            &keys_3ds(),
            &env(&PanicHttp, &cache, &systems, "x", true),
            1,
        );
        assert_eq!(g.notes[&SourceId::Igdb], SourceNote::Off);
    }

    #[test]
    fn store_gathered_keeps_user_rows_and_drops_igdb_values() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = LibraryDb::open(dir.path()).unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO libraries VALUES ('lib', 'B', 'coverly-library', 1, 1);
                 INSERT INTO roots (id, library_id, position, volume_id, volume_weak, rel_path, last_path, added_at)
                   VALUES ('r1', 'lib', 0, 'vol', 0, 'ROMS', '/x', 1);
                 INSERT INTO games (id, root_id, system_id, title, rel_path, kind, first_seen_at, last_seen_at, missing_since)
                   VALUES ('g1', 'r1', '3ds', 'Pascal', '3DS/Pascal.3ds', 'base', 1, 1, NULL);",
            )
            .unwrap();
        db.set_user_field("g1", FieldId::Publisher, "", Some(list(&["Mine"])), 2)
            .unwrap();
        let mut g = Gathered::default();
        g.by_source.push((
            SourceId::Gametdb,
            vec![FieldRow::new(
                FieldId::Publisher,
                "",
                SourceId::Gametdb,
                list(&["Konami"]),
                3,
            )],
        ));
        g.by_source.push((
            SourceId::Igdb,
            vec![FieldRow::new(
                FieldId::Rating,
                "",
                SourceId::Igdb,
                FieldValue::Score { score: 80 },
                3,
            )],
        ));
        g.live = vec![FieldRow::new(
            FieldId::Rating,
            "",
            SourceId::Igdb,
            FieldValue::Score { score: 80 },
            3,
        )];
        g.ext_ids
            .push((SourceId::Igdb, vec![(GameIdKind::Igdb, "1121".into())]));
        g.notes.insert(SourceId::Igdb, SourceNote::Ok);
        store_gathered(&mut db, "g1", &g, 3, true).unwrap();
        let rows = db.game_fields("g1").unwrap();
        assert!(rows.iter().all(|r| r.source != SourceId::Igdb), "{rows:?}");
        assert!(rows
            .iter()
            .any(|r| r.source == SourceId::User && r.value == Some(list(&["Mine"]))));
        assert!(rows.iter().any(|r| r.source == SourceId::Gametdb));
        let ids = db.ext_ids("g1").unwrap();
        assert!(ids
            .iter()
            .any(|i| i.kind == GameIdKind::Igdb && i.value.as_deref() == Some("1121")));
        let st = db.sheet_state("g1").unwrap();
        assert_eq!((st.gathered_at, st.refreshed_at), (Some(3), Some(3)));
        assert_eq!(st.notes[&SourceId::Igdb], SourceNote::Ok);
    }
}
