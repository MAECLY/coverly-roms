mod common;

use std::sync::Arc;
use std::time::Duration;

use common::fill::{fill_world, request, wait_for, Recorder, ADVENTURE_USA, BOX, GBA};
use common::open;
use coverly_core::fill::Endpoints;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::net::testing::{png_bytes, HangingServer, MockResponse};
use coverly_core::net::NetConfig;
use coverly_core::plan::Decision;
use coverly_core::profiles::Media;
use coverly_core::progress::{PauseKind, Phase};
use coverly_core::write::{list_jobs, undo_last};
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::{
    ActionKind, DecisionIn, ItemFilter, JobProgressEvent, JobState, JobView, OutcomeKind,
};
use coverly_roms_lib::jobs::{FillConfig, JobEvents, JobManager};
use coverly_roms_lib::library::Session;

fn session(w: &common::fill::FillWorld) -> Arc<Session> {
    Arc::new(open(w.lib.path(), None).unwrap().0)
}

fn planned(
    w: &common::fill::FillWorld,
    jobs: &JobManager,
    rec: &Arc<Recorder>,
    ids: Option<Vec<u32>>,
) -> u64 {
    let v = jobs
        .start(7, w.cfg.clone(), session(w), &request(ids), rec.clone())
        .unwrap();
    // The job runs on its own thread, so a quick one may already be planned.
    assert!(
        matches!(v.state, JobState::Gathering | JobState::Planned),
        "{:?}",
        v.state
    );
    wait_for(rec, JobState::Planned).id
}

fn cover(w: &common::fill::FillWorld, stem: &str) -> std::path::PathBuf {
    w.lib.path().join(format!("ROMS/GBA/Imgs/{stem}.png"))
}

#[test]
fn dry_run_classifies_items_and_writes_nothing() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    let v = jobs.current().unwrap();
    let plan = v.plan.unwrap();
    assert_eq!(
        (plan.totals.auto, plan.totals.review, plan.totals.none),
        (3, 1, 0)
    );
    assert_eq!(plan.per_system[0].folder, "GBA");
    assert!(!w.lib.path().join("ROMS/GBA/Imgs").exists());
    assert!(rec
        .progress
        .lock()
        .unwrap()
        .iter()
        .any(|p| p.phase == Phase::Gather && p.job == id));
    let review = jobs.items(id, ItemFilter::Review).unwrap();
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].name, "004 Gldn Rsh");
    assert_eq!(review[0].entry_id, Some(3));
    assert_eq!(review[0].action, ActionKind::Review);
    assert!(!review[0].candidates.is_empty());
    assert_eq!(jobs.items(id, ItemFilter::All).unwrap().len(), 4);
}

#[test]
fn a_selection_only_plans_those_entries() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, Some(vec![0]));
    let all = jobs.items(id, ItemFilter::All).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].entry_id, Some(0));
}

fn actions(jobs: &JobManager, id: u64) -> Vec<(Option<u32>, ActionKind, usize)> {
    jobs.items(id, ItemFilter::All)
        .unwrap()
        .into_iter()
        .map(|i| (i.entry_id, i.action, i.candidates.len()))
        .collect()
}

#[test]
fn a_selection_matches_like_the_whole_library() {
    // Numbering is decided from the whole folder, not from the selection:
    // `001 Golden Sun` alone still has its prefix stripped.
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    let whole = actions(&jobs, id);
    for ids in [vec![0], vec![3], vec![2, 3]] {
        let rec = Arc::new(Recorder::default());
        let id = planned(&w, &jobs, &rec, Some(ids.clone()));
        let expected: Vec<_> = whole
            .iter()
            .filter(|(e, _, _)| e.is_some_and(|e| ids.contains(&e)))
            .cloned()
            .collect();
        assert_eq!(actions(&jobs, id), expected, "selection {ids:?}");
    }
    assert_eq!(whole[0].1, ActionKind::Auto);
    assert_eq!(whole[3].1, ActionKind::Review);
    assert!(whole[3].2 >= 1);
}

#[test]
fn decisions_the_plan_would_ignore_are_refused() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    let review = jobs.items(id, ItemFilter::Review).unwrap();
    let past = review[0].candidates.len();
    assert!(matches!(
        jobs.decide(
            id,
            &[DecisionIn {
                index: review[0].index,
                decision: Decision::Pick { candidate: past },
            }]
        ),
        Err(IpcError::BadRequest(_))
    ));
    assert_eq!(jobs.current().unwrap().decided, 0);
}

#[test]
fn review_decisions_feed_the_apply_and_touched_entries_are_reported() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    let review = jobs.items(id, ItemFilter::Review).unwrap();
    let v = jobs
        .decide(
            id,
            &[DecisionIn {
                index: review[0].index,
                decision: Decision::Pick { candidate: 0 },
            }],
        )
        .unwrap();
    assert_eq!(v.decided, 1);
    jobs.run(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    let result = done.result.unwrap();
    assert_eq!((result.filled, result.no_art, result.failed), (3, 1, 0));
    assert!(cover(&w, "004 Gldn Rsh").exists());
    let written = rec.written.lock().unwrap().clone();
    assert_eq!(written.len(), 1);
    let (generation, mut ids) = written[0].clone();
    ids.sort_unstable();
    assert_eq!((generation, ids), (7, vec![0, 1, 3]));
    let failed = jobs.items(id, ItemFilter::Failed).unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].name, "003 Missing Game");
    let outcome = failed[0].outcome.clone().unwrap();
    assert_eq!(outcome.status, OutcomeKind::Failed);
    assert_eq!(outcome.error, Some(ItemErrorKind::NoArt));
}

#[test]
fn undecided_review_items_are_not_written() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    assert_eq!(wait_for(&rec, JobState::Done).result.unwrap().filled, 2);
    assert!(!cover(&w, "004 Gldn Rsh").exists());
    let review = jobs.items(id, ItemFilter::Review).unwrap();
    assert_eq!(
        review[0].outcome.as_ref().unwrap().status,
        OutcomeKind::SkippedReview
    );
}

fn choice(index: u32, decision: Decision) -> DecisionIn {
    DecisionIn { index, decision }
}

/// What the finished job left for review is still there to review: it goes
/// into a journal of its own, and what was written stays written.
#[test]
fn an_image_reviewed_after_the_job_is_written_then() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    let first = wait_for(&rec, JobState::Done);
    let totals = first.result.unwrap();
    assert_eq!((totals.filled, totals.review, totals.no_art), (2, 1, 1));
    assert_eq!(totals.from, ["libretro"]);
    let covers = totals.covers.unwrap();
    assert_eq!((covers.games, covers.filled), (4, 2));

    // One already written cannot be decided again, and there is nothing
    // to run until something is accepted.
    assert!(jobs.decide(id, &[choice(0, Decision::Accept)]).is_err());
    assert_eq!(
        jobs.run(id, rec.clone()).unwrap_err(),
        IpcError::NothingToWrite
    );
    let no = jobs.decide(id, &[choice(3, Decision::Skip)]).unwrap();
    assert_eq!((no.ready, no.state), (0, JobState::Done));
    let totals = no.result.unwrap();
    assert_eq!((totals.review, totals.skipped), (0, 1));

    let yes = jobs.decide(id, &[choice(3, Decision::Accept)]).unwrap();
    assert_eq!(yes.ready, 1);
    let rec = Arc::new(Recorder::default());
    jobs.run(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert_eq!(done.ready, 0);
    let totals = done.result.unwrap();
    assert_eq!((totals.filled, totals.review), (3, 0));
    assert!(cover(&w, "004 Gldn Rsh").exists());
    assert_eq!(rec.written.lock().unwrap()[0].1, [3], "only that one");
    assert_eq!(done.journals.len(), 2);
    assert_eq!(done.journals[0], first.journals[0]);
    // Undo takes back the review alone.
    assert_eq!(undo_last(&w.cfg.data_dir).unwrap().removed.len(), 1);
    assert!(cover(&w, "001 Golden Sun").exists());
}

/// Two ROMs of one game share the cover file: the second finds it there,
/// and has a cover like the first.
#[test]
fn a_cover_that_another_rom_just_wrote_counts_as_one() {
    let w = fill_world();
    common::write(w.lib.path(), "ROMS/GBA/001 Golden Sun.zip", b"zip");
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    let totals = wait_for(&rec, JobState::Done).result.unwrap();
    assert_eq!((totals.filled, totals.existing), (2, 1));
    let covers = totals.covers.unwrap();
    assert_eq!((covers.games, covers.filled), (5, 3));
}

/// A second run paused half way resumes into its own journal.
#[test]
fn a_paused_second_run_resumes_where_it_was() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    let rush = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Golden%20Rush%20(USA).png";
    w.server
        .mock(rush, MockResponse::status(429).header("Retry-After", "0"));
    jobs.decide(id, &[choice(3, Decision::Accept)]).unwrap();
    let rec = Arc::new(Recorder::default());
    jobs.run(id, rec.clone()).unwrap();
    let paused = wait_for(&rec, JobState::Paused);
    assert_eq!(paused.journals.len(), 2);
    w.server
        .serve_libretro_image(GBA, BOX, "Golden Rush (USA).png", png_bytes(50, 50));
    jobs.resume(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert_eq!(done.journals, paused.journals);
    let totals = done.result.unwrap();
    assert_eq!((totals.filled, totals.not_done), (3, 0));
}

#[test]
fn a_skipped_item_is_not_written() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.decide(
        id,
        &[DecisionIn {
            index: 0,
            decision: Decision::Skip,
        }],
    )
    .unwrap();
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    assert!(!cover(&w, "001 Golden Sun").exists());
    assert!(cover(&w, "002 Golden Adventure").exists());
}

#[test]
fn resume_after_a_rate_limit_finishes_the_same_journal() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    // One worker: 001 is written, then 002 meets the rate limit. The job
    // keeps the configuration it started with for the run and the resume.
    let serial = Arc::new(FillConfig {
        net: NetConfig {
            concurrency: 1,
            retries: 0,
            ..NetConfig::default()
        },
        ..(*w.cfg).clone()
    });
    jobs.start(7, serial, session(&w), &request(None), rec.clone())
        .unwrap();
    let id = wait_for(&rec, JobState::Planned).id;
    w.server.mock(
        ADVENTURE_USA,
        MockResponse::status(429).header("Retry-After", "0"),
    );
    jobs.run(id, rec.clone()).unwrap();
    let paused = wait_for(&rec, JobState::Paused);
    let why = paused.paused.clone().unwrap();
    assert_eq!((why.phase, why.kind), (Phase::Apply, PauseKind::RateLimit));
    let journal = paused.journals[0].clone();
    w.server.mock(
        ADVENTURE_USA,
        MockResponse::ok(b"<html>oops</html>".to_vec()),
    );
    jobs.resume(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert_eq!(done.journals, vec![journal]);
    assert_eq!(done.result.unwrap().filled, 2);
    assert_eq!(list_jobs(&w.cfg.data_dir).unwrap().len(), 1);
    assert_eq!(undo_last(&w.cfg.data_dir).unwrap().removed.len(), 2);
}

/// The search itself paused: nobody was left to ask.
#[test]
fn a_paused_search_resumes_and_finds_every_game() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let once = Arc::new(FillConfig {
        net: NetConfig {
            retries: 0,
            ..NetConfig::default()
        },
        ..(*w.cfg).clone()
    });
    let later = MockResponse::status(429).header("Retry-After", "3600");
    w.server.mock("/", later);
    let v = jobs
        .start(7, once, session(&w), &request(None), rec.clone())
        .unwrap();
    let why = wait_for(&rec, JobState::Paused).paused.unwrap();
    assert_eq!((why.phase, why.kind), (Phase::Gather, PauseKind::RateLimit));
    w.server.serve_libretro_root(&[GBA]);
    jobs.resume(v.id, rec.clone()).unwrap();
    let plan = wait_for(&rec, JobState::Planned).plan.unwrap();
    let t = &plan.totals;
    assert_eq!((t.auto, t.review, t.none), (3, 1, 0));
    assert!(plan.troubles.is_empty(), "{:?}", plan.troubles);
}

#[test]
fn a_second_job_is_refused_while_one_runs() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let hang = HangingServer::start();
    let slow = Arc::new(FillConfig {
        endpoints: Endpoints {
            libretro: hang.base(),
            libretro_raw: hang.base(),
            database: hang.base(),
            gametdb: hang.base(),
            gametdb_art: hang.base(),
            wikidata: hang.base(),
            wikidata_sparql: hang.base(),
            x360db: hang.base(),
            steamgriddb: hang.base(),
            screenscraper: hang.base(),
        },
        net: NetConfig {
            retries: 0,
            timeout: Duration::from_millis(500),
            ..NetConfig::default()
        },
        ..(*w.cfg).clone()
    });
    let s = session(&w);
    let first = jobs
        .start(7, slow.clone(), s.clone(), &request(None), rec.clone())
        .unwrap();
    assert_eq!(
        jobs.start(7, slow, s.clone(), &request(None), rec.clone()),
        Err(IpcError::JobRunning)
    );
    assert!(jobs.busy());
    jobs.cancel(first.id).unwrap();
    assert_eq!(wait_for(&rec, JobState::Cancelled).id, first.id);
    assert!(!jobs.busy());
    // A stopped job is replaced; its id is then stale.
    jobs.start(7, w.cfg.clone(), s, &request(None), rec.clone())
        .unwrap();
    assert_eq!(jobs.cancel(first.id), Err(IpcError::StaleJob));
    wait_for(&rec, JobState::Planned);
}

#[test]
fn run_twice_is_refused_and_decisions_need_a_planned_job() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    assert!(matches!(
        jobs.run(id, rec.clone()),
        Err(IpcError::BadRequest(_))
    ));
    assert!(matches!(
        jobs.decide(
            id,
            &[DecisionIn {
                index: 0,
                decision: Decision::Accept
            }]
        ),
        Err(IpcError::BadRequest(_))
    ));
    wait_for(&rec, JobState::Done);
}

#[test]
fn bad_requests_are_refused_before_any_work() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let mut screenshots = request(None);
    screenshots.media = vec![Media::Screenshot];
    assert!(matches!(
        jobs.start(7, w.cfg.clone(), session(&w), &screenshots, rec.clone()),
        Err(IpcError::BadRequest(_))
    ));
    let mut mars = request(None);
    mars.regions = vec!["mars".into()];
    assert!(matches!(
        jobs.start(7, w.cfg.clone(), session(&w), &mars, rec.clone()),
        Err(IpcError::BadRequest(_))
    ));
    assert_eq!(jobs.current(), None);
    let id = planned(&w, &jobs, &rec, None);
    assert!(matches!(
        jobs.decide(
            id,
            &[DecisionIn {
                index: 99,
                decision: Decision::Accept
            }]
        ),
        Err(IpcError::BadRequest(_))
    ));
}

#[test]
fn candidate_images_are_png_previews() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    let bytes = jobs.candidate_image(&w.cfg, id, 0, 0).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert!(matches!(
        jobs.candidate_image(&w.cfg, id, 0, 9),
        Err(IpcError::BadRequest(_))
    ));
}

/// Events whose progress hook panics, as a bug in a worker would.
struct Panicking(Recorder);

impl JobEvents for Panicking {
    fn progress(&self, _: JobProgressEvent) {
        panic!("boom");
    }
    fn changed(&self, view: JobView) {
        self.0.changed(view);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        self.0.written(generation, ids);
    }
}

#[test]
fn a_panicking_worker_fails_the_job_instead_of_leaving_it_busy() {
    let w = fill_world();
    let jobs = JobManager::default();
    let ev = Arc::new(Panicking(Recorder::default()));
    jobs.start(7, w.cfg.clone(), session(&w), &request(None), ev.clone())
        .unwrap();
    let failed = wait_for(&ev.0, JobState::Failed);
    assert!(failed.error.is_some());
    assert!(!jobs.busy());
    // The manager still works: a new job plans normally.
    let rec = Arc::new(Recorder::default());
    planned(&w, &jobs, &rec, None);
}

#[test]
fn cancelling_a_planned_job_ends_it() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    assert_eq!(jobs.cancel(id).unwrap().state, JobState::Cancelled);
    assert!(matches!(
        jobs.run(id, rec.clone()),
        Err(IpcError::BadRequest(_))
    ));
}

// ── A job as location parts (library A.2 D53/D54) ─────────────────────

#[test]
fn one_part_view_has_one_journal_in_journals() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec, None);
    jobs.run(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert_eq!(done.journals.len(), 1);
    assert_eq!(done.locations.len(), 1);
    assert!(done.plan.unwrap().offline.is_empty());
}

#[test]
fn two_parts_on_one_session_have_global_item_indices() {
    use coverly_roms_lib::jobs::PartSpec;
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let s = session(&w);
    let part = |ids: Vec<u32>, label: &str| PartSpec {
        session: Arc::clone(&s),
        offset: 0,
        tag: Default::default(),
        label: label.into(),
        volume_id: None,
        location_id: None,
        entry_ids: Some(ids),
    };
    jobs.start_parts(
        7,
        w.cfg.clone(),
        vec![part(vec![0, 1], "A"), part(vec![2, 3], "B")],
        Vec::new(),
        None,
        &request(None),
        rec.clone(),
    )
    .unwrap();
    let id = wait_for(&rec, JobState::Planned).id;
    let all = jobs.items(id, ItemFilter::All).unwrap();
    let indices: Vec<u32> = all.iter().map(|i| i.index).collect();
    assert_eq!(indices, (0..all.len() as u32).collect::<Vec<_>>());
    let ids: Vec<Option<u32>> = all.iter().map(|i| i.entry_id).collect();
    assert_eq!(ids, vec![Some(0), Some(1), Some(2), Some(3)]);
    // The review item is in the second part: deciding it by its global
    // index writes it.
    let review = jobs.items(id, ItemFilter::Review).unwrap();
    assert_eq!(review[0].entry_id, Some(3));
    jobs.decide(
        id,
        &[DecisionIn {
            index: review[0].index,
            decision: Decision::Pick { candidate: 0 },
        }],
    )
    .unwrap();
    jobs.run(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert!(cover(&w, "004 Gldn Rsh").exists());
    assert_eq!(done.locations.len(), 2);
    assert_eq!(done.result.unwrap().filled, 3);
    let plan = done.plan.unwrap();
    assert_eq!(plan.per_system.len(), 1, "one GBA row for both parts");
    assert_eq!(plan.totals.auto + plan.totals.review, 4);
}
