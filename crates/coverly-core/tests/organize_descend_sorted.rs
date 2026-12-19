//! Import from a device (library spec D15, D16): the walk descends into a
//! card's sorted system folders only when `descend_sorted` is set; plain
//! Organise keeps leaving them alone.

use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use coverly_core::cache::Cache;
use coverly_core::organize::plan::TransferMode;
use coverly_core::organize::{
    plan_organize, MetaProbe, OrganizeAction, OrganizeEnv, OrganizeOptions, OrganizePlan,
    PlanWarning,
};
use coverly_core::profiles::builtin_profiles;
use coverly_core::systems::SystemDb;
use filetime::FileTime;
use tempfile::TempDir;

struct NoCloud;

impl MetaProbe for NoCloud {
    fn cloud_only(&self, _: &Path, _: &fs::Metadata) -> bool {
        false
    }
}

fn put(root: &Path, rel: &str, bytes: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    let old = FileTime::from_system_time(SystemTime::now() - Duration::from_secs(3600));
    filetime::set_file_mtime(&p, old).unwrap();
}

/// Binary-looking bytes (never taken for text).
fn rom(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed) ^ (i >> 3) as u8)
        .collect()
}

/// An Anbernic-shaped card: sorted system folders, an art folder and a
/// frontend save folder.
fn card() -> TempDir {
    let dir = TempDir::new().unwrap();
    let r = dir.path();
    put(r, "ROMS/SFC/Zelda (USA).sfc", &rom(1, 1024));
    put(r, "ROMS/SFC/Imgs/Zelda (USA).png", b"\x89PNG\r\n\x1a\n");
    put(r, "ROMS/GBA/Metroid (USA).gba", &rom(2, 2048));
    put(r, "ROMS/GBA/images/Metroid (USA).gba", &rom(3, 2048));
    put(r, "saves/x.srm", &rom(4, 64));
    dir
}

fn plan(source: &Path, opts: &OrganizeOptions) -> OrganizePlan {
    let db = SystemDb::builtin();
    let profiles = builtin_profiles();
    let cache = Cache::in_memory().unwrap();
    let env = OrganizeEnv {
        db: &db,
        profiles: &profiles,
        cache: &cache,
        dats: None,
        probe: &NoCloud,
        online: None,
        titles: None,
        now: SystemTime::now(),
    };
    plan_organize(source, opts, &env, &|_| {}, &AtomicBool::new(false)).unwrap()
}

fn moved(plan: &OrganizePlan) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = plan
        .items
        .iter()
        .filter(|i| !matches!(i.action, OrganizeAction::Left { .. }))
        .map(|i| {
            (
                i.sources[0].to_string_lossy().replace('\\', "/"),
                i.system_id.clone().unwrap_or_default(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn plain_organize_reports_sorted_only() {
    let src = card();
    let opts = OrganizeOptions {
        layout: "anbernic-stock".into(),
        offline: true,
        download_dats: false,
        ..OrganizeOptions::default()
    };
    let p = plan(src.path(), &opts);
    assert!(
        p.warnings.contains(&PlanWarning::SortedOnly),
        "{:?}",
        p.warnings
    );
    assert!(moved(&p).is_empty());
}

#[test]
fn descend_sorted_plans_card_games() {
    let src = card();
    let target = TempDir::new().unwrap();
    let opts = OrganizeOptions {
        layout: "coverly-library".into(),
        target: Some(target.path().to_path_buf()),
        flat: true,
        mode: Some(TransferMode::Copy),
        offline: true,
        download_dats: false,
        descend_sorted: true,
        ..OrganizeOptions::default()
    };
    let p = plan(src.path(), &opts);
    assert!(
        !p.warnings.contains(&PlanWarning::SortedOnly),
        "{:?}",
        p.warnings
    );
    assert_eq!(
        moved(&p),
        [
            ("ROMS/GBA/Metroid (USA).gba".to_string(), "gba".to_string()),
            ("ROMS/SFC/Zelda (USA).sfc".to_string(), "snes".to_string()),
        ],
        "{:#?}",
        p.items
    );
    assert!(p
        .items
        .iter()
        .all(|i| !i.sources[0].to_string_lossy().contains("Imgs")
            && !i.sources[0].to_string_lossy().contains("images")
            && !i.sources[0].to_string_lossy().contains("saves")));
    // The sorted folders are still reported.
    assert_eq!(p.sorted_folders.len(), 2, "{:?}", p.sorted_folders);
}

#[test]
fn descend_sorted_gives_folder_evidence() {
    let src = TempDir::new().unwrap();
    // A shared extension: the folder decides.
    put(src.path(), "ROMS/GB/Tetris (World).gb", &rom(5, 4096));
    let target = TempDir::new().unwrap();
    let opts = OrganizeOptions {
        layout: "coverly-library".into(),
        target: Some(target.path().to_path_buf()),
        flat: true,
        mode: Some(TransferMode::Copy),
        offline: true,
        download_dats: false,
        descend_sorted: true,
        ..OrganizeOptions::default()
    };
    let p = plan(src.path(), &opts);
    let item = p
        .items
        .iter()
        .find(|i| i.sources[0].ends_with("Tetris (World).gb"))
        .expect("the game is planned");
    assert_eq!(item.system_id.as_deref(), Some("gb"));
    assert!(
        item.why.iter().any(|e| e.detail.starts_with("folder:")),
        "{:?}",
        item.why
    );
}
