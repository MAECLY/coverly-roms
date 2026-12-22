//! Duplicates of the whole library from the app backend (storage spec
//! S30): one plan over every connected location, one journal per location
//! that loses copies. No Tauri runtime; each location is on its own fake
//! volume.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use common::write;
use coverly_core::dedupe::testing::pin_mtime;
use coverly_core::dedupe::{DedupeItemStatus, QuarantineChoice};
use coverly_core::identify::sniff::fixtures;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::volumes::testing::FakeResolver;
use coverly_core::write::trash::{FakeTrash, TrashBackend, TrashError};
use coverly_core::write::Fingerprint;
use coverly_roms_lib::dedupe::view::{
    DedupeJobState, DedupeJobView, DedupePlanView, DedupeProgressEvent, DedupeRequest,
};
use coverly_roms_lib::dedupe::DedupeEvents;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::ExportFormat;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

/// `Alpha` twice in `A` and once in `B`; `Beta` twice in `B`; `Gamma` only
/// in `C`. The copy of the main location stays.
fn library() -> (Fx, Arc<AppState>) {
    library_with(None)
}

fn library_with(trash: Option<Arc<dyn TrashBackend>>) -> (Fx, Arc<AppState>) {
    let tmp = TempDir::new().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:HOME")]));
    let files = [
        ("A", "GBA/Alpha (USA).gba", 1),
        ("A", "GBA/Alpha (USA) (1).gba", 1),
        ("B", "GBA/Alpha (USA).gba", 1),
        ("B", "GBA/Beta (USA).gba", 2),
        ("B", "GBA/Beta (USA) (1).gba", 2),
        ("C", "GBA/Gamma (USA).gba", 3),
    ];
    for (n, (disk, rel, tag)) in files.into_iter().enumerate() {
        let root = base.join(disk).join("R");
        write(&root, rel, &fixtures::gba_tagged(tag));
        pin_mtime(&root.join(rel), n as u64 + 1);
    }
    for d in ["A", "B", "C"] {
        resolver.mount(&base.join(d), &format!("uuid:{d}"));
    }
    let st = Arc::new(
        AppState::new(
            base.join("config"),
            FillConfig::new(base.join("cache"), base.join("data")),
        )
        .with_volume_resolver(resolver.clone())
        .with_trash(trash.unwrap_or_else(|| Arc::new(FakeTrash::new(base.join("trash"))))),
    );
    let dir = |d: &str| base.join(d).join("R").display().to_string();
    st.create_library("Mi biblioteca", "coverly-library", &[dir("A")])
        .unwrap();
    st.add_library_location(&dir("B")).unwrap();
    st.add_library_location(&dir("C")).unwrap();
    st.open_my_library(&mut |_| {}).unwrap();
    let f = Fx {
        _tmp: tmp,
        base,
        resolver,
    };
    (f, st)
}

impl Fx {
    fn has(&self, disk: &str, name: &str) -> bool {
        self.base
            .join(disk)
            .join("R/GBA")
            .join(format!("{name}.gba"))
            .is_file()
    }

    fn id(&self, st: &AppState, disk: &str) -> String {
        let path = self.base.join(disk).join("R").display().to_string();
        let home = st.library_home().unwrap();
        home.roots.into_iter().find(|r| r.path == path).unwrap().id
    }

    fn unplug(&self, disk: &str) {
        self.resolver.unmount(&self.base.join(disk));
        fs::rename(self.base.join(disk), self.base.join("away")).unwrap();
    }
}

type Hook = Box<dyn Fn(&AppState) + Send + Sync>;

#[derive(Default)]
struct Recorder {
    done: Mutex<Option<Sender<DedupeJobView>>>,
    progress: Mutex<Vec<DedupeProgressEvent>>,
    during: OnceLock<(Weak<AppState>, Hook)>,
}

impl DedupeEvents for Recorder {
    fn progress(&self, event: DedupeProgressEvent) {
        self.progress.lock().unwrap().push(event);
        if let Some((st, hook)) = self.during.get() {
            if let Some(st) = st.upgrade() {
                hook(&st);
            }
        }
    }

    fn changed(&self, view: DedupeJobView) {
        if let Some(tx) = self.done.lock().unwrap().as_ref() {
            let _ = tx.send(view);
        }
    }
}

fn request() -> DedupeRequest {
    DedupeRequest {
        offline: Some(true),
        ..DedupeRequest::default()
    }
}

fn plan(st: &AppState) -> DedupePlanView {
    st.dedupe_plan(None, &request(), Arc::new(Recorder::default()))
        .unwrap()
}

fn apply(st: &Arc<AppState>, plan_id: u64, hook: Option<Hook>) -> (DedupeJobView, Arc<Recorder>) {
    let (tx, rx) = channel();
    let rec = Arc::new(Recorder {
        done: Mutex::new(Some(tx)),
        ..Recorder::default()
    });
    if let Some(hook) = hook {
        let _ = rec.during.set((Arc::downgrade(st), hook));
    }
    st.dedupe_apply(plan_id, rec.clone()).unwrap();
    (rx.recv_timeout(Duration::from_secs(20)).unwrap(), rec)
}

#[test]
fn library_duplicates_apply_undo_group() {
    let (f, st) = library();
    let view = plan(&st);
    assert_eq!(view.plan.locations.len(), 3);
    assert_eq!(view.plan.groups.len(), 2);
    assert_eq!(view.plan.totals.extras, 3);

    let (end, rec) = apply(&st, view.plan_id, None);
    assert_eq!(end.state, DedupeJobState::Done, "{:?}", end.error);
    assert!(f.has("A", "Alpha (USA)") && f.has("B", "Beta (USA)"));
    assert!(!f.has("A", "Alpha (USA) (1)"));
    assert!(!f.has("B", "Alpha (USA)") && !f.has("B", "Beta (USA) (1)"));
    // Each copy waits on its own disk.
    for (disk, name) in [("A", "Alpha (USA) (1)"), ("B", "Beta (USA) (1)")] {
        let q = f.base.join(disk).join("R/_Duplicados/GBA");
        assert!(q.join(format!("{name}.gba")).is_file(), "{disk}");
    }
    let last = *rec.progress.lock().unwrap().last().unwrap();
    assert_eq!((last.done, last.total), (3, 3), "one bar for the whole job");
    // What was set aside is not a missing file.
    let b = f.id(&st, "B");
    assert!(st.location_problems(&b).unwrap().is_empty());

    let history = st.job_history().unwrap();
    assert_eq!(history.len(), 2);
    assert!(history[0].group.is_some() && history[0].group == history[1].group);
    let undone = st.organize_undo(&end.job.unwrap(), false).unwrap();
    assert_eq!(undone.report.len(), 2);
    assert!(f.has("A", "Alpha (USA) (1)"));
    assert!(f.has("B", "Alpha (USA)") && f.has("B", "Beta (USA) (1)"));
    assert_eq!(st.library_storage().unwrap().storage.games.len(), 6);
}

#[test]
fn a_drive_leaving_pauses_only_its_part() {
    let (f, st) = library();
    let view = plan(&st);
    // «B» leaves while the copies of «A» go: «A» is not on it.
    let b = f.id(&st, "B");
    let once = Mutex::new(false);
    let hook: Hook = Box::new(move |st| {
        let mut done = once.lock().unwrap();
        if !*done {
            *done = true;
            st.location_gone(&b);
        }
    });
    let (end, _) = apply(&st, view.plan_id, Some(hook));
    assert_eq!(end.state, DedupeJobState::Done, "{:?}", end.error);
    assert!(!f.has("A", "Alpha (USA) (1)"), "the part of A went on");
    assert!(f.has("B", "Alpha (USA)") && f.has("B", "Beta (USA) (1)"));
    // Nothing of «B» was written, so there is no job of it to resume: its
    // copies are reported, and looking again does them.
    let left = end.report.unwrap().outcomes;
    let gone = |s: &DedupeItemStatus| {
        matches!(
            s,
            DedupeItemStatus::Failed {
                kind: ItemErrorKind::VolumeGone,
                ..
            }
        )
    };
    assert_eq!(left.iter().filter(|o| gone(&o.status)).count(), 2);
    let again = plan(&st);
    assert_eq!(again.plan.totals.extras, 2);
    let (end, _) = apply(&st, again.plan_id, None);
    assert_eq!(end.state, DedupeJobState::Done);
    assert!(!f.has("B", "Alpha (USA)") && !f.has("B", "Beta (USA) (1)"));
}

/// A Trash that marks location «B» gone once it took one file of it.
struct LeavingTrash {
    inner: FakeTrash,
    app: OnceLock<(Weak<AppState>, String)>,
    left: AtomicBool,
}

impl TrashBackend for LeavingTrash {
    fn available(&self, path: &Path) -> bool {
        self.inner.available(path)
    }

    fn find(&self, volume_of: &Path, name: &str, fp: &Fingerprint) -> Option<PathBuf> {
        self.inner.find(volume_of, name, fp)
    }

    fn holds(&self, volume_of: &Path, at: &Path) -> bool {
        self.inner.holds(volume_of, at)
    }

    fn trash(&self, path: &Path) -> Result<Option<PathBuf>, TrashError> {
        let done = self.inner.trash(path);
        if path
            .parent()
            .is_some_and(|d| d.parent().is_some_and(|r| r.ends_with("B/R")))
            && !self.left.swap(true, Ordering::SeqCst)
        {
            let (st, id) = self.app.get().unwrap();
            st.upgrade().unwrap().location_gone(id);
        }
        done
    }
}

#[test]
fn a_part_stopped_halfway_goes_on_in_its_own_job() {
    let bin = TempDir::new().unwrap();
    let trash = Arc::new(LeavingTrash {
        inner: FakeTrash::new(bin.path().to_path_buf()),
        app: OnceLock::new(),
        left: AtomicBool::new(false),
    });
    let (f, st) = library_with(Some(trash.clone()));
    let _ = trash.app.set((Arc::downgrade(&st), f.id(&st, "B")));
    let req = DedupeRequest {
        quarantine: Some(QuarantineChoice::Trash),
        ..request()
    };
    let view = st
        .dedupe_plan(None, &req, Arc::new(Recorder::default()))
        .unwrap();
    let (end, _) = apply(&st, view.plan_id, None);
    assert_eq!(end.state, DedupeJobState::Paused, "{:?}", end.error);
    assert!(!f.has("A", "Alpha (USA) (1)"));
    let left =
        |f: &Fx| usize::from(f.has("B", "Alpha (USA)")) + usize::from(f.has("B", "Beta (USA) (1)"));
    assert_eq!(left(&f), 1);

    let (tx, rx) = channel();
    let rec = Arc::new(Recorder {
        done: Mutex::new(Some(tx)),
        ..Recorder::default()
    });
    st.dedupe_resume(&end.job.unwrap(), rec).unwrap();
    let end = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(end.state, DedupeJobState::Done, "{:?}", end.error);
    assert_eq!(left(&f), 0);
}

#[test]
fn the_first_part_paused_leaves_the_others_to_go_on() {
    let (f, st) = library();
    let view = plan(&st);
    let a = f.id(&st, "A");
    let hook: Hook = Box::new(move |st| st.location_gone(&a));
    // The first event of A's part is its end when it has one copy: a second
    // copy keeps it running.
    drop(view);
    write(
        &f.base.join("A/R"),
        "GBA/Alpha (USA) (2).gba",
        &fixtures::gba_tagged(1),
    );
    let view = plan(&st);
    let (end, _) = apply(&st, view.plan_id, Some(hook));
    let left = ["Alpha (USA) (1)", "Alpha (USA) (2)"]
        .iter()
        .filter(|n| f.has("A", n))
        .count();
    assert!(!f.has("B", "Beta (USA) (1)"), "B is another disk");
    assert_eq!(end.state == DedupeJobState::Paused, left > 0, "{end:?}");
}

#[test]
fn a_library_with_nothing_connected_is_refused() {
    let (f, st) = library();
    for d in ["A", "B", "C"] {
        f.resolver.unmount(&f.base.join(d));
    }
    fs::remove_dir_all(f.base.join("A")).unwrap();
    fs::remove_dir_all(f.base.join("B")).unwrap();
    fs::remove_dir_all(f.base.join("C")).unwrap();
    assert!(matches!(
        st.dedupe_plan(None, &request(), Arc::new(Recorder::default())),
        Err(IpcError::LocationOffline { .. })
    ));
}

fn csv(st: &AppState, dest: &Path) -> (String, String) {
    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    let label = st
        .export_audit(generation, ExportFormat::Csv, dest)
        .unwrap();
    (label, fs::read_to_string(dest).unwrap())
}

#[test]
fn audit_export_lists_every_connected_location() {
    let (f, st) = library();
    f.unplug("B");
    let (label, csv) = csv(&st, &f.base.join("audit.csv"));
    assert_eq!(label, "Mi biblioteca");
    let first = csv.lines().next().unwrap();
    assert!(first.starts_with("location,"), "{first}");
    assert!(csv
        .lines()
        .any(|l| l.starts_with("A,") && l.contains("Alpha")));
    assert!(csv
        .lines()
        .any(|l| l.starts_with("C,") && l.contains("Gamma")));
    assert!(!csv.contains("Beta"), "B is not connected");

    let generation = st.open_my_library(&mut |_| {}).unwrap().generation;
    let dest = f.base.join("audit.json");
    st.export_audit(generation, ExportFormat::Json, &dest)
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
    assert_eq!(v["locations"].as_array().unwrap().len(), 2);
    assert_eq!(v["not_included"][0], "B");
}

/// Another disk is mounted where «B» was: its files are not the ones of the
/// plan.
#[test]
fn a_disk_swapped_after_the_plan_loses_nothing() {
    for noticed in [false, true] {
        let (f, st) = library();
        let view = plan(&st);
        f.resolver.unmount(&f.base.join("B"));
        f.resolver.mount(&f.base.join("B"), "uuid:OTHER");
        if noticed {
            st.location_gone(&f.id(&st, "B"));
        }
        let refused = st.dedupe_apply(view.plan_id, Arc::new(Recorder::default()));
        assert!(refused.is_err());
        assert!(f.has("B", "Alpha (USA)") && f.has("B", "Beta (USA) (1)"));
        assert!(f.has("A", "Alpha (USA) (1)"));
    }
}

/// The same, while the copies of «A» are set aside.
#[test]
fn a_disk_swapped_between_two_parts_loses_nothing() {
    let (f, st) = library();
    let view = plan(&st);
    let (resolver, b) = (f.resolver.clone(), f.base.join("B"));
    let hook: Hook = Box::new(move |_| {
        resolver.unmount(&b);
        resolver.mount(&b, "uuid:OTHER");
    });
    let (end, _) = apply(&st, view.plan_id, Some(hook));
    assert!(!f.has("A", "Alpha (USA) (1)"));
    assert!(f.has("B", "Alpha (USA)") && f.has("B", "Beta (USA) (1)"));
    let gone = end.report.unwrap().outcomes;
    let gone = gone.iter().filter(|o| {
        matches!(
            o.status,
            DedupeItemStatus::Failed {
                kind: ItemErrorKind::VolumeGone,
                ..
            }
        )
    });
    assert_eq!(gone.count(), 2);
}
