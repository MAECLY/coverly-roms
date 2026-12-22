//! The ScreenScraper game sheet (tanda B spec B9): text fields of
//! `jeuInfos.php`, cached apart from the art answers, read leniently and
//! bounded. The fixture is synthetic (see its README).

use std::time::Duration;

use coverly_core::cache::Cache;
use coverly_core::credentials::{DevCredentials, Secret, UserCredentials};
use coverly_core::identify::hash::{Digests, HashOutcome, RomHashes};
use coverly_core::metadata::{FieldId, FieldValue, GameIdKind, PartialDate, SourceId};
use coverly_core::net::testing::MockServer;
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::sources::screenscraper::{parse_sheet, ScreenScraperSource, SsConfig};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/screenscraper/");
fn fixture(n: &str) -> String {
    std::fs::read_to_string(format!("{FIX}{n}")).unwrap()
}

fn hashes(crc: &str) -> HashOutcome {
    HashOutcome::Content(RomHashes {
        full: Digests {
            crc32: crc.into(),
            md5: "0123456789abcdef0123456789abcdef".into(),
            sha1: "0123456789abcdef0123456789abcdef01234567".into(),
            size: 16,
        },
        headerless: None,
        payload_sha1: None,
    })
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

fn source(w: &W, user: bool) -> ScreenScraperSource<'_> {
    let dev = DevCredentials::from_values(Some("dev"), Some("devpw")).unwrap();
    let user = user.then(|| UserCredentials {
        user: Secret::new("me"),
        password: Secret::new("mypw"),
    });
    ScreenScraperSource::new(&w.http, &w.cache, dev, user, w.cfg.clone())
}

/// Serves `body` for any `jeuInfos.php` request.
fn serve_any(w: &W, body: &str) {
    w.server.mock_prefix(
        "/ss/jeuInfos.php",
        coverly_core::net::testing::MockResponse::ok(body.as_bytes().to_vec())
            .header("Content-Type", "application/json"),
    );
}

fn value(rows: &[coverly_core::metadata::FieldRow], f: FieldId, q: &str) -> Option<FieldValue> {
    rows.iter()
        .find(|r| r.field == f && r.qualifier == q)
        .and_then(|r| r.value.clone())
}

#[test]
fn sheet_fields_are_read() {
    let v: serde_json::Value = serde_json::from_str(&fixture("jeu_infos_sheet.json")).unwrap();
    let sheet = parse_sheet(&v["response"]["jeu"]).unwrap();
    assert_eq!(sheet.game_id, "3");
    let (rows, ids) = sheet.rows(5, &[]);
    assert!(rows.iter().all(|r| r.source == SourceId::Screenscraper));
    assert_eq!(ids, vec![(GameIdKind::Screenscraper, "3".to_string())]);
    assert!(
        matches!(value(&rows, FieldId::Description, "en"), Some(FieldValue::Text { text }) if text.starts_with("An ancient evil"))
    );
    assert!(value(&rows, FieldId::Description, "fr").is_some());
    assert_eq!(
        value(&rows, FieldId::Publisher, ""),
        Some(FieldValue::List {
            items: vec!["Nintendo".into()]
        })
    );
    assert_eq!(
        value(&rows, FieldId::Developer, ""),
        Some(FieldValue::List {
            items: vec!["Camelot".into()]
        })
    );
    assert_eq!(
        value(&rows, FieldId::Players, ""),
        Some(FieldValue::Players { min: 1, max: 2 })
    );
    assert_eq!(
        value(&rows, FieldId::Rating, ""),
        Some(FieldValue::Score { score: 80 })
    );
    for (q, d) in [
        ("us", "2001-11-11"),
        ("eu", "2002-02-22"),
        ("jp", "2001-08-01"),
    ] {
        assert_eq!(
            value(&rows, FieldId::ReleaseDate, q),
            Some(FieldValue::Date {
                date: PartialDate::parse(d).unwrap()
            }),
            "{q}"
        );
    }
    assert_eq!(
        value(&rows, FieldId::Genres, ""),
        Some(FieldValue::List {
            items: vec!["Role Playing Game".into()]
        })
    );
    assert_eq!(
        value(&rows, FieldId::Series, ""),
        Some(FieldValue::Series {
            name: "Golden Sun".into(),
            number: None
        })
    );
    assert_eq!(
        value(&rows, FieldId::AgeRating, "esrb"),
        Some(FieldValue::Text { text: "E".into() })
    );
    assert_eq!(
        value(&rows, FieldId::AgeRating, "pegi"),
        Some(FieldValue::Text { text: "7".into() })
    );
    assert_eq!(
        value(&rows, FieldId::Title, ""),
        Some(FieldValue::Text {
            text: "Golden Sun".into()
        })
    );
    assert_eq!(
        value(&rows, FieldId::Region, ""),
        Some(FieldValue::List {
            items: vec!["usa".into(), "europe".into()]
        })
    );
    assert_eq!(
        value(&rows, FieldId::Language, ""),
        Some(FieldValue::List {
            items: vec!["en".into(), "fr".into(), "de".into()]
        })
    );
}

#[test]
fn hostile_sheet_is_bounded() {
    let mut v: serde_json::Value = serde_json::from_str(&fixture("jeu_infos_sheet.json")).unwrap();
    let jeu = &mut v["response"]["jeu"];
    jeu["synopsis"] =
        serde_json::json!([{ "langue": "en", "text": format!("A\u{7}{}", "x".repeat(1_000_000)) }]);
    jeu["dates"] = serde_json::Value::Array(
        (0..500)
            .map(|i| serde_json::json!({ "region": "us", "text": format!("{}-01-01", 1980 + i % 40) }))
            .collect(),
    );
    jeu["joueurs"] = serde_json::json!({ "text": "0" });
    jeu["note"] = serde_json::json!({ "text": "99" });
    jeu["editeur"] = serde_json::json!("Single string publisher");
    // A single object where a list is expected.
    jeu["classifications"] = serde_json::json!({ "type": "ESRB", "text": "T" });
    let sheet = parse_sheet(jeu).unwrap();
    assert!(sheet.synopsis[0].1.chars().count() <= 8_000);
    assert!(!sheet.synopsis[0].1.contains('\u{7}'));
    assert!(sheet.dates.len() <= 32);
    assert_eq!(sheet.players, None);
    assert_eq!(sheet.note, None);
    assert_eq!(sheet.publisher.as_deref(), Some("Single string publisher"));
    assert_eq!(
        sheet.classifications,
        vec![("esrb".to_string(), "T".to_string())]
    );
    let (rows, _) = sheet.rows(1, &[]);
    assert!(value(&rows, FieldId::Players, "").is_none());
    // A non-digit id refuses the whole answer.
    let mut bad = jeu.clone();
    bad["id"] = serde_json::json!("12; DROP");
    assert!(parse_sheet(&bad).is_none());
    assert!(parse_sheet(&serde_json::json!("nope")).is_none());
}

#[test]
fn answer_for_another_system_is_refused() {
    let w = w();
    serve_any(&w, &fixture("jeu_infos_sheet.json"));
    let src = source(&w, true);
    // The fixture is system 12; asked for system 13.
    assert!(src
        .sheet(
            13,
            "Golden Sun (USA, Europe).gba",
            Some(&hashes("abcd1234")),
            None,
            None
        )
        .unwrap()
        .is_none());
    // Another ROM's CRC.
    assert!(src
        .sheet(
            12,
            "Golden Sun (USA, Europe).gba",
            Some(&hashes("00000000")),
            None,
            None
        )
        .unwrap()
        .is_none());
    assert!(src
        .sheet(
            12,
            "Golden Sun (USA, Europe).gba",
            Some(&hashes("abcd1234")),
            None,
            None
        )
        .unwrap()
        .is_some());
}

#[test]
fn sheet_is_cached_and_asks_by_gameid_when_known() {
    let w = w();
    serve_any(&w, &fixture("jeu_infos_sheet.json"));
    let src = source(&w, true);
    assert!(src
        .sheet(12, "g.gba", None, Some("3"), None)
        .unwrap()
        .is_some());
    assert!(src
        .sheet(12, "g.gba", None, Some("3"), None)
        .unwrap()
        .is_some());
    let reqs = w.server.requests();
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0].path.contains("gameid=3"), "{}", reqs[0].path);
    assert!(!reqs[0].path.contains("crc="));
    // A garbage game id is never sent.
    assert!(src
        .sheet(12, "g.gba", None, Some("3&x=1"), None)
        .unwrap()
        .is_none());
    assert_eq!(w.server.requests().len(), 1);
}

#[test]
fn no_credentials_means_no_request() {
    let w = w();
    serve_any(&w, &fixture("jeu_infos_sheet.json"));
    let src = source(&w, false);
    assert!(src
        .sheet(12, "g.gba", Some(&hashes("abcd1234")), Some("3"), None)
        .unwrap()
        .is_none());
    assert!(w.server.requests().is_empty());
    // Nothing to ask with: no request either.
    let src = source(&w, true);
    assert!(src.sheet(12, "g.gba", None, None, None).unwrap().is_none());
    assert!(w.server.requests().is_empty());
}

#[test]
fn a_disc_sheet_is_asked_by_its_serial() {
    let w = w();
    serve_any(&w, &fixture("jeu_infos_sheet.json"));
    let src = source(&w, true);
    let by = |sid| {
        src.sheet(sid, "g.iso", None, None, Some("SLUS-20002"))
            .unwrap()
    };
    assert!(by(12).is_some());
    assert!(w.server.requests()[0].path.contains("serialnum=SLUS"));
    assert!(by(58).is_none(), "another system's game");
}
