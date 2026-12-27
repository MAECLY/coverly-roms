mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::gather::{
    gather, merge_candidates, select_targets, GatherOptions, Scope, TargetFilter,
};
use coverly_core::identify::dat::DatStore;
use coverly_core::identify::names::Region::{self, *};
use coverly_core::identify::{Identifier, IdentifyOptions, MatchMethod};
use coverly_core::net::testing::MockServer;
use coverly_core::net::{NetConfig, NetError, PoliteHttp, UreqHttp};
use coverly_core::profiles::Media;
use coverly_core::progress::NoProgress;
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::{
    ArtQuery, ArtSource, Candidate, MatchKind, SourceError, SourceTrouble, TroubleKind,
};
use coverly_core::systems::{System, SystemDb};

fn cand(source: &str, name: &str, regions: &[Region], url: &str) -> Candidate {
    Candidate {
        source: source.into(),
        media: Media::Cover,
        name: name.into(),
        url: url.into(),
        fallback_url: None,
        regions: regions.to_vec(),
        kind: MatchKind::TitleExact,
        score: 95,
        votes: None,
        consensus: 1,
        origin: Some(format!("{source}:{url}")),
        ..Default::default()
    }
}

/// An in-memory source: fixed candidates or a fixed error, counting calls.
struct Fake {
    id: &'static str,
    cands: Vec<Candidate>,
    err: Option<fn() -> SourceError>,
    calls: AtomicUsize,
}

impl Fake {
    fn ok(id: &'static str, cands: Vec<Candidate>) -> Fake {
        Fake {
            id,
            cands,
            err: None,
            calls: AtomicUsize::new(0),
        }
    }
    fn failing(id: &'static str, err: fn() -> SourceError) -> Fake {
        Fake {
            id,
            cands: vec![],
            err: Some(err),
            calls: AtomicUsize::new(0),
        }
    }
}

impl ArtSource for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn candidates(&self, _: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.err {
            Some(e) => Err(e()),
            None => Ok(self.cands.clone()),
        }
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

fn three_roms() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().unwrap();
    common::mkdir(dir.path(), "anbernic");
    for f in [
        "Golden Sun (USA).gba",
        "Advance Wars (USA).gba",
        "Mother 3 (Japan).gba",
    ] {
        common::write(dir.path(), &format!("ROMS/GBA/{f}"), f);
    }
    dir
}

fn run(sources: &[&dyn ArtSource], consensus: bool) -> coverly_core::gather::Gathered {
    run_on(sources, consensus, &Cache::in_memory().unwrap(), true)
}

/// One gather over three fresh ROMs with `cache` (shared between runs).
fn run_on(
    sources: &[&dyn ArtSource],
    consensus: bool,
    cache: &Cache,
    refresh: bool,
) -> coverly_core::gather::Gathered {
    let lib = three_roms();
    let server = MockServer::start();
    let cfg = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    let http = PoliteHttp::new(UreqHttp::new(&cfg), &cfg);
    let dats = DatStore::new(&http, cache, server.base());
    let identifier = Identifier::new(
        cache,
        &dats,
        IdentifyOptions {
            method: MatchMethod::NameOnly,
            arcade_translation: false,
            ..IdentifyOptions::default()
        },
    );
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let targets = select_targets(
        &art,
        &TargetFilter {
            systems: vec![],
            media: vec![Media::Cover],
            scope: Scope::Missing,
        },
    );
    let opts = GatherOptions {
        consensus,
        refresh,
        ..GatherOptions::default()
    };
    gather(
        &targets,
        &db,
        sources,
        &identifier,
        cache,
        &opts,
        &NoProgress,
        &AtomicBool::new(false),
    )
}

#[test]
fn candidates_from_all_sources_are_merged_with_provenance() {
    let a = Fake::ok(
        "libretro",
        vec![cand("libretro", "Golden Sun (USA)", &[Usa], "https://l/1")],
    );
    let b = Fake::ok(
        "steamgriddb",
        vec![cand("steamgriddb", "Golden Sun", &[], "https://s/1")],
    );
    let g = run(&[&a, &b], false);
    for item in &g.items {
        let c = &item.candidates[&Media::Cover];
        let sources: Vec<&str> = c.iter().map(|c| c.source.as_str()).collect();
        assert!(sources.contains(&"libretro") && sources.contains(&"steamgriddb"));
        assert!(c
            .iter()
            .all(|c| c.origin.as_deref() == Some(&format!("{}:{}", c.source, c.url)[..])));
    }
}

#[test]
fn a_repeated_image_of_one_source_is_kept_once() {
    let mut all = vec![
        cand("libretro", "A (USA)", &[Usa], "https://l/a"),
        cand("libretro", "A (USA)", &[Usa], "https://l/a"),
        cand("steamgriddb", "A", &[], "https://l/a"),
    ];
    merge_candidates(&mut all, false);
    assert_eq!(
        all.len(),
        2,
        "same URL from another source is another candidate"
    );
}

#[test]
fn cross_source_consensus_counts_other_sources_in_an_overlapping_region() {
    let mut all = vec![
        cand(
            "libretro",
            "Golden Sun (USA, Europe)",
            &[Usa, Europe],
            "https://l/ue",
        ),
        cand("libretro", "Golden Sun (Japan)", &[Japan], "https://l/j"),
        cand("screenscraper", "Golden Sun", &[Usa], "https://ss/us"),
        cand("screenscraper", "Golden Sun", &[Europe], "https://ss/eu"),
        cand("steamgriddb", "Golden Sun", &[], "https://s/1"),
    ];
    merge_candidates(&mut all, true);
    let get = |url: &str| all.iter().find(|c| c.url == url).unwrap().consensus;
    assert_eq!(
        get("https://l/ue"),
        2,
        "screenscraper agrees once (a source counts once)"
    );
    assert_eq!(get("https://l/j"), 1);
    assert_eq!(get("https://ss/us"), 2);
    assert_eq!(get("https://s/1"), 1, "no region: no agreement");
    let mut off = vec![
        cand("libretro", "Golden Sun (USA)", &[Usa], "https://l/u"),
        cand("screenscraper", "Golden Sun", &[Usa], "https://ss/u"),
    ];
    merge_candidates(&mut off, false);
    assert!(
        off.iter().all(|c| c.consensus == 1),
        "only measured for Popularity"
    );
}

#[test]
fn a_source_with_a_refused_key_is_asked_once_and_the_others_still_answer() {
    let lib = Fake::ok(
        "libretro",
        vec![cand("libretro", "Golden Sun (USA)", &[Usa], "https://l/1")],
    );
    let sgdb = Fake::failing("steamgriddb", || SourceError::Auth {
        source: "steamgriddb".into(),
        status: 401,
    });
    let g = run(&[&lib, &sgdb], false);
    assert_eq!(sgdb.calls.load(Ordering::SeqCst), 1);
    assert_eq!(g.paused, None);
    assert_eq!(
        g.warnings
            .iter()
            .filter(|w| w.contains("steamgriddb refused access"))
            .count(),
        1
    );
    assert_eq!(g.items.len(), 3);
    assert!(g
        .items
        .iter()
        .all(|i| !i.candidates[&Media::Cover].is_empty()));
}

#[test]
fn a_rate_limit_from_any_source_pauses() {
    let lib = Fake::ok(
        "libretro",
        vec![cand("libretro", "Golden Sun (USA)", &[Usa], "https://l/1")],
    );
    let sgdb = Fake::failing("steamgriddb", || {
        NetError::RateLimited {
            host: "www.steamgriddb.com".into(),
            status: 429,
        }
        .into()
    });
    let g = run(&[&lib, &sgdb], false);
    assert!(g.paused.unwrap().contains("HTTP 429"));
    assert_eq!(g.items.len(), 1);
}

#[test]
fn per_rom_errors_of_several_sources_are_all_kept() {
    let a = Fake::failing("libretro", || SourceError::NotFound("https://l/x".into()));
    let b = Fake::failing("screenscraper", || SourceError::BadResponse {
        source: "screenscraper".into(),
        detail: "not JSON".into(),
    });
    let g = run(&[&a, &b], false);
    let e = &g.items[0].errors[&Media::Cover];
    assert!(
        e.contains("no image at https://l/x") && e.contains("not JSON"),
        "{e}"
    );
}

#[test]
fn source_wide_refusals_are_recorded_as_troubles_beside_unchanged_warnings() {
    let lib = Fake::ok(
        "libretro",
        vec![cand("libretro", "Golden Sun (USA)", &[Usa], "https://l/1")],
    );
    let sgdb = Fake::failing("steamgriddb", || SourceError::MissingKey {
        source: "steamgriddb".into(),
    });
    let ss = Fake::failing("screenscraper", || SourceError::Exhausted {
        source: "screenscraper".into(),
        status: 430,
    });
    let other = Fake::failing("thegamesdb", || SourceError::Auth {
        source: "thegamesdb".into(),
        status: 401,
    });
    let g = run(&[&lib, &sgdb, &ss, &other], false);
    // Captured from the code before troubles existed: the strings stay.
    let golden = [
        "steamgriddb needs an API key; skipped",
        "screenscraper daily quota used up (HTTP 430); skipped for this run",
        "thegamesdb refused access (HTTP 401): check the key or account",
    ];
    assert_eq!(g.warnings, golden);
    let trouble = |source: &str, kind| SourceTrouble {
        source: source.into(),
        kind,
    };
    assert_eq!(
        g.troubles,
        vec![
            trouble("steamgriddb", TroubleKind::MissingKey),
            trouble("screenscraper", TroubleKind::Exhausted),
            trouble("thegamesdb", TroubleKind::Auth),
        ],
        "one per source, like the warnings"
    );
    assert_eq!(
        g.answered.iter().map(String::as_str).collect::<Vec<_>>(),
        ["libretro"]
    );
    let json = serde_json::to_value(&g).unwrap();
    assert_eq!(json["troubles"][0]["kind"], "missing-key");
}

#[test]
fn a_run_without_troubles_serialises_as_before() {
    let lib = Fake::failing("libretro", || SourceError::NotFound("https://l/x".into()));
    let g = run(&[&lib], false);
    assert!(g.troubles.is_empty() && g.answered.is_empty());
    let json = serde_json::to_value(&g).unwrap();
    assert!(json.get("troubles").is_none() && json.get("answered").is_none());
}

#[test]
fn a_run_served_from_the_cache_marks_no_source_as_answered() {
    let lib = Fake::ok(
        "steamgriddb",
        vec![cand("steamgriddb", "Golden Sun", &[], "https://s/1")],
    );
    let cache = Cache::in_memory().unwrap();
    let first = run_on(&[&lib], false, &cache, false);
    assert_eq!(lib.calls.load(Ordering::SeqCst), 3);
    assert!(first.answered.contains("steamgriddb"));
    // Every list is cached now: the source is never asked, so the run
    // says nothing about whether it still answers (spec D29).
    let again = run_on(&[&lib], false, &cache, false);
    assert_eq!(lib.calls.load(Ordering::SeqCst), 3, "served from the cache");
    assert!(again.answered.is_empty(), "{:?}", again.answered);
    assert!(!again.items.is_empty());
}

#[test]
fn a_question_not_asked_is_said_once_and_never_kept_as_no_art() {
    let cache = Cache::in_memory().unwrap();
    let held = Fake::failing("screenscraper", || SourceError::NotAsked {
        source: "screenscraper".into(),
    });
    let g = run_on(&[&held], false, &cache, false);
    assert_eq!(held.calls.load(Ordering::SeqCst), 3, "asked for every game");
    assert_eq!(g.warnings.len(), 1, "{:?}", g.warnings);
    assert!(g.warnings[0].contains("3 games"), "{:?}", g.warnings);
    // Whoever reads the result is told of the limit, not of an outage.
    assert_eq!(
        g.troubles,
        [SourceTrouble {
            source: "screenscraper".into(),
            kind: TroubleKind::Exhausted,
        }]
    );
    assert!(g.answered.is_empty());
    // The next day it answers, and the same games are asked for.
    let back = Fake::ok(
        "screenscraper",
        vec![cand("screenscraper", "Golden Sun", &[], "https://s/1")],
    );
    let g = run_on(&[&back], false, &cache, false);
    assert_eq!(back.calls.load(Ordering::SeqCst), 3);
    assert!(g
        .items
        .iter()
        .all(|i| i.candidates[&Media::Cover].len() == 1));
}

/// Answers from a kept list while its other listings cannot be read.
struct HalfDown(std::sync::atomic::AtomicBool);

impl ArtSource for HalfDown {
    fn id(&self) -> &str {
        "libretro"
    }
    fn candidates(&self, _: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        Ok(vec![cand(
            "libretro",
            "Golden Sun (USA)",
            &[Usa],
            "https://l/1",
        )])
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        if self.0.load(Ordering::SeqCst) {
            return Err(SourceError::NotResponding {
                source: "libretro".into(),
            });
        }
        Ok(true)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

#[test]
fn a_popularity_counted_during_an_outage_is_not_kept() {
    let src = HalfDown(true.into());
    let cache = Cache::in_memory().unwrap();
    let count =
        |g: &coverly_core::gather::Gathered| g.items[0].candidates[&Media::Cover][0].consensus;
    let g = run_on(&[&src], true, &cache, false);
    assert_eq!(count(&g), 1);
    src.0.store(false, Ordering::SeqCst);
    let g = run_on(&[&src], true, &cache, false);
    assert!(count(&g) > 1, "counted again once the listings are back");
}
