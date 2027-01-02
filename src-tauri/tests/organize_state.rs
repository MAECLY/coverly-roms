//! Organising a loose pile from the app backend: the probe, the plan store
//! (re-plans reuse the survey), cancelling, and the weak `system-folders`
//! detection when opening an organised folder. No Tauri runtime.

mod common;

use std::fs::{self, File};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime};

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::organize::apply::{HugeItem, LargeConfirm};
use coverly_core::organize::{Choice, Decision, OrganizeAction, OrganizePhase};
use coverly_core::systems::SystemDb;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::organize::view::{OrganizeProgressEvent, OrganizeRequest};
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

fn state(config: &TempDir) -> AppState {
    AppState::new(
        config.path().to_path_buf(),
        FillConfig::new(config.path().join("cache"), config.path().join("data")),
    )
}

/// Writes `bytes` to `root/rel`, dated an hour ago (never "still being
/// written").
fn write_old(root: &Path, rel: &str, bytes: &[u8]) {
    write(root, rel, bytes);
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    File::options()
        .write(true)
        .open(root.join(rel))
        .unwrap()
        .set_modified(hour_ago)
        .unwrap();
}

/// A pile of three different Game Boy Advance ROMs (synthetic headers).
fn gba_pile() -> TempDir {
    let dir = TempDir::new().unwrap();
    let names = ["Alpha (USA).gba", "Beta (USA).gba", "Gamma (USA).gba"];
    for (tag, name) in b"ABG".iter().copied().zip(names) {
        write_old(dir.path(), name, &fixtures::gba_tagged(tag));
    }
    dir
}

fn offline(source: &Path) -> OrganizeRequest {
    OrganizeRequest {
        source: source.display().to_string(),
        offline: Some(true),
        ..OrganizeRequest::default()
    }
}

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<OrganizeProgressEvent>>,
    /// When set, the first event cancels its plan through this state.
    cancel_with: OnceLock<Weak<AppState>>,
}

impl Recorder {
    fn events(&self) -> Vec<OrganizeProgressEvent> {
        self.events.lock().unwrap().clone()
    }
}

impl OrganizeEvents for Recorder {
    fn progress(&self, event: OrganizeProgressEvent) {
        if let Some(st) = self.cancel_with.get().and_then(Weak::upgrade) {
            st.organize_cancel(event.plan_id).unwrap();
        }
        self.events.lock().unwrap().push(event);
    }
}

#[test]
fn probe_finds_rom_like_files_in_a_plain_folder() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = TempDir::new().unwrap();
    write(pile.path(), "Tetris (JUE) (V1.0) [!].zip", b"zip");
    write(pile.path(), "Tetris Worlds (USA).gba", b"gba");
    write(pile.path(), "Tetris 2.zip.crdownload", b"part");
    write(pile.path(), ".DS_Store", b"junk");

    let probe = st.probe_folder(pile.path()).unwrap();
    assert_eq!(probe.rom_like, 2);
    assert_eq!(probe.partial_downloads, 1);
    assert_eq!(probe.cloud_only, 0);
    assert!(probe.sorted_folders.is_empty());
    assert!(probe.writable);
    assert!(!probe.broad_root);
    assert!(!probe.truncated);
    let json = serde_json::to_value(&probe).unwrap();
    assert_eq!(json["rom_like"], 2);
    assert_eq!(json["sorted_folders"], serde_json::json!([]));

    assert!(matches!(
        st.probe_folder(&pile.path().join("missing")),
        Err(IpcError::NotFound(_))
    ));
    assert!(matches!(
        st.probe_folder(&pile.path().join("Tetris Worlds (USA).gba")),
        Err(IpcError::NotAFolder(_))
    ));
}

#[test]
fn a_plan_is_stored_and_replanning_with_decisions_reuses_the_survey() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let req = offline(pile.path());

    let first_events = Arc::new(Recorder::default());
    let first = st.organize_plan(&req, &[], first_events.clone()).unwrap();
    let events = first_events.events();
    assert!(!events.is_empty());
    assert!(events.iter().all(|e| e.plan_id == first.plan_id));
    assert_eq!(events[0].phase, OrganizePhase::Walk);
    assert_eq!(first.plan.layout, "anbernic-stock");
    assert_eq!(first.plan.items.len(), 3);
    assert!(first
        .plan
        .items
        .iter()
        .all(|i| i.action == OrganizeAction::Auto && i.system_id.as_deref() == Some("gba")));
    assert_eq!(first.plan.counts.roms, 3);

    let second_events = Arc::new(Recorder::default());
    let leave = [Decision {
        item: 0,
        choice: Choice::Leave,
    }];
    let second = st
        .organize_plan(&req, &leave, second_events.clone())
        .unwrap();
    assert!(second_events.events().is_empty(), "the survey was reused");
    assert_ne!(second.plan_id, first.plan_id);
    assert!(second.plan.items[0].is_left());
    assert_eq!(second.plan.counts.roms, 2);

    // A dry run: nothing moved.
    assert!(pile.path().join("Alpha (USA).gba").is_file());
    assert!(!pile.path().join("ROMS").exists());

    // The wire shape: `plan_id` next to the plan as is.
    let json = serde_json::to_value(&second).unwrap();
    assert_eq!(json["plan_id"], second.plan_id);
    assert_eq!(json["plan"]["layout"], "anbernic-stock");

    // Both plans stay available (export) until newer ones push them out.
    let dest = config.path().join("plan.json");
    st.organize_export_plan(first.plan_id, &dest).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
    assert_eq!(saved["layout"], "anbernic-stock");
    assert_eq!(saved["items"].as_array().unwrap().len(), 3);
    assert_eq!(st.organize_export_plan(999, &dest), Err(IpcError::NoPlan));

    // A different layout surveys again.
    let other = OrganizeRequest {
        layout: Some("batocera".into()),
        ..offline(pile.path())
    };
    let third_events = Arc::new(Recorder::default());
    let third = st.organize_plan(&other, &[], third_events.clone()).unwrap();
    assert!(!third_events.events().is_empty());
    assert_eq!(third.plan.layout, "batocera");

    // Bad requests keep their codes.
    let unknown = OrganizeRequest {
        layout: Some("no-such-layout".into()),
        ..offline(pile.path())
    };
    assert_eq!(
        st.organize_plan(&unknown, &[], Arc::new(Recorder::default())),
        Err(IpcError::UnknownProfile("no-such-layout".into()))
    );
    let bad_item = [Decision {
        item: 99,
        choice: Choice::Leave,
    }];
    assert!(matches!(
        st.organize_plan(&req, &bad_item, Arc::new(Recorder::default())),
        Err(IpcError::BadRequest(_))
    ));
    assert!(matches!(
        st.organize_plan(
            &offline(&pile.path().join("missing")),
            &[],
            Arc::new(Recorder::default())
        ),
        Err(IpcError::NotFound(_))
    ));
}

#[test]
fn keeps_only_the_last_four_plans() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let req = offline(pile.path());
    let ids: Vec<u64> = (0..5)
        .map(|_| {
            st.organize_plan(&req, &[], Arc::new(Recorder::default()))
                .unwrap()
                .plan_id
        })
        .collect();
    let dest = config.path().join("plan.json");
    assert_eq!(
        st.organize_export_plan(ids[0], &dest),
        Err(IpcError::NoPlan)
    );
    for id in &ids[1..] {
        st.organize_export_plan(*id, &dest).unwrap();
    }
}

#[test]
fn cancelling_a_plan_in_progress_returns_cancelled() {
    let config = TempDir::new().unwrap();
    let st = Arc::new(state(&config));
    let pile = gba_pile();
    let events = Arc::new(Recorder::default());
    events.cancel_with.set(Arc::downgrade(&st)).unwrap();

    let out = st.organize_plan(&offline(pile.path()), &[], events.clone());
    assert_eq!(out, Err(IpcError::Cancelled));
    let plan_id = events.events()[0].plan_id;
    // Nothing was stored, and cancelling again (or an unknown plan) is harmless.
    assert_eq!(
        st.organize_export_plan(plan_id, &config.path().join("plan.json")),
        Err(IpcError::NoPlan)
    );
    st.organize_cancel(plan_id).unwrap();
    st.organize_cancel(12345).unwrap();

    // The next plan runs normally.
    let next = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    assert!(next.plan_id > plan_id);
}

#[test]
fn opening_an_organised_folder_without_markers_suggests_the_default_layout() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ROMS/GBA/a.gba", b"x");

    let view = st
        .open(dir.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    assert_eq!(view.profile.id, "anbernic-stock");
    assert!(view.profile.detected);
    assert_eq!(view.profile.evidence, vec!["system-folders".to_string()]);
    assert_eq!(view.entries.len(), 1);
}

#[test]
fn the_weak_rule_follows_the_organise_default_layout() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let out = st
        .update_settings(&serde_json::json!({"organize": {"default_layout": "batocera"}}))
        .unwrap();
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let dir = TempDir::new().unwrap();
    write(dir.path(), "ROMs/gba/a.gba", b"x");

    let view = st
        .open(dir.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    assert_eq!(view.profile.id, "batocera");
    assert_eq!(view.profile.evidence, vec!["system-folders".to_string()]);
}

#[test]
fn a_plain_pile_still_answers_no_profile() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let err = st
        .open(pile.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap_err();
    assert!(matches!(err, IpcError::NoProfile(_)));
    assert_eq!(
        serde_json::to_value(&err).unwrap()["code"],
        serde_json::json!("no-profile")
    );
}

fn custom_layout(roms_root: &str) -> coverly_core::profiles::custom::ProfileFile {
    use coverly_core::profiles::custom::{ProfileFile, SlotFile};
    use coverly_core::profiles::{FolderNaming, ImageFormat};
    ProfileFile {
        id: "mine".into(),
        name: "Mine".into(),
        roms_root: roms_root.into(),
        art_dirs: vec!["covers".into()],
        gamelist: false,
        slots: std::collections::BTreeMap::from([(
            "cover".into(),
            SlotFile {
                template: "{system_dir}/covers/{stem}.png".into(),
                format: ImageFormat::Png,
                max_width: None,
                max_height: None,
                bezel_ratio: None,
            },
        )]),
        system_folder: FolderNaming::default(),
        folder_names: std::collections::BTreeMap::new(),
        host_folders: std::collections::BTreeMap::new(),
        art_folders: Default::default(),
        disc_layout: Default::default(),
        accepts_containers: coverly_core::profiles::default_accepts_containers(),
        container_overrides: coverly_core::profiles::default_container_overrides(),
        folder_game_suffix: Default::default(),
        folder_stem_keeps_suffix: false,
        dlc_folder: Default::default(),
        game_folders: false,
        emulators: Default::default(),
        child_art: false,
    }
}

#[test]
fn editing_the_chosen_custom_layout_surveys_again() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let saved = st.save_profile(custom_layout("Games"), None).unwrap();
    assert!(saved.errors.is_empty(), "{:?}", saved.errors);
    let pile = gba_pile();
    let req = OrganizeRequest {
        layout: Some("mine".into()),
        ..offline(pile.path())
    };
    let first = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    assert!(
        first.plan.roms_dir.ends_with("Games"),
        "{:?}",
        first.plan.roms_dir
    );

    // Same id, other layout: a kept survey (walked with the old folders)
    // must not be reused.
    let saved = st
        .save_profile(custom_layout("Library"), Some("mine".into()))
        .unwrap();
    assert!(saved.errors.is_empty(), "{:?}", saved.errors);
    let events = Arc::new(Recorder::default());
    let second = st.organize_plan(&req, &[], events.clone()).unwrap();
    assert!(!events.events().is_empty(), "surveyed again");
    assert!(
        second.plan.roms_dir.ends_with("Library"),
        "{:?}",
        second.plan.roms_dir
    );
}

// ---- Apply, resume and undo (Task 28) ----

use coverly_core::write::{JobKind, OverwritePolicy, Writer};
use coverly_roms_lib::organize::view::{OrganizeJobState, OrganizeJobView};
use std::sync::mpsc;

/// Records apply events; optionally holds the first apply progress event
/// until released, so a test can act while the apply runs.
#[derive(Default)]
struct ApplyRecorder {
    progress: Mutex<Vec<OrganizeProgressEvent>>,
    changed: Mutex<Vec<OrganizeJobView>>,
    hold: Mutex<Option<(mpsc::SyncSender<()>, mpsc::Receiver<()>)>>,
}

impl ApplyRecorder {
    /// A recorder whose first progress event blocks: `entered` fires when
    /// the apply reached it, sending on `release` lets it go on.
    fn holding() -> (Arc<ApplyRecorder>, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered_tx, entered_rx) = mpsc::sync_channel(1);
        let (release_tx, release_rx) = mpsc::channel();
        let rec = ApplyRecorder {
            hold: Mutex::new(Some((entered_tx, release_rx))),
            ..ApplyRecorder::default()
        };
        (Arc::new(rec), entered_rx, release_tx)
    }

    /// The final view, waiting up to 10 s for the worker to end.
    fn wait_end(&self) -> OrganizeJobView {
        let start = std::time::Instant::now();
        loop {
            if let Some(v) = self
                .changed
                .lock()
                .unwrap()
                .iter()
                .find(|v| v.state != OrganizeJobState::Applying)
            {
                return v.clone();
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "apply never ended"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl OrganizeEvents for ApplyRecorder {
    fn progress(&self, event: OrganizeProgressEvent) {
        let held = self.hold.lock().unwrap().take();
        if let Some((entered, release)) = held {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        self.progress.lock().unwrap().push(event);
    }

    fn changed(&self, view: OrganizeJobView) {
        self.changed.lock().unwrap().push(view);
    }
}

fn data_dir(config: &TempDir) -> std::path::PathBuf {
    config.path().join("data")
}

#[test]
fn apply_runs_behind_the_manual_guard_and_refuses_a_parallel_fill() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    // An organised library to start a fill on.
    let lib = TempDir::new().unwrap();
    write(lib.path(), "ROMS/GBA/a.gba", b"x");
    let generation = st
        .open(lib.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap()
        .generation;

    let pile = gba_pile();
    let plan = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    let (events, entered, release) = ApplyRecorder::holding();
    let started = st
        .organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    assert_eq!(started.state, OrganizeJobState::Applying);
    assert_eq!(started.plan_id, plan.plan_id);
    assert_eq!(started.layout, "anbernic-stock");
    assert_eq!(started.target_root, pile.path().display().to_string());
    entered.recv_timeout(Duration::from_secs(10)).unwrap();

    // While it runs: no fill, no second apply, no undo.
    let fill = coverly_roms_lib::jobs::view::FillRequest {
        entry_ids: None,
        media: vec![coverly_core::profiles::Media::Cover],
        strategy: coverly_core::matching::StrategyKind::RomRegion,
        regions: vec![],
        overwrite: OverwritePolicy::Never,
        refresh_sources: Vec::new(),
        pending: None,
    };
    struct NoJobEvents;
    impl coverly_roms_lib::jobs::JobEvents for NoJobEvents {
        fn progress(&self, _: coverly_roms_lib::jobs::view::JobProgressEvent) {}
        fn changed(&self, _: coverly_roms_lib::jobs::view::JobView) {}
        fn written(&self, _: u64, _: Vec<u32>) {}
    }
    assert_eq!(
        st.start_fill(generation, &fill, Arc::new(NoJobEvents))
            .unwrap_err(),
        IpcError::JobRunning
    );
    let again = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(
        st.organize_apply(again.plan_id, &[], None, Arc::new(ApplyRecorder::default()))
            .unwrap_err(),
        IpcError::JobRunning
    );
    assert_eq!(
        st.organize_job().map(|v| v.state),
        Some(OrganizeJobState::Applying)
    );

    release.send(()).unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    let report = end.report.clone().unwrap();
    assert_eq!(report.moved, 3);
    assert!(end.job.is_some());
    assert!(pile.path().join("ROMS/GBA/Alpha (USA).gba").is_file());
    assert!(!pile.path().join("Alpha (USA).gba").exists());
    let progress = events.progress.lock().unwrap().clone();
    assert!(progress
        .iter()
        .all(|e| e.phase == OrganizePhase::Apply && e.plan_id == plan.plan_id));
    assert_eq!(progress.last().map(|e| (e.done, e.total)), Some((3, 3)));
    // The wire shape.
    let json = serde_json::to_value(&end).unwrap();
    assert_eq!(json["state"], "done");
    assert_eq!(json["report"]["moved"], 3);

    // The guard is released: fills start again; the pile changed, so the
    // kept plans are gone.
    st.start_fill(generation, &fill, Arc::new(NoJobEvents))
        .unwrap();
    assert_eq!(
        st.organize_apply(plan.plan_id, &[], None, Arc::new(ApplyRecorder::default()))
            .unwrap_err(),
        IpcError::NoPlan
    );
}

#[test]
fn apply_rechecks_decisions_against_the_stored_plan() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let plan = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    let unknown_item = [Decision {
        item: 42,
        choice: Choice::Leave,
    }];
    assert!(matches!(
        st.organize_apply(
            plan.plan_id,
            &unknown_item,
            None,
            Arc::new(ApplyRecorder::default())
        ),
        Err(IpcError::BadRequest(_))
    ));
    let unknown_system = [Decision {
        item: 0,
        choice: Choice::Assign {
            system: "no-such-system".into(),
        },
    }];
    assert!(matches!(
        st.organize_apply(
            plan.plan_id,
            &unknown_system,
            None,
            Arc::new(ApplyRecorder::default())
        ),
        Err(IpcError::BadRequest(_))
    ));
    assert_eq!(
        st.organize_apply(999, &[], None, Arc::new(ApplyRecorder::default()))
            .unwrap_err(),
        IpcError::NoPlan
    );
    assert!(st.organize_job().is_none(), "nothing started");
    // Nothing moved by the refused requests.
    assert!(pile.path().join("Alpha (USA).gba").is_file());

    // The decisions the backend applies are the ones sent with apply.
    let leave_first = [Decision {
        item: 0,
        choice: Choice::Leave,
    }];
    let events = Arc::new(ApplyRecorder::default());
    st.organize_apply(plan.plan_id, &leave_first, None, events.clone())
        .unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done);
    assert_eq!(end.report.unwrap().moved, 2);
    assert!(pile.path().join("Alpha (USA).gba").is_file());
}

#[test]
fn cancelling_an_apply_stops_before_the_next_item() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let plan = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    let (events, entered, release) = ApplyRecorder::holding();
    st.organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    st.organize_cancel_apply().unwrap();
    release.send(()).unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Cancelled, "{end:?}");
    // The item already started finishes; the rest stay where they are.
    let report = end.report.unwrap();
    assert_eq!((report.moved, report.skipped), (1, 2), "{report:?}");
    let left = ["Alpha (USA).gba", "Beta (USA).gba", "Gamma (USA).gba"]
        .iter()
        .filter(|n| pile.path().join(n).is_file())
        .count();
    assert_eq!(left, 2);
    // The one move is journaled: undo puts it back.
    let job = end.job.expect("a journal for the moved item");
    st.organize_undo(&job, false).unwrap();
    for name in ["Alpha (USA).gba", "Beta (USA).gba", "Gamma (USA).gba"] {
        assert!(pile.path().join(name).is_file(), "{name}");
    }
    // Nothing runs: cancelling again is harmless.
    st.organize_cancel_apply().unwrap();
}

/// Applies the default plan of `pile` and returns the job id.
fn apply_all(st: &AppState, pile: &Path) -> String {
    let plan = st
        .organize_plan(&offline(pile), &[], Arc::new(Recorder::default()))
        .unwrap();
    let events = Arc::new(ApplyRecorder::default());
    st.organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    end.job.unwrap()
}

#[test]
fn undo_refuses_when_a_later_fill_wrote_under_the_target_and_undoes_all_in_order_when_asked() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let job = apply_all(&st, pile.path());

    // A later fill wrote a cover under the organised tree.
    let root = std::path::absolute(pile.path()).unwrap();
    let mut fill = Writer::begin(&root, &data_dir(&config)).unwrap();
    fill.write(
        &root.join("ROMS/GBA/Imgs/Alpha (USA).png"),
        b"art",
        OverwritePolicy::Never,
    )
    .unwrap();
    let fill = fill.finish().unwrap();

    match st.organize_undo(&job, false) {
        Err(IpcError::LaterJobs(detail)) => assert!(detail.contains(&fill), "{detail}"),
        other => panic!("expected later-jobs, got {other:?}"),
    }
    assert!(
        pile.path().join("ROMS/GBA/Alpha (USA).gba").is_file(),
        "nothing undone"
    );

    let undone = st.organize_undo(&job, true).unwrap();
    assert_eq!(
        undone
            .report
            .iter()
            .map(|r| r.job.clone())
            .collect::<Vec<_>>(),
        [fill.clone(), job.clone()],
        "newest first"
    );
    assert_eq!(undone.later_jobs.len(), 1);
    assert_eq!(undone.later_jobs[0].job, fill);
    assert!(pile.path().join("Alpha (USA).gba").is_file());
    assert!(!pile.path().join("ROMS").exists());
    let json = serde_json::to_value(&undone).unwrap();
    assert_eq!(json["later_jobs"][0]["kind"], "fill");

    // Undone already: nothing left to undo.
    assert_eq!(
        st.organize_undo(&job, true).unwrap_err(),
        IpcError::NothingToUndo
    );
    let history = st.job_history().unwrap();
    assert!(history.iter().all(|h| h.undone));
}

/// The library's "Undo last job" undoes fill jobs only: an organise job is
/// undone from the organise screen (`organize_undo`, which checks later
/// jobs), never behind the open library's back (organise spec §4.3).
#[test]
fn undo_last_job_in_the_organised_library_leaves_the_organise_job_alone() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let job = apply_all(&st, pile.path());
    let view = st
        .open(
            pile.path(),
            Some("anbernic-stock"),
            &SystemDb::builtin(),
            &mut |_| {},
        )
        .unwrap();
    assert_eq!(view.entries.len(), 3);

    assert_eq!(
        st.undo_last_job(view.generation),
        Err(IpcError::NothingToUndo)
    );
    assert!(pile.path().join("ROMS/GBA/Alpha (USA).gba").is_file());
    assert!(st.job_history().unwrap().iter().all(|h| !h.undone));
    // The organise screen still undoes it.
    st.organize_undo(&job, false).unwrap();
    assert!(pile.path().join("Alpha (USA).gba").is_file());
}

#[test]
fn undo_without_later_jobs_puts_the_pile_back() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let job = apply_all(&st, pile.path());
    let undone = st.organize_undo(&job, false).unwrap();
    assert_eq!(undone.report.len(), 1);
    assert_eq!(undone.report[0].restored.len(), 3);
    assert!(undone.later_jobs.is_empty());
    for name in ["Alpha (USA).gba", "Beta (USA).gba", "Gamma (USA).gba"] {
        assert!(pile.path().join(name).is_file(), "{name}");
    }
}

#[test]
fn an_interrupted_job_is_listed_as_resumable() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let job = apply_all(&st, pile.path());

    // As if the app stopped before the end: the journal has no `done`
    // line, two files are back in the pile (never moved), the plan stays.
    let journal = data_dir(&config).join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&journal).unwrap();
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.contains("\"done\""))
        .filter(|l| !l.contains("Beta (USA)") && !l.contains("Gamma (USA)"))
        .collect();
    fs::write(&journal, kept.join("\n") + "\n").unwrap();
    for name in ["Beta (USA).gba", "Gamma (USA).gba"] {
        fs::rename(
            pile.path().join("ROMS/GBA").join(name),
            pile.path().join(name),
        )
        .unwrap();
    }

    let history = st.job_history().unwrap();
    let item = history.iter().find(|h| h.job == job).unwrap();
    assert_eq!(item.kind, JobKind::Organize);
    assert!(!item.complete);
    assert!(item.undoable);
    let json = serde_json::to_value(item).unwrap();
    assert_eq!(json["kind"], "organize");
    assert_eq!(json["undoable"], true);

    let events = Arc::new(ApplyRecorder::default());
    let resumed = st.organize_resume(&job, events.clone()).unwrap();
    assert_eq!(resumed.state, OrganizeJobState::Applying);
    assert_eq!(resumed.job.as_deref(), Some(job.as_str()));
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    let report = end.report.unwrap();
    assert_eq!(report.job.as_deref(), Some(job.as_str()));
    assert_eq!(report.moved, 3);
    for name in ["Alpha (USA).gba", "Beta (USA).gba", "Gamma (USA).gba"] {
        assert!(pile.path().join("ROMS/GBA").join(name).is_file(), "{name}");
    }
    assert!(st
        .job_history()
        .unwrap()
        .iter()
        .any(|h| h.job == job && h.complete));

    // An unknown job has no plan to resume.
    assert_eq!(
        st.organize_resume(
            "20990101T000000Z-0000-0000",
            Arc::new(ApplyRecorder::default())
        )
        .unwrap_err(),
        IpcError::NoPlan
    );
}

#[test]
fn an_apply_that_finds_the_pile_gone_fails_instead_of_pausing_without_a_journal() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let parent = TempDir::new().unwrap();
    let pile = parent.path().join("pile");
    fs::create_dir(&pile).unwrap();
    for (tag, name) in b"AB"
        .iter()
        .copied()
        .zip(["Alpha (USA).gba", "Beta (USA).gba"])
    {
        write_old(&pile, name, &fixtures::gba_tagged(tag));
    }
    let plan = st
        .organize_plan(&offline(&pile), &[], Arc::new(Recorder::default()))
        .unwrap();
    // The card is pulled between the plan and the apply.
    fs::rename(&pile, parent.path().join("elsewhere")).unwrap();

    let events = Arc::new(ApplyRecorder::default());
    st.organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    let end = events.wait_end();
    // Nothing was journaled, so there is nothing `organize_resume` could
    // continue: a paused state would offer a resume that cannot work.
    assert_eq!(end.job, None);
    assert_eq!(end.state, OrganizeJobState::Failed, "{end:?}");
    assert!(
        matches!(end.error, Some(IpcError::VolumeGone(_))),
        "{:?}",
        end.error
    );
    assert!(st.job_history().unwrap().is_empty());
}

#[test]
fn apply_refuses_a_backup_folder_inside_the_pile() {
    let config = TempDir::new().unwrap();
    let pile = gba_pile();
    let st = AppState::new(
        config.path().to_path_buf(),
        FillConfig::new(
            config.path().join("cache"),
            pile.path().join("coverly-data"),
        ),
    );
    let plan = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    assert!(matches!(
        st.organize_apply(plan.plan_id, &[], None, Arc::new(ApplyRecorder::default())),
        Err(IpcError::BadRequest(_))
    ));
    assert!(st.organize_job().is_none(), "nothing started");
    assert!(pile.path().join("Alpha (USA).gba").is_file());
    assert!(!pile.path().join("coverly-data").exists());
}

#[test]
fn rescan_reads_the_folder_again_and_sees_added_and_removed_files() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let req = offline(pile.path());

    let first = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(first.plan.items.len(), 3);

    // The pile changes on disk after the first scan.
    fs::remove_file(pile.path().join("Beta (USA).gba")).unwrap();
    write_old(pile.path(), "Delta (USA).gba", &fixtures::gba_tagged(b'D'));
    write_old(
        pile.path(),
        "Epsilon (USA).gba",
        &fixtures::gba_tagged(b'E'),
    );

    // A plain re-plan reuses the kept survey: it still sees the old pile.
    let kept_events = Arc::new(Recorder::default());
    let kept = st.organize_plan(&req, &[], kept_events.clone()).unwrap();
    assert!(kept_events.events().is_empty());
    assert_eq!(kept.plan.items.len(), 3);

    // `rescan` surveys again, with progress.
    let rescan = OrganizeRequest {
        rescan: true,
        ..offline(pile.path())
    };
    let fresh_events = Arc::new(Recorder::default());
    let fresh = st
        .organize_plan(&rescan, &[], fresh_events.clone())
        .unwrap();
    assert!(
        !fresh_events.events().is_empty(),
        "the folder was read again"
    );
    let names: Vec<String> = fresh
        .plan
        .items
        .iter()
        .map(|i| i.sources[0].display().to_string())
        .collect();
    assert_eq!(names.len(), 4);
    assert!(names.iter().any(|n| n.contains("Delta")));
    assert!(names.iter().any(|n| n.contains("Epsilon")));
    assert!(!names.iter().any(|n| n.contains("Beta")));

    // The next plain re-plan reuses the fresh survey (no file read).
    let after_events = Arc::new(Recorder::default());
    let after = st.organize_plan(&req, &[], after_events.clone()).unwrap();
    assert!(after_events.events().is_empty());
    assert_eq!(after.plan.items.len(), 4);

    // A folder that is gone answers `not-found`.
    let gone = TempDir::new().unwrap();
    let gone_path = gone.path().to_path_buf();
    drop(gone);
    assert!(matches!(
        st.organize_plan(
            &OrganizeRequest {
                rescan: true,
                ..offline(&gone_path)
            },
            &[],
            Arc::new(Recorder::default())
        ),
        Err(IpcError::NotFound(_))
    ));
}

// ---- Archives and disc games (archives plan Task 37) ----

mod archives {
    use super::*;
    use coverly_core::archive::testing::{sevenz, SevenZShape};
    use coverly_core::disc::testing as dt;
    use coverly_core::organize::{ArchiveAfter, Transfer, TransferMode};

    const PS1_DIR: &str = "Next Tetris, The (USA)";
    const PS1_CUE: &str = "Next Tetris, The (USA).cue";
    const PS1_T1: &str = "Next Tetris, The (USA) (Track 01).bin";
    const PS1_T2: &str = "Next Tetris, The (USA) (Track 02).bin";
    /// The archive of the real case: a 7z named `.zip`.
    const ARCHIVE: &str = "Next Tetris, The.zip";

    fn cue(files: &[&str]) -> Vec<u8> {
        let mut s = String::new();
        for (i, f) in files.iter().enumerate() {
            let mode = if i == 0 { "MODE2/2352" } else { "AUDIO" };
            s.push_str(&format!(
                "FILE \"{f}\" BINARY\r\n  TRACK {:02} {mode}\r\n    INDEX 01 00:00:00\r\n",
                i + 1
            ));
        }
        s.into_bytes()
    }

    /// The synthetic PS1 disc of the real case: a cue and two tracks in a
    /// 7z misnamed `.zip` (no copyrighted bytes).
    fn disc_pile() -> TempDir {
        let tmp = TempDir::new().unwrap();
        let sheet = format!("{PS1_DIR}/{PS1_CUE}");
        let t1 = format!("{PS1_DIR}/{PS1_T1}");
        let t2 = format!("{PS1_DIR}/{PS1_T2}");
        let track1 = dt::psx_track(true, "cdrom:\\SLUS_008.62;1");
        let track2 = vec![0u8; 2352 * 4];
        let files: [(&str, &[u8]); 3] = [
            (&sheet, &cue(&[PS1_T1, PS1_T2])),
            (&t1, &track1),
            (&t2, &track2),
        ];
        write_old(
            tmp.path(),
            ARCHIVE,
            &sevenz(&files, SevenZShape::non_solid_lzma()),
        );
        tmp
    }

    #[test]
    fn plan_view_carries_extract_transfer_and_disc() {
        let config = TempDir::new().unwrap();
        let st = state(&config);
        let pile = disc_pile();
        let view = st
            .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
            .unwrap();
        let item = view
            .plan
            .items
            .iter()
            .find(|i| i.sources[0].ends_with(ARCHIVE))
            .expect("the disc archive is planned");
        assert_eq!(item.system_id.as_deref(), Some("psx"));
        match &item.transfer {
            Transfer::Extract {
                entries,
                bytes,
                archive_after,
                ..
            } => {
                assert_eq!(entries.len(), 3);
                assert_eq!(*bytes, entries.iter().map(|e| e.size).sum::<u64>());
                assert_eq!(*archive_after, ArchiveAfter::Trash);
            }
            other => panic!("not an extraction: {other:?}"),
        }
        let disc = item.disc.as_ref().expect("disc identity");
        assert!(disc.serials.iter().any(|s| s == "SLUS-00862"), "{disc:?}");

        // On the wire, as the webview reads it.
        let json = serde_json::to_value(&view).unwrap();
        let wire = json["plan"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["sources"][0].as_str().unwrap().ends_with(ARCHIVE))
            .unwrap();
        assert_eq!(wire["transfer"]["kind"], "extract");
        assert_eq!(wire["transfer"]["entries"].as_array().unwrap().len(), 3);
        assert_eq!(wire["transfer"]["archive_after"], "trash");
        assert!(wire["disc"]["serials"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "SLUS-00862"));
    }

    #[test]
    fn extract_progress_events_have_bytes() {
        let config = TempDir::new().unwrap();
        let st = state(&config);
        let pile = disc_pile();
        let target = TempDir::new().unwrap();
        let req = OrganizeRequest {
            target: Some(target.path().display().to_string()),
            mode: Some(TransferMode::Copy),
            ..offline(pile.path())
        };
        let plan = st
            .organize_plan(&req, &[], Arc::new(Recorder::default()))
            .unwrap();
        let archive_id = plan
            .plan
            .items
            .iter()
            .find(|i| i.sources[0].ends_with(ARCHIVE))
            .expect("the disc archive is planned")
            .id;
        let events = Arc::new(ApplyRecorder::default());
        st.organize_apply(plan.plan_id, &[], None, events.clone())
            .unwrap();
        let end = events.wait_end();
        assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
        let report = end.report.clone().unwrap();
        assert_eq!(report.extracted, 1, "{report:?}");
        // Copy mode keeps the archive; the tracks are in the system folder.
        assert!(pile.path().join(ARCHIVE).is_file());
        assert!(target
            .path()
            .join("ROMS/PS")
            .read_dir()
            .unwrap()
            .next()
            .is_some());

        let progress = events.progress.lock().unwrap().clone();
        let extract: Vec<_> = progress
            .iter()
            .filter(|e| matches!(e.phase, OrganizePhase::Extract { .. }))
            .collect();
        assert!(!extract.is_empty(), "{progress:?}");
        let wire = serde_json::to_value(extract[0]).unwrap();
        assert_eq!(wire["phase"], "extract");
        assert!(wire["bytes_done"].is_u64(), "{wire}");
        assert!(wire["bytes_total"].as_u64().unwrap() > 0, "{wire}");
        // The item being extracted, so the webview can name it.
        assert_eq!(wire["item"], archive_id, "{wire}");
        // Its last event says the decode pass is through.
        let last = serde_json::to_value(extract.last().unwrap()).unwrap();
        assert_eq!(last["bytes_done"], last["bytes_total"], "{last}");
        // Moving and copying carry no byte counts.
        let other = OrganizeProgressEvent {
            plan_id: 1,
            phase: OrganizePhase::Apply,
            done: 0,
            total: 1,
        };
        let wire = serde_json::to_value(other).unwrap();
        assert_eq!(wire["phase"], "apply");
        assert!(wire.get("bytes_done").is_none(), "{wire}");
        assert!(wire.get("bytes_total").is_none(), "{wire}");
        assert!(wire.get("item").is_none(), "{wire}");
        // The job view carries the same shape while applying.
        let job = serde_json::to_value(&end).unwrap();
        assert_eq!(job["report"]["extracted"], 1);
    }

    #[cfg(unix)]
    #[test]
    fn settings_view_lists_found_tools() {
        use coverly_core::archive::external::Search;
        use std::os::unix::fs::PermissionsExt;

        let tools = TempDir::new().unwrap();
        let exe = tools.path().join("7zz");
        fs::write(
            &exe,
            "#!/bin/sh\necho '7-Zip (z) 24.08 (arm64) : Copyright (c) 1999-2024 Igor Pavlov'\n",
        )
        .unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();

        let config = TempDir::new().unwrap();
        let st = state(&config).with_tool_search(Search {
            path_var: Some(tools.path().as_os_str().to_owned()),
            cwd: None,
            fixed: vec![],
        });
        let view = st.settings_view();
        assert_eq!(view.external_tools_found.len(), 1, "{view:?}");
        let found = &view.external_tools_found[0];
        assert_eq!(found.version, "24.08");
        assert_eq!(found.path, exe.display().to_string());
        let wire = serde_json::to_value(&view).unwrap();
        assert_eq!(
            wire["external_tools_found"],
            serde_json::json!([{
                "tool": "seven-zip",
                "version": "24.08",
                "path": exe.display().to_string(),
            }])
        );
        assert_eq!(wire["settings"]["organize"]["external_tools"], "auto");

        // Nothing found: an empty list (the UI shows the install hint).
        let empty = TempDir::new().unwrap();
        let st = state(&config).with_tool_search(Search {
            path_var: Some(empty.path().as_os_str().to_owned()),
            cwd: None,
            fixed: vec![],
        });
        assert!(st.settings_view().external_tools_found.is_empty());
    }
}

#[test]
fn the_request_picks_the_duplicates_step_over_the_setting() {
    use coverly_core::organize::LeftReason;
    use coverly_core::settings::OrganizeDedupeMode;

    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = TempDir::new().unwrap();
    let rom = fixtures::gba_tagged(b'A');
    write_old(pile.path(), "Alpha (USA).gba", &rom);
    write_old(pile.path(), "Alpha (USA) (1).gba", &rom);

    let set_aside = st
        .organize_plan(&offline(pile.path()), &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(
        set_aside.plan.counts.set_aside, 1,
        "the setting's default sets one aside"
    );

    let report = OrganizeRequest {
        duplicates: Some(OrganizeDedupeMode::Report),
        ..offline(pile.path())
    };
    let events = Arc::new(Recorder::default());
    let reported = st.organize_plan(&report, &[], events.clone()).unwrap();
    assert!(
        events.events().is_empty(),
        "another step reuses the kept survey"
    );
    assert_eq!(reported.plan.counts.set_aside, 0);
    assert!(reported.plan.items.iter().any(|i| matches!(
        &i.action,
        OrganizeAction::Left {
            reason: LeftReason::SameInSource { .. }
        }
    )));
}

/// Sorted relative paths of every entry under `root` (compared by
/// component, never by slash text).
fn tree(root: &Path) -> Vec<Vec<String>> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<Vec<String>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            out.push(
                path.strip_prefix(root)
                    .unwrap()
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect(),
            );
            if path.is_dir() {
                visit(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out.sort();
    out
}

/// Clears the large-transfer and free-space hooks of this thread on drop.
struct LargeHooks;

impl LargeHooks {
    /// Every copy counts as large (never writing 10 GB), and the target
    /// has 412 100 000 000 bytes free.
    fn new() -> LargeHooks {
        coverly_core::organize::apply::set_large_transfer_override(Some(1));
        coverly_core::organize::apply::set_free_space_override(Some(|_| Some(412_100_000_000)));
        LargeHooks
    }
}

impl Drop for LargeHooks {
    fn drop(&mut self) {
        coverly_core::organize::apply::set_large_transfer_override(None);
        coverly_core::organize::apply::set_free_space_override(None);
    }
}

/// The name that the app gives to the disk of `path`. On Windows, a drive that
/// is not the one of the system has its letter: CI has its temporary folder on
/// `D:`. Everywhere else it is the folder's own name.
fn disk_name(path: &Path) -> String {
    if cfg!(windows) {
        let drive = path.components().next().unwrap().as_os_str();
        let drive = drive.to_string_lossy().to_uppercase();
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        if drive != system.to_uppercase() {
            return drive;
        }
    }
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn a_large_apply_needs_the_decided_bytes_confirmed_and_resume_never_asks() {
    let _hooks = LargeHooks::new();
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let target = TempDir::new().unwrap();
    let request = OrganizeRequest {
        target: Some(target.path().display().to_string()),
        mode: Some(coverly_core::organize::TransferMode::Copy),
        ..offline(pile.path())
    };
    let plan = st
        .organize_plan(&request, &[], Arc::new(Recorder::default()))
        .unwrap();
    // Leaving one item: the gate counts the decided plan, not the dry run.
    let leave = [Decision {
        item: plan
            .plan
            .items
            .iter()
            .find(|i| i.action == OrganizeAction::Auto)
            .unwrap()
            .id,
        choice: Choice::Leave,
    }];
    let decided_bytes: u64 = plan
        .plan
        .items
        .iter()
        .filter(|i| i.action == OrganizeAction::Auto && i.id != leave[0].item)
        .map(|i| i.size)
        .sum();
    let before = tree(target.path());

    let refused = st
        .organize_apply(
            plan.plan_id,
            &leave,
            None,
            Arc::new(ApplyRecorder::default()),
        )
        .unwrap_err();
    let volume = disk_name(target.path());
    // A threshold of one byte: every copy is a huge item of its own.
    let huge: Vec<HugeItem> = plan
        .plan
        .items
        .iter()
        .filter(|i| i.action == OrganizeAction::Auto && i.id != leave[0].item)
        .map(|i| HugeItem {
            item: i.id,
            name: i.sources[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            system: "gba".into(),
            bytes: i.size,
            extract: false,
            followers: Vec::new(),
        })
        .collect();
    let ids: Vec<usize> = huge.iter().map(|h| h.item).collect();
    assert_eq!(
        refused,
        IpcError::LargeTransfer {
            bytes: decided_bytes,
            items: 2,
            copies: true,
            free: Some(412_100_000_000),
            volume: volume.clone(),
            huge: huge.clone(),
            rest: 0,
        }
    );
    let json = serde_json::to_value(&refused).unwrap();
    assert_eq!(json["code"], "large-transfer");
    assert_eq!(json["detail"]["bytes"], decided_bytes);
    assert_eq!(json["detail"]["items"], 2);
    assert_eq!(json["detail"]["copies"], true);
    assert_eq!(json["detail"]["free"], 412_100_000_000u64);
    assert_eq!(json["detail"]["volume"], volume.as_str());
    assert_eq!(json["detail"]["rest"], 0);
    assert_eq!(json["detail"]["huge"].as_array().unwrap().len(), 2);
    assert_eq!(json["detail"]["huge"][0]["item"], ids[0]);
    assert_eq!(json["detail"]["huge"][0]["system"], "gba");
    assert_eq!(json["detail"]["huge"][0]["extract"], false);
    assert!(st.organize_job().is_none(), "nothing started");
    assert_eq!(tree(target.path()), before, "nothing written");

    // Fewer bytes than the decided plan writes: refused again.
    let short = LargeConfirm {
        bytes: decided_bytes - 1,
        items: ids.clone(),
    };
    assert!(matches!(
        st.organize_apply(
            plan.plan_id,
            &leave,
            Some(&short),
            Arc::new(ApplyRecorder::default())
        ),
        Err(IpcError::LargeTransfer { bytes, .. }) if bytes == decided_bytes
    ));
    // A huge item not named: refused, with the same numbers.
    let missing = LargeConfirm {
        bytes: decided_bytes,
        items: ids[..1].to_vec(),
    };
    assert!(matches!(
        st.organize_apply(
            plan.plan_id,
            &leave,
            Some(&missing),
            Arc::new(ApplyRecorder::default())
        ),
        Err(IpcError::LargeTransfer { ref huge, .. }) if huge.len() == 2
    ));
    assert!(st.organize_job().is_none(), "nothing started");
    assert_eq!(tree(target.path()), before, "nothing written");

    // Every huge item and the exact bytes: the job starts and copies.
    let events = Arc::new(ApplyRecorder::default());
    let full = LargeConfirm {
        bytes: decided_bytes,
        items: ids,
    };
    st.organize_apply(plan.plan_id, &leave, Some(&full), events.clone())
        .unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    assert_eq!(end.report.as_ref().unwrap().copied, 2);
    let job = end.job.unwrap();
    let copied: Vec<std::path::PathBuf> = fs::read_dir(target.path().join("ROMS").join("GBA"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(copied.len(), 2);

    // As if the app stopped before the end: one copy is gone and the
    // journal never got it. Resume continues without asking.
    let gone = copied[0].clone();
    let gone_name = gone.file_name().unwrap().to_string_lossy().into_owned();
    let gone_stem = gone_name.trim_end_matches(".gba").to_string();
    let journal = data_dir(&config).join("jobs").join(format!("{job}.jsonl"));
    let text = fs::read_to_string(&journal).unwrap();
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| !l.contains("\"done\"") && !l.contains(gone_stem.as_str()))
        .collect();
    fs::write(&journal, kept.join("\n") + "\n").unwrap();
    fs::remove_file(&gone).unwrap();
    let events = Arc::new(ApplyRecorder::default());
    st.organize_resume(&job, events.clone()).unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    assert!(gone.is_file(), "resumed without a confirmation");
}

#[test]
fn a_declined_huge_item_stays_and_the_rest_applies_with_its_confirmation() {
    let _hooks = LargeHooks::new();
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = gba_pile();
    let target = TempDir::new().unwrap();
    let request = OrganizeRequest {
        target: Some(target.path().display().to_string()),
        mode: Some(coverly_core::organize::TransferMode::Copy),
        ..offline(pile.path())
    };
    let plan = st
        .organize_plan(&request, &[], Arc::new(Recorder::default()))
        .unwrap();
    let auto: Vec<&coverly_core::organize::OrganizeItem> = plan
        .plan
        .items
        .iter()
        .filter(|i| i.action == OrganizeAction::Auto)
        .collect();
    assert_eq!(auto.len(), 3);
    // «No» to the first one: sent as a decline, so the gate asks only for
    // the other two.
    let decline = [Decision {
        item: auto[0].id,
        choice: Choice::Decline,
    }];
    let refused = st
        .organize_apply(
            plan.plan_id,
            &decline,
            None,
            Arc::new(ApplyRecorder::default()),
        )
        .unwrap_err();
    let IpcError::LargeTransfer {
        bytes, huge, rest, ..
    } = refused
    else {
        panic!("{refused:?}")
    };
    assert_eq!(rest, 0);
    let ids: Vec<usize> = huge.iter().map(|h| h.item).collect();
    assert_eq!(ids, vec![auto[1].id, auto[2].id]);
    assert_eq!(bytes, auto[1].size + auto[2].size);

    let events = Arc::new(ApplyRecorder::default());
    st.organize_apply(
        plan.plan_id,
        &decline,
        Some(&LargeConfirm { bytes, items: ids }),
        events.clone(),
    )
    .unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    assert_eq!(end.report.as_ref().unwrap().copied, 2);

    // The declined item is left as not confirmed (never remembered).
    let again = st
        .organize_plan(&request, &decline, Arc::new(Recorder::default()))
        .unwrap();
    let left = again
        .plan
        .items
        .iter()
        .find(|i| i.id == auto[0].id)
        .unwrap();
    assert_eq!(
        left.action,
        OrganizeAction::Left {
            reason: coverly_core::organize::LeftReason::NotConfirmed
        }
    );
}

/// A 3DS base and its DLC (synthetic headers, pinned mtimes).
fn three_ds_pile() -> TempDir {
    use coverly_core::consoles::testing as ct;
    use coverly_core::dedupe::testing::pin_mtime;
    const BASE: u64 = 0x0004_0000_0005_5E00;
    const DLC: u64 = 0x0004_008C_0005_5E00;
    let dir = TempDir::new().unwrap();
    let files = [
        ("Pokemon Y.cia", ct::cia(BASE, true, false).head_bytes()),
        (
            "Pokemon Y - Extra Pack (USA).cia",
            ct::cia(DLC, true, false).head_bytes(),
        ),
    ];
    for (n, (name, bytes)) in files.iter().enumerate() {
        write(dir.path(), name, bytes);
        pin_mtime(&dir.path().join(name), n as u64);
    }
    dir
}

/// Whether the DLC of [`three_ds_pile`] goes into a `DLC/` folder.
fn dlc_nested(plan: &coverly_core::organize::OrganizePlan) -> bool {
    let dlc = plan
        .items
        .iter()
        .find(|i| {
            i.sources[0]
                .file_name()
                .is_some_and(|n| n == "Pokemon Y - Extra Pack (USA).cia")
        })
        .expect("the DLC item");
    let target = dlc.target.as_deref().unwrap_or_else(|| panic!("{dlc:?}"));
    target.components().any(|c| c.as_os_str() == "DLC")
}

#[test]
fn the_plan_resolves_game_folders_from_the_layout_the_override_and_the_request() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = three_ds_pile();
    let with = |layout: &str, game_folders: Option<bool>| OrganizeRequest {
        layout: Some(layout.into()),
        game_folders,
        ..offline(pile.path())
    };
    let plan = |req: &OrganizeRequest| {
        st.organize_plan(req, &[], Arc::new(Recorder::default()))
            .unwrap()
            .plan
    };

    // The library profile is on by itself; a handheld one is off.
    assert!(dlc_nested(&plan(&with("coverly-library", None))));
    assert!(!dlc_nested(&plan(&with("anbernic-stock", None))));

    // The user's override for the profile wins over its own value.
    let off = st
        .update_settings(&serde_json::json!({
            "organize": {"game_folders": {"coverly-library": false}}
        }))
        .unwrap();
    assert!(off.errors.is_empty(), "{:?}", off.errors);
    assert_eq!(
        off.settings.organize.game_folders.get("coverly-library"),
        Some(&false)
    );
    assert!(!dlc_nested(&plan(&with("coverly-library", None))));

    // The request wins over both.
    assert!(dlc_nested(&plan(&with("coverly-library", Some(true)))));
    assert!(dlc_nested(&plan(&with("anbernic-stock", Some(true)))));

    // `null` clears the override: the profile's own value again.
    let cleared = st
        .update_settings(&serde_json::json!({
            "organize": {"game_folders": {"coverly-library": null}}
        }))
        .unwrap();
    assert!(cleared.errors.is_empty(), "{:?}", cleared.errors);
    assert!(cleared.settings.organize.game_folders.is_empty());
    assert!(dlc_nested(&plan(&with("coverly-library", None))));
}

#[test]
fn switching_game_folders_reuses_the_survey() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = three_ds_pile();
    let req = |game_folders| OrganizeRequest {
        layout: Some("coverly-library".into()),
        game_folders,
        ..offline(pile.path())
    };
    let first = Arc::new(Recorder::default());
    let nested = st.organize_plan(&req(None), &[], first.clone()).unwrap();
    assert!(!first.events().is_empty());
    assert!(dlc_nested(&nested.plan));

    let second = Arc::new(Recorder::default());
    let flat = st
        .organize_plan(&req(Some(false)), &[], second.clone())
        .unwrap();
    assert!(second.events().is_empty(), "the survey was reused");
    assert!(!dlc_nested(&flat.plan));
}

/// Part C D15: a pile's DLC row previews the icon its package carries in
/// the clear, by plan id and item id (never a path), and nothing is
/// written; a row that is not an update, DLC or demo has none, an unknown
/// item is refused.
#[test]
fn a_child_row_previews_its_package_icon_by_plan_and_item_id() {
    use coverly_core::consoles::testing as ct;
    use coverly_core::organize::GameRole;
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = TempDir::new().unwrap();
    write_old(
        pile.path(),
        "Pokemon Y.cia",
        &ct::cia(0x0004_0000_0005_5E00, false, false).bytes(),
    );
    write_old(
        pile.path(),
        "Pokemon Y - Extra Pack.cia",
        &ct::cia(0x0004_008C_0005_5E00, false, true).bytes(),
    );
    let before = tree(pile.path());
    let req = OrganizeRequest {
        layout: Some("esde".into()),
        game_folders: Some(true),
        ..offline(pile.path())
    };
    let view = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    let role = |r: GameRole| {
        view.plan
            .items
            .iter()
            .find(|i| i.game.as_ref().is_some_and(|g| g.role == r))
            .unwrap_or_else(|| panic!("no {r:?} row in {:#?}", view.plan.items))
            .id
    };
    let stored = st.organize().get(view.plan_id).unwrap();
    let png = coverly_roms_lib::organize::child_thumb(&stored, role(GameRole::Dlc)).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(matches!(
        coverly_roms_lib::organize::child_thumb(&stored, role(GameRole::Base)),
        Err(IpcError::ArtMissing(_))
    ));
    assert!(matches!(
        coverly_roms_lib::organize::child_thumb(&stored, 99),
        Err(IpcError::UnknownEntry(99))
    ));
    assert_eq!(tree(pile.path()), before);
}

#[test]
fn import_into_a_location_pauses_when_it_leaves() {
    // A library whose main location receives an import; the location's
    // drive leaves after the first item (library A.2 D56).
    let config = TempDir::new().unwrap();
    let disk = TempDir::new().unwrap();
    let main = disk.path().canonicalize().unwrap().join("ROMS");
    fs::create_dir_all(&main).unwrap();
    let st = state(&config);
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[main.display().to_string()],
    )
    .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    let main_id = view.locations[0].id.clone().unwrap();
    let pile = gba_pile();
    let req = OrganizeRequest {
        source: pile.path().display().to_string(),
        offline: Some(true),
        import: Some(coverly_roms_lib::library_db::ImportRequest {
            root_id: main_id.clone(),
            rules: Default::default(),
        }),
        ..OrganizeRequest::default()
    };
    let plan = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    let (events, entered, release) = ApplyRecorder::holding();
    st.organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    st.location_gone(&main_id);
    release.send(()).unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Paused, "{end:?}");
    let report = end.report.unwrap();
    assert_eq!(report.copied + report.moved, 1, "{report:?}");
    assert_eq!(report.resumable_items.len(), 2, "{report:?}");
    assert!(end.job.is_some(), "a journal to resume");
}

// ── An OS drop on an empty system imports those files (A.2 D52) ─────────

fn drop_token(st: &AppState, paths: Vec<std::path::PathBuf>) -> u64 {
    st.extras_drop(
        paths,
        coverly_roms_lib::library::extras::DropPosition { x: 0.0, y: 0.0 },
    )
    .token
}

fn sources(plan: &coverly_roms_lib::organize::view::OrganizePlanView) -> Vec<String> {
    let mut out: Vec<String> = plan
        .plan
        .items
        .iter()
        .flat_map(|i| i.sources.iter())
        .map(|p| p.display().to_string())
        .collect();
    out.sort();
    out
}

#[test]
fn drop_token_imports_only_the_dropped_files() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = TempDir::new().unwrap();
    let dir = pile.path().canonicalize().unwrap();
    write_old(
        &dir,
        "a.cue",
        b"FILE \"a.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n",
    );
    write_old(&dir, "a.bin", &[0u8; 4096]);
    write_old(&dir, "z.gba", &fixtures::gba_tagged(b'Z'));
    write_old(&dir, "other.gba", &fixtures::gba_tagged(b'O'));
    let token = drop_token(&st, vec![dir.join("a.cue"), dir.join("z.gba")]);
    let req = OrganizeRequest {
        offline: Some(true),
        drop: Some(token),
        ..OrganizeRequest::default()
    };
    let plan = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    let got = sources(&plan);
    assert!(got.contains(&"z.gba".to_string()), "{got:?}");
    assert!(got.contains(&"a.cue".to_string()), "{got:?}");
    assert!(got.contains(&"a.bin".to_string()), "the companion: {got:?}");
    assert!(!got.contains(&"other.gba".to_string()), "{got:?}");
    assert!(plan.drop_rest.is_none());
    // A re-plan of the same drop (with decisions) uses the same files.
    let again = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(sources(&again), got);
    // A token never recorded is refused.
    let unknown = OrganizeRequest {
        drop: Some(token + 1000),
        ..req
    };
    assert!(matches!(
        st.organize_plan(&unknown, &[], Arc::new(Recorder::default())),
        Err(IpcError::BadRequest(_))
    ));
}

#[test]
fn drop_from_two_folders_uses_the_first_and_counts_the_rest() {
    let config = TempDir::new().unwrap();
    let st = state(&config);
    let pile = TempDir::new().unwrap();
    let dir = pile.path().canonicalize().unwrap();
    write_old(&dir, "one/a.gba", &fixtures::gba_tagged(b'A'));
    write_old(&dir, "two/b.gba", &fixtures::gba_tagged(b'B'));
    let token = drop_token(&st, vec![dir.join("one/a.gba"), dir.join("two/b.gba")]);
    let req = OrganizeRequest {
        offline: Some(true),
        drop: Some(token),
        ..OrganizeRequest::default()
    };
    let plan = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(sources(&plan), ["a.gba"]);
    let rest = plan.drop_rest.unwrap();
    assert_eq!(rest.count, 1);
    assert_eq!(std::path::Path::new(&rest.folder), dir.join("two"));
}
