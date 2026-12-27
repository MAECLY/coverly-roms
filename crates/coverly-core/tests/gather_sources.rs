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
use coverly_core::progress::{Ending, NoProgress, PauseKind, ProgressEvent, ProgressSink};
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
    let go = AtomicBool::new(false);
    let opts = GatherOptions {
        consensus,
        refresh,
        ..GatherOptions::default()
    };
    run_with(sources, &[Media::Cover], opts, cache, &NoProgress, &go)
}

/// The same, heard by `progress` and stopped by `cancel`.
fn run_saying(
    sources: &[&dyn ArtSource],
    progress: &dyn ProgressSink,
    cancel: &AtomicBool,
) -> coverly_core::gather::Gathered {
    let (cache, opts) = (Cache::in_memory().unwrap(), GatherOptions::default());
    run_with(sources, &[Media::Cover], opts, &cache, progress, cancel)
}

fn run_with(
    sources: &[&dyn ArtSource],
    media: &[Media],
    opts: GatherOptions,
    cache: &Cache,
    progress: &dyn ProgressSink,
    cancel: &AtomicBool,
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
    let mut targets = select_targets(
        &art,
        &TargetFilter {
            systems: vec![],
            media: vec![Media::Cover],
            scope: Scope::Missing,
        },
    );
    for t in &mut targets {
        t.media = media.to_vec();
    }
    gather(
        &targets,
        &db,
        sources,
        &identifier,
        cache,
        &opts,
        progress,
        cancel,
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

type Outage = (&'static str, fn() -> SourceError, TroubleKind);

/// Every way a server stops answering, and the trouble each one is.
fn outages() -> Vec<Outage> {
    vec![
        ("429", || limited(Some(3600)), TroubleKind::Limited),
        (
            "refused",
            || NetError::Offline("connection refused".into()).into(),
            TroubleKind::NotResponding,
        ),
        (
            "timeout",
            || NetError::Timeout.into(),
            TroubleKind::NotResponding,
        ),
        (
            "closed",
            || SourceError::Closed {
                source: "b".into(),
                status: 423,
            },
            TroubleKind::Closed,
        ),
    ]
}

fn limited(secs: Option<u64>) -> SourceError {
    NetError::RateLimited {
        host: "h".into(),
        status: 429,
        retry_after: secs.map(std::time::Duration::from_secs),
    }
    .into()
}

fn one(id: &'static str) -> Fake {
    Fake::ok(
        id,
        vec![cand(
            id,
            "Golden Sun (USA)",
            &[Usa],
            &format!("https://{id}/1"),
        )],
    )
}

/// Games on this computer: it always answers.
struct AtHand;

impl ArtSource for AtHand {
    fn id(&self) -> &str {
        "embedded"
    }
    fn is_local(&self) -> bool {
        true
    }
    fn candidates(&self, _: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        Ok(vec![cand("embedded", "x", &[], "embedded:x")])
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

#[test]
fn a_source_that_stops_answering_does_not_stop_the_others() {
    for (name, err, kind) in outages() {
        for first in [true, false] {
            let (good, bad) = (one("a"), Fake::failing("b", err));
            let g = match first {
                true => run(&[&bad, &good], false),
                false => run(&[&good, &bad], false),
            };
            assert_eq!(g.paused, None, "{name}");
            assert_eq!(g.items.len(), 3, "{name}");
            assert_eq!(good.calls.load(Ordering::SeqCst), 3, "{name}");
            assert_eq!(bad.calls.load(Ordering::SeqCst), 1, "{name}: set aside");
            assert_eq!(g.warnings.len(), 1, "{name}: {:?}", g.warnings);
            assert!(g.warnings[0].contains('b'), "{name}: {:?}", g.warnings);
            let trouble = SourceTrouble {
                source: "b".into(),
                kind,
            };
            assert_eq!(g.troubles, [trouble], "{name}");
            assert_eq!(g.unanswered.len(), 3, "{name}: nobody reads it as no art");
            assert!(g.asked_at.contains_key("b"), "{name}");
        }
    }
}

#[test]
fn the_run_pauses_when_no_online_source_is_left() {
    for (name, err, _) in outages() {
        let (a, b) = (Fake::failing("a", err), Fake::failing("b", err));
        let g = run(&[&AtHand, &a, &b], false);
        assert!(
            g.paused.is_some(),
            "{name}: the games themselves do not count"
        );
        assert!(g.pause_kind.is_some(), "{name}");
        assert_eq!(g.items.len(), 1, "{name}");
        let item = &g.items[0];
        assert!(!item.candidates.contains_key(&Media::Cover), "{name}");
        assert!(item.errors[&Media::Cover].starts_with("paused: "), "{name}");
        assert_eq!(g.unanswered.len(), 1);
    }
}

#[test]
fn a_run_without_a_connection_says_so() {
    let refused = || NetError::Offline("no route".into()).into();
    let (a, b) = (Fake::failing("a", refused), Fake::failing("b", refused));
    let g = run(&[&a, &b], false);
    assert_eq!(g.pause_kind, Some(PauseKind::Offline));
    assert!(g.troubles.iter().all(|t| t.kind == TroubleKind::Offline));
    assert_eq!(g.troubles.len(), 2);
}

#[test]
fn it_pauses_only_when_waiting_can_help() {
    let refused = || SourceError::Auth {
        source: "a".into(),
        status: 401,
    };
    let (key, net) = (
        Fake::failing("a", refused),
        Fake::failing("b", || NetError::Timeout.into()),
    );
    assert!(run(&[&key, &net], false).paused.is_some());
    let key = Fake::failing("a", refused);
    let g = run(&[&key], false);
    assert_eq!((g.paused, g.items.len()), (None, 3));
}

/// Answers with a server fault, at the addresses it is told.
struct Faulty {
    pages: Vec<Option<&'static str>>,
    calls: AtomicUsize,
}

impl ArtSource for Faulty {
    fn id(&self) -> &str {
        "faulty"
    }
    fn candidates(&self, _: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        match self.pages.get(n).copied().flatten() {
            Some(page) => Err(NetError::Status {
                status: 503,
                url: format!("https://f/{page}"),
            }
            .into()),
            None => Ok(Vec::new()),
        }
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

#[test]
fn two_faults_in_a_row_at_different_addresses_are_an_outage_and_one_is_not() {
    let asked = |pages: &[Option<&'static str>]| {
        let (good, bad) = (
            one("a"),
            Faulty {
                pages: pages.to_vec(),
                calls: AtomicUsize::new(0),
            },
        );
        let g = run(&[&good, &bad], false);
        assert_eq!((g.paused, g.items.len()), (None, 3));
        let kinds: Vec<TroubleKind> = g.troubles.iter().map(|t| t.kind).collect();
        (bad.calls.load(Ordering::SeqCst), kinds)
    };
    let down = vec![TroubleKind::NotResponding];
    assert_eq!(asked(&[Some("1"), Some("2"), None]), (2, down));
    assert_eq!(asked(&[Some("1"), Some("1"), Some("1")]), (3, vec![]));
    assert_eq!(asked(&[Some("1"), None, Some("2")]), (3, vec![]));
}

/// Two kinds of image of one game, at two broken addresses.
struct TwoPages {
    /// The games whose pages are broken.
    broken: &'static [&'static str],
    calls: AtomicUsize,
}

impl ArtSource for TwoPages {
    fn id(&self) -> &str {
        "pages"
    }
    fn candidates(&self, q: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.broken.contains(&q.stem) {
            return Ok(Vec::new());
        }
        Err(NetError::Status {
            status: 503,
            url: format!("https://p/{}/{:?}", q.stem, q.media),
        }
        .into())
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

#[test]
fn one_broken_game_is_not_an_outage_and_two_are() {
    let two = [Media::Cover, Media::Screenshot];
    let asked = |broken: &'static [&'static str]| {
        let bad = TwoPages {
            broken,
            calls: AtomicUsize::new(0),
        };
        let (cache, opts) = (Cache::in_memory().unwrap(), GatherOptions::default());
        let go = AtomicBool::new(false);
        let g = run_with(&[&bad], &two, opts, &cache, &NoProgress, &go);
        assert_eq!(g.items.len(), 3);
        (bad.calls.load(Ordering::SeqCst), g.troubles.len())
    };
    assert_eq!(asked(&["Advance Wars (USA)"]), (6, 0));
    let first = &["Advance Wars (USA)", "Golden Sun (USA)"];
    assert_eq!(asked(first), (3, 1), "both pages of one, then the next");
}

/// Asks to slow down until it has been asked `until` times.
struct Busy {
    until: usize,
    wait: u64,
    calls: AtomicUsize,
}

impl ArtSource for Busy {
    fn id(&self) -> &str {
        "busy"
    }
    fn candidates(&self, _: &ArtQuery) -> Result<Vec<Candidate>, SourceError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) < self.until {
            return Err(limited(Some(self.wait)));
        }
        Ok(vec![cand(
            "busy",
            "Golden Sun (USA)",
            &[Usa],
            "https://b/1",
        )])
    }
    fn has_name(&self, _: &System, _: Media, _: &str) -> Result<bool, SourceError> {
        Ok(false)
    }
    fn fetch(&self, _: &Candidate) -> Result<Vec<u8>, SourceError> {
        Err(SourceError::NotFound(String::new()))
    }
}

#[test]
fn a_short_wait_is_asked_once_more_at_the_end() {
    let busy = |until, wait| Busy {
        until,
        wait,
        calls: AtomicUsize::new(0),
    };
    let good = one("a");
    // Back at the end: nothing was missed, so there is nothing to say.
    let b = busy(1, 0);
    let g = run(&[&good, &b], true);
    assert_eq!(b.calls.load(Ordering::SeqCst), 4);
    assert!(g.troubles.is_empty() && g.warnings.is_empty(), "{g:?}");
    assert!(g.unanswered.is_empty());
    for i in &g.items {
        let c = &i.candidates[&Media::Cover];
        assert_eq!(c.len(), 2);
        assert!(c.iter().all(|c| c.consensus == 2), "counted once: {c:?}");
        assert!(i.errors.is_empty(), "{:?}", i.errors);
    }
    // Still busy: asked once more and no further.
    let b = busy(9, 0);
    let g = run(&[&good, &b], false);
    assert_eq!(b.calls.load(Ordering::SeqCst), 2);
    assert_eq!(g.troubles[0].kind, TroubleKind::Limited);
    assert_eq!((g.unanswered.len(), g.warnings.len()), (3, 1));
    // A long wait is not worth it.
    let b = busy(1, 3600);
    let g = run(&[&good, &b], false);
    assert_eq!(b.calls.load(Ordering::SeqCst), 1);
    assert_eq!(g.unanswered.len(), 3);
}

/// The count of the search, as it is told.
#[derive(Default)]
struct Told(std::sync::Mutex<Vec<String>>);

impl ProgressSink for Told {
    fn event(&self, e: ProgressEvent) {
        let line = match e {
            ProgressEvent::Item { done, total, .. } => format!("{done}/{total}"),
            ProgressEvent::Asking { source: Some(s) } => format!("ask {s}"),
            ProgressEvent::Asking { source: None } => "asked".into(),
            _ => return,
        };
        self.0.lock().unwrap().push(line);
    }
}

#[test]
fn the_second_pass_counts_its_games() {
    let (told, go) = (Told::default(), AtomicBool::new(false));
    let busy = Busy {
        until: 1,
        wait: 0,
        calls: AtomicUsize::new(0),
    };
    run_saying(&[&one("a"), &busy], &told, &go);
    // The wait ends before the first of its questions.
    let want = [
        "0/3", "1/3", "2/3", "ask busy", "asked", "0/3", "1/3", "2/3",
    ];
    assert_eq!(*told.0.lock().unwrap(), want);
}

/// What each game came to, and what it had come to before.
#[derive(Default)]
struct Came(std::sync::Mutex<Vec<(Ending, Option<Ending>)>>);

impl ProgressSink for Came {
    fn event(&self, e: ProgressEvent) {
        if let ProgressEvent::Ended { ending, before, .. } = e {
            self.0.lock().unwrap().push((ending, before));
        }
    }
}

#[test]
fn a_source_asked_again_corrects_what_was_said_of_each_game() {
    let busy = || Busy {
        until: 1,
        wait: 0,
        calls: AtomicUsize::new(0),
    };
    let (came, go) = (Came::default(), AtomicBool::new(false));
    run_saying(&[&Fake::ok("a", vec![]), &busy()], &came, &go);
    let first = (Ending::NotSearched, None);
    let then = (Ending::Found, Some(Ending::NotSearched));
    let told = came.0.into_inner().unwrap();
    assert_eq!(told, [first, first, first, then, then, then]);

    // Nobody else is on, so the run pauses at the first game: one left
    // halfway has not come to anything.
    let came = Came::default();
    let g = run_saying(&[&busy()], &came, &go);
    assert!(g.paused.is_some());
    assert!(came.0.into_inner().unwrap().is_empty());
}

/// Cancels as soon as it hears that a source is waited for.
struct StopAtTheWait<'a>(&'a AtomicBool);

impl ProgressSink for StopAtTheWait<'_> {
    fn event(&self, e: ProgressEvent) {
        if matches!(e, ProgressEvent::Asking { source: Some(_) }) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}

#[test]
fn a_cancel_during_the_wait_ends_it_at_once() {
    let stop = AtomicBool::new(false);
    let busy = Busy {
        until: 1,
        wait: 20,
        calls: AtomicUsize::new(0),
    };
    let from = std::time::Instant::now();
    let g = run_saying(&[&one("a"), &busy], &StopAtTheWait(&stop), &stop);
    assert!(from.elapsed() < std::time::Duration::from_secs(10));
    assert!(g.cancelled);
    assert_eq!(busy.calls.load(Ordering::SeqCst), 1, "not asked again");
    // What was found stays, and what was missed is not «no art».
    assert_eq!((g.items.len(), g.unanswered.len()), (3, 3));
    assert_eq!(g.troubles[0].kind, TroubleKind::Limited);
}

#[test]
fn a_paused_search_goes_on_where_it_was() {
    let cache = Cache::in_memory().unwrap();
    let bad = Fake::failing("b", || NetError::Timeout.into());
    let paused = run_on(&[&bad], false, &cache, false);
    assert!(paused.paused.is_some());
    // Resumed: the same search again, with what was kept.
    let good = one("b");
    let g = run_on(&[&good], false, &cache, false);
    assert_eq!((g.paused, g.items.len()), (None, 3));
    assert!(g.unanswered.is_empty() && g.troubles.is_empty());
    assert_eq!(good.calls.load(Ordering::SeqCst), 3);
}

#[test]
fn a_source_set_aside_still_gives_what_an_earlier_run_kept() {
    let cache = Cache::in_memory().unwrap();
    let kept = one("b");
    run_on(&[&kept], false, &cache, false);
    let bad = Fake::failing("b", || limited(Some(3600)));
    let g = run_on(&[&one("a"), &bad], false, &cache, false);
    assert_eq!(bad.calls.load(Ordering::SeqCst), 0);
    assert!(g.troubles.is_empty());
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
