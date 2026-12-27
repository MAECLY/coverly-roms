//! A cover fill whose sources cannot answer, from the job down to the JSON
//! the webview receives: it says which source failed and why, it never
//! runs a plan that writes nothing, and a repeat asks again.

mod common;

use std::sync::Arc;

use common::fill::{fill_world, request, wait_for, FillWorld, Recorder, BOX, GBA};
use common::open;
use coverly_core::net::testing::{apache_listing, MockResponse};
use coverly_roms_lib::jobs::view::{FillRequest, JobState};
use coverly_roms_lib::jobs::JobManager;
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
