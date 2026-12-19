//! A paused fill job resumed on a real drive that came back at another
//! mount point (library A.2 §29), with two disk images and the system's
//! own volume resolver: `hdiutil attach -mountpoint`, detach, attach again
//! elsewhere. macOS only and ignored by default (it attaches images); run
//! with `cargo test -p coverly-roms --test fill_rebind_dmg -- --ignored`.
//! The images live under `target/rebind-dmg/`; they are attached at
//! `/Volumes/CoverlyMain`, `/Volumes/CoverlyCard` and `/Volumes/CoverlyCard 1`.
#![cfg(target_os = "macos")]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use common::fill::{fill_world, request, wait_for, Recorder};
use coverly_core::write::list_jobs;
use coverly_roms_lib::jobs::view::{JobProgressEvent, JobState, JobView, PartStateView};
use coverly_roms_lib::jobs::{FillConfig, JobEvents};
use coverly_roms_lib::state::AppState;

const GAMES: [(&str, &str); 4] = [
    ("001 Golden Sun.gba", "golden-sun-bytes"),
    ("002 Golden Adventure.gba", "adv"),
    ("003 Missing Game.gba", "missing"),
    ("004 Gldn Rsh.gba", "rush"),
];

fn hdiutil(args: &[&str]) {
    let out = Command::new("hdiutil").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "hdiutil {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A writable 16 MB APFS image named `name` holding `Arcade/GBA/<games>`.
fn image(dir: &Path, name: &str) -> PathBuf {
    let src = dir.join(format!("{name}-src"));
    for (game, bytes) in GAMES {
        common::write(&src, &format!("Arcade/GBA/{game}"), bytes.as_bytes());
    }
    let dmg = dir.join(format!("{name}.dmg"));
    hdiutil(&[
        "create",
        "-quiet",
        "-format",
        "UDRW",
        "-fs",
        "APFS",
        "-volname",
        name,
        "-size",
        "16m",
        "-srcfolder",
        src.to_str().unwrap(),
        dmg.to_str().unwrap(),
    ]);
    dmg
}

fn attach(dmg: &Path, at: &Path) {
    hdiutil(&[
        "attach",
        "-quiet",
        "-nobrowse",
        "-owners",
        "on",
        "-mountpoint",
        at.to_str().unwrap(),
        dmg.to_str().unwrap(),
    ]);
}

fn detach(at: &Path) {
    let _ = Command::new("hdiutil")
        .args(["detach", "-quiet", "-force", at.to_str().unwrap()])
        .status();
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

/// Detaches every mount point it was given, even when the test fails.
struct Mounts(Mutex<Vec<PathBuf>>);
impl Drop for Mounts {
    fn drop(&mut self) {
        for at in self.0.lock().unwrap().iter() {
            detach(at);
        }
    }
}

/// Calls `trigger` once, on the first apply progress after `cond` holds.
struct When {
    rec: Recorder,
    cond: Box<dyn Fn() -> bool + Send + Sync>,
    trigger: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl JobEvents for When {
    fn progress(&self, event: JobProgressEvent) {
        if event.phase == coverly_core::progress::Phase::Apply && (self.cond)() {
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

#[test]
#[ignore = "attaches disk images (macOS); run with --ignored"]
fn paused_fill_resumes_on_a_real_drive_back_at_another_mount_point() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/rebind-dmg")
        .canonicalize()
        .unwrap_or_else(|_| {
            let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/rebind-dmg");
            fs::create_dir_all(&p).unwrap();
            p.canonicalize().unwrap()
        });
    let _ = fs::remove_dir_all(base.join("run"));
    let dir = base.join("run");
    fs::create_dir_all(&dir).unwrap();
    let main_dmg = image(&dir, "CoverlyMain");
    let card_dmg = image(&dir, "CoverlyCard");
    // Under `/Volumes`, where the system resolver looks for drives; the
    // images themselves (every byte written) stay under `target/`.
    let vols = Path::new("/Volumes");
    let (main_at, card_at, card_moved) = (
        vols.join("CoverlyMain"),
        vols.join("CoverlyCard"),
        vols.join("CoverlyCard 1"),
    );
    for at in [&main_at, &card_at, &card_moved] {
        assert!(!at.exists(), "{} is taken", at.display());
    }
    let mounts = Mounts(Mutex::new(vec![
        main_at.clone(),
        card_at.clone(),
        card_moved.clone(),
    ]));
    attach(&main_dmg, &main_at);
    attach(&card_dmg, &card_at);

    let w = fill_world();
    let data = dir.join("data");
    let cfg = FillConfig {
        cache_dir: dir.join("cache"),
        data_dir: data.clone(),
        overrides_dir: data.clone(),
        ..(*w.cfg).clone()
    };
    let st = Arc::new(AppState::new(dir.join("config"), cfg));
    common::fast(&st);
    st.update_settings(&serde_json::json!({"network": {"concurrency": 1}}))
        .unwrap();
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[main_at.join("Arcade").display().to_string()],
    )
    .unwrap();
    st.add_library_root(&card_at.join("Arcade").display().to_string())
        .unwrap();
    let view = st.open_my_library(&mut |_| {}).unwrap();
    assert_eq!(view.locations.len(), 2, "{:?}", view.locations);
    let card_id = view.locations[1].id.clone().unwrap();

    // Run: the card leaves once its part wrote something (the monitor's
    // word, then the real detach).
    st.start_fill(
        view.generation,
        &request(None),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let hook = {
        let st = Arc::clone(&st);
        let card = card_at.join("Arcade");
        let at = card_at.clone();
        let id = card_id.clone();
        Arc::new(When {
            rec: Recorder::default(),
            cond: Box::new(move || !pngs(&card).is_empty()),
            trigger: Mutex::new(Some(Box::new(move || {
                st.location_gone(&id);
                detach(&at);
            }))),
        })
    };
    let job = st.jobs().current().unwrap().id;
    // Wait for the plan with the hook's own recorder.
    let planned = (0..1000)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            st.jobs().current().filter(|j| j.state == JobState::Planned)
        })
        .expect("planned");
    assert_eq!(planned.id, job);
    st.run_fill(job, hook.clone()).unwrap();
    let paused = wait_for(&hook.rec, JobState::Paused);
    eprintln!("rebind-dmg: paused {:?}", paused.paused);
    assert_eq!(
        paused
            .paused
            .as_ref()
            .unwrap()
            .location
            .as_ref()
            .unwrap()
            .label,
        "CoverlyCard"
    );
    assert!(!card_at.join("Arcade").exists(), "detached");

    // The card comes back at another mount point; the reconnect refresh.
    attach(&card_dmg, &card_moved);
    let refreshed = st
        .refresh_location(view.generation, &card_id, &mut |_| {})
        .unwrap();
    assert!(
        refreshed.locations[1].path.contains("CoverlyCard 1"),
        "{:?}",
        refreshed.locations[1]
    );
    st.resume_fill(job, hook.clone()).unwrap();
    let done = wait_for(&hook.rec, JobState::Done);
    let states: Vec<PartStateView> = done.locations.iter().map(|l| l.state).collect();
    assert_eq!(states, [PartStateView::Done, PartStateView::Done]);
    let moved = card_moved.join("Arcade");
    let written = pngs(&moved);
    assert!(written.len() >= 2, "{written:?}");
    let rows = list_jobs(&data).unwrap();
    assert!(
        rows.iter().any(|r| r.root == moved),
        "a journal names the new path: {rows:?}"
    );
    assert!(
        rows.iter().all(|r| !r.root.starts_with(&card_at)),
        "no journal keeps the old path"
    );
    eprintln!(
        "rebind-dmg: resumed at {} with {} covers",
        moved.display(),
        written.len()
    );

    // Undo the whole job at the new path.
    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    st.undo_last_job(generation).unwrap();
    assert!(pngs(&moved).is_empty(), "{:?}", pngs(&moved));
    assert!(pngs(&main_at.join("Arcade")).is_empty());
    eprintln!("rebind-dmg: undo at the new path removed every cover");
    drop(mounts);
}
