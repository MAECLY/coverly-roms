//! One fill job across the library's locations (library A.2 D53–D56):
//! one part per connected location under one journal group, offline
//! locations left out and named, each part's drive checked before it
//! starts, «Continuar sin {disco}», one undo for every part, and the
//! proactive pause when a drive leaves.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::fill::{fill_world, request, wait_for, FillWorld, Recorder};
use coverly_core::progress::{PauseKind, Phase};
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::list_jobs;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::{JobState, JobView, PartStateView};
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::view::LibraryView;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

const GAMES: [(&str, &str); 4] = [
    ("001 Golden Sun.gba", "golden-sun-bytes"),
    ("002 Golden Adventure.gba", "adv"),
    ("003 Missing Game.gba", "missing"),
    ("004 Gldn Rsh.gba", "rush"),
];

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
    w: FillWorld,
}

impl Fx {
    fn main(&self) -> PathBuf {
        self.base.join("ROMS")
    }
    fn card(&self) -> PathBuf {
        self.base.join("TinyExt")
    }
    fn tiny(&self) -> PathBuf {
        self.card().join("Arcade")
    }
    fn data(&self) -> PathBuf {
        self.base.join("data")
    }
}

fn fx() -> Fx {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
    let f = Fx {
        _tmp: tmp,
        base,
        resolver,
        w: fill_world(),
    };
    for root in [f.main(), f.tiny()] {
        for (name, bytes) in GAMES {
            common::write(&root, &format!("GBA/{name}"), bytes.as_bytes());
        }
    }
    f.resolver.mount(&f.card(), "uuid:TINY");
    f
}

/// The library on `ROMS` (main) and `TinyExt/Arcade`, opened.
fn opened(f: &Fx) -> (Arc<AppState>, LibraryView) {
    let cfg = FillConfig {
        cache_dir: f.base.join("cache"),
        data_dir: f.data(),
        overrides_dir: f.data(),
        ..(*f.w.cfg).clone()
    };
    let st = Arc::new(
        AppState::new(f.base.join("config"), cfg).with_volume_resolver(f.resolver.clone()),
    );
    common::fast(&st);
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.main().display().to_string()],
    )
    .unwrap();
    st.add_library_root(&f.tiny().display().to_string())
        .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations.len(), 2);
    (st, view)
}

fn pngs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(root) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(pngs(&p));
        } else if p.extension().is_some_and(|x| x == "png") {
            out.push(p);
        }
    }
    out
}

fn start(st: &AppState, view: &LibraryView, ids: Option<Vec<u32>>, rec: &Arc<Recorder>) -> u64 {
    st.start_fill(view.generation, &request(ids), rec.clone())
        .unwrap();
    wait_for(rec, JobState::Planned).id
}

fn run_to(st: &AppState, view: &LibraryView, state: JobState) -> (Arc<Recorder>, JobView) {
    let rec = Arc::new(Recorder::default());
    let id = start(st, view, None, &rec);
    st.run_fill(id, rec.clone()).unwrap();
    let v = wait_for(&rec, state);
    (rec, v)
}

#[test]
fn whole_library_fill_spans_both_locations() {
    let f = fx();
    let (st, view) = opened(&f);
    let (_, done) = run_to(&st, &view, JobState::Done);
    assert_eq!(done.journals.len(), 2, "{done:?}");
    assert!(!pngs(&f.main()).is_empty());
    assert!(!pngs(&f.tiny()).is_empty());
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Done]);
    assert_eq!(done.locations_written.len(), 2);
    let jobs = list_jobs(&f.data()).unwrap();
    let ours: Vec<_> = jobs
        .iter()
        .filter(|j| done.journals.contains(&j.job))
        .collect();
    assert_eq!(ours.len(), 2);
    assert!(ours[0].group.is_some());
    assert_eq!(ours[0].group, ours[1].group, "one job group");
    let roots: Vec<String> = ours
        .iter()
        .map(|j| j.location.as_ref().unwrap().root_id.clone())
        .collect();
    assert_ne!(roots[0], roots[1], "each journal names its own location");
}

#[test]
fn selection_on_two_locations_is_one_job() {
    let f = fx();
    let (st, view) = opened(&f);
    let on_main = view.entries.iter().find(|e| e.location == 0).unwrap().id;
    let on_tiny = view.entries.iter().find(|e| e.location == 1).unwrap().id;
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, Some(vec![on_main, on_tiny]), &rec);
    let items = st
        .jobs()
        .items(id, coverly_roms_lib::jobs::view::ItemFilter::All)
        .unwrap();
    let mut ids: Vec<u32> = items.iter().filter_map(|i| i.entry_id).collect();
    ids.sort_unstable();
    let mut want = vec![on_main, on_tiny];
    want.sort_unstable();
    assert_eq!(ids, want);
    let v = st.jobs().current().unwrap();
    assert_eq!(v.locations.len(), 2);
}

#[test]
fn offline_location_is_skipped_and_named() {
    let f = fx();
    let (st, _) = opened(&f);
    let tiny_games = 4;
    let away = f.base.join("away");
    f.resolver.unmount(&f.card());
    fs::rename(f.card(), &away).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let rec = Arc::new(Recorder::default());
    start(&st, &view, None, &rec);
    let v = st.jobs().current().unwrap();
    let plan = v.plan.unwrap();
    assert_eq!(plan.offline.len(), 1, "{plan:?}");
    assert_eq!(plan.offline[0].label, "TinyExt");
    assert_eq!(plan.offline[0].entries, tiny_games);
    assert_eq!(v.locations.len(), 1);
    assert!(pngs(&away).is_empty());
}

#[test]
fn no_connected_location_is_location_offline() {
    let f = fx();
    let (st, view) = opened(&f);
    let library = st.open_library(view.generation).unwrap();
    for s in &library.slots {
        s.part.set_gone();
    }
    let rec = Arc::new(Recorder::default());
    match st.start_fill(view.generation, &request(None), rec) {
        Err(IpcError::LocationOffline { volume }) => assert!(!volume.is_empty()),
        other => panic!("expected location-offline, got {other:?}"),
    }
}

/// Plans a whole-library fill, then takes TinyExt's folder away before
/// the run: the job pauses at TinyExt's part.
fn paused_at_tiny(f: &Fx, st: &AppState, view: &LibraryView) -> (Arc<Recorder>, u64, PathBuf) {
    let rec = Arc::new(Recorder::default());
    let id = start(st, view, None, &rec);
    let away = f.base.join("away");
    fs::rename(f.tiny(), &away).unwrap();
    st.run_fill(id, rec.clone()).unwrap();
    let paused = wait_for(&rec, JobState::Paused);
    let why = paused.paused.clone().unwrap();
    assert_eq!((why.phase, why.kind), (Phase::Apply, PauseKind::Volume));
    assert_eq!(why.location.as_ref().unwrap().label, "TinyExt");
    (rec, id, away)
}

#[test]
fn part_start_rechecks_its_drive() {
    let f = fx();
    let (st, view) = opened(&f);
    let (_, _, away) = paused_at_tiny(&f, &st, &view);
    assert!(!pngs(&f.main()).is_empty(), "the main location was filled");
    assert!(pngs(&away).is_empty(), "nothing under TinyExt");
    assert!(!f.tiny().exists());
}

#[test]
fn skip_location_finishes_the_other_part() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, _) = paused_at_tiny(&f, &st, &view);
    st.skip_fill_location(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Skipped]);
    assert!(done.paused.is_none());
}

#[test]
fn skip_location_is_refused_unless_paused_on_a_drive() {
    let f = fx();
    let (st, view) = opened(&f);
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    assert!(matches!(
        st.skip_fill_location(id, rec),
        Err(IpcError::BadRequest(_))
    ));
}

#[test]
fn resume_refused_while_part_gone() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, away) = paused_at_tiny(&f, &st, &view);
    fs::rename(&away, f.tiny()).unwrap();
    // The folder is back but the location is still marked gone (no
    // refresh yet): the backend refuses the resume.
    let tiny_id = view.locations[1].id.clone().unwrap();
    st.location_gone(&tiny_id);
    assert!(matches!(
        st.resume_fill(id, rec.clone()),
        Err(IpcError::LocationOffline { .. })
    ));
    // After the reconnect refresh it resumes and finishes.
    st.refresh_location(view.generation, &tiny_id, &mut |_| {})
        .unwrap();
    st.resume_fill(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    assert!(!pngs(&f.tiny()).is_empty());
    assert_eq!(done.journals.len(), 2);
}

#[test]
fn undo_last_undoes_both_parts() {
    let f = fx();
    let (st, view) = opened(&f);
    run_to(&st, &view, JobState::Done);
    assert!(!pngs(&f.main()).is_empty() && !pngs(&f.tiny()).is_empty());
    // With TinyExt away the undo is refused whole.
    let away = f.base.join("away");
    fs::rename(f.card(), &away).unwrap();
    f.resolver.unmount(&f.card());
    assert!(matches!(
        st.undo_last_job(view.generation),
        Err(IpcError::LocationOffline { .. })
    ));
    assert!(!pngs(&f.main()).is_empty(), "nothing undone");
    fs::rename(&away, f.card()).unwrap();
    f.resolver.mount(&f.card(), "uuid:TINY");
    let view = st.open_my_library(&mut |_| {}).unwrap();
    st.undo_last_job(view.generation).unwrap();
    assert!(pngs(&f.main()).is_empty(), "{:?}", pngs(&f.main()));
    assert!(pngs(&f.tiny()).is_empty(), "{:?}", pngs(&f.tiny()));
}

/// Waits (at most 20 s) for `cond`.
fn eventually(mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ── The proactive pause (A.2 D56) ─────────────────────────────────────

use coverly_core::progress::Phase as P;
use coverly_roms_lib::jobs::view::JobProgressEvent;
use coverly_roms_lib::jobs::JobEvents;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// When to call `trigger`: the first progress event of `phase` after
/// `after` parts wrote (or, for gather, after `after` gathers ended).
struct Hook {
    rec: Recorder,
    phase: P,
    after: usize,
    seen: AtomicUsize,
    fired: AtomicBool,
    trigger: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Hook {
    fn new(phase: P, after: usize, trigger: impl FnOnce() + Send + 'static) -> Arc<Hook> {
        Arc::new(Hook {
            rec: Recorder::default(),
            phase,
            after,
            seen: AtomicUsize::new(0),
            fired: AtomicBool::new(false),
            trigger: Mutex::new(Some(Box::new(trigger))),
        })
    }
}

impl JobEvents for Hook {
    fn progress(&self, event: JobProgressEvent) {
        if event.phase == self.phase
            && self.seen.load(Ordering::SeqCst) >= self.after
            && !self.fired.swap(true, Ordering::SeqCst)
        {
            if let Some(t) = self.trigger.lock().unwrap().take() {
                t();
            }
        }
        self.rec.progress(event);
    }
    fn changed(&self, view: JobView) {
        self.rec.changed(view);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        if self.phase == P::Apply {
            self.seen.fetch_add(1, Ordering::SeqCst);
        }
        self.rec.written(generation, ids);
    }
    fn gathered(
        &self,
        _: &[coverly_core::sources::SourceTrouble],
        _: &std::collections::BTreeSet<String>,
    ) {
        if self.phase == P::Gather {
            self.seen.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn serial(st: &AppState) {
    let out = st
        .update_settings(&serde_json::json!({"network": {"concurrency": 1}}))
        .unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

#[test]
fn drive_leaving_mid_apply_pauses_before_next_item() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    // The drive leaves as TinyExt's part begins; its folder is still
    // readable, so only the monitor's word stops the writes.
    let hook = {
        let st = Arc::clone(&st);
        Hook::new(P::Apply, 1, move || st.location_gone(&tiny_id))
    };
    st.run_fill(id, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    let why = paused.paused.unwrap();
    assert_eq!(why.kind, PauseKind::Volume);
    assert_eq!(why.location.unwrap().label, "TinyExt");
    assert!(!pngs(&f.main()).is_empty());
    assert!(pngs(&f.tiny()).len() <= 1, "{:?}", pngs(&f.tiny()));
}

#[test]
fn drive_leaving_during_gather_pauses_the_gather() {
    let f = fx();
    let (st, view) = opened(&f);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let hook = {
        let st = Arc::clone(&st);
        Hook::new(P::Gather, 1, move || st.location_gone(&tiny_id))
    };
    st.start_fill(view.generation, &request(None), hook.clone())
        .unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    let why = paused.paused.unwrap();
    assert_eq!((why.phase, why.kind), (Phase::Gather, PauseKind::Volume));
    assert_eq!(why.location.unwrap().label, "TinyExt");
    // «Continuar sin TinyExt»: the plan of the main location is ready.
    st.skip_fill_location(paused.id, hook.clone()).unwrap();
    let planned = wait_for(&hook.rec, JobState::Planned);
    assert_eq!(planned.locations[1].state, PartStateView::Skipped);
}

#[test]
fn pending_part_is_not_paused_early() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    // TinyExt leaves while the main location's part applies.
    let hook = {
        let st = Arc::clone(&st);
        Hook::new(P::Apply, 0, move || st.location_gone(&tiny_id))
    };
    st.run_fill(id, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    let states: Vec<PartStateView> = paused.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Paused]);
    assert_eq!(
        paused.paused.unwrap().location.unwrap().label,
        "TinyExt",
        "paused when its turn came"
    );
    assert!(pngs(&f.tiny()).is_empty());
}

#[test]
fn unmount_pauses_a_running_fill() {
    use coverly_core::volumes::watch::testing::FakeWatcher;
    use coverly_roms_lib::locations::LocationMonitor;
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let watcher = FakeWatcher::new();
    let wake = watcher.handle();
    let monitor = LocationMonitor::start(Arc::clone(&st), Box::new(watcher), Arc::new(|_| {}));
    eventually(|| monitor.db_opens() >= 1);
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    // As TinyExt's part begins, the card is unplugged: the monitor sees it
    // (the hook waits for that) and the part pauses before its first item.
    let hook = {
        let st = Arc::clone(&st);
        let resolver = Arc::clone(&f.resolver);
        let card = f.card();
        let generation = view.generation;
        Hook::new(P::Apply, 1, move || {
            resolver.unmount(&card);
            wake.wake();
            eventually(|| {
                st.open_library(generation)
                    .map(|l| l.slots[1].part.is_gone())
                    .unwrap_or(true)
            });
            std::thread::sleep(Duration::from_millis(50));
        })
    };
    st.run_fill(id, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    let why = paused.paused.unwrap();
    assert_eq!(why.kind, PauseKind::Volume);
    assert_eq!(why.location.unwrap().label, "TinyExt");
    assert!(pngs(&f.tiny()).is_empty(), "{:?}", pngs(&f.tiny()));
    monitor.stop();
}

#[test]
fn location_lost_matches_by_component_not_prefix() {
    let f = fx();
    let (st, view) = opened(&f);
    let seen: Arc<Mutex<Vec<bool>>> = Arc::default();
    // While the main location's part gathers: `<base>/ROM` is a prefix of
    // its path but not a parent folder; `<base>/ROMS` is the location.
    let hook = {
        let st = Arc::clone(&st);
        let seen = Arc::clone(&seen);
        let (prefix, other, parent) = (f.base.join("ROM"), f.base.join("TinyEx"), f.main());
        Hook::new(P::Gather, 0, move || {
            let jobs = st.jobs();
            let a = jobs.location_lost(None, &prefix);
            let b = jobs.location_lost(None, &other);
            let c = jobs.location_lost(None, &parent);
            seen.lock().unwrap().extend([a, b, c]);
        })
    };
    st.start_fill(view.generation, &request(None), hook.clone())
        .unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    assert_eq!(*seen.lock().unwrap(), [false, false, true]);
    // The one that matched is the main location's own part.
    assert_eq!(
        paused.paused.unwrap().location.unwrap().label,
        view.locations[0].label
    );
}

#[test]
fn history_rows_carry_group_and_location() {
    let f = fx();
    let (st, view) = opened(&f);
    let (_, done) = run_to(&st, &view, JobState::Done);
    let rows: Vec<_> = st
        .job_history()
        .unwrap()
        .into_iter()
        .filter(|r| done.journals.contains(&r.job))
        .collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].group.is_some());
    assert_eq!(rows[0].group, rows[1].group);
    let mut labels: Vec<String> = rows
        .iter()
        .map(|r| r.location.as_ref().unwrap().label.clone())
        .collect();
    labels.sort();
    let mut want: Vec<String> = view.locations.iter().map(|l| l.label.clone()).collect();
    want.sort();
    assert_eq!(labels, want);
}

#[test]
fn gather_pause_on_the_first_part_then_continue_without_it_runs() {
    let f = fx();
    let (st, view) = opened(&f);
    let main_id = view.locations[0].id.clone().unwrap();
    // The main location's drive leaves while it is gathered.
    let hook = {
        let st = Arc::clone(&st);
        Hook::new(P::Gather, 0, move || st.location_gone(&main_id))
    };
    st.start_fill(view.generation, &request(None), hook.clone())
        .unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    assert_eq!(
        paused.paused.unwrap().location.unwrap().label,
        view.locations[0].label
    );
    // «Continuar sin»: TinyExt is gathered, then the job runs on it alone.
    st.skip_fill_location(paused.id, hook.clone()).unwrap();
    let planned = wait_for(&hook.rec, JobState::Planned);
    assert_eq!(planned.locations[0].state, PartStateView::Skipped);
    st.run_fill(planned.id, hook.clone()).unwrap();
    let done = wait_for(&hook.rec, JobState::Done);
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Skipped, PartStateView::Done]);
    assert!(pngs(&f.main()).is_empty(), "{:?}", pngs(&f.main()));
    assert!(!pngs(&f.tiny()).is_empty());
}

#[test]
fn first_part_gone_after_the_plan_pauses_on_it_instead_of_refusing() {
    let f = fx();
    let (st, view) = opened(&f);
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    let main_id = view.locations[0].id.clone().unwrap();
    st.location_gone(&main_id);
    // Several locations: the run starts and pauses on the missing one.
    st.run_fill(id, rec.clone()).unwrap();
    let paused = wait_for(&rec, JobState::Paused);
    let why = paused.paused.unwrap();
    assert_eq!((why.phase, why.kind), (Phase::Apply, PauseKind::Volume));
    assert_eq!(why.location.unwrap().label, view.locations[0].label);
    st.skip_fill_location(id, rec.clone()).unwrap();
    wait_for(&rec, JobState::Done);
    assert!(pngs(&f.main()).is_empty());
    assert!(!pngs(&f.tiny()).is_empty());
}

#[test]
fn one_progress_across_locations() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let (rec, done) = run_to(&st, &view, JobState::Done);
    assert_eq!(done.journals.len(), 2);
    let events = rec.progress.lock().unwrap().clone();
    for phase in [Phase::Gather, Phase::Apply] {
        let ours: Vec<_> = events.iter().filter(|e| e.phase == phase).collect();
        assert!(!ours.is_empty(), "{phase:?}");
        for w in ours.windows(2) {
            assert!(
                w[1].done >= w[0].done,
                "{phase:?} went back: {} then {}",
                w[0].done,
                w[1].done
            );
        }
        // Both parts count: the last event is past the first part's own
        // count (4 games each).
        assert!(ours.last().unwrap().done >= 4, "{phase:?}: {ours:?}");
    }
    let apply: Vec<_> = events.iter().filter(|e| e.phase == Phase::Apply).collect();
    let total = apply[0].total;
    assert!(apply.iter().all(|e| e.total == total), "{apply:?}");
}

/// TinyExt's card comes back mounted at `TinyExt 1` with `uuid` (the
/// folder `away` is put back first when given); the reconnect refresh
/// runs. Returns the location's new folder.
fn remount_moved(
    f: &Fx,
    st: &AppState,
    view: &LibraryView,
    away: Option<&Path>,
    uuid: &str,
) -> PathBuf {
    if let Some(away) = away {
        fs::rename(away, f.tiny()).unwrap();
    }
    let moved = f.base.join("TinyExt 1");
    f.resolver.unmount(&f.card());
    fs::rename(f.card(), &moved).unwrap();
    f.resolver.mount(&moved, uuid);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let refreshed = st
        .refresh_location(view.generation, &tiny_id, &mut |_| {})
        .unwrap();
    assert!(
        refreshed.locations[1]
            .path
            .starts_with(&moved.display().to_string()),
        "{:?}",
        refreshed.locations[1]
    );
    moved.join("Arcade")
}

#[test]
fn resume_on_a_drive_back_at_another_path_rebinds_and_finishes() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, away) = paused_at_tiny(&f, &st, &view);
    let moved = remount_moved(&f, &st, &view, Some(&away), "uuid:TINY");
    st.resume_fill(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Done]);
    assert!(!pngs(&moved).is_empty(), "written at the new path");
    assert!(!f.tiny().exists(), "nothing recreated at the old path");
    // The undo of the whole job works against the new path.
    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    st.undo_last_job(generation).unwrap();
    assert!(pngs(&moved).is_empty(), "{:?}", pngs(&moved));
    assert!(pngs(&f.main()).is_empty(), "{:?}", pngs(&f.main()));
}

#[test]
fn resume_rebinds_when_another_drive_with_the_same_label_took_the_old_path() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, away) = paused_at_tiny(&f, &st, &view);
    let moved = remount_moved(&f, &st, &view, Some(&away), "uuid:TINY");
    // Another card labelled TinyExt, with the same folder layout, is
    // mounted at the old path (`/Volumes/TinyExt`); the job's own card is
    // at `TinyExt 1`.
    fs::create_dir_all(f.tiny().join("GBA")).unwrap();
    f.resolver.mount(&f.card(), "uuid:OTHER");
    st.resume_fill(id, rec.clone()).unwrap();
    let done = wait_for(&rec, JobState::Done);
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Done]);
    assert!(!pngs(&moved).is_empty(), "written on the job's own card");
    assert!(
        pngs(&f.tiny()).is_empty(),
        "nothing written on the other card"
    );
    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    st.undo_last_job(generation).unwrap();
    assert!(pngs(&moved).is_empty(), "{:?}", pngs(&moved));
    assert!(pngs(&f.tiny()).is_empty());
}

#[test]
fn resume_mid_part_rebases_its_journal_and_undo_follows() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    // The drive leaves once TinyExt's part has written something.
    let hook = {
        let st = Arc::clone(&st);
        let tiny = f.tiny();
        When::new(
            move || !pngs(&tiny).is_empty(),
            move || st.location_gone(&tiny_id),
        )
    };
    st.run_fill(id, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    assert_eq!(paused.paused.unwrap().location.unwrap().label, "TinyExt");
    let written_before = pngs(&f.tiny()).len();
    assert!(written_before >= 1);
    let journal = paused
        .journals
        .iter()
        .find(|j| {
            list_jobs(&f.data())
                .unwrap()
                .iter()
                .any(|s| &s.job == *j && s.root == f.tiny())
        })
        .cloned()
        .expect("TinyExt's journal");
    let moved = remount_moved(&f, &st, &view, None, "uuid:TINY");
    st.resume_fill(id, hook.clone()).unwrap();
    let done = wait_for(&hook.rec, JobState::Done);
    assert!(done.journals.contains(&journal), "same journal continued");
    let rows = list_jobs(&f.data()).unwrap();
    let row = rows.iter().find(|s| s.job == journal).unwrap();
    assert_eq!(row.root, moved, "the journal now names the new path");
    // The drive may leave once every cover of it is written.
    assert_eq!(pngs(&moved).len(), 2, "{written_before} before");
    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    st.undo_last_job(generation).unwrap();
    assert!(pngs(&moved).is_empty(), "{:?}", pngs(&moved));
}

#[test]
fn rebind_refused_when_the_drive_at_the_new_path_is_another() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, away) = paused_at_tiny(&f, &st, &view);
    let moved = remount_moved(&f, &st, &view, Some(&away), "uuid:TINY");
    // Another card takes the new mount point before «Reanudar».
    let card = moved.parent().unwrap().to_path_buf();
    f.resolver.unmount(&card);
    f.resolver.mount(&card, "uuid:OTHER");
    match st.resume_fill(id, rec.clone()) {
        Err(IpcError::LocationMoved { volume, path }) => {
            assert_eq!(volume, "TinyExt");
            assert!(path.contains("TinyExt 1"), "{path}");
        }
        other => panic!("expected location-moved, got {other:?}"),
    }
    assert_eq!(st.jobs().current().unwrap().state, JobState::Paused);
    assert!(pngs(&moved).is_empty());
}

#[test]
fn rebind_refused_when_the_games_are_not_at_the_new_path() {
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, id, away) = paused_at_tiny(&f, &st, &view);
    let moved = remount_moved(&f, &st, &view, Some(&away), "uuid:TINY");
    // Same drive, but most of the part's games are not where they were.
    for (name, _) in &GAMES[..3] {
        fs::remove_file(moved.join("GBA").join(name)).unwrap();
    }
    assert!(matches!(
        st.resume_fill(id, rec.clone()),
        Err(IpcError::LocationMoved { .. })
    ));
    assert_eq!(st.jobs().current().unwrap().state, JobState::Paused);
    assert!(pngs(&moved).is_empty());
}

#[test]
fn rebind_refused_when_written_files_are_not_at_the_new_path() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let tiny_id = view.locations[1].id.clone().unwrap();
    let rec = Arc::new(Recorder::default());
    let id = start(&st, &view, None, &rec);
    let hook = {
        let st = Arc::clone(&st);
        let tiny = f.tiny();
        When::new(
            move || !pngs(&tiny).is_empty(),
            move || st.location_gone(&tiny_id),
        )
    };
    st.run_fill(id, hook.clone()).unwrap();
    wait_for(&hook.rec, JobState::Paused);
    let moved = remount_moved(&f, &st, &view, None, "uuid:TINY");
    let journals_before: Vec<String> = list_jobs(&f.data())
        .unwrap()
        .iter()
        .map(|j| j.root.display().to_string())
        .collect();
    for png in pngs(&moved) {
        fs::write(png, b"changed since").unwrap();
    }
    assert!(matches!(
        st.resume_fill(id, hook.clone()),
        Err(IpcError::LocationMoved { .. })
    ));
    let journals_after: Vec<String> = list_jobs(&f.data())
        .unwrap()
        .iter()
        .map(|j| j.root.display().to_string())
        .collect();
    assert_eq!(journals_before, journals_after, "no journal rewritten");
}

/// Calls `trigger` once, on the first apply progress event after `cond`
/// holds.
struct When {
    rec: Recorder,
    cond: Box<dyn Fn() -> bool + Send + Sync>,
    trigger: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl When {
    fn new(
        cond: impl Fn() -> bool + Send + Sync + 'static,
        trigger: impl FnOnce() + Send + 'static,
    ) -> Arc<When> {
        Arc::new(When {
            rec: Recorder::default(),
            cond: Box::new(cond),
            trigger: Mutex::new(Some(Box::new(trigger))),
        })
    }
}

impl JobEvents for When {
    fn progress(&self, event: JobProgressEvent) {
        if event.phase == P::Apply && (self.cond)() {
            if let Some(t) = self.trigger.lock().unwrap().take() {
                t();
            }
        }
        self.rec.progress(event);
    }
    fn changed(&self, view: JobView) {
        self.rec.changed(view);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        self.rec.written(generation, ids);
    }
}

/// A folder of the card opened with «Abrir carpeta».
fn folder_opened(f: &Fx) -> (Arc<AppState>, LibraryView) {
    let cfg = FillConfig {
        cache_dir: f.base.join("cache"),
        data_dir: f.data(),
        overrides_dir: f.data(),
        ..(*f.w.cfg).clone()
    };
    let st = Arc::new(
        AppState::new(f.base.join("config"), cfg).with_volume_resolver(f.resolver.clone()),
    );
    common::fast(&st);
    let systems = coverly_core::systems::SystemDb::builtin();
    let view = st
        .open(&f.tiny(), Some("coverly-library"), &systems, &mut |_| {})
        .unwrap();
    (st, view)
}

/// The card leaves and another one, with other games, is where it was.
fn other_card_in(f: &Fx, id: &str) {
    f.resolver.unmount(&f.card());
    fs::rename(f.card(), f.base.join("away")).unwrap();
    for n in ["X.gba", "Y.gba", "Z.gba"] {
        common::write(&f.tiny(), &format!("GBA/{n}"), b"other");
    }
    f.resolver.mount(&f.card(), id);
}

/// Covers planned for one card are never written on another one that is
/// where it was: one of a folder opened without a library, or one without a
/// serial, which answers to its path.
#[test]
fn covers_of_one_card_are_not_written_on_another() {
    for (folder, weak) in [(false, false), (false, true), (true, false), (true, true)] {
        let f = fx();
        let path_id = format!("path:{}", f.card().display());
        if weak {
            f.resolver.mount(&f.card(), &path_id);
        }
        let (st, view) = if folder {
            folder_opened(&f)
        } else {
            opened(&f)
        };
        let rec = Arc::new(Recorder::default());
        let id = start(&st, &view, None, &rec);
        let last = view.entries.last().unwrap().id;
        other_card_in(&f, if weak { &path_id } else { "uuid:OTHER" });
        match st.run_fill(id, rec.clone()) {
            // The other location of the library is filled first.
            Ok(_) => {
                wait_for(&rec, JobState::Paused);
            }
            Err(e) => assert!(matches!(e, IpcError::LocationOffline { .. }), "{e:?}"),
        }
        assert_eq!(pngs(&f.tiny()), [] as [PathBuf; 0], "{folder} {weak}");
        let _ = st.jobs().cancel(id);
        let file = f.base.join("pick.png");
        fs::write(&file, coverly_core::net::testing::png_bytes(300, 300)).unwrap();
        let media = coverly_core::profiles::Media::Cover;
        let r = st.set_entry_art_from_file(view.generation, last, media, &file);
        assert!(matches!(r, Err(IpcError::LocationOffline { .. })), "{r:?}");
        assert_eq!(pngs(&f.tiny()), [] as [PathBuf; 0], "{folder} {weak}");
    }
}

#[test]
fn the_counts_go_on_from_one_location_to_the_next() {
    use coverly_core::progress::Tally;
    let f = fx();
    let (st, view) = opened(&f);
    let (rec, done) = run_to(&st, &view, JobState::Done);
    let all = rec.progress.lock().unwrap().clone();
    for phase in [P::Gather, P::Apply] {
        let mut sum = Tally::default();
        for e in all
            .iter()
            .filter(|e| e.phase == phase && e.asking.is_none())
        {
            e.landed.iter().for_each(|x| sum.count(*x));
            assert_eq!(e.tally, sum, "{phase:?}");
        }
        assert!(sum.found + sum.filled > 1, "{phase:?}: {sum:?}");
    }
    let last = all.iter().rfind(|e| e.phase == P::Apply).unwrap();
    assert_eq!(last.done, last.total);
    assert_eq!(last.tally.filled, done.result.unwrap().filled);
}

#[test]
fn a_write_counts_only_its_images_in_every_location() {
    let f = fx();
    for root in [f.main(), f.tiny()] {
        common::write(&root, "GBA/Plum Zzyx.gba", b"plum");
    }
    let (st, view) = opened(&f);
    serial(&st);
    let (rec, done) = run_to(&st, &view, JobState::Done);
    let all = rec.progress.lock().unwrap().clone();
    let writes: Vec<_> = all.iter().filter(|e| e.phase == P::Apply).collect();
    for e in &writes {
        let t = &e.tally;
        assert_eq!(e.done, t.filled + t.no_art + t.failed, "{e:?}");
    }
    // Two images the source lists and does not have, and two games more
    // that the search found nothing for.
    assert_eq!(writes.last().unwrap().tally.no_art, 2);
    assert_eq!(done.result.unwrap().no_art, 4);
}

/// Runs `trigger` once, when the write says one image is over.
struct AfterOne(Recorder, Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl JobEvents for AfterOne {
    fn progress(&self, e: JobProgressEvent) {
        if e.phase == P::Apply && e.done == 1 {
            if let Some(t) = self.1.lock().unwrap().take() {
                t();
            }
        }
        self.0.progress(e);
    }
    fn changed(&self, view: JobView) {
        self.0.changed(view);
    }
    fn written(&self, generation: u64, ids: Vec<u32>) {
        self.0.written(generation, ids);
    }
}

#[test]
fn what_a_location_wrote_still_counts_once_it_is_left_out() {
    let f = fx();
    let (st, view) = opened(&f);
    serial(&st);
    let id = start(&st, &view, None, &Arc::new(Recorder::default()));
    let main = view.locations[0].id.clone().unwrap();
    let hook = {
        let st = Arc::clone(&st);
        let leave = move || st.location_gone(&main);
        Arc::new(AfterOne(
            Recorder::default(),
            Mutex::new(Some(Box::new(leave))),
        ))
    };
    st.run_fill(id, hook.clone()).unwrap();
    wait_for(&hook.0, JobState::Paused);
    let before = {
        let all = hook.0.progress.lock().unwrap();
        all.iter().rfind(|e| e.phase == P::Apply).unwrap().clone()
    };
    assert!(before.done >= 1 && before.done < 3, "{before:?}");
    let last = Arc::new(Recorder::default());
    st.skip_fill_location(id, last.clone()).unwrap();
    wait_for(&last, JobState::Done);
    let all = last.progress.lock().unwrap().clone();
    assert_eq!((all[0].done, all[0].tally), (before.done, before.tally));
    let end = all.last().unwrap();
    assert_eq!((end.done, end.total), (before.done + 3, before.done + 3));
}

#[test]
fn a_source_in_trouble_is_still_named_in_the_next_location() {
    use coverly_core::net::testing::MockResponse;
    let f = fx();
    let (st, view) = opened(&f);
    let index = "/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/";
    for path in ["/", "/raw", index] {
        f.w.server.mock(path, MockResponse::status(503));
    }
    let rec = Arc::new(Recorder::default());
    start(&st, &view, None, &rec);
    let all = rec.progress.lock().unwrap().clone();
    let first = all.iter().position(|e| !e.troubles.is_empty()).unwrap();
    assert!(first < all.len() - 1);
    for e in &all[first..] {
        assert!(!e.troubles.is_empty(), "{e:?}");
    }
    let end = &all.last().unwrap().troubles;
    let ids: std::collections::BTreeSet<_> = end.iter().map(|t| &t.source).collect();
    assert_eq!(ids.len(), end.len(), "each source once: {end:?}");
}
