mod common;

use std::time::{Duration, Instant};

use common::{anbernic_tree, open, TWENTY_SYSTEMS};

#[test]
fn opens_twelve_thousand_roms() {
    // 20 systems × 600 ROMs, every other one with a cover.
    let tree = anbernic_tree(&TWENTY_SYSTEMS, 600, 2);
    let started = Instant::now();
    let (_, view) = open(tree.path(), None).unwrap();
    let elapsed = started.elapsed();
    let bytes = serde_json::to_vec(&view).unwrap().len();
    eprintln!("12k tree: open {elapsed:?}, LibraryView JSON {bytes} bytes");
    assert_eq!(view.entries.len(), 12_000);
    assert_eq!(view.systems.iter().filter(|s| s.roms == 600).count(), 20);
    assert!(elapsed < Duration::from_secs(20), "open took {elapsed:?}");
    assert!(bytes < 6 * 1024 * 1024, "LibraryView is {bytes} bytes");
}

/// Splitting every game into its parts adds little to a scan (storage
/// spec S8): the art index is read once, and nothing else is walked for a
/// game with no folder of its own.
#[test]
fn storage_sizes_of_twelve_thousand() {
    use coverly_core::library::snapshot::ScannedRoot;
    let tree = anbernic_tree(&TWENTY_SYSTEMS, 600, 2);
    let layout = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "anbernic-stock")
        .unwrap();
    let systems = coverly_core::systems::SystemDb::builtin();
    let opts = coverly_core::scan::ScanOptions::default();
    let started = Instant::now();
    let scan = coverly_core::scan::scan_library(tree.path(), &layout, &systems, &opts);
    let roms = coverly_core::library::snapshot::roms_dir(tree.path(), &layout);
    let plain = ScannedRoot::from_scan(&scan, tree.path(), &roms);
    let scanning = started.elapsed();
    let started = Instant::now();
    let sized = plain.with_sizes(&scan, tree.path(), &layout, &systems);
    let measuring = started.elapsed();
    eprintln!("12k tree: scan {scanning:?}, parts {measuring:?}");
    assert_eq!(sized.games.len(), 12_000);
    assert_eq!(sized.sizes.parts.len(), 12_000);
    assert!(
        measuring < scanning.max(Duration::from_millis(500)),
        "parts took {measuring:?} of a {scanning:?} scan"
    );
}
