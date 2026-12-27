//! What a plan says about its own search (`plan.search`): who could be
//! asked, who answered, and that a repeat really asks again. One mock
//! server stands for libretro and SteamGridDB; the games are invented.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::credentials::{Secret, SourceKeys};
use coverly_core::fill::search::{Answered, SearchOutcome, SearchSummary};
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::gather::CATALOGUES_ID;
use coverly_core::identify::MatchMethod;
use coverly_core::integrations::status::Seen;
use coverly_core::jobs::{write_report_csv, ApplyOptions};
use coverly_core::net::testing::{
    apache_listing, png_bytes, HangingServer, MockResponse, MockServer,
};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::{Decision, NoneReason, Plan, PlanAction};
use coverly_core::profiles::Media;
use coverly_core::progress::{Ending, NoProgress, ProgressEvent, ProgressSink, Tally};
use coverly_core::scan::{scan_library, ScanOptions};
use coverly_core::sources::TroubleKind;
use coverly_core::systems::SystemDb;
use tempfile::TempDir;

const GBA: &str = "Nintendo - Game Boy Advance";
const SNES: &str = "Nintendo - Super Nintendo Entertainment System";
const GBA_BOX: &str = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/";

struct World {
    server: MockServer,
    http: PoliteHttp<UreqHttp>,
    cache: Cache,
    lib: TempDir,
    dirs: TempDir,
    at: Endpoints,
}

/// Two invented games, one GBA and one SNES; the server has both covers.
fn world() -> World {
    let server = MockServer::start();
    server.serve_libretro_root(&[GBA, SNES]);
    server.serve_libretro_index(GBA, "Named_Boxarts", &["Moss Harbor (USA).png"]);
    server.serve_libretro_index(SNES, "Named_Boxarts", &["Tin Comet (USA).png"]);
    let lib = TempDir::new().unwrap();
    common::mkdir(lib.path(), "anbernic");
    common::write(lib.path(), "ROMS/GBA/Moss Harbor (USA).gba", "a");
    common::write(lib.path(), "ROMS/SFC/Tin Comet (USA).sfc", "b");
    let net = NetConfig {
        retries: 0,
        ..NetConfig::default()
    };
    World {
        http: PoliteHttp::new(UreqHttp::new(&net), &net),
        cache: Cache::in_memory().unwrap(),
        dirs: TempDir::new().unwrap(),
        lib,
        at: Endpoints {
            libretro: server.base(),
            libretro_raw: server.url("/raw"),
            database: server.base(),
            gametdb: server.base(),
            gametdb_art: server.base(),
            wikidata: server.base(),
            wikidata_sparql: server.base(),
            x360db: server.base(),
            steamgriddb: server.url("/sgdb"),
            screenscraper: server.base(),
        },
        server,
    }
}

fn outage(server: &MockServer) {
    server.mock("/", MockResponse::ok(apache_listing("Index of /", &[])));
    for system in [GBA, SNES] {
        let system = system.replace(' ', "%20");
        for dir in [
            "Named_Boxarts",
            "Named_Snaps",
            "Named_Titles",
            "Named_Logos",
        ] {
            server.mock(&format!("/{system}/{dir}/"), MockResponse::status(404));
        }
    }
}

struct Ask<'a> {
    profile: &'a str,
    sources: &'a [&'a str],
    media: &'a [Media],
    systems: &'a [&'a str],
    key: bool,
    again: &'a [&'a str],
    only: Option<BTreeMap<PathBuf, BTreeSet<Media>>>,
    method: MatchMethod,
}

impl Default for Ask<'_> {
    fn default() -> Self {
        Ask {
            profile: "anbernic-stock",
            sources: &["libretro"],
            media: &[Media::Cover],
            systems: &[],
            key: false,
            again: &[],
            only: None,
            method: MatchMethod::NameOnly,
        }
    }
}

fn plan(w: &World, ask: &Ask) -> Plan {
    plan_saying(w, ask, &NoProgress)
}

fn with_env<T>(w: &World, key: bool, f: impl FnOnce(&FillEnv<'_>) -> T) -> T {
    let keys = SourceKeys {
        steamgriddb: key.then(|| Secret::new("sk")),
        ..SourceKeys::default()
    };
    f(&FillEnv {
        cache: &w.cache,
        http: &w.http,
        endpoints: &w.at,
        cache_dir: w.dirs.path(),
        data_dir: w.dirs.path(),
        keys: &keys,
    })
}

fn plan_saying(w: &World, ask: &Ask, progress: &dyn ProgressSink) -> Plan {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let profile = common::profile(ask.profile);
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, ask.media);
    let settings = FillSettings {
        systems: own(ask.systems),
        media: ask.media.to_vec(),
        match_method: ask.method,
        sources: own(ask.sources),
        refresh_sources: own(ask.again),
        only: ask.only.clone(),
        ..FillSettings::default()
    };
    with_env(w, ask.key, |env| {
        env.plan(
            w.lib.path(),
            &profile,
            &db,
            &art,
            &settings,
            progress,
            &AtomicBool::new(false),
        )
    })
}

fn search(p: &Plan) -> SearchSummary {
    p.search.summary(&p.troubles)
}

#[test]
fn everything_answered_is_full_now_and_from_the_cache() {
    let w = world();
    for _ in 0..2 {
        let p = plan(&w, &Ask::default());
        let s = search(&p);
        assert_eq!(s.outcome, SearchOutcome::Full);
        assert_eq!(s.sources[0].answered, Answered::All);
        assert_eq!(p.totals.auto, 2);
    }
    // The second time nobody was asked, and that changes nothing.
    assert_eq!(w.server.hits("/"), 1);
}

#[test]
fn a_missing_key_beside_a_working_source_is_partial() {
    let w = world();
    let p = plan(
        &w,
        &Ask {
            sources: &["libretro", "steamgriddb"],
            ..Ask::default()
        },
    );
    let s = search(&p);
    assert_eq!(s.outcome, SearchOutcome::Partial);
    assert_eq!((s.not_searched, s.not_offered), (0, 0));
}

#[test]
fn a_complete_library_has_nothing_to_search_with_or_without_a_key() {
    let w = world();
    for p in [
        "ROMS/GBA/Imgs/Moss Harbor (USA).png",
        "ROMS/SFC/Imgs/Tin Comet (USA).png",
    ] {
        common::touch(w.lib.path(), p);
        std::fs::write(w.lib.path().join(p), png_bytes(8, 8)).unwrap();
    }
    outage(&w.server);
    for key in [false, true] {
        let ask = Ask {
            sources: &["libretro", "steamgriddb"],
            key,
            ..Ask::default()
        };
        let s = search(&plan(&w, &ask));
        assert_eq!(s.outcome, SearchOutcome::Nothing);
        assert!(s.sources.is_empty());
    }
    assert!(
        w.server.requests().is_empty(),
        "nobody is asked for nothing"
    );
}

#[test]
fn one_bad_folder_leaves_the_other_systems_searched() {
    let w = world();
    w.server.mock(GBA_BOX, MockResponse::status(500));
    let p = plan(&w, &Ask::default());
    let s = search(&p);
    assert_eq!(s.outcome, SearchOutcome::Partial);
    assert_eq!(s.sources[0].answered, Answered::Some);
    assert_eq!(s.not_searched, 1);
    assert_eq!(p.totals.auto, 1);
}

#[test]
fn a_list_kept_for_one_system_answers_for_that_one() {
    let w = world();
    let only_gba = Ask {
        systems: &["GBA"],
        ..Ask::default()
    };
    assert_eq!(search(&plan(&w, &only_gba)).outcome, SearchOutcome::Full);
    outage(&w.server);
    let ask = Ask {
        again: &["libretro"],
        ..Ask::default()
    };
    let p = plan(&w, &ask);
    assert_eq!(search(&p).outcome, SearchOutcome::Partial);
    assert_eq!(p.totals.auto, 1);
    assert_eq!(p.troubles.len(), 1);
}

#[test]
fn sources_that_have_none_of_it_are_no_offer() {
    let w = world();
    // GameTDB has neither of these two systems.
    let ask = Ask {
        sources: &["gametdb"],
        ..Ask::default()
    };
    let s = search(&plan(&w, &ask));
    assert_eq!(s.outcome, SearchOutcome::NoOffer);
    assert_eq!((s.not_searched, s.not_offered), (0, 2));
}

#[test]
fn each_source_says_what_it_has() {
    let (server, cache) = (MockServer::start(), Cache::in_memory().unwrap());
    let net = NetConfig::default();
    let http = PoliteHttp::new(UreqHttp::new(&net), &net);
    let (dir, keys) = (TempDir::new().unwrap(), SourceKeys::default());
    let endpoints = Endpoints {
        gametdb_art: server.base(),
        ..Endpoints::default()
    };
    let env = FillEnv {
        cache: &cache,
        http: &http,
        endpoints: &endpoints,
        cache_dir: dir.path(),
        data_dir: dir.path(),
        keys: &keys,
    };
    let sources = env.sources(false, 60);
    let db = SystemDb::builtin();
    let offers = |id: &str, system: &str, media| {
        sources
            .by_id(id)
            .unwrap()
            .offers(db.get(system).unwrap(), media)
    };
    assert!(offers("libretro", "gba", Media::Logo));
    assert!(!offers("libretro", "gba", Media::Background));
    assert!(offers("steamgriddb", "gba", Media::Background));
    assert!(!offers("steamgriddb", "gba", Media::Screenshot));
    assert!(offers("gametdb", "wii", Media::Cover));
    assert!(!offers("gametdb", "gba", Media::Cover));
    assert!(offers("embedded", "ps4", Media::Background));
    assert!(!offers("embedded", "gba", Media::Cover));
    assert!(
        !offers("titledb", "switch", Media::Icon),
        "no catalogue here"
    );
    assert!(server.requests().is_empty());
}

#[test]
fn only_art_inside_the_games_is_no_source() {
    let w = world();
    let ask = Ask {
        sources: &["embedded"],
        ..Ask::default()
    };
    assert_eq!(search(&plan(&w, &ask)).outcome, SearchOutcome::NoSource);
}

/// The one case where a search nobody online answered still has art to
/// write: the plan keeps its run button.
#[test]
fn the_art_inside_a_game_is_used_with_libretro_down() {
    let w = world();
    outage(&w.server);
    coverly_core::consoles::testing::ps4_app(
        &w.lib.path().join("ROMs/ps4/Moss Harbor"),
        "CUSA00900",
        "gd",
        "EP0000-CUSA00900_00-MOSSHARBOR000000",
    );
    let ask = Ask {
        profile: "esde",
        sources: &["embedded", "libretro"],
        systems: &["ps4"],
        ..Ask::default()
    };
    let p = plan(&w, &ask);
    assert_eq!(search(&p).outcome, SearchOutcome::None);
    assert_eq!(p.totals.auto, 1, "{p:?}");
}

#[test]
fn a_catalogue_without_these_systems_does_not_count_as_an_answer() {
    let w = world();
    outage(&w.server);
    let ask = Ask {
        sources: &["libretro", "gametdb"],
        ..Ask::default()
    };
    let s = search(&plan(&w, &ask));
    assert_eq!(s.outcome, SearchOutcome::None);
    assert!(s.catalogues.is_empty());
}

#[test]
fn a_folder_that_is_not_back_yet_is_not_an_empty_one() {
    // The root lists the systems again; their folders still say 404.
    let w = world();
    outage(&w.server);
    w.server.serve_libretro_root(&[GBA, SNES]);
    let s = search(&plan(&w, &Ask::default()));
    assert_eq!(s.outcome, SearchOutcome::None);
    w.server
        .serve_libretro_index(GBA, "Named_Boxarts", &["Moss Harbor (USA).png"]);
    w.server
        .serve_libretro_index(SNES, "Named_Boxarts", &["Tin Comet (USA).png"]);
    let p = plan(&w, &Ask::default());
    assert_eq!(p.totals.auto, 2, "nothing was remembered as missing");
    assert_eq!(search(&p).outcome, SearchOutcome::Full);
}

#[test]
fn a_repeat_asks_the_source_again_whatever_was_kept() {
    let w = world();
    // Kept today: the GBA list, without this game.
    w.server
        .serve_libretro_index(GBA, "Named_Boxarts", &["Other Game (USA).png"]);
    assert_eq!(plan(&w, &Ask::default()).totals.auto, 1);
    w.server
        .serve_libretro_index(GBA, "Named_Boxarts", &["Moss Harbor (USA).png"]);
    assert_eq!(plan(&w, &Ask::default()).totals.auto, 1, "still fresh");
    let ask = Ask {
        again: &["libretro"],
        ..Ask::default()
    };
    assert_eq!(plan(&w, &ask).totals.auto, 2);
}

/// The root as a broken server gives it: an error, or a page without
/// folders.
fn bad_roots() -> [MockResponse; 2] {
    [
        MockResponse::status(500),
        MockResponse::ok(apache_listing("Index of /", &[])),
    ]
}

/// The paths asked for since the first `before` requests.
fn asked(w: &World, before: usize) -> Vec<String> {
    let all = w.server.requests().into_iter().skip(before);
    all.map(|r| r.path).collect()
}

#[test]
fn a_bad_root_does_not_stop_folders_that_answer() {
    for root in bad_roots() {
        let w = world();
        // The root is kept from a fill of another system.
        let gba = Ask {
            systems: &["GBA"],
            ..Ask::default()
        };
        assert_eq!(plan(&w, &gba).totals.auto, 1);
        w.server.mock("/", root);
        for again in [&[][..], &["libretro"][..]] {
            let snes = Ask {
                systems: &["SFC"],
                again,
                ..Ask::default()
            };
            let p = plan(&w, &snes);
            assert_eq!(p.totals.auto, 1, "again: {again:?}");
            assert_eq!(search(&p).outcome, SearchOutcome::Full);
            assert!(p.troubles.is_empty(), "{:?}", p.troubles);
        }
    }
}

#[test]
fn a_full_outage_with_a_kept_root_costs_two_requests() {
    for root in bad_roots() {
        let w = world();
        let gba = Ask {
            systems: &["GBA"],
            ..Ask::default()
        };
        plan(&w, &gba);
        outage(&w.server);
        w.server.mock("/", root);
        let before = w.server.requests().len();
        let snes = Ask {
            systems: &["SFC"],
            media: &[Media::Cover, Media::Screenshot],
            ..Ask::default()
        };
        assert_eq!(search(&plan(&w, &snes)).outcome, SearchOutcome::None);
        assert_eq!(asked(&w, before).len(), 2, "the root, then one folder");
    }
}

#[test]
fn a_bad_root_on_the_first_run_ever_is_an_outage() {
    // Without a root nobody knows how the server spells its folders.
    for root in bad_roots() {
        let w = world();
        w.server.mock("/", root);
        assert_eq!(
            search(&plan(&w, &Ask::default())).outcome,
            SearchOutcome::None
        );
        assert_eq!(asked(&w, 0), ["/"]);
    }
}

#[test]
fn a_system_without_folders_is_not_a_server_that_is_down() {
    let w = world();
    let gba = GBA_BOX.strip_suffix("Named_Boxarts/").unwrap();
    // Its page answers, and there is nothing of ours in it.
    for kinds in [&[][..], &["Named_Logos/"][..]] {
        w.server.mock(
            gba,
            MockResponse::ok(apache_listing(
                "Index",
                &kinds.iter().map(|k| k.to_string()).collect::<Vec<_>>(),
            )),
        );
        for dir in [
            "Named_Boxarts",
            "Named_Snaps",
            "Named_Titles",
            "Named_Logos",
        ] {
            w.server
                .mock(&format!("{gba}{dir}/"), MockResponse::status(404));
        }
        let ask = Ask {
            again: &["libretro"],
            ..Ask::default()
        };
        let p = plan(&w, &ask);
        assert_eq!(p.totals.auto, 1, "the other system is still searched");
        assert!(p.troubles.is_empty(), "{:?}", p.troubles);
        assert_eq!(search(&p).outcome, SearchOutcome::Full);
    }
}

/// Who was said to be asked, with the requests made until then.
struct Heard<'a>(&'a MockServer, Mutex<Vec<(Option<String>, usize)>>);

impl ProgressSink for Heard<'_> {
    fn event(&self, e: ProgressEvent) {
        if let ProgressEvent::Asking { source } = e {
            let n = self.0.requests().len();
            self.1.lock().unwrap().push((source, n));
        }
    }
}

#[test]
fn it_says_it_is_asking_only_while_it_asks() {
    let w = world();
    let ask = Ask {
        sources: &["libretro", "steamgriddb"],
        key: true,
        ..Ask::default()
    };
    let heard = Heard(&w.server, Mutex::default());
    plan_saying(&w, &ask, &heard);
    let said = std::mem::take(&mut *heard.1.lock().unwrap());
    assert_eq!(said, [(Some("libretro".to_string()), 0), (None, 1)]);
    // Everything it needs is kept: nothing is asked, so nothing is said.
    plan_saying(&w, &ask, &heard);
    assert!(heard.1.lock().unwrap().is_empty());
}

/// Why each image has none, by game and kind.
fn reasons(p: &Plan) -> Vec<(&str, Media, &NoneReason)> {
    p.items
        .iter()
        .filter_map(|i| match &i.action {
            PlanAction::None { reason } => Some((i.stem.as_str(), i.media, reason)),
            _ => None,
        })
        .collect()
}

fn not_searched(sources: &[&str], answered: bool) -> impl Fn(&NoneReason) -> bool {
    let want: Vec<String> = sources.iter().map(|s| s.to_string()).collect();
    move |r| {
        matches!(r, NoneReason::NotSearched { sources, answered: a, .. }
            if *sources == want && *a == answered)
    }
}

const WIDE: &[Media] = &[Media::Cover, Media::Background, Media::BoxBack];

/// Lays the library out as ES-DE does, with `games` alone.
fn esde_games(w: &World, games: &[&str]) {
    std::fs::remove_dir_all(w.lib.path().join("ROMS")).unwrap();
    for g in games {
        common::write(w.lib.path(), &format!("ROMs/{g}"), g);
    }
}

#[test]
fn nobody_answered_and_nobody_offers_are_two_reasons() {
    let w = world();
    esde_games(
        &w,
        &["gba/Moss Harbor (USA).gba", "snes/Tin Comet (USA).sfc"],
    );
    outage(&w.server);
    let p = plan(
        &w,
        &Ask {
            profile: "esde",
            sources: &["libretro", "steamgriddb"],
            media: WIDE,
            ..Ask::default()
        },
    );
    let why = reasons(&p);
    assert_eq!(why.len(), 6, "{why:?}");
    for (_, media, r) in why {
        match media {
            Media::Cover => assert!(not_searched(&["libretro", "steamgriddb"], false)(r)),
            Media::Background => assert!(not_searched(&["steamgriddb"], false)(r), "{r:?}"),
            _ => assert_eq!(*r, NoneReason::NotOffered),
        }
    }
    assert_eq!((p.totals.none, p.totals.not_searched), (6, 4));
}

#[test]
fn a_gap_only_a_key_can_close_is_no_art_with_a_way_out() {
    let w = world();
    w.server
        .serve_libretro_index(GBA, "Named_Boxarts", &["Other Game (USA).png"]);
    let p = plan(
        &w,
        &Ask {
            sources: &["libretro", "steamgriddb"],
            ..Ask::default()
        },
    );
    let sgdb = NoneReason::OnlyWithKey {
        sources: vec!["steamgriddb".into()],
    };
    assert_eq!(reasons(&p), [("Moss Harbor (USA)", Media::Cover, &sgdb)]);
    // With libretro alone everybody answered.
    let p = plan(&w, &Ask::default());
    assert_eq!(reasons(&p)[0].2, &NoneReason::NoCandidates);
    assert_eq!(p.totals.not_searched, 0);
}

#[test]
fn one_source_down_beside_one_that_answered_is_named_alone() {
    let w = world();
    outage(&w.server);
    // SteamGridDB answers, and knows neither game.
    for game in ["Moss%20Harbor", "Tin%20Comet"] {
        w.server.mock(
            &format!("/sgdb/search/autocomplete/{game}"),
            MockResponse::ok(r#"{"success":true,"data":[]}"#),
        );
    }
    let p = plan(
        &w,
        &Ask {
            sources: &["libretro", "steamgriddb"],
            key: true,
            ..Ask::default()
        },
    );
    let why = reasons(&p);
    assert_eq!(why.len(), 2);
    for (_, _, r) in why {
        assert!(not_searched(&["libretro"], true)(r), "{r:?}");
    }
}

#[test]
fn a_repeat_looks_only_for_what_was_left() {
    let w = world();
    let only = [(
        w.lib.path().join("ROMS/SFC/Tin Comet (USA).sfc"),
        [Media::Cover].into(),
    )];
    let p = plan(
        &w,
        &Ask {
            only: Some(only.into()),
            ..Ask::default()
        },
    );
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.items[0].stem, "Tin Comet (USA)");
    assert_eq!(p.search.wanted.len(), 1);
}

/// Every kind of ending in one job: nothing is lost between the counts.
#[test]
fn the_counts_of_a_mixed_job_add_up_to_what_was_asked_for() {
    let w = world();
    let games = [
        "Moss Harbor",
        "Copper Lagoon",
        "Paper Falcon",
        "Velvet Orchard",
    ];
    let files: Vec<String> = games.iter().map(|g| format!("{g} (USA).png")).collect();
    let list: Vec<&str> = files.iter().map(String::as_str).collect();
    w.server.serve_libretro_index(GBA, "Named_Boxarts", &list);
    for f in &files {
        let body = match f.starts_with("Copper") {
            true => b"not an image".to_vec(),
            false => png_bytes(20, 20),
        };
        w.server.serve_libretro_image(GBA, "Named_Boxarts", f, body);
    }
    esde_games(
        &w,
        &[
            "gba/Moss Harbor (USA).gba",
            "gba/Copper Lagoon (USA).gba",
            "gba/Paper Falcon (USA).gba",
            "gba/Velvt Orchrd (USA).gba",
            "gba/Quiet Ember (USA).gba",
            "snes/Tin Comet (USA).sfc",
        ],
    );
    let snes = SNES.replace(' ', "%20");
    w.server.mock(
        &format!("/{snes}/Named_Boxarts/"),
        MockResponse::status(500),
    );
    let mut p = plan(
        &w,
        &Ask {
            profile: "esde",
            sources: &["libretro", "steamgriddb"],
            media: WIDE,
            ..Ask::default()
        },
    );
    let falcon = p
        .items
        .iter()
        .position(|i| i.stem.starts_with("Paper") && i.media == Media::Cover)
        .unwrap();
    p.decide(&BTreeMap::from([(falcon, Decision::Skip)]));
    let opts = ApplyOptions {
        include_review: false,
        ..ApplyOptions::default()
    };
    let r = with_env(&w, false, |env| {
        let cancel = AtomicBool::new(false);
        env.apply(&p, &common::profile("esde"), &opts, &NoProgress, &cancel)
    })
    .unwrap();
    assert_eq!(r.items.len(), 18);
    assert_eq!((r.filled, r.replaced, r.failed), (1, 0, 1), "{r:?}");
    assert_eq!((r.review, r.skipped, r.no_art), (1, 1, 1), "{r:?}");
    // Six backgrounds only SteamGridDB has, and one cover libretro failed.
    assert_eq!((r.not_searched, r.not_offered), (7, 6));
    assert_eq!((r.existing, r.not_done), (0, 0));
    let mut csv = Vec::new();
    write_report_csv(&r, &mut csv).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    for (status, n) in [("not-searched", 7), ("not-offered", 6), ("no-art", 1)] {
        let rows = csv
            .lines()
            .filter(|l| l.split(',').any(|c| c == status))
            .count();
        assert_eq!(rows, n, "{status}: {csv}");
    }
    assert!(csv.contains("not-searched,libretro steamgriddb,"), "{csv}");
    assert!(csv.contains("not-searched,steamgriddb,"), "{csv}");
}

#[test]
fn a_job_that_stopped_counts_what_it_did_not_do() {
    let w = world();
    let p = plan(&w, &Ask::default());
    let r = with_env(&w, false, |env| {
        let (profile, opts) = (common::profile("anbernic-stock"), ApplyOptions::default());
        env.apply(&p, &profile, &opts, &NoProgress, &AtomicBool::new(true))
    })
    .unwrap();
    assert_eq!((r.filled, r.skipped, r.not_done), (0, 0, 2));
}

/// Nobody listens there: a connection is refused at once.
const NOWHERE: &str = "http://127.0.0.1:9";

/// The two servers of a fill with a SteamGridDB that works and has nothing.
fn two_sources() -> World {
    let mut w = world();
    let net = NetConfig {
        retries: 0,
        timeout: std::time::Duration::from_secs(1),
        ..NetConfig::default()
    };
    w.http = PoliteHttp::new(UreqHttp::new(&net), &net);
    let none = MockResponse::ok(r#"{"success":true,"data":[]}"#);
    w.server.mock_prefix("/sgdb/", none);
    w
}

#[test]
fn whatever_happens_to_one_source_the_other_is_searched() {
    let both = Ask {
        sources: &["embedded", "libretro", "steamgriddb"],
        key: true,
        ..Ask::default()
    };
    let hang = HangingServer::start();
    let limited = || MockResponse::status(429).header("Retry-After", "3600");
    for bad in ["libretro", "steamgriddb"] {
        for how in ["429", "5xx", "refused", "timeout"] {
            let mut w = two_sources();
            let first = bad == "libretro";
            let base = if first {
                &mut w.at.libretro
            } else {
                &mut w.at.steamgriddb
            };
            match how {
                "refused" => *base = NOWHERE.into(),
                "timeout" => *base = hang.base(),
                _ => {
                    let answer = match how {
                        "429" => limited(),
                        _ => MockResponse::status(503),
                    };
                    match first {
                        true => w.server.mock("/", answer),
                        false => w.server.mock_prefix("/sgdb/", answer),
                    }
                }
            }
            let p = plan(&w, &both);
            let case = format!("{bad} {how}");
            assert_eq!(p.paused, None, "{case}");
            let want = match how {
                "429" => TroubleKind::Limited,
                _ => TroubleKind::NotResponding,
            };
            assert_eq!(p.troubles.len(), 1, "{case}: {:?}", p.troubles);
            assert_eq!(
                (p.troubles[0].source.as_str(), p.troubles[0].kind),
                (bad, want),
                "{case}"
            );
            let s = search(&p);
            assert_eq!(s.outcome, SearchOutcome::Partial, "{case}");
            assert_eq!(s.not_searched, 0, "{case}");
            let good = s.sources.iter().find(|x| x.source != bad).unwrap();
            assert_eq!(good.answered, Answered::All, "{case}");
            if first {
                assert_eq!(reasons(&p).len(), 2, "{case}");
                assert!(
                    reasons(&p)
                        .iter()
                        .all(|(_, _, why)| not_searched(&[bad], true)(why)),
                    "{case}: never «no art»: {:?}",
                    reasons(&p)
                );
            } else {
                assert_eq!(p.totals.auto, 2, "{case}");
            }
        }
    }
}

#[test]
fn without_a_connection_the_fill_pauses() {
    let mut w = two_sources();
    w.at.libretro = NOWHERE.into();
    w.at.steamgriddb = NOWHERE.into();
    w.at.database = NOWHERE.into();
    let ask = Ask {
        sources: &["embedded", "libretro", "steamgriddb"],
        key: true,
        method: MatchMethod::HashThenName,
        ..Ask::default()
    };
    assert!(plan(&w, &ask).paused.is_some());
}

#[test]
fn a_limited_libretro_still_gives_the_lists_it_kept() {
    let w = two_sources();
    let gba = Ask {
        systems: &["GBA"],
        ..Ask::default()
    };
    plan(&w, &gba);
    let limited = MockResponse::status(429).header("Retry-After", "3600");
    w.server.mock("/", limited.clone());
    w.server.mock_prefix("/Nintendo", limited);
    let p = plan(
        &w,
        &Ask {
            sources: &["libretro", "steamgriddb"],
            key: true,
            ..Ask::default()
        },
    );
    assert_eq!((p.paused, p.totals.auto), (None, 1));
}

#[test]
fn catalogues_that_do_not_answer_leave_the_search_to_the_file_names() {
    for how in ["refused", "5xx"] {
        let mut w = world();
        match how {
            "refused" => w.at.database = NOWHERE.into(),
            _ => w.server.mock_prefix("/metadat/", MockResponse::status(503)),
        }
        let p = plan(
            &w,
            &Ask {
                method: MatchMethod::HashThenName,
                ..Ask::default()
            },
        );
        assert_eq!(p.paused, None, "{how}");
        assert_eq!(p.totals.auto + p.totals.review, 2, "{how}");
        assert_eq!(p.troubles.len(), 1, "{how}: {:?}", p.troubles);
        assert_eq!(p.troubles[0].source, CATALOGUES_ID);
        assert_eq!(p.troubles[0].kind, TroubleKind::NotResponding, "{how}");
        // It gives no art: the search itself is complete.
        let s = search(&p);
        assert_eq!(s.outcome, SearchOutcome::Full, "{how}");
        assert_eq!(s.sources.len(), 1, "{how}: {:?}", s.sources);
    }
}

const FBNEO: &str = "/metadat/fbneo-split/FBNeo%20-%20Arcade%20Games.dat";

/// One invented arcade set, with a cover under its full name.
fn arcade() -> World {
    let w = world();
    esde_games(&w, &["cps1/tcw9001.zip"]);
    w.server.serve_libretro_root(&["MAME", GBA, SNES]);
    let covers = ["Tin Comet (World 900101).png"];
    w.server
        .serve_libretro_index("MAME", "Named_Boxarts", &covers);
    w
}

fn dat(game: &str, rom: &str) -> MockResponse {
    MockResponse::ok(format!(
        "clrmamepro (\n name \"x\"\n)\ngame (\n name \"{game}\"\n \
         rom ( name {rom} size 1 crc 01234567 )\n)\n"
    ))
}

fn hashed<'a>(profile: &'a str, method: MatchMethod) -> Ask<'a> {
    Ask {
        profile,
        method,
        ..Ask::default()
    }
}

/// The plan of a job that repeats what `p` left behind.
fn repeat(w: &World, p: &Plan, ask: Ask) -> Plan {
    let left = p.items.iter().filter(|i| {
        matches!(&i.action, PlanAction::None { reason: NoneReason::NotSearched { sources, .. } }
            if sources.iter().any(|s| s == CATALOGUES_ID))
    });
    let only = left.map(|i| (i.system_dir.join(&i.rel_path), [i.media].into()));
    plan(
        w,
        &Ask {
            only: Some(only.collect()),
            again: &[CATALOGUES_ID],
            ..ask
        },
    )
}

/// Whether the catalogues answer now about the arcade cover.
fn catalogues_answer(w: &World) -> bool {
    let units = [("cps1".to_string(), Media::Cover)].into();
    with_env(w, false, |env| {
        let db = SystemDb::builtin();
        env.can_answer(&FillSettings::default(), CATALOGUES_ID, &units, &db)
            .is_ok()
    })
}

#[test]
fn an_arcade_set_without_its_catalogue_was_not_searched() {
    for how in ["refused", "5xx"] {
        let mut w = arcade();
        // Two games of other systems, that their names are enough for.
        for g in ["gba/Moss Harbor (USA).gba", "snes/Tin Comet (USA).sfc"] {
            common::write(w.lib.path(), &format!("ROMs/{g}"), g);
        }
        let up = w.at.database.clone();
        match how {
            "refused" => w.at.database = NOWHERE.into(),
            _ => w.server.mock_prefix("/metadat/", MockResponse::status(503)),
        }
        let p = plan(&w, &hashed("esde", MatchMethod::HashThenName));
        assert_eq!(p.paused, None, "{how}");
        // The others were found by their names, and nothing is said of them.
        let why = reasons(&p);
        assert_eq!(why.len(), 1, "{how}: {why:?}");
        assert_eq!(why[0].0, "tcw9001", "{how}");
        assert!(not_searched(&[CATALOGUES_ID], true)(why[0].2), "{why:?}");
        assert_eq!(p.totals.not_searched, 1, "{how}");
        let s = search(&p);
        assert_eq!(s.outcome, SearchOutcome::Partial, "{how}");
        let last = s.sources.last().unwrap();
        assert_eq!(
            (last.source.as_str(), last.answered, last.trouble),
            (
                CATALOGUES_ID,
                Answered::Nothing,
                Some(TroubleKind::NotResponding)
            ),
            "{how}"
        );
        assert!(last.asked_at.is_some(), "{how}");
        assert!(!catalogues_answer(&w), "{how}");
        // They are back: the repeat knows the set and finds its cover.
        w.at.database = up;
        w.server.mock_prefix("/metadat/", MockResponse::status(404));
        let game = "Tin Comet (World 900101)";
        w.server.mock(FBNEO, dat(game, "tcw9001.zip"));
        assert!(catalogues_answer(&w), "{how}");
        let ask = hashed("esde", MatchMethod::HashThenName);
        let p = repeat(&w, &p, ask);
        assert_eq!((p.items.len(), p.totals.auto), (1, 1), "{how}: {p:?}");
    }
}

#[test]
fn by_content_alone_nothing_is_searched_without_the_catalogues() {
    let mut w = world();
    w.at.database = NOWHERE.into();
    let p = plan(&w, &hashed("anbernic-stock", MatchMethod::HashOnly));
    let why = reasons(&p);
    assert_eq!(why.len(), 2);
    assert!(why
        .iter()
        .all(|(_, _, r)| not_searched(&[CATALOGUES_ID], true)(r)));
    let said: Vec<_> = p
        .warnings
        .iter()
        .filter(|w| w.contains("catalogues"))
        .collect();
    assert_eq!(said.len(), 1);
    assert!(!said[0].contains("file names"), "{said:?}");
}

#[test]
fn a_kept_catalogue_answers_during_an_outage() {
    let mut w = arcade();
    w.server.mock_prefix("/metadat/", MockResponse::status(404));
    w.server
        .mock(FBNEO, dat("Another Game (World)", "another.zip"));
    let ask = || hashed("esde", MatchMethod::HashThenName);
    let known = plan(&w, &ask());
    assert_eq!(reasons(&known)[0].2, &NoneReason::NoCandidates);
    // A game of another system finds the server down.
    let gba = "ROMs/gba/Moss Harbor (USA).gba";
    common::write(w.lib.path(), gba, "a");
    w.at.database = NOWHERE.into();
    let p = plan(&w, &ask());
    assert_eq!(p.troubles.len(), 1, "{:?}", p.troubles);
    let why = reasons(&p);
    assert_eq!(why.len(), 1, "{why:?}");
    assert_eq!(why[0].2, &NoneReason::NoCandidates);
    assert_eq!(search(&p).outcome, SearchOutcome::Full);
}

/// What the plan passes on about each service, by name.
fn seen(p: &Plan) -> BTreeMap<String, Seen> {
    p.seen().into_iter().collect()
}

#[test]
fn a_plan_says_once_what_it_saw_of_each_service() {
    let w = two_sources();
    let both = || Ask {
        sources: &["libretro", "steamgriddb"],
        key: true,
        ..Ask::default()
    };
    let p = plan(&w, &both());
    assert_eq!(seen(&p)["libretro"], Seen::Answered);
    assert_eq!(seen(&p)["steamgriddb"], Seen::Answered);
    // Read from what it kept: nobody was asked.
    assert_eq!(seen(&plan(&w, &both())), BTreeMap::new());

    let w = two_sources();
    outage(&w.server);
    let p = plan(&w, &both());
    assert_eq!(seen(&p)["libretro"], Seen::Down { closed: false });
    assert_eq!(seen(&p)["steamgriddb"], Seen::Answered);
    // A key that is missing is no news of the service.
    let p = plan(
        &w,
        &Ask {
            sources: &["libretro", "steamgriddb"],
            ..Ask::default()
        },
    );
    assert!(!seen(&p).contains_key("steamgriddb"));
}

#[test]
fn a_source_that_answered_for_some_systems_only_is_partial() {
    let w = world();
    w.server.mock(GBA_BOX, MockResponse::status(404));
    let p = plan(&w, &Ask::default());
    assert_eq!(seen(&p)["libretro"], Seen::Partial { missing: 1 });
}

#[test]
fn a_source_that_asks_to_wait_says_until_when() {
    let w = world();
    w.server
        .mock("/", MockResponse::status(429).header("Retry-After", "120"));
    let before = coverly_core::time::now_unix();
    let p = plan(&w, &Ask::default());
    let Seen::Limited { until: Some(until) } = seen(&p)["libretro"] else {
        panic!("{:?}", seen(&p));
    };
    let now = coverly_core::time::now_unix();
    assert!((before + 119..=now + 120).contains(&until), "{until} {now}");
}

/// What each game came to as it was told, and the counts at the end.
#[derive(Default)]
struct Endings(Mutex<Said>);

#[derive(Default)]
struct Said {
    endings: Vec<Ending>,
    troubles: Vec<Vec<TroubleKind>>,
    settled: Option<Tally>,
}

impl ProgressSink for Endings {
    fn event(&self, e: ProgressEvent) {
        let mut told = self.0.lock().unwrap();
        match e {
            ProgressEvent::Ended { ending, .. } => told.endings.push(ending),
            ProgressEvent::Troubles(t) => told.troubles.push(t.iter().map(|t| t.kind).collect()),
            ProgressEvent::Settled(t) => told.settled = Some(t),
            _ => {}
        }
    }
}

/// The plan of `ask`, with what was told while it searched. What it said of
/// each game is what the plan says in the end.
fn told(w: &World, ask: &Ask) -> (Vec<Ending>, Plan) {
    let said = Endings::default();
    let p = plan_saying(w, ask, &said);
    let Said {
        endings,
        settled,
        troubles,
    } = said.0.into_inner().unwrap();
    let last = troubles.last().cloned().unwrap_or_default();
    assert!(last.iter().all(|k| p.troubles.iter().any(|t| t.kind == *k)));
    assert_eq!(endings, p.endings().collect::<Vec<_>>());
    let mut tally = Tally::default();
    endings.iter().for_each(|e| tally.count(*e));
    assert_eq!(settled, Some(tally));
    (endings, p)
}

#[test]
fn each_game_tells_what_it_came_to() {
    use Ending::{Found, FoundPartly, NotSearched, Nothing};
    let w = world();
    common::write(w.lib.path(), "ROMS/GBA/Zzyx Quarry (USA).gba", "c");
    let (all, _) = told(&w, &Ask::default());
    assert_eq!(all, [Found, Nothing, Found]);

    // Only a source without its key offers the background.
    esde_games(
        &w,
        &["gba/Moss Harbor (USA).gba", "gba/Zzyx Quarry (USA).gba"],
    );
    let ask = Ask {
        profile: "esde",
        sources: &["libretro", "steamgriddb"],
        media: &[Media::Cover, Media::Background],
        ..Ask::default()
    };
    assert_eq!(told(&w, &ask).0, [FoundPartly, NotSearched]);
}

#[test]
fn a_source_that_is_down_finds_nothing_and_says_so() {
    let w = world();
    outage(&w.server);
    let (all, p) = told(&w, &Ask::default());
    assert_eq!(all, [Ending::NotSearched; 2]);
    assert_eq!(p.totals.auto, 0);
}

#[test]
fn an_image_too_unsure_to_propose_is_not_told_as_found() {
    let w = world();
    std::fs::remove_dir_all(w.lib.path().join("ROMS")).unwrap();
    common::write(w.lib.path(), "ROMS/GBA/Mossy Harbr (USA).gba", "a");
    let found = told(&w, &Ask::default()).0;
    assert_eq!(found, [Ending::Found], "close enough to review");
    let settings = |least| FillSettings {
        media: vec![Media::Cover],
        sources: vec!["libretro".into()],
        match_method: MatchMethod::NameOnly,
        review_threshold: least,
        ..FillSettings::default()
    };
    let profile = common::profile("anbernic-stock");
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, &[Media::Cover]);
    let said = Endings::default();
    let stop = AtomicBool::new(false);
    let p = with_env(&w, false, |env| {
        env.plan(
            w.lib.path(),
            &profile,
            &db,
            &art,
            &settings(0.99),
            &said,
            &stop,
        )
    });
    let told = said.0.into_inner().unwrap();
    assert_eq!(told.endings, [Ending::Nothing]);
    assert_eq!(p.totals.auto + p.totals.review, 0);
}
