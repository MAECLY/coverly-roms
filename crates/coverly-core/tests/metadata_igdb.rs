//! IGDB, the opt-in sheet source (tanda B B10). Synthetic fixtures (see
//! `fixtures/igdb/README.md`); no live requests.

use std::time::Duration;

use coverly_core::cache::Cache;
use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore, Secret, SourceKeys};
use coverly_core::metadata::igdb::{IgdbConfig, IgdbSource};
use coverly_core::metadata::{FieldId, FieldValue, GameIdKind, SourceId, SourceNote};
use coverly_core::net::testing::{MockResponse, MockServer};
use coverly_core::net::{NetConfig, NetError, PoliteHttp, UreqHttp};
use coverly_core::settings::Settings;
use coverly_core::sources::{KeyCheck, SourceError};
use coverly_core::systems::SystemDb;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/igdb/");
fn fixture(n: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}{n}")).unwrap()
}
fn json(n: &str) -> MockResponse {
    MockResponse::ok(fixture(n)).header("Content-Type", "application/json")
}

const ID: &str = "client-id-xyz";
const SECRET: &str = "very-secret-value";

struct W {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
    cfg: IgdbConfig,
}

fn w() -> W {
    let server = MockServer::start();
    let net = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    let cfg = IgdbConfig {
        base: server.url("/v4"),
        token_url: server.url("/oauth2/token"),
        min_interval: Duration::from_millis(1),
        ..IgdbConfig::default()
    };
    W {
        http: PoliteHttp::new(UreqHttp::new(&net), &net),
        cache: Cache::in_memory().unwrap(),
        server,
        cfg,
    }
}

fn source(w: &W) -> IgdbSource<'_> {
    IgdbSource::with_config(
        &w.http,
        &w.cache,
        Secret::new(ID),
        Secret::new(SECRET),
        w.cfg.clone(),
    )
}

fn gba() -> coverly_core::systems::System {
    SystemDb::builtin().get("gba").unwrap().clone()
}

fn count(w: &W, path: &str) -> usize {
    w.server
        .requests()
        .iter()
        .filter(|r| r.path == path)
        .count()
}

#[test]
fn token_is_requested_once_and_reused() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock("/v4/games", json("games_search.json"));
    let src = source(&w);
    src.find(&gba(), "Golden Sun", &[]).unwrap().unwrap();
    src.find(&gba(), "Golden Sun (USA, Europe)", &[]).unwrap();
    assert_eq!(count(&w, "/oauth2/token"), 1);
    assert_eq!(count(&w, "/v4/games"), 2);
    let reqs = w.server.requests();
    let token = reqs.iter().find(|r| r.path == "/oauth2/token").unwrap();
    assert_eq!(token.method, "POST");
    let body = String::from_utf8(token.body.clone()).unwrap();
    assert!(body.contains("grant_type=client_credentials"), "{body}");
    let game = reqs.iter().find(|r| r.path == "/v4/games").unwrap();
    assert_eq!(game.method, "POST");
    let header = |name: &str| {
        game.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    assert_eq!(header("client-id").as_deref(), Some(ID));
    assert_eq!(
        header("authorization").as_deref(),
        Some("Bearer tok-abc123")
    );
}

#[test]
fn search_matches_exact_title_on_platform_only() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock("/v4/games", json("games_search.json"));
    let src = source(&w);
    let g = src.find(&gba(), "golden sun", &[]).unwrap().unwrap();
    assert_eq!(g.id, 1121);
    assert!(g.fields.iter().all(|r| r.source == SourceId::Igdb));
    let get = |f: FieldId, q: &str| {
        g.fields
            .iter()
            .find(|r| r.field == f && r.qualifier == q)
            .and_then(|r| r.value.clone())
    };
    assert_eq!(
        get(FieldId::Developer, ""),
        Some(FieldValue::List {
            items: vec!["Camelot Software Planning".into()]
        })
    );
    assert_eq!(
        get(FieldId::Publisher, ""),
        Some(FieldValue::List {
            items: vec!["Nintendo".into()]
        })
    );
    assert_eq!(
        get(FieldId::Rating, ""),
        Some(FieldValue::Score { score: 85 })
    );
    assert!(
        matches!(get(FieldId::ReleaseDate, "wor"), Some(FieldValue::Date { date }) if date.to_string() == "2001-08-01")
    );
    assert_eq!(
        get(FieldId::AgeRating, "pegi"),
        Some(FieldValue::Text { text: "7".into() })
    );
    let body = String::from_utf8(
        w.server
            .requests()
            .iter()
            .find(|r| r.path == "/v4/games")
            .unwrap()
            .body
            .clone(),
    )
    .unwrap();
    assert!(body.starts_with("search \"golden sun\";"), "{body}");
    assert!(body.contains("where platforms = (24);"), "{body}");
    // Only the sequel matches the words: no game.
    assert!(src
        .find(&gba(), "Golden Sun The Lost", &[])
        .unwrap()
        .is_none());
    // A system IGDB does not list sends nothing.
    let before = w.server.requests().len();
    let db = SystemDb::builtin();
    assert!(src
        .find(db.get("pico8").unwrap(), "Golden Sun", &[])
        .unwrap()
        .is_none());
    assert_eq!(w.server.requests().len(), before);
}

#[test]
fn steam_external_id_becomes_ext_id() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server
        .mock("/v4/external_games", json("external_steam.json"));
    w.server.mock("/v4/games", json("games_by_id.json"));
    let src = source(&w);
    let g = src
        .find(&gba(), "x", &[(GameIdKind::Steam, "400000".into())])
        .unwrap()
        .unwrap();
    assert_eq!(
        g.ext_ids,
        vec![
            (GameIdKind::Igdb, "1121".to_string()),
            (GameIdKind::Steam, "400000".to_string())
        ]
    );
    let bodies: Vec<String> = w
        .server
        .requests()
        .iter()
        .filter(|r| r.path.starts_with("/v4/"))
        .map(|r| String::from_utf8(r.body.clone()).unwrap())
        .collect();
    assert!(bodies[0].contains("where uid = \"400000\""), "{bodies:?}");
    assert!(bodies[1].contains("where id = 1121;"), "{bodies:?}");
    // A known IGDB id asks for it directly.
    let g = src
        .find(&gba(), "x", &[(GameIdKind::Igdb, "1121".into())])
        .unwrap()
        .unwrap();
    assert_eq!(g.id, 1121);
}

#[test]
fn unauthorised_retries_once_then_notes_error() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock("/v4/games", MockResponse::status(401));
    let src = source(&w);
    let e = src.find(&gba(), "Golden Sun", &[]).unwrap_err();
    assert!(matches!(e, SourceError::Auth { status: 401, .. }), "{e:?}");
    assert_eq!(SourceNote::of_error(&e), SourceNote::Error);
    assert_eq!(count(&w, "/v4/games"), 2);
    assert_eq!(count(&w, "/oauth2/token"), 2);
}

#[test]
fn rate_limited_pauses() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock("/v4/games", MockResponse::status(429));
    let e = source(&w).find(&gba(), "Golden Sun", &[]).unwrap_err();
    assert!(
        matches!(
            e,
            SourceError::Net(NetError::RateLimited { status: 429, .. })
        ),
        "{e:?}"
    );
}

#[test]
fn check_asks_for_a_token_only() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    assert_eq!(source(&w).check(), KeyCheck::Ok);
    assert_eq!(w.server.requests().len(), 1);
    let w2 = self::w();
    w2.server.mock("/oauth2/token", MockResponse::status(400));
    assert_eq!(source(&w2).check(), KeyCheck::Invalid);
}

#[test]
fn secret_never_in_urls_or_errors() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock("/v4/games", MockResponse::status(401));
    let src = source(&w);
    let e = src.find(&gba(), "Golden Sun", &[]).unwrap_err();
    let mut texts = vec![format!("{e}"), format!("{e:?}")];
    w.server.mock("/v4/games", MockResponse::status(500));
    let e = src.find(&gba(), "Golden Sun", &[]).unwrap_err();
    texts.push(format!("{e}"));
    texts.push(format!("{e:?}"));
    w.server
        .mock("/v4/games", MockResponse::ok(b"not json".to_vec()));
    let e = src.find(&gba(), "Golden Sun", &[]).unwrap_err();
    texts.push(format!("{e}"));
    for t in &texts {
        assert!(!t.contains(SECRET), "{t}");
        assert!(!t.contains("tok-abc123"), "{t}");
    }
    for r in w.server.requests() {
        assert!(!r.path.contains(SECRET) && !r.path.contains("tok-abc123"));
    }
    let req = coverly_core::net::HttpRequest::post(
        "https://api.igdb.com/v4/games",
        "text/plain",
        Secret::new(SECRET),
    )
    .header("Client-ID", Secret::new(ID));
    let dbg = format!("{req:?}");
    assert!(!dbg.contains(SECRET) && !dbg.contains(ID), "{dbg}");
}

#[test]
fn settings_default_has_igdb_off() {
    let s = Settings::default();
    assert!(!s.sources.metadata.igdb);
    assert!(s.sources.metadata.screenscraper_text);
}

#[test]
fn old_settings_json_loads() {
    let mut v = serde_json::to_value(Settings::default()).unwrap();
    v["sources"].as_object_mut().unwrap().remove("metadata");
    let s: Settings = serde_json::from_value(v).unwrap();
    assert!(!s.sources.metadata.igdb);
}

#[test]
fn keys_come_in_pairs() {
    let store = MemoryStore::default();
    store.set(CredentialKey::IgdbClientId, "id").unwrap();
    assert_eq!(SourceKeys::from_store(&store).igdb, None);
    store.set(CredentialKey::IgdbClientSecret, "sec").unwrap();
    let k = SourceKeys::from_store(&store).igdb.unwrap();
    assert_eq!((k.0.expose(), k.1.expose()), ("id", "sec"));
}

mod corrected_ids {
    use super::*;
    use coverly_core::metadata::gather::{gather_online, known_ids, GameKeys, GatherEnv};
    use coverly_core::metadata::ExtIdRow;

    fn row(kind: GameIdKind, source: SourceId, value: Option<&str>) -> ExtIdRow {
        ExtIdRow {
            kind,
            source,
            value: value.map(str::to_string),
            updated_at: 1,
        }
    }

    #[test]
    fn the_persons_id_wins_and_no_id_blocks_the_kind() {
        // Stored order is `kind, source`: a source's row sorts before `user`.
        let rows = [
            row(GameIdKind::Igdb, SourceId::Igdb, Some("111")),
            row(GameIdKind::Igdb, SourceId::User, Some("222")),
            row(
                GameIdKind::Screenscraper,
                SourceId::Screenscraper,
                Some("9"),
            ),
            row(GameIdKind::Screenscraper, SourceId::User, None),
            row(GameIdKind::Steam, SourceId::Igdb, Some("70")),
        ];
        let (ids, blocked) = known_ids(&rows);
        assert_eq!(
            ids,
            vec![
                (GameIdKind::Igdb, "222".to_string()),
                (GameIdKind::Steam, "70".to_string()),
            ]
        );
        assert_eq!(blocked, vec![GameIdKind::Screenscraper]);
    }

    fn gather(w: &W, rows: &[ExtIdRow]) -> coverly_core::metadata::gather::Gathered {
        let systems = SystemDb::builtin();
        let (known_ids, blocked_ids) = known_ids(rows);
        let keys = GameKeys {
            system_id: "gba".into(),
            file_name: "Golden Sun (USA, Europe).gba".into(),
            file_title: "Golden Sun".into(),
            known_ids,
            blocked_ids,
            ..GameKeys::default()
        };
        let src = source(w);
        let base = w.server.url("/db");
        let env = GatherEnv {
            http: &w.http,
            cache: &w.cache,
            systems: &systems,
            catalog: None,
            database_base: &base,
            screenscraper: None,
            igdb: Some(&src),
            gametdb: None,
            wikidata: None,
            x360db: None,
            offline: false,
        };
        gather_online(&keys, &env, 5)
    }

    fn game_bodies(w: &W) -> Vec<String> {
        w.server
            .requests()
            .iter()
            .filter(|r| r.path == "/v4/games")
            .map(|r| String::from_utf8(r.body.clone()).unwrap())
            .collect()
    }

    #[test]
    fn refresh_asks_igdb_with_the_corrected_id() {
        let w = w();
        w.server.mock("/oauth2/token", json("token.json"));
        w.server.mock("/v4/games", json("games_by_id.json"));
        gather(
            &w,
            &[
                row(GameIdKind::Igdb, SourceId::Igdb, Some("111")),
                row(GameIdKind::Igdb, SourceId::User, Some("222")),
            ],
        );
        let bodies = game_bodies(&w);
        assert_eq!(bodies.len(), 1, "{bodies:?}");
        assert!(bodies[0].contains("where id = 222;"), "{bodies:?}");
    }

    #[test]
    fn no_id_of_the_persons_own_stops_the_title_search() {
        let w = w();
        w.server.mock("/oauth2/token", json("token.json"));
        w.server.mock("/v4/games", json("games_search.json"));
        let g = gather(
            &w,
            &[
                row(GameIdKind::Igdb, SourceId::Igdb, Some("111")),
                row(GameIdKind::Igdb, SourceId::User, None),
            ],
        );
        assert!(game_bodies(&w).is_empty());
        assert_eq!(count(&w, "/oauth2/token"), 0);
        assert_eq!(g.notes[&SourceId::Igdb], SourceNote::NotFound);
        assert!(g.live.is_empty());
    }
}

mod stored_answers {
    use super::*;

    fn rows(cache: &Cache) -> usize {
        // Every IGDB answer still on disk, read or not.
        let mut n = 0;
        for key in ["a", "b"] {
            if cache
                .get_json::<serde_json::Value>(coverly_core::metadata::igdb::NS, key)
                .unwrap()
                .is_some()
            {
                n += 1;
            }
        }
        n
    }

    #[test]
    fn expired_answers_are_deleted_not_just_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.sqlite3");
        {
            let cache = Cache::open(&path).unwrap();
            cache
                .put_json(
                    coverly_core::metadata::igdb::NS,
                    "a",
                    &serde_json::json!([1]),
                    None,
                )
                .unwrap();
            cache
                .put_json(
                    coverly_core::metadata::igdb::NS,
                    "b",
                    &serde_json::json!([2]),
                    None,
                )
                .unwrap();
            cache
                .put_json("other", "a", &serde_json::json!([3]), None)
                .unwrap();
        }
        // Age «a» past the limit straight in the file.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE kv SET fetched_at = fetched_at - ?1 - 10 WHERE ns = 'igdb' AND key = 'a'",
            [coverly_core::metadata::igdb::TTL_SECS],
        )
        .unwrap();
        drop(conn);
        let cache = Cache::open(&path).unwrap();
        assert_eq!(rows(&cache), 1, "the expired answer is gone on open");
        let conn = rusqlite::Connection::open(&path).unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM kv WHERE ns = 'igdb'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(left, 1);
        coverly_core::metadata::igdb::forget_cached(&cache);
        assert_eq!(rows(&cache), 0, "turned off: every answer gone");
        assert!(cache
            .get_json::<serde_json::Value>("other", "a")
            .unwrap()
            .is_some());
    }

    #[test]
    fn a_query_deletes_expired_answers_first() {
        let w = w();
        w.server.mock("/oauth2/token", json("token.json"));
        w.server.mock("/v4/games", json("games_search.json"));
        let cfg = IgdbConfig {
            ttl_secs: -1,
            ..w.cfg.clone()
        };
        w.cache
            .put_json(
                coverly_core::metadata::igdb::NS,
                "a",
                &serde_json::json!([1]),
                None,
            )
            .unwrap();
        let src =
            IgdbSource::with_config(&w.http, &w.cache, Secret::new(ID), Secret::new(SECRET), cfg);
        src.find(&gba(), "Golden Sun", &[]).unwrap();
        assert_eq!(rows(&w.cache), 0);
    }
}

/// Wikidata names IGDB games by their address (tanda 2 §5.2).
#[test]
fn a_slug_becomes_a_number_and_odd_ones_are_never_sent() {
    let w = w();
    w.server.mock("/oauth2/token", json("token.json"));
    w.server.mock(
        "/v4/games",
        MockResponse::ok(r#"[{"id":7346}]"#.to_string()),
    );
    let src = source(&w);
    assert_eq!(src.id_of_slug("golden-sun").unwrap(), Some(7346));
    let body = String::from_utf8(w.server.requests()[1].body.clone()).unwrap();
    assert!(body.contains("where slug = \"golden-sun\";"), "{body}");
    for bad in ["", "a\"; fields *;", "Golden", &"a".repeat(129)] {
        assert_eq!(src.id_of_slug(bad).unwrap(), None);
    }
    assert_eq!(count(&w, "/v4/games"), 1);
}
