//! GameTDB images: which addresses are planned, that planning asks for
//! nothing, and what a missing image does. The image host was never asked
//! by an agent (its robots rules refuse it): everything here is hand made.

use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use coverly_core::identify::names::{parse_name, Region};
use coverly_core::identify::title_ids::TitleIds;
use coverly_core::matching::{default_region_order, RegionPref};
use coverly_core::metadata::gametdb_store::GametdbStore;
use coverly_core::net::testing::{png_bytes, MockResponse, MockServer};
use coverly_core::net::{Limiter, NetConfig, PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::sources::gametdb::{cut_wrap, GametdbSource, WrapPart, ID};
use coverly_core::sources::{ArtQuery, ArtSource, Candidate, SourceError};
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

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

    fn source(&self, limiter: Arc<Limiter>, regions: &[RegionPref]) -> GametdbSource<'_> {
        GametdbSource::new(
            &self.http,
            self.dir.path(),
            limiter,
            &self.server.base(),
            regions,
        )
    }

    fn quick(&self) -> GametdbSource<'_> {
        self.source(Limiter::new(1, Duration::ZERO), &default_region_order())
    }
}

fn ask(src: &GametdbSource, system: &str, media: Media, serial: Option<&str>) -> Vec<Candidate> {
    let db = SystemDb::builtin();
    let rom = parse_name("Test Game (USA)", false);
    let ids = TitleIds {
        serials: serial.map(str::to_string).into_iter().collect(),
        ..TitleIds::default()
    };
    src.candidates(&ArtQuery {
        system: db.get(system).unwrap(),
        media,
        canonical: None,
        rom: &rom,
        stem: "Test Game (USA)",
        by_name: true,
        fuzzy: true,
        min_score: 65,
        max_candidates: 5,
        hash: None,
        size: 0,
        file_name: "Test Game (USA).iso",
        rom_path: None,
        ext_ids: &[],
        ids: Some(&ids),
        max_assets: 5,
        bezel: Default::default(),
    })
    .unwrap()
}

#[test]
fn planning_sends_no_request() {
    let f = Fx::new();
    let src = f.quick();
    for media in Media::ALL {
        ask(&src, "wii", media, Some("RTSE01"));
    }
    assert!(f.server.requests().is_empty());
    assert_eq!(
        std::fs::read_dir(f.dir.path()).unwrap().count(),
        0,
        "the lists are not created by looking"
    );
}

#[test]
fn cover_urls_follow_the_region_order() {
    let f = Fx::new();
    let order = |r: &[Region]| -> String {
        let prefs: Vec<_> = r.iter().map(|r| RegionPref::Region(*r)).collect();
        let src = f.source(Limiter::new(1, Duration::ZERO), &prefs);
        let c = ask(&src, "wii", Media::Cover, Some("RTSE01"));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].source, ID);
        assert_eq!(c[0].regions, r[..1]);
        c[0].url.replace(&f.server.base(), "")
    };
    use Region::*;
    assert_eq!(
        order(&[Usa, Europe, Japan]),
        "/wii/cover/US/RTSE01.png#or=EN,JA"
    );
    assert_eq!(
        order(&[Japan, Usa, Europe]),
        "/wii/cover/JA/RTSE01.png#or=US,EN"
    );
    // The game's own region first, where the person's order says so.
    let c = ask(&f.quick(), "ps3", Media::Cover, Some("BLUS-30443"));
    assert!(
        c[0].url.contains("/ps3/coverM/US/BLUS30443.jpg#or="),
        "{}",
        c[0].url
    );
}

#[test]
fn not_found_tries_the_next_url() {
    let f = Fx::new();
    let png = png_bytes(160, 224);
    f.server
        .mock("/wii/cover/JA/RTSE01.png", MockResponse::ok(png.clone()));
    let src = f.quick();
    let c = ask(&src, "wii", Media::Cover, Some("RTSE01"));
    assert_eq!(src.fetch(&c[0]).unwrap(), png);
    let asked: Vec<_> = f.server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(
        asked,
        [
            "/wii/cover/US/RTSE01.png",
            "/wii/cover/EN/RTSE01.png",
            "/wii/cover/JA/RTSE01.png"
        ]
    );
    // None there: an image that is missing, not a failure of the source.
    let c = ask(&src, "wii", Media::Physical, Some("RTSE01"));
    assert!(matches!(src.fetch(&c[0]), Err(SourceError::NotFound(_))));
}

#[test]
fn an_id_that_is_not_plain_or_missing_gives_no_candidate() {
    let f = Fx::new();
    let src = f.quick();
    for bad in ["RT/E01", "RTSE.1", "../../", "RTSÉ01", "RTSE0", "RTSE011"] {
        assert!(
            ask(&src, "wii", Media::Cover, Some(bad)).is_empty(),
            "{bad}"
        );
    }
    assert!(ask(&src, "wii", Media::Cover, None).is_empty());
    // A type GameTDB does not have.
    assert!(ask(&src, "wii", Media::Background, Some("RTSE01")).is_empty());
}

#[test]
fn a_four_character_code_needs_the_list() {
    let f = Fx::new();
    assert!(ask(&f.quick(), "wii", Media::Cover, Some("RTSE")).is_empty());
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("wiitdb.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(
        &mut z,
        b"<datafile><game name=\"T\"><id>RTSE01</id><type/><region>NTSC-U</region></game></datafile>",
    )
    .unwrap();
    f.server.mock(
        "/wiitdb.zip",
        MockResponse::ok(z.finish().unwrap().into_inner()),
    );
    GametdbStore::open(f.dir.path(), &f.server.base())
        .unwrap()
        .ensure(&f.http, "wii", 1_800_000_000, true)
        .unwrap();
    let c = ask(&f.quick(), "wii", Media::Cover, Some("RTSE"));
    assert!(c[0].url.contains("/RTSE01.png"), "{}", c[0].url);
}

#[test]
fn images_wait_between_requests() {
    let f = Fx::new();
    let src = f.source(
        Limiter::new(1, Duration::from_millis(20)),
        &default_region_order(),
    );
    let c = ask(&src, "wii", Media::Cover, Some("RTSE01"));
    let start = Instant::now();
    let _ = src.fetch(&c[0]);
    let asked = f.server.requests().len() as u32;
    assert_eq!(asked, 3);
    assert!(start.elapsed() >= Duration::from_millis(20) * (asked - 1));
}

#[test]
fn an_address_this_source_did_not_write_is_refused() {
    let f = Fx::new();
    let src = f.quick();
    let base = f.server.base();
    for url in [
        "https://example.com/wii/cover/US/RTSE01.png".to_string(),
        format!("{base}/wii/cover/US/../../x.png"),
        format!("{base}/wii/secret/US/RTSE01.png"),
        format!("{base}/wii/cover/US/RTSE01.png#or=../.."),
        format!("{base}/wii/cover/US/RTSE01.php"),
    ] {
        let c = Candidate {
            source: ID.into(),
            url,
            ..Candidate::default()
        };
        assert!(
            matches!(src.fetch(&c), Err(SourceError::NotFound(_))),
            "{}",
            c.url
        );
    }
    assert!(f.server.requests().is_empty());
}

fn size(png: &[u8]) -> (u32, u32) {
    coverly_core::image::probe_dimensions(png).unwrap()
}

#[test]
fn wrap_is_cut_into_back_and_spine() {
    // A DVD case is 273 x 183 mm: ten pixels each is easy to check.
    let wrap = png_bytes(2730, 1830);
    assert_eq!(
        size(&cut_wrap(&wrap, WrapPart::Back).unwrap()),
        (1295, 1830)
    );
    assert_eq!(
        size(&cut_wrap(&wrap, WrapPart::Spine).unwrap()),
        (140, 1830)
    );
    // Another shape is another kind of box.
    for (w, h) in [(1000, 1000), (1700, 1000), (1000, 1500)] {
        assert_eq!(cut_wrap(&png_bytes(w, h), WrapPart::Back), None, "{w}x{h}");
    }
    assert_eq!(cut_wrap(b"<html>", WrapPart::Back), None);

    let f = Fx::new();
    f.server.mock(
        "/wii/coverfullHQ/US/RTSE01.png",
        MockResponse::ok(png_bytes(1024, 686)),
    );
    let src = f.quick();
    let back = &ask(&src, "gamecube", Media::BoxBack, Some("RTSE01"))[0];
    let spine = &ask(&src, "gamecube", Media::BoxSpine, Some("RTSE01"))[0];
    assert_ne!(back.url, spine.url, "each is kept on its own");
    assert_eq!(size(&src.fetch(back).unwrap()), (486, 686));
    assert_eq!(size(&src.fetch(spine).unwrap()), (52, 686));
}

#[test]
fn a_fill_uses_gametdb_only_when_it_is_on() {
    use coverly_core::credentials::SourceKeys;
    use coverly_core::fill::{Endpoints, FillEnv};
    let f = Fx::new();
    let cache = coverly_core::cache::Cache::in_memory().unwrap();
    let endpoints = Endpoints {
        gametdb_art: f.server.base(),
        ..Endpoints::default()
    };
    let keys = SourceKeys::default();
    let env = FillEnv {
        cache: &cache,
        http: &f.http,
        endpoints: &endpoints,
        cache_dir: f.dir.path(),
        data_dir: Path::new("/nowhere"),
        keys: &keys,
    };
    let all = env.sources(false, 0);
    let ids = |on: &[&str]| -> Vec<String> {
        let on: Vec<String> = on.iter().map(|s| s.to_string()).collect();
        let (s, warnings) = all.enabled(&on);
        assert!(warnings.is_empty(), "{warnings:?}");
        s.iter().map(|s| s.id().to_string()).collect()
    };
    assert_eq!(ids(&["libretro"]), ["libretro"]);
    assert_eq!(ids(&["libretro", "gametdb"]), ["libretro", "gametdb"]);
    assert!(
        all.by_id("gametdb").is_some(),
        "a saved plan can be applied"
    );
}

#[test]
fn a_failing_server_gets_one_request_per_turn() {
    let f = Fx::new();
    f.server
        .mock_prefix("/wii/cover/", MockResponse::status(503));
    let cfg = NetConfig {
        retries: 3,
        min_interval: Duration::ZERO,
        backoff_base: Duration::ZERO,
        ..NetConfig::default()
    };
    let eager = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
    let src = GametdbSource::new(
        &eager,
        f.dir.path(),
        Limiter::new(1, Duration::ZERO),
        &f.server.base(),
        &default_region_order(),
    );
    let c = ask(&src, "wii", Media::Cover, Some("RTSE01"));
    assert!(src.fetch(&c[0]).is_err());
    assert_eq!(f.server.requests().len(), 1);
}

#[test]
fn a_stopped_job_does_not_wait_its_turns() {
    let f = Fx::new();
    // An hour between two requests: the test ends only if nobody waits it.
    let src = f.source(
        Limiter::new(1, Duration::from_secs(3600)),
        &default_region_order(),
    );
    let c = ask(&src, "wii", Media::Cover, Some("RTSE01"));
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let waits: Vec<_> = (0..4)
            .map(|_| s.spawn(|| src.fetch_unless(&c[0], &|| stop.load(Ordering::SeqCst))))
            .collect();
        while f.server.requests().is_empty() {
            std::thread::yield_now();
        }
        stop.store(true, Ordering::SeqCst);
        for w in waits {
            assert!(matches!(w.join().unwrap(), Err(SourceError::Stopped)));
        }
    });
    assert_eq!(f.server.requests().len(), 1, "the first language only");
}
