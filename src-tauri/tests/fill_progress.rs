//! What the webview hears while a fill runs: what each game or image came
//! to, once it is over, and never more than the drawing can use.

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::fill::{fill_world, request, wait_for, FillWorld, Recorder, BOX, GBA};
use coverly_core::net::testing::{png_bytes, MockResponse};
use coverly_core::progress::{Ending, Phase, Tally};
use coverly_roms_lib::jobs::view::{JobProgressEvent, JobState, JobView};
use coverly_roms_lib::jobs::JobManager;
use coverly_roms_lib::library::Session;

fn session(w: &FillWorld) -> Arc<Session> {
    Arc::new(common::open(w.lib.path(), None).unwrap().0)
}

fn planned(w: &FillWorld, jobs: &JobManager, rec: &Arc<Recorder>) -> u64 {
    jobs.start(7, w.cfg.clone(), session(w), &request(None), rec.clone())
        .unwrap();
    until(rec, JobState::Planned).id
}

/// [`wait_for`], for as long as a large library takes.
fn until(rec: &Recorder, state: JobState) -> JobView {
    let there = || rec.changed.lock().unwrap().last().map(|v| v.state) == Some(state);
    for _ in 0..3000 {
        if there() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    wait_for(rec, state)
}

fn heard(rec: &Recorder, phase: Phase) -> Vec<JobProgressEvent> {
    let all = rec.progress.lock().unwrap();
    all.iter().filter(|e| e.phase == phase).cloned().collect()
}

fn landed(all: &[JobProgressEvent]) -> Vec<Ending> {
    all.iter().flat_map(|e| e.landed.clone()).collect()
}

#[test]
fn the_search_tells_each_game_and_ends_with_the_counts_of_the_plan() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    planned(&w, &jobs, &rec);
    let all = heard(&rec, Phase::Gather);
    assert_eq!(landed(&all), [Ending::Found; 4]);
    let last = all.last().unwrap();
    assert_eq!((last.done, last.total), (4, 4));
    let want = Tally {
        found: 4,
        ..Tally::default()
    };
    assert_eq!(last.tally, want);
    assert!(last.troubles.is_empty());
}

#[test]
fn a_search_with_nobody_there_tells_what_was_not_searched_and_who_is_down() {
    let w = fill_world();
    w.server.mock("/", MockResponse::status(503));
    w.server.mock("/raw", MockResponse::status(503));
    w.server.mock(
        &format!("/{}/{BOX}/", GBA.replace(' ', "%20")),
        MockResponse::status(503),
    );
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    planned(&w, &jobs, &rec);
    let all = heard(&rec, Phase::Gather);
    assert_eq!(landed(&all), [Ending::NotSearched; 4]);
    let last = all.last().unwrap();
    assert_eq!((last.tally.found, last.tally.not_searched), (0, 4));
}

#[test]
fn the_write_tells_an_image_only_once_it_is_written_or_has_failed() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec);
    jobs.run(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done).result.unwrap();
    let all = heard(&rec, Phase::Apply);
    assert!(all[0].landed.is_empty() && all[0].tally == Tally::default());
    let mut told = landed(&all);
    told.sort_by_key(|e| format!("{e:?}"));
    assert_eq!(told, [Ending::Filled, Ending::Filled, Ending::NoArt]);
    let last = all.last().unwrap();
    assert_eq!((last.done, last.total), (3, 3));
    assert_eq!(
        (last.tally.filled, last.tally.no_art, last.tally.failed),
        (done.filled, done.no_art, done.failed)
    );
    // What is counted is what was told, in every event.
    let mut sum = Tally::default();
    for e in &all {
        e.landed.iter().for_each(|x| sum.count(*x));
        assert_eq!(e.tally, sum);
        assert!(e.done >= sum.filled + sum.no_art + sum.failed);
    }
}

/// `n` invented games, all with their image in one list.
fn crowd(n: usize) -> FillWorld {
    let mut w = fill_world();
    Arc::get_mut(&mut w.cfg).unwrap().net.min_interval = Duration::ZERO;
    std::fs::remove_dir_all(w.lib.path().join("ROMS")).unwrap();
    let names: Vec<String> = (0..n).map(|i| format!("Quarry {i:05} (USA)")).collect();
    for name in &names {
        common::write(
            w.lib.path(),
            &format!("ROMS/GBA/{name}.gba"),
            name.as_bytes(),
        );
    }
    let files: Vec<String> = names.iter().map(|n| format!("{n}.png")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    w.server.serve_libretro_index(GBA, BOX, &files);
    for f in &files {
        w.server.serve_libretro_image(GBA, BOX, f, png_bytes(8, 8));
    }
    w
}

/// The most events a phase of `ms` milliseconds may send: one every 50 ms,
/// the first and the last of all, and the end of each image still in the
/// air at the end.
fn most(ms: u128) -> usize {
    (ms / 50) as usize + 12
}

#[test]
fn a_large_fill_sends_few_events_and_counts_every_game() {
    let n = std::env::var("COVERLY_FILL_CROWD").map_or(400, |v| v.parse().unwrap());
    let w = crowd(n);
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let from = Instant::now();
    let id = planned(&w, &jobs, &rec);
    let search = from.elapsed().as_millis();
    let from = Instant::now();
    jobs.run(id, rec.clone()).unwrap();
    until(&rec, JobState::Done);
    let write = from.elapsed().as_millis();
    for (phase, ms) in [(Phase::Gather, search), (Phase::Apply, write)] {
        let all = heard(&rec, phase);
        let bytes: usize = all
            .iter()
            .map(|e| serde_json::to_string(e).unwrap().len())
            .sum();
        println!(
            "{phase:?}: {n} in {ms} ms, {} events, {bytes} bytes",
            all.len()
        );
        assert!(all.len() <= most(ms), "{phase:?}: {} in {ms} ms", all.len());
        assert!(all.iter().all(|e| e.landed.len() <= 32));
        let last = all.last().unwrap();
        assert_eq!((last.done, last.total), (n, n));
        assert_eq!(last.tally.found + last.tally.filled, n);
    }
}

#[test]
fn a_paused_write_counts_once_what_it_tries_again() {
    let w = crowd(3);
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let cfg = coverly_roms_lib::jobs::FillConfig {
        net: coverly_core::net::NetConfig {
            concurrency: 1,
            ..w.cfg.net.clone()
        },
        ..(*w.cfg).clone()
    };
    jobs.start(7, Arc::new(cfg), session(&w), &request(None), rec.clone())
        .unwrap();
    let id = wait_for(&rec, JobState::Planned).id;
    let second = format!(
        "/{}/{BOX}/Quarry%2000001%20(USA).png",
        GBA.replace(' ', "%20")
    );
    w.server.mock(&second, MockResponse::status(429));
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Paused);
    let last = heard(&rec, Phase::Apply).pop().unwrap();
    assert_eq!((last.done, last.tally.filled), (1, 1), "{last:?}");

    w.server
        .serve_libretro_image(GBA, BOX, "Quarry 00001 (USA).png", png_bytes(8, 8));
    let again = Arc::new(Recorder::default());
    jobs.resume(id, again.clone()).unwrap();
    wait_for(&again, JobState::Done);
    let all = heard(&again, Phase::Apply);
    assert_eq!((all[0].done, all[0].tally.filled), (1, 1), "{:?}", all[0]);
    let last = all.last().unwrap();
    assert_eq!((last.done, last.total, last.tally.filled), (3, 3, 3));
}

/// [`crowd`] of 4 with one worker, and 2 games no source has.
fn with_missing() -> FillWorld {
    let mut w = crowd(4);
    for name in ["Plum Zzyx", "Wobble Vex"] {
        common::write(
            w.lib.path(),
            &format!("ROMS/GBA/{name}.gba"),
            name.as_bytes(),
        );
    }
    Arc::get_mut(&mut w.cfg).unwrap().net.concurrency = 1;
    w
}

/// Every number of a write only goes up, and never past what ended.
fn only_up(all: &[JobProgressEvent]) {
    let over = |t: &Tally| t.filled + t.replaced + t.no_art + t.failed;
    for e in all {
        assert_eq!(e.done, over(&e.tally), "{e:?}");
    }
    for w in all.windows(2) {
        assert!(w[0].done <= w[1].done, "{w:?}");
        assert!(w[0].tally.filled <= w[1].tally.filled, "{w:?}");
        assert!(w[0].tally.no_art <= w[1].tally.no_art, "{w:?}");
        assert!(w[0].tally.failed <= w[1].tally.failed, "{w:?}");
        assert_eq!(w[0].total, w[1].total, "{w:?}");
    }
}

#[test]
fn a_write_never_counts_what_the_search_found_no_art_for() {
    let w = with_missing();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec);
    let second = format!(
        "/{}/{BOX}/Quarry%2000001%20(USA).png",
        GBA.replace(' ', "%20")
    );
    w.server.mock(&second, MockResponse::status(429));
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Paused);
    w.server
        .serve_libretro_image(GBA, BOX, "Quarry 00001 (USA).png", png_bytes(8, 8));
    jobs.resume(id, rec.clone()).unwrap();
    let result = wait_for(&rec, JobState::Done).result.unwrap();
    assert_eq!((result.filled, result.no_art), (4, 2));
    let all = heard(&rec, Phase::Apply);
    only_up(&all);
    assert!(all.iter().all(|e| e.tally.no_art == 0), "{all:?}");
    let last = all.last().unwrap();
    assert_eq!((last.done, last.total, last.tally.filled), (4, 4, 4));
}

#[test]
fn a_write_after_a_later_review_starts_at_zero() {
    let w = fill_world();
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec);
    jobs.run(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    let yes = coverly_roms_lib::jobs::view::DecisionIn {
        index: 3,
        decision: coverly_core::plan::Decision::Accept,
    };
    jobs.decide(id, &[yes]).unwrap();
    let again = Arc::new(Recorder::default());
    jobs.run(id, again.clone()).unwrap();
    let result = wait_for(&again, JobState::Done).result.unwrap();
    assert_eq!(result.filled, 3);
    let all = heard(&again, Phase::Apply);
    only_up(&all);
    assert_eq!((all[0].done, all[0].total), (0, 1), "{:?}", all[0]);
    let last = all.last().unwrap();
    assert_eq!((last.done, last.total, last.tally.filled), (1, 1, 1));
}

/// Hears late the first event that says `at` images are over.
struct Slow {
    rec: Recorder,
    at: usize,
    slept: std::sync::atomic::AtomicBool,
}

impl coverly_roms_lib::jobs::JobEvents for Slow {
    fn progress(&self, e: JobProgressEvent) {
        let now = e.phase == Phase::Apply && e.done == self.at;
        if now && !self.slept.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(400));
        }
        self.rec.progress(e);
    }
    fn changed(&self, v: JobView) {
        self.rec.changed(v);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        self.rec.written(generation, ids);
    }
}

#[test]
fn events_of_several_workers_are_told_in_order() {
    let w = crowd(12);
    let (jobs, rec) = (JobManager::default(), Arc::new(Recorder::default()));
    let id = planned(&w, &jobs, &rec);
    let slow = Arc::new(Slow {
        rec: Recorder::default(),
        at: 9,
        slept: Default::default(),
    });
    jobs.run(id, slow.clone()).unwrap();
    wait_for(&slow.rec, JobState::Done);
    let all = heard(&slow.rec, Phase::Apply);
    only_up(&all);
    assert_eq!(all.last().unwrap().done, 12);
}
