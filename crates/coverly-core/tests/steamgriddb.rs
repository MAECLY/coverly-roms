//! SteamGridDB source (M6-01, D35): search, grids, votes and the cache,
//! all against a mock of the v2 API with recorded fixtures.

use coverly_core::cache::Cache;
use coverly_core::credentials::Secret;
use coverly_core::identify::names::parse_name;
use coverly_core::net::testing::{png_bytes, MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::sources::steamgriddb::{grids_path, search_path, SgdbConfig, SteamGridDbSource};
use coverly_core::sources::{ArtQuery, ArtSource, MatchKind, Votes};
use coverly_core::systems::SystemDb;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/steamgriddb/");

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{FIX}{name}")).unwrap()
}

pub struct World {
    pub server: MockServer,
    pub http: PoliteHttp<UreqHttp>,
    pub cache: Cache,
    pub cfg: SgdbConfig,
}

fn world() -> World {
    let server = MockServer::start();
    let cfg = SgdbConfig {
        base: server.url("/sgdb"),
        ..SgdbConfig::default()
    };
    server.serve_json(
        &format!("/sgdb{}", search_path("Golden Sun")),
        &fixture("search_golden_sun.json"),
    );
    server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &cfg)),
        &fixture("grids_5248.json"),
    );
    server.serve_json(
        &format!("/sgdb{}", search_path("Doom")),
        &fixture("search_doom.json"),
    );
    server.serve_json(
        &format!("/sgdb{}", grids_path(1, &cfg)),
        &fixture("grids_1.json"),
    );
    server.serve_json(
        &format!("/sgdb{}", grids_path(2, &cfg)),
        &fixture("grids_2.json"),
    );
    server.mock(
        "/cdn/grid/80211.png",
        MockResponse::ok(png_bytes(600, 900)).header("Content-Type", "image/png"),
    );
    let net = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    World {
        http: PoliteHttp::new(UreqHttp::new(&net), &net),
        cache: Cache::in_memory().unwrap(),
        server,
        cfg,
    }
}

fn cover_query<'a>(
    system: &'a coverly_core::systems::System,
    rom: &'a coverly_core::identify::names::ParsedName,
    stem: &'a str,
) -> ArtQuery<'a> {
    ArtQuery {
        system,
        media: Media::Cover,
        canonical: None,
        rom,
        stem,
        by_name: true,
        fuzzy: true,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 0,
        file_name: stem,
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    }
}

#[test]
fn grids_of_an_exact_title_come_back_with_votes_best_first_and_the_key_as_bearer() {
    let w = world();
    let src = SteamGridDbSource::new(
        &w.http,
        &w.cache,
        Some(Secret::new("sk-test")),
        w.cfg.clone(),
    );
    let db = SystemDb::builtin();
    let gba = db.get("gba").unwrap();
    let rom = parse_name("Golden Sun (USA, Europe)", false);
    let c = src
        .candidates(&cover_query(gba, &rom, "Golden Sun (USA, Europe)"))
        .unwrap();
    let ids: Vec<&str> = c.iter().map(|c| c.origin.as_deref().unwrap()).collect();
    assert_eq!(
        ids,
        [
            "game 5248 · grid 80211 · 600x900 alternate",
            "game 5248 · grid 80212 · 342x482 material",
            "game 5248 · grid 80213 · 600x900 alternate",
        ]
    );
    assert!(c.iter().all(|c| c.source == "steamgriddb"
        && c.name == "Golden Sun"
        && c.kind == MatchKind::TitleExact
        && c.score == 95
        && c.regions.is_empty()));
    assert_eq!(c[0].votes, Some(Votes { up: 8, down: 1 }));
    assert!(w
        .server
        .requests()
        .iter()
        .all(|r| r.header("Authorization") == Some("Bearer sk-test")));
    // The image comes from the CDN without the key.
    let bytes = src.fetch(&c[0]).unwrap();
    assert!(!bytes.is_empty());
    let cdn = w
        .server
        .requests()
        .into_iter()
        .find(|r| r.path.starts_with("/cdn/"))
        .unwrap();
    assert_eq!(cdn.header("Authorization"), None);
}

#[test]
fn search_and_grids_are_cached() {
    let w = world();
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let q = cover_query(db.get("gba").unwrap(), &rom, "Golden Sun (USA)");
    let first = src.candidates(&q).unwrap();
    let again = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    assert_eq!(again.candidates(&q).unwrap(), first);
    assert_eq!(
        w.server
            .hits(&format!("/sgdb{}", search_path("Golden Sun"))),
        1
    );
    assert_eq!(
        w.server.hits(&format!("/sgdb{}", grids_path(5248, &w.cfg))),
        1
    );
}

#[test]
fn ambiguous_titles_are_fuzzy_and_go_to_review() {
    let w = world();
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Doom (USA)", false);
    let c = src
        .candidates(&cover_query(db.get("snes").unwrap(), &rom, "Doom (USA)"))
        .unwrap();
    assert_eq!(c.len(), 2);
    assert!(c
        .iter()
        .all(|c| c.kind == MatchKind::Fuzzy && c.score == 85));
}

#[test]
fn only_covers_and_never_without_a_name_match() {
    let w = world();
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let mut q = cover_query(db.get("gba").unwrap(), &rom, "Golden Sun (USA)");
    q.media = Media::Screenshot;
    assert!(src.candidates(&q).unwrap().is_empty());
    q.media = Media::Cover;
    q.by_name = false; // hash-only and unidentified
    assert!(src.candidates(&q).unwrap().is_empty());
    assert!(w.server.requests().is_empty());
}

#[test]
fn the_canonical_name_is_searched_when_known() {
    let w = world();
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("001 GS", true);
    let mut q = cover_query(db.get("gba").unwrap(), &rom, "001 GS");
    q.canonical = Some("Golden Sun (USA, Europe)");
    assert_eq!(src.candidates(&q).unwrap().len(), 3);
}

fn grid_json(id: u64, url: &str, up: u32) -> String {
    format!(
        r#"{{"id":{id},"style":"alternate","width":600,"height":900,"nsfw":false,"humor":false,"epilepsy":false,"mime":"image/png","url":{},"upvotes":{up},"downvotes":0}}"#,
        serde_json::to_string(url).unwrap()
    )
}

#[test]
fn grids_whose_url_authority_is_odd_are_dropped() {
    let w = world();
    let hostile = [
        "https://evil.com\\.steamgriddb.com/a.png",
        "https://evil.com%2f.steamgriddb.com/a.png",
        "https://ev%69l.steamgriddb.com/a.png",
        "https://evil.com .steamgriddb.com/a.png",
        "https://user@cdn2.steamgriddb.com/a.png",
    ];
    let mut grids: Vec<String> = hostile
        .iter()
        .enumerate()
        .map(|(i, u)| grid_json(900 + i as u64, u, 99))
        .collect();
    grids.push(grid_json(1, "https://cdn2.steamgriddb.com/grid/ok.png", 1));
    w.server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &w.cfg)),
        &format!(r#"{{"success":true,"data":[{}]}}"#, grids.join(",")),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let c = src
        .candidates(&cover_query(
            db.get("gba").unwrap(),
            &rom,
            "Golden Sun (USA)",
        ))
        .unwrap();
    let urls: Vec<&str> = c.iter().map(|c| c.url.as_str()).collect();
    assert_eq!(urls, ["https://cdn2.steamgriddb.com/grid/ok.png"]);
}

#[test]
fn an_empty_or_malformed_key_is_a_key_error_without_any_request() {
    use coverly_core::sources::SourceError;
    let w = world();
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let q = cover_query(db.get("gba").unwrap(), &rom, "Golden Sun (USA)");
    let empty = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("")), w.cfg.clone());
    let err = empty.candidates(&q).unwrap_err();
    assert!(matches!(err, SourceError::MissingKey { .. }), "{err:?}");
    for bad in ["a\r\nX", "sk test", "sk\u{0}x", "clé"] {
        let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new(bad)), w.cfg.clone());
        let err = src.candidates(&q).unwrap_err();
        assert!(matches!(err, SourceError::Auth { .. }), "{bad:?} → {err:?}");
        assert!(err.is_source_wide());
    }
    assert!(w.server.requests().is_empty());
}

#[test]
fn changing_the_filters_or_the_base_does_not_reuse_cached_grids() {
    let w = world();
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let q = cover_query(db.get("gba").unwrap(), &rom, "Golden Sun (USA)");
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    src.candidates(&q).unwrap();
    let humor = SgdbConfig {
        humor: true,
        ..w.cfg.clone()
    };
    w.server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &humor)),
        &fixture("grids_5248.json"),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), humor.clone());
    src.candidates(&q).unwrap();
    assert_eq!(
        w.server.hits(&format!("/sgdb{}", grids_path(5248, &humor))),
        1
    );
    // Another base (another server) asks again too.
    let other = SgdbConfig {
        base: w.server.url("/other"),
        ..w.cfg.clone()
    };
    w.server.serve_json(
        &format!("/other{}", search_path("Golden Sun")),
        &fixture("search_golden_sun.json"),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), other);
    let _ = src.candidates(&q);
    assert_eq!(
        w.server
            .hits(&format!("/other{}", search_path("Golden Sun"))),
        1
    );
}

#[test]
fn a_404_search_is_not_cached() {
    let w = world();
    let db = SystemDb::builtin();
    let rom = parse_name("Nothing Here (USA)", false);
    let q = cover_query(db.get("gba").unwrap(), &rom, "Nothing Here (USA)");
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    assert!(src.candidates(&q).unwrap().is_empty());
    assert!(src.candidates(&q).unwrap().is_empty());
    assert_eq!(
        w.server
            .hits(&format!("/sgdb{}", search_path("Nothing Here"))),
        2
    );
}

// ---- Task 7: refused keys, rate limits, hostile answers, "test key" ----

use coverly_core::net::testing::HangingServer;
use coverly_core::net::NetError;
use coverly_core::sources::steamgriddb::check_key;
use coverly_core::sources::{Candidate, KeyCheck, SourceError};

fn gba_query_run(w: &World, key: Option<&str>) -> Result<Vec<Candidate>, SourceError> {
    let src = SteamGridDbSource::new(&w.http, &w.cache, key.map(Secret::new), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    src.candidates(&cover_query(
        db.get("gba").unwrap(),
        &rom,
        "Golden Sun (USA)",
    ))
}

#[test]
fn a_refused_key_is_a_per_source_error_not_a_pause() {
    let w = world();
    w.server.mock(
        &format!("/sgdb{}", search_path("Golden Sun")),
        MockResponse::status(401).header("Content-Type", "application/json"),
    );
    let e = gba_query_run(&w, Some("bad")).unwrap_err();
    assert!(matches!(e, SourceError::Auth { status: 401, .. }), "{e:?}");
    assert!(e.is_source_wide());
    // The same with the recorded body of a refused key, and with a 403.
    let w = world();
    let mut refused = MockResponse::ok(fixture("error_401.json").into_bytes());
    refused.status = 403;
    w.server
        .mock(&format!("/sgdb{}", search_path("Golden Sun")), refused);
    let e = gba_query_run(&w, Some("bad")).unwrap_err();
    assert!(matches!(e, SourceError::Auth { status: 403, .. }), "{e:?}");
    assert!(!format!("{e:?} {e}").contains("bad"));
}

#[test]
fn no_key_asks_nothing() {
    let w = world();
    assert!(matches!(
        gba_query_run(&w, None),
        Err(SourceError::MissingKey { .. })
    ));
    assert!(w.server.requests().is_empty());
}

#[test]
fn a_429_after_the_retries_pauses() {
    let w = world();
    w.server.mock(
        &format!("/sgdb{}", search_path("Golden Sun")),
        MockResponse::status(429).header("Retry-After", "0"),
    );
    match gba_query_run(&w, Some("k")) {
        Err(SourceError::Net(e)) => assert!(e.pauses(), "{e}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_body_that_is_not_json_or_not_successful_is_a_bad_response() {
    let w = world();
    let path = format!("/sgdb{}", search_path("Golden Sun"));
    w.server.mock(&path, MockResponse::ok("<html>"));
    assert!(matches!(
        gba_query_run(&w, Some("k")),
        Err(SourceError::BadResponse { .. })
    ));
    let w = world();
    w.server
        .serve_json(&path, r#"{"success":false,"errors":["x"]}"#);
    assert!(matches!(
        gba_query_run(&w, Some("k")),
        Err(SourceError::BadResponse { .. })
    ));
    let w = world();
    w.server
        .serve_json(&path, r#"{"success":true,"data":{"id":1}}"#);
    assert!(matches!(
        gba_query_run(&w, Some("k")),
        Err(SourceError::BadResponse { .. })
    ));
}

#[test]
fn an_oversized_answer_fails_this_rom_only() {
    let w = world();
    w.server.mock(
        &format!("/sgdb{}", search_path("Golden Sun")),
        MockResponse::ok(vec![b' '; 3 * 1024 * 1024]),
    );
    match gba_query_run(&w, Some("k")) {
        Err(e @ SourceError::Net(NetError::TooLarge { .. })) => {
            assert!(!e.is_source_wide());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn hostile_grids_are_dropped_one_by_one() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &w.cfg)),
        &fixture("grids_hostile.json"),
    );
    let c = gba_query_run(&w, Some("k")).unwrap();
    assert_eq!(c.len(), 1, "{c:#?}");
    assert!(c[0].url.ends_with("/cdn/grid/8.png"));
    assert_eq!(
        c[0].origin.as_deref(),
        Some("game 5248 · grid 8 · 600x900 alt")
    );
    assert_eq!(c[0].votes, Some(Votes { up: 1, down: 0 }));
    // Nothing was asked of a foreign host.
    assert!(w
        .server
        .requests()
        .iter()
        .all(|r| r.path.starts_with("/sgdb/")));
}

#[test]
fn hostile_game_names_are_cleaned_or_dropped() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Golden Sun")),
        r#"{"success":true,"data":[{"id":5248,"name":"Golden Sun\u202e"},{"id":9,"name":"\u0000"},{"id":"x","name":"Golden Sun"},7]}"#,
    );
    let c = gba_query_run(&w, Some("k")).unwrap();
    assert!(!c.is_empty());
    assert!(c.iter().all(|c| c.name == "Golden Sun"), "{c:#?}");
    assert!(c
        .iter()
        .all(|c| c.kind == MatchKind::TitleExact && c.score == 95));
}

#[test]
fn test_key_reports_ok_invalid_missing_and_offline_without_echoing_the_key() {
    let w = world();
    let base = w.cfg.base.clone();
    let mario = format!("/sgdb{}", search_path("mario"));
    w.server.serve_json(&mario, r#"{"success":true,"data":[]}"#);
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("good"))),
        KeyCheck::Ok
    );
    let sent = w.server.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header("Authorization"), Some("Bearer good"));
    assert_eq!(check_key(&w.http, &base, None), KeyCheck::Missing);
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new(""))),
        KeyCheck::Missing
    );
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("a\r\nX-Evil: 1"))),
        KeyCheck::Invalid
    );
    assert_eq!(w.server.requests().len(), 1, "no usable key, no request");
    w.server.mock(&mario, MockResponse::status(401));
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("bad"))),
        KeyCheck::Invalid
    );
    w.server.mock(&mario, MockResponse::status(403));
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("bad"))),
        KeyCheck::Invalid
    );
    w.server
        .mock(&mario, MockResponse::status(429).header("Retry-After", "0"));
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("k"))),
        KeyCheck::RateLimited
    );
    w.server.mock(&mario, MockResponse::status(500));
    assert_eq!(
        check_key(&w.http, &base, Some(&Secret::new("k"))),
        KeyCheck::Unavailable
    );
    let hang = HangingServer::start();
    let quick = NetConfig {
        retries: 0,
        timeout: std::time::Duration::from_millis(200),
        ..NetConfig::default()
    };
    let http = PoliteHttp::new(UreqHttp::new(&quick), &quick);
    assert_eq!(
        check_key(&http, &hang.base(), Some(&Secret::new("k"))),
        KeyCheck::Offline
    );
}

#[test]
fn test_key_trusts_a_2xx_only_when_it_is_a_successful_api_answer() {
    let w = world();
    let base = w.cfg.base.clone();
    let mario = format!("/sgdb{}", search_path("mario"));
    // A captive portal page, an unsuccessful answer and an empty body all
    // come back 200 but do not prove the key works.
    for body in [
        "<html>Sign in to the Wi-Fi</html>",
        r#"{"success":false,"errors":["x"]}"#,
        r#"{"data":[]}"#,
        "",
    ] {
        w.server
            .mock(&mario, MockResponse::ok(body.as_bytes().to_vec()));
        assert_eq!(
            check_key(&w.http, &base, Some(&Secret::new("k"))),
            KeyCheck::Unavailable,
            "{body:?}"
        );
    }
}

#[test]
fn grid_urls_with_spaces_controls_or_bidi_in_the_path_are_dropped() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", grids_path(5248, &w.cfg)),
        r#"{"success":true,"data":[
            {"id":1,"url":"{{BASE}}/cdn/grid/a b.png","mime":"image/png"},
            {"id":2,"url":"{{BASE}}/cdn/grid/a\tb.png","mime":"image/png"},
            {"id":3,"url":"{{BASE}}/cdn/grid/a\u202eb.png","mime":"image/png"},
            {"id":4,"url":"{{BASE}}/cdn/grid/a\u2067b.png","mime":"image/png"},
            {"id":5,"url":"{{BASE}}/cdn/grid/ok.png","mime":"image/png"}
        ]}"#,
    );
    let c = gba_query_run(&w, Some("k")).unwrap();
    assert_eq!(c.len(), 1, "{c:#?}");
    assert!(c[0].url.ends_with("/cdn/grid/ok.png"));
}

#[test]
fn a_long_grids_list_is_capped_before_it_is_cached() {
    let w = world();
    let grids: Vec<String> = (1..=500)
        .map(|i| {
            format!(r#"{{"id":{i},"url":"{{{{BASE}}}}/cdn/grid/{i}.png","mime":"image/png"}}"#)
        })
        .collect();
    let path = grids_path(5248, &w.cfg);
    w.server.serve_json(
        &format!("/sgdb{path}"),
        &format!(r#"{{"success":true,"data":[{}]}}"#, grids.join(",")),
    );
    gba_query_run(&w, Some("k")).unwrap();
    let cached: Vec<serde_json::Value> = w
        .cache
        .get_json("sgdb-assets-2", &format!("{}{path}", w.cfg.base))
        .unwrap()
        .expect("the grids are cached")
        .value;
    assert_eq!(cached.len(), coverly_core::sources::steamgriddb::MAX_GRIDS);
}

// --- Art slots (tanda 1): every family, styles, filters, animated ---

use coverly_core::sources::steamgriddb::{
    assets_path, assets_path_typed, games_path, SgdbFamily, SgdbTarget,
};
use coverly_core::sources::{ExtId, ExtIdKind};

fn query_for<'a>(
    system: &'a coverly_core::systems::System,
    rom: &'a coverly_core::identify::names::ParsedName,
    stem: &'a str,
    media: Media,
    ext_ids: &'a [ExtId],
) -> ArtQuery<'a> {
    ArtQuery {
        media,
        ext_ids,
        ids: None,
        max_assets: 50,
        bezel: Default::default(),
        ..cover_query(system, rom, stem)
    }
}

fn g(id: u64) -> SgdbTarget {
    SgdbTarget::Game(id)
}

/// Golden Sun (game 5248) with every family served for `cfg`.
fn serve_families(w: &World, cfg: &SgdbConfig) {
    for (fam, media, file) in [
        (SgdbFamily::Grids, Media::CoverWide, "grids-wide.json"),
        (SgdbFamily::Grids, Media::CoverSquare, "grids-square.json"),
        (SgdbFamily::Heroes, Media::Background, "heroes.json"),
        (SgdbFamily::Logos, Media::Logo, "logos.json"),
        (SgdbFamily::Icons, Media::Icon, "icons.json"),
    ] {
        w.server.serve_json(
            &format!("/sgdb{}", assets_path(fam, &g(5248), media, cfg, 0, None)),
            &fixture(file),
        );
    }
}

fn run_media(w: &World, cfg: &SgdbConfig, media: Media) -> Vec<Candidate> {
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    src.candidates(&query_for(
        db.get("gba").unwrap(),
        &rom,
        "Golden Sun (USA)",
        media,
        &[],
    ))
    .unwrap()
}

#[test]
fn cover_path_string_is_unchanged_at_defaults() {
    let d = SgdbConfig::default();
    assert_eq!(
        assets_path(SgdbFamily::Grids, &g(5248), Media::Cover, &d, 0, None),
        "/grids/game/5248?dimensions=600x900,342x482&types=static&nsfw=false&humor=false&epilepsy=false"
    );
    assert_eq!(
        grids_path(5248, &d),
        assets_path(SgdbFamily::Grids, &g(5248), Media::Cover, &d, 0, None)
    );
}

#[test]
fn each_media_asks_its_family() {
    let d = SgdbConfig::default();
    let path = |m: Media| {
        let fam = m.sgdb_family().unwrap();
        assets_path(fam, &g(1), m, &d, 0, None)
    };
    assert!(path(Media::CoverWide).starts_with("/grids/game/1?dimensions=920x430,460x215&"));
    assert!(path(Media::CoverSquare).starts_with("/grids/game/1?dimensions=1024x1024,512x512&"));
    let hero = path(Media::Background);
    assert!(
        hero.starts_with("/heroes/game/1?") && !hero.contains("dimensions"),
        "{hero}"
    );
    assert!(path(Media::Logo).starts_with("/logos/game/1?mimes=image/png,image/webp&"));
    let icon = path(Media::Icon);
    assert!(
        icon.starts_with("/icons/game/1?dimensions=256,512,128&mimes=image/png&"),
        "{icon}"
    );
    assert_eq!(Media::Screenshot.sgdb_family(), None);
    assert_eq!(Media::Title.sgdb_family(), None);
    // Screenshot and title make no request.
    let w = world();
    assert!(run_media(&w, &w.cfg, Media::Screenshot).is_empty());
    assert!(run_media(&w, &w.cfg, Media::Title).is_empty());
    assert!(w.server.requests().is_empty());
    // A platform target and a page.
    let steam = SgdbTarget::Platform {
        platform: "steam",
        id: "620".into(),
    };
    let p = assets_path(
        SgdbFamily::Heroes,
        &steam,
        Media::Background,
        &d,
        1,
        Some("blurred"),
    );
    assert!(p.starts_with("/heroes/steam/620?styles=blurred&"), "{p}");
    assert!(p.ends_with("&page=1"), "{p}");
}

#[test]
fn filters_are_sent_as_false_or_any_and_rechecked() {
    let on = SgdbConfig {
        nsfw: true,
        ..SgdbConfig::default()
    };
    let p = assets_path(SgdbFamily::Logos, &g(1), Media::Logo, &on, 0, None);
    assert!(p.contains("nsfw=any") && p.contains("humor=false"), "{p}");
    // The answer flags a humor logo while humor is off: dropped anyway.
    let w = world();
    serve_families(&w, &w.cfg);
    let logos = run_media(&w, &w.cfg, Media::Logo);
    assert!(logos.iter().all(|c| c.asset_id != Some(7003)), "{logos:?}");
    let with_humor = SgdbConfig {
        humor: true,
        ..w.cfg.clone()
    };
    serve_families(&w, &with_humor);
    let logos = run_media(&w, &with_humor, Media::Logo);
    assert!(logos.iter().any(|c| c.asset_id == Some(7003)));
}

#[test]
fn animated_only_when_on() {
    let d = SgdbConfig::default();
    let stat = assets_path_typed(SgdbFamily::Grids, &g(1), Media::Cover, &d, 0, None, false);
    assert!(stat.contains("types=static"));
    let anim = assets_path_typed(SgdbFamily::Grids, &g(1), Media::Cover, &d, 0, None, true);
    assert!(anim.contains("types=animated"));
    let w = world();
    serve_families(&w, &w.cfg);
    run_media(&w, &w.cfg, Media::Logo);
    assert!(
        w.server
            .requests()
            .iter()
            .all(|r| !r.path.contains("types=animated")),
        "off: never asked"
    );
    let on = SgdbConfig {
        animated: true,
        ..w.cfg.clone()
    };
    serve_families(&w, &on);
    w.server.serve_json(
        &format!(
            "/sgdb{}",
            assets_path_typed(SgdbFamily::Logos, &g(5248), Media::Logo, &on, 0, None, true)
        ),
        r#"{"success":true,"data":[{"id":7100,"style":"official","mime":"image/webp","url":"{{BASE}}/cdn/logo/7100.webp","upvotes":50,"downvotes":0}]}"#,
    );
    // A fill never picks an animated image, so it never asks for one:
    // only the gallery's page does (review: no doubled traffic per ROM).
    let logos = run_media(&w, &on, Media::Logo);
    assert!(logos.iter().all(|c| !c.animated), "{logos:?}");
    assert!(
        w.server
            .requests()
            .iter()
            .all(|r| !r.path.contains("types=animated")),
        "fills never ask for animated images"
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), on.clone());
    let page = src.page(5248, Media::Logo, 0, None).unwrap();
    let anim: Vec<&Candidate> = page.iter().filter(|c| c.animated).collect();
    assert_eq!(anim.len(), 1);
    assert_eq!(anim[0].asset_id, Some(7100));
    // Listed with the rest by rank in the gallery.
    assert!(page.iter().any(|c| !c.animated));
}

#[test]
fn styles_rank_never_filter() {
    let w = world();
    serve_families(&w, &w.cfg);
    // Default logo preference: official first although custom has more votes.
    let logos = run_media(&w, &w.cfg, Media::Logo);
    let styles: Vec<&str> = logos.iter().filter_map(|c| c.style.as_deref()).collect();
    assert_eq!(styles[0], "official");
    assert!(styles.contains(&"custom"), "never filtered: {styles:?}");
    // Among official, English before Japanese (languages, then en).
    assert_eq!(logos[0].asset_id, Some(7002));
    assert_eq!(logos[1].asset_id, Some(7004));
    // No preference: votes decide.
    let mut none = w.cfg.clone();
    none.styles.logos.clear();
    serve_families(&w, &none);
    let logos = run_media(&w, &none, Media::Logo);
    assert_eq!(logos[0].asset_id, Some(7001));
}

#[test]
fn icons_never_ask_for_ico_and_drop_it() {
    let w = world();
    serve_families(&w, &w.cfg);
    let icons = run_media(&w, &w.cfg, Media::Icon);
    assert_eq!(
        icons.iter().map(|c| c.asset_id).collect::<Vec<_>>(),
        [Some(5001)]
    );
    assert!(w
        .server
        .requests()
        .iter()
        .all(|r| !r.path.contains("microsoft")));
}

#[test]
fn hostile_answers_are_dropped() {
    let w = world();
    w.server.serve_json(
        &format!(
            "/sgdb{}",
            assets_path(SgdbFamily::Logos, &g(5248), Media::Logo, &w.cfg, 0, None)
        ),
        &fixture("hostile.json"),
    );
    let logos = run_media(&w, &w.cfg, Media::Logo);
    assert_eq!(
        logos.iter().map(|c| c.asset_id).collect::<Vec<_>>(),
        [Some(5)],
        "wrong host, wrong thumb host, bidi and wrong MIME are dropped"
    );
    // 10 000 items: capped, no panic.
    let items: Vec<String> = (1..=10_000)
        .map(|i| {
            format!(r#"{{"id":{i},"url":"{{{{BASE}}}}/cdn/hero/{i}.png","mime":"image/png"}}"#)
        })
        .collect();
    w.server.serve_json(
        &format!(
            "/sgdb{}",
            assets_path(
                SgdbFamily::Heroes,
                &g(5248),
                Media::Background,
                &w.cfg,
                0,
                None
            )
        ),
        &format!(r#"{{"success":true,"data":[{}]}}"#, items.join(",")),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let r = src.candidates(&query_for(
        db.get("gba").unwrap(),
        &rom,
        "Golden Sun (USA)",
        Media::Background,
        &[],
    ));
    // Either capped to 50, or refused as oversized: never more, never a panic.
    if let Ok(c) = r {
        assert!(c.len() <= 50);
    }
}

#[test]
fn cache_keys_differ_per_filter_and_page() {
    let d = SgdbConfig::default();
    let a = assets_path(SgdbFamily::Logos, &g(1), Media::Logo, &d, 0, None);
    let b = assets_path(SgdbFamily::Logos, &g(1), Media::Logo, &d, 1, None);
    let c = assets_path(
        SgdbFamily::Logos,
        &g(1),
        Media::Logo,
        &SgdbConfig {
            epilepsy: true,
            ..SgdbConfig::default()
        },
        0,
        None,
    );
    let e = assets_path(SgdbFamily::Logos, &g(1), Media::Logo, &d, 0, Some("white"));
    let all = [&a, &b, &c, &e];
    for (i, x) in all.iter().enumerate() {
        for y in &all[i + 1..] {
            assert_ne!(x, y);
        }
    }
}

#[test]
fn old_sgdb_grids_2_entries_are_not_read() {
    let w = world();
    let path = grids_path(5248, &w.cfg);
    // A stale answer under the old namespace with a different grid.
    w.cache
        .put_json(
            "sgdb-grids-2",
            &format!("{}{path}", w.cfg.base),
            &serde_json::json!([{"id": 1, "url": "x", "mime": "image/png"}]),
            None,
        )
        .unwrap();
    let c = gba_query_run(&w, Some("k")).unwrap();
    assert!(c.iter().all(|c| c.asset_id != Some(1)));
    assert_eq!(w.server.hits(&format!("/sgdb{path}")), 1);
}

#[test]
fn candidates_carry_thumb_style_size_author_language() {
    let w = world();
    serve_families(&w, &w.cfg);
    let logos = run_media(&w, &w.cfg, Media::Logo);
    let custom = logos.iter().find(|c| c.asset_id == Some(7001)).unwrap();
    assert_eq!(custom.media, Media::Logo);
    assert_eq!(custom.style.as_deref(), Some("custom"));
    assert_eq!(custom.size, Some((800, 310)));
    assert_eq!(custom.author.as_deref(), Some("Pixel Smith"));
    assert_eq!(custom.language.as_deref(), Some("en"));
    assert!(custom
        .thumb_url
        .as_deref()
        .unwrap()
        .ends_with("/cdn/logo_thumb/7001.png"));
    let json = serde_json::to_string(&logos).unwrap();
    assert!(!json.contains("steam64") && !json.contains("7656119"));
    assert!(!json.contains("avatar") && !json.contains("avatars.example"));
    let wide = run_media(&w, &w.cfg, Media::CoverWide);
    assert_eq!(wide[0].size, Some((920, 430)));
    let square = run_media(&w, &w.cfg, Media::CoverSquare);
    assert_eq!(square[0].media, Media::CoverSquare);
    let heroes = run_media(&w, &w.cfg, Media::Background);
    assert_eq!(heroes.len(), 2);
}

// --- Tie-break, exact ids, paging and the game list (Task 6) ---

fn search_json(games: &[(u64, &str, bool, Option<i64>)]) -> String {
    let items: Vec<String> = games
        .iter()
        .map(|(id, name, verified, date)| {
            let date = date.map_or("null".to_string(), |d| d.to_string());
            format!(r#"{{"id":{id},"name":"{name}","verified":{verified},"release_date":{date}}}"#)
        })
        .collect();
    format!(r#"{{"success":true,"data":[{}]}}"#, items.join(","))
}

/// 1994-06-01 and 2019-06-01 (UTC).
const Y1994: i64 = 770_428_800;
const Y2019: i64 = 1_559_347_200;

fn first_game(w: &World, stem: &str) -> String {
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name(stem, false);
    let c = src
        .candidates(&query_for(
            db.get("snes").unwrap(),
            &rom,
            stem,
            Media::Logo,
            &[],
        ))
        .unwrap();
    c[0].origin.clone().unwrap()
}

fn serve_logo(w: &World, game: u64) {
    w.server.serve_json(
        &format!(
            "/sgdb{}",
            assets_path(SgdbFamily::Logos, &g(game), Media::Logo, &w.cfg, 0, None)
        ),
        &format!(
            r#"{{"success":true,"data":[{{"id":{game}0,"style":"official","mime":"image/png","url":"{{{{BASE}}}}/cdn/logo/{game}.png"}}]}}"#
        ),
    );
}

#[test]
fn tie_break_prefers_verified_then_matching_year_then_earliest_then_id() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Lantern Harbor")),
        &search_json(&[
            (31, "Lantern Harbor", false, Some(Y1994)),
            (32, "Lantern Harbor", true, Some(Y2019)),
            (33, "Lantern Harbor", true, Some(Y1994)),
        ]),
    );
    for id in [31, 32, 33] {
        serve_logo(&w, id);
    }
    assert!(first_game(&w, "Lantern Harbor (1994)").starts_with("game 33 "));
    assert!(
        first_game(&w, "Lantern Harbor").starts_with("game 33 "),
        "earliest"
    );
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Tide Pool")),
        &search_json(&[(42, "Tide Pool", true, None), (41, "Tide Pool", true, None)]),
    );
    for id in [41, 42] {
        serve_logo(&w, id);
    }
    assert!(
        first_game(&w, "Tide Pool").starts_with("game 41 "),
        "lowest id"
    );
}

#[test]
fn missing_release_date_falls_back_to_the_next_key() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Quiet Reef")),
        &search_json(&[
            (52, "Quiet Reef", true, None),
            (53, "Quiet Reef", true, Some(Y2019)),
        ]),
    );
    for id in [52, 53] {
        serve_logo(&w, id);
    }
    assert!(
        first_game(&w, "Quiet Reef (1994)").starts_with("game 53 "),
        "known date first"
    );
}

#[test]
fn exact_sgdb_id_skips_the_search() {
    let w = world();
    serve_logo(&w, 777);
    let ids = [ExtId {
        kind: ExtIdKind::SteamGridDb,
        value: "777".into(),
    }];
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let c = src
        .candidates(&query_for(
            db.get("gba").unwrap(),
            &rom,
            "Golden Sun (USA)",
            Media::Logo,
            &ids,
        ))
        .unwrap();
    assert_eq!(c[0].asset_id, Some(7770));
    assert_eq!(c[0].kind, MatchKind::Canonical);
    assert!(w
        .server
        .requests()
        .iter()
        .all(|r| !r.path.contains("/search/")));
}

#[test]
fn steam_id_uses_games_steam_path() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", games_path("steam", "620")),
        r#"{"success":true,"data":{"id":888,"name":"Portal Two","verified":true}}"#,
    );
    serve_logo(&w, 888);
    let ids = [ExtId {
        kind: ExtIdKind::Steam,
        value: "620".into(),
    }];
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    let q = query_for(
        db.get("gba").unwrap(),
        &rom,
        "Golden Sun (USA)",
        Media::Logo,
        &ids,
    );
    let c = src.candidates(&q).unwrap();
    assert_eq!(c[0].name, "Portal Two");
    src.candidates(&q).unwrap();
    assert_eq!(
        w.server
            .hits(&format!("/sgdb{}", games_path("steam", "620"))),
        1,
        "cached"
    );
    let r = src.resolve(&ids[0]).unwrap().unwrap();
    assert_eq!((r.id, r.verified), (888, true));
}

#[test]
fn eshop_is_built_but_never_sent() {
    assert_eq!(
        games_path("eshop", "0100000000010000"),
        "/games/eshop/0100000000010000"
    );
    let w = world();
    serve_families(&w, &w.cfg);
    let ids = [ExtId {
        kind: ExtIdKind::Eshop,
        value: "0100000000010000".into(),
    }];
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("Golden Sun (USA)", false);
    src.candidates(&query_for(
        db.get("gba").unwrap(),
        &rom,
        "Golden Sun (USA)",
        Media::Logo,
        &ids,
    ))
    .unwrap();
    let reqs = w.server.requests();
    assert!(reqs.iter().all(|r| !r.path.contains("eshop")));
    assert!(
        reqs.iter().any(|r| r.path.contains("/search/")),
        "falls back to the name"
    );
}

#[test]
fn pages_are_capped_at_four_and_page_one_asks_page_param() {
    let w = world();
    let p1 = assets_path(SgdbFamily::Logos, &g(5248), Media::Logo, &w.cfg, 1, None);
    assert!(p1.contains("&page=1"));
    w.server
        .serve_json(&format!("/sgdb{p1}"), &fixture("logos.json"));
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let page = src.page(5248, Media::Logo, 1, None).unwrap();
    assert!(!page.is_empty());
    assert!(src.page(5248, Media::Logo, 4, None).is_err());
    assert!(src
        .page(5248, Media::Screenshot, 1, None)
        .unwrap()
        .is_empty());
}

#[test]
fn old_sgdb_search_2_entries_are_not_read() {
    let w = world();
    let key = format!("{}{}", w.cfg.base, search_path("golden sun"));
    w.cache
        .put_json(
            "sgdb-search-2",
            &key,
            &serde_json::json!([{"id": 9, "name": "Golden Sun"}]),
            None,
        )
        .unwrap();
    gba_query_run(&w, Some("k")).unwrap();
    assert_eq!(
        w.server
            .hits(&format!("/sgdb{}", search_path("Golden Sun"))),
        1
    );
}

#[test]
fn games_lists_verified_first() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Lantern Harbor")),
        &search_json(&[
            (31, "Lantern Harbor", false, Some(Y1994)),
            (32, "Lantern Harbor", true, Some(Y2019)),
        ]),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let games = src.games("Lantern Harbor").unwrap();
    assert_eq!(games[0].id, 32);
    assert_eq!(games[0].year, Some(2019));
    assert_eq!(games[1].year, Some(1994));
}

// --- Live answers recorded on 2026-12-18 (art follow-ups, item 1) ---
//
// Trimmed copies of real v2 answers for Super Mario World (game 36886)
// and Half-Life 2 (`/games/steam/220`). Scrubbed: no key or header was
// ever in them, and uploaders' `steam64`/`avatar` are replaced.

/// Super Mario World's search and every family served from the live
/// fixtures for `cfg`.
fn serve_live(w: &World, cfg: &SgdbConfig) {
    w.server.serve_json(
        &format!("/sgdb{}", search_path("Super Mario World")),
        &fixture("live_search_super_mario_world.json"),
    );
    for (fam, media, file) in [
        (SgdbFamily::Grids, Media::Cover, "live_grids_36886.json"),
        (
            SgdbFamily::Grids,
            Media::CoverWide,
            "live_grids_wide_36886.json",
        ),
        (
            SgdbFamily::Grids,
            Media::CoverSquare,
            "live_grids_square_36886.json",
        ),
        (
            SgdbFamily::Heroes,
            Media::Background,
            "live_heroes_36886.json",
        ),
        (SgdbFamily::Logos, Media::Logo, "live_logos_36886.json"),
        (SgdbFamily::Icons, Media::Icon, "live_icons_36886.json"),
    ] {
        w.server.serve_json(
            &format!("/sgdb{}", assets_path(fam, &g(36886), media, cfg, 0, None)),
            &fixture(file),
        );
    }
    w.server.serve_json(
        &format!(
            "/sgdb{}",
            assets_path_typed(
                SgdbFamily::Grids,
                &g(36886),
                Media::Cover,
                cfg,
                0,
                None,
                true
            )
        ),
        &fixture("live_grids_animated_36886.json"),
    );
}

fn live_media(w: &World, cfg: &SgdbConfig, media: Media) -> Vec<Candidate> {
    let mut src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), cfg.clone());
    src.set_languages(&["es".to_string()]);
    let db = SystemDb::builtin();
    let rom = parse_name("Super Mario World (USA)", false);
    src.candidates(&query_for(
        db.get("snes").unwrap(),
        &rom,
        "Super Mario World (USA)",
        media,
        &[],
    ))
    .unwrap()
}

#[test]
fn live_grids_with_zero_votes_keep_the_api_order_and_show_no_votes() {
    // Live, every image of every family came with `upvotes: 0`,
    // `downvotes: 0`, `score: 0`: votes cannot rank, so the API's own
    // order decides after style and size, and «0 votes» is never shown.
    let w = world();
    serve_live(&w, &w.cfg);
    let c = live_media(&w, &w.cfg, Media::Cover);
    let ids: Vec<u64> = c.iter().filter_map(|c| c.asset_id).collect();
    assert_eq!(ids, [141541, 122055, 545481, 798467, 798465, 798464]);
    assert!(c.iter().all(|c| c.votes.is_none()), "{c:?}");
    assert!(c
        .iter()
        .all(|c| c.kind == MatchKind::TitleExact && c.name == "Super Mario World"));
}

#[test]
fn live_answers_of_every_family_parse() {
    let w = world();
    serve_live(&w, &w.cfg);
    for (media, n, size) in [
        (Media::CoverWide, 3, (920, 430)),
        (Media::CoverSquare, 3, (512, 512)),
        (Media::Background, 3, (1920, 620)),
    ] {
        let c = live_media(&w, &w.cfg, media);
        assert_eq!(c.len(), n, "{media:?}");
        assert!(c.iter().all(|c| c.media == media
            && c.url.starts_with("https://cdn2.steamgriddb.com/")
            && c.thumb_url.is_some()
            && c.author.is_some()));
        assert!(c.iter().any(|c| c.size == Some(size)), "{media:?} {c:?}");
    }
    // Logos: «official» first (default style), then the user's language
    // (es, none here), English, and other languages last.
    let logos = live_media(&w, &w.cfg, Media::Logo);
    let ids: Vec<u64> = logos.iter().filter_map(|c| c.asset_id).collect();
    assert_eq!(ids, [1610, 172751, 37294, 165469]);
    assert_eq!(logos[2].language.as_deref(), Some("ja"));
    // Icons: 256 is the preferred size, 512 after it.
    let icons = live_media(&w, &w.cfg, Media::Icon);
    let sizes: Vec<u32> = icons.iter().filter_map(|c| c.size.map(|s| s.0)).collect();
    assert_eq!(sizes, [256, 256, 512]);
}

#[test]
fn live_animated_thumbnails_are_videos_and_are_never_used() {
    // Animated grids come with a `.webm` thumbnail: it is not an image,
    // so the gallery falls back to the original (never a wasted fetch).
    let w = world();
    let on = SgdbConfig {
        animated: true,
        ..w.cfg.clone()
    };
    serve_live(&w, &on);
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), on.clone());
    let page = src.page(36886, Media::Cover, 0, None).unwrap();
    let anim: Vec<&Candidate> = page.iter().filter(|c| c.animated).collect();
    assert_eq!(anim.len(), 3);
    assert!(anim.iter().all(|c| c.thumb_url.is_none()), "{anim:?}");
    assert!(page
        .iter()
        .filter(|c| !c.animated)
        .all(|c| c.thumb_url.as_deref().is_some_and(|t| t.ends_with(".jpg"))));
}

#[test]
fn live_steam_lookup_reads_the_game() {
    let w = world();
    w.server.serve_json(
        &format!("/sgdb{}", games_path("steam", "220")),
        &fixture("live_games_steam_220.json"),
    );
    let src = SteamGridDbSource::new(&w.http, &w.cache, Some(Secret::new("k")), w.cfg.clone());
    let r = src
        .resolve(&ExtId {
            kind: ExtIdKind::Steam,
            value: "220".into(),
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        (r.id, r.name.as_str(), r.year, r.verified),
        (2254, "Half-Life 2", Some(2004), true)
    );
}

#[test]
fn old_sgdb_assets_1_entries_are_not_read() {
    // assets-1 entries have no place in the answer: read again.
    let w = world();
    let path = grids_path(5248, &w.cfg);
    w.cache
        .put_json(
            "sgdb-assets-1",
            &format!("{}{path}", w.cfg.base),
            &serde_json::json!([{"id": 1, "url": "x", "mime": "image/png"}]),
            None,
        )
        .unwrap();
    let c = gba_query_run(&w, Some("k")).unwrap();
    assert!(c.iter().all(|c| c.asset_id != Some(1)));
    assert_eq!(w.server.hits(&format!("/sgdb{path}")), 1);
}
