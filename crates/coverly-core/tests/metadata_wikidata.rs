//! The Wikidata bridge: what is asked, what is never sent, and what an
//! answer gives. The fixtures are trimmed real answers (CC0, 2026-12-22).

mod common;

use std::time::Duration;

use coverly_core::cache::Cache;
use coverly_core::consoles::TitleKind;
use coverly_core::metadata::gather::{gather_online, known_ids, GameKeys, GatherEnv};
use coverly_core::metadata::store::ExtIdRow;
use coverly_core::metadata::wikidata::{WikidataAsk, WikidataConfig, WikidataSource, SPARQL_FROM};
use coverly_core::metadata::{FieldId, FieldValue, GameIdKind, SourceId, SourceNote};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp, USER_AGENT};
use coverly_core::sources::SourceError;
use coverly_core::systems::SystemDb;

const ZELDA: &str = "01007EF00011E000";
const EFFIE: &str = "UP5642-CUSA16400_00-EFFIEUSA00000000";

struct Fx {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/wikidata/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn search_answer(qids: &[&str]) -> String {
    let hits: Vec<_> = qids
        .iter()
        .map(|q| serde_json::json!({ "ns": 0, "title": q }))
        .collect();
    serde_json::json!({ "query": { "search": hits } }).to_string()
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
            cache: Cache::in_memory().unwrap(),
        }
    }

    fn config(&self) -> WikidataConfig {
        WikidataConfig {
            api: self.server.url("/w/api.php"),
            sparql: self.server.url("/sparql"),
            min_interval: Duration::ZERO,
            ..WikidataConfig::default()
        }
    }

    fn source(&self) -> WikidataSource<'_> {
        WikidataSource::new(&self.http, &self.cache, self.config())
    }

    /// Answers the searches with `qids` and the entities with `entity`.
    fn serve(&self, qids: &[&str], entity: &str) {
        const API: &str = "/w/api.php?format=json&maxlag=5&action=";
        self.server.mock_prefix(
            &format!("{API}query"),
            MockResponse::ok(search_answer(qids)),
        );
        for q in qids {
            self.server.mock_prefix(
                &format!("{API}wbgetentities&ids={q}&props=labels%7Cclaims"),
                MockResponse::ok(entity.to_string()),
            );
        }
        self.server.mock_prefix(
            &format!("{API}wbgetentities&ids=Q1239326"),
            MockResponse::ok(fixture("labels.json")),
        );
    }

    fn asked(&self) -> Vec<String> {
        self.server
            .requests()
            .into_iter()
            .map(|r| {
                percent_encoding::percent_decode_str(&r.path)
                    .decode_utf8_lossy()
                    .into_owned()
            })
            .collect()
    }
}

fn ask(system: &str, id: &str, kind: TitleKind) -> WikidataAsk {
    WikidataAsk {
        system: system.into(),
        id: id.into(),
        kind,
    }
}

#[test]
fn switch_id_gives_steamgriddb_and_steam_ids() {
    let f = Fx::new();
    f.serve(&["Q17185964"], &fixture("entity_Q17185964.json"));
    let g = f
        .source()
        .find(&ask("switch", ZELDA, TitleKind::Base))
        .unwrap()
        .unwrap();
    assert_eq!(g.qid, "Q17185964");
    assert!(g.ids.contains(&(GameIdKind::Steamgriddb, "35744".into())));
    assert!(g.ids.contains(&(GameIdKind::Wikidata, "Q17185964".into())));
    assert_eq!(
        g.igdb_slug.as_deref(),
        Some("the-legend-of-zelda-breath-of-the-wild")
    );
    assert_eq!(g.publisher, ["Nintendo"]);
    assert_eq!(g.developer.len(), 2);
    let rows = g.rows("es", 7);
    let title = rows.iter().find(|r| r.field == FieldId::Title).unwrap();
    // No Spanish label in the answer: the English one.
    assert_eq!(
        title.value,
        Some(FieldValue::Text {
            text: "The Legend of Zelda: Breath of the Wild".into()
        })
    );
    assert!(rows.iter().any(|r| r.field == FieldId::ReleaseDate));

    // An update is asked for by its game, and is already known.
    let before = f.asked().len();
    let update = f
        .source()
        .find(&ask("switch", "01007ef00011e800", TitleKind::Update))
        .unwrap();
    assert_eq!(update, Some(g));
    assert_eq!(f.asked().len(), before);
}

#[test]
fn ps4_content_id_tries_the_three_store_properties() {
    let f = Fx::new();
    f.serve(&["Q108804165"], &fixture("entity_Q108804165.json"));
    let g = f
        .source()
        .find(&ask("ps4", EFFIE, TitleKind::Base))
        .unwrap()
        .unwrap();
    assert!(g.ids.contains(&(GameIdKind::Steam, "975950".into())));
    assert!(g.ids.contains(&(GameIdKind::Store, "9PJGP19CPS8K".into())));
    assert!(f.asked()[0].contains(&format!(
        "srsearch=haswbstatement:P5944={EFFIE}|P5971={EFFIE}|P5999={EFFIE}"
    )));
    assert_eq!(g.date, None, "a date per platform is not this copy's date");
}

#[test]
fn answer_and_nothing_are_cached_30_days() {
    let f = Fx::new();
    f.serve(&[], "{}");
    for _ in 0..2 {
        let g = f
            .source()
            .find(&ask("switch", ZELDA, TitleKind::Base))
            .unwrap();
        assert_eq!(g, None);
    }
    assert_eq!(f.asked().len(), 1);
    assert_eq!(WikidataConfig::default().ttl_secs, 30 * 24 * 60 * 60);
    let cfg = WikidataConfig {
        ttl_secs: 0,
        ..f.config()
    };
    WikidataSource::new(&f.http, &f.cache, cfg)
        .find(&ask("switch", ZELDA, TitleKind::Base))
        .unwrap();
    assert_eq!(f.asked().len(), 2);
}

#[test]
fn two_items_for_one_id_take_nothing() {
    let f = Fx::new();
    let one: serde_json::Value = serde_json::from_str(&fixture("entity_Q17185964.json")).unwrap();
    let mut both = one.clone();
    both["entities"]["Q99"] = one["entities"]["Q17185964"].clone();
    f.server.mock_prefix(
        "/w/api.php?format=json&maxlag=5&action=query",
        MockResponse::ok(search_answer(&["Q17185964", "Q99"])),
    );
    f.server.mock_prefix(
        "/w/api.php?format=json&maxlag=5&action=wbgetentities",
        MockResponse::ok(both.to_string()),
    );
    let g = f
        .source()
        .find(&ask("switch", ZELDA, TitleKind::Base))
        .unwrap();
    assert_eq!(g, None);
}

#[test]
fn ps3_dlc_and_odd_ids_are_never_sent() {
    let f = Fx::new();
    let long = "A".repeat(41);
    let asks = [
        ask(
            "ps3",
            "UP0001-BLUS30443_00-SOMEDLC000000000",
            TitleKind::Dlc,
        ),
        ask("ps3", "UP0001-BLUS30443_00-X", TitleKind::Unknown),
        ask("ps4", "A|B", TitleKind::Base),
        ask("ps4", "A\"B", TitleKind::Base),
        ask("ps4", "", TitleKind::Base),
        ask("ps4", &long, TitleKind::Base),
        ask("switch", "01007EF00011E00", TitleKind::Base),
        ask("switch", "01007EF00011E00Z", TitleKind::Base),
        ask("snes", "ABCD", TitleKind::Base),
    ];
    let found = f.source().find_many(&asks);
    assert!(found.games.is_empty() && found.failed.is_none());
    assert!(f.asked().is_empty());
}

fn many(n: usize) -> Vec<WikidataAsk> {
    (0..n)
        .map(|i| {
            ask(
                "switch",
                &format!("{:016X}", 0x0100_0000_0000_0000u64 + (i as u64) * 0x2000),
                TitleKind::Base,
            )
        })
        .collect()
}

#[test]
fn few_ids_are_searched_together() {
    let f = Fx::new();
    f.serve(&[], "{}");
    assert!(f.source().find_many(&many(20)).failed.is_none());
    let asked = f.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(
        asked
            .iter()
            .map(|a| a.matches("P11072=").count())
            .sum::<usize>(),
        20
    );
}

#[test]
fn many_ids_use_sparql_in_batches_of_100() {
    let f = Fx::new();
    f.server.mock_prefix(
        "/sparql?",
        MockResponse::ok(r#"{"results":{"bindings":[]}}"#.to_string()),
    );
    let found = f.source().find_many(&many(SPARQL_FROM + 200));
    assert!(found.failed.is_none());
    let asked = f.asked();
    assert_eq!(asked.len(), 3);
    assert!(asked.iter().all(|a| a.starts_with("/sparql?format=json")));
    assert_eq!(asked[0].matches("\"01").count(), 100);
}

#[test]
fn maxlag_waits_then_gives_up() {
    let lag = || {
        MockResponse::ok(r#"{"error":{"code":"maxlag","info":"lagged"}}"#.to_string())
            .header("Retry-After", "0")
    };
    let f = Fx::new();
    let path = "/w/api.php?format=json&maxlag=5&action=query*";
    f.server
        .mock_seq(path, vec![lag(), MockResponse::ok(search_answer(&[]))]);
    let q = ask("switch", ZELDA, TitleKind::Base);
    assert_eq!(f.source().find(&q).unwrap(), None);
    assert_eq!(f.asked().len(), 2);

    let f = Fx::new();
    f.server.mock_seq(path, vec![lag()]);
    let src = f.source();
    assert!(matches!(src.find(&q), Err(SourceError::Net(_))));
    assert_eq!(f.asked().len(), 3);
    // It rests for the rest of the run.
    assert!(src.find(&q).is_err());
    assert_eq!(f.asked().len(), 3);
}

#[test]
fn hostile_answers_give_nothing() {
    for body in [
        "not json",
        "[]",
        r#"{"query":{"search":[{"title":"Q1|Q2"},{"title":7},{}]}}"#,
        r#"{"query":{"search":{"title":"Q1"}}}"#,
    ] {
        let f = Fx::new();
        f.server
            .mock_prefix("/w/api.php", MockResponse::ok(body.to_string()));
        let r = f.source().find(&ask("switch", ZELDA, TitleKind::Base));
        assert!(matches!(r, Ok(None) | Err(SourceError::BadResponse { .. })));
        assert_eq!(f.asked().len(), 1, "{body}");
    }
}

#[test]
fn agent_names_the_project_only_here() {
    let f = Fx::new();
    f.serve(&[], "{}");
    f.source()
        .find(&ask("switch", ZELDA, TitleKind::Base))
        .unwrap();
    let agent = |n: usize| {
        f.server.requests()[n]
            .header("User-Agent")
            .unwrap()
            .to_string()
    };
    assert_eq!(
        agent(0),
        format!("{USER_AGENT} (https://github.com/MAECLY/coverly-roms)")
    );
    use coverly_core::net::{Http, HttpRequest};
    let _ = f.http.get(&HttpRequest::get(f.server.url("/other")));
    assert_eq!(agent(1), USER_AGENT);
}

fn gather(f: &Fx, w: Option<&WikidataSource>) -> coverly_core::metadata::gather::Gathered {
    let systems = SystemDb::builtin();
    let env = GatherEnv {
        http: &f.http,
        cache: &f.cache,
        systems: &systems,
        catalog: None,
        database_base: &f.server.url("/db"),
        screenscraper: None,
        igdb: None,
        gametdb: None,
        wikidata: w,
        x360db: None,
        offline: false,
    };
    let keys = GameKeys {
        system_id: "switch".into(),
        title_id: Some(ZELDA.into()),
        title_kind: TitleKind::Base,
        file_title: "Zelda".into(),
        ..GameKeys::default()
    };
    gather_online(&keys, &env, 9)
}

#[test]
fn a_refresh_takes_its_rows_and_off_sends_nothing() {
    let f = Fx::new();
    f.serve(&["Q17185964"], &fixture("entity_Q17185964.json"));
    let off = gather(&f, None);
    assert_eq!(off.notes[&SourceId::Wikidata], SourceNote::Off);
    assert!(!f.asked().iter().any(|a| a.starts_with("/w/")));

    let src = f.source();
    let on = gather(&f, Some(&src));
    assert_eq!(on.notes[&SourceId::Wikidata], SourceNote::Ok);
    assert!(on.by_source.iter().any(|(s, _)| *s == SourceId::Wikidata));
    assert!(on.ext_ids.iter().any(|(s, _)| *s == SourceId::Wikidata));
}

#[test]
fn the_persons_id_beats_wikidata() {
    let row = |source, value: &str| ExtIdRow {
        kind: GameIdKind::Steamgriddb,
        source,
        value: Some(value.into()),
        updated_at: 1,
    };
    let (ids, _) = known_ids(&[row(SourceId::Wikidata, "35744"), row(SourceId::User, "1")]);
    assert_eq!(ids, [(GameIdKind::Steamgriddb, "1".into())]);
}

/// A fill with a key: the game is asked for by its id, never searched.
#[test]
fn a_fill_asks_steamgriddb_by_the_bridged_id() {
    use coverly_core::credentials::{Secret, SourceKeys};
    use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
    use coverly_core::profiles::Media;
    use coverly_core::progress::NoProgress;
    use coverly_core::scan::{scan_library, ScanOptions};

    let f = Fx::new();
    f.serve(&["Q17185964"], &fixture("entity_Q17185964.json"));
    let lib = tempfile::TempDir::new().unwrap();
    let nsp = coverly_core::consoles::testing::nsp(&[
        ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.nca", &[0x55; 64]),
        (
            &format!("{}0000000000000005.tik", ZELDA.to_lowercase()),
            &[0; 64],
        ),
    ]);
    coverly_core::consoles::testing::put_file(lib.path(), "ROMs/switch/Zelda.nsp", &nsp.bytes());
    let dirs = tempfile::TempDir::new().unwrap();
    let keys = SourceKeys {
        steamgriddb: Some(Secret::new("k".to_string())),
        ..SourceKeys::default()
    };
    let endpoints = Endpoints {
        libretro: f.server.url("/lr"),
        libretro_raw: f.server.url("/lr"),
        database: f.server.url("/db"),
        steamgriddb: f.server.url("/sgdb"),
        wikidata: f.server.url("/w/api.php"),
        wikidata_sparql: f.server.url("/sparql"),
        ..Endpoints::default()
    };
    let env = FillEnv {
        cache: &f.cache,
        http: &f.http,
        endpoints: &endpoints,
        cache_dir: dirs.path(),
        data_dir: dirs.path(),
        keys: &keys,
    };
    let profile = common::profile("esde");
    let db = SystemDb::builtin();
    let scan = scan_library(lib.path(), &profile, &db, &ScanOptions::default());
    let art = coverly_core::art::resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let plan = |wikidata: bool| {
        env.plan(
            lib.path(),
            &profile,
            &db,
            &art,
            &FillSettings {
                sources: vec!["steamgriddb".into()],
                match_method: coverly_core::identify::MatchMethod::NameOnly,
                wikidata,
                ..FillSettings::default()
            },
            &NoProgress,
            &std::sync::atomic::AtomicBool::new(false),
        )
    };
    plan(false);
    assert!(!f.asked().iter().any(|a| a.starts_with("/w/")));
    plan(true);
    let asked = f.asked();
    assert!(asked.iter().any(|a| a.starts_with("/w/")), "{asked:?}");
    assert!(
        asked
            .iter()
            .any(|a| a.starts_with("/sgdb/grids/game/35744")),
        "{asked:?}"
    );
}

#[test]
fn an_answer_serves_both_languages_of_the_app() {
    let f = Fx::new();
    let mut v: serde_json::Value = serde_json::from_str(&fixture("entity_Q17185964.json")).unwrap();
    v["entities"]["Q17185964"]["labels"]["es"] =
        serde_json::json!({ "language": "es", "value": "Un título" });
    f.serve(&["Q17185964"], &v.to_string());
    let q = ask("switch", ZELDA, TitleKind::Base);
    // Asked first by a fill, which has no language.
    f.source().find(&q).unwrap().unwrap();
    assert!(f.asked().iter().any(|p| p.contains("languages=es|en")));
    let before = f.asked().len();
    let g = f.source().find(&q).unwrap().unwrap();
    assert_eq!(f.asked().len(), before);
    let title = |lang: &str| {
        let rows = g.rows(lang, 7);
        let row = rows.iter().find(|r| r.field == FieldId::Title).unwrap();
        row.value.clone()
    };
    assert_eq!(
        title("es"),
        Some(FieldValue::Text {
            text: "Un título".into()
        })
    );
    assert_ne!(title("en"), title("es"));
}

#[test]
fn an_edition_that_is_not_the_preferred_one_is_found_too() {
    let mut v: serde_json::Value =
        serde_json::from_str(&fixture("entity_Q108804165.json")).unwrap();
    let id = |value: &str, rank: &str| {
        serde_json::json!({
            "rank": rank,
            "mainsnak": { "datavalue": { "value": value, "type": "string" } }
        })
    };
    v["entities"]["Q108804165"]["claims"]["P5944"] = serde_json::json!([
        id("UP0000-CUSA00002_00-0000000000000000", "preferred"),
        id("UP0000-CUSA00001_00-0000000000000000", "normal"),
        id("UP0000-CUSA00003_00-0000000000000000", "deprecated"),
    ]);
    for (n, found) in [(1, true), (2, true), (3, false)] {
        let f = Fx::new();
        f.serve(&["Q108804165"], &v.to_string());
        let q = ask(
            "ps4",
            &format!("UP0000-CUSA0000{n}_00-0000000000000000"),
            TitleKind::Base,
        );
        assert_eq!(f.source().find(&q).unwrap().is_some(), found, "{n}");
    }
}

#[test]
fn a_failure_keeps_what_was_known_and_never_shows_the_ids_asked() {
    let f = Fx::new();
    f.serve(&["Q17185964"], &fixture("entity_Q17185964.json"));
    let zelda = ask("switch", ZELDA, TitleKind::Base);
    f.source().find(&zelda).unwrap().unwrap();
    f.server.mock_prefix("/sparql?", MockResponse::status(503));
    let mut asks = many(SPARQL_FROM + 1);
    asks.push(zelda.clone());
    let found = f.source().find_many(&asks);
    assert_eq!(found.games.keys().collect::<Vec<_>>(), [ZELDA]);
    let said = found.failed.unwrap().to_string();
    assert!(said.contains("503") && said.contains("/sparql"), "{said}");
    assert!(!said.contains('?') && !said.contains("0100"), "{said}");
}
