use std::time::{Duration, Instant};

use coverly_core::cache::Cache;
use coverly_core::credentials::{DevCredentials, Secret, UserCredentials};
use coverly_core::identify::hash::{Digests, HashOutcome, RomHashes};
use coverly_core::identify::names::{parse_name, Region};
use coverly_core::integrations::SsQuota;
use coverly_core::net::testing::{png_bytes, MockResponse, MockServer};
use coverly_core::net::{NetConfig, NetError, PoliteHttp, UreqHttp};
use coverly_core::organize::evidence::OnlineLookup;
use coverly_core::organize::online::ScreenScraperLookup;
use coverly_core::profiles::{BezelRatio, ImageFormat, Media};
use coverly_core::sources::screenscraper::{
    check_account, media_type, media_types, romtype_of, AccountCheck, ScreenScraperSource,
    SsConfig, QUERY_VALUE, SOFTNAME,
};
use coverly_core::sources::{
    ArtQuery, ArtSource, ExtId, ExtIdKind, FetchHint, KeyCheck, MatchKind, SourceError, TroubleKind,
};
use coverly_core::systems::SystemDb;
use percent_encoding::utf8_percent_encode;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/screenscraper/");
fn fixture(n: &str) -> String {
    std::fs::read_to_string(format!("{FIX}{n}")).unwrap()
}
fn enc(v: &str) -> String {
    utf8_percent_encode(v, QUERY_VALUE).to_string()
}

fn dev() -> DevCredentials {
    DevCredentials::from_values(Some("dev"), Some("devpw")).unwrap()
}
fn user() -> UserCredentials {
    UserCredentials {
        user: Secret::new("me"),
        password: Secret::new("mypw"),
    }
}
fn creds() -> String {
    format!(
        "devid=dev&devpassword=devpw&softname={}&output=json&ssid=me&sspassword=mypw",
        enc(SOFTNAME)
    )
}

fn hashes() -> HashOutcome {
    HashOutcome::Content(RomHashes {
        full: Digests {
            crc32: "abcd1234".into(),
            md5: "0123456789abcdef0123456789abcdef".into(),
            sha1: "0123456789abcdef0123456789abcdef01234567".into(),
            size: 16,
        },
        headerless: None,
        payload_sha1: None,
    })
}

fn jeu_infos_path() -> String {
    format!(
        "/ss/jeuInfos.php?{}&systemeid=12&romtype=rom&romnom={}&romtaille=16&crc=ABCD1234&md5={}&sha1={}",
        creds(), enc("Golden Sun (USA, Europe).gba"),
        "0123456789ABCDEF0123456789ABCDEF", "0123456789ABCDEF0123456789ABCDEF01234567"
    )
}

struct W {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
    cfg: SsConfig,
}

fn w() -> W {
    let server = MockServer::start();
    let net = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    let cfg = SsConfig {
        base: server.url("/ss"),
        min_interval: Duration::from_millis(1),
        ..SsConfig::default()
    };
    W {
        http: PoliteHttp::new(UreqHttp::new(&net), &net),
        cache: Cache::in_memory().unwrap(),
        server,
        cfg,
    }
}

fn run(
    w: &W,
    media: Media,
    hash: Option<&HashOutcome>,
) -> Result<Vec<coverly_core::sources::Candidate>, SourceError> {
    let db = SystemDb::builtin();
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let rom = parse_name("Golden Sun (USA, Europe)", false);
    src.candidates(&ArtQuery {
        system: db.get("gba").unwrap(),
        media,
        canonical: None,
        rom: &rom,
        stem: "Golden Sun (USA, Europe)",
        by_name: true,
        fuzzy: true,
        min_score: 65,
        max_candidates: 5,
        hash,
        size: 16,
        file_name: "Golden Sun (USA, Europe).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    })
}

#[test]
fn jeu_infos_url_carries_every_hash_the_size_the_name_and_the_system() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let c = run(&w, Media::Cover, Some(&hashes())).unwrap();
    assert_eq!(w.server.requests()[0].path, jeu_infos_path());
    assert!(c
        .iter()
        .all(|c| c.kind == MatchKind::Canonical && c.score == 100 && c.name == "Golden Sun"));
}

#[test]
fn maps_box_2d_ss_and_sstitle_per_region_and_drops_hostile_entries() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let covers = run(&w, Media::Cover, Some(&hashes())).unwrap();
    let regions: Vec<Vec<Region>> = covers.iter().map(|c| c.regions.clone()).collect();
    assert_eq!(
        covers.len(),
        3,
        "us, eu, jp; duplicate, bad region, bad type and support dropped"
    );
    assert!(
        regions.contains(&vec![Region::Usa])
            && regions.contains(&vec![Region::Europe])
            && regions.contains(&vec![Region::Japan])
    );
    assert_eq!(
        run(&w, Media::Screenshot, Some(&hashes())).unwrap().len(),
        1
    );
    assert_eq!(
        run(&w, Media::Title, Some(&hashes())).unwrap()[0].regions,
        vec![Region::World]
    );
    assert_eq!(media_type(Media::Cover, true), Some("flyer"));
    assert_eq!(media_type(Media::Cover, false), Some("box-2D"));
}

#[test]
fn candidate_urls_never_carry_credentials_and_fetch_adds_them() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let c = run(&w, Media::Cover, Some(&hashes())).unwrap();
    let us = c.iter().find(|c| c.regions == [Region::Usa]).unwrap();
    assert_eq!(
        us.url,
        format!(
            "{}/mediaJeu.php?systemeid=12&jeuid=3&media={}",
            w.cfg.base,
            enc("box-2D(us)")
        )
    );
    let json = serde_json::to_string(&c).unwrap();
    for secret in ["devpw", "mypw", "devid=", "ssid="] {
        assert!(!json.contains(secret), "{secret}");
    }
    let image_path = format!(
        "/ss/mediaJeu.php?systemeid=12&jeuid=3&media={}&{}",
        enc("box-2D(us)"),
        creds()
    );
    w.server
        .mock(&image_path, MockResponse::ok(png_bytes(10, 10)));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    assert!(!src.fetch(us).unwrap().is_empty());
}

#[test]
fn without_hashes_it_searches_by_title() {
    let w = w();
    let path = format!(
        "/ss/jeuRecherche.php?{}&systemeid=12&recherche={}",
        creds(),
        enc("Golden Sun")
    );
    w.server
        .serve_json(&path, &fixture("jeu_recherche_golden_sun.json"));
    let c = run(&w, Media::Cover, None).unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, MatchKind::TitleExact);
}

#[test]
fn requests_are_spaced_by_the_min_interval() {
    let mut w = w();
    w.cfg.min_interval = Duration::from_millis(150);
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("x", false);
    let started = Instant::now();
    w.server.mock_prefix(
        "/ss/jeuInfos.php",
        MockResponse::ok(fixture("jeu_infos_golden_sun.json")),
    );
    // Three games: the same one twice would be remembered.
    for (n, file) in ["a.gba", "b.gba", "c.gba"].into_iter().enumerate() {
        let HashOutcome::Content(mut h) = hashes() else {
            unreachable!()
        };
        h.full.sha1.replace_range(..1, &n.to_string());
        let h = HashOutcome::Content(h);
        src.candidates(&ArtQuery {
            system: db.get("gba").unwrap(),
            media: Media::Cover,
            canonical: None,
            rom: &rom,
            stem: "x",
            by_name: true,
            fuzzy: false,
            min_score: 65,
            max_candidates: 5,
            hash: Some(&h),
            size: 16,
            file_name: file,
            rom_path: None,
            ext_ids: &[],
            ids: None,
            max_assets: 5,
            bezel: Default::default(),
        })
        .unwrap();
    }
    assert_eq!(w.server.requests().len(), 3);
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        SsConfig::default().min_interval,
        Duration::from_millis(1200)
    );
}

#[test]
fn maxthreads_from_ssuser_set_the_thread_count() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    assert_eq!(src.threads(), 1);
    let db = SystemDb::builtin();
    let rom = parse_name("x", false);
    let h = hashes();
    src.candidates(&ArtQuery {
        system: db.get("gba").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "x",
        by_name: true,
        fuzzy: false,
        min_score: 65,
        max_candidates: 5,
        hash: Some(&h),
        size: 16,
        file_name: "Golden Sun (USA, Europe).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    })
    .unwrap();
    assert_eq!(src.threads(), 3);
}

#[test]
fn a_reached_quota_skips_screenscraper_for_the_run() {
    for status in [430u16, 431] {
        let w = w();
        w.server
            .mock(&jeu_infos_path(), MockResponse::status(status));
        let e = run(&w, Media::Cover, Some(&hashes())).unwrap_err();
        assert!(
            matches!(e, SourceError::Exhausted { status: s, .. } if s == status),
            "{e:?}"
        );
        assert!(
            e.is_source_wide(),
            "a quota never pauses: a resume would hit it again"
        );
    }
    // requeststoday ≥ maxrequestsperday stops before the server says so.
    let w = w();
    // Edited as JSON, so the fixture's formatting does not matter.
    let mut full: serde_json::Value =
        serde_json::from_str(&fixture("jeu_infos_golden_sun.json")).unwrap();
    full["response"]["ssuser"]["requeststoday"] = "20000".into();
    let full = full.to_string();
    w.server.serve_json(&jeu_infos_path(), &full);
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let db = SystemDb::builtin();
    let rom = parse_name("x", false);
    let h = hashes();
    let q = ArtQuery {
        system: db.get("gba").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "x",
        by_name: true,
        fuzzy: false,
        min_score: 65,
        max_candidates: 5,
        hash: Some(&h),
        size: 16,
        file_name: "Golden Sun (USA, Europe).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    };
    src.candidates(&q).unwrap();
    // A cached game needs no request; a title search does, and is refused.
    let mut q2 = q.clone();
    q2.hash = None;
    assert!(matches!(
        src.candidates(&q2),
        Err(SourceError::Exhausted { status: 430, .. })
    ));
    assert_eq!(w.server.requests().len(), 1);
}

#[test]
fn a_closed_server_can_wait_and_a_refused_version_cannot() {
    for (status, closed) in [(401u16, true), (423, true), (403, false), (426, false)] {
        let w = w();
        w.server
            .mock(&jeu_infos_path(), MockResponse::status(status));
        let e = run(&w, Media::Cover, Some(&hashes())).unwrap_err();
        assert_eq!(e.pause_kind().is_some(), closed, "{status}: {e}");
        assert_eq!(e.is_source_wide(), !closed);
        let kind = match closed {
            true => TroubleKind::Closed,
            false => TroubleKind::AppRejected,
        };
        assert_eq!(e.trouble(), Some(kind));
        assert!(!e.to_string().contains("check the key"), "{e}");
    }
}

#[test]
fn a_server_fault_says_which_question_failed_and_never_who_asked() {
    let w = w();
    w.server.mock(&jeu_infos_path(), MockResponse::status(500));
    let e = run(&w, Media::Cover, Some(&hashes())).unwrap_err();
    let SourceError::Net(NetError::Status { status: 500, url }) = &e else {
        panic!("{e}");
    };
    assert!(
        url.contains("jeuInfos.php?") && url.contains("systemeid="),
        "{url}"
    );
    for private in ["devid", "devpassword", "ssid", "sspassword"] {
        assert!(!url.contains(private), "{url}");
    }
}

#[test]
fn errors_never_show_secrets() {
    let w = w();
    w.server.mock(&jeu_infos_path(), MockResponse::status(500));
    let e = run(&w, Media::Cover, Some(&hashes()))
        .unwrap_err()
        .to_string();
    assert!(!e.contains("devpw") && !e.contains("mypw"), "{e}");
    let dbg = format!("{:?}", dev());
    assert!(!dbg.contains("devpw") && !dbg.contains("\"dev\""), "{dbg}");
}

#[test]
fn an_unregistered_base_never_shows_secrets() {
    let mut w = w();
    w.cfg.base = "https://ss.mirror.example/api2".into();
    let e = run(&w, Media::Cover, Some(&hashes())).unwrap_err();
    let text = format!("{e} {e:?}");
    assert!(!text.contains("devpw") && !text.contains("mypw"), "{text}");
    assert!(text.contains("ss.mirror.example"), "{text}");
}

#[test]
fn hostile_ids_regions_and_media_types_are_dropped() {
    let w = w();
    w.server.serve_json(&jeu_infos_path(),
        r#"{"response":{"jeu":{"id":"../3","noms":[{"region":"wor","text":"Golden Sun"}],"medias":[{"type":"box-2D","parent":"jeu","region":"us"}]}}}"#);
    assert!(run(&w, Media::Cover, Some(&hashes())).unwrap().is_empty());
    let w2 = self::w();
    w2.server
        .mock(&jeu_infos_path(), MockResponse::ok("not json"));
    assert!(matches!(
        run(&w2, Media::Cover, Some(&hashes())),
        Err(SourceError::BadResponse { .. })
    ));
}

#[test]
fn a_system_without_a_screenscraper_id_is_unavailable() {
    let w = w();
    let db = SystemDb::builtin();
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), None, w.cfg.clone());
    let rom = parse_name("x", false);
    let pico = db.get("pico8").unwrap();
    let e = src
        .candidates(&ArtQuery {
            system: pico,
            media: Media::Cover,
            canonical: None,
            rom: &rom,
            stem: "x",
            by_name: true,
            fuzzy: false,
            min_score: 65,
            max_candidates: 5,
            hash: None,
            size: 0,
            file_name: "x.p8",
            rom_path: None,
            ext_ids: &[],
            ids: None,
            max_assets: 5,
            bezel: Default::default(),
        })
        .unwrap_err();
    assert!(matches!(e, SourceError::SystemUnavailable { .. }));
}

#[test]
fn the_user_account_is_sent_only_when_complete_and_checked_cheaply() {
    let w = w();
    let path = format!("/ss/ssuserInfos.php?{}", creds());
    w.server.serve_json(&path, &fixture("user_infos.json"));
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), Some(&user())).verdict,
        KeyCheck::Ok
    );
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), None).verdict,
        KeyCheck::Missing
    );
    // Its answer to a wrong user or password, the program being right.
    w.server.mock(&path, MockResponse::status(403));
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), Some(&user())).verdict,
        KeyCheck::Invalid
    );
    w.server.mock(&path, MockResponse::status(426));
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), Some(&user())).verdict,
        KeyCheck::Unavailable,
        "the program was refused, not the account"
    );
    assert_eq!(DevCredentials::from_values(Some(" "), Some("x")), None);
    assert_eq!(DevCredentials::from_values(Some("a"), None), None);
}

fn user_infos_path() -> String {
    format!("/ss/ssuserInfos.php?{}", creds())
}

#[test]
fn the_account_check_reads_the_quota_from_ssuser() {
    let w = w();
    w.server.serve_json(
        &user_infos_path(),
        r#"{"response":{"ssuser":{"requeststoday":"1234","maxrequestsperday":"20000","maxthreads":"1"}}}"#,
    );
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), Some(&user())),
        AccountCheck {
            verdict: KeyCheck::Ok,
            quota: Some(SsQuota {
                requests_today: 1234,
                max_requests_per_day: 20000,
                max_threads: 1,
                ..SsQuota::default()
            }),
            spent: false,
        }
    );
}

#[test]
fn an_account_answer_without_a_full_quota_is_still_ok() {
    for body in [
        "not json",
        r#"{"response":{"ssuser":{"requeststoday":"3","maxthreads":"1"}}}"#,
        r#"{"response":{}}"#,
    ] {
        let w = w();
        w.server.mock(
            &user_infos_path(),
            MockResponse::ok(body.as_bytes().to_vec()),
        );
        assert_eq!(
            check_account(&w.http, &w.cfg, &dev(), Some(&user())),
            AccountCheck {
                verdict: KeyCheck::Ok,
                quota: None,
                spent: false,
            },
            "{body}"
        );
    }
}

#[test]
fn a_closed_api_is_rate_limited_without_a_quota() {
    for status in [401u16, 423] {
        let w = w();
        w.server
            .mock(&user_infos_path(), MockResponse::status(status));
        assert_eq!(
            check_account(&w.http, &w.cfg, &dev(), Some(&user())),
            AccountCheck {
                verdict: KeyCheck::RateLimited,
                quota: None,
                spent: false,
            },
            "{status}"
        );
    }
}

#[test]
fn no_account_is_missing_without_a_request() {
    let w = w();
    assert_eq!(
        check_account(&w.http, &w.cfg, &dev(), None),
        AccountCheck {
            verdict: KeyCheck::Missing,
            quota: None,
            spent: false,
        }
    );
    assert_eq!(w.server.requests().len(), 0);
}

/// A user and password that cannot appear in a message by chance.
fn odd_user() -> UserCredentials {
    UserCredentials {
        user: Secret::new("zq-user-7781"),
        password: Secret::new("zq-pass-9924"),
    }
}

fn odd_run(w: &W) -> SourceError {
    let db = SystemDb::builtin();
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(odd_user()), w.cfg.clone());
    let rom = parse_name("Golden Sun (USA, Europe)", false);
    src.candidates(&ArtQuery {
        system: db.get("gba").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "Golden Sun (USA, Europe)",
        by_name: true,
        fuzzy: true,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 16,
        file_name: "Golden Sun (USA, Europe).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    })
    .unwrap_err()
}

fn assert_scrubbed(e: &SourceError) {
    let text = format!("{e} {e:?}");
    for leak in [
        "sspassword",
        "ssid",
        "devpassword",
        "devpw",
        "zq-user-7781",
        "zq-pass-9924",
    ] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
}

#[test]
fn errors_never_carry_credentials_whatever_failed() {
    // A server error: every title search answers 500.
    let w500 = w();
    let path = format!(
        "/ss/jeuRecherche.php?devid=dev&devpassword=devpw&softname={}&output=json&ssid=zq-user-7781&sspassword=zq-pass-9924&systemeid=12&recherche={}",
        enc(SOFTNAME),
        enc("Golden Sun")
    );
    w500.server.mock(&path, MockResponse::status(500));
    let e = odd_run(&w500);
    assert!(
        matches!(&e, SourceError::Net(NetError::Status { status: 500, .. })),
        "{e:?}"
    );
    assert_scrubbed(&e);

    // Offline: a port nobody listens on, and that the system gives to no
    // other test.
    let mut off = w();
    off.cfg.base = "http://127.0.0.1:1/ss".into();
    let e = odd_run(&off);
    assert!(
        matches!(&e, SourceError::Net(NetError::Offline(_))),
        "{e:?}"
    );
    assert_scrubbed(&e);

    // A host Coverly does not know.
    let mut other = w();
    other.cfg.base = "https://ss.mirror.example/api2".into();
    let e = odd_run(&other);
    assert!(
        matches!(&e, SourceError::Net(NetError::Unregistered(_))),
        "{e:?}"
    );
    assert_scrubbed(&e);
}

#[test]
fn the_last_quota_is_what_the_latest_answer_said() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    assert_eq!(src.last_quota(), None, "nothing asked yet");
    let db = SystemDb::builtin();
    let rom = parse_name("x", false);
    let h = hashes();
    src.candidates(&ArtQuery {
        system: db.get("gba").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "x",
        by_name: true,
        fuzzy: false,
        min_score: 65,
        max_candidates: 5,
        hash: Some(&h),
        size: 16,
        file_name: "Golden Sun (USA, Europe).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    })
    .unwrap();
    assert_eq!(
        src.last_quota(),
        Some(SsQuota {
            requests_today: 10,
            max_requests_per_day: 20000,
            max_threads: 3,
            ..SsQuota::default()
        })
    );
}

// --- Organise: optional online identification by CRC (Task 24) ---

fn zip_entry_path(sid: u32, inner: &str) -> String {
    format!(
        "/ss/jeuInfos.php?{}&systemeid={sid}&romtype=rom&romnom={}&romtaille=16&crc=ABCD1234",
        creds(),
        enc(inner)
    )
}

#[test]
fn identify_by_hash_returns_the_game_name() {
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let name = src
        .identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes())
        .unwrap();
    assert_eq!(name.as_deref(), Some("Golden Sun"));
    // Cached like every ScreenScraper answer: no second request.
    let again = src
        .identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes())
        .unwrap();
    assert_eq!(again.as_deref(), Some("Golden Sun"));
    assert_eq!(w.server.requests().len(), 1);
    // A ROM that was not hashed is never asked.
    assert_eq!(
        src.identify_by_hash(12, "x.gba", &HashOutcome::NameOnly)
            .unwrap(),
        None
    );
    assert_eq!(w.server.requests().len(), 1);
}

#[test]
fn the_lookup_asks_at_most_three_systems_and_never_when_quota_is_gone() {
    let db = SystemDb::builtin();
    let inner = "Golden Sun (USA, Europe).gba";
    let w1 = w();
    w1.server.serve_json(
        &zip_entry_path(12, inner),
        &fixture("jeu_infos_golden_sun.json"),
    );
    let src = ScreenScraperSource::new(&w1.http, &w1.cache, dev(), Some(user()), w1.cfg.clone());
    let lookup = ScreenScraperLookup::new(&src, &db);
    let systems: Vec<String> = ["nope", "fbneo", "gb", "gbc", "nes", "gba"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    // Unknown systems and systems without a ScreenScraper id are skipped;
    // only the first three with one are asked (gba is fourth: never).
    assert!(lookup
        .lookup(&systems, inner, "abcd1234", 16, None)
        .is_empty());
    let paths: Vec<String> = w1.server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(
        paths,
        vec![
            zip_entry_path(9, inner),
            zip_entry_path(10, inner),
            zip_entry_path(3, inner)
        ]
    );
    // The first hit wins and stops the lookup.
    let found = lookup.lookup(
        &["gba".to_string(), "gb".to_string()],
        inner,
        "abcd1234",
        16,
        None,
    );
    assert_eq!(found, vec![("gba".to_string(), "Golden Sun".to_string())]);
    assert_eq!(w1.server.hits(&zip_entry_path(12, inner)), 1);
    assert_eq!(w1.server.requests().len(), 4);
    // No candidate systems: nothing to bound the question, nothing asked.
    assert!(lookup.lookup(&[], inner, "abcd1234", 16, None).is_empty());
    assert_eq!(w1.server.requests().len(), 4);

    // A used-up quota: the first answer stops the source, the rest of the
    // run never asks again and the lookup answers nothing.
    let w = w();
    w.server
        .mock(&zip_entry_path(9, inner), MockResponse::status(430));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let lookup = ScreenScraperLookup::new(&src, &db);
    let gb_gbc = ["gb".to_string(), "gbc".to_string()];
    assert!(lookup
        .lookup(&gb_gbc, inner, "abcd1234", 16, None)
        .is_empty());
    assert_eq!(w.server.requests().len(), 1);
    assert!(lookup
        .lookup(&gb_gbc, "other.gb", "1234abcd", 16, None)
        .is_empty());
    assert_eq!(w.server.requests().len(), 1);
}

#[test]
fn organize_sends_md5_and_sha1() {
    let w = w();
    let db = SystemDb::builtin();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeu_infos_golden_sun.json"));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let HashOutcome::Content(h) = hashes() else {
        unreachable!()
    };
    let found = ScreenScraperLookup::new(&src, &db).lookup(
        &["gba".to_string()],
        "Golden Sun (USA, Europe).gba",
        "abcd1234",
        16,
        Some(&h),
    );
    assert_eq!(found, [("gba".to_string(), "Golden Sun".to_string())]);
    assert_eq!(w.server.requests()[0].path, jeu_infos_path());
}

/// A cover question for a PS2 disc whose header gave `serial`.
fn run_ps2(
    w: &W,
    serial: Option<&str>,
    gameid: Option<&str>,
) -> Result<Vec<coverly_core::sources::Candidate>, SourceError> {
    let db = SystemDb::builtin();
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let rom = parse_name("Game (USA)", false);
    let ids = coverly_core::identify::title_ids::TitleIds {
        serials: serial.into_iter().map(String::from).collect(),
        ..Default::default()
    };
    let ext: Vec<ExtId> = gameid
        .into_iter()
        .map(|v| ExtId {
            kind: ExtIdKind::Screenscraper,
            value: v.into(),
        })
        .collect();
    src.candidates(&ArtQuery {
        system: db.get("ps2").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "Game (USA)",
        by_name: false,
        fuzzy: false,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 16,
        file_name: "Game (USA).iso",
        rom_path: None,
        ext_ids: &ext,
        ids: Some(&ids),
        max_assets: 5,
        bezel: Default::default(),
    })
}

fn ps2_answer(system: &str) -> MockResponse {
    MockResponse::ok(golden_sun_with(|j| {
        j["systeme"]["id"] = system.into();
    }))
}

#[test]
fn known_gameid_is_asked_first() {
    let w = w();
    w.server.mock_prefix("/ss/jeuInfos.php", ps2_answer("58"));
    assert!(!run_ps2(&w, Some("SLUS-20002"), Some("3"))
        .unwrap()
        .is_empty());
    let reqs = w.server.requests();
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0].path.ends_with("&systemeid=58&gameid=3"));
}

#[test]
fn serial_is_asked_without_a_hash_and_its_game_id_is_remembered() {
    let w = w();
    w.server.mock_prefix("/ss/jeuInfos.php", ps2_answer("58"));
    let found = run_ps2(&w, Some("SLUS-20002"), None).unwrap();
    assert!(found
        .iter()
        .all(|c| c.kind == MatchKind::Canonical && c.score == 100));
    assert!(!found.is_empty());
    let first = w.server.requests()[0].path.clone();
    assert!(
        first.contains("&romtype=iso&") && first.contains("&serialnum=SLUS-20002"),
        "{first}"
    );
    assert!(!first.contains("crc="));
    // Another image of the same game asks nothing; once that answer is
    // gone, the game itself is asked for.
    run_ps2(&w, Some("SLUS-20002"), None).unwrap();
    assert_eq!(w.server.requests().len(), 1);
    w.cache.purge_kv("ss-game-3", None).unwrap();
    run_ps2(&w, Some("SLUS-20002"), None).unwrap();
    let reqs = w.server.requests();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[1].path.ends_with("&gameid=3"), "{}", reqs[1].path);
}

#[test]
fn serial_answer_of_another_system_is_refused() {
    let w = w();
    w.server.mock_prefix("/ss/jeuInfos.php", ps2_answer("12"));
    assert!(run_ps2(&w, Some("SLUS-20002"), None).unwrap().is_empty());
    // An odd serial is never sent.
    let before = w.server.requests().len();
    assert!(run_ps2(&w, Some("A&b=1"), None).unwrap().is_empty());
    assert_eq!(w.server.requests().len(), before);
}

#[test]
fn romtype_by_container() {
    for (name, dir, want) in [
        ("a.iso", false, "iso"),
        ("a.CHD", false, "iso"),
        ("a.sfc", false, "rom"),
        ("BLUS30443", true, "dossier"),
        ("noext", false, "rom"),
    ] {
        assert_eq!(romtype_of(name, dir), want, "{name}");
    }
}

fn with_errors(used: u64) -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&fixture("jeu_infos_golden_sun.json")).unwrap();
    v["response"]["ssuser"]["requestskotoday"] = used.to_string().into();
    v["response"]["ssuser"]["maxrequestskoperday"] = "2000".into();
    v.to_string()
}

fn title_search(src: &ScreenScraperSource) -> Result<usize, SourceError> {
    let db = SystemDb::builtin();
    let rom = parse_name("Metroid Fusion (USA)", false);
    src.candidates(&ArtQuery {
        system: db.get("gba").unwrap(),
        media: Media::Cover,
        canonical: None,
        rom: &rom,
        stem: "Metroid Fusion (USA)",
        by_name: true,
        fuzzy: false,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 16,
        file_name: "Metroid Fusion (USA).gba",
        rom_path: None,
        ext_ids: &[],
        ids: None,
        max_assets: 5,
        bezel: Default::default(),
    })
    .map(|c| c.len())
}

#[test]
fn near_the_error_limit_only_exact_questions_are_sent() {
    for (used, searches) in [(1_900, 1), (1_995, 0)] {
        let w = w();
        w.server
            .mock_prefix("/ss/jeuInfos.php", MockResponse::ok(with_errors(used)));
        let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
        src.identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes())
            .unwrap();
        let q = src.last_quota().unwrap();
        assert_eq!(
            (q.errors_today, q.max_errors_per_day),
            (Some(used), Some(2000))
        );
        match title_search(&src) {
            Ok(n) => assert_eq!((n, searches), (0, 1)),
            Err(e) => {
                assert!(matches!(e, SourceError::NotAsked { .. }), "{e}");
                assert_eq!(searches, 0);
            }
        }
        assert_eq!(w.server.requests().len(), 1 + searches, "{used}");
    }
}

#[test]
fn error_quota_used_up_stops_the_run() {
    let w = w();
    w.server
        .mock_prefix("/ss/jeuInfos.php", MockResponse::ok(with_errors(1_994)));
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    src.identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes())
        .unwrap();
    // A 404 carries no numbers: they are counted here.
    assert_eq!(title_search(&src).unwrap(), 0);
    assert_eq!(src.last_quota().unwrap().errors_today, Some(1_995));

    let w = w2(1_999);
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    src.identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes())
        .unwrap();
    assert!(!src.is_exhausted());
    let HashOutcome::Content(mut other) = hashes() else {
        unreachable!()
    };
    other.full.sha1 = "f".repeat(40);
    w.server
        .mock_prefix("/ss/jeuInfos.php", MockResponse::status(404));
    src.identify_by_hash(12, "x.gba", &HashOutcome::Content(other))
        .unwrap();
    assert!(src.is_exhausted());
}

/// The account answers, and that is not enough to go on with a fill: a
/// daily limit that is reached, or so near that nothing would be asked.
#[test]
fn an_account_check_says_when_a_daily_limit_is_reached() {
    let user_of = |today: u64, errors: u64| {
        MockResponse::ok(format!(
            r#"{{"response":{{"ssuser":{{"requeststoday":"{today}","maxrequestsperday":"20000",
            "maxthreads":"1","requestskotoday":"{errors}","maxrequestskoperday":"2000"}}}}}}"#
        ))
    };
    for (answer, verdict, spent) in [
        (user_of(1_234, 10), KeyCheck::Ok, false),
        (user_of(20_000, 10), KeyCheck::Ok, true),
        (user_of(1_234, 2_000), KeyCheck::Ok, true),
        (user_of(1_234, 1_996), KeyCheck::Ok, true),
        (MockResponse::status(430), KeyCheck::RateLimited, true),
        (MockResponse::status(431), KeyCheck::RateLimited, true),
        (MockResponse::status(423), KeyCheck::RateLimited, false),
    ] {
        let w = w();
        w.server.mock(&user_infos_path(), answer);
        let c = check_account(&w.http, &w.cfg, &dev(), Some(&user()));
        assert_eq!((c.verdict, c.spent), (verdict, spent), "{c:?}");
    }
}

/// A server whose answers say `used` questions had no answer today.
fn w2(used: u64) -> W {
    let w = w();
    w.server
        .mock_prefix("/ss/jeuInfos.php", MockResponse::ok(with_errors(used)));
    w
}

#[test]
fn a_429_is_retried_then_pauses() {
    let busy = || MockResponse::status(429).header("Retry-After", "0");
    let run = |answers: Vec<MockResponse>| {
        let w = w();
        let net = NetConfig {
            retries: 3,
            ..NetConfig::default()
        };
        let http = PoliteHttp::new(UreqHttp::new(&net), &net);
        w.server.mock_seq(&jeu_infos_path(), answers);
        let src = ScreenScraperSource::new(&http, &w.cache, dev(), Some(user()), w.cfg.clone());
        let r = src.identify_by_hash(12, "Golden Sun (USA, Europe).gba", &hashes());
        (r, w.server.requests().len())
    };
    let ok = MockResponse::ok(fixture("jeu_infos_golden_sun.json"));
    let (found, asked) = run(vec![busy(), busy(), ok]);
    assert_eq!((found.unwrap().as_deref(), asked), (Some("Golden Sun"), 3));
    let (paused, asked) = run(vec![busy()]);
    assert!(matches!(paused, Err(SourceError::Net(e)) if e.pauses()));
    assert_eq!(asked, 4);
}

/// The Golden Sun answer with `jeu` edited by `edit`.
fn golden_sun_with(edit: impl Fn(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value =
        serde_json::from_str(&fixture("jeu_infos_golden_sun.json")).unwrap();
    edit(&mut v["response"]["jeu"]);
    v.to_string()
}

#[test]
fn identify_by_hash_trusts_only_an_answer_for_the_asked_system_and_crc() {
    let inner = "Golden Sun (USA, Europe).gba";
    let zip = HashOutcome::ZipEntry {
        crc32: "abcd1234".into(),
        size: 16,
        inner_name: inner.into(),
        payload_sha1: None,
    };
    // Asked as Game Boy (9) but the server names a GBA game: the system is
    // the very question, so the answer says nothing about it.
    let w1 = w();
    w1.server.serve_json(
        &zip_entry_path(9, inner),
        &fixture("jeu_infos_golden_sun.json"),
    );
    let src = ScreenScraperSource::new(&w1.http, &w1.cache, dev(), Some(user()), w1.cfg.clone());
    assert_eq!(src.identify_by_hash(9, inner, &zip).unwrap(), None);

    // The server matched another ROM (by file name): its CRC differs.
    let w2 = w();
    w2.server.serve_json(
        &zip_entry_path(12, inner),
        &golden_sun_with(|j| {
            j["rom"] = serde_json::json!({ "romcrc": "11112222", "romfilename": inner })
        }),
    );
    let src = ScreenScraperSource::new(&w2.http, &w2.cache, dev(), Some(user()), w2.cfg.clone());
    assert_eq!(src.identify_by_hash(12, inner, &zip).unwrap(), None);

    // The same answer naming our CRC (any case) is trusted.
    let w3 = w();
    w3.server.serve_json(
        &zip_entry_path(12, inner),
        &golden_sun_with(|j| j["rom"] = serde_json::json!({ "romcrc": "AbCd1234" })),
    );
    let src = ScreenScraperSource::new(&w3.http, &w3.cache, dev(), Some(user()), w3.cfg.clone());
    assert_eq!(
        src.identify_by_hash(12, inner, &zip).unwrap().as_deref(),
        Some("Golden Sun")
    );
}

/// Real `jeuInfos` answers (public dumps of Sonic 3 and others) list
/// `fanart`, `video`, `video-normalized`, `steamgrid` and `themehs` with no
/// `region` and a `media=<type>` URL, and `box-2D` under ScreenScraper's own
/// `ss` region. Both are kept, region-agnostic, after every known region.
#[test]
fn media_without_a_region_or_with_an_unknown_region_are_region_agnostic() {
    use coverly_core::matching::{default_region_order, strategy_for, RankContext, StrategyKind};

    let w = w();
    let answer = golden_sun_with(|j| {
        let medias = j["medias"].as_array_mut().unwrap();
        medias.push(serde_json::json!({
            "type": "box-2D", "parent": "jeu", "format": "png",
            "url": "https://neoclone.screenscraper.fr/api2/mediaJeu.php?systemeid=12&jeuid=3&media=box-2D"
        }));
        // The same region-less media twice is kept once.
        medias.push(serde_json::json!({ "type": "box-2D", "parent": "jeu" }));
        medias.push(serde_json::json!({ "type": "box-2D", "parent": "jeu", "region": "ss" }));
        medias.push(serde_json::json!({ "type": "fanart", "parent": "jeu" }));
        medias.push(serde_json::json!({ "type": "ss", "parent": "jeu", "region": "" }));
        // Still refused: a region-less media of another parent or type.
        medias.push(serde_json::json!({ "type": "box-2D", "parent": "support" }));
        medias.push(serde_json::json!({ "type": "../box", "parent": "jeu" }));
    });
    w.server.serve_json(&jeu_infos_path(), &answer);
    let covers = run(&w, Media::Cover, Some(&hashes())).unwrap();
    let urls: Vec<&str> = covers.iter().map(|c| c.url.as_str()).collect();
    assert_eq!(covers.len(), 5, "us, eu, jp, ss and region-less: {urls:?}");
    let media_url = |m: &str| {
        format!(
            "{}/mediaJeu.php?systemeid=12&jeuid=3&media={}",
            w.cfg.base,
            enc(m)
        )
    };
    let bare = covers
        .iter()
        .find(|c| c.url == media_url("box-2D"))
        .expect("region-less box-2D, without a (region) suffix");
    assert!(bare.regions.is_empty());
    let own = covers
        .iter()
        .find(|c| c.url == media_url("box-2D(ss)"))
        .expect("box-2D of the ScreenScraper region");
    assert!(own.regions.is_empty());
    // Media with a region keep it and their `type(region)` URL.
    let us = covers.iter().find(|c| c.regions == [Region::Usa]).unwrap();
    assert_eq!(us.url, media_url("box-2D(us)"));

    // An empty region is no region: the screenshot list gains one entry.
    let shots = run(&w, Media::Screenshot, Some(&hashes())).unwrap();
    assert_eq!(shots.len(), 2);
    assert!(shots.iter().any(|c| c.url == media_url("ss")));

    // Ranked after every region of the order (the ROM's, wor, us, eu, jp).
    let rom = parse_name("Golden Sun (Japan)", false);
    let order = default_region_order();
    let sources = vec!["screenscraper".to_string()];
    let ctx = RankContext {
        rom_regions: &rom.regions,
        regions: &order,
        sources: &sources,
        embedded_first: false,
    };
    for kind in [StrategyKind::RomRegion, StrategyKind::Priority] {
        let ranked = strategy_for(kind).rank(&ctx, &covers);
        let last: Vec<bool> = ranked[3..]
            .iter()
            .map(|&i| covers[i].regions.is_empty())
            .collect();
        assert_eq!(last, [true, true], "{kind:?}");
        if kind == StrategyKind::RomRegion {
            assert_eq!(covers[ranked[0]].regions, [Region::Japan]);
        }
    }
}

#[test]
fn screenscraper_media_type_asks_flyers_for_the_arcade_family() {
    use coverly_core::systems::Family;
    // Spec 2026-10-26-pc-arcade P11: arcade covers, and those of the
    // arcade family (Type X has `arcade = false`), are flyers.
    let db = SystemDb::builtin();
    let arcade_like = |id: &str| {
        let s = db.get(id).unwrap();
        s.arcade || s.family == Family::Arcade
    };
    assert_eq!(
        media_type(Media::Cover, arcade_like("typex")),
        Some("flyer")
    );
    assert_eq!(media_type(Media::Cover, arcade_like("mame")), Some("flyer"));
    assert_eq!(
        media_type(Media::Cover, arcade_like("snes")),
        Some("box-2D")
    );
}

#[test]
fn a_typex_cover_is_the_flyer() {
    let w = w();
    let db = SystemDb::builtin();
    let typex = db.get("typex").unwrap();
    let sid = typex.screenscraper.unwrap();
    let path = format!(
        "/ss/jeuRecherche.php?{}&systemeid={sid}&recherche={}",
        creds(),
        enc("Raiden IV")
    );
    let body = r#"{"response":{"jeux":[{
        "id": "7",
        "noms": [{ "region": "wor", "text": "Raiden IV" }],
        "medias": [
            { "type": "box-2D", "parent": "jeu", "region": "jp" },
            { "type": "flyer", "parent": "jeu", "region": "jp" }
        ]
    }]}}"#;
    w.server.serve_json(&path, body);
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let rom = parse_name("Raiden IV (Type X)", false);
    let c = src
        .candidates(&ArtQuery {
            system: typex,
            media: Media::Cover,
            canonical: None,
            rom: &rom,
            stem: "Raiden IV (Type X)",
            by_name: true,
            fuzzy: true,
            min_score: 65,
            max_candidates: 5,
            hash: None,
            size: 0,
            file_name: "Raiden IV (Type X)",
            rom_path: None,
            ext_ids: &[],
            ids: None,
            max_assets: 5,
            bezel: Default::default(),
        })
        .unwrap();
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!(
        c[0].url,
        format!(
            "{}/mediaJeu.php?systemeid={sid}&jeuid=7&media={}",
            w.cfg.base,
            enc("flyer(jp)")
        )
    );
}

#[test]
fn wheel_hd_then_wheel_then_fanart_and_steamgrid_map() {
    assert_eq!(
        media_types(Media::Logo, false, BezelRatio::R16x9),
        ["wheel-hd", "wheel"]
    );
    assert_eq!(media_type(Media::Background, false), Some("fanart"));
    assert_eq!(media_type(Media::CoverWide, false), Some("steamgrid"));
    assert_eq!(media_type(Media::CoverSquare, false), None);
    assert_eq!(media_type(Media::Icon, false), None);
    let w = w();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeuinfos-media.json"));
    let logos = run(&w, Media::Logo, Some(&hashes())).unwrap();
    assert_eq!(logos.len(), 2, "wheel-hd us and eu; wheel only when no hd");
    assert!(logos.iter().all(|c| c.url.contains("media=wheel-hd")));
    assert!(logos.iter().all(|c| c.media == Media::Logo));
    let fanart = run(&w, Media::Background, Some(&hashes())).unwrap();
    assert_eq!(fanart.len(), 1);
    assert!(fanart[0].url.ends_with("media=fanart"));
    let wide = run(&w, Media::CoverWide, Some(&hashes())).unwrap();
    assert!(wide[0].url.ends_with("media=steamgrid"));
    // No square cover or icon in ScreenScraper.
    assert!(run(&w, Media::Icon, Some(&hashes())).unwrap().is_empty());
    // Without wheel-hd, wheel fills the logo slot.
    let w2 = super_w_without_hd();
    let logos = run(&w2, Media::Logo, Some(&hashes())).unwrap();
    assert_eq!(logos.len(), 1);
    assert!(logos[0].url.contains("media=wheel") && !logos[0].url.contains("wheel-hd"));
}

/// The answer of `jeuInfos.php` listing only `types`.
fn w_listing(types: &[&str]) -> W {
    let w = w();
    let body = golden_sun_with(|j| {
        j["medias"] = types
            .iter()
            .map(|t| serde_json::json!({"type": t, "parent": "jeu", "region": "wor"}))
            .collect();
    });
    w.server.serve_json(&jeu_infos_path(), &body);
    w
}

#[test]
fn box_support_and_bezel_types_map() {
    let w = w_listing(&[
        "box-2D-back",
        "box-2D-side",
        "support-texture",
        "marquee",
        "bezel-16-9",
    ]);
    for (media, want) in [
        (Media::BoxBack, "box-2D-back"),
        (Media::BoxSpine, "box-2D-side"),
        (Media::Physical, "support-texture"),
        (Media::Bezel, "bezel-16-9"),
    ] {
        let c = run(&w, media, Some(&hashes())).unwrap();
        assert_eq!(c.len(), 1, "{media:?}");
        assert!(c[0]
            .url
            .ends_with(&format!("&media={}", enc(&format!("{want}(wor)")))));
    }
    // Not listed: nothing is made up. A cabinet's marquee is not asked for
    // on a console.
    for media in [Media::Box3d, Media::Marquee] {
        assert!(run(&w, media, Some(&hashes())).unwrap().is_empty());
    }
    let r = BezelRatio::R4x3;
    assert_eq!(media_types(Media::Bezel, false, r), ["bezel-4-3"]);
    assert_eq!(
        media_types(Media::Marquee, true, r),
        ["marquee", "screenmarquee"]
    );
}

#[test]
fn size_and_format_go_on_the_request_and_apart_in_the_store() {
    let w = w_listing(&["box-2D"]);
    let c = run(&w, Media::Cover, Some(&hashes())).unwrap().remove(0);
    let src = ScreenScraperSource::new(&w.http, &w.cache, dev(), Some(user()), w.cfg.clone());
    let at = |w, h, format| {
        src.at_size(
            &c,
            &FetchHint {
                max_size: (w, h),
                format,
            },
        )
        .unwrap()
    };
    let small = at(320, 240, ImageFormat::Png);
    assert_ne!(small.url, c.url);
    assert_ne!(small.url, at(640, 480, ImageFormat::Png).url);
    assert_ne!(small.url, at(320, 240, ImageFormat::Jpg).url);
    w.server
        .mock_prefix("/ss/mediaJeu.php", MockResponse::ok(png_bytes(4, 4)));
    src.fetch(&small).unwrap();
    let sent = w.server.requests().pop().unwrap().path;
    assert!(
        sent.contains("&maxwidth=320&maxheight=240&outputformat=png&devid="),
        "{sent}"
    );
    src.fetch(&c).unwrap();
    assert!(!w.server.requests().pop().unwrap().path.contains("maxwidth"));
}

fn super_w_without_hd() -> W {
    let w = w();
    let mut v: serde_json::Value = serde_json::from_str(&fixture("jeuinfos-media.json")).unwrap();
    v["response"]["jeu"]["medias"]
        .as_array_mut()
        .unwrap()
        .retain(|m| m["type"] != "wheel-hd");
    w.server.serve_json(&jeu_infos_path(), &v.to_string());
    w
}

#[test]
fn old_ss_game_1_entries_are_not_read() {
    let w = w();
    // The key the old cache used for this ROM, with a game without media.
    let path = jeu_infos_path();
    let rest = path.split_once(&creds()).unwrap().1;
    let key = format!("{}/jeuInfos.php?{rest}|", w.cfg.base);
    w.cache
        .put_json(
            "ss-game-1",
            &key,
            &serde_json::json!({"id": "3", "names": [], "medias": []}),
            None,
        )
        .unwrap();
    w.server
        .serve_json(&jeu_infos_path(), &fixture("jeuinfos-media.json"));
    let logos = run(&w, Media::Logo, Some(&hashes())).unwrap();
    assert!(!logos.is_empty());
    assert_eq!(w.server.hits(&jeu_infos_path()), 1);
}
