//! The proactive pause on a real drive (library A.2 D56): a fill across a
//! folder and a disk image, with the real mount watcher and the real
//! volume resolver; the image is detached while the job writes. The job
//! pauses naming the drive, comes back after a reattach and a refresh,
//! finishes, and one undo restores both locations.
//!
//! Opt-in, macOS only, never on a real disk: a small image under
//! `target/` is created and attached first, e.g.
//!
//! ```text
//! hdiutil create -size 50m -fs APFS -volname A2bTest target/a2b.dmg
//! hdiutil attach -nobrowse target/a2b.dmg
//! COVERLY_A2B_IMAGE=$PWD/target/a2b.dmg COVERLY_A2B_VOLUME=/Volumes/A2bTest \
//! COVERLY_A2B_WORK=$PWD/target/a2b-work \
//!   cargo test -p coverly-roms --test dmg_unplug -- --ignored --nocapture
//! ```

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::fill::{fill_world, request, wait_for, Recorder};
use coverly_core::progress::{PauseKind, Phase};
use coverly_roms_lib::jobs::view::{JobProgressEvent, JobState, JobView, PartStateView};
use coverly_roms_lib::jobs::{FillConfig, JobEvents};
use coverly_roms_lib::locations::LocationMonitor;
use coverly_roms_lib::state::AppState;

const GAMES: [(&str, &str); 4] = [
    ("001 Golden Sun.gba", "golden-sun-bytes"),
    ("002 Golden Adventure.gba", "adv"),
    ("003 Missing Game.gba", "missing"),
    ("004 Gldn Rsh.gba", "rush"),
];

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn eventually(what: &str, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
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

fn hdiutil(args: &[&str]) -> bool {
    Command::new("hdiutil")
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

/// Runs `trigger` once, at the first apply progress after `after` items
/// were written; records everything else.
struct Hook {
    rec: Recorder,
    after: usize,
    seen: AtomicUsize,
    fired: AtomicBool,
    trigger: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl JobEvents for Hook {
    fn progress(&self, event: JobProgressEvent) {
        if event.phase == Phase::Apply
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
        self.seen.fetch_add(1, Ordering::SeqCst);
        self.rec.written(generation, ids);
    }
    fn gathered(
        &self,
        _: &[coverly_core::sources::SourceTrouble],
        _: &std::collections::BTreeSet<String>,
    ) {
    }
}

#[test]
#[ignore = "detaches a disk image: set COVERLY_A2B_IMAGE, COVERLY_A2B_VOLUME and COVERLY_A2B_WORK (see the file's doc)"]
fn detaching_a_disk_image_pauses_the_fill_at_once() {
    let (Some(image), Some(volume), Some(work)) = (
        env_path("COVERLY_A2B_IMAGE"),
        env_path("COVERLY_A2B_VOLUME"),
        env_path("COVERLY_A2B_WORK"),
    ) else {
        eprintln!("COVERLY_A2B_* are not set: nothing to do");
        return;
    };
    assert!(volume.starts_with("/Volumes"), "only a mounted image");
    assert!(volume.is_dir(), "attach {} first", image.display());
    let label = volume.file_name().unwrap().to_string_lossy().into_owned();

    let world = fill_world();
    fs::create_dir_all(&work).unwrap();
    let work = work.canonicalize().unwrap();
    let main = work.join("ROMS");
    let card = volume.join("ROMs");
    for root in [&main, &card] {
        for (name, bytes) in GAMES {
            common::write(root, &format!("GBA/{name}"), bytes.as_bytes());
        }
    }
    let cfg = FillConfig {
        cache_dir: work.join("cache"),
        data_dir: work.join("data"),
        overrides_dir: work.join("data"),
        ..(*world.cfg).clone()
    };
    // The real volume resolver: the image is a drive of its own.
    let st = Arc::new(AppState::new(work.join("config"), cfg));
    common::fast(&st);
    let serial = st
        .update_settings(&serde_json::json!({"network": {"concurrency": 1}}))
        .unwrap();
    assert!(serial.errors.is_empty());
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[main.display().to_string()],
    )
    .unwrap();
    st.add_library_root(&card.display().to_string()).unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations.len(), 2);
    assert_eq!(view.locations[1].label, label);
    let card_id = view.locations[1].id.clone().unwrap();

    let monitor = LocationMonitor::start(
        Arc::clone(&st),
        coverly_core::volumes::watch::os_watcher(),
        Arc::new(|_| {}),
    );
    eventually("monitor ready", || monitor.db_opens() >= 1);

    let rec = Arc::new(Recorder::default());
    st.start_fill(view.generation, &request(None), rec.clone())
        .unwrap();
    let id = wait_for(&rec, JobState::Planned).id;

    /// When the detach began, when `hdiutil` returned, when the monitor
    /// marked the drive gone.
    let marks: Arc<Mutex<Vec<Instant>>> = Arc::default();
    let hook = {
        let volume = volume.clone();
        let st = Arc::clone(&st);
        let marks = Arc::clone(&marks);
        let generation = view.generation;
        Arc::new(Hook {
            rec: Recorder::default(),
            after: 1,
            seen: AtomicUsize::new(0),
            fired: AtomicBool::new(false),
            trigger: Mutex::new(Some(Box::new(move || {
                let v = volume.display().to_string();
                marks.lock().unwrap().push(Instant::now());
                assert!(
                    hdiutil(&["detach", &v]) || hdiutil(&["detach", "-force", &v]),
                    "could not detach {v}"
                );
                marks.lock().unwrap().push(Instant::now());
                // The real watcher sees it; the job is told at once.
                eventually("drive marked gone", || {
                    st.open_library(generation)
                        .map(|l| l.slots[1].part.is_gone())
                        .unwrap_or(true)
                });
                marks.lock().unwrap().push(Instant::now());
            }))),
        })
    };
    st.run_fill(id, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    let paused_at = Instant::now();
    let m = marks.lock().unwrap().clone();
    assert_eq!(m.len(), 3, "the detach ran");
    let (detach, seen, pause) = (m[1] - m[0], m[2] - m[1], paused_at - m[2]);
    assert!(
        pause < Duration::from_secs(2),
        "paused {pause:?} after the drive was marked gone"
    );
    let why = paused.paused.clone().expect("a pause reason");
    assert_eq!(why.kind, PauseKind::Volume);
    assert_eq!(why.location.as_ref().unwrap().label, label);
    let states: Vec<PartStateView> = paused.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Paused]);
    eprintln!(
        "hdiutil detach took {detach:?}; the watcher marked it gone {seen:?} later; \
         the job was paused {pause:?} after that: {why:?}"
    );
    fs::write(
        work.join("paused-job.json"),
        serde_json::to_vec_pretty(&paused).unwrap(),
    )
    .unwrap();
    assert!(!pngs(&main).is_empty(), "the main location was filled");

    // Back: attach, read it again, resume by hand.
    assert!(hdiutil(&[
        "attach",
        "-nobrowse",
        &image.display().to_string()
    ]));
    eventually("drive back", || volume.join("ROMs").is_dir());
    let mut refreshed = None;
    eventually("refresh after the reconnect", || {
        match st.refresh_location(view.generation, &card_id, &mut |_| {}) {
            Ok(v) => {
                refreshed = Some(v);
                true
            }
            Err(_) => false,
        }
    });
    let refreshed = refreshed.unwrap();
    st.resume_fill(id, hook.clone()).unwrap();
    let done = wait_for(&hook.rec, JobState::Done);
    assert_eq!(done.locations_written.len(), 2, "{done:?}");
    assert!(
        !pngs(&card).is_empty(),
        "the image was filled after resuming"
    );

    // One undo for the whole job: both locations as they were.
    let undo = st.undo_last_job(refreshed.generation).unwrap();
    eprintln!("undo: {undo:?}");
    assert!(pngs(&main).is_empty(), "{:?}", pngs(&main));
    assert!(pngs(&card).is_empty(), "{:?}", pngs(&card));
    monitor.stop();
}
