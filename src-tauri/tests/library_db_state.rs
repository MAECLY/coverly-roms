//! The library database from the app backend (library spec §7.2, §9):
//! Inicio's view, creating the library, offline roots, and imports
//! through the organise plan and apply. No Tauri runtime; volumes come
//! from a fake resolver.

mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use common::write;
use coverly_core::identify::sniff::fixtures;
use coverly_core::library::import::{ImportMode, ImportStatus};
use coverly_core::library::{LibraryDb, RootState, LIBRARY_FILE, SCHEMA_VERSION};
use coverly_core::organize::TransferMode;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::library::view::ArtMark;
use coverly_roms_lib::library_db::{ImportRequest, RulesRequest};
use coverly_roms_lib::organize::view::{
    OrganizeJobState, OrganizeJobView, OrganizeProgressEvent, OrganizeRequest,
};
use coverly_roms_lib::organize::OrganizeEvents;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

struct Fx {
    _tmp: TempDir,
    base: PathBuf,
    resolver: Arc<FakeResolver>,
}

impl Fx {
    /// A temp folder with a fake volume `uuid:DISK` mounted at its root
    /// and an empty `ROMS` folder.
    fn new() -> Fx {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("ROMS")).unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        Fx {
            _tmp: tmp,
            base,
            resolver,
        }
    }

    fn state(&self) -> AppState {
        AppState::new(
            self.base.join("config"),
            FillConfig::new(self.base.join("cache"), self.base.join("data")),
        )
        .with_volume_resolver(self.resolver.clone())
    }

    fn root(&self) -> PathBuf {
        self.base.join("ROMS")
    }

    fn db_file(&self) -> PathBuf {
        self.base.join("data/library").join(LIBRARY_FILE)
    }
}

/// Writes `bytes` to `root/rel`, dated an hour ago.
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

fn create(st: &AppState, f: &Fx) {
    st.create_library(
        "Mi biblioteca",
        "coverly-library",
        &[f.root().display().to_string()],
    )
    .unwrap();
}

fn files(root: &Path) -> Vec<String> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                visit(root, &p, out);
            } else {
                out.push(
                    p.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out.sort();
    out
}

#[derive(Default)]
struct Recorder {
    changed: Mutex<Vec<OrganizeJobView>>,
}

impl Recorder {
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
                start.elapsed() < Duration::from_secs(20),
                "apply never ended"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl OrganizeEvents for Recorder {
    fn progress(&self, _: OrganizeProgressEvent) {}

    fn changed(&self, view: OrganizeJobView) {
        self.changed.lock().unwrap().push(view);
    }
}

fn import_request(source: &Path, root_id: &str) -> OrganizeRequest {
    OrganizeRequest {
        source: source.display().to_string(),
        offline: Some(true),
        import: Some(ImportRequest {
            root_id: root_id.into(),
            rules: RulesRequest::Follow,
        }),
        ..OrganizeRequest::default()
    }
}

#[test]
fn library_home_without_database_is_empty_and_creates_no_file() {
    let f = Fx::new();
    let st = f.state();
    let home = st.library_home().unwrap();
    assert!(home.library.is_none());
    assert!(home.roots.is_empty());
    assert!(!f.db_file().exists());
    assert!(!f.base.join("data/library").exists());
    let json = serde_json::to_value(&home).unwrap();
    assert_eq!(json["library"], serde_json::Value::Null);
}

#[test]
fn create_then_home_lists_roots() {
    let f = Fx::new();
    let st = f.state();
    let home = st
        .create_library(
            "Mi biblioteca",
            "coverly-library",
            &[f.root().display().to_string()],
        )
        .unwrap();
    let library = home.library.clone().unwrap();
    assert_eq!(library.name, "Mi biblioteca");
    assert_eq!(library.layout, "coverly-library");
    assert_eq!(home.roots.len(), 1);
    assert_eq!(home.roots[0].state, RootState::Online);
    assert!(home.roots[0].main);
    assert!(home.roots[0].writable);
    assert!(files(&f.root()).is_empty(), "nothing written in the root");
    assert_eq!(
        st.create_library("Otra", "coverly-library", &[f.root().display().to_string()])
            .unwrap_err(),
        IpcError::LibraryExists
    );
    // A refused root names its reason.
    let inner = f.root().join("SFC");
    fs::create_dir_all(&inner).unwrap();
    assert_eq!(
        st.add_library_root(&inner.display().to_string())
            .unwrap_err(),
        IpcError::RootInvalid {
            why: "nested".into()
        }
    );
    // Another state sees the same library.
    assert_eq!(
        f.state().library_home().unwrap().library.unwrap().id,
        library.id
    );
}

#[test]
fn refused_first_create_leaves_no_database() {
    let f = Fx::new();
    let st = f.state();
    let missing = f.base.join("nope");
    assert!(matches!(
        st.create_library(
            "Mi biblioteca",
            "coverly-library",
            &[missing.display().to_string()]
        ),
        Err(IpcError::RootInvalid { .. })
    ));
    assert!(!f.db_file().exists());
    assert!(st.library_home().unwrap().library.is_none());
}

#[test]
fn library_home_reports_corrupt_and_open_folder_still_works() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    let file = f.db_file();
    let len = fs::metadata(&file).unwrap().len();
    // Drop the WAL so the garbage is what SQLite reads.
    let _ = fs::remove_file(file.with_extension("sqlite3-wal"));
    let _ = fs::remove_file(file.with_extension("sqlite3-shm"));
    fs::write(&file, vec![0x42; len.max(4096) as usize]).unwrap();
    let garbage = fs::read(&file).unwrap();
    let err = st.library_home().unwrap_err();
    assert!(matches!(err, IpcError::LibraryCorrupt { .. }), "{err:?}");
    let json = serde_json::to_value(&err).unwrap();
    assert_eq!(json["code"], "library-corrupt");
    assert_eq!(fs::read(&file).unwrap(), garbage, "left as it is");
    // «Abrir carpeta» does not need the database.
    let lib = common::small_library();
    let view = st
        .open(lib.path(), None, &SystemDb::builtin(), &mut |_| {})
        .unwrap();
    assert!(!view.entries.is_empty());
    assert!(view.library.is_none());
    assert_eq!(view.locations.len(), 1);
    assert_eq!(view.locations[0].id, None);
}

/// Leaves the library as a newer Coverly would.
fn opened_by_a_newer_coverly(f: &Fx) {
    let db = LibraryDb::open(f.db_file().parent().unwrap()).unwrap();
    db.conn()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
}

#[test]
fn a_library_of_a_newer_coverly_goes_back_to_its_copy() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    // The newer version copies the library before it changes it.
    let copy = LibraryDb::open(f.db_file().parent().unwrap())
        .unwrap()
        .backup_now()
        .unwrap();
    opened_by_a_newer_coverly(&f);
    let backup = match st.library_home().unwrap_err() {
        IpcError::LibraryNewer { backup: Some(b) } => b,
        other => panic!("expected a copy, got {other:?}"),
    };
    assert_eq!(backup.name, copy.name);
    let home = st.restore_library_backup(&backup.name).unwrap();
    assert_eq!(home.library.unwrap().name, "Mi biblioteca");
    assert!(st.library_home().unwrap().library.is_some());
}

#[test]
fn a_library_of_a_newer_coverly_without_a_copy_only_says_so() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    opened_by_a_newer_coverly(&f);
    let err = st.library_home().unwrap_err();
    assert!(
        matches!(err, IpcError::LibraryNewer { backup: None }),
        "{err:?}"
    );
}

#[test]
fn online_root_opens_and_syncs_its_snapshot() {
    let f = Fx::new();
    write_old(&f.root(), "GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write_old(&f.root(), "GB/Beta (USA).gb", &fixtures::gb_tagged(0, 2));
    let st = f.state();
    create(&st, &f);
    let root_id = st.library_home().unwrap().roots[0].id.clone();
    let view = st.open_library_root(&root_id, &mut |_| {}).unwrap();
    assert_eq!(view.entries.len(), 2);
    let reference = view.library.clone().unwrap();
    assert_eq!(reference.name, "Mi biblioteca");
    assert_eq!(view.locations.len(), 1);
    assert_eq!(view.locations[0].id.as_deref(), Some(root_id.as_str()));
    assert_eq!(view.locations[0].state, RootState::Online);
    let home = st.library_home().unwrap();
    assert_eq!(home.roots[0].games, 2);
    assert_eq!(home.systems.len(), 2);
}

#[test]
fn offline_root_opens_snapshot() {
    let f = Fx::new();
    let vol = f.base.join("TinyExt");
    write_old(&vol, "Arcade/GBA/Alpha (USA).gba", &fixtures::gba_tagged(1));
    write_old(&vol, "Arcade/GBA/Beta (USA).gba", &fixtures::gba_tagged(2));
    f.resolver.mount(&vol, "uuid:TINY");
    let st = f.state();
    create(&st, &f);
    let home = st
        .add_library_root(&vol.join("Arcade").display().to_string())
        .unwrap();
    let arcade = home.roots.iter().find(|r| !r.main).unwrap().id.clone();
    st.open_library_root(&arcade, &mut |_| {}).unwrap();
    // Unplugged (the folder is gone too).
    f.resolver.unmount(&vol);
    fs::rename(&vol, f.base.join("elsewhere")).unwrap();
    let home = st.library_home().unwrap();
    let row = home.roots.iter().find(|r| r.id == arcade).unwrap();
    assert_eq!(row.state, RootState::Offline);
    assert!(!row.writable);
    // The whole library opens: the Arcade location from its snapshot.
    let view = st.open_library_root(&arcade, &mut |_| {}).unwrap();
    let k = view
        .locations
        .iter()
        .position(|l| l.id.as_deref() == Some(arcade.as_str()))
        .unwrap();
    let loc = &view.locations[k];
    assert_eq!(loc.state, RootState::Offline);
    assert!(loc.read_at.is_some_and(|t| t > 0));
    assert!(!loc.writable);
    let games: Vec<_> = view
        .entries
        .iter()
        .filter(|e| usize::from(e.location) == k)
        .collect();
    assert_eq!(games.len(), 2);
    assert!(games.iter().all(|e| e.art.cover == ArtMark::Unsupported));
    assert_eq!(view.systems.len(), 1);
    let json = serde_json::to_value(&view).unwrap();
    assert_eq!(json["locations"][k]["state"], "offline");
    assert!(json["library"]["id"].is_string());
}

#[test]
fn import_request_ignores_webview_layout_and_target() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    let root_id = st.library_home().unwrap().roots[0].id.clone();
    let pile = f.base.join("pile");
    write_old(&pile, "Alpha (USA).gba", &fixtures::gba_tagged(1));
    let req = OrganizeRequest {
        layout: Some("anbernic-stock".into()),
        target: Some(f.base.join("elsewhere").display().to_string()),
        flat: Some(false),
        duplicates: Some(coverly_core::settings::OrganizeDedupeMode::SetAside),
        ..import_request(&pile, &root_id)
    };
    let plan = st
        .organize_plan(&req, &[], Arc::new(Recorder::default()))
        .unwrap();
    assert_eq!(plan.plan.layout, "coverly-library");
    assert_eq!(plan.plan.target_root, f.root());
    assert!(!f.base.join("elsewhere").exists());
    let stored = st.organize().get(plan.plan_id).unwrap();
    assert_eq!(stored.opts.mode, Some(TransferMode::Copy));
    assert_eq!(
        stored.opts.duplicates,
        coverly_core::settings::OrganizeDedupeMode::Report
    );
    assert!(stored.opts.flat && stored.opts.descend_sorted);
}

#[test]
fn import_refuses_source_containing_root() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    let root_id = st.library_home().unwrap().roots[0].id.clone();
    let events = Arc::new(Recorder::default());
    assert_eq!(
        st.organize_plan(&import_request(&f.base, &root_id), &[], events.clone())
            .unwrap_err(),
        IpcError::LibraryInsideSource
    );
    let inner = f.root().join("GBA");
    fs::create_dir_all(&inner).unwrap();
    assert_eq!(
        st.organize_plan(&import_request(&inner, &root_id), &[], events)
            .unwrap_err(),
        IpcError::SourceInsideLibrary
    );
}

#[test]
fn import_apply_then_undo_updates_snapshot_and_row() {
    let f = Fx::new();
    let st = f.state();
    create(&st, &f);
    let root_id = st.library_home().unwrap().roots[0].id.clone();
    let pile = f.base.join("pile");
    write_old(&pile, "Alpha (USA).gba", &fixtures::gba_tagged(1));
    write_old(&pile, "Beta (USA).gb", &fixtures::gb_tagged(0, 2));
    let before = files(&pile);
    let plan = st
        .organize_plan(
            &import_request(&pile, &root_id),
            &[],
            Arc::new(Recorder::default()),
        )
        .unwrap();
    let events = Arc::new(Recorder::default());
    st.organize_apply(plan.plan_id, &[], None, events.clone())
        .unwrap();
    let end = events.wait_end();
    assert_eq!(end.state, OrganizeJobState::Done, "{end:?}");
    assert_eq!(files(&pile), before, "copy leaves the source");
    let home = st.library_home().unwrap();
    assert_eq!(home.roots[0].games, 2, "snapshot synced");
    let import = &home.recent_imports[0];
    assert_eq!(import.mode, ImportMode::Copy);
    assert_eq!(import.status, ImportStatus::Done);
    assert_eq!(import.counts.as_ref().unwrap().copied, 2);
    let job = import.job.clone().unwrap();
    assert_eq!(
        coverly_core::write::job_import(&f.base.join("data"), &job)
            .unwrap()
            .unwrap()
            .import_id,
        import.id
    );

    st.organize_undo(&job, false).unwrap();
    let home = st.library_home().unwrap();
    assert_eq!(home.recent_imports[0].status, ImportStatus::Undone);
    assert_eq!(home.roots[0].games, 0, "snapshot synced after undo");
    assert!(files(&f.root()).is_empty());
}

/// S25: what a rule sends elsewhere stays in the pile, apply runs the same
/// plan, and the offer brings in exactly that.
#[test]
fn an_import_follows_the_rules_and_offers_the_rest() {
    let f = Fx::new();
    let two = f.base.join("TWO");
    fs::create_dir_all(two.join("ROMS")).unwrap();
    f.resolver.mount(&two, "uuid:TWO");
    let pile = f.base.join("pile");
    write_old(&pile, "Alpha (USA).gba", &fixtures::gba_tagged(1));
    write_old(&pile, "Beta (USA).gb", &fixtures::gb_tagged(0, 2));
    let st = f.state();
    create(&st, &f);
    let home = st
        .add_library_root(&two.join("ROMS").display().to_string())
        .unwrap();
    let ids: Vec<String> = home.roots.iter().map(|r| r.id.clone()).collect();
    LibraryDb::open_existing(&f.base.join("data/library"))
        .unwrap()
        .unwrap()
        .set_rule("gba", &ids[1])
        .unwrap();

    let run = |root: &str, rules: RulesRequest| {
        let mut req = import_request(&pile, root);
        req.import.as_mut().unwrap().rules = rules;
        let events = Arc::new(Recorder::default());
        let view = st.organize_plan(&req, &[], events.clone()).unwrap();
        (view, events)
    };
    let (ignored, _) = run(&ids[0], RulesRequest::Ignore);
    assert_eq!(ignored.plan.counts.roms, 2);
    assert!(ignored.rule_legs.is_empty());
    let (view, events) = run(&ids[0], RulesRequest::Follow);
    assert_eq!(view.plan.counts.roms, 1);
    assert_eq!(view.rule_legs.len(), 1);
    assert_eq!(
        (view.rule_legs[0].root_id.as_str(), view.rule_legs[0].items),
        (ids[1].as_str(), 1)
    );
    st.organize_apply(view.plan_id, &[], None, events.clone())
        .unwrap();
    assert_eq!(events.wait_end().report.unwrap().copied, 1);
    assert_eq!(files(&f.root()).len(), 1);

    let (rest, events) = run(&ids[1], RulesRequest::Only);
    assert_eq!(rest.plan.counts.roms, 1);
    st.organize_apply(rest.plan_id, &[], None, events.clone())
        .unwrap();
    events.wait_end();
    let there = files(&two.join("ROMS"));
    assert_eq!(there.len(), 1, "{there:?}");
    assert!(there[0].ends_with("Alpha (USA).gba"));
    assert_eq!(files(&f.root()).len(), 1);
}
