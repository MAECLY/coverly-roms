//! A cover fill whose sources cannot answer, from the job down to the JSON
//! the webview receives: it says which source failed and why, it never
//! runs a plan that writes nothing, and a repeat asks again.

mod common;

use std::sync::Arc;

use common::fill::{fill_world, request, wait_for, FillWorld, Recorder, BOX, GBA};
use common::open;
use coverly_core::fill::Endpoints;
use coverly_core::integrations::status::ServiceState;
use coverly_core::net::testing::{apache_listing, MockResponse};
use coverly_core::sources::screenscraper::AccountCheck;
use coverly_core::sources::KeyCheck;
use coverly_core::systems::SystemDb;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::{
    FillRequest, ItemFilter, JobState, PendingOf, SourceAnswerView,
};
use coverly_roms_lib::jobs::JobManager;
use coverly_roms_lib::state::AppState;
use serde_json::{json, Value};

const GBA_BOX: &str = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/";
const GBA_DAT: &str = "/metadat/no-intro/Nintendo%20-%20Game%20Boy%20Advance.dat";

fn enable(w: &mut FillWorld, ids: &[&str]) {
    let cfg = Arc::get_mut(&mut w.cfg).unwrap();
    for e in &mut cfg.settings.sources.order {
        e.enabled = ids.contains(&e.id.as_str());
    }
}

/// The server answers 200 and lists nothing, and every folder is a 404.
fn outage(w: &FillWorld) {
    let empty = apache_listing("Index of /", &[]).into_bytes();
    w.server.mock("/", MockResponse::ok(empty));
    w.server.mock(GBA_BOX, MockResponse::status(404));
}

fn plan(w: &FillWorld, jobs: &JobManager, req: &FillRequest) -> (u64, Value) {
    let rec = Arc::new(Recorder::default());
    let session = Arc::new(open(w.lib.path(), None).unwrap().0);
    let id = jobs
        .start(7, w.cfg.clone(), session, req, rec.clone())
        .unwrap()
        .id;
    wait_for(&rec, JobState::Planned);
    let view = serde_json::to_value(jobs.current().unwrap()).unwrap();
    (id, view["plan"].clone())
}

#[test]
fn the_screen_is_told_which_source_is_down_and_which_has_no_key() {
    let mut w = fill_world();
    enable(&mut w, &["libretro", "steamgriddb"]);
    outage(&w);
    let jobs = JobManager::default();
    let (id, plan) = plan(&w, &jobs, &request(None));
    assert_eq!(
        plan["troubles"],
        json!([
            { "source": "steamgriddb", "kind": "missing-key" },
            { "source": "libretro", "kind": "not-responding" },
        ])
    );
    assert_eq!(plan["search"]["outcome"], "none");
    assert_eq!(plan["search"]["not_searched"], 4);
    let sources = plan["search"]["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0]["source"], "libretro");
    assert_eq!(sources[0]["trouble"], "not-responding");
    assert_eq!(sources[0]["answered"], "nothing");
    assert!(sources[0]["asked_at"].as_i64().unwrap() > 1_700_000_000);
    assert_eq!(sources[1]["trouble"], "missing-key");
    assert!(sources[1].get("asked_at").is_none(), "nobody asked it");

    // Nothing to write: it does not run, and leaves no journal.
    let rec = Arc::new(Recorder::default());
    let refused = jobs.run(id, rec).unwrap_err();
    assert_eq!(
        serde_json::to_value(&refused).unwrap(),
        json!({ "code": "nothing-to-write" })
    );
    let after = jobs.current().unwrap();
    assert_eq!(after.state, JobState::Planned);
    assert!(after.journals.is_empty() && after.result.is_none());
    assert!(!w.dirs.path().join("data/jobs").exists());
}

#[test]
fn a_search_nobody_can_answer_ends_after_reading_the_root() {
    let mut w = fill_world();
    enable(&mut w, &["libretro", "steamgriddb"]);
    outage(&w);
    plan(&w, &JobManager::default(), &request(None));
    let asked: Vec<String> = w.server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(asked, ["/"]);
    assert_eq!(w.server.hits(GBA_DAT), 0);
}

#[test]
fn a_repeat_after_the_outage_finds_the_covers() {
    let mut w = fill_world();
    enable(&mut w, &["libretro"]);
    outage(&w);
    let jobs = JobManager::default();
    let again = FillRequest {
        refresh_sources: vec!["libretro".into()],
        ..request(None)
    };
    for req in [request(None), again.clone()] {
        let (_, p) = plan(&w, &jobs, &req);
        assert_eq!(p["search"]["outcome"], "none");
    }
    // Half back: the root lists the system, its folder is not there yet.
    w.server.serve_libretro_root(&[GBA]);
    let (_, p) = plan(&w, &jobs, &again);
    assert_eq!(p["totals"]["auto"], 0);
    w.server
        .serve_libretro_index(GBA, BOX, &["Golden Sun (USA, Europe).png"]);
    // Not even a plain fill keeps «it has none» from that moment.
    let (id, p) = plan(&w, &jobs, &request(None));
    assert!(p["totals"]["auto"].as_u64().unwrap() > 0, "{p}");
    assert_eq!(p["search"]["outcome"], "full");
    assert!(p.get("troubles").is_none());
    jobs.run(id, Arc::new(Recorder::default())).unwrap();
}

fn totals(jobs: &JobManager) -> Value {
    serde_json::to_value(jobs.current().unwrap().result.unwrap()).unwrap()
}

fn pending_of(job: u64, sources: &[&str]) -> FillRequest {
    let sources: Vec<String> = sources.iter().map(|s| s.to_string()).collect();
    FillRequest {
        refresh_sources: sources.clone(),
        pending: Some(PendingOf { job, sources }),
        ..request(None)
    }
}

/// One system of two answers: its covers are written, the others wait, and
/// a repeat looks for those alone.
#[test]
fn what_was_not_searched_is_counted_and_can_be_searched_alone() {
    let mut w = fill_world();
    enable(&mut w, &["libretro", "steamgriddb"]);
    common::write(w.lib.path(), "ROMS/SFC/Tin Comet (USA).sfc", b"tin");
    let snes = "Nintendo - Super Nintendo Entertainment System";
    w.server.serve_libretro_root(&[GBA, snes]);
    let folder = "/Nintendo%20-%20Super%20Nintendo%20Entertainment%20System/Named_Boxarts/";
    w.server.mock(folder, MockResponse::status(503));

    let jobs = JobManager::default();
    let (id, p) = plan(&w, &jobs, &request(None));
    assert_eq!(p["totals"]["none"], 1);
    assert_eq!(p["totals"]["not_searched"], 1);
    let rec = Arc::new(Recorder::default());
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    let t = totals(&jobs);
    assert_eq!(
        t["not_searched"],
        json!([{ "sources": ["libretro", "steamgriddb"], "count": 1 }])
    );
    assert_eq!(t["covers"], json!({ "games": 5, "filled": 2 }));
    let sum: u64 = ["filled", "replaced", "review", "failed", "no_art"]
        .into_iter()
        .map(|k| t[k].as_u64().unwrap())
        .sum();
    assert_eq!(sum + 1, 5, "{t}");

    // Still down: asking says so, and the job stays as it was.
    let answers = || jobs.source_answers(&w.cfg, id, "libretro").unwrap();
    assert!(answers().is_err());
    assert_eq!(jobs.current().unwrap().id, id);

    w.server
        .serve_libretro_index(snes, BOX, &["Tin Comet (USA).png"]);
    assert!(answers().is_ok());
    let (next, p) = plan(&w, &jobs, &pending_of(id, &["libretro"]));
    assert_eq!(
        p["totals"],
        json!({ "auto": 1, "review": 0, "none": 0, "not_searched": 0 })
    );
    let items = jobs.items(next, ItemFilter::All).unwrap();
    assert_eq!(items[0].name, "Tin Comet (USA)");

    // The job it came from is gone, and nothing waits in this one.
    let start = |req: &FillRequest| {
        let session = Arc::new(open(w.lib.path(), None).unwrap().0);
        jobs.start(
            7,
            w.cfg.clone(),
            session,
            req,
            Arc::new(Recorder::default()),
        )
        .unwrap_err()
    };
    assert_eq!(start(&pending_of(id, &["libretro"])), IpcError::StaleJob);
    assert!(matches!(
        start(&pending_of(next, &["libretro"])),
        IpcError::BadRequest(_)
    ));
}

#[test]
fn art_a_key_could_find_is_counted_apart() {
    let mut w = fill_world();
    enable(&mut w, &["libretro", "steamgriddb"]);
    common::write(w.lib.path(), "ROMS/GBA/Quiet Ember.gba", b"quiet");
    let jobs = JobManager::default();
    let (id, _) = plan(&w, &jobs, &request(None));
    let rec = Arc::new(Recorder::default());
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    let t = totals(&jobs);
    assert_eq!(t["not_searched"], json!([]));
    // The missing image of 003 and the game nobody knows.
    assert_eq!(t["no_art"], 2);
    assert_eq!(
        t["with_key"],
        json!([{ "sources": ["steamgriddb"], "count": 1 }])
    );
}

/// ScreenScraper accepts the account and says in the same answer that the
/// limit of today is reached: a repeat would bring nothing.
#[test]
fn a_good_key_with_its_limit_reached_does_not_answer() {
    let check = |verdict, spent| {
        let c = AccountCheck {
            verdict,
            quota: None,
            spent,
        };
        serde_json::to_value(SourceAnswerView::of_check("screenscraper", &c, 7)).unwrap()
    };
    assert_eq!(
        check(KeyCheck::Ok, false),
        json!({ "source": "screenscraper", "answers": true, "asked_at": 7 })
    );
    let limit = json!({
        "source": "screenscraper", "answers": false, "trouble": "exhausted", "asked_at": 7
    });
    assert_eq!(check(KeyCheck::Ok, true), limit);
    assert_eq!(check(KeyCheck::RateLimited, true), limit);
    assert_eq!(
        check(KeyCheck::Offline, false),
        json!({ "source": "screenscraper", "answers": false, "asked_at": 7 })
    );
}

/// A job left waiting because no address answers, and how the status bar
/// tells it after asking `source` again about it.
fn asked_again(source: &str, at: Endpoints) -> (ServiceState, ServiceState) {
    let w = fill_world();
    let mut cfg = (*w.cfg).clone();
    cfg.endpoints = at;
    let st = AppState::new(w.dirs.path().to_path_buf(), cfg);
    common::fast(&st);
    let state = || {
        let views = st.integrations_status();
        views.iter().find(|v| v.id == source).unwrap().status.state
    };
    let view = st
        .open(w.lib.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    let rec = Arc::new(Recorder::default());
    let id = st
        .start_fill(view.generation, &request(None), rec.clone())
        .unwrap()
        .id;
    wait_for(&rec, JobState::Paused);
    let before = state();
    st.check_fill_sources(id, &[source.to_string()]).unwrap();
    (before, state())
}

/// Asking again without a connection does not turn it into an outage of
/// libretro. No game waits for the catalogues: nobody asks them.
#[test]
fn asking_again_without_a_connection_does_not_blame_the_source() {
    let offline = ServiceState::Offline;
    assert_eq!(asked_again("libretro", nowhere()), (offline, offline));
    let unchecked = ServiceState::Unchecked;
    let catalogues = asked_again("libretro-database", nowhere());
    assert_eq!(catalogues, (unchecked, unchecked));
}

/// Every address refuses the connection.
fn nowhere() -> Endpoints {
    let no = || "http://127.0.0.1:1".to_string();
    Endpoints {
        libretro: no(),
        libretro_raw: no(),
        database: no(),
        gametdb: no(),
        gametdb_art: no(),
        wikidata: no(),
        wikidata_sparql: no(),
        x360db: no(),
        steamgriddb: no(),
        screenscraper: no(),
    }
}
