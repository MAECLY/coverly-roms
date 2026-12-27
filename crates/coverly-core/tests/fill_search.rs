//! What a plan says about its own search (`plan.search`): who could be
//! asked, who answered, and that a repeat really asks again. One mock
//! server stands for libretro and SteamGridDB; the games are invented.

mod common;

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use coverly_core::art::resolve_art;
use coverly_core::cache::Cache;
use coverly_core::credentials::{Secret, SourceKeys};
use coverly_core::fill::search::{Answered, SearchOutcome, SearchSummary};
use coverly_core::fill::{Endpoints, FillEnv, FillSettings};
use coverly_core::identify::MatchMethod;
use coverly_core::net::testing::{apache_listing, png_bytes, MockResponse, MockServer};
use coverly_core::net::{NetConfig, PoliteHttp, UreqHttp};
use coverly_core::plan::Plan;
use coverly_core::profiles::Media;
use coverly_core::progress::{NoProgress, ProgressEvent, ProgressSink};
use coverly_core::scan::{scan_library, ScanOptions};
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
        }
    }
}

fn plan(w: &World, ask: &Ask) -> Plan {
    plan_saying(w, ask, &NoProgress)
}

fn plan_saying(w: &World, ask: &Ask, progress: &dyn ProgressSink) -> Plan {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let endpoints = Endpoints {
        libretro: w.server.base(),
        libretro_raw: w.server.url("/raw"),
        database: w.server.base(),
        gametdb: w.server.base(),
        gametdb_art: w.server.base(),
        wikidata: w.server.base(),
        wikidata_sparql: w.server.base(),
        x360db: w.server.base(),
        steamgriddb: w.server.url("/sgdb"),
        screenscraper: w.server.base(),
    };
    let keys = SourceKeys {
        steamgriddb: ask.key.then(|| Secret::new("sk")),
        ..SourceKeys::default()
    };
    let profile = common::profile(ask.profile);
    let db = SystemDb::builtin();
    let scan = scan_library(w.lib.path(), &profile, &db, &ScanOptions::default());
    let art = resolve_art(&scan, &profile, &db, ask.media);
    FillEnv {
        cache: &w.cache,
        http: &w.http,
        endpoints: &endpoints,
        cache_dir: w.dirs.path(),
        data_dir: w.dirs.path(),
        keys: &keys,
    }
    .plan(
        w.lib.path(),
        &profile,
        &db,
        &art,
        &FillSettings {
            systems: own(ask.systems),
            media: ask.media.to_vec(),
            match_method: MatchMethod::NameOnly,
            sources: own(ask.sources),
            refresh_sources: own(ask.again),
            ..FillSettings::default()
        },
        progress,
        &AtomicBool::new(false),
    )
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
