//! Serials and title ids are read in the background after a scan (block
//! 3.1, tanda 2 §5.1): the scan itself opens no game.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use common::write;
use coverly_core::cache::Cache;
use coverly_core::consoles::{start_open_log, take_open_log, testing as con};
use coverly_core::identify::title_ids::read_title_ids;
use coverly_core::library::check::ids_pass;
use coverly_core::library::LibraryDb;
use coverly_core::systems::SystemDb;
use coverly_core::volumes::testing::FakeResolver;
use coverly_roms_lib::jobs::FillConfig;
use coverly_roms_lib::state::AppState;
use tempfile::TempDir;

/// The open log is one per process.
static TURN: Mutex<()> = Mutex::new(());

struct Fx {
    base: PathBuf,
    resolver: Arc<FakeResolver>,
    _tmp: TempDir,
    _turn: MutexGuard<'static, ()>,
}

impl Fx {
    fn new() -> Fx {
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let resolver = Arc::new(FakeResolver::new([(base.as_path(), "uuid:DISK")]));
        for (n, tid) in [("One", 0x4541_000D), ("Two", 0x4D53_0004)] {
            write(
                &base.join("ROMS"),
                &format!("XBOX/{n}.iso"),
                &con::xiso_at(0, &[("default.xbe", con::xbe(tid, n))]).bytes(),
            );
        }
        write(&base.join("ROMS"), "SFC/Cart.sfc", b"cartridge");
        Fx {
            base,
            resolver,
            _tmp: tmp,
            _turn: turn,
        }
    }

    /// The app with one location, scanned, its background pass done.
    fn state(&self) -> AppState {
        let mut cfg = FillConfig::new(self.base.join("cache"), self.base.join("data"));
        // Nothing here may ask the network.
        cfg.endpoints.database = "http://127.0.0.1:1".into();
        let st = AppState::new(self.base.join("config"), cfg)
            .with_volume_resolver(self.resolver.clone());
        st.create_library(
            "Mine",
            "coverly-library",
            &[self.base.join("ROMS").display().to_string()],
        )
        .unwrap();
        st
    }

    fn rom(&self, name: &str) -> PathBuf {
        self.base.join("ROMS/XBOX").join(name)
    }
}

fn serials(path: &Path, cache: &Cache) -> Vec<String> {
    read_title_ids(path, SystemDb::builtin().get("xbox").unwrap(), cache).serials
}

#[test]
fn ids_pass_fills_the_memo() {
    let f = Fx::new();
    let st = f.state();
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ids_pass();
    let cache = st.cache().unwrap();
    start_open_log();
    let got = [
        serials(&f.rom("One.iso"), &cache),
        serials(&f.rom("Two.iso"), &cache),
    ];
    let log = take_open_log();
    assert_eq!(got, [["EA-013"], ["MS-004"]]);
    assert_eq!(log, Vec::<PathBuf>::new(), "read from the memo");
}

#[test]
fn ids_pass_stops_when_told_and_goes_on_later() {
    let f = Fx::new();
    let st = f.state();
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ids_pass();
    let db = LibraryDb::open_existing(st.library_dir()).unwrap().unwrap();
    let root = db.location_rows().unwrap()[0].id.clone();
    let cache = Cache::in_memory().unwrap();
    let systems = SystemDb::builtin();
    let asked = std::cell::Cell::new(0);
    // «A job started» after the cartridge and the first Xbox game.
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 2
    };
    let seen = ids_pass(&db, &cache, &systems, &*f.resolver, &root, &stop).unwrap();
    assert_eq!(seen, 1);
    let seen = ids_pass(&db, &cache, &systems, &*f.resolver, &root, &|| false).unwrap();
    assert_eq!(seen, 2, "both Xbox games; the cartridge has no reader");
}

#[test]
fn a_location_that_left_reads_nothing() {
    let f = Fx::new();
    let st = f.state();
    st.open_my_library(&mut |_| {}).unwrap();
    st.wait_ids_pass();
    let db = LibraryDb::open_existing(st.library_dir()).unwrap().unwrap();
    let root = db.location_rows().unwrap()[0].id.clone();
    f.resolver.unmount(&f.base);
    let cache = Cache::in_memory().unwrap();
    let seen = ids_pass(
        &db,
        &cache,
        &SystemDb::builtin(),
        &*f.resolver,
        &root,
        &|| false,
    )
    .unwrap();
    assert_eq!(seen, 0);
    assert!(fs::metadata(f.rom("One.iso")).is_ok());
}

#[test]
fn scan_opens_no_rom() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let tree = common::anbernic_tree(&common::TWENTY_SYSTEMS, 600, 2);
    start_open_log();
    let (_, view) = common::open(tree.path(), None).unwrap();
    let log = take_open_log();
    assert_eq!(view.entries.len(), 12_000);
    assert_eq!(log, Vec::<PathBuf>::new());
}

/// How long the background pass takes; run by hand:
/// `cargo test --release -p coverly-roms --test ids_pass -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn twelve_thousand_headers() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = TempDir::new().unwrap();
    let xbox = con::xiso_at(0, &[("default.xbe", con::xbe(0x4541_000D, "One"))]).bytes();
    let ps2 = coverly_core::disc::testing::ps2_iso();
    let (db, cache) = (
        SystemDb::builtin(),
        Cache::open(&dir.path().join("cache.sqlite")).unwrap(),
    );
    let mut files = Vec::new();
    for i in 0..6_000 {
        write(dir.path(), &format!("xbox/{i}.iso"), &xbox);
        write(dir.path(), &format!("ps2/{i}.iso"), &ps2);
        files.push(("xbox", dir.path().join(format!("xbox/{i}.iso"))));
        files.push(("ps2", dir.path().join(format!("ps2/{i}.iso"))));
    }
    for round in ["cold", "memo"] {
        let started = std::time::Instant::now();
        for (id, path) in &files {
            assert!(!read_title_ids(path, db.get(id).unwrap(), &cache).is_empty());
        }
        eprintln!("12k headers, {round}: {:?}", started.elapsed());
    }
}
